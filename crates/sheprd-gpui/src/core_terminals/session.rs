//! The session over herdr-core: the app's herdr-core tabs, gathered in the
//! workspaces the app keeps for them, with the agent each terminal reports.

use crate::{
    SheprdWindow,
    browser::{Location, Scope, Store, scope},
    session_model::Sessions,
};
use gpui::App;
use sheprd_backend::TerminalId;
use sheprd_session::{CoreTab, CoreWorkspace, Session, Worktree, panes::Panes};
use std::sync::Arc;

impl SheprdWindow {
    /// The host whose herdr-core session the window keeps: the selected one
    /// when it is this computer, else this computer's first, so its Herdr 2
    /// agents still count while another host is shown.
    pub(crate) fn core_host(&self) -> Option<usize> {
        if !self.selected_is_remote() {
            return Some(self.selected_endpoint);
        }
        self.endpoints
            .iter()
            .position(|endpoint| !endpoint.connection.target.is_remote())
    }

    /// Rebuilds the herdr-core sessions from the store's workspaces and
    /// tabs, the shell shown in place of Herdr 1, and what each core last
    /// reported: this computer's, and each saved host's whose workspaces
    /// the app keeps there. Whether any changed.
    pub(crate) fn refresh_core_session(&mut self, cx: &mut App) -> bool {
        let mut checkouts_changed = false;
        let mut built = Vec::new();
        if let Some(index) = self.core_host() {
            let scope = scope(&self.endpoints[index]);
            self.keep_default_workspace(self.live_at(index).missing_installation, &scope, cx);
            self.keep_core_workspace_folders(&scope, cx);
            let mut folders: Vec<String> =
                cx.try_global::<Store>().map_or_else(Vec::new, |store| {
                    store
                        .kept_workspaces(&scope)
                        .filter_map(|workspace| {
                            self.core_workspace_cwd(store, &scope, &workspace.id)
                                .map(str::to_owned)
                        })
                        .collect()
                });
            folders.sort();
            folders.dedup();
            // The shown pane's checkout, for the Git and pull request chips.
            if let Some(folder) = self.shown_core_folder()
                && self
                    .core_terminals
                    .shown
                    .as_ref()
                    .is_some_and(|(tab, _)| self.core_terminals.host_of(*tab) == super::Host::Local)
                && !folders.contains(&folder)
            {
                folders.push(folder);
            }
            // Herdr 1 workspaces the daemon reports no worktree for, such as
            // one made in a repository with `herdr workspace create`, are
            // grouped by what Git says of their folders.
            let unreported = self.unreported_herdr_1_folders(index);
            folders.extend(unreported.iter().cloned());
            folders.sort();
            folders.dedup();
            checkouts_changed = self
                .core_terminals
                .checkouts
                .poll(folders, std::time::Instant::now());
            checkouts_changed |= self.keep_herdr_1_folder_checkouts(index, &unreported);
            let session = cx
                .try_global::<Store>()
                .map(|store| self.core_session_of(Some(index), store, &scope, cx))
                .unwrap_or_default();
            let herdr_1 = self.live_at(index).session();
            let linked = super::births::folders(herdr_1.as_deref(), &session);
            checkouts_changed |= self.core_terminals.births.poll(linked);
            built.push((scope, Arc::new(session)));
        }
        // A saved host with no Herdr 1 gathers its tabs in a workspace of
        // its own, as this computer does, while its core is not known to be
        // missing too. Kept anew, it opens a shell there, standing in for
        // the one Herdr 1 would show; the workspace goes again, still empty,
        // if that shell does not start.
        for index in 0..self.endpoints.len() {
            let endpoint = &self.endpoints[index];
            if !endpoint.connection.target.is_remote() || !endpoint.enabled {
                continue;
            }
            let scope = scope(endpoint);
            let host = super::Host::of(&scope);
            // A first shell that failed leaves no workspace behind, so it is
            // tried again, once that host's core may be dialled again.
            let tmux = self.config.terminal_backend == crate::config::TerminalBackend::Tmux;
            let missing = self.live_at(index).herdr_1_unavailable()
                && (tmux
                    || !self.core_terminals.lacks_core(&host)
                        && !self
                            .core_terminals
                            .hub_of(&host)
                            .is_some_and(super::Hub::cooling));
            if self.keep_default_workspace(missing, &scope, cx) {
                let purpose = super::Purpose::Tab {
                    focus: true,
                    group: None,
                    scope,
                    workspace: super::WORKSPACE.to_owned(),
                };
                self.start_core_program(purpose, sheprd_backend::Spawn::default(), cx);
            }
        }
        if let Some(store) = cx.try_global::<Store>() {
            let scopes = self.remote_core_scopes(store);
            for scope in scopes {
                self.keep_core_workspace_folders(&scope, cx);
                let store = cx.global::<Store>();
                let shown_folder = self
                    .core_terminals
                    .shown
                    .as_ref()
                    .filter(|(tab, _)| {
                        self.core_terminals.host_of(*tab) == super::Host::Remote(scope.clone())
                    })
                    .and_then(|_| self.shown_core_folder());
                let mut folders: Vec<_> = store
                    .kept_workspaces(&scope)
                    .filter_map(|workspace| {
                        self.core_workspace_cwd(store, &scope, &workspace.id)
                            .map(str::to_owned)
                    })
                    .collect();
                folders.sort();
                folders.dedup();
                if let Some(folder) = shown_folder
                    && !folders.contains(&folder)
                {
                    folders.push(folder);
                }
                if let Some(remote) = self.core_terminals.remote.get_mut(&scope) {
                    checkouts_changed |= remote.checkouts.poll_on(
                        folders,
                        std::time::Instant::now(),
                        remote.target.clone(),
                    );
                }
                let session = self.core_session_of(None, store, &scope, cx);
                built.push((scope, Arc::new(session)));
            }
        }
        self.keep_core_workspace_names(&built, cx);
        let orders: Vec<_> = cx.try_global::<Store>().map_or_else(Vec::new, |store| {
            built
                .iter()
                .map(|(scope, _)| {
                    let ids = store.mixed_order(scope).iter().map(String::as_str);
                    (scope.clone(), crate::session_model::Order::new(ids))
                })
                .collect()
        });
        let orders_changed = self.core_terminals.orders != orders;
        if orders_changed {
            self.core_terminals.orders = orders;
        }
        let unchanged = self.core_terminals.sessions == built;
        if !unchanged {
            let recency = &mut self.core_terminals.recency;
            recency.retain(|scope, _| built.iter().any(|(kept, _)| kept == scope));
            for (scope, session) in &built {
                recency.entry(scope.clone()).or_default().observe(
                    session
                        .agents
                        .iter()
                        .map(|agent| (agent.pane.as_str(), agent.status)),
                );
            }
            self.core_terminals.sessions = built;
        }
        !unchanged || checkouts_changed || orders_changed
    }

