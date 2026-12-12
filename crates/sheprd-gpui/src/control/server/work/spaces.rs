//! `sheprd space create`: create a new space (workspace) on the caller's or
//! selected host, automatically choosing the terminal backend (`herdr`,
//! `herdr-core`, or `tmux`) the user used last or most unless `--backend`
//! overrides it.
use super::{
    super::{Watches, not_found, socket, window_for},
    find,
};
use crate::{
    NavigationTarget, SheprdWindow,
    browser::Scope,
    control::protocol::{
        Caller, ErrorCode, Response,
        work::{Reply, SPACE_CREATE_WAIT_SECONDS, SpaceInfo},
    },
    core_terminals::{Host, Purpose, StartReply},
    menu::endpoint_error,
    state::{Answer, LiveState},
};
use gpui::{App, Context, Window};
use serde_json::Value;
use sheprd_backend::{Spawn, TerminalBackend};
use sheprd_client::Method;
use sheprd_session::Keeper;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, TryRecvError, sync_channel},
    },
    time::Duration,
};

mod chat;
pub(in crate::control::server) use chat::ChatSpace;

const MAX_ID: usize = 512;
const MAX_LABEL: usize = 256;
const MAX_PATH: usize = 4096;
const MAX_ERROR: usize = 512;
const MAX_CODE: usize = 64;

#[derive(Clone)]
pub(super) struct CreateArgs {
    pub(super) cwd: Option<String>,
    pub(super) label: Option<String>,
    pub(super) backend: Option<TerminalBackend>,
    pub(super) focus: bool,
}

struct Plan {
    endpoint_id: String,
    backend: TerminalBackend,
    explicit: bool,
    cwd: Option<String>,
    label: Option<String>,
    focus: bool,
}

struct HerdrWait {
    endpoint_id: String,
    generation: u64,
    boot: String,
    request_id: String,
    inbox: Arc<Mutex<LiveState>>,
    settled: bool,
    claim: Option<crate::menu::SpaceCreationClaim>,
    explicit: bool,
    focus: bool,
    label: Option<String>,
    path: Option<String>,
}

impl Drop for HerdrWait {
    fn drop(&mut self) {
        self.claim = None;
        if !self.settled
            && let Ok(mut state) = self.inbox.lock()
        {
            state.clear_answer(Answer::Creation, &self.request_id);
        }
    }
}

pub(in crate::control::server) struct KeptWait {
    rx: Receiver<StartReply>,
    endpoint_id: String,
    scope: Scope,
    workspace: String,
    backend: TerminalBackend,
    explicit: bool,
    focus: bool,
    label: String,
    path: Option<String>,
}

enum CreateStep {
    Done(Response),
    WaitingHerdr(HerdrWait),
    WaitingKept(KeptWait),
}

enum PrepareResult {
    Ready {
        plan: Plan,
        check_local_dir: Option<String>,
    },
    NeedTmuxProbe {
        host: Host,
        target: CapturedTarget,
        probe: Box<dyn FnOnce() -> bool + Send>,
        check_local_dir: Option<String>,
    },
}

enum Park {
    Probing {
        rx: Receiver<Result<(Option<String>, bool), Response>>,
        host: Host,
        target: Option<CapturedTarget>,
        args: Option<CreateArgs>,
    },
    CheckingDir {
        rx: Receiver<Result<String, Response>>,
        plan: Option<Plan>,
    },
    WaitingHerdr(HerdrWait),
    WaitingKept(KeptWait),
}

