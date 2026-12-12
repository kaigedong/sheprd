//! The workspaces the app keeps for Herdr 2 terminals: which one is in
//! front, and creating, renaming, closing, and moving them. herdr-core has
//! no workspaces, so these are the app's own, saved with its tabs
//! (`browser::Store`) under the scope of the host whose core runs their
//! terminals, and shown beside Herdr 1's: on this computer, or on a saved
//! SSH, cloud, or WSL host.

use super::{Host, Purpose, WORKSPACE};
use crate::{
    SheprdWindow,
    browser::{Location, MAX_HOST_WORKSPACES, MAX_WORKSPACES, Refused, Scope, Store, scope},
    i18n::fl,
    window::Flash,
};
use gpui::{prelude::*, *};
use sheprd_backend::Spawn;
use std::path::{Path, PathBuf};

enum WorkspaceTerminals {
    // keep-sorted start
    AlreadyEnded,
    End,
    // keep-sorted end
}

impl SheprdWindow {
    /// The kept workspace in front of the selected host, if one is: the one
    /// the user last chose, or with no Herdr 1 installed, the first.
    pub(crate) fn kept_in_front(&self) -> Option<&str> {
        let scope = scope_of(self);
        let session = self.core_terminals.session_of(&scope)?;
        let chosen = self
            .core_terminals
            .in_front
            .as_ref()
            .filter(|(chosen, _)| *chosen == scope)
            .and_then(|(_, id)| session.workspace(id));
        let chosen = match chosen {
            Some(workspace) => Some(workspace),
            None if self.live.herdr_1_unavailable() => session.workspaces.first(),
            None => None,
        };
        chosen.map(|workspace| workspace.id.as_str())
    }

    /// Whether `id` is a workspace the app keeps on the selected host.
    pub(crate) fn is_kept_workspace(&self, id: &str) -> bool {
        self.core_terminals
            .session_of(&scope_of(self))
            .is_some_and(|session| session.workspace(id).is_some())
    }

    /// Brings a kept workspace to the front; whether it is one.
    pub(crate) fn focus_kept_workspace(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.is_kept_workspace(id) {
            return false;
        }
        self.observe_nav_history(None, cx);
        self.core_terminals.in_front = Some((scope_of(self), id.to_owned()));
        self.core_terminals.reveal = true;
        self.observe_nav_history(None, cx);
        cx.notify();
        true
    }

    /// Hands the front back to Herdr 1's focused workspace, as when one of
    /// its workspaces is chosen.
    pub(crate) fn leave_kept_workspace(&mut self) {
        self.core_terminals.in_front = None;
    }

    /// Keeps a new workspace on the selected host, brings it to the front,
    /// and starts a shell in a tab of it, in `cwd` when given: a folder on
    /// that host.
    pub(crate) fn new_kept_workspace(
        &mut self,
        label: Option<&str>,
        cwd: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.keep_new_workspace(label, cwd.as_deref(), cx) else {
            return;
        };
        let spawn = Spawn {
            cwd,
            ..Spawn::default()
        };
        self.start_core_program(
            Purpose::Tab {
                focus: true,
                group: None,
                scope: scope_of(self),
                workspace: id,
            },
            spawn,
            cx,
        );
    }

    /// [`Self::new_kept_workspace`] whose first tab is a chat with `agent` in
    /// `cwd`. A chat that is refused here leaves a shell in its place and
    /// answers why.
    pub(crate) fn new_kept_chat_workspace(
        &mut self,
        agent: sheprd_chat_protocol::Agent,
        label: Option<&str>,
        cwd: PathBuf,
        cx: &mut Context<Self>,
    ) -> Result<(), crate::chat::StartError> {
        let Some(id) = self.keep_new_workspace(label, Some(&cwd), cx) else {
            return Ok(());
        };
        let scope = scope_of(self);
        let started = self.start_core_chat_tab(
            agent,
            Purpose::Tab {
                focus: true,
                scope: scope.clone(),
                workspace: id.clone(),
                group: None,
            },
            Some(cwd.clone()),
            None,
            cx,
        );
        if started.is_err() {
            let spawn = Spawn {
                cwd: Some(cwd),
                ..Spawn::default()
            };
            self.start_core_program(
                Purpose::Tab {
                    focus: true,
                    group: None,
                    scope,
                    workspace: id,
                },
                spawn,
                cx,
            );
        }
        started
    }

