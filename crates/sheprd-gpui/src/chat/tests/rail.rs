//! The rail lists what runs beside the conversation in its own sections,
//! stands in for the working row's table, and stops what can be stopped.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{Activity, ActivityKind, ActivityState, Command};
use sheprd_client::ConnectTarget;

fn activity(call: &str, kind: ActivityKind, stoppable: bool) -> Activity {
    Activity {
        call_id: call.into(),
        detail: Some("Compiling".into()),
        finished_ms: None,
        kind,
        label: "npm run dev".into(),
        started_ms: now_ms().saturating_sub(65_000),
        state: ActivityState::Running,
        stoppable,
    }
}

fn next_command(stream: &mut Peer) -> Command {
    match read(stream) {
        Some(ClientMessage::Command { command, .. }) => command,
        other => panic!("a command, got {other:?}"),
    }
}

fn snapshot(activities: Vec<Activity>, read_only: bool) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "It runs in the background.")];
    transcript.activities = activities;
    transcript.read_only = read_only;
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn each_kind_of_work_gets_its_section_and_the_row_opens_no_table(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let work = vec![
        activity("agent", ActivityKind::Subagent, false),
        activity("shell", ActivityKind::Shell, false),
        activity("watch", ActivityKind::Monitor, false),
        activity("workflow", ActivityKind::Other, false),
    ];
    let _stream = attach_with(&view, &program, snapshot(work, false), cx);
    assert!(cx.debug_bounds("chat-rail").is_some());
    for section in [
        "chat-rail-section-0",
        "chat-rail-section-1",
        "chat-rail-section-2",
        "chat-rail-section-6",
    ] {
        assert!(cx.debug_bounds(section).is_some(), "{section}");
    }
    let row = cx.debug_bounds("chat-running").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-running-table").is_none());
}

#[gpui::test]
fn stop_asks_at_once_for_the_work_it_is_on(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, true)];
    let mut stream = attach_with(&view, &program, snapshot(work, false), cx);
    let stop = cx.debug_bounds("chat-rail-stop-shell").unwrap();
    cx.simulate_click(stop.center(), Modifiers::default());
    assert_eq!(
        next_command(&mut stream),
        Command::StopActivity {
            call_id: "shell".into()
        }
    );
}

#[gpui::test]
fn work_the_agent_cannot_stop_offers_no_stop(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, false)];
    let _stream = attach_with(&view, &program, snapshot(work, false), cx);
    assert!(cx.debug_bounds("chat-rail-section-1").is_some());
    assert!(cx.debug_bounds("chat-rail-stop-shell").is_none());
}

#[gpui::test]
fn a_read_only_chat_offers_no_stop(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, true)];
    let _stream = attach_with(&view, &program, snapshot(work, true), cx);
    assert!(cx.debug_bounds("chat-rail-section-1").is_some());
    assert!(cx.debug_bounds("chat-rail-stop-shell").is_none());
}

#[gpui::test]
fn classic_rail_mode_keeps_the_native_rust_rail(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |window, _| {
        window.config.chat.rail = crate::config::ChatRailMode::Classic;
    });
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, true)];
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = snapshot(work, false)
    else {
        unreachable!("snapshot returns a Snapshot");
    };
    transcript.plan = vec![
        sheprd_chat_protocol::PlanEntry {
            content: "Audit rail".into(),
            priority: Default::default(),
            status: sheprd_chat_protocol::PlanStatus::Completed,
        },
        sheprd_chat_protocol::PlanEntry {
            content: "Polish badges".into(),
            priority: Default::default(),
            status: sheprd_chat_protocol::PlanStatus::InProgress,
        },
    ];
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    assert!(cx.debug_bounds("chat-rail").is_some());
    assert!(cx.debug_bounds("chat-plan-progress").is_some());
    assert!(cx.debug_bounds("chat-rail-section-1").is_some());
    let stop = cx.debug_bounds("chat-rail-stop-shell").unwrap();
    cx.simulate_click(stop.center(), Modifiers::default());
    assert_eq!(
        next_command(&mut stream),
        Command::StopActivity {
            call_id: "shell".into()
        }
    );
}

