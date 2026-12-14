//! The `rail-panels`, `rail-panels-checks`, `rail-panels-checks-running`,
//! `rail-panels-customize`, `rail-panels-empty`,
//! `rail-panels-worktree`, and `rail-panels-worktree-customize` preview cases:
//! native screenshots of the enriched GitHub PR stats, agent-authored and
//! worktree-scoped `RailPanel` components, `Sections` customize/reorder panel,
//! and the on-demand empty sidebar.

use sheprd_chat_protocol::{
    Entry, EntryId, EntryKind, PlanEntry, PlanPriority, PlanStatus, PullRequest, PullRequestAction,
    RailAction, RailBadge, RailButton, RailCheckItem, RailComponent, RailKvRow, RailListItem,
    RailMetric, RailPanel, RailProgress, RailSource, RailStat, RailTone, SessionInfo, Tool,
    ToolContent, ToolKind, ToolStatus, Transcript, WorktreeRailPanel,
};

const REPO: &str = "sheprd-labs/sheprd"; // i18n: data

pub(super) fn apply(transcript: &mut Transcript, case: &str) {
    if case == "rail-panels-empty" {
        transcript.entries.clear();
        return;
    }
    if case.starts_with("rail-panels-checks") {
        let running = case.ends_with("running");
        transcript.rail_panels = crate::chat::rail_run::preview::panel(running)
            .into_iter()
            .collect();
        return;
    }
    if case.starts_with("rail-panels-worktree") {
        apply_worktree(transcript);
        return;
    }
    transcript.entries = vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                guest: None,
                text: "Verify the release checklist, summarize PR #2050 stats, and post live status panels in the right sidebar.".into(), // i18n: data
                files: 0,
                note: None,
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::Tool(Tool {
                call_id: "edit-rail".into(), // i18n: data
                content: vec![ToolContent::Diff {
                    path: "/work/crates/sheprd-gpui/src/chat/view/rail/components.rs".into(), // i18n: data
                    old: Some("pub(super) fn render_stat_strip() {}\n".into()), // i18n: data
                    new: "pub(super) fn render_stat_strip(items: &[RailStat]) {}\n".into(), // i18n: data
                }],
                kind: ToolKind::Edit,
                locations: Vec::new(),
                parent: None,
                started_ms: None,
                status: ToolStatus::Completed,
                title: "Edit components.rs".into(), // i18n: data
            }),
        },
        Entry {
            id: EntryId(3),
            kind: EntryKind::Agent {
                text: "Published **Release readiness** and **Code review** panels to the right sidebar via `sheprd-rail` MCP. GitHub PR #2050 shows commits, comments, unresolved review threads, CI checks, and diff stats. Drag any section title to reorder or open **Sections** to toggle visibility.".into(), // i18n: data
            },
        },
    ];
    transcript.plan = vec![
        PlanEntry {
            content: "Add bounded RailPanel wire types and MCP server".into(), // i18n: data
            priority: PlanPriority::High,
            status: PlanStatus::Completed,
        },
        PlanEntry {
            content: "Render enriched GitHub PR stats and section drag-and-drop".into(), // i18n: data
            priority: PlanPriority::High,
            status: PlanStatus::Completed,
        },
        PlanEntry {
            content: "Capture native dark and light screenshots for PR #2050".into(), // i18n: data
            priority: PlanPriority::Medium,
            status: PlanStatus::InProgress,
        },
    ];
    transcript.pull_requests = PullRequest::new(
        REPO,
        2050,
        vec![PullRequestAction::Pushed, PullRequestAction::Created],
    )
    .into_iter()
    .collect();
    transcript.rail_panels = vec![
        RailPanel {
            id: "release-readiness".into(),    // i18n: data
            title: "Release readiness".into(), // i18n: data
            icon: None,
            badge: Some(RailBadge {
                text: "4/5".into(), // i18n: data
                tone: RailTone::Accent,
            }),
            pinned: true,
            below_header: None,
            body: vec![
                RailComponent::Progress(RailProgress {
                    id: Some("suite".into()),                 // i18n: data
                    label: Some("Verification suite".into()), // i18n: data
                    value: Some(80),
                    max: 100,
                    caption: Some("4 / 5 gates".into()), // i18n: data
                    tone: RailTone::Success,
                    indeterminate: false,
                    segments: Vec::new(),
                }),
                RailComponent::Grid {
                    cols: 2,
                    items: vec![
                        RailMetric {
                            label: "Unit tests".into(), // i18n: data
                            value: "419".into(),        // i18n: data
                            delta: Some("pass".into()), // i18n: data
                            tone: RailTone::Success,
                        },
                        RailMetric {
                            label: "File ceiling".into(), // i18n: data
                            value: "776 ln".into(),       // i18n: data
                            delta: Some("< 1k".into()),   // i18n: data
                            tone: RailTone::Accent,
                        },
                    ],
                },
                RailComponent::Checklist {
                    id: Some("gates".into()), // i18n: data
                    items: vec![
                        RailCheckItem {
                            id: "fmt".into(),                        // i18n: data
                            label: "cargo fmt & keep-sorted".into(), // i18n: data
                            checked: true,
                            detail: None,
                            badge: Some(RailBadge {
                                text: "ok".into(), // i18n: data
                                tone: RailTone::Success,
                            }),
                            interactive: true,
                        },
                        RailCheckItem {
                            id: "i18n".into(),                          // i18n: data
                            label: "Fluent l10n keys validated".into(), // i18n: data
                            checked: true,
                            detail: Some("17,615 messages across 807 files".into()), // i18n: data
                            badge: None,
                            interactive: true,
                        },
                        RailCheckItem {
                            id: "qa".into(),                                        // i18n: data
                            label: "Attach native dark & light screenshots".into(), // i18n: data
                            checked: false,
                            detail: None,
                            badge: Some(RailBadge {
                                text: "now".into(), // i18n: data
                                tone: RailTone::Warning,
                            }),
                            interactive: true,
                        },
                    ],
                },
                RailComponent::Actions {
                    buttons: vec![
                        RailButton {
                            label: "Merge PR".into(), // i18n: data
                            tone: RailTone::Success,
                            action: RailAction::MergePullRequest {
                                url: PullRequest::url_of(REPO, 2050),
                            },
                            when: vec![sheprd_chat_protocol::RailWhen::PrReady {
                                url: PullRequest::url_of(REPO, 2050),
                            }],
                        },
                        RailButton {
                            label: "Fix this".into(), // i18n: data
                            tone: RailTone::Danger,
                            action: RailAction::Send {
                                prompt: "Re-run the verification suite and fix what fails".into(), // i18n: data
                            },
                            when: Vec::new(),
                        },
                        RailButton {
                            label: "Copy SHA".into(), // i18n: data
                            tone: RailTone::Normal,
                            action: RailAction::Copy {
                                text: "bc17baf81".into(), // i18n: data
                            },
                            when: Vec::new(),
                        },
                    ],
                },
            ],
        },
        RailPanel {
            id: "review-signals".into(), // i18n: data
            title: "Code review".into(), // i18n: data
            icon: None,
            badge: Some(RailBadge {
                text: "4/5".into(), // i18n: data
                tone: RailTone::Success,
            }),
            pinned: false,
            below_header: None,
            body: vec![
                RailComponent::Score {
                    id: Some("confidence".into()),          // i18n: data
                    label: Some("Confidence score".into()), // i18n: data
                    value: 4,
                    max: 5,
                    tone: RailTone::Success,
                    hint: Some("Ready after 1 check".into()), // i18n: data
                },
                RailComponent::StatStrip {
                    items: vec![
                        RailStat {
                            icon: None,
                            label: "27 files".into(), // i18n: data
                            tone: RailTone::Normal,
                        },
                        RailStat {
                            icon: None,
                            label: "0 unwrap".into(), // i18n: data
                            tone: RailTone::Success,
                        },
                        RailStat {
                            icon: None,
                            label: "rev 10".into(), // i18n: data
                            tone: RailTone::Purple,
                        },
                    ],
                },
                RailComponent::Kv {
                    rows: vec![
                        RailKvRow {
                            key: "Protocol".into(),          // i18n: data
                            value: "sheprd-chat v10".into(), // i18n: data
                            mono: true,
                            copy: true,
                            url: None,
                            badge: None,
                        },
                        RailKvRow {
                            key: "MCP server".into(),    // i18n: data
                            value: "sheprd-rail".into(), // i18n: data
                            mono: true,
                            copy: false,
                            url: None,
                            badge: Some(RailBadge {
                                text: "stdio".into(), // i18n: data
                                tone: RailTone::Accent,
                            }),
                        },
                    ],
                },
                RailComponent::List {
                    id: None,
                    items: vec![RailListItem {
                        title: "rail/controls.rs".into(), // i18n: data
                        subtitle: Some("Extracted interactive controls (354 lines)".into()), // i18n: data
                        value: Some("354".into()), // i18n: data
                        dot: RailTone::Success,
                        badge: None,
                        spark: Some(35),
                        mono: true,
                        action: None,
                    }],
                },
            ],
        },
    ];
}

