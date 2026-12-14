use super::*;
use crate::sidebar::agents::listed::{CoreAgent, Listed};
use sheprd_backend::{RunState, TerminalId, TerminalInfo};
use sheprd_chat_protocol::{
    Activity, ActivityKind, ActivityState, Entry, EntryId, Permission, PermissionId, PlanEntry,
    PlanPriority, Question, SessionInfo, TurnSummary,
};
use sheprd_client::protocol::{ClientShellPane, ClientShellSnapshot};
use sheprd_session::{
    Agent as CoreSessionAgent, Keeper, Session, Tab as CoreTab, Workspace as CoreWorkspace,
};
use std::collections::BTreeMap;

fn herdr_snapshot() -> ClientShellSnapshot {
    let mut snapshot = crate::sidebar::layout_tests::snapshot(1);
    snapshot.workspaces[0].label = "sheprd".into();
    snapshot.workspaces[0].branch = Some("feat/details".into());
    snapshot.tabs.truncate(1);
    snapshot.tabs[0].label = "Tab 1".into();
    snapshot.tabs[0].custom_label = false;
    snapshot.agents[0].tab_id = snapshot.tabs[0].tab_id.clone();
    snapshot.panes = vec![ClientShellPane {
        pane_id: snapshot.agents[0].pane_id.clone(),
        workspace_id: snapshot.agents[0].workspace_id.clone(),
        tab_id: snapshot.agents[0].tab_id.clone(),
        label: None,
        cwd: None,
        foreground_cwd: None,
        focused: true,
        right_click_passthrough: false,
    }];
    snapshot.agents[0].name = Some("Antigravity".into());
    snapshot.agents[0].display_agent = Some("Antigravity".into());
    snapshot.agents[0].agent = Some("antigravity".into());
    snapshot.agents[0].title = None;
    snapshot.agents[0].terminal_title = None;
    snapshot.agents[0].terminal_title_stripped = None;
    snapshot.agents[0].agent_status = AgentStatus::Working;
    snapshot.agents[0].state_labels.clear();
    snapshot.agents[0].focused = true;
    snapshot
}

fn core_session(tab_label: &str) -> Session {
    Session {
        focused: Some("cw1".into()),
        workspaces: vec![CoreWorkspace {
            ahead_behind: None,
            branch: None,
            cwd: "/repo".into(),
            custom_label: false,
            id: "cw1".into(),
            keeper: Keeper::App,
            label: "sheprd".into(),
            status: AgentStatus::Working,
            tabs: vec![CoreTab {
                focused: true,
                id: "1".into(),
                label: tab_label.into(),
                status: AgentStatus::Working,
            }],
            tokens: Vec::new(),
            worktree: None,
        }],
        agents: vec![CoreSessionAgent {
            focused: true,
            identity: Some("antigravity".into()),
            name: "Antigravity".into(),
            pane: "t-1".into(),
            status: AgentStatus::Working,
            tab: "1".into(),
            workspace: "cw1".into(),
        }],
    }
}

fn core_info(title: Option<&str>) -> TerminalInfo {
    TerminalInfo {
        agent: AgentStatus::Working,
        cwd: None,
        foreground: None,
        id: TerminalId::new("t-1").unwrap(),
        labels: BTreeMap::new(),
        name: Some("Antigravity".into()),
        reporter: None,
        state: RunState::Running,
        title: title.map(str::to_owned),
    }
}

fn user_entry(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            files: 0,
            guest: None,
            note: None,
            text: text.into(),
        },
    }
}

fn agent_entry(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: text.into() },
    }
}

fn tool_entry(
    id: u64,
    kind: ToolKind,
    status: ToolStatus,
    title: &str,
    locations: &[&str],
) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Tool(Tool {
            call_id: format!("call-{id}"),
            content: Vec::new(),
            kind,
            locations: locations.iter().map(|s| (*s).to_owned()).collect(),
            parent: None,
            started_ms: Some(1_000),
            status,
            title: title.into(),
        }),
    }
}

