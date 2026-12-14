//! The state mods read, built from what the window already holds: each
//! listed host's sessions, Herdr 1's and the app's over Herdr 2 and tmux,
//! each workspace with its keeper and each tab and agent with its backend.
//! Usage and the pull request are not offered yet, so those topics read as
//! empty.

use crate::browser::{Location, Store};
use crate::{
    SheprdWindow,
    chat::{
        chats::ChatPane,
        rail_folds::RailSection,
        view::rail::{
            activity::{Group, elapsed, running_detail},
            short_path,
        },
    },
    i18n::fl,
    notifications::safe_text,
    pull_request::Tone as PrTone,
    state::ConnectionStatus,
};
use gpui::{App, Window};
use sheprd_backend::TerminalId;
use sheprd_chat_protocol::{Activity, ActivityState, PlanStatus};
use sheprd_client::protocol::AgentStatus as WireStatus;
use sheprd_mods::{
    Agent, AgentStatus, Backend, Chat, ChatActivity, ChatActivityState, ChatChangedFile,
    ChatLabels, ChatPlanItem, ChatPlanStatus, ChatPullRequest, Focus, Host, Keeper, State, Tab,
    Workspace,
};
#[cfg(feature = "reviews")]
use sheprd_mods::{ChatReviewFinding, ChatReviewService};
use sheprd_session::Keeper as SessionKeeper;

const RAIL_ROWS: usize = 24;

/// Maximum items copied into each list of [`sheprd_mods::Chat`], matching the
/// `sheprd-mods` table cap so huge agent plans or diffs stay bounded on the UI
/// thread.
pub(crate) const MAX_CHAT_ITEMS: usize = 512;