pub(super) fn create(
    caller: Caller,
    args: CreateArgs,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let args = match validate(args) {
        Ok(args) => args,
        Err(response) => {
            incoming.respond(response);
            return;
        }
    };
    let handle = match window_for(&caller, cx) {
        Ok(handle) => handle,
        Err(response) => {
            incoming.respond(response);
            return;
        }
    };
    let prepared = match handle.update(cx, |view, _, cx| prepare_or_probe(view, &caller, &args, cx))
    {
        Ok(Ok(prepared)) => prepared,
        Ok(Err(response)) => {
            incoming.respond(response);
            return;
        }
        Err(_) => {
            incoming.respond(Response::error(ErrorCode::NoWindow, "The window closed"));
            return;
        }
    };
    let initial = match prepared {
        PrepareResult::NeedTmuxProbe {
            host,
            target,
            probe,
            check_local_dir,
        } => {
            let (send, rx) = sync_channel(1);
            let spawned = std::thread::Builder::new()
                .name("space-tmux-probe".into())
                .spawn(move || {
                    let dir = match check_local_dir {
                        Some(dir) => match check_local_directory(&dir) {
                            Ok(canonical) => Some(canonical),
                            Err(response) => {
                                let _ = send.send(Err(response));
                                return;
                            }
                        },
                        None => None,
                    };
                    let tmux_ok = probe();
                    let _ = send.send(Ok((dir, tmux_ok)));
                });
            if let Err(error) = spawned {
                tracing::warn!(%error, "Could not start the tmux availability probe");
                incoming.respond(Response::error(
                    ErrorCode::Failed,
                    "Could not check tmux availability on this host",
                ));
                return;
            }
            Park::Probing {
                rx,
                host,
                target: Some(target),
                args: Some(args),
            }
        }
        PrepareResult::Ready {
            plan,
            check_local_dir: Some(dir),
        } => {
            let (send, rx) = sync_channel(1);
            let spawned = std::thread::Builder::new()
                .name("space-dir-check".into())
                .spawn(move || {
                    let checked = check_local_directory(&dir);
                    let _ = send.send(checked);
                });
            if let Err(error) = spawned {
                tracing::warn!(%error, "Could not start the space folder check");
                incoming.respond(Response::error(
                    ErrorCode::Failed,
                    "Could not check the requested folder",
                ));
                return;
            }
            Park::CheckingDir {
                rx,
                plan: Some(plan),
            }
        }
        PrepareResult::Ready {
            plan,
            check_local_dir: None,
        } => match handle.update(cx, |view, window, cx| start_create(view, plan, window, cx)) {
            Ok(CreateStep::Done(response)) => {
                incoming.respond(response);
                return;
            }
            Ok(CreateStep::WaitingHerdr(wait)) => Park::WaitingHerdr(wait),
            Ok(CreateStep::WaitingKept(wait)) => Park::WaitingKept(wait),
            Err(_) => {
                incoming.respond(Response::error(ErrorCode::NoWindow, "The window closed"));
                return;
            }
        },
    };
    let mut state = Some(initial);
    watches.add(
        incoming,
        Duration::from_secs(SPACE_CREATE_WAIT_SECONDS),
        move |cx| {
            let current = state.take()?;
            match current {
                Park::Probing {
                    rx,
                    host,
                    mut target,
                    mut args,
                } => match rx.try_recv() {
                    Err(TryRecvError::Empty) => {
                        state = Some(Park::Probing {
                            rx,
                            host,
                            target,
                            args,
                        });
                        None
                    }
                    Err(TryRecvError::Disconnected) => Some(Response::error(
                        ErrorCode::Failed,
                        "Could not check tmux availability on this host",
                    )),
                    Ok(Err(response)) => Some(response),
                    Ok(Ok((canonical_dir, tmux_ok))) => {
                        let target = target.take()?;
                        let mut args = args.take()?;
                        if let Some(canonical) = canonical_dir {
                            args.cwd = Some(canonical);
                        }
                        match handle.update(cx, |view, window, cx| {
                            view.core_terminals.record_tmux_state(&host, tmux_ok);
                            let (plan, _) = match prepare_for_target(view, target, args, cx) {
                                Ok(prepared) => prepared,
                                Err(response) => return CreateStep::Done(response),
                            };
                            start_create(view, plan, window, cx)
                        }) {
                            Ok(CreateStep::Done(response)) => Some(response),
                            Ok(CreateStep::WaitingHerdr(wait)) => {
                                state = Some(Park::WaitingHerdr(wait));
                                None
                            }
                            Ok(CreateStep::WaitingKept(wait)) => {
                                state = Some(Park::WaitingKept(wait));
                                None
                            }
                            Err(_) => {
                                Some(Response::error(ErrorCode::NoWindow, "The window closed"))
                            }
                        }
                    }
                },
                Park::CheckingDir { rx, mut plan } => match rx.try_recv() {
                    Err(TryRecvError::Empty) => {
                        state = Some(Park::CheckingDir { rx, plan });
                        None
                    }
                    Err(TryRecvError::Disconnected) => Some(Response::error(
                        ErrorCode::Failed,
                        "Could not check the requested folder",
                    )),
                    Ok(Err(response)) => Some(response),
                    Ok(Ok(canonical)) => {
                        let mut plan = plan.take()?;
                        plan.cwd = Some(canonical);
                        match handle
                            .update(cx, |view, window, cx| start_create(view, plan, window, cx))
                        {
                            Ok(CreateStep::Done(response)) => Some(response),
                            Ok(CreateStep::WaitingHerdr(wait)) => {
                                state = Some(Park::WaitingHerdr(wait));
                                None
                            }
                            Ok(CreateStep::WaitingKept(wait)) => {
                                state = Some(Park::WaitingKept(wait));
                                None
                            }
                            Err(_) => {
                                Some(Response::error(ErrorCode::NoWindow, "The window closed"))
                            }
                        }
                    }
                },
                Park::WaitingHerdr(mut wait) => {
                    match handle.update(cx, |view, _, cx| poll_herdr(view, &mut wait, cx)) {
                        Ok(Some(response)) => Some(response),
                        Ok(None) => {
                            state = Some(Park::WaitingHerdr(wait));
                            None
                        }
                        Err(_) => Some(Response::error(ErrorCode::NoWindow, "The window closed")),
                    }
                }
                Park::WaitingKept(wait) => {
                    match handle.update(cx, |view, window, cx| poll_kept(view, &wait, window, cx)) {
                        Ok(Some(response)) => Some(response),
                        Ok(None) => {
                            state = Some(Park::WaitingKept(wait));
                            None
                        }
                        Err(_) => Some(Response::error(ErrorCode::NoWindow, "The window closed")),
                    }
                }
            }
        },
        Response::error(
            ErrorCode::Timeout,
            "Timed out creating the space; check Sheprd for status",
        ),
        cx,
    );
}

