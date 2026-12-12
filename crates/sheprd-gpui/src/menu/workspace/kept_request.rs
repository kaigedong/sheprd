//! A new worktree of a kept workspace asked for from the command line
//! (`sheprd worktree create --yes`): created at once, without the dialog,
//! through the same Git work and landing the dialog's Create button uses,
//! but leaving the person's workspace in front.

use super::{
    Source, WorkspaceTarget,
    kept_worktrees::{Ask, CheckoutRequest, Landing},
};
use crate::{SheprdWindow, menu::worktree_backend::Backend};
use gpui::{App, Context};
use std::{cell::RefCell, path::Path, rc::Rc};

/// A worktree made and kept as a workspace for a command-line request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Created {
    /// The device it was made on.
    pub(crate) host: String,
    /// The kept workspace opened for it.
    pub(crate) workspace: String,
    pub(crate) path: String,
    pub(crate) branch: String,
}

/// Why a command-line creation made no workspace, for the caller to word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NotMade {
    /// Git refused, in its own words.
    Refused(String),
    /// Git made the checkout at `path`, but no workspace could be kept for
    /// it, as when its host was removed meanwhile.
    Unkept { path: String },
}

/// Where a command-line creation reports how it ended, once Git and the
/// landing are done: what it made, or why it did not.
#[derive(Clone, Debug, Default)]
pub(crate) struct Answer {
    result: Rc<RefCell<Option<Result<Created, NotMade>>>>,
    for_chat: bool,
    setup: Rc<RefCell<Option<crate::worktree_scripts::Launch>>>,
}

impl Answer {
    /// The caller will start a tracked chat as the workspace's first tab.
    pub(crate) fn for_chat() -> Self {
        Self {
            for_chat: true,
            ..Self::default()
        }
    }

    pub(crate) fn take_setup(&self) -> Option<crate::worktree_scripts::Launch> {
        self.setup.borrow_mut().take()
    }

    /// How the creation ended, once it has; taken, so it is told once.
    pub(crate) fn take(&self) -> Option<Result<Created, NotMade>> {
        self.result.borrow_mut().take()
    }

    pub(crate) fn tell(&self, result: Result<Created, NotMade>) {
        *self.result.borrow_mut() = Some(result);
    }
}

/// A command-line creation in flight: who hears how it ended, and the
/// branch it asked for, which an existing checkout of it keeps.
#[derive(Clone, Debug)]
pub(in crate::menu) struct Asked {
    answer: Answer,
    branch: String,
}

impl Asked {
    pub(super) fn for_chat(&self) -> bool {
        self.answer.for_chat
    }

    pub(super) fn hand_off_setup(&self, launch: crate::worktree_scripts::Launch) {
        *self.answer.setup.borrow_mut() = Some(launch);
    }

    pub(in crate::menu) fn for_branch(answer: Answer, branch: String) -> Self {
        Self { answer, branch }
    }

    /// Tells the command line the checkout at `path` is workspace
    /// `workspace` on host `host`.
    pub(in crate::menu) fn made(self, host: &str, workspace: &str, path: &str) {
        self.answer.tell(Ok(Created {
            host: host.to_owned(),
            workspace: workspace.to_owned(),
            path: path.to_owned(),
            branch: self.branch,
        }));
    }

