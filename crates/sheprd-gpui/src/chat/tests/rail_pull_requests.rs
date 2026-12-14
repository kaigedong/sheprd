//! The rail's Pull requests section: shown once the agent worked on one,
//! a row for each, and a click opens the pull request's page in the browser.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::chat::rail_folds::RailSection;
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::{
    Change, PullRequest, PullRequestAction, Tool, ToolContent, ToolKind, ToolStatus,
};
use sheprd_client::ConnectTarget;

mod cli;

const URL: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/1446";

/// The section's header, by the selector `render_chat_rail_section` gives it.
fn section() -> &'static str {
    let index = RailSection::PullRequests.index();
    Box::leak(format!("chat-rail-section-{index}").into_boxed_str())
}

fn idle(entries: Vec<Entry>) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = entries;
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn a_pull_request_the_agent_worked_on_gets_a_section_and_opens_on_click(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(vec![agent(1, "Opening it.")]), cx);
    assert!(cx.debug_bounds(section()).is_none(), "nothing to list yet");

    let mut pull = PullRequest::parse(URL).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::PullRequest { pull_request: pull },
            cursor: cursor(1, 1),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-rail-pull-request-0").is_some()
    });
    assert!(
        cx.debug_bounds("chat-rail").is_some(),
        "the rail shows for it"
    );
    assert!(cx.debug_bounds(section()).is_some());

    // Nothing lists it in the app, so its page opens.
    let row = cx.debug_bounds("chat-rail-pull-request-0").unwrap();
    cx.simulate_click(row.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(cx.opened_url().as_deref(), Some(URL));
}

#[gpui::test]
fn a_saved_fold_applies_to_a_new_pr_and_clicks_update_the_default(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |window, _| {
        window.apply_stored_chrome(crate::preferences::Chrome {
            chat_rail_folded: vec!["pull_requests".into()],
            ..Default::default()
        });
    });
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(vec![agent(1, "Opening it.")]), cx);
    let mut pull = PullRequest::parse(URL).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    send(
        &mut stream,
        &ServerMessage::Change {
            change: Change::PullRequest { pull_request: pull },
            cursor: cursor(1, 1),
        },
    );
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds(section()).is_some()
    });
    assert!(cx.debug_bounds("chat-pull-requests").is_none());
    for folded in [false, true] {
        let header = cx.debug_bounds(section()).unwrap();
        cx.simulate_click(header.center(), Modifiers::default());
        poll(&view, &program, cx);
        view.read_with(cx, |window, _| {
            assert_eq!(
                window
                    .chat_rail_folded
                    .iter()
                    .any(|key| key == "pull_requests"),
                folded
            );
        });
    }
}

/// The Pull requests section's item for the pull request at `URL`.
fn listed_pull_request() -> crate::orchestrator::Item {
    use crate::orchestrator::{Item, ItemKey, Provider, PullRequest, SourceKey};
    Item {
        key: ItemKey {
            source: SourceKey {
                provider: Provider::Github,
                host: "github.com".into(),
                repository: "sheprd-labs/herdr-gpui".into(),
            },
            native_id: "pr/1446".into(),
        },
        identifier: "#1446".into(),
        title: "Listed in the section".into(),
        description: None,
        acceptance: None,
        state: "open".into(),
        url: Some(URL.into()),
        author: None,
        assignee: None,
        labels: Vec::new(),
        parent_id: None,
        blocked_by: Vec::new(),
        priority: None,
        created_at: None,
        updated_at: None,
        pull_request: Some(PullRequest {
            number: 1446,
            additions: None,
            deletions: None,
            base_ref: "main".into(),
            head_ref: "topic".into(),
            base_sha: String::new(),
            head_sha: String::new(),
            head_repository: None,
        }),
        activity: None,
    }
}