fn validate(mut args: CreateArgs) -> Result<CreateArgs, Response> {
    if let Some(cwd) = &args.cwd
        && (cwd.is_empty() || cwd.len() > MAX_PATH || cwd.chars().any(char::is_control))
    {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            "Invalid directory path",
        ));
    }
    if let Some(label) = args.label {
        let trimmed = label.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_LABEL || trimmed.chars().any(char::is_control)
        {
            return Err(Response::error(
                ErrorCode::InvalidRequest,
                "Invalid space label",
            ));
        }
        args.label = Some(trimmed.to_owned());
    }
    Ok(args)
}

fn check_local_directory(dir: &str) -> Result<String, Response> {
    crate::control::client::open_directory(Path::new(dir)).map_err(|error| match error {
        crate::Error::Control(crate::control::Error::Rejected { code, message }) => {
            Response::error(code, message)
        }
        other => Response::error(ErrorCode::Failed, other.to_string()),
    })
}

/// Target host and default folder captured when `space create` begins, so a
/// host switch while probing tmux cannot redirect creation to another computer.
struct CapturedTarget {
    endpoint_id: String,
    caller_ws: Option<(Keeper, String)>,
    default_cwd: Option<String>,
}

fn capture_target(
    view: &SheprdWindow,
    caller: &Caller,
) -> Result<(usize, CapturedTarget), Response> {
    let caller_addressed = caller.workspace_id.is_some()
        || caller.terminal_id.is_some()
        || caller.pane_id.is_some()
        || caller.daemon_socket.is_some();
    if caller_addressed {
        let found = find(view, caller)?;
        let keeper = if found.herdr.is_some() {
            Keeper::Herdr1
        } else {
            Keeper::App
        };
        let default_cwd = (!found.workspace.cwd.is_empty()).then_some(found.workspace.cwd);
        let endpoint_id = view.endpoints[found.index].id.clone();
        Ok((
            found.index,
            CapturedTarget {
                endpoint_id,
                caller_ws: Some((keeper, found.workspace.id)),
                default_cwd,
            },
        ))
    } else {
        let Some(endpoint) = view.endpoints.get(view.selected_endpoint) else {
            return Err(not_found("The window has no host"));
        };
        let default_cwd = view
            .front_workspace_cwd()
            .map(|path| path.to_string_lossy().into_owned());
        Ok((
            view.selected_endpoint,
            CapturedTarget {
                endpoint_id: endpoint.id.clone(),
                caller_ws: None,
                default_cwd,
            },
        ))
    }
}