fn apply_worktree(transcript: &mut Transcript) {
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: Some("/work/sheprd".into()), // i18n: data
        id: "preview-worktree".into(),    // i18n: data
        title: None,
    });
    transcript.entries = vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                guest: None,
                text: "Continue implementing the attachment cache while the security-check automation runs in the background.".into(), // i18n: data
                files: 0,
                note: None,
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::Tool(Tool {
                call_id: "read-cache".into(), // i18n: data
                content: vec![ToolContent::Text {
                    text: "pub fn open_attachment(root: &Path, rel: &Path) -> io::Result<File>".into(), // i18n: data
                }],
                kind: ToolKind::Read,
                locations: vec!["crates/sheprd-acp/src/files.rs:84".into()], // i18n: data
                parent: None,
                started_ms: None,
                status: ToolStatus::Completed,
                title: "Read crates/sheprd-acp/src/files.rs".into(), // i18n: data
            }),
        },
        Entry {
            id: EntryId(3),
            kind: EntryKind::Agent {
                text: "I'm reviewing `files.rs` in this tab. Notice the right pane already shows the live **Security Check** progress bar from the running automation and two **Security Findings** published by the background audit agent for this worktree—use **Fix high finding** to draft the fix directly here.".into(), // i18n: data
            },
        },
    ];
    transcript.worktree_rail_panels = vec![
        WorktreeRailPanel {
            panel: RailPanel {
                id: "automation-run-run-42".into(), // i18n: data
                title: "Security Check".into(),     // i18n: data
                icon: None,
                badge: Some(RailBadge {
                    text: "1/2".into(), // i18n: data
                    tone: RailTone::Accent,
                }),
                pinned: true,
                below_header: Some(RailProgress {
                    id: Some("automation-progress".into()),     // i18n: data
                    label: Some("Agent security audit".into()), // i18n: data
                    value: Some(1),
                    max: 2,
                    caption: Some("step 2 of 2 · running".into()), // i18n: data
                    tone: RailTone::Accent,
                    indeterminate: false,
                    segments: Vec::new(),
                }),
                body: vec![
                    RailComponent::Checklist {
                        id: Some("steps".into()), // i18n: data
                        items: vec![
                            RailCheckItem {
                                id: "scan".into(),                          // i18n: data
                                label: "Static audit & secret scan".into(), // i18n: data
                                checked: true,
                                detail: None,
                                badge: Some(RailBadge {
                                    text: "ok".into(), // i18n: data
                                    tone: RailTone::Success,
                                }),
                                interactive: false,
                            },
                            RailCheckItem {
                                id: "agent".into(),                             // i18n: data
                                label: "Audit worktree diff with agent".into(), // i18n: data
                                checked: false,
                                detail: Some("Publishing findings to worktree rail".into()), // i18n: data
                                badge: Some(RailBadge {
                                    text: "running".into(), // i18n: data
                                    tone: RailTone::Accent,
                                }),
                                interactive: false,
                            },
                        ],
                    },
                    RailComponent::StatStrip {
                        items: vec![
                            RailStat {
                                icon: None,
                                label: "security-check".into(), // i18n: data
                                tone: RailTone::Normal,
                            },
                            RailStat {
                                icon: None,
                                label: "2 steps".into(), // i18n: data
                                tone: RailTone::Accent,
                            },
                            RailStat {
                                icon: None,
                                label: "14s".into(), // i18n: data
                                tone: RailTone::Normal,
                            },
                        ],
                    },
                ],
            },
            source: RailSource::Automation,
            owner: Some("security-check".into()), // i18n: data
            run_id: Some(42),
            updated_at: Some(1_736_000_200),
        },
        WorktreeRailPanel {
            panel: RailPanel {
                id: "security-findings".into(),    // i18n: data
                title: "Security Findings".into(), // i18n: data
                icon: None,
                badge: Some(RailBadge {
                    text: "2 issues".into(), // i18n: data
                    tone: RailTone::Danger,
                }),
                pinned: true,
                below_header: None,
                body: vec![
                    RailComponent::Grid {
                        cols: 2,
                        items: vec![
                            RailMetric {
                                label: "High".into(),       // i18n: data
                                value: "1".into(),          // i18n: data
                                delta: Some("path".into()), // i18n: data
                                tone: RailTone::Danger,
                            },
                            RailMetric {
                                label: "Medium".into(),       // i18n: data
                                value: "1".into(),            // i18n: data
                                delta: Some("attach".into()), // i18n: data
                                tone: RailTone::Warning,
                            },
                        ],
                    },
                    RailComponent::List {
                        id: Some("findings".into()), // i18n: data
                        items: vec![
                            RailListItem {
                                title: "Unchecked path canonicalization".into(), // i18n: data
                                subtitle: Some("crates/sheprd-acp/src/files.rs:84".into()), // i18n: data
                                value: None,
                                dot: RailTone::Danger,
                                badge: Some(RailBadge {
                                    text: "HIGH".into(), // i18n: data
                                    tone: RailTone::Danger,
                                }),
                                spark: None,
                                mono: false,
                                action: None,
                            },
                            RailListItem {
                                title: "Missing backoff on attach retry".into(), // i18n: data
                                subtitle: Some("crates/sheprd-acp/src/attach.rs:142".into()), // i18n: data
                                value: None,
                                dot: RailTone::Warning,
                                badge: Some(RailBadge {
                                    text: "MED".into(), // i18n: data
                                    tone: RailTone::Warning,
                                }),
                                spark: None,
                                mono: false,
                                action: None,
                            },
                        ],
                    },
                    RailComponent::Actions {
                        buttons: vec![
                            RailButton {
                                label: "Fix high finding".into(), // i18n: data
                                tone: RailTone::Danger,
                                action: RailAction::Draft {
                                    prompt: "Fix the unchecked path canonicalization in crates/sheprd-acp/src/files.rs:84".into(), // i18n: data
                                },
                                when: Vec::new(),
                            },
                            RailButton {
                                label: "Copy report".into(), // i18n: data
                                tone: RailTone::Normal,
                                action: RailAction::Copy {
                                    text: "HIGH: crates/sheprd-acp/src/files.rs:84\nMED: crates/sheprd-acp/src/attach.rs:142".into(), // i18n: data
                                },
                                when: Vec::new(),
                            },
                        ],
                    },
                ],
            },
            source: RailSource::Agent,
            owner: Some("security-audit".into()), // i18n: data
            run_id: Some(42),
            updated_at: Some(1_736_000_180),
        },
    ];
    transcript.rail_panels = vec![RailPanel {
        id: "tab-context".into(),  // i18n: data
        title: "Tab notes".into(), // i18n: data
        icon: None,
        badge: Some(RailBadge {
            text: "local".into(), // i18n: data
            tone: RailTone::Normal,
        }),
        pinned: false,
        below_header: None,
        body: vec![RailComponent::Kv {
            rows: vec![RailKvRow {
                key: "Scope".into(),           // i18n: data
                value: "this tab only".into(), // i18n: data
                mono: true,
                copy: false,
                url: None,
                badge: None,
            }],
        }],
    }];
}

