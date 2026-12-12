//! `phone`: agents driving a paired phone's app, and what it answered as
//! text and JSON.
use super::{Context, Output, unexpected};
use crate::{
    cli::control::{PhoneCommand, PhoneTarget},
    control::{
        ErrorCode,
        protocol::{
            Request, Response,
            phone::{Answer, Ask},
        },
    },
};
use sheprd_remote_control::control::phone::{Command, Outcome, Phone, PhoneState, Refusal, Screen};

mod links;
mod luau;

pub(super) fn phone(command: PhoneCommand, context: &Context) -> crate::Result<Output> {
    let (ask, asked) = match command {
        PhoneCommand::Share(path) => return share(&path),
        PhoneCommand::Luau {
            device,
            dir,
            screen,
            watch,
            reset,
        } => return luau::luau(device, &dir, screen, watch, reset, context),
        PhoneCommand::Snapshot { device, out } => return luau::snapshot(device, out, context),
        PhoneCommand::Targets => {
            return Output::data(
                format!(
                    "Pages: {}\nHighlights: {}",
                    sheprd_remote_control::control::phone::SettingsPage::ALL
                        .iter()
                        .map(|page| page.name())
                        .collect::<Vec<_>>()
                        .join(", "),
                    sheprd_remote_control::control::phone::Highlight::ALL
                        .iter()
                        .map(|target| target.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                &serde_json::json!({"pages": sheprd_remote_control::control::phone::SettingsPage::ALL, "highlights": sheprd_remote_control::control::phone::Highlight::ALL}),
            );
        }
        PhoneCommand::Guide {
            device,
            text,
            highlight,
        } => (
            drive(
                device,
                Command::Guide {
                    text,
                    highlight,
                    from: from(context),
                },
            ),
            Asked::Show,
        ),
        PhoneCommand::Highlight { device, target } => (
            drive(
                device,
                Command::Highlight {
                    target,
                    from: from(context),
                },
            ),
            Asked::Show,
        ),
        PhoneCommand::ClearGuide { device } => (drive(device, Command::ClearGuide), Asked::Show),
        PhoneCommand::Phones => (Ask::Phones, Asked::Phones),
        PhoneCommand::State { device } => (drive(device, Command::State), Asked::State),
        PhoneCommand::Show { device, text } => (
            drive(
                device,
                Command::Show {
                    text,
                    from: from(context),
                },
            ),
            Asked::Show,
        ),
        PhoneCommand::Paste { device, text } => {
            let text = match text {
                Some(text) => text,
                None => piped_paste()?,
            };
            (
                drive(
                    device,
                    Command::Paste {
                        text,
                        from: from(context),
                    },
                ),
                Asked::Paste,
            )
        }
        PhoneCommand::AddRelay {
            device,
            endpoint,
            token_stdin,
        } => {
            let token = if token_stdin {
                Some(super::remote::piped_token()?)
            } else {
                None
            };
            (
                drive(
                    device,
                    Command::AddRelay {
                        endpoint,
                        token,
                        from: from(context),
                    },
                ),
                Asked::Relay,
            )
        }
        PhoneCommand::Links { device, computer } => {
            (drive(device, Command::Links { computer }), Asked::Links)
        }
        PhoneCommand::Retry { device, computer } => {
            (drive(device, Command::Retry { computer }), Asked::Retry)
        }
        PhoneCommand::Open { device, target } => {
            let command = open(target, context)?;
            (drive(device, command), Asked::Open)
        }
    };
    match context.call(Request::Phone, ask)? {
        Response::Phone { answer } => output(&answer, asked),
        response => Err(unexpected(response)),
    }
}

/// The text piped on standard input for `paste`, as it is. A terminal is
/// refused: what is typed there would be shown on screen, and a command
/// waiting on it would look stuck.
fn piped_paste() -> crate::Result<String> {
    use std::io::{IsTerminal as _, Read as _};
    let invalid = |message: &str| crate::control::Error::Rejected {
        code: ErrorCode::InvalidRequest,
        message: message.into(),
    };
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err(invalid(
            "Give the text, or pipe it in: phone paste reads standard input only from a pipe",
        )
        .into());
    }
    let limit = sheprd_remote_control::control::phone::MAX_PASTE_BYTES;
    let mut bytes = Vec::new();
    stdin
        .lock()
        .take(u64::try_from(limit).unwrap_or(u64::MAX) + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| invalid(&format!("Could not read standard input: {error}")))?;
    let text = String::from_utf8(bytes).map_err(|_| invalid("The piped text is not UTF-8"))?;
    if !sheprd_remote_control::control::phone::valid_paste(&text) {
        return Err(invalid("The piped text must be 1 byte to 16 KiB, with no NUL").into());
    }
    Ok(text)
}

fn drive(device: Option<String>, command: Command) -> Ask {
    Ask::Drive { device, command }
}

/// The caller's pane, whose chat a tap on its note opens on the phone;
/// `None` outside a Herdr pane, where the note opens nothing.
fn from(context: &Context) -> Option<String> {
    context.caller().ok().and_then(|caller| caller.pane_id)
}

/// What `open` names, with a pane or workspace left out taken from the
/// caller's environment.
fn open(target: PhoneTarget, context: &Context) -> crate::Result<Command> {
    let mine = |id: Option<String>, what: &str| {
        id.ok_or_else(|| crate::control::Error::Rejected {
            code: ErrorCode::InvalidRequest,
            message: format!("Name a {what}: this command does not run in a Herdr pane"),
        })
    };
    Ok(match target {
        PhoneTarget::Screen(to) => Command::Open { to },
        PhoneTarget::Pane(pane) => Command::OpenPane {
            pane: match pane {
                Some(pane) => pane,
                None => mine(context.caller()?.pane_id, "pane")?,
            },
        },
        PhoneTarget::Workspace(workspace) => Command::Open {
            to: Screen::Workspace {
                workspace: match workspace {
                    Some(workspace) => workspace,
                    None => mine(context.caller()?.workspace_id, "workspace")?,
                },
            },
        },
        PhoneTarget::Changes(workspace) => Command::Open {
            to: Screen::Changes {
                workspace: match workspace {
                    Some(workspace) => workspace,
                    None => mine(context.caller()?.workspace_id, "workspace")?,
                },
            },
        },
    })
}

/// What the caller asked, which words the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asked {
    Phones,
    State,
    Open,
    Show,
    Paste,
    Relay,
    Links,
    Retry,
}

