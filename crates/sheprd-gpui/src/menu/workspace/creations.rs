//! Worktrees Herdr 1 creates in the background. The New worktree dialog
//! closes as soon as it has asked; each creation then shows in the sidebar,
//! under the workspace it was asked from, until its workspace is listed or
//! it fails.
//!
//! Herdr 1 answers `worktree.create` only once `git worktree add` has
//! finished, which takes seconds on a large repository or a busy machine.
//! The request asks Herdr to leave its focus alone, so typing carries on
//! wherever the user is, and this window moves to the new checkout only if
//! the user is still where they asked from.

mod answer;
mod row;
#[cfg(test)]
mod tests;

use super::{WorkspaceTarget, reuse};
use crate::{SheprdWindow, i18n::fl, menu::WorkspaceAction, worktree_landing::Launch};
use gpui::{Context, Window};
use sheprd_client::Method;
use std::time::{Duration, Instant};

/// How long a created workspace may take to reach the snapshot before its
/// row stops waiting for it.
const LISTING_GRACE: Duration = Duration::from_secs(15);

/// The window's creations, oldest first.
#[derive(Default)]
pub(crate) struct Creations {
    items: Vec<Creation>,
    next: u64,
    /// A creation went to the background from a path with no window, so the
    /// dialog it came from closes on the next poll.
    dismiss: bool,
    /// Active Herdr 1 `sheprd space create` waits sharing the connection's
    /// creation slot, released automatically when their guard drops.
    space_waits: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
}

/// RAII claim on a host's Herdr 1 creation slot for an in-flight `space create`.
pub(crate) struct SpaceCreationClaim {
    waits: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
    endpoint_id: String,
    request_id: String,
}

impl Drop for SpaceCreationClaim {
    fn drop(&mut self) {
        if let Ok(mut waits) = self.waits.lock() {
            waits.retain(|(endpoint, id)| {
                !(endpoint == &self.endpoint_id && id == &self.request_id)
            });
        }
    }
}

pub(crate) struct Creation {
    key: u64,
    endpoint_id: String,
    /// The workspace row the creation shows under.
    anchor: String,
    label: String,
    started: Instant,
    /// The whole seconds last drawn, so the row redraws once a second.
    shown: u64,
    phase: Phase,
    request: Request,
    after: After,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Phase {
    /// Herdr 1 runs `git worktree add`.
    Creating,
    /// The branch was already checked out elsewhere: that checkout is
    /// found, brought up to date, and opened instead.
    Reusing,
    /// Created as `workspace`; its own row replaces this one once listed.
    Ready {
        workspace: String,
        since: Instant,
        /// A new checkout, not an existing one reused.
        created: bool,
    },
    Failed(String),
}

/// The daemon request a creation waits on, and how to ask again.
struct Request {
    /// The request in the connection's creation slot, until answered.
    id: Option<String>,
    step: Step,
    /// The connection and daemon boot it was sent on.
    generation: u64,
    boot: String,
    retry: serde_json::Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Create,
    List,
    Open,
}

/// What the dialog chose that happens once the checkout exists.
struct After {
    target: WorkspaceTarget,
    note: Option<crate::menu::worktree_source::Note>,
    /// The repository the host picker ranks hosts for.
    history: Option<String>,
    /// The sidebar group the checkout lands in, unfolded for it.
    group: Option<String>,
    landing: Option<Launch>,
    /// The workspace in front when asking; still being there lets the
    /// window follow the new checkout.
    front: Front,
    reuse: Option<Reuse>,
    /// How bringing a reused checkout up to date went.
    notice: Option<String>,
    /// A command line waiting to hear how it ended, which never moves the
    /// window to the new checkout (`sheprd worktree create --yes`).
    asked: Option<super::kept_request::Asked>,
}

/// Where the user is in the window: an app-kept workspace shown over Herdr
/// 1's, and Herdr 1's focused workspace, tab, and pane, which stay put
/// behind it. Moving to another tab or pane counts as moving away.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Front {
    kept: Option<String>,
    herdr: Option<String>,
    tab: Option<String>,
    pane: Option<String>,
}

/// An existing checkout of `branch` to reuse when Git refuses to check the
/// branch out twice. Kept across attempts, so Retry can reuse it too.
#[derive(Clone)]
struct Reuse {
    branch: String,
    /// The remote and ref a pull request checkout pulls from.
    pull: Option<(String, String)>,
    /// Git's refusal, reported if no checkout of the branch is found.
    refusal: Option<String>,
}