    /// The folders of this computer's Herdr 1 workspaces at `index` that the
    /// daemon reports no worktree for.
    fn unreported_herdr_1_folders(&self, index: usize) -> Vec<String> {
        let live = self.live_at(index);
        let Some(snapshot) = live.snapshot.as_deref() else {
            return Vec::new();
        };
        let mut folders: Vec<String> = crate::session_model::unreported_folders(snapshot)
            .map(str::to_owned)
            .collect();
        folders.sort();
        folders.dedup();
        folders
    }

    /// Hands Git's answers for `folders` to the Herdr 1 session at `index`,
    /// replacing them only when they changed so its session is not rebuilt
    /// on every tick. Whether they changed.
    fn keep_herdr_1_folder_checkouts(&mut self, index: usize, folders: &[String]) -> bool {
        let found: std::collections::HashMap<String, Worktree> = folders
            .iter()
            .filter_map(|cwd| {
                let checkout = self.core_terminals.checkouts.get(cwd)?;
                Some((
                    cwd.clone(),
                    Worktree {
                        key: checkout.key.clone(),
                        label: checkout.label.clone(),
                        linked: checkout.linked,
                    },
                ))
            })
            .collect();
        // The endpoint's state is the one each poll carries forward; the
        // window's copy of the selected one follows it.
        if *self.endpoints[index].live.folder_checkouts == found {
            return false;
        }
        let found = Arc::new(found);
        if index == self.selected_endpoint {
            self.live.folder_checkouts = found.clone();
        }
        self.endpoints[index].live.folder_checkouts = found;
        true
    }

    /// The saved hosts whose workspaces the app keeps for their herdr-core,
    /// in the window's order. Their sessions are built whether or not the
    /// host is shown, so the device tree lists them too.
    fn remote_core_scopes(&self, store: &Store) -> Vec<Scope> {
        self.endpoints
            .iter()
            .filter(|endpoint| endpoint.connection.target.is_remote())
            .map(scope)
            .filter(|scope| {
                store.kept_workspaces(scope).next().is_some()
                    || self.core_terminals.shown.as_ref().is_some_and(|(tab, _)| {
                        self.core_terminals.host_of(*tab) == super::Host::Remote(scope.clone())
                    })
            })
            .collect()
    }