    /// Tells the command line nothing was made, in `reason`'s words.
    pub(in crate::menu) fn refused(self, reason: String) {
        self.answer.tell(Err(NotMade::Refused(reason)));
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
impl Asked {
    pub(in crate::menu) fn new(answer: Answer, branch: &str) -> Self {
        Self {
            answer,
            branch: branch.to_owned(),
        }
    }
}

/// What a command-line creation asks Git for: `branch` from `base`, or
/// without one from where the dialog would start. `base` is `HEAD`, a local
/// branch by its name or full ref, or a commit's full id, as
/// [`sheprd_remote::work::resolve_base`] reads a remote branch or tag.
pub(super) fn cli_ask(
    target: &WorkspaceTarget,
    branch: String,
    base: Option<&str>,
) -> crate::Result<Ask> {
    crate::worktree::validate_branch(&branch)?;
    let base = match base {
        Some("HEAD") => "HEAD".to_owned(),
        Some(base) if is_commit_id(base) => base.to_owned(),
        Some(base) => {
            let name = base.strip_prefix("refs/heads/").unwrap_or(base);
            crate::worktree::validate_branch(name)?;
            format!("refs/heads/{name}")
        }
        None => target.base_ref()?,
    };
    Ok(Ask::Create {
        branch,
        base,
        label: None,
    })
}

/// A full SHA-1 or SHA-256 commit id, as Git prints one.
fn is_commit_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64)
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

impl SheprdWindow {
    /// Makes a new worktree of the kept workspace `id` on the shown host,
    /// with `branch` (else a generated one) from `base`, landing it in a
    /// shell of a new workspace kept in the background. `answer` is told
    /// how it ended. A refusal before Git runs is returned instead.
    pub(crate) fn create_kept_worktree_now(
        &mut self,
        id: &str,
        branch: Option<String>,
        base: Option<&str>,
        backend: Option<Backend>,
        answer: Answer,
        cx: &mut Context<Self>,
    ) -> crate::Result<()> {
        // A Herdr 1 workspace's checkout is branched the same way: Git makes
        // it, and the app keeps the new workspace for the chosen backend.
        let workspace = self
            .sessions(self.selected_endpoint)
            .workspace(id)
            .cloned()
            .ok_or(crate::Error::StaleWorkspace)?;
        // A Herdr 1 workspace's folder is the daemon's word: on this
        // computer, Git runs there only for the daemon it trusts.
        if workspace.keeper == sheprd_session::Keeper::Herdr1
            && !self.selected_is_remote()
            && !self.live.local_daemon_peer
        {
            return Err(sheprd_github::pull_request::Error::UntrustedEndpoint.into());
        }
        let target = WorkspaceTarget::kept(&workspace);
        let Source::Directory(checkout) = &target.source else {
            return Err(crate::Error::StaleWorkspace);
        };
        let branch = branch.unwrap_or_else(crate::worktree::proposed_branch);
        let ask = cli_ask(&target, branch.clone(), base)?;
        let endpoint = &self.endpoints[self.selected_endpoint];
        let fence = (self.selection_epoch, endpoint.generation);
        let landing = Landing {
            label: None,
            chosen: None,
            prompt: None,
            backend: Some(backend.unwrap_or_else(|| self.kept_worktree_backend())),
            group: target.worktree.as_ref().map(|tree| tree.key.clone()),
            repo: target.worktree.as_ref().map(|tree| tree.label.clone()),
            endpoint: endpoint.id.clone(),
            target: endpoint.connection.target.clone(),
            note: None,
            notice: None,
            setup: self.kept_setup_launch_for(&target, fence).map(|launch| {
                Box::new(crate::worktree_scripts::Launch {
                    focus: false,
                    ..launch
                })
            }),
            focus: false,
            answer: Some(Asked { answer, branch }),
        };
        let request = CheckoutRequest {
            checkout: checkout.clone(),
            ask,
            remote: None,
            landing,
        };
        // Never the dialog's creation, so its result never lands in a dialog.
        let tag = format!("kept-cli-{}", uuid::Uuid::new_v4().simple());
        self.start_kept_checkout(tag, request, cx);
        Ok(())
    }

    /// Tells `asked` how its creation ended: Git's refusal, or the checkout
    /// at `path` on `endpoint` once a workspace is kept for it.
    pub(in crate::menu) fn tell_cli_creation(
        &self,
        asked: Asked,
        endpoint: &str,
        made: crate::Result<String>,
        cx: &App,
    ) {
        let told = made
            .map_err(|error| NotMade::Refused(error.to_string()))
            .and_then(|path| {
                let Some(workspace) = self
                    .endpoints
                    .iter()
                    .find(|known| known.id == endpoint)
                    .and_then(|known| {
                        self.kept_workspace_in(&crate::browser::scope(known), Path::new(&path), cx)
                    })
                else {
                    return Err(NotMade::Unkept { path });
                };
                Ok(Created {
                    host: endpoint.to_owned(),
                    workspace,
                    path,
                    branch: asked.branch,
                })
            });
        asked.answer.tell(told);
    }
}

#[cfg(test)]
mod tests;
