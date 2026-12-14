//! Track the same bounded workspace badges the phone displays. The cache
//! fills one checkout at a time, so each PR needs its own silent baseline.

use crate::{
    control::pull_requests::{PullRequests, State, Tone, WorkspacePullRequest},
    hub::Layout,
    push::{Kind, Notification, Privacy, Urgency, excerpt},
};
use sheprd_chat_protocol::PullRequest;
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct ReadyPulls {
    boot: String,
    seen: HashMap<String, Seen>,
}

struct Seen {
    // A random thread name keeps repository names out of APNs metadata.
    pane: String,
    // None until the first ready head. A check rerun on that head stays quiet.
    ready_head: Option<String>,
}

impl ReadyPulls {
    pub(crate) fn update(&mut self, pulls: &PullRequests, privacy: Privacy) -> Vec<Notification> {
        if self.boot != pulls.boot_id {
            self.boot.clone_from(&pulls.boot_id);
            self.seen.clear();
        }
        let mut next = HashMap::new();
        let mut alerts = Vec::new();
        for entry in &pulls.entries {
            if entry.state != State::Open || next.contains_key(&entry.url) {
                continue;
            }
            let previous = self.seen.remove(&entry.url);
            let first = previous.is_none();
            let mut seen = previous.unwrap_or_else(|| Seen {
                pane: format!("pr:{}", uuid::Uuid::new_v4().simple()),
                ready_head: None,
            });
            if ready(pulls, &entry.url) {
                let changed = seen.ready_head.as_ref().is_none_or(|old| {
                    !old.is_empty() && !entry.head_oid.is_empty() && old != &entry.head_oid
                });
                if !first
                    && changed
                    && let Some(alert) = alert(entry, &seen.pane, privacy)
                {
                    alerts.push(alert);
                }
                if seen.ready_head.is_none() || !entry.head_oid.is_empty() {
                    seen.ready_head = Some(entry.head_oid.clone());
                }
            }
            next.insert(entry.url.clone(), seen);
        }
        self.seen = next;
        alerts
    }

    /// A desk hold can outlast the checkout. The badge cache refreshes
    /// incrementally and may not refresh at all once no branches remain.
    pub(crate) fn current(
        pulls: &PullRequests,
        layout: &Layout,
        notification: &Notification,
    ) -> bool {
        let Some(url) = notification.pr.as_deref() else {
            return false;
        };
        layout.connected
            && pulls.boot_id == layout.boot
            && ready(pulls, url)
            && pulls.entries.iter().any(|entry| {
                entry.url == url
                    && layout
                        .workspace(&entry.workspace_id)
                        .is_some_and(|workspace| workspace.matches_pull(entry))
            })
    }
}

// Two workspaces may be refreshed at different times. Wait for them to agree.
fn ready(pulls: &PullRequests, url: &str) -> bool {
    let mut matches = pulls.entries.iter().filter(|entry| entry.url == url);
    let Some(first) = matches.next() else {
        return false;
    };
    first.state == State::Open
        && first.tone == Tone::Ready
        && matches.all(|entry| {
            entry.state == State::Open
                && entry.tone == Tone::Ready
                && entry.head_oid == first.head_oid
        })
}