fn prepare_or_probe(
    view: &mut SheprdWindow,
    caller: &Caller,
    args: &CreateArgs,
    cx: &App,
) -> Result<PrepareResult, Response> {
    let (index, target) = capture_target(view, caller)?;
    let caller_ref = target
        .caller_ws
        .as_ref()
        .map(|(keeper, id)| (*keeper, id.as_str()));
    if view.space_needs_tmux_probe(index, args.backend, caller_ref, cx) {
        let endpoint = &view.endpoints[index];
        let check_local_dir = (!endpoint.connection.target.is_remote())
            .then(|| args.cwd.clone())
            .flatten();
        let host = Host::of(&crate::browser::scope(endpoint));
        if let Some(probe) = view.probe_tmux_provider(&host) {
            return Ok(PrepareResult::NeedTmuxProbe {
                host,
                target,
                probe,
                check_local_dir,
            });
        }
        view.core_terminals.record_tmux_state(&host, false);
    }
    let (plan, check_local_dir) = prepare_for_target(view, target, args.clone(), cx)?;
    Ok(PrepareResult::Ready {
        plan,
        check_local_dir,
    })
}

fn prepare_for_target(
    view: &SheprdWindow,
    target: CapturedTarget,
    args: CreateArgs,
    cx: &App,
) -> Result<(Plan, Option<String>), Response> {
    let Some(index) = view
        .endpoints
        .iter()
        .position(|endpoint| endpoint.id == target.endpoint_id)
    else {
        return Err(not_found("The host is no longer in the window"));
    };
    let caller_ref = target
        .caller_ws
        .as_ref()
        .map(|(keeper, id)| (*keeper, id.as_str()));
    let backend = match view.space_backend_for(index, args.backend, caller_ref, cx) {
        Some(backend) => backend,
        None => return Err(unavailable_error(view, index, args.backend)),
    };
    let endpoint = &view.endpoints[index];
    let check_local_dir = (!endpoint.connection.target.is_remote())
        .then(|| args.cwd.clone())
        .flatten();
    let plan = Plan {
        endpoint_id: target.endpoint_id,
        backend,
        explicit: args.backend.is_some(),
        cwd: args.cwd.or(target.default_cwd),
        label: args.label,
        focus: args.focus,
    };
    Ok((plan, check_local_dir))
}

#[cfg(all(test, feature = "tmux"))]
fn prepare(
    view: &SheprdWindow,
    caller: &Caller,
    args: CreateArgs,
    cx: &App,
) -> Result<(Plan, Option<String>), Response> {
    let (_, target) = capture_target(view, caller)?;
    prepare_for_target(view, target, args, cx)
}

