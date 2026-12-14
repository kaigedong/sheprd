//! App-kept worktree commands use the same host-scoped dialogs as the menu.
use super::{
    super::window_for, Source, Watches, find, flows::bring_forward, not_found, selected_workspace,
    socket,
};
use crate::{
    SheprdWindow,
    control::protocol::{
        Caller, ErrorCode, Response,
        work::{Reply, WorktreeInfo},
    },
    core_terminals::Host,
    menu::{KeptAnswer, KeptCreated, KeptNotMade, Page, WorkspaceAction},
};
use gpui::{App, Context, Point, Window};
use std::{
    sync::mpsc::{Receiver, TryRecvError, sync_channel},
    time::Duration,
};

mod target;

pub(super) enum Dialog {
    Create(Create),
    Open,
    Delete,
}

/// What `sheprd worktree create` asks for.
#[derive(Debug, Default)]
pub(super) struct Create {
    pub(super) agent: Option<String>,
    pub(super) prompt: Option<String>,
    pub(super) branch: Option<String>,
    pub(super) backend: Option<sheprd_backend::WorktreeBackend>,
    /// What the new branch starts from: a local branch or `HEAD` for the
    /// dialog; also a remote branch, tag, or commit without it.
    pub(super) base: Option<String>,
    /// A folder of the repository to branch, on the caller's host, instead
    /// of the caller's own workspace's.
    pub(super) cwd: Option<String>,
}

impl Create {
    fn chat(&self, view: &SheprdWindow) -> Result<Option<sheprd_chat_protocol::Agent>, Response> {
        if self.prompt.as_ref().is_some_and(|text| {
            self.agent.is_none() || text.trim().is_empty() || text.len() > 16 * 1024
        }) {
            return Err(Response::error(
                ErrorCode::InvalidRequest,
                "A prompt needs --agent and 1 to 16384 bytes of text",
            ));
        }
        let Some(name) = &self.agent else {
            return Ok(None);
        };
        let agent = name
            .parse::<sheprd_chat_protocol::Agent>()
            .map_err(|_| Response::error(ErrorCode::InvalidRequest, "Unknown chat agent"))?;
        let key = crate::config::chat::host_key(
            &view.endpoints[view.selected_endpoint].connection.target,
        );
        if !view.config.features.acp_chats
            || !view
                .config
                .chat
                .agents_for_host(key.as_deref())
                .allows(agent)
            || self
                .backend
                .is_some_and(|backend| backend != sheprd_backend::WorktreeBackend::CORE)
        {
            return Err(Response::error(
                ErrorCode::Unsupported,
                "Choose an enabled chat agent and the herdr-core backend",
            ));
        }
        Ok(Some(agent))
    }
}

pub(super) fn list<'a>(view: &SheprdWindow, caller: impl Into<Source<'a>>) -> Response {
    let found = match find(view, caller) {
        Ok(found) => found,
        Err(error) => return error,
    };
    let endpoint = &view.endpoints[found.index];
    let sessions = view.sessions(found.index);
    let sharing = crate::shared_checkout::HostSharing::of(&sessions);
    let worktrees = sessions
        .core
        .as_ref()
        .map(|core| {
            core.workspaces
                .iter()
                .filter_map(|workspace| {
                    Some(WorktreeInfo {
                        host: endpoint.id.clone(),
                        workspace: workspace.id.clone(),
                        path: workspace.cwd.clone(),
                        branch: workspace.branch.clone(),
                        linked: workspace.worktree.as_ref()?.linked,
                        shared_checkout: sharing
                            .mark_of(&sessions, sheprd_session::Keeper::App, &workspace.id)
                            .map(|mark| mark.sharing.name().to_owned()),
                    })
                })
                .take(512)
                .collect()
        })
        .unwrap_or_default();
    Response::Work {
        reply: Reply::Worktrees { worktrees },
    }
}

