use super::*;
use sheprd_mods::{Agent, AgentStatus, Limits, Mod, Sources};
use std::time::SystemTime;

/// The example shipped beside the app loads, draws, and answers its command.
#[test]
fn the_shipped_example_works() {
    let sources = Sources::new([
        (
            "mod.toml".to_owned(),
            include_bytes!("../../../mods/agents/mod.toml").to_vec(),
        ),
        (
            "main.luau".to_owned(),
            include_bytes!("../../../mods/agents/main.luau").to_vec(),
        ),
    ])
    .unwrap();
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, Limits::default(), now).unwrap();
    let quiet = module.view(&State::default(), now).unwrap().unwrap();
    let Node::Row(quiet) = quiet else {
        panic!("expected a row, got {quiet:?}");
    };
    assert_eq!(text(&quiet.children[0]), "No agents busy");

    let blocked = State {
        agents: vec![Agent {
            id: "p1".into(),
            host: "local".into(),
            workspace: "w".into(),
            name: "claude".into(),
            status: AgentStatus::Blocked,
            backend: sheprd_mods::Backend::Herdr,
        }],
        ..State::default()
    };
    module.update(&Data::from("command:names"), now).unwrap();
    let busy = module.view(&blocked, now).unwrap().unwrap();
    let Node::Tooltip(tooltip) = busy else {
        panic!("expected a tooltip, got {busy:?}");
    };
    let Node::Row(row) = *tooltip.child else {
        panic!("expected a row");
    };
    assert!(matches!(&row.children[0], Node::Badge(badge) if badge.text == "1 waiting"));
    assert_eq!(text(&row.children[1]), "claude");
}

/// The shipped activity bar app loads, declares its icon, and draws.
#[test]
fn the_shipped_dashboard_app_works() {
    let sources = Sources::new([
        (
            "mod.toml".to_owned(),
            include_bytes!("../../../mods/dashboard/mod.toml").to_vec(),
        ),
        (
            "main.luau".to_owned(),
            include_bytes!("../../../mods/dashboard/main.luau").to_vec(),
        ),
        (
            "icon.svg".to_owned(),
            include_bytes!("../../../mods/dashboard/icon.svg").to_vec(),
        ),
    ])
    .unwrap();
    let activity = sources.manifest.activity.clone().unwrap();
    assert_eq!(activity.title, "Dashboard");
    assert!(
        sources
            .icon(&activity.icon)
            .unwrap()
            .contains("currentColor")
    );
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, Limits::default(), now).unwrap();
    let tree = module.view(&State::default(), now).unwrap().unwrap();
    assert!(matches!(tree, Node::Column(_)));
    module.update(&Data::from("reviewed"), now).unwrap();
}

/// The shipped panel section shows the focused workspace, and nothing
/// while no workspace is focused.
#[test]
fn the_shipped_workspace_section_works() {
    use sheprd_mods::{Focus, Tab, Workspace};
    let sources = Sources::new([
        (
            "mod.toml".to_owned(),
            include_bytes!("../../../mods/workspace/mod.toml").to_vec(),
        ),
        (
            "main.luau".to_owned(),
            include_bytes!("../../../mods/workspace/main.luau").to_vec(),
        ),
    ])
    .unwrap();
    assert_eq!(
        sources.manifest.panel.title.as_deref(),
        Some("This workspace")
    );
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, Limits::default(), now).unwrap();
    assert_eq!(module.view(&State::default(), now).unwrap(), None);

    let state = State {
        workspaces: vec![Workspace {
            id: "w1".into(),
            host: "local".into(),
            name: "api".into(),
            focused: true,
            keeper: sheprd_mods::Keeper::Herdr,
            tabs: vec![Tab {
                id: "t1".into(),
                name: "server".into(),
                focused: true,
                backend: sheprd_mods::Backend::Herdr,
            }],
        }],
        agents: vec![Agent {
            id: "p1".into(),
            host: "local".into(),
            workspace: "w1".into(),
            name: "claude".into(),
            status: AgentStatus::Working,
            backend: sheprd_mods::Backend::Herdr,
        }],
        focus: Some(Focus {
            host: "local".into(),
            workspace: Some("w1".into()),
            tab: Some("t1".into()),
            name: Some("api".into()),
            path: Some("/src/api".into()),
        }),
        ..State::default()
    };
    let Some(Node::Column(column)) = module.view(&state, now).unwrap() else {
        panic!("expected a column");
    };
    assert_eq!(text(&column.children[0]), "/src/api");
    let Node::List(agents) = &column.children[2] else {
        panic!("expected the agents");
    };
    assert_eq!(agents.items.len(), 1);
}

