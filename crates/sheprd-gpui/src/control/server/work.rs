//! `notes`, `progress`, `worktree`, `space list`, `space close`, `space closed`, `checkpoint restore`,
//! `scripts`, `teleport`, and `fan-out`.
//!
//! Every command acts on the caller's checkout: the workspace of the caller's
//! pane on the caller's daemon, else the workspace the window focuses. A
//! checkout is named by endpoint, repository (Git common directory), and
//! branch, never by workspace ID, which does not survive a daemon restart.
//! Flows that change things for real only open the app's own dialog, already
//! pointed at that checkout; the user confirms them there.
mod close;
mod closed;
mod flows;
mod mute;
mod notes;
mod progress;
mod remote;
pub(super) mod spaces;
#[cfg(test)]
mod tests;
mod worktrees;

pub(super) use flows::bring_forward;
pub(crate) use remote::Served as RemoteServed;
pub(crate) use worktrees::Creating as RemoteCreation;

use super::{Watches, in_free_window, in_window, not_found, socket, target};
use crate::{
    SheprdWindow,
    control::protocol::{Call, Caller, ErrorCode, Response, work::WorkOp},
};
use gpui::App;
use sheprd_client::protocol::ClientShellSnapshot;

pub(super) fn serve(
    call: Call<WorkOp>,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let Call { caller, op } = call;
    if let WorkOp::Tabs {} = op {
        incoming.respond(super::tabs::finished::list_local_workspace(
            &caller, false, cx,
        ));
        return;
    }
    let wait = op.wait_seconds();
    if let WorkOp::KeptCreate {
        agent,
        prompt,
        branch,
        backend,
        base,
        cwd,
        yes: true,
    } = op
    {
        let dialog = worktrees::Dialog::Create(worktrees::Create {
            agent,
            prompt,
            branch,
            backend,
            base,
            cwd,
        });
        worktrees::create_now(caller, dialog, incoming, watches, wait, cx);
        return;
    }
    if let WorkOp::CloseFinishedTabs { ids, dry_run } = op {
        super::tabs::finished::close_finished_local(caller, ids, dry_run, incoming, watches, cx);
        return;
    }
    if let WorkOp::SpaceCreate {
        cwd,
        label,
        backend,
        focus,
    } = op
    {
        spaces::create(
            caller,
            spaces::CreateArgs {
                cwd,
                label,
                backend,
                focus,
            },
            incoming,
            watches,
            cx,
        );
        return;
    }
    if let WorkOp::SpaceClose {
        ids,
        force,
        dry_run,
    } = op
    {
        incoming.respond(close::close(&caller, &ids, force, dry_run, cx));
        return;
    }
    let ask = match op {
        WorkOp::ClosedList { filter } => closed::Ask::List(filter),
        WorkOp::ClosedForget(forget) => closed::Ask::Forget(forget),
        op => return serve_now(caller, op, incoming, cx),
    };
    closed::serve(caller, ask, incoming, watches, cx);
}