/// The caller's workspace `dialog` may act on, refusing the request as the
/// dialog itself would: opening or deleting from a Herdr 1 workspace, which
/// Herdr's own command does, an invalid branch or base, a disabled backend,
/// or a folder outside Git. Any workspace, whoever keeps it, may create.
fn checked<'a>(
    view: &SheprdWindow,
    caller: impl Into<Source<'a>>,
    dialog: &Dialog,
) -> Result<String, Response> {
    let id = match dialog {
        Dialog::Create(Create { cwd: Some(cwd), .. }) => {
            target::workspace_at(view, selected_workspace(view, caller)?, cwd)?
        }
        _ => selected_workspace(view, caller)?,
    };
    if !matches!(dialog, Dialog::Create(..)) && !view.is_kept_workspace(&id) {
        return Err(Response::error(
            ErrorCode::Unsupported,
            "Use Herdr's worktree command for a Herdr 1 workspace",
        ));
    }
    if let Dialog::Create(Create {
        branch: Some(branch),
        ..
    }) = dialog
        && let Err(error) = crate::worktree::validate_branch(branch)
    {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            error.to_string(),
        ));
    }
    if let Dialog::Create(Create {
        base: Some(base), ..
    }) = dialog
        && base != "HEAD"
        && let Err(error) = crate::worktree::validate_branch(base)
    {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            error.to_string(),
        ));
    }
    if let Dialog::Create(Create {
        backend: Some(backend),
        ..
    }) = dialog
        && ((*backend == sheprd_backend::WorktreeBackend::TMUX && !cfg!(feature = "tmux"))
            || (*backend == sheprd_backend::WorktreeBackend::T3 && !view.config.features.acp_chats))
    {
        return Err(Response::error(
            ErrorCode::Unsupported,
            "This worktree backend is disabled",
        ));
    }
    let sessions = view.sessions(view.selected_endpoint);
    let tree = sessions
        .workspace(&id)
        .and_then(|workspace| workspace.worktree.as_ref());
    let delete = matches!(dialog, Dialog::Delete);
    if tree.is_none() || (delete && tree.is_none_or(|tree| !tree.linked)) {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            "This operation needs a Git checkout; deletion requires a linked worktree",
        ));
    }
    Ok(id)
}

/// A creation without the dialog under way, possibly probing whether tmux is
/// available on the host first, whose caller is answered once its workspace
/// exists, or with the refusal.
#[derive(Debug)]
pub(crate) struct Creating(Option<CreateNowStep>);

/// A creation not yet handed to its backend.
#[derive(Debug)]
pub(super) struct Pending {
    chat: Option<(sheprd_chat_protocol::Agent, Option<String>)>,
    pub(super) endpoint_id: String,
    pub(super) id: String,
    pub(super) keeper: sheprd_session::Keeper,
    pub(super) branch: Option<String>,
    pub(super) backend: Option<sheprd_backend::WorktreeBackend>,
    pub(super) base: Option<String>,
}

#[derive(Debug)]
struct Probe {
    host: Host,
    pending: Pending,
}

#[derive(Debug)]
enum CreateNowStep {
    Creating(KeptAnswer),
    /// Reading `--base` in the repository on its host.
    Resolving {
        rx: Receiver<target::Resolved>,
        pending: Pending,
    },
    Probing {
        rx: Receiver<bool>,
        probe: Probe,
    },
}

/// What a background step of a creation found.
enum Advance {
    Resolved(Pending, target::Resolved),
    Probed(Probe, bool),
}

impl Creating {
    /// Follows `answer`, which the creation's landing tells.
    #[cfg(all(test, unix))]
    pub(crate) fn new(answer: KeptAnswer) -> Self {
        Self(Some(CreateNowStep::Creating(answer)))
    }

    /// The caller's answer, once the creation ended; told once.
    #[cfg(all(test, unix))]
    pub(crate) fn answer(&self) -> Option<Response> {
        match self.0.as_ref() {
            Some(CreateNowStep::Creating(answer)) => answer.take().map(created),
            _ => None,
        }
    }

    /// [`Self::answer`] as a remote caller's reply label holds it.
    #[cfg(all(test, unix))]
    pub(crate) fn reply(&self) -> Option<String> {
        self.answer()
            .map(|response| crate::remote_work::encode(&response))
    }

    /// Advances the creation and returns its encoded remote reply once it ends.
    pub(crate) fn poll_reply(
        &mut self,
        view: &mut SheprdWindow,
        cx: &mut Context<SheprdWindow>,
    ) -> Option<String> {
        self.poll_with(|advance| advance_creation(view, advance, cx))
            .map(|response| crate::remote_work::encode(&response))
    }