#[gpui::test]
fn a_custom_luau_chat_rail_mod_replaces_the_rail(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let custom = dir.path().join("custom-rail");
    std::fs::create_dir_all(&custom).unwrap();
    std::fs::write(
        custom.join("mod.toml"),
        "name = \"custom-rail\"\napi = 1\nplaces = [\"chat_rail\"]\n",
    )
    .unwrap();
    std::fs::write(
        custom.join("main.luau"),
        "local ui = require(\"@sheprd/ui\")\n\
         return sheprd.mod {\n\
           watch = { \"chat\" },\n\
           view = function(_, app)\n\
             if not app.chat then return nil end\n\
             return ui.row { id = \"custom-rail-marker\", ui.text(\"custom\") }\n\
           end,\n\
         }\n",
    )
    .unwrap();

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |window, _| {
        window.mods = crate::mods::Mods::in_dir(dir.path().to_path_buf());
        window.config.chat.rail = crate::config::ChatRailMode::Mod("custom-rail".into());
    });
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, false)];
    let _stream = attach_with(&view, &program, snapshot(work, false), cx);
    assert!(cx.debug_bounds("chat-rail").is_some());
    assert!(cx.debug_bounds("custom-rail-marker").is_some());

    // Disabling that custom mod stops its worker and falls back to classic.
    view.update(cx, |window, _| {
        window.config.mods.disabled.push("custom-rail".into());
    });
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("custom-rail-marker").is_none());
    assert!(cx.debug_bounds("chat-rail").is_some());
}

#[gpui::test]
fn a_custom_rail_returning_nil_keeps_the_running_table_accessible(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let custom = dir.path().join("quiet-rail");
    std::fs::create_dir_all(&custom).unwrap();
    std::fs::write(
        custom.join("mod.toml"),
        "name = \"quiet-rail\"\napi = 1\nplaces = [\"chat_rail\"]\n",
    )
    .unwrap();
    std::fs::write(
        custom.join("main.luau"),
        "return sheprd.mod { watch = { \"chat\" }, view = function() return nil end }\n",
    )
    .unwrap();

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |window, _| {
        window.mods = crate::mods::Mods::in_dir(dir.path().to_path_buf());
        window.config.chat.rail = crate::config::ChatRailMode::Mod("quiet-rail".into());
    });
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, false)];
    let _stream = attach_with(&view, &program, snapshot(work, false), cx);
    assert!(cx.debug_bounds("chat-rail").is_none());
    let row = cx.debug_bounds("chat-running").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(
        cx.debug_bounds("chat-running-table").is_some(),
        "when a custom rail hides itself, the running-work fallback table stays accessible"
    );
}

#[gpui::test]
fn huge_agent_plans_are_capped_in_chat_mod_state(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = snapshot(Vec::new(), false)
    else {
        unreachable!("snapshot returns a Snapshot");
    };
    transcript.plan = (0..1_200)
        .map(|i| sheprd_chat_protocol::PlanEntry {
            content: format!("step {i}"),
            priority: Default::default(),
            status: sheprd_chat_protocol::PlanStatus::Pending,
        })
        .collect();
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    cx.update(|_, cx| {
        view.read_with(cx, |window, cx| {
            let chat = window.chats.pane("w1:p1").unwrap();
            let state = window.chat_mod_state(chat, now_ms(), cx);
            assert_eq!(state.plan.len(), crate::mods::MAX_CHAT_ITEMS);
        });
    });
}

