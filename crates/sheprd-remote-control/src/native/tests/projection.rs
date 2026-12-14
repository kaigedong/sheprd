//! Home is projected from the layout, the chats' summaries, and the pull
//! requests of the same boot.

use super::*;
use crate::control::pull_requests::{
    PullRequests, Tone, UncommittedCheckout, UnopenedBranch, WorkspacePullRequest,
};
use model::{Home, Run, Sources};
use sheprd_chat_protocol::Status;

fn summary(questions: usize) -> Summary {
    Summary {
        connected: true,
        status: Status::Working,
        question: (questions > 0).then(|| permission(1)),
        questions,
        ..Summary::default()
    }
}

fn pull_requests(boot: &str, branch: &str) -> PullRequests {
    PullRequests {
        boot_id: boot.into(),
        entries: vec![WorkspacePullRequest {
            workspace_id: "w1".into(),
            cwd: "/work".into(),
            branch: branch.into(),
            number: 7,
            url: "https://github.com/o/r/pull/7".into(),
            tone: Tone::Ready,
            title: String::new(),
            state: Default::default(),
            details: None,
            head_oid: String::new(),
        }],
        unopened: Vec::new(),
        uncommitted: Vec::new(),
        recap_seen: None,
        absent: Vec::new(),
    }
}

#[test]
fn only_the_current_desktop_can_suppress_a_phone_recap() {
    let mut snapshot = pull_requests("b", "main");
    assert_eq!(project(HashMap::new(), &snapshot).recap_seen, None);
    snapshot.recap_seen = Some(42);
    assert_eq!(project(HashMap::new(), &snapshot).recap_seen, Some(42));
    snapshot.boot_id = "old".into();
    assert_eq!(project(HashMap::new(), &snapshot).recap_seen, None);
}

fn project(summaries: HashMap<String, Summary>, pull_requests: &PullRequests) -> Home {
    Home::project(Sources {
        labels: &Default::default(),
        checkouts: &Default::default(),
        recognized: &Default::default(),
        computer: "Studio",
        favorites: &Default::default(),
        fingerprint: "FP",
        layout: &layout(EndpointId::random()),
        load: None,
        summaries,
        pull_requests,
        shortcuts_ms: 0,
        tags: Default::default(),
        version: "20261106.1",
        unread: &Default::default(),
        waiting: 0,
    })
}

#[test]
fn home_lists_chats_and_terminals_with_their_summaries() {
    let home = project(
        [("p1".to_owned(), summary(2))].into(),
        &PullRequests::default(),
    );
    assert_eq!(home.computer, "Studio");
    assert!(home.connected);
    let workspace = &home.workspaces[0];
    assert_eq!(workspace.branch.as_deref(), Some("main"));
    let chat = &workspace.chats[0];
    assert_eq!(
        (chat.pane.as_str(), chat.status),
        ("p1", AgentStatus::Working)
    );
    assert_eq!(chat.summary.as_ref().unwrap().questions, 2);
    let terminal = &workspace.terminals[0];
    assert_eq!(terminal.panes[0].pane, "p2");
    assert!(terminal.panes[0].focused);
    let agent = terminal.agent.as_ref().unwrap();
    assert_eq!(agent.status, AgentStatus::Done);
    assert_eq!(agent.pane.as_deref(), Some("p2"));
    assert_eq!(agent.title.as_deref(), Some("Fix the build"));
}

#[test]
fn a_chat_not_linked_yet_has_no_summary() {
    let home = project(HashMap::new(), &PullRequests::default());
    assert!(home.workspaces[0].chats[0].summary.is_none());
    let json = serde_json::to_value(&home).unwrap();
    assert!(json["workspaces"][0]["chats"][0].get("summary").is_none());
}

#[test]
fn a_pull_request_shows_only_for_the_same_boot_and_branch() {
    let shown = project(HashMap::new(), &pull_requests("b", "main"));
    let pr = shown.workspaces[0].pull_request.as_ref().unwrap();
    assert_eq!((pr.number, pr.tone), (7, Tone::Ready));
    for stale in [
        pull_requests("other boot", "main"),
        pull_requests("b", "dev"),
    ] {
        let home = project(HashMap::new(), &stale);
        assert!(home.workspaces[0].pull_request.is_none());
        let json = serde_json::to_value(&home).unwrap();
        assert!(json["workspaces"][0].get("pull_request").is_none());
    }
}

#[test]
fn commits_without_a_pull_request_show_only_for_the_same_boot_and_branch() {
    let waiting = |boot: &str, branch: &str| PullRequests {
        boot_id: boot.into(),
        entries: Vec::new(),
        unopened: vec![UnopenedBranch {
            workspace_id: "w1".into(),
            cwd: "/work".into(),
            branch: branch.into(),
            commits: 4,
        }],
        uncommitted: Vec::new(),
        recap_seen: None,
        absent: Vec::new(),
    };
    let commits =
        |update: &PullRequests| project(HashMap::new(), update).workspaces[0].unopened_commits;
    let boot = layout(EndpointId::random()).boot;
    assert_eq!(commits(&waiting(&boot, "main")), Some(4));
    assert_eq!(commits(&waiting("other", "main")), None);
    assert_eq!(commits(&waiting(&boot, "other")), None);
}

