//! `machine agent`, `exec`, `screenshot`, `click`, `type`, and `key`: work
//! inside a virtual Mac through Sheprd Agent there. None asks first: like
//! `cloud exec`, it is the agent's own work on a machine the user made for
//! it, and it reaches nothing outside that machine.

use crate::control::server::tabs::{App, Caller, ErrorCode, Response, TabOp, socket};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use crate::control::server::tabs::{Reply, machine_claims};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use crate::{
    control::protocol::{
        MAX_WAIT_SECONDS,
        cloud::ExecInfo,
        tabs::{MAX_MACHINE_TYPE_CHARS, MachineAgentInfo},
    },
    i18n::Localize as _,
    machine::{
        Name,
        agent::{self, Request},
    },
};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::{path::PathBuf, time::Duration};

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn serve(_: &Caller, _: TabOp, incoming: socket::Incoming, _: &mut App) {
    incoming.respond(Response::error(
        ErrorCode::Unsupported,
        "Virtual machines require Apple silicon macOS or Linux with KVM",
    ));
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn serve(caller: &Caller, op: TabOp, incoming: socket::Incoming, cx: &mut App) {
    let peek = !needs_claim(caller, &op);
    let action = if peek {
        None
    } else {
        crate::machine::live::describe_tab_op(&op)
    };
    let (name, work) = match op {
        TabOp::MachinePeek { name, path } => (name, Work::Screenshot(path.into())),
        TabOp::MachineAgent { name } => (name, Work::Hello),
        TabOp::MachineExec {
            name,
            command,
            cwd,
            wait_seconds,
        } => (name, Work::Exec(command, cwd, wait_seconds)),
        TabOp::MachineScreenshot { name, path } => (name, Work::Screenshot(path.into())),
        TabOp::MachineClick {
            name,
            x,
            y,
            button,
            count,
        } => (
            name,
            Work::Post(Request::Click {
                x,
                y,
                button,
                count,
            }),
        ),
        TabOp::MachineType { name, text } => (name, Work::Post(Request::Type { text })),
        TabOp::MachineKey {
            name,
            key,
            modifiers,
        } => (name, Work::Post(Request::Key { key, modifiers })),
        _ => {
            return incoming.respond(Response::error(
                ErrorCode::InvalidRequest,
                "Not a machine agent request",
            ));
        }
    };
    let name = match Name::try_from(name) {
        Ok(name) => name,
        Err(error) => {
            return incoming.respond(Response::error(
                ErrorCode::InvalidRequest,
                error.to_string(),
            ));
        }
    };
    if let Err(message) = work.check() {
        return incoming.respond(Response::error(ErrorCode::InvalidRequest, message));
    }
    if !peek && let Some(response) = machine_claims::check(caller, name.as_str(), cx) {
        return incoming.respond(response);
    }
    let notify_done = !peek && action.is_some();
    if !peek {
        let pane = crate::control::origin(caller.pane_id.as_deref(), caller.terminal_id.as_deref())
            .map(std::borrow::Cow::into_owned);
        if let Some((kind, label)) = action {
            crate::machine::live::note_action(pane, name.to_string(), None, kind, label, cx);
        } else {
            crate::machine::live::note_pane_use(pane, name.to_string(), None, false, cx);
        }
    }
    work.run(name, notify_done, incoming, cx);
}

/// Whether `op` from `caller` must hold the machine's claim when one is
/// held. Watching from a borrowing computer changes nothing, so a lent peek
/// needs none; anyone else's peek is a screenshot, claim and all.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn needs_claim(caller: &Caller, op: &TabOp) -> bool {
    let lent = caller.via.as_ref().and_then(|via| via.lend()).is_some();
    !(lent && matches!(op, TabOp::MachinePeek { .. }))
}