#[gpui::test]
fn a_pull_request_the_section_lists_still_opens_its_page(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    cx.update(|_, cx| {
        view.update(cx, |window, cx| {
            window.config.sidebar_style.activity_bar = true;
            let id = window.sections_view(cx);
            window.activity.section_view = Some(id);
            let specs = window.repo_specs();
            let section = window.section_view().unwrap();
            section.update(cx, |section, cx| {
                section.set_repos(specs, cx);
                section.seed_test_snapshot(vec![listed_pull_request()], Vec::new(), Vec::new(), cx);
            });
        });
    });
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = idle(vec![agent(1, "Opened it.")])
    else {
        unreachable!("idle is a snapshot");
    };
    let mut pull = PullRequest::parse(URL).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    transcript.pull_requests = vec![pull];
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    let panel = view.read_with(cx, |window, _| window.activity_panel());

    let row = cx.debug_bounds("chat-rail-pull-request-0").expect("row");
    cx.simulate_click(row.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(cx.opened_url().as_deref(), Some(URL));
    view.read_with(cx, |window, cx| {
        assert_eq!(window.activity_panel(), panel, "the section stays closed");
        let section = window.section_view().unwrap();
        assert!(
            section.read(cx).open_detail_key().is_none(),
            "the section opens no page for it"
        );
    });
}

#[gpui::test]
fn pull_requests_lead_the_rail_above_the_changed_files(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let edit = Entry {
        id: EntryId(1),
        kind: EntryKind::Tool(Tool {
            call_id: "call".into(),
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
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = idle(vec![edit])
    else {
        unreachable!("idle is a snapshot");
    };
    let mut pull = PullRequest::parse(URL).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    transcript.pull_requests = vec![pull];
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );

    let changed = format!("chat-rail-section-{}", RailSection::Changed.index());
    let changed = Box::leak(changed.into_boxed_str());
    let pulls = cx.debug_bounds(section()).expect("pull requests section");
    let files = cx.debug_bounds(changed).expect("changed section");
    assert!(
        pulls.top() < files.top(),
        "pull requests {pulls:?} lead the changed files {files:?}"
    );
}

#[cfg(feature = "reviews")]
#[gpui::test]
fn the_branchs_review_issues_show_without_a_pull_request_in_the_chat(cx: &mut TestAppContext) {
    use sheprd_review::{
        ChatInsights, Finding, FindingKind, FindingStatus, ServiceConfig, Severity,
    };

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let tree = snapshot.workspaces[0].worktree.as_mut().unwrap();
        tree.key = crate::sidebar::layout_tests::REPO_KEY.into();
    });
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(vec![agent(1, "Ready.")]), cx);
    view.update(cx, |view, cx| {
        let chat = view.chats.pane("w1:p1").unwrap();
        assert!(view.chat_review_scope(chat).is_none());

        let mut pr = crate::pull_request::fixture().unwrap();
        pr.base_ref_name = "release".into();
        view.seed_chat_own_pull_request("w1:p1", pr);
        let chat = view.chats.pane("w1:p1").unwrap();
        let (key, targets) = view.chat_review_scope(chat).expect("worktree review");
        assert_eq!(key.pulls, [("example/project".into(), 8)]);
        assert_eq!(targets[0].default_branch, "release");
        let finding = Finding {
            id: "p2".into(),
            title: "Keep the sent marker".into(),
            body: String::new(),
            severity: Severity::P2,
            kind: FindingKind::Review,
            status: FindingStatus::Open,
            file_path: None,
            line_start: None,
            line_end: None,
            repository: Some("example/project".into()),
            pr_number: Some(8),
            url: None,
            suggested_code: None,
            rule: None,
            created_at: None,
        };
        view.review_services.seed(
            ServiceConfig::default(),
            key,
            ChatInsights {
                review_findings: vec![finding],
                ..ChatInsights::default()
            },
        );
        cx.notify();
    });
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-rail-review-issue-0").is_some());
    let composer = view.read_with(cx, |view, _| {
        view.chats.pane("w1:p1").unwrap().composer.clone().unwrap()
    });
    composer.update(cx, |input, cx| input.set_text_at("Existing", 8, cx));
    let button = cx.debug_bounds("chat-rail-review-fix-all").unwrap();
    let selector = format!("chat-rail-section-{}", RailSection::Reviews.index());
    let header = cx
        .debug_bounds(Box::leak(selector.into_boxed_str()))
        .unwrap();
    assert!(header.contains(&button.center()));
    cx.simulate_click(button.center(), Modifiers::default());
    poll(&view, &program, cx);
    let draft = composer.read_with(cx, |input, _| input.text().to_owned());
    assert!(draft.starts_with("Existing\n\nFix all"));
    assert!(draft.contains("Keep the sent marker"));
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane("w1:p1").unwrap();
        assert!(
            pane.rail_folds
                .section(RailSection::Reviews, true)
                .is_open()
        );
    });
}