#[test]
fn herdr1_title_prefers_pane_then_session_then_agent_and_skips_vendor_name() {
    let mut snapshot = herdr_snapshot();
    let mut transcript = Transcript::new("Antigravity");
    transcript.status = Status::Working;
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: None,
        id: "s1".into(),
        title: Some("Session title".into()),
    });
    snapshot.agents[0].title = Some("Antigravity".into());
    snapshot.agents[0].terminal_title_stripped = Some("Terminal title".into());

    // Explicit pane rename wins over session title.
    snapshot.panes[0].label = Some("Renamed pane".into());
    let listed = Listed::Herdr1 {
        agent: &snapshot.agents[0],
        snapshot: &snapshot,
    };
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Working)
            .title
            .as_deref(),
        Some("Renamed pane")
    );

    // Without pane rename, session title wins over vendor-matching agent.title.
    snapshot.panes[0].label = None;
    let listed = Listed::Herdr1 {
        agent: &snapshot.agents[0],
        snapshot: &snapshot,
    };
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Working)
            .title
            .as_deref(),
        Some("Session title")
    );

    // Without session title, non-vendor terminal title wins.
    transcript.session = None;
    let listed = Listed::Herdr1 {
        agent: &snapshot.agents[0],
        snapshot: &snapshot,
    };
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Working)
            .title
            .as_deref(),
        Some("Terminal title")
    );

    // Without any daemon/pane/session title, first user prompt is used.
    snapshot.agents[0].terminal_title_stripped = None;
    transcript
        .entries
        .push(user_entry(1, "Improve the details agents list"));
    let listed = Listed::Herdr1 {
        agent: &snapshot.agents[0],
        snapshot: &snapshot,
    };
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Working)
            .title
            .as_deref(),
        Some("Improve the details agents list")
    );

    // Without any meaningful title at all, title is None (UI falls back to name).
    transcript.entries.clear();
    let listed = Listed::Herdr1 {
        agent: &snapshot.agents[0],
        snapshot: &snapshot,
    };
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Working).title,
        None
    );
}

#[test]
fn core_agent_resolves_session_terminal_tab_and_prompt_titles() {
    let session = core_session("Refactor relay");
    let info = core_info(Some("Antigravity"));
    let mut transcript = Transcript::new("Antigravity");
    transcript.status = Status::Working;
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: None,
        id: "s1".into(),
        title: Some("Core ACP session".into()),
    });
    let listed = Listed::Core(CoreAgent {
        agent: &session.agents[0],
        core: Some("core-1"),
        session: &session,
        snapshot: None,
        info: Some(&info),
        focused: true,
    });
    // Saved core split name wins over session title, terminal title, and shared tab label.
    assert_eq!(
        summarize(
            &listed,
            Some("Backend worker split"),
            Some(&transcript),
            AgentStatus::Working
        )
        .title
        .as_deref(),
        Some("Backend worker split")
    );

    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Working)
            .title
            .as_deref(),
        Some("Core ACP session")
    );

    // Without session title, skips vendor terminal title ("Antigravity") and picks tab label.
    transcript.session = None;
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Working)
            .title
            .as_deref(),
        Some("Refactor relay")
    );

    // Non-vendor terminal title beats tab label.
    let named_info = core_info(Some("Fix auth timeout"));
    let listed_named = Listed::Core(CoreAgent {
        agent: &session.agents[0],
        core: Some("core-1"),
        session: &session,
        snapshot: None,
        info: Some(&named_info),
        focused: true,
    });
    assert_eq!(
        summarize(&listed_named, None, Some(&transcript), AgentStatus::Working)
            .title
            .as_deref(),
        Some("Fix auth timeout")
    );

    // Generic "Terminal" tab label yields to first user prompt.
    let generic_session = core_session("Terminal");
    transcript
        .entries
        .push(user_entry(1, "Debug websocket reconnect"));
    let listed_generic = Listed::Core(CoreAgent {
        agent: &generic_session.agents[0],
        core: Some("core-1"),
        session: &generic_session,
        snapshot: None,
        info: Some(&info),
        focused: true,
    });
    assert_eq!(
        summarize(
            &listed_generic,
            None,
            Some(&transcript),
            AgentStatus::Working
        )
        .title
        .as_deref(),
        Some("Debug websocket reconnect")
    );
}

#[test]
fn activity_prioritizes_permission_then_running_tool_then_background_then_plan_then_phase() {
    let snapshot = herdr_snapshot();
    let listed = Listed::Herdr1 {
        agent: &snapshot.agents[0],
        snapshot: &snapshot,
    };

    let mut transcript = Transcript::new("Antigravity");
    transcript.status = Status::Working;
    transcript.plan = vec![
        PlanEntry {
            content: "Inspect existing hosted state".into(),
            priority: PlanPriority::Medium,
            status: PlanStatus::Completed,
        },
        PlanEntry {
            content: "Redesign Details Agents tab".into(),
            priority: PlanPriority::Medium,
            status: PlanStatus::InProgress,
        },
    ];
    transcript
        .entries
        .push(user_entry(1, "Improve agents panel"));

    // 1. Active in_progress plan step when working with no running tool.
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Working)
            .activity
            .as_deref(),
        Some("Redesign Details Agents tab")
    );

    // 2. Running background activity outranks plan step.
    transcript.activities.push(Activity {
        call_id: "bg-1".into(),
        detail: Some("Running cargo test".into()),
        finished_ms: None,
        kind: ActivityKind::Shell,
        label: "cargo test".into(),
        started_ms: 1_000,
        state: ActivityState::Running,
        stoppable: true,
    });
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Working)
            .activity
            .as_deref(),
        Some("Running cargo test")
    );

    // 3. Running tool call outranks background activity and uses short_path for file edits.
    transcript.entries.push(tool_entry(
        2,
        ToolKind::Edit,
        ToolStatus::InProgress,
        "edit file",
        &["/repo/crates/sheprd-gpui/moonframe/app/mods/details/main.luau"],
    ));
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Working)
            .activity
            .as_deref(),
        Some("Editing details/main.luau")
    );

    // Parallel running tools append (+1 more).
    transcript.entries.push(tool_entry(
        3,
        ToolKind::Execute,
        ToolStatus::InProgress,
        "`cargo test -p sheprd-gpui`",
        &[],
    ));
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Working)
            .activity
            .as_deref(),
        Some("cargo test -p sheprd-gpui (+1 more)")
    );

    // 4. Pending question/permission outranks everything.
    transcript.permissions.push(Permission {
        call_id: Some("call-3".into()),
        guest: None,
        id: PermissionId(1),
        options: Vec::new(),
        question: Some(Question {
            file_token: None,
            header: Some("Confirm".into()),
            multiple: false,
            options: Vec::new(),
            text: "Should I push the branch now?".into(),
        }),
        title: "Ask question".into(),
    });
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Blocked)
            .activity
            .as_deref(),
        Some("Should I push the branch now?")
    );
}