/// Requests answered at once, without parking.
fn serve_now(caller: Caller, op: WorkOp, incoming: socket::Incoming, cx: &mut App) {
    let response = match op {
        WorkOp::Tabs {}
        | WorkOp::CloseFinishedTabs { .. }
        | WorkOp::ClosedList { .. }
        | WorkOp::ClosedForget(_)
        | WorkOp::SpaceCreate { .. }
        | WorkOp::SpaceClose { .. }
        | WorkOp::KeptCreate { yes: true, .. } => unreachable!(),
        WorkOp::ProjectGroups {} => in_window(&caller, cx, |view, _, cx| {
            let found = match find(view, &caller) {
                Ok(found) => found,
                Err(error) => return error,
            };
            let endpoint = &view.endpoints[found.index];
            #[cfg(feature = "moonframe")]
            if endpoint.id == crate::endpoint::LOCAL
                && !endpoint.connection.target.is_remote()
                && let Some(groups) =
                    cx.try_global::<crate::sidebar::hosted::project_groups::Groups>()
            {
                use crate::control::protocol::work::{ProjectGroupInfo, Reply};
                return Response::Work {
                    reply: Reply::ProjectGroups {
                        groups: groups
                            .entries()
                            .iter()
                            .map(|group| ProjectGroupInfo {
                                id: group.id.to_string(),
                                name: group.name.clone(),
                                folded: group.folded,
                            })
                            .collect(),
                    },
                };
            }
            #[cfg(not(feature = "moonframe"))]
            let _ = (endpoint, cx);
            Response::error(
                ErrorCode::Unsupported,
                "Project groups belong to the local Moonframe desktop",
            )
        }),
        WorkOp::KeptList {} => in_window(&caller, cx, |view, _, _| worktrees::list(view, &caller)),
        WorkOp::SpaceList {} => {
            in_window(&caller, cx, |view, _, cx| close::list(view, &caller, cx))
        }
        WorkOp::KeptCreate {
            agent,
            prompt,
            branch,
            backend,
            base,
            cwd,
            yes: false,
        } => in_free_window(&caller, cx, |view, window, cx| {
            worktrees::dialog(
                view,
                &caller,
                worktrees::Dialog::Create(worktrees::Create {
                    agent,
                    prompt,
                    branch,
                    backend,
                    base,
                    cwd,
                }),
                window,
                cx,
            )
        }),
        WorkOp::KeptOpen {} => in_free_window(&caller, cx, |view, window, cx| {
            worktrees::dialog(view, &caller, worktrees::Dialog::Open, window, cx)
        }),
        WorkOp::KeptDelete {} => in_free_window(&caller, cx, |view, window, cx| {
            worktrees::dialog(view, &caller, worktrees::Dialog::Delete, window, cx)
        }),
        WorkOp::Notes => notes::list(cx),
        WorkOp::Note => notes::get(&caller, cx),
        WorkOp::SetNote { text } => notes::set(&caller, &text, cx),
        WorkOp::MuteStatus => in_window(&caller, cx, |view, _, cx| mute::status(view, &caller, cx)),
        WorkOp::Mute { muted } => in_window(&caller, cx, |view, _, cx| {
            mute::set(view, &caller, muted, cx)
        }),
        WorkOp::ProgressStatus => in_window(&caller, cx, |view, _, cx| {
            progress::status(view, &caller, cx)
        }),
        WorkOp::SetProgress { progress } => in_window(&caller, cx, |view, _, cx| {
            progress::set(view, &caller, progress, cx)
        }),
        WorkOp::Restore { id } => in_free_window(&caller, cx, |view, window, cx| {
            flows::restore(view, &caller, id, window, cx)
        }),
        WorkOp::Script { kind } => in_window(&caller, cx, |view, _, cx| {
            flows::script(view, &caller, kind, cx)
        }),
        WorkOp::Teleport { host } => in_free_window(&caller, cx, |view, window, cx| {
            flows::teleport(view, &caller, &host, window, cx)
        }),
        WorkOp::FanOut(request) => in_free_window(&caller, cx, |view, window, cx| {
            flows::fan_out(view, &caller, request, window, cx)
        }),
    };
    incoming.respond(response);
}

/// The caller's workspace as one window shows it.
pub(super) struct Found<'a> {
    /// The endpoint showing it, by index into the window's endpoints.
    pub index: usize,
    /// The workspace as the session model has it, whichever keeps it.
    pub workspace: sheprd_session::Workspace,
    /// Herdr 1's state of it; `None` for a workspace the app keeps.
    pub herdr: Option<Herdr<'a>>,
}

/// A workspace as Herdr 1's snapshot holds it.
pub(super) struct Herdr<'a> {
    pub snapshot: &'a ClientShellSnapshot,
}

/// A local socket caller, or a workspace derived from a remote terminal's
/// authoritative host and driven tab. Remote JSON never constructs this.
#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    Local(&'a Caller),
    Remote {
        index: usize,
        scope: &'a crate::browser::Scope,
        workspace: &'a str,
    },
}

impl<'a> From<&'a Caller> for Source<'a> {
    fn from(caller: &'a Caller) -> Self {
        Self::Local(caller)
    }
}