#[gpui::test]
fn both_luau_and_classic_rails_order_pr_plan_work_changed(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::{
        PlanEntry, PlanStatus, PullRequest, PullRequestAction, Tool, ToolContent, ToolKind,
        ToolStatus,
    };

    for mode in [
        crate::config::ChatRailMode::Luau,
        crate::config::ChatRailMode::Classic,
    ] {
        let (view, _peer, cx) = open(cx, ConnectTarget::Local);
        view.update(cx, |window, _| {
            window.config.chat.rail = mode.clone();
        });
        let program = Program::new();
        let edit = Entry {
            id: EntryId(2),
            kind: EntryKind::Tool(Tool {
                call_id: "edit-1".into(),
                content: vec![ToolContent::Diff {
                    path: "/work/src/lib.rs".into(),
                    old: Some("a\n".into()),
                    new: "b\n".into(),
                }],
                kind: ToolKind::Edit,
                locations: Vec::new(),
                parent: None,
                started_ms: None,
                status: ToolStatus::Completed,
                title: "Edit".into(),
            }),
        };
        let work = vec![activity("shell", ActivityKind::Shell, false)];
        let ServerMessage::Snapshot {
            cursor,
            mut transcript,
        } = snapshot(work, false)
        else {
            unreachable!("snapshot returns a Snapshot");
        };
        transcript.entries.push(edit);
        transcript.plan = vec![PlanEntry {
            content: "Ship unified order".into(),
            priority: Default::default(),
            status: PlanStatus::InProgress,
        }];
        let mut pull =
            PullRequest::parse("https://github.com/sheprd-labs/sheprd/pull/1955").unwrap();
        pull.actions = vec![PullRequestAction::Created];
        transcript.pull_requests = vec![pull];
        let _stream = attach_with(
            &view,
            &program,
            ServerMessage::Snapshot { cursor, transcript },
            cx,
        );

        assert!(cx.debug_bounds("chat-pull-requests").is_some());
        assert!(cx.debug_bounds("chat-changed").is_some());
        let pr = cx.debug_bounds("chat-rail-section-5").unwrap();
        let plan = cx.debug_bounds("chat-rail-section-3").unwrap();
        let shells = cx.debug_bounds("chat-rail-section-1").unwrap();
        let changed = cx.debug_bounds("chat-rail-section-4").unwrap();
        assert!(pr.top() < plan.top(), "{mode:?}: PR above Plan");
        assert!(plan.top() < shells.top(), "{mode:?}: Plan above Work");
        assert!(shells.top() < changed.top(), "{mode:?}: Work above Changed");
    }
}

#[gpui::test]
fn agent_rail_panel_renders_interactive_checkbox_and_drafts_action(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::{
        RailAction, RailBadge, RailButton, RailCheckItem, RailComponent, RailPanel, RailProgress,
        RailTone,
    };

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = snapshot(Vec::new(), false)
    else {
        unreachable!("snapshot returns a Snapshot");
    };
    transcript.rail_panels = vec![RailPanel {
        id: "qa".into(),
        title: "Release QA".into(),
        icon: Some("rocket".into()),
        badge: Some(RailBadge {
            text: "1/2".into(),
            tone: RailTone::Warning,
        }),
        pinned: true,
        below_header: Some(RailProgress {
            value: Some(1),
            max: 2,
            tone: RailTone::Success,
            ..Default::default()
        }),
        body: vec![
            RailComponent::Checklist {
                id: Some("checks".into()),
                items: vec![RailCheckItem {
                    id: "smoke".into(),
                    label: "Manual smoke check".into(),
                    detail: None,
                    checked: false,
                    interactive: true,
                    badge: None,
                }],
            },
            RailComponent::Actions {
                buttons: vec![RailButton {
                    label: "Tag release".into(),
                    tone: RailTone::Accent,
                    action: RailAction::Draft {
                        prompt: "Tag v0.14.2 now".into(),
                    },
                    when: Vec::new(),
                }],
            },
        ],
    }];
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );

    assert!(cx.debug_bounds("chat-rail").is_some());
    assert!(cx.debug_bounds("chat-rail-panel-qa").is_some());

    // Clicking an interactive checkbox flips its local state immediately.
    let chk = cx.debug_bounds("rail-chk-qa-0-0-smoke").unwrap();
    cx.simulate_click(chk.center(), Modifiers::default());
    poll(&view, &program, cx);
    cx.update(|_, cx| {
        view.read_with(cx, |window, _| {
            let pane = window.chats.pane("w1:p1").unwrap();
            assert!(pane.rail_state.is_checked("qa", "smoke", false));
        });
    });

    // Clicking a draft action button places its prompt into the composer.
    let btn = cx.debug_bounds("rail-btn-qa-1-0").unwrap();
    cx.simulate_click(btn.center(), Modifiers::default());
    poll(&view, &program, cx);
    cx.update(|_, cx| {
        view.read_with(cx, |window, cx| {
            let pane = window.chats.pane("w1:p1").unwrap();
            let text = pane.composer.as_ref().unwrap().read(cx).text().to_owned();
            assert_eq!(text, "Tag v0.14.2 now");
        });
    });
}