impl SheprdWindow {
    pub(crate) fn mods_state(&self, window: &Window, cx: &App) -> State {
        let mut state = State::default();
        let store = cx.try_global::<Store>();
        // A kept workspace's tabs are the app's: the one shown is the
        // active group's.
        let kept_tab = self
            .kept_in_front()
            .and_then(|_| self.group_pick(self.active_group()?))
            .and_then(|pick| match pick {
                crate::browser::Pick::Page(tab) => Some(tab.number().to_string()),
                _ => None,
            });
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            if !endpoint.enabled {
                continue;
            }
            let live = if index == self.selected_endpoint {
                &self.live
            } else {
                &endpoint.live
            };
            state.hosts.push(Host {
                id: endpoint.id.clone(),
                name: endpoint.label.clone(),
                connected: matches!(live.status, ConnectionStatus::Connected),
            });
            // Herdr 1's workspaces, then those the app keeps for Herdr 2 and tmux.
            let sessions = self.sessions(index);
            let selected = index == self.selected_endpoint;
            // The selected host's front is the window's; another host's is
            // the workspace its Herdr 1 reports focused.
            let front = if selected {
                self.browser_key().map(|(_, workspace)| workspace)
            } else {
                sessions
                    .herdr_1
                    .as_ref()
                    .and_then(|session| session.focused.clone())
            };
            for (keeper, session) in sessions.keyed() {
                for workspace in &session.workspaces {
                    let in_front = front.as_deref() == Some(workspace.id.as_str());
                    let shown = in_front.then_some(kept_tab.as_deref()).flatten();
                    state.workspaces.push(Workspace {
                        id: workspace.id.clone(),
                        host: endpoint.id.clone(),
                        name: workspace.label.clone(),
                        focused: in_front,
                        keeper: match keeper {
                            SessionKeeper::Herdr1 => Keeper::Herdr,
                            SessionKeeper::App => Keeper::Sheprd,
                        },
                        tabs: workspace
                            .tabs
                            .iter()
                            .map(|tab| Tab {
                                id: tab.id.clone(),
                                name: tab.label.clone(),
                                focused: tab.focused || shown == Some(tab.id.as_str()),
                                backend: tab_backend(store, keeper, &tab.id),
                            })
                            .collect(),
                    });
                }
                state
                    .agents
                    .extend(session.agents.iter().map(|agent| Agent {
                        id: agent.pane.clone(),
                        host: endpoint.id.clone(),
                        workspace: agent.workspace.clone(),
                        name: agent.name.clone(),
                        status: status(agent.status),
                        backend: pane_backend(keeper, &agent.pane),
                    }));
            }
            if selected {
                let workspace = front.as_deref().and_then(|id| sessions.workspace(id));
                // A kept workspace's tabs are the app's; Herdr 1 names its own.
                let tab = match self.kept_in_front() {
                    Some(_) => kept_tab.clone(),
                    None => live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_tab_id.clone()),
                };
                state.focus = Some(Focus {
                    host: endpoint.id.clone(),
                    workspace: front.clone(),
                    tab,
                    name: workspace.map(|workspace| workspace.label.clone()),
                    path: workspace
                        .map(|workspace| workspace.cwd.clone())
                        .filter(|path| !path.is_empty()),
                });
            }
        }
        if let Some(chat) = self
            .focused_chat_pane_id(window, cx)
            .as_deref()
            .and_then(|pane_id| self.chats.pane(pane_id))
            .filter(|chat| chat.available())
        {
            state.chat = Some(self.chat_mod_state(chat, crate::chat::now_ms(), cx));
        }
        state
    }

    /// The focused pane ID when the focused pane is an available chat.
    /// Checks herdr-core focus first, then Herdr 1's snapshot, and returns
    /// `None` when the user is viewing a non-chat pane.
    pub(crate) fn focused_chat_pane_id(&self, window: &Window, cx: &App) -> Option<String> {
        let pane_id = self.focused_core_key(window, cx).or_else(|| {
            self.live
                .snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.focused_pane_id.clone())
        })?;
        self.chats
            .pane(&pane_id)
            .is_some_and(ChatPane::available)
            .then_some(pane_id)
    }

    /// Builds the read-only [`sheprd_mods::Chat`] snapshot for one chat pane.
    pub(crate) fn chat_mod_state(&self, chat: &ChatPane, now_ms: u64, cx: &App) -> Chat {
        let transcript = chat.session.transcript();
        let convert_group = |section: RailSection| -> (Vec<ChatActivity>, String, String, String) {
            let group = Group::of(transcript, section);
            let summary = group.summary();
            let ended_count = group.ended.len();
            let ended_label = fl!("chat-rail-ended", count = ended_count);
            let more_label = more_label(ended_count);
            let items = group
                .running
                .into_iter()
                .chain(group.ended)
                .take(MAX_CHAT_ITEMS)
                .map(|item| chat_activity(item, transcript, now_ms))
                .collect();
            (items, summary, ended_label, more_label)
        };
        let (subagents, subagents_summary, subagents_ended, subagents_more) =
            convert_group(RailSection::Subagents);
        let (shells, shells_summary, shells_ended, shells_more) =
            convert_group(RailSection::Shells);
        let (monitors, monitors_summary, monitors_ended, monitors_more) =
            convert_group(RailSection::Monitors);
        let (tasks, tasks_summary, tasks_ended, tasks_more) = convert_group(RailSection::Tasks);
        let changed_count = chat.prepared.changed().len();
        let plan_count = transcript.plan.len();
        // The checkout's own shows beside what the agent lists, but is not
        // alone a reason to open the rail.
        let own = self
            .chat_own_pull_request(chat)
            .filter(|_| chat.rail_state.pinned_open || self.chat_rail_has_content(chat));
        let mentioned = transcript.mentioned_pull_requests(own.as_ref());
        let pulls: Vec<_> = own
            .iter()
            .map(|pull| (pull, false))
            .chain(mentioned.map(|pull| (pull, true)))
            .collect();
        let pr_count = pulls.len();
        let review_labels = self.chat_review_labels(chat);
        Chat {
            pane: chat.target.pane_id.clone(),
            busy: transcript.running().total() > 0,
            read_only: transcript.read_only,
            plan: transcript
                .plan
                .iter()
                .take(MAX_CHAT_ITEMS)
                .map(|step| ChatPlanItem {
                    content: safe_text(&step.content, 300),
                    status: match step.status {
                        PlanStatus::Pending => ChatPlanStatus::Pending,
                        PlanStatus::InProgress => ChatPlanStatus::InProgress,
                        PlanStatus::Completed => ChatPlanStatus::Completed,
                    },
                })
                .collect(),
            subagents,
            shells,
            monitors,
            tasks,
            changed: chat
                .prepared
                .changed()
                .iter()
                .take(MAX_CHAT_ITEMS)
                .map(|diff| ChatChangedFile {
                    path: diff.path.clone(),
                    short_path: safe_text(short_path(&diff.path), 200),
                    added: diff.lines.map(|lines| lines.added),
                    removed: diff.lines.map(|lines| lines.removed),
                })
                .collect(),
            pull_requests: pulls
                .into_iter()
                .take(MAX_CHAT_ITEMS)
                .map(|(pull, mentioned)| {
                    let known = self.chat_pull_request_known(pull, cx);
                    let title = known.title.unwrap_or_else(|| pull.repo.clone());
                    ChatPullRequest {
                        number: pull.number,
                        title: safe_text(&title, 200),
                        repo: safe_text(&pull.repo, 200),
                        url: pull.url.clone(),
                        mentioned,
                        tone: if mentioned {
                            Some("muted".to_owned()) // i18n: data
                        } else {
                            known.tone.map(pr_tone_name)
                        },
                    }
                })
                .collect(),
            reviews: self.chat_reviews_mod_state(chat),
            main_ci: self.chat_main_ci(chat).map(crate::chat::main_ci::mod_view),
            labels: ChatLabels {
                plan: fl!("chat-rail-plan"),
                pull_requests: fl!("chat-rail-pull-requests"),
                mentioned: fl!("chat-rail-mentioned"),
                subagents: fl!("chat-rail-subagents"),
                shells: fl!("chat-rail-shells"),
                monitors: fl!("chat-rail-monitors"),
                tasks: fl!("chat-rail-tasks"),
                changed: fl!("chat-rail-changed"),
                working: fl!("chat-rail-status-working"),
                running: fl!("chat-rail-status-running"),
                watching: fl!("chat-rail-status-watching"),
                done: fl!("chat-rail-status-done"),
                failed: fl!("chat-running-failed"),
                stopped: fl!("chat-running-stopped"),
                subagents_summary,
                shells_summary,
                monitors_summary,
                tasks_summary,
                subagents_ended,
                shells_ended,
                monitors_ended,
                tasks_ended,
                plan_more: more_label(plan_count),
                pull_requests_more: more_label(pr_count),
                subagents_more,
                shells_more,
                monitors_more,
                tasks_more,
                changed_more: more_label(changed_count),
                review_issues: fl!("reviews-rail-issues"),
                review_open_count: review_labels.summary,
                review_footer: review_labels.footer,
                review_fix_all: fl!("reviews-rail-fix-all"),
                review_refresh: fl!("reviews-rail-refresh"),
                review_trigger: fl!("reviews-rail-trigger"),
                review_triggering: fl!("reviews-rail-triggering"),
                review_more: review_labels.more,
                review_resolved: review_labels.resolved,
            },
        }
    }

    /// The review section's summary, footer, `+N more`, and resolved labels.
    #[cfg(feature = "reviews")]
    fn chat_review_labels(&self, chat: &ChatPane) -> ReviewLabels {
        let Some((reviews, targets, _)) = self.chat_reviews(chat) else {
            return ReviewLabels::default();
        };
        let footer = reviews.footer_label(targets.first().map(|t| t.pr_number));
        ReviewLabels {
            summary: reviews.summary_label(),
            footer,
            more: reviews.more_label(RAIL_ROWS),
            resolved: fl!("reviews-rail-resolved", count = reviews.resolved.len()),
        }
    }

    #[cfg(not(feature = "reviews"))]
    fn chat_review_labels(&self, _chat: &ChatPane) -> ReviewLabels {
        ReviewLabels::default()
    }

    #[cfg(feature = "reviews")]
    fn chat_reviews_mod_state(&self, chat: &ChatPane) -> Option<sheprd_mods::ChatReviews> {
        let (reviews, targets, key) = self.chat_reviews(chat)?;
        // The pull request Review queues, never another one's cached review.
        let primary_pr = targets.first().map(|t| t.pr_number);
        if !reviews.has_content() && !(reviews.signed_in() && primary_pr.is_some()) {
            return None;
        }
        let several = reviews.several();
        let map_finding = |merged: &crate::reviews::MergedFinding<'_>| -> ChatReviewFinding {
            let finding = merged.finding;
            let tone = match finding.severity {
                sheprd_review::Severity::P0 => "danger",
                sheprd_review::Severity::P1 => "warning",
                sheprd_review::Severity::P2 => "accent",
                sheprd_review::Severity::Info => "muted",
            };
            ChatReviewFinding {
                id: merged.qualified_id(),
                sources: if several {
                    merged.tags.clone()
                } else {
                    Vec::new()
                },
                source_names: merged.names.join(", "),
                title: safe_text(&finding.title, 200),
                severity: finding.severity.badge().to_owned(),
                tone: tone.to_owned(),
                location: finding
                    .location()
                    .map(|loc| safe_text(short_path(&loc), 120)),
                rule: finding.rule.as_deref().map(|r| safe_text(r, 48)),
                url: finding.url.clone(),
                is_security: finding.is_security(),
            }
        };
        let pick = |security: bool| -> Vec<ChatReviewFinding> {
            reviews
                .findings
                .iter()
                .filter(|m| m.finding.is_security() == security)
                .take(MAX_CHAT_ITEMS)
                .map(map_finding)
                .collect()
        };
        Some(sheprd_mods::ChatReviews {
            confidence_score: reviews.confidences().iter().map(|(_, s)| *s).max(),
            services: reviews
                .services
                .iter()
                .map(|s| ChatReviewService {
                    id: s.id.to_owned(),
                    name: s.name.to_owned(),
                    tag: s.tag.clone(),
                    confidence_score: s.insights.and_then(|i| i.best_confidence()),
                })
                .collect(),
            pr_number: primary_pr,
            triggering: self.review_services.is_triggering(&key),
            can_review: reviews.can_review(),
            incomplete: reviews.incomplete(),
            findings: reviews
                .findings
                .iter()
                .take(MAX_CHAT_ITEMS)
                .map(map_finding)
                .collect(),
            review_findings: pick(false),
            security_findings: pick(true),
            resolved_findings: reviews
                .resolved
                .iter()
                .take(MAX_CHAT_ITEMS)
                .map(map_finding)
                .collect(),
        })
    }

    #[cfg(not(feature = "reviews"))]
    fn chat_reviews_mod_state(&self, _chat: &ChatPane) -> Option<sheprd_mods::ChatReviews> {
        None
    }
}

