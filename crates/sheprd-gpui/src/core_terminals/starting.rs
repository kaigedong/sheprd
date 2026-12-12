//! Places completed core starts in their captured workspace and editor group.
use crate::{
    SheprdWindow,
    browser::{Location, Scope, Store},
    core_terminals::{Error, Host, Purpose, panes::Panes, start::Starting},
    i18n::fl,
    window::Flash,
};
use gpui::{App, Context, Window};

impl SheprdWindow {
    pub(super) fn place_started_core_terminal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(starting) = &self.core_terminals.starting else {
            return;
        };
        let mut outcome = match starting.outcome.try_recv() {
            Ok(outcome) => outcome,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                if let Some(starting) = self.core_terminals.starting.take()
                    && let Some(tx) = starting.notify
                {
                    let _ = tx.send(Err("Terminal start was interrupted".into()));
                    self.forget_unstarted_space(&starting.purpose, window, cx);
                }
                return;
            }
        };
        let Some(Starting {
            purpose,
            host,
            fallback_shell,
            notify,
            ..
        }) = self.core_terminals.starting.take()
        else {
            return;
        };
        // The start restarted this computer's core, or found it restarted:
        // the window's link to the old one is gone, so take the start's link
        // to the new one before placing or ending the terminal through it.
        if let Some(core) = outcome.replaced()
            && host == Host::Local
        {
            self.adopt_local_core(core, cx);
        }
        let outcome = outcome.take();
        let info = match outcome {
            // Known at once, so a chat it labels attaches without waiting
            // for the next list.
            Ok(info) => {
                if info.id.is_tmux() {
                    self.core_terminals.record_tmux_state(&host, true);
                }
                match self.core_terminals.infos_of_mut(&host) {
                    Some(infos) => infos.insert(info),
                    None => info,
                }
            }
            Err(error) => {
                #[cfg(feature = "tmux")]
                if matches!(
                    error,
                    Error::Tmux(sheprd_tmux::Error::Command(_) | sheprd_tmux::Error::Io(_))
                ) {
                    self.core_terminals.record_tmux_state(&host, false);
                }
                if let Some(tx) = notify {
                    let _ = tx.send(Err(error.to_string()));
                    self.forget_unstarted_space(&purpose, window, cx);
                }
                self.show_start_failure(&error, cx);
                if !matches!(error, Error::StaleCore(_) | Error::StaleCoreRestart(_))
                    && let Some((backend, cwd)) = fallback_shell
                    && let Purpose::Tab {
                        scope,
                        workspace,
                        focus,
                        group,
                    } = purpose
                    && crate::browser::is_kept_id(&workspace)
                    && !self.kept_workspace_gone(&scope, &workspace, cx)
                    && self.kept_workspace_has_no_tabs(&scope, &workspace, cx)
                {
                    let shell = sheprd_backend::Spawn {
                        cwd,
                        ..Default::default()
                    };
                    self.start_on_provider(
                        Purpose::Tab {
                            focus,
                            scope,
                            workspace,
                            group,
                        },
                        shell,
                        None,
                        Some(backend),
                        cx,
                    );
                }
                return;
            }
        };
        match purpose {
            // The kept workspace it was for closed while it started: end it
            // rather than leave a shell no tab shows.
            Purpose::Tab {
                scope, workspace, ..
            } if self.kept_workspace_gone(&scope, &workspace, cx) => {
                self.end_core_terminal(&host, info.id);
                if let Some(tx) = notify {
                    let _ = tx.send(Err("The space closed before its terminal started".into()));
                }
            }
            Purpose::Tab {
                focus,
                scope,
                workspace,
                group,
            } => {
                let terminal = info.id.clone();
                let keeps_output = super::tabs::keeps_output(&info.labels);
                let setup = info
                    .labels
                    .contains_key(crate::worktree_scripts::SETUP_LABEL);
                let location = Location::core_terminal(Panes::single(info.id), false);
                let Some(id) = Store::update(cx, |store| {
                    store.open(scope.clone(), &workspace, Some(location), None)
                }) else {
                    self.end_core_terminal(&host, terminal);
                    self.show_flash(Flash::warning(fl!("core-terminals-too-many-tabs")), cx);
                    if let Some(tx) = notify {
                        let _ = tx.send(Err("Too many open tabs".into()));
                        let purpose = Purpose::Tab {
                            focus,
                            scope,
                            workspace,
                            group,
                        };
                        self.forget_unstarted_space(&purpose, window, cx);
                    }
                    return;
                };
                self.sync_core_views(cx);
                // Tabs opened in an unfocused workspace are skipped by
                // `sync_core_views`, which only loads the shown workspace;
                // load this tab without changing focus so background chats
                // attach and receive their prompt.
                self.load_core_tab(id, cx);
                // Known now, before a script that fails at once is listed
                // as finished, and no longer listed at all.
                if keeps_output && let Some(shown) = self.core_terminals.tabs.get_mut(&id) {
                    shown.keeps_output.insert(terminal.clone());
                }
                // An unfocused setup needs a live view to collect its exit.
                if setup
                    && !self
                        .core_terminals
                        .views
                        .contains_key(&(id, terminal.clone()))
                {
                    self.attach_core_views(
                        vec![(
                            id,
                            terminal.clone(),
                            sheprd_backend::Role::Active,
                            host.clone(),
                        )],
                        cx,
                    );
                }
                if focus {
                    self.show_browser_tab_in(group, id, window, cx);
                }
                if let Some(tx) = notify {
                    let pane = crate::chat::core_pane::key_on(&host, &terminal);
                    let _ = tx.send(Ok(pane));
                }
            }
            Purpose::Split { tab, at, axis } => {
                self.place_split(tab, &at, axis, (host, info.id), window, cx)
            }
        }
        cx.notify();
    }

    /// A start someone waits on (`space create`, `chat new --new-space`)
    /// gets no fallback shell, so its failure must not leave the space it
    /// was made for behind empty. Done here, not by the waiter, because the
    /// caller may have hung up or timed out before the start failed.
    fn forget_unstarted_space(
        &mut self,
        purpose: &Purpose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Purpose::Tab {
            scope, workspace, ..
        } = purpose
            && crate::browser::is_kept_id(workspace)
        {
            self.forget_empty_kept_workspace(scope, workspace, window, cx);
        }
    }

    fn kept_workspace_has_no_tabs(&self, scope: &Scope, workspace: &str, cx: &App) -> bool {
        let no_open = cx
            .try_global::<Store>()
            .is_some_and(|store| store.in_workspace(scope, workspace).next().is_none());
        let no_pending = !self.core_terminals.wanted.iter().any(|wanted| {
            matches!(
                &wanted.purpose,
                Purpose::Tab {
                    scope: queued_scope,
                    workspace: queued_workspace,
                    ..
                } if queued_scope == scope && queued_workspace == workspace
            )
        });
        no_open && no_pending
    }
}
