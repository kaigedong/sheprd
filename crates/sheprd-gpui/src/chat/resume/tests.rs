#![allow(clippy::unwrap_used)]

use super::*;
use sheprd_chat_protocol::SessionInfo;
use sheprd_client::herdr::AgentKind;
use sheprd_traces::Visibility;

const HOST: &str = "this-mac";

fn session(native_id: &str, agent: AgentKind, cwd: &str) -> Session {
    Session {
        id: format!("{HOST}:{native_id}"),
        host_id: HOST.into(),
        host: "mac".into(),
        agent,
        native_id: native_id.into(),
        user: "me@mac".into(),
        title: Some(format!("Fix {native_id}")),
        model: None,
        cwd: Some(cwd.into()),
        branch: Some("main".into()),
        agent_version: None,
        started_at: Some(1_000),
        updated_at: Some(2_000),
        messages: 4,
        user_messages: 2,
        tool_calls: 0,
        errors: 0,
        tokens_in: 0,
        tokens_out: 0,
        visibility: Visibility::Private,
    }
}

fn folders() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/code/app"),
        PathBuf::from("/worktrees/app/feature"),
    ]
}

fn ids(rows: &[Resumable]) -> Vec<&str> {
    rows.iter().map(|row| row.session.as_str()).collect()
}

#[test]
fn only_this_projects_sessions_are_offered_in_the_index_order() {
    let sessions = [
        session("in-main", AgentKind::Claude, "/code/app"),
        session("in-subfolder", AgentKind::Codex, "/code/app/crates/ui"),
        session("in-worktree", AgentKind::Claude, "/worktrees/app/feature"),
        session("elsewhere", AgentKind::Claude, "/code/other"),
        session("prefix-only", AgentKind::Claude, "/code/application"),
    ];
    let rows = resumable(&sessions, Some(HOST), Some(&folders()[..]));
    assert_eq!(ids(&rows), ["in-main", "in-subfolder", "in-worktree"]);
    assert_eq!(rows[1].agent, Agent::Codex);
    assert_eq!(rows[1].cwd, "/code/app/crates/ui");
    // Without folders, every project's sessions are offered.
    assert_eq!(resumable(&sessions, Some(HOST), None).len(), sessions.len());
}

#[test]
fn other_hosts_agents_no_chat_continues_and_unsafe_ids_are_left_out() {
    let mut replicated = session("from-peer", AgentKind::Claude, "/code/app");
    replicated.host_id = "other-mac".into();
    let mut no_folder = session("no-folder", AgentKind::Claude, "/code/app");
    no_folder.cwd = None;
    let sessions = [
        replicated,
        no_folder,
        session("pi-session", AgentKind::Pi, "/code/app"),
        session("-rf", AgentKind::Claude, "/code/app"),
        session("a b", AgentKind::Claude, "/code/app"),
        session("kept", AgentKind::Claude, "/code/app"),
    ];
    assert_eq!(
        ids(&resumable(&sessions, Some(HOST), Some(&folders()[..]))),
        ["kept"]
    );
    // An index that does not know its own host offers nothing rather than
    // another computer's sessions.
    assert!(resumable(&sessions, None, Some(&folders()[..])).is_empty());
}

#[test]
fn the_search_reads_title_branch_agent_folder_and_id() {
    let mut fix = session("abc-1", AgentKind::Claude, "/code/app");
    fix.title = Some("Fix the Login page".into());
    let mut codex = session("abc-2", AgentKind::Codex, "/code/app/api");
    codex.branch = Some("feature/router".into());
    codex.title = None;
    let rows = resumable(&[fix, codex], Some(HOST), Some(&folders()[..]));
    let found = |query: &str| -> Vec<String> {
        matching(&rows, query)
            .map(|row| row.session.clone())
            .collect()
    };
    assert_eq!(found(""), ["abc-1", "abc-2"]);
    assert_eq!(found("login"), ["abc-1"]);
    assert_eq!(found("ROUTER"), ["abc-2"]);
    assert_eq!(found("codex"), ["abc-2"]);
    assert_eq!(found("/api"), ["abc-2"]);
    assert_eq!(found("abc-1"), ["abc-1"]);
    assert!(found("nothing").is_empty());
}

#[test]
fn the_search_lists_a_bounded_number_of_rows() {
    let sessions: Vec<Session> = (0..ROWS + 10)
        .map(|index| session(&format!("s{index}"), AgentKind::Claude, "/code/app"))
        .collect();
    let rows = resumable(&sessions, Some(HOST), Some(&folders()[..]));
    assert_eq!(matching(&rows, "").count(), ROWS);
}

#[test]
fn the_command_is_asked_for_alone_and_offered_while_typed() {
    assert!(asked("/resume"));
    assert!(asked("  /resume \n"));
    assert!(!asked("/resume abc"));
    assert!(!asked("/resumes"));
    assert!(!asked("resume"));
    assert!(offered("/"));
    assert!(offered("/res"));
    assert!(offered("/resume"));
    assert!(!offered("/review"));
    assert!(!offered("/resume abc"));
    assert!(!offered("resume"));
}

#[test]
fn a_resume_goes_before_the_agents_name() {
    let resume = Resume {
        session: "0c6f0c39-3c1e-4b7e-9a51-6d1b8e2d7f10".into(),
        cwd: PathBuf::from("/code/app"),
    };
    let mut argv = vec![
        "sheprd-acp".to_owned(),
        "--choose".to_owned(),
        "claude".to_owned(),
    ];
    resume.insert_into(&mut argv);
    assert_eq!(
        argv,
        [
            "sheprd-acp",
            "--choose",
            "--resume",
            "0c6f0c39-3c1e-4b7e-9a51-6d1b8e2d7f10",
            "claude"
        ]
    );
    assert_eq!(
        resume.line_words(),
        "--resume 0c6f0c39-3c1e-4b7e-9a51-6d1b8e2d7f10 "
    );
}

#[test]
fn a_chat_runs_the_session_its_transcript_names() {
    let mut transcript = Transcript::new("Claude");
    assert!(!runs(&transcript, "abc"));
    transcript.session = Some(SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: None,
        cwd: None,
        id: "abc".into(),
        title: None,
    });
    assert!(runs(&transcript, "abc"));
    assert!(!runs(&transcript, "abcd"));
}

#[test]
fn worktrees_are_read_from_porcelain_output() {
    let porcelain = "worktree /code/app\0HEAD 1234\0branch refs/heads/main\0\0\
                     worktree /worktrees/app/my feature\0HEAD 5678\0detached\0\0";
    assert_eq!(
        worktrees(porcelain),
        [
            PathBuf::from("/code/app"),
            PathBuf::from("/worktrees/app/my feature")
        ]
    );
    assert!(worktrees("").is_empty());
}

#[test]
fn a_folder_outside_git_is_its_own_project() {
    let dir = tempfile::tempdir().unwrap();
    let folders = project_folders(dir.path());
    assert_eq!(folders.last().map(PathBuf::as_path), Some(dir.path()));
}