#[gpui::test]
fn only_the_branchs_pull_request_leads_and_the_rest_are_mentioned(cx: &mut TestAppContext) {
    const OWN: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/1400";
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let tree = snapshot.workspaces[0].worktree.as_mut().unwrap();
        tree.key = crate::sidebar::layout_tests::REPO_KEY.into();
    });
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = idle(vec![agent(1, "Opened another.")])
    else {
        unreachable!("idle is a snapshot");
    };
    let pull = |url, action| {
        let mut pull = PullRequest::parse(url).unwrap();
        pull.actions = vec![action];
        pull
    };
    // The newest, which the agent created, is not this branch's.
    transcript.pull_requests = vec![
        pull(OWN, PullRequestAction::Viewed),
        pull(URL, PullRequestAction::Created),
    ];
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    let opens = |row: &'static str, cx: &mut gpui::VisualTestContext| {
        let row = cx.debug_bounds(row).expect("row");
        cx.simulate_click(row.center(), Modifiers::default());
        poll(&view, &program, cx);
        cx.opened_url()
    };
    // Until a lookup answers, none is known to be the branch's.
    let heading = cx.debug_bounds("chat-rail-mentioned").expect("heading");
    let first = cx.debug_bounds("chat-rail-pull-request-0").expect("row");
    assert!(heading.top() < first.top());
    assert_eq!(opens("chat-rail-pull-request-0", cx).as_deref(), Some(URL));

    view.update(cx, |view, cx| {
        let mut pr = crate::pull_request::fixture().unwrap();
        pr.url = OWN.into();
        view.seed_chat_own_pull_request("w1:p1", pr);
        #[cfg(feature = "reviews")]
        {
            let chat = view.chats.pane("w1:p1").unwrap();
            let (_, targets) = view.chat_review_scope(chat).unwrap();
            // The branch PR leads even when the agent only viewed it and
            // later created another one.
            let numbers: Vec<_> = targets.iter().map(|target| target.pr_number).collect();
            assert_eq!(numbers, [1400, 1446]);
        }
        cx.notify();
    });
    poll(&view, &program, cx);
    let own = cx.debug_bounds("chat-rail-pull-request-0").expect("row");
    let heading = cx.debug_bounds("chat-rail-mentioned").expect("heading");
    let other = cx.debug_bounds("chat-rail-pull-request-1").expect("row");
    assert!(own.top() < heading.top() && heading.top() < other.top());
    assert_eq!(opens("chat-rail-pull-request-0", cx).as_deref(), Some(OWN));
    assert_eq!(opens("chat-rail-pull-request-1", cx).as_deref(), Some(URL));
}