#[test]
fn idle_and_non_acp_fallbacks_are_concise_and_never_duplicate_title_or_status() {
    let mut snapshot = herdr_snapshot();
    snapshot.panes[0].label = Some("Auth fix".into());
    snapshot.agents[0].agent_status = AgentStatus::Done;
    let listed = Listed::Herdr1 {
        agent: &snapshot.agents[0],
        snapshot: &snapshot,
    };

    // Idle ACP transcript uses latest assistant prose line, skipping code fences and markdown prefixes.
    let mut transcript = Transcript::new("Antigravity");
    transcript.status = Status::Idle;
    transcript.entries = vec![
        user_entry(1, "Fix auth"),
        agent_entry(
            2,
            "```rust\nfn x() {}\n```\n## Summary\nUpdated token validation.",
        ),
        Entry {
            id: EntryId(3),
            kind: EntryKind::Turn(TurnSummary {
                patch: None,
                duration_ms: 1_200,
                end: TurnEnd::Done,
                ended_ms: Some(2_200),
                tokens: None,
            }),
        },
    ];
    assert_eq!(
        summarize(&listed, None, Some(&transcript), AgentStatus::Done)
            .activity
            .as_deref(),
        Some("Summary")
    );

    // Non-ACP terminal agent uses custom state_labels when distinct from bare status.
    snapshot.agents[0].agent_status = AgentStatus::Working;
    snapshot.agents[0].state_labels = vec![("working".into(), "Running clippy".into())];
    let listed = Listed::Herdr1 {
        agent: &snapshot.agents[0],
        snapshot: &snapshot,
    };
    assert_eq!(
        summarize(&listed, None, None, AgentStatus::Working)
            .activity
            .as_deref(),
        Some("Running clippy")
    );

    // Bare status word is suppressed so we never repeat "Working" under "working".
    snapshot.agents[0].state_labels = vec![("working".into(), "Working".into())];
    // Duplicate of title in terminal_title_stripped is also suppressed.
    snapshot.agents[0].terminal_title_stripped = Some("Auth fix".into());
    let listed = Listed::Herdr1 {
        agent: &snapshot.agents[0],
        snapshot: &snapshot,
    };
    assert_eq!(
        summarize(&listed, None, None, AgentStatus::Working).activity,
        None
    );

    // Distinct terminal_title_stripped surfaces as live activity when pane has its own label.
    snapshot.agents[0].terminal_title_stripped = Some("Testing OAuth flow".into());
    let listed = Listed::Herdr1 {
        agent: &snapshot.agents[0],
        snapshot: &snapshot,
    };
    assert_eq!(
        summarize(&listed, None, None, AgentStatus::Working)
            .activity
            .as_deref(),
        Some("Testing OAuth flow")
    );
}

#[test]
fn clean_line_sanitizes_control_bidi_and_bounds_length() {
    let dirty = "  \u{202e}Running\x00\n\t  tests\u{200f}  now  ";
    assert_eq!(
        clean_line(dirty, MAX_ACTIVITY).as_deref(),
        Some("Running tests now")
    );

    let huge = "word ".repeat(200);
    let bounded = clean_line(&huge, MAX_ACTIVITY).unwrap();
    assert!(bounded.chars().count() <= MAX_ACTIVITY, "{bounded}");
    assert!(bounded.ends_with('…'), "{bounded}");
    assert!(!bounded.contains('\n'));

    assert_eq!(clean_line("\x00\u{202e}   \n\t", MAX_ACTIVITY), None);
}