impl Creations {
    /// The creations shown under `anchor` on `endpoint_id`.
    pub(crate) fn under<'a>(
        &'a self,
        endpoint_id: &'a str,
        anchor: &'a str,
    ) -> impl Iterator<Item = &'a Creation> {
        self.items
            .iter()
            .filter(move |item| item.endpoint_id == endpoint_id && item.anchor == anchor)
    }

    /// Whether a creation still runs on `endpoint_id`. The connection's
    /// creation slot holds one answer at a time, and a reuse between its
    /// requests (while it pulls) still needs it for the opening.
    pub(crate) fn waiting_on(&self, endpoint_id: &str) -> bool {
        self.items.iter().any(|item| {
            item.endpoint_id == endpoint_id
                && matches!(item.phase, Phase::Creating | Phase::Reusing)
        }) || self
            .space_waits
            .lock()
            .is_ok_and(|waits| waits.iter().any(|(endpoint, _)| endpoint == endpoint_id))
    }

    /// Claims `endpoint_id`'s Herdr 1 creation slot for an in-flight space
    /// creation until the returned guard drops.
    pub(crate) fn claim_space(
        &self,
        endpoint_id: String,
        request_id: String,
    ) -> SpaceCreationClaim {
        if let Ok(mut waits) = self.space_waits.lock() {
            waits.push((endpoint_id.clone(), request_id.clone()));
        }
        SpaceCreationClaim {
            waits: std::sync::Arc::clone(&self.space_waits),
            endpoint_id,
            request_id,
        }
    }

    fn get_mut(&mut self, key: u64) -> Option<&mut Creation> {
        self.items.iter_mut().find(|item| item.key == key)
    }

    fn remove(&mut self, key: u64) -> Option<Creation> {
        let index = self.items.iter().position(|item| item.key == key)?;
        Some(self.items.remove(index))
    }
}

impl Creation {
    pub(crate) fn key(&self) -> u64 {
        self.key
    }

    pub(crate) fn label(&self) -> &str {
        &self.label
    }

    pub(crate) fn phase(&self) -> &Phase {
        &self.phase
    }

    pub(crate) fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    fn fail(&mut self, error: String) {
        tracing::warn!(
            category = "worktree_create",
            elapsed_ms = self.started.elapsed().as_millis() as u64,
            "Worktree creation failed"
        );
        self.request.id = None;
        if let Some(asked) = self.after.asked.take() {
            asked.refused(error.clone());
        }
        self.phase = Phase::Failed(error);
    }
}

impl SheprdWindow {
    /// Where the user is in this window now.
    fn front(&self) -> Front {
        let snapshot = self.live.snapshot.as_ref();
        Front {
            kept: self.kept_in_front().map(str::to_owned),
            herdr: snapshot.and_then(|snapshot| snapshot.focused_workspace_id.clone()),
            tab: snapshot.and_then(|snapshot| snapshot.focused_tab_id.clone()),
            pane: snapshot.and_then(|snapshot| snapshot.focused_pane_id.clone()),
        }
    }

    /// Ask the selected Herdr 1 for a new checkout and close the dialog
    /// straight away: the sidebar follows the creation from here.
    pub(in crate::menu) fn create_in_background(
        &mut self,
        boot: &str,
        params: serde_json::Value,
    ) -> crate::Result<()> {
        let target = self
            .menu
            .target
            .clone()
            .ok_or(crate::Error::StaleWorkspace)?;
        self.start_creation(target, boot, params, None)
    }

    /// Ask the selected Herdr 1 for a new checkout of `target` for a command
    /// line, with no dialog: `asked` hears how it ended, and the window stays
    /// where the user is. Its row shows in the sidebar like the dialog's.
    pub(in crate::menu) fn create_for_command(
        &mut self,
        target: WorkspaceTarget,
        boot: &str,
        params: serde_json::Value,
        asked: super::kept_request::Asked,
    ) -> crate::Result<()> {
        self.start_creation(target, boot, params, Some(asked))
    }

