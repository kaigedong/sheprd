//! Gather only the target's chats and terminals, in focus order.

use crate::naming::{
    Field,
    work::{Reach, Reading, Terminal},
};
use crate::{SheprdWindow, browser::TabId};
use sheprd_chat_protocol::{Agent, excerpt};

/// Chats read at most; the first is the one asked.
const MAX_CHATS: usize = 4;
/// Terminals read at most.
const MAX_TERMINALS: usize = 6;

#[derive(Debug, Default)]
pub(super) struct Sources {
    pub(super) reading: Reading,
    first_agent: Option<String>,
}

impl Sources {
    pub(super) fn agent(&self) -> Option<Agent> {
        match self.first_agent.as_deref() {
            Some(name) => sheprd_client::one_shot::naming_agent(name),
            None => Some(Agent::Claude),
        }
    }

    fn note_agent(&mut self, name: &str) {
        if self.first_agent.is_none() && !name.is_empty() {
            self.first_agent = Some(name.to_owned());
        }
    }

    /// An observed terminal already contributes its chat transcript.
    fn add_chat(&mut self, window: &SheprdWindow, key: &str) -> bool {
        let Some(pane) = window.chats.pane(key) else {
            return false;
        };
        if self.reading.chats.len() < MAX_CHATS {
            let transcript = pane.session.transcript();
            self.note_agent(&transcript.agent);
            self.reading
                .chats
                .push((transcript.agent.clone(), excerpt::transcript(transcript)));
        }
        true
    }

    fn add_terminal(&mut self, terminal: Terminal) {
        if self.reading.terminals.len() < MAX_TERMINALS {
            if let Some(agent) = &terminal.agent {
                self.note_agent(agent);
            }
            self.reading.terminals.push(terminal);
        }
    }
}

impl SheprdWindow {
    /// What the open rename dialog for `field` names holds, if it is still
    /// open on something this window shows.
    pub(super) fn naming_sources(&self, field: Field, cx: &gpui::App) -> Option<Sources> {
        match field {
            Field::Tab => {
                let panes = self.tab_menu_panes()?;
                self.herdr_naming_sources(|pane| panes.contains(&pane.pane_id))
            }
            Field::Workspace => {
                let target = self.menu.workspace_target()?;
                let workspace = target.id();
                if target.keeper() == sheprd_session::Keeper::App {
                    let scope = crate::browser::scope(self.endpoints.get(self.selected_endpoint)?);
                    let mut tabs = self.core_terminals.workspace_tabs(&scope, workspace);
                    if let Some((active, _)) = self.shown_core_pane(cx) {
                        tabs.sort_by_key(|tab| *tab != active);
                    }
                    return Some(self.core_naming_sources(&tabs));
                }
                self.herdr_naming_sources(|pane| pane.workspace_id == workspace)
            }
            Field::CoreTab => {
                let tab = self.menu.core.as_ref()?.target().tab();
                Some(self.core_naming_sources(&[tab]))
            }
        }
    }

    /// The Herdr 1 panes `wanted` picks from the selected host's snapshot,
    /// the focused one first.
    fn herdr_naming_sources(
        &self,
        wanted: impl Fn(&sheprd_client::protocol::ClientShellPane) -> bool,
    ) -> Option<Sources> {
        let snapshot = self.live.snapshot.as_deref()?;
        let endpoint = self.endpoints.get(self.selected_endpoint)?;
        // A host the `herdr` CLI cannot reach, or a client that cannot run
        // its scripts, still has its chats read.
        let host = crate::pane_move::refusal(&endpoint.connection.target)
            .is_none()
            .then(|| crate::pane_move::host_for(&endpoint.connection.target).ok())
            .flatten();
        let mut panes: Vec<_> = snapshot.panes.iter().filter(|pane| wanted(pane)).collect();
        panes.sort_by_key(|pane| !pane.focused);
        let mut sources = Sources::default();
        for pane in panes {
            if sources.add_chat(self, &pane.pane_id) {
                continue;
            }
            let Some(host) = &host else {
                continue;
            };
            let agent = snapshot
                .agents
                .iter()
                .find(|agent| agent.pane_id == pane.pane_id && agent.agent.is_some())
                .map(|agent| display_name(crate::sidebar::agent_name(agent)));
            sources.add_terminal(Terminal {
                agent,
                reach: Reach::Herdr {
                    host: host.clone(),
                    pane: pane.pane_id.clone(),
                },
            });
        }
        Some(sources)
    }

    /// The herdr-core terminals of `tabs`, each read through its own host.
    fn core_naming_sources(&self, tabs: &[TabId]) -> Sources {
        let core = &self.core_terminals;
        let mut sources = Sources::default();
        for &tab in tabs {
            let host = core.host_of(tab);
            let backend = core.host_backend(&host);
            let mut terminals = core.tab_terminals(tab);
            terminals.sort_by_key(|terminal| Some(*terminal) != core.active_terminal(tab));
            for terminal in terminals {
                let key = crate::chat::core_pane::key_on(&host, terminal);
                if sources.add_chat(self, &key) {
                    continue;
                }
                let Some(backend) = backend else {
                    continue;
                };
                let reported = core
                    .info(tab, terminal)
                    .and_then(sheprd_core_client::agent_name);
                sources.add_terminal(Terminal {
                    agent: reported.as_deref().map(display_name),
                    reach: Reach::Core {
                        backend: backend.clone(),
                        terminal: terminal.clone(),
                    },
                });
            }
        }
        sources
    }
}

/// What a terminal agent is called on a button: a known agent's own name,
/// as its chats show it (`claude` is Claude), else the name it goes by.
pub(super) fn display_name(name: &str) -> String {
    name.parse::<Agent>()
        .map_or_else(|_| name.to_owned(), |agent| agent.display_name().to_owned())
}

#[cfg(test)]
mod tests {
    use crate::naming::sources::Sources;
    use sheprd_chat_protocol::Agent;

    #[test]
    fn the_first_agent_in_focus_order_owns_the_request() {
        let mut sources = Sources::default();
        sources.note_agent("codex");
        sources.note_agent("Claude");
        assert_eq!(sources.agent(), Some(Agent::Codex));

        let mut custom = Sources::default();
        custom.note_agent("custom");
        custom.note_agent("Codex");
        assert_eq!(custom.agent(), None);
    }
}