#[gpui::test]
fn the_branchs_ready_pull_request_offers_merge_now(cx: &mut TestAppContext) {
    use crate::chat::rail_merge::{AUTO_MERGE, Armed, MERGE_CLI, MERGE_NOW, MergeButton};
    use std::time::Instant;
    const OWN: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/1400";
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let tree = snapshot.workspaces[0].worktree.as_mut().unwrap();
        tree.key = crate::sidebar::layout_tests::REPO_KEY.into();
    });
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = idle(vec![agent(1, "Opened it.")])
    else {
        unreachable!("idle is a snapshot");
    };
    let mut pull = PullRequest::parse(OWN).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    transcript.pull_requests = vec![pull];
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    let seed = |pr: crate::pull_request::PullRequest, cx: &mut gpui::VisualTestContext| {
        view.update(cx, |view, cx| {
            view.seed_chat_own_pull_request("w1:p1", pr);
            cx.notify();
        });
        poll(&view, &program, cx);
    };

    // A check failed: Merge now is disabled, says why, and offers to merge
    // when ready.
    let mut pr = crate::pull_request::fixture().unwrap();
    pr.url = OWN.into();
    seed(pr, cx);
    assert!(cx.debug_bounds("chat-rail-pull-request-0").is_some());
    let disabled = cx.debug_bounds(MERGE_NOW).expect("disabled merge now");
    assert!(cx.debug_bounds("chat-rail-merge-why").is_some());
    assert!(cx.debug_bounds(AUTO_MERGE).is_some());
    cx.simulate_click(disabled.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(
        !view.read_with(cx, |window, _| window.rail_merge.auto(OWN).is_some()),
        "a disabled click turns nothing on"
    );

    // Green and clean, it offers the merge; the first click only arms it.
    let mut pr = crate::pull_request::green_fixture().unwrap();
    pr.url = OWN.into();
    pr.number = 1400;
    seed(pr.clone(), cx);
    assert!(cx.debug_bounds(MERGE_CLI).is_none());
    let button = cx.debug_bounds(MERGE_NOW).expect("merge now");
    let state = |cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |window, _| {
            let pr = window.rail_pull_request(OWN);
            let armed = Armed {
                pane: "w1:p1",
                button: MERGE_NOW,
                url: OWN,
            };
            window
                .rail_merge
                .button(armed, pr.as_deref(), Instant::now())
        })
    };
    assert_eq!(state(cx), MergeButton::Ready);
    cx.simulate_click(button.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(state(cx), MergeButton::Confirm);
    assert!(
        cx.debug_bounds(MERGE_NOW).is_some(),
        "it waits for the second"
    );

    // An App refusal offers local gh. The already armed Merge now cannot
    // authorize it, and a push takes the offer away.
    view.update(cx, |view, cx| {
        view.rail_merge.seed_denied_merge(&pr);
        cx.notify();
    });
    poll(&view, &program, cx);
    let cli = cx.debug_bounds(MERGE_CLI).expect("one-time CLI option");
    cx.simulate_click(cli.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert_eq!(state(cx), MergeButton::Ready);
    assert_eq!(
        view.read_with(cx, |window, _| {
            window.rail_merge.button(
                Armed {
                    pane: "w1:p1",
                    button: MERGE_CLI,
                    url: OWN,
                },
                Some(&pr),
                Instant::now(),
            )
        }),
        MergeButton::Confirm
    );
    pr.head_ref_oid = "f".repeat(40);
    seed(pr, cx);
    assert!(cx.debug_bounds(MERGE_CLI).is_none());

    // Once in its merge queue, GitHub merges it: no controls.
    let mut queued = crate::pull_request::green_fixture().unwrap();
    queued.url = OWN.into();
    queued.merge_queue = true;
    queued.is_in_merge_queue = true;
    seed(queued, cx);
    assert!(cx.debug_bounds(MERGE_NOW).is_none());
    assert!(cx.debug_bounds(AUTO_MERGE).is_none());
}

#[gpui::test]
fn merge_when_ready_asks_the_agent_to_fix_then_merges(cx: &mut TestAppContext) {
    use crate::chat::rail_merge::{AUTO_MERGE, MERGE_NOW};
    const OWN: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/1400";
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let tree = snapshot.workspaces[0].worktree.as_mut().unwrap();
        tree.key = crate::sidebar::layout_tests::REPO_KEY.into();
    });
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = idle(vec![agent(1, "Opened it.")])
    else {
        unreachable!("idle is a snapshot");
    };
    let mut pull = PullRequest::parse(OWN).unwrap();
    pull.actions = vec![PullRequestAction::Created];
    transcript.pull_requests = vec![pull];
    let mut stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    // Each window tick drives it, as the poll task does.
    let tick = |pr: Option<crate::pull_request::PullRequest>, cx: &mut gpui::VisualTestContext| {
        view.update(cx, |view, cx| {
            if let Some(pr) = pr {
                view.seed_chat_own_pull_request("w1:p1", pr);
            }
            view.update_rail_merge(cx);
            cx.notify();
        });
        poll(&view, &program, cx);
    };
    let mut failing = crate::pull_request::fixture().unwrap();
    failing.url = OWN.into();
    tick(Some(failing.clone()), cx);

    let button = cx.debug_bounds(AUTO_MERGE).expect("merge when ready");
    cx.simulate_click(button.center(), Modifiers::default());
    poll(&view, &program, cx);
    tick(None, cx);
    tick(None, cx);
    let prompt = std::iter::from_fn(|| read(&mut stream)).find_map(|message| match message {
        ClientMessage::Command {
            command: sheprd_chat_protocol::Command::Prompt { text, .. },
            ..
        } => Some(text),
        _ => None,
    });
    let prompt = prompt.expect("the failure went to the agent");
    assert!(prompt.contains("\"ci/lint\""), "{prompt}");
    let fixes = view.read_with(cx, |window, _| {
        window.rail_merge.auto(OWN).map(|auto| auto.fixes)
    });
    assert_eq!(fixes, Some(1), "asked once for this head");
    assert!(cx.debug_bounds("chat-rail-auto-merge-log").is_some());

    // A click turns it off, and another back on.
    let auto_on = |cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |window, _| window.rail_merge.auto(OWN).is_some())
    };
    let button = cx.debug_bounds(AUTO_MERGE).expect("merge when ready is on");
    cx.simulate_click(button.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(!auto_on(cx));
    let button = cx.debug_bounds(AUTO_MERGE).expect("merge when ready");
    cx.simulate_click(button.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(auto_on(cx));

    // The fix landed and everything passed: it starts merging by itself.
    let mut green = crate::pull_request::green_fixture().unwrap();
    green.url = OWN.into();
    green.head_ref_oid = "fixed".into();
    tick(Some(green), cx);
    let on = view.read_with(cx, |window, _| window.rail_merge.auto(OWN).cloned());
    let on = on.expect("still on until it merged");
    assert_eq!(on.log.last().map(String::as_str), Some("Ready: merging"));
    assert!(
        cx.debug_bounds(MERGE_NOW).is_some(),
        "it shows the merge running"
    );
}
