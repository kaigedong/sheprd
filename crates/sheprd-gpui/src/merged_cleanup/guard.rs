//! A workspace's summary may lag a chat or omit another space in the same
//! checkout. Any sign of work vetoes cleanup, even after the dialog opens.

use super::{Action, AgentStatus, Candidate, Probe, Report, Skip, decide_status};
use crate::{
    SheprdWindow,
    browser::{self, Location, Store},
    core_terminals::Host,
};
use gpui::App;
use sheprd_client::ConnectTarget;
use std::{collections::HashSet, time::Instant};

fn busy(status: AgentStatus) -> bool {
    matches!(status, AgentStatus::Working | AgentStatus::Blocked)
}

impl SheprdWindow {
    pub(super) fn merged_decision(
        &self,
        candidate: &Candidate,
        report: &Report,
        status: AgentStatus,
        focused: bool,
        cx: &App,
    ) -> Result<Action, Skip> {
        let action = decide_status(candidate, report, status, focused)?;
        self.check_merged_activity(candidate, cx)?;
        Ok(action)
    }

    pub(crate) fn check_merged_activity(
        &self,
        candidate: &Candidate,
        cx: &App,
    ) -> Result<(), Skip> {
        let input = &candidate.input;
        // Kept local probes pin the folder, while the UI caches by repo and branch.
        if !self.selected_is_remote()
            && input.repo_key.as_deref().is_some_and(|key| {
                self.git.dirty(key, &input.branch) == Some(true)
                    || (self.git.running().is_some()
                        && self.git.tracked().is_some_and(|tracked| {
                            tracked.repo_key == input.repo_key && tracked.branch == input.branch
                        }))
            })
        {
            return Err(Skip::Dirty);
        }

        let sessions = self.sessions(self.selected_endpoint);
        let mut ids = HashSet::new();
        for workspace in sessions.workspaces() {
            let same_branch = workspace.branch.as_ref() == Some(&input.branch)
                && workspace.worktree.as_ref().map(|tree| &tree.key) == input.repo_key.as_ref();
            let same_folder = input.checkout.as_ref() == Some(&workspace.cwd);
            if workspace.id == candidate.workspace
                && (!same_branch || (input.checkout.is_some() && !same_folder))
            {
                return Err(Skip::HeadMoved);
            }
            if same_branch || same_folder {
                if busy(workspace.status) || workspace.tabs.iter().any(|tab| busy(tab.status)) {
                    return Err(Skip::AgentBusy);
                }
                ids.insert(workspace.id.as_str());
            }
        }
        if !ids.contains(candidate.workspace.as_str()) {
            return Err(Skip::HeadMoved);
        }
        // A core tab can belong to a Herdr 1 workspace. Check both sessions
        // even when the workspace itself appears in only one.
        if sessions.agents().any(|agent| {
            ids.contains(agent.workspace.as_str())
                && !matches!(agent.status, AgentStatus::Idle | AgentStatus::Done)
        }) || self.merged_panes_busy(&ids, cx)
        {
            return Err(Skip::AgentBusy);
        }
        Ok(())
    }

    fn merged_panes_busy(&self, ids: &HashSet<&str>, cx: &App) -> bool {
        let scope = browser::scope(&self.endpoints[self.selected_endpoint]);
        let host = Host::of(&scope);
        let chat_busy = |key: &str, advertised: bool| {
            self.chats.pane(key).map_or(advertised, |chat| {
                !chat.attached() || chat.session.blocks_cleanup()
            })
        };
        let core_busy = |terminal: &sheprd_backend::TerminalId| {
            let Some(info) = self.core_terminals.reported(&host, terminal) else {
                return true;
            };
            busy(info.agent)
                || (info.agent == AgentStatus::Unknown
                    && sheprd_core_client::agent_kind(info).is_some())
                || chat_busy(
                    &crate::chat::core_pane::key_on(&host, &info.id),
                    sheprd_core_client::convert::chat_endpoint(info).is_some(),
                )
        };
        // A newer snapshot may still be waiting for its matching surface.
        if let Some(snapshot) = self.live.latest_snapshot()
            && (snapshot
                .workspaces
                .iter()
                .any(|ws| ids.contains(ws.workspace_id.as_str()) && busy(ws.agent_status))
                || snapshot
                    .tabs
                    .iter()
                    .any(|tab| ids.contains(tab.workspace_id.as_str()) && busy(tab.agent_status))
                || snapshot.agents.iter().any(|agent| {
                    ids.contains(agent.workspace_id.as_str())
                        && (!matches!(agent.agent_status, AgentStatus::Idle | AgentStatus::Done)
                            || chat_busy(
                                &agent.pane_id,
                                agent
                                    .tokens
                                    .iter()
                                    .any(|(key, _)| key == sheprd_chat_protocol::TOKEN),
                            ))
                })
                || snapshot.panes.iter().any(|pane| {
                    ids.contains(pane.workspace_id.as_str()) && chat_busy(&pane.pane_id, false)
                }))
        {
            return true;
        }
        // A new split or starting chat may not have made the agent list yet.
        if let Some(store) = cx.try_global::<Store>() {
            for tab in store
                .in_scope(&scope)
                .filter(|tab| ids.contains(tab.workspace_id.as_str()))
            {
                let Some(Location::CoreTerminal {
                    panes,
                    observe: false,
                    ..
                }) = &tab.location
                else {
                    continue;
                };
                if panes.terminals().into_iter().any(core_busy)
                    || self
                        .core_terminals
                        .tab_layout(tab.id)
                        .is_some_and(|(live, _)| {
                            live != panes && live.terminals().into_iter().any(core_busy)
                        })
                {
                    return true;
                }
            }
        }
        false
    }
}

/// Only automatic suggestions watch for new changes. Dismissing the dialog
/// drops the check, including on hosts with no local Git status cache.
pub(crate) struct Suggestion {
    pub(crate) candidate: Candidate,
    next: Instant,
    probe: Option<Probe>,
}

impl Suggestion {
    pub(crate) fn new(candidate: &Candidate) -> Self {
        Self {
            candidate: candidate.clone(),
            next: Instant::now() + super::ASK_DEFER,
            probe: None,
        }
    }

    pub(crate) fn still_clean(&mut self, target: &ConnectTarget, cx: &App) -> bool {
        if let Some(probe) = &self.probe {
            let Some(result) = probe.poll() else {
                return true;
            };
            self.probe = None;
            self.next = Instant::now() + super::ASK_DEFER;
            return result.is_ok_and(|report| {
                decide_status(&self.candidate, &report, AgentStatus::Idle, true).is_ok()
            });
        }
        if Instant::now() >= self.next {
            self.probe = Some(Probe::start(self.candidate.clone(), target.clone(), cx));
        }
        true
    }
}