/// Finds the caller's workspace in `view`: on the caller's own daemon only
/// when it names one, else on any endpoint showing a workspace of that ID. A
/// caller in a herdr-core terminal is in the workspace of the tab holding
/// it: Herdr 1's, or one the app keeps for Herdr 2.
pub(super) fn find<'a, 'b>(
    view: &'a SheprdWindow,
    caller: impl Into<Source<'b>>,
) -> Result<Found<'a>, Response> {
    let caller = match caller.into() {
        Source::Local(caller) => caller,
        Source::Remote {
            index,
            scope,
            workspace,
        } => {
            if view
                .endpoints
                .get(index)
                .is_none_or(|endpoint| crate::browser::scope(endpoint) != *scope)
            {
                return Err(not_found("The caller's host changed"));
            }
            let workspace = view
                .sessions(index)
                .core
                .and_then(|core| core.workspace(workspace).cloned())
                .ok_or_else(|| not_found("The caller's workspace is no longer kept"))?;
            return Ok(Found {
                index,
                workspace,
                herdr: None,
            });
        }
    };
    let target = target(caller);
    let focused_kept = (target.workspace.is_none()
        && target.terminal.is_none()
        && target.pane.is_none()
        && target.daemon.is_none())
    .then(|| {
        view.kept_in_front()
            .map(|id| (view.selected_endpoint, id.to_owned()))
    })
    .flatten();
    let (index, id) = focused_kept
        .or_else(|| {
            target
                .strictness()
                .iter()
                .find_map(|strict| view.control_target(&target, *strict))
        })
        .ok_or_else(|| match &caller.workspace_id {
            Some(id) => Response::error(
                ErrorCode::WorkspaceNotFound,
                format!("No window shows workspace {id}"),
            ),
            None => not_found("The window shows no workspace"),
        })?;
    let sessions = view.sessions(index);
    if let Some(kept) = sessions.core.as_ref().and_then(|core| core.workspace(&id)) {
        return Ok(Found {
            index,
            workspace: kept.clone(),
            herdr: None,
        });
    }
    let live = if index == view.selected_endpoint {
        &view.live
    } else {
        &view.endpoints[index].live
    };
    // A herdr-core terminal outside every workspace, as one in a tab
    // another window placed, has none of Herdr's state.
    let unsupported = || {
        let terminal = caller
            .terminal_id
            .as_deref()
            .filter(|_| caller.workspace_id.is_none())?;
        Some(Response::error(
            ErrorCode::Unsupported,
            format!("herdr-core terminal {terminal} is in no workspace this window keeps"),
        ))
    };
    let snapshot = live.snapshot.as_deref().ok_or_else(|| {
        unsupported().unwrap_or_else(|| not_found("The window has no state from that host yet"))
    })?;
    if !snapshot
        .workspaces
        .iter()
        .any(|workspace| workspace.workspace_id == id)
    {
        return Err(
            unsupported().unwrap_or_else(|| not_found(format!("No window shows workspace {id}")))
        );
    }
    let session = sessions
        .herdr_1
        .as_ref()
        .and_then(|session| session.workspace(&id))
        .cloned()
        .ok_or_else(|| not_found(format!("No window shows workspace {id}")))?;
    Ok(Found {
        index,
        workspace: session,
        herdr: Some(Herdr { snapshot }),
    })
}

/// The caller's workspace ID, when it is on the window's selected host:
/// dialogs act through that host alone, and a Herdr 1 workspace only while
/// its daemon is connected.
pub(super) fn selected_workspace<'a>(
    view: &SheprdWindow,
    caller: impl Into<Source<'a>>,
) -> Result<String, Response> {
    let found = find(view, caller)?;
    if found.index != view.selected_endpoint {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            format!(
                "Workspace {} is on host {}, which the window is not showing; select it first",
                found.workspace.id, view.endpoints[found.index].label
            ),
        ));
    }
    if found.herdr.is_some() && !view.live.status.is_connected() {
        return Err(Response::error(
            ErrorCode::Busy,
            "Sheprd is not connected to that host right now",
        ));
    }
    Ok(found.workspace.id)
}

/// The repository a workspace's checkout belongs to, for messages.
pub(super) fn repository(workspace: &sheprd_session::Workspace) -> &str {
    workspace
        .worktree
        .as_ref()
        .map_or(workspace.label.as_str(), |tree| tree.label.as_str())
}