    fn poll_with(
        &mut self,
        start: impl FnOnce(Advance) -> Result<CreateNowStep, Response>,
    ) -> Option<Response> {
        let current = self.0.take()?;
        match current {
            CreateNowStep::Creating(answer) => match answer.take() {
                Some(result) => Some(created(result)),
                None => {
                    self.0 = Some(CreateNowStep::Creating(answer));
                    None
                }
            },
            CreateNowStep::Resolving { rx, pending } => match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    self.0 = Some(CreateNowStep::Resolving { rx, pending });
                    None
                }
                Err(TryRecvError::Disconnected) => Some(Response::error(
                    ErrorCode::Failed,
                    "Could not read --base in the repository",
                )),
                Ok(resolved) => self.advance(start(Advance::Resolved(pending, resolved))),
            },
            CreateNowStep::Probing { rx, probe } => match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    self.0 = Some(CreateNowStep::Probing { rx, probe });
                    None
                }
                Err(TryRecvError::Disconnected) => Some(Response::error(
                    ErrorCode::Failed,
                    "Could not check tmux availability on this host",
                )),
                Ok(tmux_ok) => self.advance(start(Advance::Probed(probe, tmux_ok))),
            },
        }
    }
}

impl Creating {
    /// Keeps the creation's next step, or ends it with a refusal.
    fn advance(&mut self, next: Result<CreateNowStep, Response>) -> Option<Response> {
        match next {
            Ok(step) => {
                self.0 = Some(step);
                None
            }
            Err(response) => Some(response),
        }
    }
}

/// The creation's next step once a background one is done, on the host the
/// window still shows.
fn advance_creation(
    view: &mut SheprdWindow,
    advance: Advance,
    cx: &mut Context<SheprdWindow>,
) -> Result<CreateNowStep, Response> {
    let endpoint_id = match &advance {
        Advance::Resolved(pending, _) => &pending.endpoint_id,
        Advance::Probed(probe, _) => &probe.pending.endpoint_id,
    };
    let shown = view
        .endpoints
        .get(view.selected_endpoint)
        .is_some_and(|endpoint| endpoint.id == *endpoint_id);
    if let Advance::Probed(probe, tmux_ok) = &advance {
        view.core_terminals.record_tmux_state(&probe.host, *tmux_ok);
    }
    if !shown {
        return Err(not_found("The workspace's host is no longer selected"));
    }
    match advance {
        Advance::Resolved(mut pending, resolved) => {
            pending.base = Some(resolved?);
            prepare(view, pending, cx)
        }
        Advance::Probed(probe, _) => {
            let backend = view.cli_worktree_backend(probe.pending.keeper, cx);
            let pending = probe.pending;
            start_worktree_create(
                view,
                &pending.id,
                pending.branch,
                pending.base.as_deref(),
                backend,
                cx,
            )
            .map(CreateNowStep::Creating)
        }
    }
}

fn start_worktree_create(
    view: &mut SheprdWindow,
    id: &str,
    branch: Option<String>,
    base: Option<&str>,
    backend: sheprd_backend::WorktreeBackend,
    cx: &mut Context<SheprdWindow>,
) -> Result<KeptAnswer, Response> {
    let answer = KeptAnswer::default();
    let told = answer.clone();
    let made = if backend == sheprd_backend::WorktreeBackend::HERDR {
        view.create_herdr_worktree_now(id, branch, base, told)
    } else {
        view.create_kept_worktree_now(id, branch, base, Some(backend), told, cx)
    };
    match made {
        Ok(()) => Ok(answer),
        Err(error @ crate::Error::InvalidBranchName) => Err(Response::error(
            ErrorCode::InvalidRequest,
            error.to_string(),
        )),
        Err(error) => Err(Response::error(ErrorCode::Failed, error.to_string())),
    }
}