/// The review section's host-made labels.
#[derive(Default)]
struct ReviewLabels {
    summary: String,
    footer: String,
    more: String,
    resolved: String,
}

fn more_label(count: usize) -> String {
    if count > RAIL_ROWS {
        fl!("chat-more", count = count - RAIL_ROWS)
    } else {
        String::new()
    }
}

fn chat_activity(
    activity: &Activity,
    transcript: &sheprd_chat_protocol::Transcript,
    now_ms: u64,
) -> ChatActivity {
    let label = safe_text(&activity.label, 200);
    let stop_label = fl!("chat-rail-stop", what = label.as_str());
    ChatActivity {
        call_id: activity.call_id.clone(),
        label,
        detail: activity
            .is_running()
            .then(|| running_detail(activity, transcript))
            .flatten(),
        state: match activity.state {
            ActivityState::Running => ChatActivityState::Running,
            ActivityState::Finished => ChatActivityState::Finished,
            ActivityState::Failed => ChatActivityState::Failed,
            ActivityState::Killed => ChatActivityState::Killed,
        },
        elapsed: elapsed(activity, now_ms),
        stoppable: activity.stoppable,
        stop_label,
    }
}

fn pr_tone_name(tone: PrTone) -> String {
    match tone {
        PrTone::Ready => "success",
        PrTone::Merged => "accent",
        PrTone::Waiting | PrTone::Queued | PrTone::Held => "warning",
        PrTone::Attention => "attention",
        PrTone::Muted => "muted",
    }
    .to_owned()
}