#[gpui::test]
fn worktree_rail_panels_render_automation_progress_and_agent_findings_with_actions(
    cx: &mut TestAppContext,
) {
    use sheprd_chat_protocol::{
        RailAction, RailBadge, RailButton, RailComponent, RailListItem, RailPanel, RailProgress,
        RailSource, RailTone, WorktreeRailPanel,
    };

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = snapshot(Vec::new(), false)
    else {
        unreachable!("snapshot returns a Snapshot");
    };
    transcript.worktree_rail_panels = vec![
        WorktreeRailPanel {
            panel: RailPanel {
                id: "automation-run-9".into(),
                title: "Security Check".into(),
                icon: None,
                badge: Some(RailBadge {
                    text: "1/2".into(),
                    tone: RailTone::Accent,
                }),
                pinned: true,
                below_header: Some(RailProgress {
                    label: Some("Running security agent".into()),
                    value: Some(1),
                    max: 2,
                    tone: RailTone::Accent,
                    ..Default::default()
                }),
                body: vec![RailComponent::Text {
                    text: "Auditing worktree".into(),
                    tone: RailTone::Normal,
                    bold: false,
                    mono: false,
                }],
            },
            source: RailSource::Automation,
            owner: Some("security-check".into()),
            run_id: Some(9),
            updated_at: Some(1_700_000_000),
        },
        WorktreeRailPanel {
            panel: RailPanel {
                id: "security-findings".into(),
                title: "Security Findings".into(),
                icon: None,
                badge: Some(RailBadge {
                    text: "1 high".into(),
                    tone: RailTone::Danger,
                }),
                pinned: false,
                below_header: None,
                body: vec![
                    RailComponent::List {
                        id: Some("findings".into()),
                        items: vec![RailListItem {
                            title: "SQL injection in src/auth.rs:42".into(),
                            subtitle: Some("Unsanitized query parameter".into()),
                            dot: RailTone::Danger,
                            value: None,
                            spark: None,
                            badge: Some(RailBadge {
                                text: "HIGH".into(),
                                tone: RailTone::Danger,
                            }),
                            action: None,
                            mono: false,
                        }],
                    },
                    RailComponent::Actions {
                        buttons: vec![RailButton {
                            label: "Fix finding".into(),
                            tone: RailTone::Danger,
                            action: RailAction::Draft {
                                prompt: "Fix SQL injection in src/auth.rs:42".into(),
                            },
                            when: Vec::new(),
                        }],
                    },
                ],
            },
            source: RailSource::Agent,
            owner: None,
            run_id: None,
            updated_at: Some(1_700_000_005),
        },
    ];
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );

    // Rail opens automatically for worktree panels even without tab-scoped panels.
    assert!(cx.debug_bounds("chat-rail").is_some());
    assert!(
        cx.debug_bounds("chat-rail-worktree-panel-automation-run-9")
            .is_some()
    );
    assert!(
        cx.debug_bounds("chat-rail-worktree-panel-security-findings")
            .is_some()
    );

    // Clicking a draft action button in a worktree panel drafts into this tab's composer.
    let btn = cx
        .debug_bounds("rail-btn-worktree:security-findings-1-0")
        .unwrap();
    cx.simulate_click(btn.center(), Modifiers::default());
    poll(&view, &program, cx);
    cx.update(|_, cx| {
        view.read_with(cx, |window, cx| {
            let pane = window.chats.pane("w1:p1").unwrap();
            let text = pane.composer.as_ref().unwrap().read(cx).text().to_owned();
            assert_eq!(text, "Fix SQL injection in src/auth.rs:42");
        });
    });
}