const NO_PHONE: &str = "No phone that lets agents open screens is connected: the Sheprd app must be open on it, with Let agents open screens on for this computer";

/// The answer as text and JSON, exiting as it says: no phone is nothing
/// yet, a refusal a failure.
pub(super) fn output(answer: &Answer, asked: Asked) -> crate::Result<Output> {
    let (phone, outcome) = match answer {
        Answer::Phones { phones } if phones.is_empty() => {
            return Ok(Output::data(NO_PHONE, answer)?.nothing());
        }
        Answer::Phones { phones } => {
            let lines: Vec<String> = phones
                .iter()
                .map(|phone| format!("{}\t{}", phone.name, phone.device.0))
                .collect();
            return Output::data(lines.join("\n"), answer);
        }
        Answer::NoPhone => return Ok(Output::data(NO_PHONE, answer)?.nothing()),
        Answer::Driven { phone, outcome } => (phone, outcome),
        other => {
            return Err(unexpected(Response::Phone {
                answer: other.clone(),
            }));
        }
    };
    match outcome {
        Outcome::Done { state } => Output::data(done(phone, state, asked), answer),
        Outcome::Refused { reason } => Ok(Output::data(refused(phone, *reason), answer)?.failed()),
        // Answers to `luau` and `snapshot`, which word them themselves.
        Outcome::Luau { .. } | Outcome::Snapshot { .. } => {
            Output::data(format!("Done on {}", phone.name), answer)
        }
        Outcome::Links { links } => Output::data(links::text(phone, links), answer),
    }
}