fn unavailable_error(
    view: &SheprdWindow,
    index: usize,
    requested: Option<TerminalBackend>,
) -> Response {
    match requested {
        Some(TerminalBackend::Tmux) if !cfg!(feature = "tmux") => Response::error(
            ErrorCode::Unsupported,
            "This build does not include tmux support",
        ),
        Some(TerminalBackend::Tmux) => {
            Response::error(ErrorCode::Unsupported, "tmux is not available on this host")
        }
        Some(TerminalBackend::Core) => Response::error(
            ErrorCode::Unsupported,
            "Herdr 2 (herdr-core) is not available on this host",
        ),
        Some(TerminalBackend::Herdr) => {
            if view.live_at(index).herdr_1_unavailable() {
                Response::error(
                    ErrorCode::Unsupported,
                    "Herdr 1 is not available on this host",
                )
            } else {
                Response::error(ErrorCode::Busy, "Herdr 1 is not connected on this host")
            }
        }
        None => Response::error(
            ErrorCode::Failed,
            "No terminal backend (Herdr 1, Herdr 2, or tmux) is available on this host",
        ),
    }
}

fn start_create(
    view: &mut SheprdWindow,
    plan: Plan,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) -> CreateStep {
    let Some(index) = view
        .endpoints
        .iter()
        .position(|endpoint| endpoint.id == plan.endpoint_id)
    else {
        return CreateStep::Done(not_found("The host is no longer in the window"));
    };
    if plan.backend == TerminalBackend::Herdr {
        return start_herdr_create(view, index, plan);
    }
    match start_kept(view, index, plan, Spawn::default(), window, cx) {
        Ok(wait) => CreateStep::WaitingKept(wait),
        Err(response) => CreateStep::Done(response),
    }
}

fn start_kept(
    view: &mut SheprdWindow,
    index: usize,
    plan: Plan,
    mut spawn: Spawn,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) -> Result<KeptWait, Response> {
    let scope = crate::browser::scope(&view.endpoints[index]);
    let cwd_path = plan.cwd.as_deref().map(PathBuf::from);
    let Some(workspace) =
        view.keep_workspace_in(&scope, plan.label.as_deref(), cwd_path.as_deref(), cx)
    else {
        return Err(Response::error(
            ErrorCode::Failed,
            "Could not keep a new space",
        ));
    };
    let actual_label = view
        .sessions(index)
        .core
        .and_then(|session| session.workspace(&workspace).map(|ws| ws.label.clone()))
        .or_else(|| plan.label.clone())
        .or_else(|| fallback_label(plan.cwd.as_deref()))
        .unwrap_or_else(|| workspace.clone());
    spawn.cwd = cwd_path;
    let Some(rx) = view.start_space_program(
        Purpose::Tab {
            focus: plan.focus,
            group: None,
            scope: scope.clone(),
            workspace: workspace.clone(),
        },
        spawn,
        plan.backend,
        cx,
    ) else {
        view.forget_empty_kept_workspace(&scope, &workspace, window, cx);
        return Err(Response::error(
            ErrorCode::Failed,
            "Could not start a terminal in the new space",
        ));
    };
    Ok(KeptWait {
        rx,
        endpoint_id: plan.endpoint_id,
        scope,
        workspace,
        backend: plan.backend,
        explicit: plan.explicit,
        focus: plan.focus,
        label: actual_label,
        path: plan.cwd,
    })
}

pub(in crate::control::server) fn poll_kept(
    view: &mut SheprdWindow,
    wait: &KeptWait,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) -> Option<Response> {
    let result = match wait.rx.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => {
            Err("Could not start a terminal in the new space".to_owned())
        }
    };
    match result {
        Ok(pane) => {
            if wait.focus {
                let index = view
                    .endpoints
                    .iter()
                    .position(|endpoint| endpoint.id == wait.endpoint_id);
                if index.is_some_and(|index| index != view.selected_endpoint) {
                    let _ = view.select_endpoint(&wait.endpoint_id, cx);
                }
                view.focus_kept_workspace(&wait.workspace, cx);
            }
            if wait.explicit {
                view.record_space_backend(wait.backend, cx);
            }
            Some(Response::Work {
                reply: Reply::Space {
                    space: Box::new(SpaceInfo {
                        host: wait.endpoint_id.clone(),
                        workspace: wait.workspace.clone(),
                        backend: wait.backend,
                        label: wait.label.clone(),
                        path: wait.path.clone(),
                        pane: clean_daemon_field(&pane, MAX_ID),
                    }),
                },
            })
        }
        Err(error) => {
            view.forget_empty_kept_workspace(&wait.scope, &wait.workspace, window, cx);
            Some(Response::error(
                ErrorCode::Failed,
                sanitize_daemon_message(&error, MAX_ERROR),
            ))
        }
    }
}