/// The bundled chat rail draws TODO progress, PRs, sub-agents, shells,
/// monitors, tasks, and changed files, and folds sections via `update`.
#[test]
fn the_shipped_chat_rail_works() {
    use sheprd_mods::{
        Chat, ChatActivity, ChatActivityState, ChatChangedFile, ChatPlanItem, ChatPlanStatus,
        ChatPullRequest,
    };
    let sources = crate::mods::chat_rail::bundled_sources().unwrap();
    assert_eq!(sources.manifest.places, [sheprd_mods::Place::ChatRail]);
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, crate::mods::chat_rail::rail_limits(), now).unwrap();

    assert_eq!(module.view(&State::default(), now).unwrap(), None);
    let empty_chat = State {
        chat: Some(Chat::default()),
        ..State::default()
    };
    assert_eq!(module.view(&empty_chat, now).unwrap(), None);

    let full = State {
        chat: Some(Chat {
            pane: "w1:p1".into(),
            busy: true,
            read_only: false,
            plan: vec![
                ChatPlanItem {
                    content: "Show the right pane".into(),
                    status: ChatPlanStatus::Completed,
                },
                ChatPlanItem {
                    content: "Wire real data".into(),
                    status: ChatPlanStatus::InProgress,
                },
            ],
            subagents: vec![ChatActivity {
                call_id: "sub-1".into(),
                label: "explore: find panel code".into(),
                detail: Some("reading rail.rs".into()),
                state: ChatActivityState::Running,
                elapsed: "4s".into(),
                stoppable: true,
                stop_label: "Stop explore".into(),
            }],
            shells: vec![ChatActivity {
                call_id: "sh-1".into(),
                label: "cargo test -p sheprd-mods".into(),
                detail: None,
                state: ChatActivityState::Finished,
                elapsed: "2s".into(),
                stoppable: false,
                stop_label: "Stop cargo".into(),
            }],
            monitors: Vec::new(),
            tasks: Vec::new(),
            changed: vec![ChatChangedFile {
                path: "crates/sheprd-gpui/src/mods/chat_rail.rs".into(),
                short_path: "mods/chat_rail.rs".into(),
                added: Some(42),
                removed: Some(3),
            }],
            pull_requests: vec![ChatPullRequest {
                number: 123,
                title: "Luau chat rail".into(),
                repo: "sheprd".into(),
                url: "https://github.com/sheprd-labs/sheprd/pull/123".into(),
                tone: Some("accent".into()),
                mentioned: false,
            }],
            reviews: None,
            main_ci: None,
            labels: sheprd_mods::ChatLabels {
                plan: "計画".into(),
                pull_requests: "プルリクエスト".into(),
                ..sheprd_mods::ChatLabels::default()
            },
        }),
        ..State::default()
    };
    let Some(Node::Column(root)) = module.view(&full, now).unwrap() else {
        panic!("expected a root column");
    };
    assert!(
        root.children
            .iter()
            .any(|node| matches!(node, Node::Divider))
    );

    let Some(Node::Column(changed)) = root.children.last() else {
        panic!("expected changed files last");
    };
    assert_eq!(
        changed.children.len(),
        2,
        "changed files stay open while busy"
    );

    // Pull requests stays open while busy. A click folds it and updates
    // the expanded state for screen readers.
    let Node::Column(pr_col) = &root.children[0] else {
        panic!("expected pull requests section first");
    };
    assert_eq!(pr_col.children.len(), 2, "open while busy");
    let Node::Row(pr_header) = &pr_col.children[0] else {
        panic!("expected pull requests header row");
    };
    assert_eq!(pr_header.expanded, Some(true));
    assert_eq!(pr_header.aria_label.as_deref(), Some("プルリクエスト"));
    let Some(sheprd_mods::Action::Message(toggle_msg)) = pr_header.action.clone() else {
        panic!("expected toggle message");
    };
    module.update(&toggle_msg, now).unwrap();
    let Some(Node::Column(folded_root)) = module.view(&full, now).unwrap() else {
        panic!("expected root after click");
    };
    let Node::Column(folded) = &folded_root.children[0] else {
        panic!("expected pull requests section first");
    };
    assert_eq!(folded.children.len(), 1, "folded on first click");
    let Node::Row(header) = &folded.children[0] else {
        panic!("expected folded header");
    };
    assert_eq!(header.expanded, Some(false));
}