/// What runs a tab's terminals: Herdr 1 for its own tabs; for the app's,
/// tmux when its saved panes are tmux's, else herdr-core. Read from the
/// saved tab, so a workspace this window has not opened yet reads right.
pub(super) fn tab_backend(store: Option<&Store>, keeper: SessionKeeper, tab: &str) -> Backend {
    let runs_tmux = || {
        let number: u64 = tab.parse().ok()?;
        let saved = store?.tabs().find(|saved| saved.id.number() == number)?;
        match saved.location.as_ref()? {
            Location::CoreTerminal { panes, .. } => {
                Some(panes.terminals().into_iter().any(TerminalId::is_tmux))
            }
            _ => None,
        }
    };
    match keeper {
        SessionKeeper::Herdr1 => Backend::Herdr,
        SessionKeeper::App if runs_tmux() == Some(true) => Backend::Tmux,
        SessionKeeper::App => Backend::Core,
    }
}

/// What runs an agent's pane: an app-kept agent's pane is its terminal.
pub(super) fn pane_backend(keeper: SessionKeeper, pane: &str) -> Backend {
    match keeper {
        SessionKeeper::Herdr1 => Backend::Herdr,
        SessionKeeper::App if TerminalId::new(pane).is_ok_and(|id| id.is_tmux()) => Backend::Tmux,
        SessionKeeper::App => Backend::Core,
    }
}

fn status(status: WireStatus) -> AgentStatus {
    match status {
        WireStatus::Working => AgentStatus::Working,
        WireStatus::Blocked => AgentStatus::Blocked,
        WireStatus::Done => AgentStatus::Done,
        WireStatus::Idle | WireStatus::Unknown => AgentStatus::Idle,
    }
}