#[gpui::test]
fn rail_order_and_customize_panel_reorder_hide_and_reset_sections(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::{PullRequest, PullRequestAction};

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, false)];
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = snapshot(work, false)
    else {
        unreachable!("snapshot returns a Snapshot");
    };
    let mut pull = PullRequest::parse("https://github.com/sheprd-labs/sheprd/pull/1955").unwrap();
    pull.actions = vec![PullRequestAction::Created];
    transcript.pull_requests = vec![pull];
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );

    // Default order: Pull requests above Shells.
    let pr = cx.debug_bounds("chat-rail-section-5").unwrap();
    let shells = cx.debug_bounds("chat-rail-section-1").unwrap();
    assert!(pr.top() < shells.top());

    // Custom dragged order puts Shells above Pull requests.
    view.update(cx, |window, cx| {
        window.chat_rail_order = vec!["shells".into(), "pull_requests".into()];
        cx.notify();
    });
    poll(&view, &program, cx);
    let pr = cx.debug_bounds("chat-rail-section-5").unwrap();
    let shells = cx.debug_bounds("chat-rail-section-1").unwrap();
    assert!(shells.top() < pr.top());

    // Open Sections customize panel, hide Shells, then reset order & visibility.
    let customize = cx.debug_bounds("chat-rail-customize").unwrap();
    cx.simulate_click(customize.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-rail-customize-panel").is_some());

    let hide_shells = cx.debug_bounds("chat-rail-vis-shells").unwrap();
    cx.simulate_click(hide_shells.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-rail-section-1").is_none());

    let reset = cx.debug_bounds("chat-rail-reset-order").unwrap();
    cx.simulate_click(reset.center(), Modifiers::default());
    poll(&view, &program, cx);
    let pr = cx.debug_bounds("chat-rail-section-5").unwrap();
    let shells = cx.debug_bounds("chat-rail-section-1").unwrap();
    assert!(pr.top() < shells.top());
}

#[gpui::test]
fn rail_shows_scheduled_and_tab_attached_automations_and_toggles_visibility(
    cx: &mut TestAppContext,
) {
    use crate::automations::{ChatRun, Machine, Read, Wanted, chat_fixtures, unix_now};
    use crate::teleport::Host;
    use sheprd_automation::report::{
        Daemon, HostCaps, InputKind, PROTOCOL, ScriptState, ScriptStatus, Status as AutoStatus,
        Tokens, TriggerStatus,
    };
    use sheprd_chat_protocol::SessionInfo;
    use std::sync::Arc;

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = snapshot(Vec::new(), false)
    else {
        unreachable!("snapshot returns a Snapshot");
    };
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: Some("/work/sheprd".into()),
        id: "sess-1".into(),
        title: None,
    });
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );

    let now = unix_now();
    let mut prompted_detail = chat_fixtures::prompted();
    prompted_detail.run.input = Some(sheprd_automation::report::RunInput::pr_pane("w1:p1"));
    let prompted_summary = prompted_detail.run.clone();
    let status = AutoStatus {
        protocol: PROTOCOL,
        version: "0.1.0".into(),
        daemon: Daemon::default(),
        caps: HostCaps::default(),
        today: Tokens::default(),
        repos: vec!["/work/sheprd".into()],
        scripts: vec![
            ScriptStatus {
                path: "/work/sheprd/.herdr/automations/security-check.luau".into(),
                name: "Security Check".into(),
                repo: Some("/work/sheprd".into()),
                hash: "h1".into(),
                state: ScriptState::Active,
                reason: None,
                caps: None,
                triggers: vec![TriggerStatus {
                    index: 0,
                    name: None,
                    title: None,
                    schedule: "every 30m".into(),
                    zone: "UTC".into(),
                    next: Some(now + 300),
                    for_each: Some(InputKind::Space),
                    batch: false,
                }],
                plan: None,
                last_run: None,
                running: None,
                tokens_today: None,
            },
            ScriptStatus {
                path: "/scripts/agent-health.luau".into(),
                name: "Agent Health".into(),
                repo: None,
                hash: "h2".into(),
                state: ScriptState::Active,
                reason: None,
                caps: None,
                triggers: vec![TriggerStatus {
                    index: 0,
                    name: None,
                    title: None,
                    schedule: "every 15m".into(),
                    zone: "UTC".into(),
                    next: Some(now + 720),
                    for_each: Some(InputKind::Pane),
                    batch: false,
                }],
                plan: None,
                last_run: None,
                running: None,
                tokens_today: None,
            },
        ],
        // Include the same pane-targeted run in status.runs to verify dismissing does not resurrect it.
        runs: vec![prompted_summary],
    };
    view.update(cx, |window, cx| {
        let Ok(host) = Host::new(&ConnectTarget::Local) else {
            panic!("local host");
        };
        window.automations.install_for_test(
            Wanted {
                machine: Machine::Local,
                label: "This Mac".into(),
                endpoint: None,
                host,
            },
            Read::Ready(Arc::new(status)),
        );
        window.automations.chats.runs.insert(
            "w1:p1".into(),
            ChatRun::read_for_test(Machine::Local, "PR Gate", prompted_detail),
        );
        cx.notify();
    });
    poll(&view, &program, cx);

    // Rail opens automatically and renders both the tab-attached run and scheduled rows.
    assert!(cx.debug_bounds("chat-rail").is_some());
    assert!(cx.debug_bounds("chat-rail-automations").is_some());
    assert!(cx.debug_bounds("chat-rail-automation-attached").is_some());
    assert!(
        cx.debug_bounds("chat-rail-automation-pane-run-0").is_none(),
        "active ChatRun must not be duplicated from status.runs"
    );
    assert!(
        cx.debug_bounds("chat-rail-automation-scheduled-0")
            .is_some()
    );
    assert!(
        cx.debug_bounds("chat-rail-automation-scheduled-1")
            .is_some()
    );
    assert!(cx.debug_bounds("chat-rail-automation-run-0").is_some());

    // Dismissing the finished attached run removes it permanently (does not reappear from status.runs).
    let dismiss = cx.debug_bounds("chat-rail-automation-dismiss").unwrap();
    cx.simulate_click(dismiss.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-rail-automation-attached").is_none());
    assert!(
        cx.debug_bounds("chat-rail-automation-pane-run-0").is_none(),
        "dismissed run must not reappear from status.runs"
    );
    assert!(
        cx.debug_bounds("chat-rail-automation-scheduled-0")
            .is_some()
    );

    // Toggling Automations off in Sections hides the Automations section.
    let customize = cx.debug_bounds("chat-rail-customize").unwrap();
    cx.simulate_click(customize.center(), Modifiers::default());
    poll(&view, &program, cx);
    let toggle = cx.debug_bounds("chat-rail-vis-automations").unwrap();
    cx.simulate_click(toggle.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-rail-automations").is_none());
}

#[gpui::test]
fn a_closed_rail_setting_keeps_the_rail_shut_until_the_button_opens_it(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |window, _| window.config.chat.rail_starts_open = false);
    let program = Program::new();
    let work = vec![activity("shell", ActivityKind::Shell, false)];
    let _stream = attach_with(&view, &program, snapshot(work, false), cx);
    assert!(cx.debug_bounds("chat-rail").is_none());
    let toggle = cx.debug_bounds("chat-rail-toggle").unwrap();
    cx.simulate_click(toggle.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-rail").is_some());
}