#[test]
fn the_shipped_chat_rail_renders_review_and_security_sections() {
    use sheprd_mods::{Chat, ChatReviewFinding, ChatReviews};
    let sources = crate::mods::chat_rail::bundled_sources().unwrap();
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, crate::mods::chat_rail::rail_limits(), now).unwrap();

    let sec = ChatReviewFinding {
        id: "greptile:sec-1".into(),
        sources: vec!["G".into(), "SR".into()],
        source_names: "Greptile, Sheprd Reviewer".into(),
        title: "SQL injection in query builder".into(),
        severity: "P0".into(),
        tone: "danger".into(),
        location: Some("db/query.rs:108".into()),
        rule: Some("CWE-89".into()),
        url: Some("https://app.greptile.com/security/sec-1".into()),
        is_security: true,
    };
    let rev = ChatReviewFinding {
        id: "mine:rev-1".into(),
        sources: vec!["SR".into()],
        source_names: "Sheprd Reviewer".into(),
        title: "Missing nil check on session".into(),
        severity: "P1".into(),
        tone: "warning".into(),
        location: Some("auth/middleware.rs:42".into()),
        rule: None,
        url: None,
        is_security: false,
    };

    let state = State {
        chat: Some(Chat {
            pane: "w1:p2".into(),
            busy: false,
            reviews: Some(ChatReviews {
                confidence_score: Some(4),
                services: Vec::new(),
                pr_number: Some(17),
                triggering: false,
                can_review: true,
                incomplete: false,
                findings: vec![sec.clone(), rev.clone()],
                security_findings: vec![sec],
                review_findings: vec![rev],
                ..ChatReviews::default()
            }),
            ..Chat::default()
        }),
        ..State::default()
    };

    let Some(Node::Column(root)) = module.view(&state, now).unwrap() else {
        panic!("expected root column for the review chat rail");
    };
    // Variant D Dense Severity Feed: one unified Review issues section.
    assert_eq!(root.children.len(), 1);
    let Node::Column(issues_col) = &root.children[0] else {
        panic!("expected unified Review issues section");
    };
    assert_eq!(
        issues_col.children.len(),
        2,
        "header + dense severity feed body"
    );
    let Node::Column(body) = &issues_col.children[1] else {
        panic!("expected body column");
    };
    let Node::Row(header) = &issues_col.children[0] else {
        panic!("expected review header");
    };
    assert!(matches!(
        &header.children[..],
        [.., Node::Button(b), Node::Badge(_)] if b.id.as_deref() == Some("chat-rail-review-fix-all")
            && !b.filled && b.action == sheprd_mods::Action::ChatDraftAllReviews
    ));
    assert_eq!(body.children.len(), 4);
    assert!(matches!(
        &body.children[0],
        Node::Column(col) if col.action == Some(sheprd_mods::Action::ChatDraftReview("greptile:sec-1".into()))
    ));
    assert!(matches!(body.children[2], Node::Divider));
    let Node::Row(footer) = &body.children[3] else {
        panic!("expected footer row");
    };
    assert!(footer.children.iter().any(|child| matches!(
        child,
        Node::Button(b)
            if b.id.as_deref() == Some("chat-rail-review-trigger")
                && b.action == sheprd_mods::Action::ChatTriggerReview
    )));
    assert!(matches!(
        footer.children.last(),
        Some(Node::Button(b))
            if b.id.as_deref() == Some("chat-rail-review-refresh")
                && b.action == sheprd_mods::Action::ChatRefreshReviews
    ));
}

#[test]
fn the_shipped_chat_rail_leads_with_default_branch_ci() {
    use sheprd_github::pull_request::{Outcome, branch_fixture};
    use sheprd_mods::Chat;
    let sources = crate::mods::chat_rail::bundled_sources().unwrap();
    let now = SystemTime::now();
    let mut module = Mod::load(&sources, crate::mods::chat_rail::rail_limits(), now).unwrap();
    let checks = branch_fixture(
        "main",
        &[
            ("build", Outcome::Passed),
            ("test", Outcome::Pending),
            ("lint", Outcome::Failed),
        ],
    );
    let ci = crate::chat::main_ci::mod_view(&checks);
    // Failures first, then what runs; passed checks stay in the summary.
    let names: Vec<_> = ci.checks.iter().map(|check| check.name.as_str()).collect();
    assert_eq!(names, ["lint", "test"]);
    assert_eq!(ci.tone, "danger");
    let state = State {
        chat: Some(Chat {
            pane: "w1:p2".into(),
            main_ci: Some(ci),
            ..Chat::default()
        }),
        ..State::default()
    };
    let Some(Node::Column(root)) = module.view(&state, now).unwrap() else {
        panic!("expected root column");
    };
    let Node::Column(section) = &root.children[0] else {
        panic!("expected the CI section first");
    };
    let Node::Row(header) = &section.children[0] else {
        panic!("expected the CI header");
    };
    assert_eq!(header.id.as_deref(), Some("chat-rail-section-main-ci"));
    let Node::Column(body) = &section.children[1] else {
        panic!("expected the CI body");
    };
    // The commit row and the two checks that need a look.
    assert_eq!(body.children.len(), 3);
    assert!(matches!(
        &body.children[0],
        Node::Row(row) if row.action == Some(sheprd_mods::Action::OpenUrl(
            "https://github.com/acme/app/actions?query=branch%3Amain".into()
        ))
    ));
}
