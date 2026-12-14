//! The setup script of a worktree created on another host. Scripts run
//! through the connection the window shows, so the setup waits until the
//! window has switched to that host and lists the new workspace, then starts
//! as a local creation's does, asking for trust the same way.

use crate::{
    SheprdWindow,
    i18n::{Localize, fl},
    teleport::{NewCheckout, snapshot::CreatedPane},
    window::Flash,
    worktree_scripts::{Checkout, Launch, ScriptKind},
};
use gpui::Context;
use std::time::{Duration, Instant};

/// How long a setup waits for the window to show its host and workspace.
/// Setups queue behind one another, so this is longer than a follow.
const WAIT: Duration = Duration::from_secs(120);
/// Setups kept waiting at once.
const MAX_WAITING: usize = 8;

/// A setup script waiting for the window to reach its checkout.
pub(crate) struct Setup {
    pub(crate) endpoint_id: String,
    pub(crate) workspace_id: String,
    pub(crate) repo: String,
    pub(crate) checkout: NewCheckout,
    pub(crate) until: Instant,
    /// The creation reply names the pane. Focus may already have changed.
    pub(crate) agent: Option<(crate::worktree_landing::Launch, CreatedPane)>,
}

impl Setup {
    pub(crate) fn new(
        endpoint_id: String,
        workspace_id: String,
        repo: String,
        checkout: NewCheckout,
        now: Instant,
    ) -> Self {
        Self {
            endpoint_id,
            workspace_id,
            repo,
            checkout,
            until: now + WAIT,
            agent: None,
        }
    }
}

impl SheprdWindow {
    /// Queue a new worktree's setup behind any still waiting. Setups are
    /// few; beyond [`MAX_WAITING`] the oldest is given up on, with a word.
    pub(crate) fn queue_dispatch_setup(&mut self, setup: Setup, cx: &mut Context<Self>) {
        self.dispatch_setups.push_back(setup);
        if self.dispatch_setups.len() > MAX_WAITING {
            self.dispatch_setups.pop_front();
            self.show_flash(Flash::warning(fl!("dispatch-setup-gave-up")), cx);
        }
    }

    /// Start a waiting setup once its host is shown and lists its workspace,
    /// and no other script is starting; the rest keep waiting their turn.
    /// One whose host is not shown within [`WAIT`] is given up on.
    pub(crate) fn poll_dispatch_setup(&mut self, now: Instant, cx: &mut Context<Self>) {
        if self.dispatch_setups.is_empty() {
            return;
        }
        let before = self.dispatch_setups.len();
        self.dispatch_setups.retain(|setup| now < setup.until);
        if self.dispatch_setups.len() < before {
            tracing::warn!("a dispatched worktree's host was never shown for its setup");
            self.show_flash(Flash::warning(fl!("dispatch-setup-gave-up")), cx);
        }
        if !self.live.status.is_connected() {
            return;
        }
        let shown = &self.endpoints[self.selected_endpoint].id;
        let Some(snapshot) = self.live.snapshot.as_ref() else {
            return;
        };
        // Agent startup uses the created pane, independent of the slot for
        // opening script tabs. A busy slot must not hold up the first prompt.
        let busy = self.script_slot_busy();
        let ready = self.dispatch_setups.iter().position(|setup| {
            (!busy || setup.agent.is_some())
                && &setup.endpoint_id == shown
                && snapshot
                    .workspaces
                    .iter()
                    .any(|workspace| workspace.workspace_id == setup.workspace_id)
        });
        let boot = snapshot.boot_id.clone();
        let Some(index) = ready else {
            return;
        };
        if let Some((agent, pane)) = self
            .dispatch_setups
            .get_mut(index)
            .and_then(|setup| setup.agent.take())
        {
            let target = &self.endpoints[self.selected_endpoint].connection.target;
            if crate::teleport::host_for(target).as_ref().ok() != Some(&agent.host) {
                self.dispatch_setups.remove(index);
                self.local_error = Some(crate::Error::StaleWorkspace.localize());
                cx.notify();
                return;
            }
            self.land_in_pane(agent, &pane.pane_id, pane.terminal_id.as_deref(), cx);
        }
        if busy {
            return;
        }
        let Some(setup) = self.dispatch_setups.remove(index) else {
            return;
        };
        let launch = Launch {
            kind: ScriptKind::Setup,
            endpoint: (
                self.selection_epoch,
                self.endpoints[self.selected_endpoint].generation,
            ),
            endpoint_id: setup.endpoint_id,
            boot,
            workspace: setup.workspace_id,
            repo: setup.repo,
            repo_key: setup.checkout.repo_key,
            checkout: Some(Checkout {
                path: setup.checkout.path,
                root: setup.checkout.root,
            }),
            force: false,
            requested: false,
            focus: true,
        };
        if let Err(error) = self.start_worktree_script(launch, cx) {
            self.local_error = Some(fl!("dispatch-setup-not-started", error = error.localize()));
            cx.notify();
        }
    }
}