/// Starts creating a worktree of the caller's workspace without the dialog,
/// on any backend (Herdr 1's daemon for Herdr 1, Git for the others), probing
/// tmux first when needed, or refuses as the dialog would.
pub(super) fn start_now<'a>(
    view: &mut SheprdWindow,
    caller: impl Into<Source<'a>>,
    dialog: Dialog,
    cx: &mut Context<SheprdWindow>,
) -> Result<Creating, Response> {
    let id = checked(view, caller, &dialog)?;
    let Dialog::Create(create) = dialog else {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            "Only a creation runs at once",
        ));
    };
    let keeper = view
        .sessions(view.selected_endpoint)
        .workspace(&id)
        .map_or(sheprd_session::Keeper::App, |workspace| workspace.keeper);
    let agent = create.chat(view)?;
    let pending = Pending {
        chat: agent.map(|agent| (agent, create.prompt)),
        endpoint_id: view.endpoints[view.selected_endpoint].id.clone(),
        id,
        keeper,
        branch: create.branch,
        backend: create.backend,
        base: create.base,
    };
    // A base other than `HEAD` is read in the repository first, so a remote
    // branch, tag, or commit works and a missing one is named clearly.
    let step = match pending.base.as_deref() {
        Some(base) if base != "HEAD" => {
            let rx = target::resolve(view, &pending.id, base)?;
            CreateNowStep::Resolving { rx, pending }
        }
        _ => prepare(view, pending, cx)?,
    };
    Ok(Creating(Some(step)))
}

/// Starts `pending` on its backend, probing whether tmux is available on
/// the host first when the backend depends on it.
fn prepare(
    view: &mut SheprdWindow,
    pending: Pending,
    cx: &mut Context<SheprdWindow>,
) -> Result<CreateNowStep, Response> {
    if let Some((agent, prompt)) = pending.chat {
        let answer = view
            .create_chat_worktree(
                &pending.id,
                pending.branch,
                pending.base.as_deref(),
                agent,
                prompt,
                cx,
            )
            .map_err(|message| Response::error(ErrorCode::Failed, message))?;
        return Ok(CreateNowStep::Creating(answer));
    }
    if pending.backend.is_none() && view.cli_worktree_needs_tmux_probe(pending.keeper, cx) {
        let endpoint = &view.endpoints[view.selected_endpoint];
        let host = Host::of(&crate::browser::scope(endpoint));
        if let Some(probe) = view.probe_tmux_provider(&host) {
            let (send, rx) = sync_channel(1);
            return match std::thread::Builder::new()
                .name("worktree-tmux-probe".into())
                .spawn(move || {
                    let _ = send.send(probe());
                }) {
                Ok(_) => Ok(CreateNowStep::Probing {
                    rx,
                    probe: Probe { host, pending },
                }),
                Err(error) => {
                    tracing::warn!(%error, "Could not start the worktree tmux probe");
                    Err(Response::error(
                        ErrorCode::Failed,
                        "Could not check tmux availability on this host",
                    ))
                }
            };
        }
        view.core_terminals.record_tmux_state(&host, false);
    }
    let backend = pending
        .backend
        .unwrap_or_else(|| view.cli_worktree_backend(pending.keeper, cx));
    start_worktree_create(
        view,
        &pending.id,
        pending.branch,
        pending.base.as_deref(),
        backend,
        cx,
    )
    .map(CreateNowStep::Creating)
}

/// Creates a worktree of the caller's workspace at once, without the
/// dialog, on any backend: Herdr 1's daemon makes a Herdr 1 one, Git the
/// others, which the app keeps a workspace for. Answers once its workspace
/// exists, or with the refusal.
pub(super) fn create_now(
    caller: Caller,
    dialog: Dialog,
    incoming: socket::Incoming,
    watches: &mut Watches,
    wait_seconds: u64,
    cx: &mut App,
) {
    let handle = match window_for(&caller, cx) {
        Ok(handle) => handle,
        Err(response) => {
            incoming.respond(response);
            return;
        }
    };
    let mut creating = match handle.update(cx, |view, _, cx| start_now(view, &caller, dialog, cx)) {
        Ok(Ok(creating)) => creating,
        Ok(Err(response)) => {
            incoming.respond(response);
            return;
        }
        Err(_) => {
            incoming.respond(Response::error(ErrorCode::NoWindow, "The window closed"));
            return;
        }
    };
    watches.add(
        incoming,
        Duration::from_secs(wait_seconds),
        move |cx| {
            creating.poll_with(|advance| {
                match handle.update(cx, |view, _, cx| advance_creation(view, advance, cx)) {
                    Ok(result) => result,
                    Err(_) => Err(Response::error(ErrorCode::NoWindow, "The window closed")),
                }
            })
        },
        Response::error(
            ErrorCode::Timeout,
            "The worktree was not made in time; Sheprd shows what happened",
        ),
        cx,
    );
}