#[test]
fn uncommitted_changes_show_only_for_the_same_boot_and_branch() {
    let dirty = |boot: &str, branch: &str| PullRequests {
        boot_id: boot.into(),
        uncommitted: vec![UncommittedCheckout {
            workspace_id: "w1".into(),
            cwd: "/work".into(),
            branch: branch.into(),
        }],
        ..PullRequests::default()
    };
    let shown = |update: &PullRequests| project(HashMap::new(), update).workspaces[0].uncommitted;
    let boot = layout(EndpointId::random()).boot;
    assert!(shown(&dirty(&boot, "main")));
    assert!(!shown(&dirty("other", "main")));
    assert!(!shown(&dirty(&boot, "other")));
    let json = serde_json::to_value(project(HashMap::new(), &PullRequests::default())).unwrap();
    assert!(json["workspaces"][0].get("uncommitted").is_none());
}

#[test]
fn runs_name_palette_colors_and_write_only_the_flags_set() {
    let (columns, rows) = model::screen("\x1b[31mred\x1b[0m \x1b[95;1mbb\x1b[0m\nplain");
    assert_eq!(columns, 6);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][0].fg.as_deref(), Some("red"));
    assert_eq!(rows[0][2].fg.as_deref(), Some("bright_magenta"));
    assert!(rows[0][2].bold);
    let plain = serde_json::to_value(&rows[1][0]).unwrap();
    assert_eq!(plain, serde_json::json!({"text": "plain"}));
}

#[test]
fn rgb_and_256_colors_become_hex() {
    let (_, rows) = model::screen("\x1b[38;2;1;2;3ma\x1b[48;5;196mb");
    assert_eq!(rows[0][0].fg.as_deref(), Some("#010203"));
    assert_eq!(rows[0][1].bg.as_deref(), Some("#ff0000"));
}

#[test]
fn terminal_escapes_other_than_colors_never_reach_a_run() {
    let (_, rows) = model::screen("a\x1b]0;title\x07b\x1b[2Jc\x07d");
    let text: String = rows[0].iter().map(|run: &Run| run.text.as_str()).collect();
    assert_eq!(text, "abcd");
}

#[test]
fn a_terminal_names_the_pane_its_menu_may_move_into_a_chat() {
    let home = project(HashMap::new(), &PullRequests::default());
    let terminal = &home.workspaces[0].terminals[0];
    let wire = serde_json::to_value(terminal).unwrap();
    assert_eq!(
        wire["convert"],
        serde_json::json!({"agent": "claude", "pane": "p2"})
    );
    // Absent rather than null when nothing can move.
    let mut none = terminal.clone();
    none.convert = None;
    let wire = serde_json::to_value(&none).unwrap();
    assert!(wire.get("convert").is_none());
}

#[test]
fn browser_tabs_are_listed_in_their_workspace_for_the_same_boot() {
    use crate::control::browser_tabs::{BrowserTab, BrowserTabs, TabPage};
    let tab = |id, page| BrowserTab {
        id,
        workspace_id: "w1".into(),
        title: String::new(),
        page,
    };
    let tabs = BrowserTabs {
        live: false,
        boot_id: "b".into(),
        tabs: vec![
            tab(
                3,
                TabPage::File {
                    root: "/tmp/mocks".into(),
                    entry: "v1/My Mock.html".into(),
                },
            ),
            tab(
                4,
                TabPage::Web {
                    url: "http://localhost:5173/app?x=1#/settings".into(),
                },
            ),
            tab(
                5,
                TabPage::Web {
                    url: "https://docs.rs/".into(),
                },
            ),
        ],
        theme_css: String::new(),
    };
    let mut home = project(HashMap::new(), &PullRequests::default());
    home.list_browsers(&tabs, "other boot");
    assert!(home.workspaces[0].browsers.is_empty());
    home.list_browsers(&tabs, "b");
    let json = serde_json::to_value(&home.workspaces[0].browsers).unwrap();
    assert_eq!(
        json,
        serde_json::json!([
            {"tab": "3", "title": "My Mock.html", "kind": "file", "start": "/v1/My%20Mock.html"},
            {"tab": "4", "title": "localhost", "kind": "web",
             "url": "http://localhost:5173/app?x=1#/settings", "start": "/app?x=1#/settings"},
            {"tab": "5", "title": "docs.rs", "kind": "web", "url": "https://docs.rs/"},
        ])
    );
}