/// A request, read and checked.
#[cfg(any(target_os = "macos", target_os = "linux"))]
enum Work {
    Hello,
    Exec(Vec<String>, Option<String>, u64),
    Screenshot(PathBuf),
    Post(Request),
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl Work {
    /// What is wrong with the request, before the machine is reached.
    fn check(&self) -> Result<(), &'static str> {
        match self {
            Self::Exec(command, ..) if command.first().is_none_or(String::is_empty) => {
                Err("exec needs a command")
            }
            Self::Exec(_, _, wait) if *wait == 0 || *wait > MAX_WAIT_SECONDS => {
                Err("--timeout is 1 to 600 seconds")
            }
            Self::Screenshot(path) if !path.is_absolute() => {
                Err("A screenshot's path must be absolute")
            }
            Self::Post(Request::Type { text }) if text.chars().count() > MAX_MACHINE_TYPE_CHARS => {
                Err("type takes at most 4096 characters at once")
            }
            Self::Post(Request::Click { count, .. }) if !(1..=3).contains(count) => {
                Err("A click is single, double, or triple")
            }
            _ => Ok(()),
        }
    }

    fn run(self, name: Name, notify_done: bool, incoming: socket::Incoming, cx: &mut App) {
        let device = name.to_string();
        let finish_name = device.clone();
        let reply: gpui::Task<agent::Result<Response>> = match self {
            Self::Hello => {
                let task = agent::hello(&name, cx);
                cx.background_executor().spawn(async move {
                    let hello = task.await?;
                    let capabilities = Some(hello.effective_capabilities());
                    Ok(tab(Reply::MachineAgent(MachineAgentInfo {
                        version: hello.version,
                        width: hello.width,
                        height: hello.height,
                        scale: scale(hello.scale),
                        accessibility: hello.accessibility,
                        screen_recording: hello.screen_recording,
                        capabilities,
                    })))
                })
            }
            Self::Exec(command, cwd, wait) => {
                let task = agent::exec(&name, command, cwd, Duration::from_secs(wait), cx);
                cx.background_executor()
                    .spawn(async move { Ok(executed(device, task.await?, wait)) })
            }
            Self::Screenshot(path) => {
                let task = agent::screenshot(&name, path.clone(), cx);
                cx.background_executor().spawn(async move {
                    let (width, height) = task.await?;
                    Ok(tab(Reply::MachineScreenshot {
                        path: path.display().to_string(),
                        width,
                        height,
                    }))
                })
            }
            Self::Post(request) => {
                let task = agent::post(&name, request, cx);
                cx.background_executor().spawn(async move {
                    task.await?;
                    Ok(Response::done(format!("Done in {device}"))) // i18n: data
                })
            }
        };
        cx.spawn(async move |cx: &mut gpui::AsyncApp| {
            let outcome = reply.await;
            incoming.respond(outcome.unwrap_or_else(|error| refused(&error)));
            if notify_done {
                cx.update(|cx| crate::machine::live::note_action_finished(finish_name, None, cx));
            }
        })
        .detach();
    }
}

/// What a command run in machine `device` says to the caller: its output,
/// or, as `cloud exec` answers, a timeout once `wait` seconds stopped it.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn executed(device: String, exec: agent::Exec, wait: u64) -> Response {
    if exec.timed_out {
        return Response::error(
            ErrorCode::Timeout,
            format!("The command did not finish in {wait} seconds, so Sheprd Agent stopped it"), // i18n: data
        );
    }
    tab(Reply::MachineExec(Box::new(ExecInfo {
        device,
        status: exec.status,
        stdout: exec.stdout,
        stderr: exec.stderr,
        truncated: exec.truncated,
    })))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn tab(reply: Reply) -> Response {
    Response::Tab { reply }
}

/// Pixels per point, as a whole number: 1 or 2 on the displays macOS offers.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn scale(scale: f64) -> u8 {
    if scale.is_finite() && scale >= 1.0 {
        scale.round().min(f64::from(u8::MAX)) as u8
    } else {
        1
    }
}

/// What a failure inside a machine says to the caller.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn refused(error: &agent::Error) -> Response {
    use sheprd_machine_protocol::Error::Refused;

    let code = match error {
        agent::Error::NotRunning(_)
        | agent::Error::Protocol(Refused {
            refusal: agent::Refusal::NotReady,
            ..
        }) => ErrorCode::Busy,
        agent::Error::Protocol(Refused {
            refusal: agent::Refusal::Unsupported,
            ..
        }) => ErrorCode::Unsupported,
        agent::Error::Protocol(Refused {
            refusal: agent::Refusal::Invalid,
            ..
        }) => ErrorCode::InvalidRequest,
        _ => ErrorCode::Failed,
    };
    Response::error(code, error.localize())
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests;