    fn start_creation(
        &mut self,
        target: WorkspaceTarget,
        boot: &str,
        mut params: serde_json::Value,
        asked: Option<super::kept_request::Asked>,
    ) -> crate::Result<()> {
        let endpoint = &self.endpoints[self.selected_endpoint];
        if self.creations.waiting_on(&endpoint.id) {
            return Err(crate::Error::CreationBusy);
        }
        // A command line's creation takes nothing from a dialog open meanwhile.
        let dialog = asked.is_none();
        // Herdr keeps its own focus; this window follows once it is ready.
        params["focus"] = false.into();
        let id =
            endpoint
                .connection
                .request_creation(boot, Method::WorktreeCreate, params.clone())?;
        let text = |key: &str| {
            params[key]
                .as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        let source = self.menu.worktree.as_ref().filter(|_| dialog);
        let reuse = text("branch").map(|branch| Reuse {
            branch,
            pull: reuse::pull_remote(source.and_then(|source| source.pending.as_ref())),
            refusal: None,
        });
        let group = target
            .worktree
            .as_ref()
            .map(|tree| tree.key.clone())
            .or_else(|| target.fold_key.clone());
        let after = After {
            note: self.worktree_note().filter(|_| dialog),
            history: self.menu.dispatch_repo().filter(|_| dialog),
            landing: self
                .menu
                .landing
                .as_ref()
                .map(Launch::new)
                .filter(|_| dialog),
            front: self.front(),
            group: group.clone(),
            reuse,
            notice: None,
            asked,
            target,
        };
        let label = text("label")
            .or_else(|| text("branch"))
            .unwrap_or_else(|| fl!("worktree-creations-new-worktree"));
        tracing::info!(category = "worktree_create", "Worktree creation requested");
        let creations = &mut self.creations;
        creations.next += 1;
        creations.items.push(Creation {
            key: creations.next,
            endpoint_id: endpoint.id.clone(),
            anchor: after.target.id.clone(),
            label,
            started: Instant::now(),
            shown: 0,
            phase: Phase::Creating,
            request: Request {
                id: Some(id),
                step: Step::Create,
                generation: endpoint.generation,
                boot: boot.to_owned(),
                retry: params,
            },
            after,
        });
        // A folded group would hide the row that follows the creation.
        if let Some(group) = group {
            self.collapsed_repos_mut().remove(&group);
        }
        Ok(())
    }

    /// Close the New worktree dialog on the next poll, for a creation sent
    /// from a path with no window.
    pub(in crate::menu) fn close_dialog_for_creation(&mut self) {
        self.creations.dismiss = true;
    }

    /// Close a dialog whose creation went to the background, then follow
    /// every creation's answer.
    pub(crate) fn poll_creations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.creations.dismiss) {
            self.with_worktree(|this| {
                if this.workspace_dialog_page()
                    == Some(crate::menu::Page::Dialog(WorkspaceAction::NewWorktree))
                {
                    this.dismiss_menu(window, cx);
                }
            });
        }
        let keys: Vec<u64> = self.creations.items.iter().map(|item| item.key).collect();
        for key in keys {
            self.advance_creation(key, cx);
        }
        let mut changed = false;
        for item in &mut self.creations.items {
            let seconds = item.started.elapsed().as_secs();
            changed |= std::mem::replace(&mut item.shown, seconds) != seconds;
        }
        if changed {
            cx.notify();
        }
    }

    /// Ask again for a creation that failed.
    pub(crate) fn retry_creation(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(item) = self.creations.items.iter().find(|item| item.key == key) else {
            return;
        };
        let endpoint = &self.endpoints[self.selected_endpoint];
        let sent = (|| {
            if endpoint.id != item.endpoint_id || !self.live.status.is_connected() {
                return Err(crate::Error::StaleConnection);
            }
            if self.creations.waiting_on(&endpoint.id) {
                return Err(crate::Error::CreationBusy);
            }
            let snapshot = self
                .live
                .snapshot
                .as_ref()
                .ok_or(crate::Error::NoSnapshot)?;
            let mut target = item.after.target.clone();
            // After a reconnect or daemon restart, the request still names
            // the same repository only if the workspace it came from does.
            if endpoint.generation != item.request.generation
                || snapshot.boot_id != item.request.boot
            {
                target.boot_id.clone_from(&snapshot.boot_id);
                target.validate_repository(snapshot)?;
            }
            let id = endpoint.connection.request_creation(
                &snapshot.boot_id,
                Method::WorktreeCreate,
                item.request.retry.clone(),
            )?;
            Ok((id, target, snapshot.boot_id.clone(), endpoint.generation))
        })();
        let Some(item) = self.creations.get_mut(key) else {
            return;
        };
        match sent {
            Ok((id, target, boot, generation)) => {
                item.after.target = target;
                item.request.boot = boot;
                item.request.generation = generation;
                item.request.id = Some(id);
                item.request.step = Step::Create;
                if let Some(reuse) = &mut item.after.reuse {
                    reuse.refusal = None;
                }
                item.started = Instant::now();
                item.phase = Phase::Creating;
            }
            Err(error) => item.fail(crate::i18n::Localize::localize(&error)),
        }
        cx.notify();
    }

    /// Forget a creation's row. A request still under way keeps going; only
    /// its row is gone.
    pub(crate) fn dismiss_creation(&mut self, key: u64, cx: &mut Context<Self>) {
        if let Some(item) = self.creations.remove(key)
            && let Some(id) = item.request.id
            && let Some(endpoint) = self
                .endpoints
                .iter()
                .find(|endpoint| endpoint.id == item.endpoint_id)
        {
            endpoint
                .connection
                .retire_answer(crate::state::Answer::Creation, &id);
        }
        cx.notify();
    }
}