fn start_herdr_create(view: &mut SheprdWindow, index: usize, plan: Plan) -> CreateStep {
    let live = view.live_at(index);
    if !live.status.is_connected() {
        return CreateStep::Done(Response::error(
            ErrorCode::Busy,
            "Herdr 1 is not connected on this host",
        ));
    }
    if !view.endpoints[index].connection.target.is_remote() && !live.local_daemon_peer {
        return CreateStep::Done(Response::error(
            ErrorCode::Failed,
            "Cannot create a space on an untrusted local daemon",
        ));
    }
    let Some(boot) = live
        .snapshot
        .as_ref()
        .map(|snapshot| snapshot.boot_id.clone())
    else {
        return CreateStep::Done(Response::error(
            ErrorCode::Busy,
            "Herdr 1 has not reported its state yet",
        ));
    };
    if view.creations.waiting_on(&plan.endpoint_id) {
        return CreateStep::Done(Response::error(
            ErrorCode::Busy,
            "Another workspace or worktree creation is already in progress on this host",
        ));
    }
    let mut params = serde_json::json!({
        "focus": plan.focus,
        "trust_repository": false,
    });
    if let Some(cwd) = &plan.cwd {
        params["cwd"] = cwd.clone().into();
    }
    if let Some(label) = &plan.label {
        params["label"] = label.clone().into();
    }
    let generation = view.endpoints[index].generation;
    let inbox = Arc::clone(&view.endpoints[index].connection.inbox);
    let request_id = match view.endpoints[index].connection.request_creation(
        &boot,
        Method::WorkspaceCreate,
        params,
    ) {
        Ok(id) => id,
        Err(crate::Error::CreationBusy | crate::Error::ConnectionBusy) => {
            return CreateStep::Done(Response::error(
                ErrorCode::Busy,
                "Another creation request is already in progress on this host",
            ));
        }
        Err(error) => {
            return CreateStep::Done(Response::error(
                ErrorCode::Failed,
                sanitize_daemon_message(&error.to_string(), MAX_ERROR),
            ));
        }
    };
    let claim = view
        .creations
        .claim_space(plan.endpoint_id.clone(), request_id.clone());
    CreateStep::WaitingHerdr(HerdrWait {
        endpoint_id: plan.endpoint_id,
        generation,
        boot,
        request_id,
        inbox,
        settled: false,
        claim: Some(claim),
        explicit: plan.explicit,
        focus: plan.focus,
        label: plan.label,
        path: plan.cwd,
    })
}