fn done(phone: &Phone, state: &PhoneState, asked: Asked) -> String {
    let name = &phone.name;
    match asked {
        Asked::Show => format!("Shown on {name}"),
        Asked::Paste => format!("Copied to {name}'s clipboard"),
        Asked::Relay => format!("Requested relay approval in Settings > Relays on {name}"),
        Asked::Retry => format!("{name} is reconnecting; see phone links in a few seconds"),
        _ if state.locked => format!("{name} is locked"),
        Asked::Open => match &state.screen {
            Some(screen) => format!("{name} shows {}", label(screen)),
            None => format!("Opened on {name}"),
        },
        Asked::State | Asked::Phones | Asked::Links => match &state.screen {
            Some(screen) => format!("{name} shows {}", label(screen)),
            None => format!("{name} shows another computer's screen, or a form"),
        },
    }
}

fn refused(phone: &Phone, reason: Refusal) -> String {
    let name = &phone.name;
    match reason {
        Refusal::Locked => format!("{name} is locked; its person unlocks the app first"),
        Refusal::NotFound => format!(
            "{name} does not list that yet (a pane, workspace, or paired computer); try again in a moment"
        ),
        Refusal::Off => format!("{name} no longer lets agents on this computer open screens"),
        Refusal::Other => format!("{name} refused; its app may be too old for this command"),
    }
}

/// A screen as a person names it.
pub(super) fn label(screen: &Screen) -> String {
    match screen {
        Screen::Home => "Home".into(),
        Screen::Workspaces => "Workspaces".into(),
        Screen::PullRequests => "Pull Requests".into(),
        Screen::SettingsPage { page } => format!("Settings > {}", page.name()),
        Screen::Settings => "Settings".into(),
        Screen::NewWorkspace => "the new workspace form".into(),
        Screen::Chat { pane } => format!("chat {pane}"),
        Screen::Term { pane } => format!("terminal {pane}"),
        Screen::Workspace { workspace } => format!("workspace {workspace}"),
        Screen::Changes { workspace } => format!("the changes of workspace {workspace}"),
        Screen::Computer { computer } => format!("the page of computer {computer}"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

/// `phone share`: the file's chat link; for an iOS (`.ipa`) or Android
/// (`.apk`) app, also its install link, which the daemon opens on a relay
/// that serves them. An app whose install link cannot open is still
/// shared, with the reason.
fn share(path: &std::path::Path) -> crate::Result<Output> {
    use sheprd_remote_control::{app::shared_files, control};
    let state = crate::remote::state_dir()?;
    let url = shared_files::publish(&state, path)?;
    let file = shared_files::link_key(&url)
        .filter(|key| {
            let lower = key.to_ascii_lowercase();
            lower.ends_with(".ipa") || lower.ends_with(".apk")
        })
        .map(str::to_owned);
    let Some(file) = file else {
        return Output::data(&url, &serde_json::json!({"url": url}));
    };
    let request = control::Request::InstallLink { file };
    match control::request(&control::address(&state), &request) {
        Ok(control::Response::InstallLink(link)) => {
            // The button line an agent copies into its reply mutes itself
            // when the relay closes the link: the daemon's deadline, or an
            // hour from now from a daemon too old to name it.
            let expires = link
                .expires
                .unwrap_or_else(|| crate::palette::unix_now() + control::INSTALL_LINK_SECS);
            let button = format!(
                "::button[Install with OTA]({}){}",
                link.page,
                sheprd_chat_protocol::action_button::expiry_suffix(expires)
            );
            Output::data(
                format!(
                    "{url}\nInstall {} {} over the air for an hour: {}\nAs a chat button: {button}",
                    link.title, link.version, link.page
                ),
                &serde_json::json!({"url": url, "install": link, "expires": expires, "button": button}),
            )
        }
        Ok(_) => Output::data(
            format!("{url}\nNo install link: the remote control daemon is older than this command"),
            &serde_json::json!({"url": url, "install_error": "the daemon is too old"}),
        ),
        Err(error) => {
            let why = match error {
                control::Error::Daemon { message, .. } => message,
                other => other.to_string(),
            };
            Output::data(
                format!("{url}\nNo install link: {why}"),
                &serde_json::json!({"url": url, "install_error": why}),
            )
        }
    }
}