    /// Keeps a new workspace at `cwd` on `host_id` (verifying its target still
    /// matches `expected_target`) and starts an ACP chat tab carrying `carry`
    /// (model, thinking level, mode, auto-accept), returning its workspace id
    /// and the chat's [`sheprd_chat_protocol::EndpointId`]. Never falls back to
    /// the currently selected host when `focus` is `false`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_kept_chat_workspace_with_settings(
        &mut self,
        host_id: &str,
        expected_target: &sheprd_client::ConnectTarget,
        agent: sheprd_chat_protocol::Agent,
        label: Option<&str>,
        cwd: PathBuf,
        carry: Option<&sheprd_chat_protocol::Settings>,
        focus: bool,
        cx: &mut Context<Self>,
    ) -> Result<Option<(String, sheprd_chat_protocol::EndpointId)>, crate::chat::StartError> {
        let Some(endpoint) = self.endpoints.iter().find(|endpoint| {
            endpoint.id == host_id && endpoint.connection.target == *expected_target
        }) else {
            return Err(crate::chat::StartError::NotConnected);
        };
        let target_scope = scope(endpoint);
        if self.core_terminals.lacks_core(&Host::of(&target_scope)) {
            self.show_flash(
                Flash::warning(fl!("core-terminals-workspaces-need-core")),
                cx,
            );
            return Ok(None);
        }
        let Some(id) = self.keep_workspace_in(&target_scope, label, Some(&cwd), cx) else {
            return Ok(None);
        };
        if focus {
            self.focus_kept_workspace(&id, cx);
        }
        let chat_endpoint = self.start_core_chat_tab_tracked(
            agent,
            Purpose::Tab {
                focus,
                scope: target_scope,
                workspace: id.clone(),
                group: None,
            },
            Some(cwd),
            carry,
            cx,
        )?;
        Ok(Some((id, chat_endpoint)))
    }

    /// Starts an ACP chat tab carrying `carry` inside an already-open workspace
    /// (`workspace_id`) on `host_id` (verifying its target still matches
    /// `expected_target`), returning the workspace label and the chat's
    /// [`sheprd_chat_protocol::EndpointId`].
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start_chat_in_existing_workspace_with_settings(
        &mut self,
        host_id: &str,
        expected_target: &sheprd_client::ConnectTarget,
        workspace_id: &str,
        agent: sheprd_chat_protocol::Agent,
        carry: Option<&sheprd_chat_protocol::Settings>,
        focus: bool,
        cx: &mut Context<Self>,
    ) -> Result<Option<(String, sheprd_chat_protocol::EndpointId)>, crate::chat::StartError> {
        let Some(endpoint_index) = self.endpoints.iter().position(|endpoint| {
            endpoint.id == host_id && endpoint.connection.target == *expected_target
        }) else {
            return Err(crate::chat::StartError::NotConnected);
        };
        let Some((workspace_label, cwd)) = self
            .sessions(endpoint_index)
            .workspaces()
            .find(|ws| ws.id == workspace_id)
            .map(|ws| (ws.label.clone(), ws.cwd.clone()))
        else {
            return Ok(None);
        };
        let target_scope = scope(&self.endpoints[endpoint_index]);
        if self.core_terminals.lacks_core(&Host::of(&target_scope)) {
            self.show_flash(
                Flash::warning(fl!("core-terminals-workspaces-need-core")),
                cx,
            );
            return Err(crate::chat::StartError::NotConnected);
        }
        if focus {
            self.go_to_workspace(endpoint_index, workspace_id, cx);
        }
        let cwd_path = (!cwd.trim().is_empty()).then(|| PathBuf::from(&cwd));
        let chat_endpoint = self.start_core_chat_tab_tracked(
            agent,
            Purpose::Tab {
                focus,
                scope: target_scope,
                workspace: workspace_id.to_owned(),
                group: None,
            },
            cwd_path,
            carry,
            cx,
        )?;
        Ok(Some((workspace_label, chat_endpoint)))
    }

    /// Keeps a new workspace for a checkout at `cwd` whose first tab shows
    /// `location`, such as a herdr-core terminal a worker already started,
    /// and brings it to the front. Answers its ID, or `None` when it could
    /// not be kept or its tab not opened, which a flash says. Then nothing
    /// is left behind: the workspace is not kept, and the terminals
    /// `location` drives end, since no tab would show them.
    // Callers come with opening worktrees and dispatching agents to Herdr 2.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn open_kept_workspace(
        &mut self,
        label: Option<&str>,
        cwd: &Path,
        location: Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let scope = scope_of(self);
        let host = Host::of(&scope);
        let Some(id) = self.keep_new_workspace(label, Some(cwd), cx) else {
            self.end_location(&host, &location);
            return None;
        };
        let shown = location.clone();
        let tab = Store::update(cx, |store| store.open(scope, &id, Some(shown), None));
        let Some(tab) = tab else {
            self.close_kept_workspace(&id, window, cx);
            self.end_location(&host, &location);
            self.show_flash(Flash::warning(fl!("core-terminals-too-many-tabs")), cx);
            return None;
        };
        self.sync_core_views(cx);
        self.show_browser_tab(tab, window, cx);
        Some(id)
    }

    /// Ends the herdr-core terminals `location` drives on `host`'s core; a
    /// mirror only watches.
    fn end_location(&self, host: &Host, location: &Location) {
        if let Location::CoreTerminal {
            panes,
            observe: false,
            ..
        } = location
        {
            for terminal in panes.terminals() {
                self.end_core_terminal(host, terminal.clone());
            }
        }
    }

    /// Whether a new workspace on this computer, such as a project's,
    /// is one the app keeps for Herdr 2, whichever host is shown.
    pub(crate) fn local_workspaces_use_core(&self) -> bool {
        let Some(index) = self.core_host() else {
            return false;
        };
        let live = if index == self.selected_endpoint {
            &self.live
        } else {
            &self.endpoints[index].live
        };
        self.config.terminal_backend == crate::config::TerminalBackend::Tmux
            || self.config.herdr_2_terminals
            || live.missing_installation
    }

    /// Shows this computer and brings its kept workspace in `cwd` to the
    /// front, keeping a new one named `label` when there is none.
    pub(crate) fn open_local_kept_folder(
        &mut self,
        label: &str,
        cwd: PathBuf,
        cx: &mut Context<Self>,
    ) {
        if !self.show_this_computer(cx) {
            return;
        }
        match self.kept_workspace_at(&cwd) {
            Some(id) => {
                self.focus_kept_workspace(&id, cx);
            }
            None => self.new_kept_workspace(Some(label), Some(cwd), cx),
        }
    }

    /// Shows this computer, whose workspaces the app keeps, when another
    /// host is shown; whether it is shown now.
    pub(crate) fn show_this_computer(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.selected_is_remote() {
            return true;
        }
        let Some(index) = self.core_host() else {
            return false;
        };
        let local = self.endpoints[index].id.clone();
        if !self.select_endpoint(&local, cx) {
            return false;
        }
        self.refresh_core_session(cx);
        true
    }

    /// Queues the first program of a kept space on `backend` and returns a
    /// one-shot channel that resolves once its terminal actually starts and
    /// its tab opens (with its `core:` pane key) or fails.
    pub(crate) fn start_space_program(
        &mut self,
        purpose: Purpose,
        spawn: Spawn,
        backend: crate::config::TerminalBackend,
        cx: &App,
    ) -> Option<std::sync::mpsc::Receiver<super::start::StartReply>> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.core_terminals.next_start_reply = Some(tx);
        let queued = self.start_on_provider(purpose, spawn, None, Some(backend), cx);
        self.core_terminals.next_start_reply = None;
        queued.then_some(rx)
    }

    /// Resolves the queued start for a kept space in tests without launching a
    /// real core or tmux process.
    #[cfg(test)]
    #[allow(clippy::expect_used)]
    pub(crate) fn finish_wanted_for_test(
        &mut self,
        outcome: Result<sheprd_backend::TerminalInfo, sheprd_core_client::Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wanted = self
            .core_terminals
            .wanted
            .pop_front()
            .expect("queued start");
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        let _ = send.send(super::start::Outcome::unwatched(
            outcome.map_err(Into::into),
        ));
        self.core_terminals.starting = Some(super::start::Starting {
            fallback_shell: wanted.fallback_shell(),
            purpose: wanted.purpose,
            host: wanted.host,
            outcome: receive,
            notify: wanted.notify,
        });
        self.place_started_core_terminal(window, cx);
    }

    #[cfg(test)]
    pub(crate) fn pop_wanted_tab_for_test(
        &mut self,
    ) -> Option<(crate::config::TerminalBackend, String)> {
        let wanted = self.core_terminals.wanted.pop_back()?;
        match wanted.purpose {
            Purpose::Tab { workspace, .. } => Some((wanted.backend, workspace)),
            Purpose::Split { .. } => None,
        }
    }

    /// The backend of a terminal still queued to start in kept workspace
    /// `workspace` on `scope`, if any.
    pub(crate) fn pending_workspace_backend(
        &self,
        scope: &Scope,
        workspace: &str,
    ) -> Option<crate::config::TerminalBackend> {
        self.core_terminals.wanted.iter().find_map(|wanted| {
            matches!(
                &wanted.purpose,
                Purpose::Tab { scope: s, workspace: w, .. } if s == scope && w == workspace
            )
            .then_some(wanted.backend)
        })
    }

    /// The kept workspace on the selected host whose folder is `cwd`.
    pub(crate) fn kept_workspace_at(&self, cwd: &Path) -> Option<String> {
        self.core_terminals
            .session_of(&scope_of(self))?
            .workspaces
            .iter()
            .find(|workspace| !workspace.cwd.is_empty() && Path::new(&workspace.cwd) == cwd)
            .map(|workspace| workspace.id.clone())
    }

    // Tests only: production keeps and closes by the lane's own scope.
    #[cfg(test)]
    /// This computer's scope, whose workspaces the app keeps, whichever
    /// host is shown. Runs and lanes close and open through their own host.
    #[cfg(test)]
    pub(crate) fn local_kept_scope(&self) -> Option<Scope> {
        self.core_host().map(|index| scope(&self.endpoints[index]))
    }

    /// The workspace kept for `scope` whose folder is `cwd`, whichever host
    /// is shown.
    pub(crate) fn kept_workspace_in(&self, scope: &Scope, cwd: &Path, cx: &App) -> Option<String> {
        cx.try_global::<Store>()?
            .kept_workspaces(scope)
            .find(|workspace| !workspace.cwd.is_empty() && Path::new(&workspace.cwd) == cwd)
            .map(|workspace| workspace.id.clone())
    }

    // Tests only: production keeps and closes by the lane's own scope.
    #[cfg(test)]
    /// Closes the workspace this computer keeps at `cwd`, without showing
    /// this computer; whether there was one.
    #[cfg(test)]
    pub(crate) fn close_local_kept_folder(
        &mut self,
        cwd: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(scope) = self.local_kept_scope() else {
            return false;
        };
        let Some(id) = self.kept_workspace_in(&scope, cwd, cx) else {
            return false;
        };
        self.close_kept_workspace_in(&scope, &id, window, cx);
        true
    }

    // Tests only: production keeps and closes by the lane's own scope.
    #[cfg(test)]
    /// Keeps a new workspace on this computer for a checkout at `cwd` whose
    /// first tab shows `location`, leaving whatever is in front, and which
    /// host is shown, as they are, as Herdr 1 opens a fan-out lane's
    /// workspace without focusing it. Answers its ID, or `None`, with a
    /// flash, when it could not be kept or its tab not opened, which ends
    /// the terminals `location` drives.
    #[cfg(test)]
    pub(crate) fn open_kept_workspace_behind(
        &mut self,
        label: &str,
        cwd: &Path,
        location: Location,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let kept = self.local_kept_scope().and_then(|scope| {
            Some((
                self.keep_workspace_in(&scope, Some(label), Some(cwd), cx)?,
                scope,
            ))
        });
        let Some((id, scope)) = kept else {
            self.end_location(&Host::Local, &location);
            return None;
        };
        let shown = location.clone();
        let tab = Store::update(cx, |store| {
            store.open(scope.clone(), &id, Some(shown), None)
        });
        if tab.is_none() {
            Store::update(cx, |store| store.forget_kept(&scope, &id));
            self.refresh_core_session(cx);
            self.end_location(&Host::Local, &location);
            self.show_flash(Flash::warning(fl!("core-terminals-too-many-tabs")), cx);
            return None;
        }
        self.sync_core_views(cx);
        cx.notify();
        Some(id)
    }

    /// Keeps a new workspace and brings it to the front, named for `label`,
    /// else its folder.
    pub(super) fn keep_new_workspace(
        &mut self,
        label: Option<&str>,
        cwd: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let id = self.keep_workspace(label, cwd, cx)?;
        self.focus_kept_workspace(&id, cx);
        Some(id)
    }

    /// Keeps a new workspace on the selected host, named for `label`, else
    /// its folder, without bringing it to the front.
    fn keep_workspace(
        &mut self,
        label: Option<&str>,
        cwd: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        if self.core_terminals.lacks_core(&Host::of(&scope_of(self))) {
            self.show_flash(
                Flash::warning(fl!("core-terminals-workspaces-need-core")),
                cx,
            );
            return None;
        }
        self.keep_workspace_in(&scope_of(self), label, cwd, cx)
    }

    /// Keeps a new workspace for `scope`, named for `label`, else its folder.
    pub(crate) fn keep_workspace_in(
        &mut self,
        scope: &Scope,
        label: Option<&str>,
        cwd: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let folder = cwd.map(|cwd| cwd.display().to_string());
        let (label, custom) = kept_label(label, cwd);
        let kept = Store::update(cx, |store| {
            store.keep_workspace(scope, &label, folder.as_deref().unwrap_or(""), custom)
        });
        let id = match kept {
            Ok(id) => id,
            Err(refused) => {
                self.show_flash(refused_workspace(refused), cx);
                return None;
            }
        };
        self.refresh_core_session(cx);
        Some(id)
    }

    /// The folder of the workspace in front, which a new workspace starts in.
    pub(crate) fn front_workspace_cwd(&self) -> Option<PathBuf> {
        let (_, front) = self.browser_key()?;
        let sessions = self.sessions(self.selected_endpoint);
        let cwd = &sessions.workspace(&front)?.cwd;
        (!cwd.is_empty()).then(|| PathBuf::from(cwd))
    }

    /// Renames a kept workspace on the selected host.
    pub(crate) fn rename_kept_workspace(&mut self, id: &str, label: &str, cx: &mut Context<Self>) {
        let scope = scope_of(self);
        self.note_manual_kept_rename(&scope, id, cx);
        Store::update(cx, |store| store.rename_kept(&scope, id, label));
        self.refresh_core_session(cx);
        cx.notify();
    }

    /// Closes a kept workspace: its tabs close and the terminals they drive
    /// end, as closing a Herdr 1 workspace ends its panes.
    pub(crate) fn close_kept_workspace(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_kept_workspace_in(&scope_of(self), id, window, cx);
    }

    /// [`Self::close_kept_workspace`] for a workspace kept for `scope`, such
    /// as one whose checkout was removed while another host was shown.
    pub(crate) fn close_kept_workspace_in(
        &mut self,
        scope: &Scope,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drop_kept_workspace_in(scope, id, WorkspaceTerminals::End, window, cx);
    }

    /// Drop presentation after a worker already verified the owned programs
    /// ended. Do not send another kill using potentially stale addresses.
    pub(crate) fn forget_removed_kept_workspace_in(
        &mut self,
        scope: &Scope,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drop_kept_workspace_in(scope, id, WorkspaceTerminals::AlreadyEnded, window, cx);
    }

    fn drop_kept_workspace_in(
        &mut self,
        scope: &Scope,
        id: &str,
        terminals: WorkspaceTerminals,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = Host::of(scope);
        let tabs = Store::update(cx, |store| store.forget_kept(scope, id));
        let closed: Vec<String> = tabs.iter().map(|tab| tab.id.to_string()).collect();
        crate::notification_mutes::Mutes::update(cx, |mutes| {
            mutes.forget_kept(scope.as_str(), id, &closed)
        });
        // One of the Herdr desktop app's spaces is only hidden: its
        // terminals are that app's.
        if matches!(terminals, WorkspaceTerminals::End) {
            for location in (tabs.iter())
                .filter(|tab| !tab.is_herdr_app())
                .filter_map(|tab| tab.location.as_ref())
            {
                self.end_location(&host, location);
            }
        }
        self.forget_browser_tabs(|gone| tabs.iter().any(|tab| tab.id == gone));
        if self
            .core_terminals
            .in_front
            .as_ref()
            .is_some_and(|(_, front)| front == id)
        {
            self.core_terminals.in_front = None;
            self.core_terminals.reveal = true;
        }
        self.refresh_core_session(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Closes the kept workspace `id` of `scope` when it has no tab left and no
    /// other terminal start pending in it, as when the first terminal it was
    /// made for could not start.
    pub(crate) fn forget_empty_kept_workspace(
        &mut self,
        scope: &Scope,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let starting_here = self.core_terminals.starting.as_ref().is_some_and(|start| {
            matches!(
                &start.purpose,
                Purpose::Tab { scope: s, workspace: w, .. } if s == scope && w == id
            )
        });
        if starting_here || self.pending_workspace_backend(scope, id).is_some() {
            return;
        }
        let empty = cx.try_global::<Store>().is_some_and(|store| {
            store.kept_workspace(scope, id).is_some()
                && store.in_workspace(scope, id).next().is_none()
        });
        if !empty {
            return;
        }
        if *scope == scope_of(self) {
            self.close_kept_workspace(id, window, cx);
            return;
        }
        Store::update(cx, |store| store.forget_kept(scope, id));
        self.refresh_core_session(cx);
        cx.notify();
    }

    /// Moves a kept workspace beside another of the selected host's.
    pub(crate) fn move_kept_workspaces(
        &mut self,
        ids: &[String],
        before: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        let scope = scope_of(self);
        let moved = Store::update(cx, |store| store.move_kept(&scope, ids, before));
        if moved {
            self.refresh_core_session(cx);
            cx.notify();
        }
        moved
    }

    /// Whether `workspace` was a kept workspace of `scope` that has closed:
    /// a kept ID the store no longer holds.
    pub(super) fn kept_workspace_gone(&self, scope: &Scope, workspace: &str, cx: &App) -> bool {
        crate::browser::is_kept_id(workspace)
            && cx
                .try_global::<Store>()
                .is_none_or(|store| store.kept_workspace(scope, workspace).is_none())
    }

    /// Shows a tab of the kept workspace just brought to the front, so its
    /// groups do not keep drawing Herdr 1's terminal, and gives a terminal
    /// shown there the keyboard unless a menu or dialog currently owns it.
    pub(super) fn reveal_kept_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.core_terminals.reveal) {
            return;
        }
        let Some((scope, workspace)) = self.browser_key() else {
            return;
        };
        if !self.is_kept_workspace(&workspace) {
            return;
        }
        let menu_open = self.menu.page.is_some() || self.menu.application.is_some();
        let shown = self
            .active_group()
            .and_then(|group| self.group_pick(group))
            .and_then(|pick| match pick {
                crate::browser::Pick::Page(id) => Some(id),
                _ => None,
            });
        if let Some(tab) = shown {
            if menu_open {
                return;
            }
            let terminal = cx
                .try_global::<Store>()
                .and_then(|store| store.get(tab))
                .is_some_and(|tab| matches!(tab.location, Some(Location::CoreTerminal { .. })));
            if terminal {
                self.focus_core_terminal(tab, window, cx);
            }
            return;
        }
        let first = cx
            .try_global::<Store>()
            .and_then(|store| store.in_workspace(&scope, &workspace).next())
            .map(|tab| tab.id);
        if let Some(tab) = first {
            self.show_browser_tab(tab, window, cx);
        }
    }

    /// Whether the selected host still keeps the workspace a window with
    /// no Herdr 1 installed starts with, whose shell stands in for Herdr 1's.
    pub(super) fn default_workspace_kept(&self, cx: &App) -> bool {
        cx.try_global::<Store>()
            .is_none_or(|store| store.kept_workspace(&scope_of(self), WORKSPACE).is_some())
    }

    /// Whether the workspace the stand-in shell belongs to is the one the
    /// window shows, which a window with no workspace to show always is.
    pub(super) fn default_workspace_shown(&self) -> bool {
        self.browser_key()
            .is_none_or(|(scope, workspace)| scope == scope_of(self) && workspace == WORKSPACE)
    }

    /// Keeps the workspace a window with no Herdr 1 installed gathers its
    /// tabs in, so it lists, renames, and closes like any other. Whether it
    /// kept it now: never once the store is full.
    pub(super) fn keep_default_workspace(
        &self,
        missing_installation: bool,
        scope: &Scope,
        cx: &mut App,
    ) -> bool {
        // The demo opens on its own made-up projects, with no extra shell.
        if !missing_installation
            || crate::demo::active()
            || cx
                .try_global::<Store>()
                .is_some_and(|store| store.kept_workspaces(scope).next().is_some())
        {
            return false;
        }
        let label = fl!("core-workspaces-default");
        Store::update(cx, |store| store.keep_default(scope, WORKSPACE, &label))
    }
}

