//! Per-creation backend in the New worktree form.
use crate::menu::{
    WorkspaceAction,
    workspace::Ask,
    worktree_source::{Pending, pick_request},
};
use crate::{SheprdWindow, config::TerminalBackend, dispatch::Destination, i18n::fl};
use gpui::{prelude::*, *};
use sheprd_session::Keeper;

pub(super) mod installed;

pub(crate) use sheprd_backend::WorktreeBackend as Backend;

impl SheprdWindow {
    pub(super) fn worktree_destination(&self) -> Option<Destination<'_>> {
        self.menu
            .worktree_hosts()
            .filter(|_| {
                self.menu
                    .worktree_source()
                    .is_none_or(|s| s.tab == crate::menu::worktree_source::Tab::New)
            })
            .map(|picker| picker.destination())
    }

    pub(crate) fn worktree_host_index(&self) -> Option<usize> {
        self.worktree_destination_index(self.worktree_destination().as_ref())
    }

    fn worktree_destination_index(&self, destination: Option<&Destination>) -> Option<usize> {
        match destination {
            Some(Destination::Host(host)) => self
                .endpoints
                .iter()
                .position(|endpoint| endpoint.id == host.endpoint_id),
            Some(Destination::Sandbox(_)) => None,
            _ => Some(self.selected_endpoint),
        }
    }

    /// Resolve the Herdr segment against the destination every time. A saved
    /// choice or a host change must never pin the old daemon version.
    pub(in crate::menu) fn dialog_backends(&self) -> impl Iterator<Item = Backend> + use<> {
        use crate::core_terminals::{Error, Host, State, TmuxState};
        let destination = self.worktree_destination();
        let serves = |backend| self.worktree_backend_serves(backend, destination.as_ref());
        let installed = self.installed_worktree_backends();
        let host = self
            .worktree_destination_index(destination.as_ref())
            .map(|i| Host::of(&crate::browser::scope(&self.endpoints[i])));
        let hub = host
            .as_ref()
            .and_then(|host| self.core_terminals.hub_of(host));
        let core = match hub.map(|hub| hub.state()) {
            Some(State::Ready(_)) => true,
            Some(State::Unavailable(error)) if matches!(**error, Error::NotBundled) => false,
            _ => installed
                .and_then(|found| found.core)
                .unwrap_or_else(|| serves(Backend::CORE)),
        };
        let checking = self.checking_worktree_backends();
        let herdr = if checking {
            None
        } else if core {
            Some(Backend::CORE)
        } else {
            serves(Backend::HERDR).then_some(Backend::HERDR)
        };
        let tmux = !checking
            && serves(Backend::TMUX)
            && host
                .as_ref()
                .is_none_or(|host| match self.core_terminals.tmux_state(host) {
                    TmuxState::Available => true,
                    TmuxState::Unknown => installed.is_none_or(|found| found.tmux),
                    TmuxState::Unavailable | TmuxState::Unsupported => false,
                });
        let t3 = !checking
            && self.config.features.acp_chats
            && installed.is_none_or(|found| found.t3)
            && if self.config.terminal_backend == TerminalBackend::Tmux {
                tmux
            } else {
                core
            };
        [
            herdr,
            t3.then_some(Backend::T3),
            tmux.then_some(Backend::TMUX),
        ]
        .into_iter()
        .flatten()
    }

    pub(crate) fn worktree_backend(&self) -> Backend {
        let Some(form) = self.menu.worktree_source() else {
            return if self
                .menu
                .target
                .as_ref()
                .is_some_and(|t| t.keeper == Keeper::App)
            {
                self.kept_worktree_backend()
            } else {
                Backend::HERDR
            };
        };
        let preferred = form.backend.or(form.last_backend);
        // When the saved Herdr version is absent, the first option is the
        // version this destination supports, or the next available backend.
        let mut offered = self.dialog_backends().peekable();
        let first = offered.peek().copied().unwrap_or(Backend::CORE);
        offered
            .find(|&choice| Some(choice) == preferred)
            .unwrap_or(first)
    }

    pub(in crate::menu) fn worktree_backend_available(&self) -> bool {
        self.dialog_backends().next().is_some()
    }

    pub(in crate::menu) fn worktree_backend_hint(&self) -> Option<String> {
        if self.checking_worktree_backends() {
            return Some(fl!("workspace-dialog-backend-checking"));
        }
        match self.worktree_backend() {
            Backend::HERDR => Some(fl!("workspace-dialog-herdr-fallback")),
            Backend::CORE if !self.worktree_backend_available() => {
                Some(fl!("workspace-dialog-no-backend"))
            }
            _ => None,
        }
    }

    /// Whether `backend` can create a checkout at `destination`, the shown
    /// host when `None`: a Herdr 1 that is installed and current, a
    /// herdr-core the host was not found to lack, a build with tmux, chats
    /// for T3 Code. A new machine is not known yet, so only the build and
    /// settings decide there.
    pub(in crate::menu) fn worktree_backend_serves(
        &self,
        backend: Backend,
        destination: Option<&Destination>,
    ) -> bool {
        let index = self.worktree_destination_index(destination);
        let host = index.map(|index| {
            crate::core_terminals::Host::of(&crate::browser::scope(&self.endpoints[index]))
        });
        let core = || {
            host.as_ref()
                .is_none_or(|host| !self.core_terminals.lacks_core(host))
        };
        let tmux_host_ok = || {
            if !cfg!(feature = "tmux") {
                return false;
            }
            if let Some(index) = index
                && let Some(endpoint) = self.endpoints.get(index)
            {
                let scope = crate::browser::scope(endpoint);
                let target = self
                    .saved_target(&scope)
                    .unwrap_or(&endpoint.connection.target);
                if target.is_remote() && !crate::core_terminals::target_supports_tmux(target) {
                    return false;
                }
            }
            host.as_ref().is_none_or(|host| {
                self.core_terminals.tmux_state(host)
                    != crate::core_terminals::TmuxState::Unsupported
            })
        };
        match backend {
            Backend::HERDR => match (destination, index) {
                (Some(Destination::Sandbox(_)), _) => true,
                (_, Some(index)) => !self.live_at(index).herdr_1_unavailable(),
                (_, None) => false,
            },
            Backend::CORE => core(),
            Backend::TMUX => tmux_host_ok(),
            Backend::T3 => {
                self.config.features.acp_chats
                    && (self.config.terminal_backend == TerminalBackend::Tmux || core())
            }
        }
    }

    /// Remembers `backend` as the one the next dialog offers first, once the
    /// open dialog's creation was sent on it. Picking a backend alone, or a
    /// creation without the dialog, remembers nothing.
    pub(in crate::menu) fn remember_worktree_backend(&self, backend: Backend, cx: &mut App) {
        if self.menu.worktree.is_some() {
            crate::worktree_landing::Remembered::record_backend(backend, cx);
        }
    }

    /// The backend a creation without the dialog uses when none is named:
    /// preserves a remembered T3 Code dialog choice where the host can run it,
    /// otherwise uses the latest terminal backend from either a worktree or
    /// space creation, else the backend with the most open spaces, else the
    /// app's terminal backend for its own workspaces and Herdr 1 for Herdr 1's.
    pub(crate) fn cli_worktree_backend(&self, keeper: Keeper, cx: &App) -> Backend {
        let tmux_state = self
            .space_backend_availability(self.selected_endpoint, cx)
            .tmux;
        self.cli_worktree_backend_with_tmux(keeper, tmux_state, cx)
    }

    /// Whether `worktree create --yes` on the selected host should probe an
    /// unprobed tmux host off the UI thread before deciding the backend.
    pub(crate) fn cli_worktree_needs_tmux_probe(&self, keeper: Keeper, cx: &App) -> bool {
        let tmux_state = self
            .space_backend_availability(self.selected_endpoint, cx)
            .tmux;
        tmux_state == crate::core_terminals::TmuxState::Unknown
            && self.cli_worktree_backend_with_tmux(
                keeper,
                crate::core_terminals::TmuxState::Available,
                cx,
            ) == Backend::TMUX
    }

    fn cli_worktree_backend_with_tmux(
        &self,
        keeper: Keeper,
        tmux_state: crate::core_terminals::TmuxState,
        cx: &App,
    ) -> Backend {
        if crate::worktree_landing::Remembered::backend(cx) == Some(Backend::T3)
            && self.worktree_backend_serves(Backend::T3, None)
        {
            return Backend::T3;
        }
        let auto_serves = |backend: Backend| match backend {
            Backend::TMUX => {
                tmux_state == crate::core_terminals::TmuxState::Available
                    && self.worktree_backend_serves(Backend::TMUX, None)
            }
            other => self.worktree_backend_serves(other, None),
        };
        if let Some(last) = crate::worktree_landing::Remembered::space_backend(cx)
            .map(Backend::Terminal)
            .filter(|last| auto_serves(*last))
        {
            return last;
        }
        if let Some(last) =
            crate::worktree_landing::Remembered::backend(cx).filter(|last| auto_serves(*last))
        {
            return last;
        }
        let available = crate::space_backend::Availability {
            herdr: self.worktree_backend_serves(Backend::HERDR, None),
            core: self.worktree_backend_serves(Backend::CORE, None),
            tmux: if self.worktree_backend_serves(Backend::TMUX, None) {
                tmux_state
            } else {
                crate::core_terminals::TmuxState::Unsupported
            },
        };
        let caller = match keeper {
            Keeper::App => Some(match self.kept_worktree_backend() {
                Backend::Terminal(terminal) => terminal,
                Backend::T3 => TerminalBackend::Core,
            }),
            Keeper::Herdr1 => Some(TerminalBackend::Herdr),
        };
        if let Some(most) =
            self.most_used_space_backend(self.selected_endpoint, caller, available, cx)
        {
            return Backend::Terminal(most);
        }
        match keeper {
            Keeper::App => self.kept_worktree_backend(),
            Keeper::Herdr1 => Backend::HERDR,
        }
    }

    /// The backend a new checkout of a workspace the app keeps gets when
    /// none is chosen: the terminal backend the settings name.
    pub(in crate::menu) fn kept_worktree_backend(&self) -> Backend {
        if self.config.terminal_backend == TerminalBackend::Tmux {
            Backend::TMUX
        } else {
            Backend::CORE
        }
    }

    pub(in crate::menu) fn worktree_backend_choices(
        &self,
    ) -> impl Iterator<Item = (Backend, String)> {
        self.dialog_backends().map(|choice| {
            let label = match choice {
                Backend::HERDR | Backend::CORE => fl!("workspace-dialog-backend-herdr"),
                Backend::TMUX => fl!("settings-tabs-backend-tmux"),
                Backend::T3 => fl!("workspace-dialog-backend-t3"),
            };
            (choice, label)
        })
    }

    pub(in crate::menu) fn render_worktree_backend(
        &self,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = self.worktree_backend();
        let theme = &self.theme;
        let mut row = div()
            .id("worktree-backends")
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .role(Role::RadioGroup)
            .aria_label(fl!("workspace-dialog-backend"));
        for (choice, label) in self.worktree_backend_choices() {
            let on = selected == choice;
            let enabled = !busy;
            let id = match choice {
                Backend::HERDR | Backend::CORE => "Herdr",
                _ => choice.label(),
            };
            row = row.child(
                crate::accessibility::disabled(
                    div()
                        .id(id)
                        .debug_selector(move || format!("worktree-backend-{id}"))
                        .role(Role::RadioButton)
                        .aria_label(label.clone())
                        .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                    !enabled,
                )
                .px(px(8.))
                .py(px(4.))
                .rounded(px(crate::config::corners::CONTROL))
                .border_1()
                .border_color(rgb(if on { theme.primary() } else { theme.active }))
                .when(on, |b| b.bg(rgb(theme.primary_wash())))
                .when(!enabled, |b| b.opacity(0.45))
                .when(enabled, |b| {
                    b.cursor_pointer()
                        .hover(|b| b.bg(rgb(theme.active)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(form) = &mut this.menu.worktree {
                                form.backend = Some(choice);
                                this.menu.error = None;
                                cx.notify();
                            }
                        }))
                })
                .child(label),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(row)
            .children(self.worktree_backend_hint().map(|hint| {
                div()
                    .debug_selector(|| "worktree-backend-hint".into())
                    .text_size(px(self.config.ui.size * 0.85))
                    .text_color(rgb(theme.subtext()))
                    .child(hint)
            }))
    }

    /// Resolve the source separately from the new workspace's keeper. In
    /// particular, a forwarded socket's daemon paths are not local paths.
    pub(in crate::menu) fn creation_checkout(&self) -> crate::Result<String> {
        if !self.menu_target_current() {
            return Err(crate::Error::StaleConnection);
        }
        if self
            .menu
            .target
            .as_ref()
            .is_some_and(|target| target.keeper == Keeper::App)
        {
            return self
                .kept_pr_workspace()
                .map(|workspace| workspace.cwd)
                .ok_or(crate::Error::StaleWorkspace);
        }
        if !self.live.status.is_connected()
            || (!self.selected_is_remote() && !self.live.local_daemon_peer)
        {
            return Err(sheprd_github::pull_request::Error::UntrustedEndpoint.into());
        }
        let target = self
            .menu
            .target
            .as_ref()
            .ok_or(crate::Error::StaleWorkspace)?;
        let snapshot = self
            .live
            .snapshot
            .as_deref()
            .ok_or(crate::Error::NoSnapshot)?;
        target.validate_repository(snapshot)?;
        let workspace = self
            .menu_target_workspace()
            .ok_or(crate::Error::StaleWorkspace)?;
        let path = match &target.source {
            super::workspace::Source::Directory(path) => path,
            super::workspace::Source::Repository { root, .. } => root,
            super::workspace::Source::Workspace => &workspace.new_workspace_cwd,
        };
        if path.is_empty() {
            return Err(crate::Error::WorkspaceRepositoryChanged);
        }
        Ok(path.to_owned())
    }

    pub(in crate::menu) fn herdr_create_from_kept(
        &self,
        text: &str,
    ) -> crate::Result<(sheprd_client::Method, serde_json::Value)> {
        let target = self
            .menu
            .target
            .as_ref()
            .ok_or(crate::Error::StaleWorkspace)?;
        if !self.selected_is_remote() && !self.live.local_daemon_peer {
            return Err(sheprd_github::pull_request::Error::UntrustedEndpoint.into());
        }
        let checkout = self.creation_checkout()?;
        let (cwd, base) = match target
            .worktree
            .as_ref()
            .filter(|tree| tree.is_linked_worktree)
        {
            Some(tree) => {
                let root = crate::worktree::checkout_root(&tree.key)
                    .ok_or(crate::Error::WorkspaceRepositoryChanged)?;
                let branch = target
                    .branch
                    .as_deref()
                    .ok_or(crate::Error::InvalidBranchName)?;
                crate::worktree::validate_branch(branch)?;
                (root.to_owned(), format!("refs/heads/{branch}"))
            }
            None => (checkout, target.base_ref()?),
        };
        let mut params =
            serde_json::json!({"cwd": cwd, "base": base, "focus": true, "trust_repository": false});
        if !text.trim().is_empty() {
            crate::worktree::validate_branch(text.trim())?;
            params["branch"] = text.trim().into();
        }
        Ok((sheprd_client::Method::WorktreeCreate, params))
    }

    /// Queue the daemon request for a picked row, under the same fences a
    /// typed branch submission uses.
    pub(in crate::menu) fn submit_pick(&mut self, pending: &Pending, cx: &mut Context<Self>) {
        let reviewed = self
            .menu
            .worktree
            .as_ref()
            .is_some_and(|source| source.review.is_some());
        let choose_backend = !pending.opens() || reviewed;
        if choose_backend && !self.worktree_backend_available() {
            if let Some(source) = &mut self.menu.worktree {
                source.pending = None;
            }
            self.menu.error = self.worktree_backend_hint();
            cx.notify();
            return;
        }
        let from_kept = self.kept_checkout().is_some();
        if (pending.opens() && from_kept)
            || (choose_backend && self.worktree_backend() != Backend::HERDR)
        {
            let ask = self
                .menu
                .target
                .as_ref()
                .ok_or(crate::Error::StaleWorkspace)
                .and_then(|target| target.base_ref())
                .and_then(|base| self.worktree_pick_ask(pending, base));
            match ask {
                Ok(ask) => self.submit_kept_checkout(ask, cx),
                Err(error) => {
                    if let Some(source) = &mut self.menu.worktree {
                        source.pending = None;
                    }
                    self.menu.error = Some(error.to_string());
                    cx.notify();
                }
            }
            return;
        }
        let result = (|| {
            if !self.menu_target_current() {
                return Err(crate::Error::StaleConnection);
            }
            if !self.live.status.is_connected() {
                return Err(crate::Error::NotConnected);
            }
            let target = self
                .menu
                .target
                .as_ref()
                .ok_or(crate::Error::StaleWorkspace)?;
            let snapshot = self
                .live
                .snapshot
                .as_ref()
                .ok_or(crate::Error::NoSnapshot)?;
            let (method, params) = if from_kept || (reviewed && !pending.opens()) {
                let ask = self.worktree_pick_ask(pending, target.base_ref()?)?;
                let Ask::Create {
                    branch,
                    label,
                    base,
                } = ask
                else {
                    return Err(crate::Error::WorktreeSelection);
                };
                let (method, mut params) = if from_kept {
                    self.herdr_create_from_kept(&branch)?
                } else {
                    target.request(snapshot, WorkspaceAction::NewWorktree, &branch)?
                };
                if matches!(pending, Pending::Item(item) if item.head.is_some())
                    || self.form_base().is_some()
                {
                    params["base"] = base.into();
                }
                if let Some(label) = label {
                    params["label"] = label.into();
                }
                (method, params)
            } else {
                pick_request(target, snapshot, pending)?
            };
            let boot = snapshot.boot_id.clone();
            if from_kept && let Some(target) = &mut self.menu.target {
                target.boot_id.clone_from(&boot);
            }
            self.request_checkout(&boot, method, params, pending.opens())
        })();
        match result {
            // Created in the background: the dialog closes on the next poll.
            Ok(None) => {
                if !pending.opens() {
                    self.remember_worktree_backend(Backend::HERDR, cx);
                }
                self.menu.error = None;
                self.local_error = None;
                self.close_dialog_for_creation();
                cx.notify();
            }
            Ok(Some(id)) => {
                if !pending.opens() {
                    self.remember_worktree_backend(Backend::HERDR, cx);
                }
                self.menu.creation = Some(id);
                self.menu.error = None;
                self.local_error = None;
                if let Some(source) = &mut self.menu.worktree {
                    source.superseded();
                }
                self.fence_focus_change(None);
                cx.notify();
            }
            Err(error) => {
                if let Some(source) = &mut self.menu.worktree {
                    source.pending = None;
                }
                self.menu.error = Some(error.to_string());
                cx.notify();
            }
        }
    }
}