    pub(crate) fn live_at(&self, index: usize) -> &crate::state::LiveState {
        if index == self.selected_endpoint {
            &self.live
        } else {
            &self.endpoints[index].live
        }
    }

    /// The session over the core `scope`'s workspaces start in. `local` is
    /// this computer's host, whose folders Git reads here and whose shell
    /// may stand in for Herdr 1; a saved host's has neither.
    fn core_session_of(
        &self,
        local: Option<usize>,
        store: &Store,
        scope: &Scope,
        cx: &App,
    ) -> Session {
        let checkouts = if local.is_some() {
            Some(&self.core_terminals.checkouts)
        } else {
            self.core_terminals
                .remote
                .get(scope)
                .map(|remote| &remote.checkouts)
        };
        let host = super::Host::of(scope);
        let workspaces = store.kept_workspaces(scope).map(|saved| {
            let mut workspace = CoreWorkspace::from(saved);
            if let Some(cwd) = self.core_workspace_cwd(store, scope, &saved.id) {
                workspace.cwd = cwd;
            }
            if let Some(checkout) = checkouts.and_then(|checkouts| checkouts.get(workspace.cwd)) {
                workspace.branch = checkout.branch.as_deref();
                workspace.worktree = Some(Worktree {
                    key: checkout.key.clone(),
                    label: checkout.label.clone(),
                    linked: checkout.linked,
                });
            }
            workspace
        });
        // The shell shown in place of Herdr 1 is no tab, but runs agents too.
        let shell = local
            .filter(|index| self.live_at(*index).missing_installation)
            .and_then(|_| self.core_fallback_view())
            .map(|view| Panes::single(view.read(cx).terminal().clone()));
        let tabs = store
            .in_scope(scope)
            .filter_map(|tab| match &tab.location {
                Some(Location::CoreTerminal {
                    panes,
                    observe: false,
                    ..
                }) => Some(CoreTab {
                    id: tab.id.number(),
                    panes,
                    title: &tab.title,
                    workspace_id: &tab.workspace_id,
                }),
                _ => None,
            })
            .chain(shell.as_ref().map(|panes| CoreTab {
                id: super::SHELL_TAB,
                panes,
                title: "",
                workspace_id: super::WORKSPACE,
            }));
        let focused = self
            .core_terminals
            .in_front
            .as_ref()
            .filter(|(front, _)| front == scope)
            .map(|(_, id)| id.as_str());
        let mut session = Session::core(workspaces, tabs, focused, |terminal| {
            self.core_terminals.reported(&host, terminal)
        });
        let home = if local.is_some() {
            sheprd_client::local_path::home_dir().map(|home| home.to_string_lossy().into_owned())
        } else {
            checkouts.and_then(|known| known.home()).map(str::to_owned)
        };
        crate::core_terminals::names::apply(
            &mut session,
            checkouts,
            home.as_deref().unwrap_or_default(),
            if local.is_some() && cfg!(windows) {
                sheprd_session::FolderStyle::Windows
            } else {
                sheprd_session::FolderStyle::Posix
            },
        );
        for workspace in &mut session.workspaces {
            workspace.ahead_behind =
                checkouts.and_then(|checkouts| checkouts.upstream(&workspace.cwd));
        }
        // Which agent each is, and what to call it, by the policy the
        // Overview and the attention service name agents with.
        for agent in &mut session.agents {
            let Some(info) = TerminalId::new(agent.pane.as_str())
                .ok()
                .and_then(|terminal| self.core_terminals.reported(&host, &terminal))
            else {
                continue;
            };
            agent.identity =
                sheprd_core_client::agent_kind(info).map(|kind| kind.name().to_owned());
            if let Some(name) = sheprd_core_client::agent_name(info) {
                agent.name = name;
            }
        }
        if local.is_some() {
            Self::add_t3_agents(&mut session, cx);
        }
        session
    }

    /// The pull request and Git status lookup of each kept workspace on the
    /// selected host that is a Git checkout on a branch, by workspace.
    pub(crate) fn kept_checkout_inputs(&self) -> Vec<(String, crate::pull_request::Input)> {
        let Some(core) = self.sessions(self.selected_endpoint).core else {
            return Vec::new();
        };
        core.workspaces
            .iter()
            .filter_map(|workspace| {
                let input = crate::pull_request::kept_input(workspace, self.selected_is_remote())?;
                Some((workspace.id.clone(), input))
            })
            .collect()
    }