/// The warning that the app keeps the most workspaces it can, and what
/// bounds them. It stays up: making room takes the user a moment.
pub(crate) fn too_many_workspaces() -> Flash {
    Flash::warning(fl!(
        "core-workspaces-too-many",
        host = MAX_HOST_WORKSPACES,
        total = MAX_WORKSPACES
    ))
    .sticky()
}

/// The warning for a workspace the app did not keep, saying why.
pub(crate) fn refused_workspace(refused: Refused) -> Flash {
    let text = match refused {
        Refused::HostFull => fl!("core-workspaces-host-full", most = MAX_HOST_WORKSPACES),
        Refused::AllFull => fl!("core-workspaces-all-full", most = MAX_WORKSPACES),
        Refused::FolderTooLong => fl!("core-workspaces-folder-too-long"),
        Refused::Invalid => fl!("core-workspaces-invalid"),
    };
    Flash::warning(text).sticky()
}

/// The name a new kept workspace in `cwd` gets: `label`, else its folder's,
/// and whether it is the user's. A name given that is not just its folder's
/// is, which a worktree row keeps rather than showing the branch.
pub(crate) fn kept_label(label: Option<&str>, cwd: Option<&Path>) -> (String, bool) {
    let named = cwd
        .and_then(|cwd| cwd.file_name())
        .map(|name| name.to_string_lossy().into_owned());
    let custom = label.is_some_and(|label| Some(label) != named.as_deref());
    let label = label
        .map(str::to_owned)
        .or(named)
        .unwrap_or_else(|| fl!("core-workspaces-default"));
    (label, custom)
}

pub(super) fn scope_of(window: &SheprdWindow) -> Scope {
    scope(&window.endpoints[window.selected_endpoint])
}