fn poll_herdr(
    view: &mut SheprdWindow,
    wait: &mut HerdrWait,
    cx: &mut Context<SheprdWindow>,
) -> Option<Response> {
    let Some(index) = view
        .endpoints
        .iter()
        .position(|endpoint| endpoint.id == wait.endpoint_id)
    else {
        wait.claim = None;
        return Some(Response::error(
            ErrorCode::Failed,
            "The host left the window while creating the space",
        ));
    };
    let live = view.live_at(index);
    let lost = view.endpoints[index].generation != wait.generation
        || live
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.boot_id != wait.boot);
    if lost {
        wait.claim = None;
        return Some(Response::error(
            ErrorCode::Failed,
            "The Herdr 1 connection restarted while creating the space",
        ));
    }
    let answer = if index == view.selected_endpoint {
        view.take_answer(Answer::Creation, &wait.request_id)
            .or_else(|| {
                view.endpoints[index]
                    .connection
                    .inbox
                    .try_lock()
                    .ok()
                    .and_then(|mut inbox| inbox.take_answer(Answer::Creation, &wait.request_id))
            })
    } else {
        view.endpoints[index]
            .connection
            .inbox
            .try_lock()
            .ok()
            .and_then(|mut inbox| inbox.take_answer(Answer::Creation, &wait.request_id))
    }?;
    wait.settled = true;
    wait.claim = None;
    let response = match answer {
        Ok(value) => value,
        Err(error) => {
            return Some(Response::error(
                ErrorCode::Failed,
                sanitize_daemon_message(&error.to_string(), MAX_ERROR),
            ));
        }
    };
    if let Some(error) = response.get("error").filter(|error| !error.is_null()) {
        let (code, message) = endpoint_error(error);
        let code = sanitize_daemon_message(code, MAX_CODE);
        let message = sanitize_daemon_message(message, MAX_ERROR);
        return Some(Response::error(
            ErrorCode::Failed,
            format!("{code}: {message}"),
        ));
    }
    let Some(parsed) = parse_herdr_created(&response) else {
        return Some(Response::error(
            ErrorCode::Failed,
            "Herdr 1 returned an unexpected reply when creating the space",
        ));
    };
    if wait.focus {
        view.navigate_endpoint(
            &wait.endpoint_id,
            NavigationTarget::Workspace(&parsed.workspace),
            cx,
        );
    }
    if wait.explicit {
        view.record_space_backend(TerminalBackend::Herdr, cx);
    }
    let path = parsed.path.or_else(|| wait.path.clone());
    let label = parsed
        .label
        .or_else(|| wait.label.clone())
        .or_else(|| fallback_label(path.as_deref()))
        .unwrap_or_else(|| parsed.workspace.clone());
    Some(Response::Work {
        reply: Reply::Space {
            space: Box::new(SpaceInfo {
                host: wait.endpoint_id.clone(),
                workspace: parsed.workspace,
                backend: TerminalBackend::Herdr,
                label,
                path,
                pane: parsed.pane,
            }),
        },
    })
}

struct ParsedHerdr {
    workspace: String,
    label: Option<String>,
    path: Option<String>,
    pane: Option<String>,
}

fn clean_daemon_field(text: &str, max_bytes: usize) -> Option<String> {
    (!text.is_empty() && text.len() <= max_bytes && !text.chars().any(char::is_control))
        .then(|| text.to_owned())
}

/// Removes all control characters (including ANSI/OSC/CSI escapes) and bounds
/// length so untrusted daemon diagnostics cannot inject escape sequences into
/// a caller's terminal.
fn sanitize_daemon_message(text: &str, max_bytes: usize) -> String {
    let mut cleaned = String::with_capacity(text.len().min(max_bytes));
    for ch in text.chars() {
        let ch = if matches!(ch, '\n' | '\r' | '\t') {
            ' '
        } else if ch.is_control() {
            continue;
        } else {
            ch
        };
        if cleaned.len() + ch.len_utf8() > max_bytes {
            break;
        }
        cleaned.push(ch);
    }
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Daemon refused the request".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn parse_herdr_created(response: &Value) -> Option<ParsedHerdr> {
    let result = &response["result"];
    if result["type"] != "workspace_created" {
        return None;
    }
    let workspace = result["workspace"]["workspace_id"]
        .as_str()
        .and_then(|id| clean_daemon_field(id, MAX_ID))?;
    let label = result["workspace"]["label"]
        .as_str()
        .and_then(|text| clean_daemon_field(text, MAX_LABEL));
    let path = result["workspace"]["cwd"]
        .as_str()
        .and_then(|text| clean_daemon_field(text, MAX_PATH));
    let pane = result["root_pane"]["pane_id"]
        .as_str()
        .or_else(|| result["workspace"]["tabs"][0]["panes"][0]["pane_id"].as_str())
        .and_then(|id| clean_daemon_field(id, MAX_ID));
    Some(ParsedHerdr {
        workspace,
        label,
        path,
        pane,
    })
}

fn fallback_label(path: Option<&str>) -> Option<String> {
    let path = Path::new(path?);
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| {
            !name.is_empty() && name.len() <= MAX_LABEL && !name.chars().any(char::is_control)
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