    /// Puts `session` in place of the herdr-core session of this computer's
    /// host, as a core reporting its agents would.
    #[cfg(test)]
    pub(crate) fn set_core_session_for_test(&mut self, session: Session) {
        let Some(index) = self.core_host() else {
            return;
        };
        let scope = scope(&self.endpoints[index]);
        let sessions = &mut self.core_terminals.sessions;
        sessions.retain(|(known, _)| *known != scope);
        sessions.insert(0, (scope, Arc::new(session)));
    }

    /// The Herdr 2 terminal the user is in, for the agent steps to start
    /// from: the pane holding the keyboard, the stand-in shell when it does,
    /// else, unless a Herdr 1 pane has it, the pane in use of the Herdr 2
    /// tab shown, such as one whose native chat holds the keyboard.
    pub(crate) fn current_core_terminal(
        &self,
        window: &gpui::Window,
        cx: &App,
    ) -> Option<TerminalId> {
        if let Some((_, terminal)) = self.core_terminals.focused_pane(window, cx) {
            return Some(terminal);
        }
        if let Some(view) = self.core_fallback_view()
            && view.read(cx).focus_handle().contains_focused(window, cx)
        {
            return Some(view.read(cx).terminal().clone());
        }
        if self.focus.is_focused(window) {
            return None;
        }
        self.core_terminals
            .shown
            .as_ref()
            .map(|(_, terminal)| terminal.clone())
    }

    /// Drops what the window restored of every tab, as at launch before a
    /// workspace is shown.
    #[cfg(test)]
    pub(crate) fn forget_core_tabs_for_test(&mut self) {
        self.core_terminals.tabs.clear();
        self.core_terminals.views.clear();
    }

    /// The Herdr 2 agents of the host at `index` as the sidebar lists them,
    /// while the app keeps a session over that host's core.
    pub(crate) fn listed_core_agents(
        &self,
        index: usize,
    ) -> Option<crate::sidebar::CoreAgents<'_>> {
        let scope = scope(self.endpoints.get(index)?);
        let session = self.core_terminals.session_of(&scope)?;
        let host = super::Host::of(&scope);
        // The pane in use only marks this host's agent: IDs repeat across
        // cores.
        let shown = self
            .core_terminals
            .shown
            .as_ref()
            .filter(|(tab, _)| self.core_terminals.host_of(*tab) == host)
            .map(|(_, terminal)| terminal.as_str());
        let snapshot = self.live_at(index).snapshot.as_deref();
        let core = self
            .core_terminals
            .backend_of(&host)
            .map(|backend| backend.core().hello().core.id.as_str());
        let agents = session
            .agents
            .iter()
            .map(|agent| crate::sidebar::CoreAgent {
                agent,
                core,
                session,
                snapshot,
                info: TerminalId::new(agent.pane.as_str())
                    .ok()
                    .and_then(|terminal| self.core_terminals.reported(&host, &terminal)),
                focused: shown == Some(agent.pane.as_str()),
            })
            .collect();
        Some(crate::sidebar::CoreAgents {
            index,
            answers: self.core_terminals.answers(&host),
            agents,
            recency: self.core_terminals.recency.get(&scope),
        })
    }

    /// When this host's herdr-core agent last changed status, on the shared
    /// recency clock.
    pub(crate) fn core_agent_recency(&self, index: usize, pane: &str) -> u64 {
        let Some(endpoint) = self.endpoints.get(index) else {
            return 0;
        };
        self.core_terminals
            .recency
            .get(&scope(endpoint))
            .map_or(0, |recency| recency.of(pane))
    }

    /// The sessions of the host at `index`: Herdr 1's, and herdr-core's
    /// when the app keeps a session over that host's core.
    pub(crate) fn sessions(&self, index: usize) -> Sessions {
        let live = if index == self.selected_endpoint {
            &self.live
        } else {
            &self.endpoints[index].live
        };
        let scope = scope(&self.endpoints[index]);
        let core = self.core_terminals.session_of(&scope).cloned();
        let core_answers = self.core_terminals.answers(&super::Host::of(&scope));
        // Only this computer's folders can be read here.
        let births = if self.core_host() == Some(index) && scope.is_local() {
            self.core_terminals.births.births()
        } else {
            crate::session_model::Births::default()
        };
        let order = (self.core_terminals.orders.iter())
            .find(|(known, _)| *known == scope)
            .map(|(_, order)| order.clone())
            .unwrap_or_default();
        Sessions {
            births,
            order,
            core,
            core_answers,
            herdr_1: live.session(),
            marks: Default::default(),
        }
    }
}