#[cfg(feature = "mockup")]
pub(super) fn seed(cache: &mut crate::pull_request::Cache) {
    use crate::pull_request::{Input, State, green_fixture};
    let Ok(mut pr) = green_fixture() else {
        return;
    };
    pr.number = 2050;
    pr.url = PullRequest::url_of(REPO, 2050);
    pr.title = "Agent right-sidebar panels, reordering, and PR stats".into(); // i18n: data
    pr.state = State::Open;
    pr.is_draft = false;
    pr.additions = 3120;
    pr.deletions = 184;
    pr.changed_files = 27;
    pr.commits_count = 6;
    pr.comments_count = 9;
    pr.review_threads_total = 4;
    pr.review_threads_unresolved = 2;
    let input = Input {
        checkout: None,
        repo_key: Some("/preview/.git".into()),  // i18n: data
        branch: "feat/agent-rail-panels".into(), // i18n: data
    };
    cache.seed(input, pr, std::time::Instant::now());
}

pub(super) fn seed_automations(automations: &mut crate::automations::Automations, pane_id: &str) {
    use crate::automations::{ChatRun, Machine, Read, Wanted, unix_now};
    use crate::teleport::Host;
    use sheprd_automation::report::{
        Daemon, HostCaps, InputKind, PROTOCOL, Reason, RunDetail, RunInput, RunState, RunSummary,
        ScriptState, ScriptStatus, Status, StepRecord, StepState, Terminals, Tokens, TriggerStatus,
        Usage,
    };
    use sheprd_client::ConnectTarget;
    use std::sync::Arc;

    let Ok(host) = Host::new(&ConnectTarget::Local) else {
        return;
    };
    let now = unix_now();
    let status = Status {
        protocol: PROTOCOL,
        version: "0.1.0".into(), // i18n: data
        daemon: Daemon {
            running: true,
            ..Daemon::default()
        },
        caps: HostCaps::default(),
        today: Tokens::default(),
        repos: vec!["/work/sheprd".into()], // i18n: data
        scripts: vec![
            ScriptStatus {
                path: "/work/sheprd/.herdr/automations/security-check.luau".into(), // i18n: data
                name: "Security Check".into(),                                      // i18n: data
                repo: Some("/work/sheprd".into()),                                  // i18n: data
                hash: "h1".into(),                                                  // i18n: data
                state: ScriptState::Active,
                reason: None,
                caps: None,
                triggers: vec![TriggerStatus {
                    index: 0,
                    name: None,
                    title: None,
                    schedule: "every 30m".into(), // i18n: data
                    zone: "UTC".into(),           // i18n: data
                    next: Some(now + 330),
                    for_each: Some(InputKind::Space),
                    batch: false,
                }],
                plan: None,
                last_run: None,
                running: None,
                tokens_today: None,
            },
            ScriptStatus {
                path: "/scripts/agent-health.luau".into(), // i18n: data
                name: "Agent Health".into(),               // i18n: data
                repo: None,
                hash: "h2".into(), // i18n: data
                state: ScriptState::Active,
                reason: None,
                caps: None,
                triggers: vec![TriggerStatus {
                    index: 0,
                    name: None,
                    title: None,
                    schedule: "every 15m".into(), // i18n: data
                    zone: "UTC".into(),           // i18n: data
                    next: Some(now + 750),
                    for_each: Some(InputKind::Pane),
                    batch: false,
                }],
                plan: None,
                last_run: None,
                running: None,
                tokens_today: None,
            },
            ScriptStatus {
                path: "/work/sheprd/.herdr/automations/nightly.luau".into(), // i18n: data
                name: "Nightly Audit".into(),                                // i18n: data
                repo: Some("/work/sheprd".into()),                           // i18n: data
                hash: "h3".into(),                                           // i18n: data
                state: ScriptState::Active,
                reason: None,
                caps: None,
                triggers: vec![TriggerStatus {
                    index: 0,
                    name: None,
                    title: None,
                    schedule: "daily at 03:00".into(), // i18n: data
                    zone: "UTC".into(),                // i18n: data
                    next: Some(now + 6 * 3600),
                    for_each: None,
                    batch: false,
                }],
                plan: None,
                last_run: None,
                running: None,
                tokens_today: None,
            },
        ],
        runs: Vec::new(),
    };
    automations.install_for_test(
        Wanted {
            machine: Machine::Local,
            label: "This Mac".into(), // i18n: data
            endpoint: None,
            host,
        },
        Read::Ready(Arc::new(status)),
    );
    let detail = RunDetail {
        run: RunSummary {
            id: 48,
            script: "/work/sheprd/.herdr/automations/pr-gate.luau".into(), // i18n: data
            name: "PR Gate".into(),                                        // i18n: data
            trigger: 0,
            trigger_name: None,
            reason: Reason::Manual,
            scheduled: None,
            started_at: now - 18,
            finished_at: None,
            state: RunState::Running,
            detail: None,
            steps: 3,
            current_step: Some(2),
            agents: 1,
            tokens: None,
            input: Some(RunInput::pr_pane(pane_id)),
        },
        steps: vec![
            StepRecord {
                position: 1,
                kind: "pr_check".into(),                         // i18n: data
                summary: "#2050 · pr_check no_conflicts".into(), // i18n: data
                started_at: now - 18,
                finished_at: Some(now - 14),
                state: StepState::Succeeded,
                exit: Some(0),
                log_tail: "clean merge".into(), // i18n: data
                worktree: None,
                pane: None,
                terminals: Terminals::Herdr,
                usage: Usage::default(),
            },
            StepRecord {
                position: 2,
                kind: "pr_check".into(),                      // i18n: data
                summary: "#2050 · pr_check ci_passed".into(), // i18n: data
                started_at: now - 14,
                finished_at: None,
                state: StepState::Running,
                exit: None,
                log_tail: "checks: 6/7 green".into(), // i18n: data
                worktree: None,
                pane: None,
                terminals: Terminals::Herdr,
                usage: Usage::default(),
            },
        ],
    };
    automations.chats.runs.insert(
        pane_id.to_owned(),
        ChatRun::read_for_test(Machine::Local, "PR Gate", detail), // i18n: data
    );
}