fn alert(entry: &WorkspacePullRequest, pane: &str, privacy: Privacy) -> Option<Notification> {
    let pull = PullRequest::parse(&entry.url)?;
    if pull.url != entry.url || pull.number != entry.number {
        return None;
    }
    Some(Notification {
        title: "Ready to merge".into(),
        subtitle: format!("{} #{}", pull.repo, pull.number),
        body: match privacy {
            Privacy::Generic => String::new(),
            Privacy::Excerpt => excerpt(&entry.title),
        },
        pr: Some(pull.url),
        kind: Kind::PrReady,
        urgency: Urgency::Normal,
        clear: false,
        ..Notification::cleared(pane)
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        control::pull_requests::{PullRequests, State, Tone, WorkspacePullRequest},
        hub::{Layout, Workspace},
        push::{Kind, Privacy, ReadyPulls},
    };

    fn snapshot(tone: Tone) -> PullRequests {
        PullRequests {
            boot_id: "boot".into(),
            entries: vec![WorkspacePullRequest {
                workspace_id: "w1".into(),
                cwd: "/src/api".into(),
                branch: "fix".into(),
                number: 7,
                url: "https://github.com/acme/api/pull/7".into(),
                tone,
                title: "Fix it".into(),
                state: State::Open,
                details: None,
                head_oid: "a".repeat(40),
            }],
            ..Default::default()
        }
    }

    fn layout() -> Layout {
        Layout {
            connected: true,
            boot: "boot".into(),
            working: 0,
            workspaces: vec![Workspace {
                id: "w1".into(),
                label: "API".into(),
                cwd: "/src/api".into(),
                branch: Some("fix".into()),
                worktree: None,
                session: None,
                chats: Vec::new(),
                terminals: Vec::new(),
            }],
        }
    }

    #[test]
    fn held_alert_requires_a_live_checkout_even_when_the_badge_stays_ready() {
        let mut tracker = ReadyPulls::default();
        tracker.update(&snapshot(Tone::Waiting), Privacy::Excerpt);
        let pulls = snapshot(Tone::Ready);
        let held = tracker.update(&pulls, Privacy::Excerpt);
        let current = |layout: &Layout| ReadyPulls::current(&pulls, layout, &held[0]);
        let mut live = layout();
        assert!(current(&live));
        assert!(!current(&Layout {
            connected: false,
            ..layout()
        }));
        assert!(!current(&Layout {
            boot: "new".into(),
            ..layout()
        }));
        live.workspaces[0].branch = None;
        assert!(!current(&live));
        live.workspaces[0].branch = Some("other".into());
        assert!(!current(&live));
        live.workspaces[0].branch = Some("fix".into());
        live.workspaces[0].cwd = "/elsewhere".into();
        assert!(!current(&live));
        live.workspaces.clear();
        assert!(!current(&live));
    }

    #[test]
    fn silent_baseline_and_one_alert_per_ready_head() {
        let mut tracker = ReadyPulls::default();
        let mut pulls = snapshot(Tone::Ready);
        assert!(tracker.update(&pulls, Privacy::Excerpt).is_empty());
        pulls.entries[0].tone = Tone::Waiting;
        assert!(tracker.update(&pulls, Privacy::Excerpt).is_empty());
        pulls.entries[0].tone = Tone::Ready;
        assert!(tracker.update(&pulls, Privacy::Excerpt).is_empty());
        pulls.entries[0].head_oid = "b".repeat(40);
        let alerts = tracker.update(&pulls, Privacy::Excerpt);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].kind, Kind::PrReady);
        assert_eq!(alerts[0].subtitle, "acme/api #7");
        assert_eq!(alerts[0].body, "Fix it");
        assert!(ReadyPulls::current(&pulls, &layout(), &alerts[0]));
        assert!(tracker.update(&pulls, Privacy::Excerpt).is_empty());
        pulls.entries[0].state = State::Merged;
        assert!(!ReadyPulls::current(&pulls, &layout(), &alerts[0]));
        assert!(tracker.update(&pulls, Privacy::Excerpt).is_empty());
    }

    #[test]
    fn duplicate_workspaces_wait_for_agreement_and_generic_hides_title() {
        let mut tracker = ReadyPulls::default();
        let mut pulls = snapshot(Tone::Waiting);
        pulls.entries.push(WorkspacePullRequest {
            workspace_id: "w2".into(),
            ..pulls.entries[0].clone()
        });
        assert!(tracker.update(&pulls, Privacy::Generic).is_empty());
        pulls.entries[0].tone = Tone::Ready;
        assert!(tracker.update(&pulls, Privacy::Generic).is_empty());
        pulls.entries[1].tone = Tone::Ready;
        let alerts = tracker.update(&pulls, Privacy::Generic);
        assert_eq!(alerts.len(), 1);
        assert!(alerts[0].body.is_empty());
        let mut remaining = layout();
        remaining.workspaces[0].id = "w2".into();
        assert!(ReadyPulls::current(&pulls, &remaining, &alerts[0]));
        pulls.entries.clear();
        assert!(!ReadyPulls::current(&pulls, &layout(), &alerts[0]));
    }
}