/// How a creation without the dialog ended, for its caller.
fn created(result: Result<KeptCreated, KeptNotMade>) -> Response {
    match result {
        Ok(created) => Response::Work {
            reply: Reply::Worktrees {
                worktrees: vec![WorktreeInfo {
                    host: created.host,
                    workspace: created.workspace,
                    path: created.path,
                    branch: Some(created.branch),
                    linked: true,
                    shared_checkout: None,
                }],
            },
        },
        Err(KeptNotMade::Refused(message)) => Response::error(ErrorCode::Failed, message),
        Err(KeptNotMade::Unkept { path }) => Response::error(
            ErrorCode::Failed,
            format!("Made {path}, but could not keep a workspace for it"),
        ),
    }
}

pub(super) fn dialog<'a>(
    view: &mut SheprdWindow,
    caller: impl Into<Source<'a>>,
    dialog: Dialog,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) -> Response {
    let id = match checked(view, caller, &dialog) {
        Ok(id) => id,
        Err(error) => return error,
    };
    let delete = matches!(dialog, Dialog::Delete);
    let action = if delete {
        WorkspaceAction::DeleteWorktree
    } else {
        WorkspaceAction::NewWorktree
    };
    let agent = match &dialog {
        Dialog::Create(create) => match create.chat(view) {
            Ok(agent) => agent,
            Err(error) => return error,
        },
        _ => None,
    };
    if !delete && view.menu.standalone_session().is_some() {
        return Response::error(ErrorCode::Failed, "A New worktree draft is already open");
    }
    view.open_workspace_dialog_for(&id, action, Point::default(), window, cx);
    if view.menu.page != Some(Page::Dialog(action)) && (delete || !view.luau_new_worktree_open()) {
        view.dismiss_menu(window, cx);
        return Response::error(ErrorCode::Failed, "The worktree dialog did not open");
    }
    if !delete {
        return view.with_worktree(|view| fill_dialog(view, dialog, agent, window, cx));
    }
    bring_forward(window, cx);
    Response::done("Opened the worktree dialog; review and confirm in Sheprd")
}

fn fill_dialog(
    view: &mut SheprdWindow,
    dialog: Dialog,
    agent: Option<sheprd_chat_protocol::Agent>,
    window: &mut Window,
    cx: &mut Context<SheprdWindow>,
) -> Response {
    match dialog {
        Dialog::Create(Create {
            branch,
            backend,
            base,
            prompt,
            ..
        }) => {
            if let Some(agent) = agent {
                let Some(picker) = &mut view.menu.landing else {
                    view.dismiss_menu(window, cx);
                    return Response::error(
                        ErrorCode::Unsupported,
                        "Chat is unavailable in this worktree dialog",
                    );
                };
                picker.chosen = crate::worktree_landing::Landing::Chat(agent);
            }
            if let Some(form) = &mut view.menu.worktree {
                form.backend = if agent.is_some() {
                    Some(sheprd_backend::WorktreeBackend::CORE)
                } else {
                    backend
                };
                if let Some(prompt) = prompt {
                    form.prompt
                        .update(cx, |input, cx| input.set_text_at(&prompt, prompt.len(), cx));
                }
                if let Some(missing) = base.and_then(|base| form.base.want(base)) {
                    view.menu.error =
                        Some(crate::i18n::fl!("worktree-base-missing", branch = missing));
                }
            }
            if let (Some(input), Some(branch)) = (&mut view.menu.input, branch) {
                *input = crate::dialog_input::DialogInput::branch(branch);
            }
        }
        Dialog::Open => view.show_existing_worktrees(window, cx),
        _ => {}
    }
    bring_forward(window, cx);
    Response::done("Opened the worktree dialog; review and confirm in Sheprd")
}
