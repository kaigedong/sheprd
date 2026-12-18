#![allow(clippy::unwrap_used)]

use std::{collections::HashSet, path::PathBuf};

use rusqlite::Connection;
use sheprd_chat_protocol::{Entry, EntryId, EntryKind, Status, Transcript};

use super::{
    ReplyWatermark, SessionIndicator, UnreadTracker,
    remote::{parse_remote_fts_hits, parse_remote_snapshot},
    store::{
        AddedWorkspace, AntigravitySession, DEFAULT_WORKSPACE_KEY, DEFAULT_WORKSPACE_NAME,
        SessionFilter, SidebarPrefs, WorkspaceOverride, build_fts_query, format_relative_time,
        group_session_indices, load_sessions, parse_timestamp, parse_workspace_uri, search_fts,
        workspace_from_cwd, workspace_from_cwd_with_home,
    },
};

fn sample_session(
    id: &str,
    title: &str,
    ws_key: &str,
    ws_name: &str,
    ts: i64,
) -> AntigravitySession {
    AntigravitySession::new(
        id.into(),
        title.into(),
        ws_key.into(),
        ws_name.into(),
        Some(PathBuf::from(ws_key)),
        Some(ts),
    )
}

#[test]
fn parses_file_uris_and_percent_encoding() {
    assert_eq!(
        parse_workspace_uri(r#"["file:///Users/bobo/Documents/my%20repo/"]"#),
        Some(PathBuf::from("/Users/bobo/Documents/my repo"))
    );
    assert_eq!(parse_workspace_uri("[]"), None);
    assert_eq!(parse_workspace_uri(""), None);
}

#[test]
fn parses_sqlite_and_rfc3339_timestamps() {
    assert!(parse_timestamp("0001-01-01 00:00:00+00:00").is_none());
    assert!(parse_timestamp("").is_none());
    let ts = parse_timestamp("2026-12-16 06:31:44.90381+00:00").unwrap();
    let ts_rfc = parse_timestamp("2026-12-16T06:31:44Z").unwrap();
    assert_eq!(ts, ts_rfc);
}

#[test]
fn formats_compact_chinese_relative_times() {
    let now = 1_800_000_000;
    assert_eq!(format_relative_time(Some(now - 20), now), "刚刚");
    assert_eq!(format_relative_time(Some(now - 300), now), "5分钟");
    assert_eq!(format_relative_time(Some(now - 7200), now), "2小时");
    assert_eq!(format_relative_time(Some(now - 86_400 * 6), now), "6天");
    assert_eq!(format_relative_time(None, now), "");
}

#[test]
fn builds_safe_fts5_queries() {
    assert_eq!(
        build_fts_query("DNS config; DROP TABLE--"),
        "\"DNS\"* AND \"config\"* AND \"DROP\"* AND \"TABLE--\"*"
    );
    assert_eq!(build_fts_query("   "), "");
}

#[test]
fn loads_sessions_and_runs_fts_from_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("conversation_summaries.db");
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TABLE conversation_summaries (
            conversation_id TEXT PRIMARY KEY,
            title TEXT NOT NULL DEFAULT '',
            workspace_uris TEXT NOT NULL DEFAULT '',
            last_modified_time TEXT NOT NULL DEFAULT '',
            step_count INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT '',
            parent_conversation_id TEXT NOT NULL DEFAULT ''
        );
        CREATE VIRTUAL TABLE conversations_fts USING fts5(
            conversation_id UNINDEXED,
            title,
            user_body
        );
        INSERT INTO conversation_summaries VALUES
            ('s1', 'Partner API Review', '[\"file:///Users/bobo/ratio-backend\"]', '2026-12-16 06:00:00+00:00', 42, 'CASCADE_RUN_STATUS_IDLE', ''),
            ('s2', '', '[\"file:///Users/bobo/ratio-backend\"]', '2026-12-16 05:00:00+00:00', 0, 'CASCADE_RUN_STATUS_IDLE', ''),
            ('sub1', 'Subagent', '[\"file:///Users/bobo/ratio-backend\"]', '2026-12-16 06:05:00+00:00', 5, 'CASCADE_RUN_STATUS_IDLE', 's1'),
            ('s3', 'DNS Trouble', '[]', '2026-12-15 10:00:00+00:00', 12, 'CASCADE_RUN_STATUS_RUNNING', '');
        INSERT INTO conversations_fts VALUES
            ('s1', 'Partner API Review', 'checking webhook retry backoff'),
            ('s3', 'DNS Trouble', 'quantumult fake ip routing');",
    )
    .unwrap();
    drop(conn);

    let loaded = load_sessions(&db).unwrap();
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded[0].id, "s1");
    assert_eq!(loaded[0].workspace_name, "ratio-backend");
    assert_eq!(loaded[1].id, "s3");
    assert_eq!(loaded[1].workspace_key, DEFAULT_WORKSPACE_KEY);
    assert_eq!(loaded[1].workspace_name, DEFAULT_WORKSPACE_NAME);

    let hits = search_fts(&db, "quantumult").unwrap();
    assert!(hits.contains("s3"));
    assert!(!hits.contains("s1"));
}

#[test]
fn groups_pins_archives_and_filters_sessions() {
    let sessions = vec![
        sample_session("a1", "Older Pinned", "/repo/a", "a", 100),
        sample_session("a2", "Newer Unpinned", "/repo/a", "a", 200),
        sample_session("a3", "Archived One", "/repo/a", "a", 300),
    ];

    let mut prefs = SidebarPrefs::default();
    prefs.pinned.insert("a1".into());
    prefs.archived.insert("a3".into());
    prefs.renamed.insert("a2".into(), "Custom Name".into());

    let open: HashSet<&str> = ["a2"].into_iter().collect();

    let all = group_session_indices(&sessions, &prefs, &open, SessionFilter::All, "", None);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].session_indices.len(), 2);
    // Pinned sorts ahead of newer unpinned.
    assert_eq!(sessions[all[0].session_indices[0]].id, "a1");
    assert_eq!(
        sessions[all[0].session_indices[1]].display_title_shared(&prefs),
        "Custom Name"
    );

    let archived =
        group_session_indices(&sessions, &prefs, &open, SessionFilter::Archived, "", None);
    assert_eq!(archived.len(), 1);
    assert_eq!(sessions[archived[0].session_indices[0]].id, "a3");

    let open_only = group_session_indices(&sessions, &prefs, &open, SessionFilter::Open, "", None);
    assert_eq!(open_only[0].session_indices.len(), 1);
    assert_eq!(sessions[open_only[0].session_indices[0]].id, "a2");
}

#[test]
fn prefs_save_and_reload_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("antigravity-sidebar.json");
    let mut prefs = SidebarPrefs {
        active_view: true,
        ..SidebarPrefs::default()
    };
    prefs.pinned.insert("s1".into());
    prefs.archived.insert("s2".into());
    prefs.renamed.insert("s1".into(), "My Session".into());
    prefs.save(&path).unwrap();

    let reloaded = SidebarPrefs::load(&path);
    assert_eq!(reloaded, prefs);
}

#[test]
fn group_sessions_breaks_equal_timestamp_ties_deterministically() {
    let sessions = vec![
        sample_session("s-b", "B", "/repo/beta", "beta", 500),
        sample_session("s-a", "A", "/repo/alpha", "alpha", 500),
        sample_session("s-a2", "A2", "/repo/alpha", "alpha", 500),
    ];

    let prefs = SidebarPrefs::default();
    let open = HashSet::new();
    let grouped = group_session_indices(&sessions, &prefs, &open, SessionFilter::All, "", None);
    assert_eq!(grouped.len(), 2);
    assert_eq!(grouped[0].key, "/repo/alpha");
    assert_eq!(grouped[1].key, "/repo/beta");
    assert_eq!(sessions[grouped[0].session_indices[0]].id, "s-a");
    assert_eq!(sessions[grouped[0].session_indices[1]].id, "s-a2");
}

#[test]
fn workspace_overrides_regroup_sessions_and_match_search() {
    let sessions = vec![
        sample_session(
            "s1",
            "Sheprd Fix",
            "/repo/ratio-backend",
            "ratio-backend",
            200,
        ),
        sample_session(
            "s2",
            "DNS Issue",
            "/repo/ratio-backend",
            "ratio-backend",
            100,
        ),
    ];
    let mut prefs = SidebarPrefs::default();
    prefs.workspace_overrides.insert(
        "s1".into(),
        WorkspaceOverride {
            name: "sheprd".into(),
            path: Some(PathBuf::from("/Users/bobo/Documents/bobo/sheprd")),
        },
    );
    prefs.workspace_overrides.insert(
        "s2".into(),
        WorkspaceOverride {
            name: DEFAULT_WORKSPACE_NAME.into(),
            path: None,
        },
    );

    let open = HashSet::new();
    let grouped = group_session_indices(&sessions, &prefs, &open, SessionFilter::All, "", None);
    assert_eq!(grouped.len(), 2);
    assert_eq!(grouped[0].name, "sheprd");
    assert_eq!(grouped[1].key, DEFAULT_WORKSPACE_KEY);

    let filtered =
        group_session_indices(&sessions, &prefs, &open, SessionFilter::All, "sheprd", None);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].name, "sheprd");
}

#[test]
fn unread_tracker_shows_dot_only_for_unviewed_background_replies() {
    let mut tracker = UnreadTracker::default();
    let initial = ReplyWatermark {
        last_non_user_entry_id: 10,
        last_agent_text_len: 120,
    };

    // Initial observation of an already-open idle background tab is read (no false dot).
    assert_eq!(
        tracker.observe("s1", &Status::Idle, initial, false),
        SessionIndicator::None
    );

    // Focused idle tab never shows a dot.
    assert_eq!(
        tracker.observe("s1", &Status::Idle, initial, true),
        SessionIndicator::None
    );

    // Tab switches to background and begins working -> shows working ring.
    assert_eq!(
        tracker.observe("s1", &Status::Working, initial, false),
        SessionIndicator::Working
    );

    // Agent produces a new reply and finishes while unfocused -> solid unread dot.
    let replied = ReplyWatermark {
        last_non_user_entry_id: 12,
        last_agent_text_len: 340,
    };
    assert_eq!(
        tracker.observe("s1", &Status::Idle, replied, false),
        SessionIndicator::Unread
    );

    // Clicking / focusing immediately clears the dot.
    assert_eq!(
        tracker.observe("s1", &Status::Idle, replied, true),
        SessionIndicator::None
    );

    // Switching away afterwards keeps the dot cleared until a newer reply arrives.
    assert_eq!(
        tracker.observe("s1", &Status::Idle, replied, false),
        SessionIndicator::None
    );

    // Explicit click-time mark_seen also clears an unread session immediately.
    let newer = ReplyWatermark {
        last_non_user_entry_id: 14,
        last_agent_text_len: 400,
    };
    assert_eq!(
        tracker.observe("s1", &Status::Idle, newer, false),
        SessionIndicator::Unread
    );
    tracker.mark_seen("s1", newer);
    assert_eq!(
        tracker.observe("s1", &Status::Idle, newer, false),
        SessionIndicator::None
    );
}

#[test]
fn unread_tracker_ignores_starting_resume_replay_and_user_only_entries() {
    let mut tracker = UnreadTracker::default();

    // Resumed session starts empty in Starting state, then loads historical entries in Idle.
    assert_eq!(
        tracker.observe(
            "resumed",
            &Status::Starting,
            ReplyWatermark::default(),
            false
        ),
        SessionIndicator::Working
    );
    let replayed = ReplyWatermark {
        last_non_user_entry_id: 42,
        last_agent_text_len: 500,
    };
    assert_eq!(
        tracker.observe("resumed", &Status::Idle, replayed, false),
        SessionIndicator::None
    );

    // User-only entry does not advance ReplyWatermark.
    let mut transcript = Transcript::new("Antigravity");
    transcript.entries.push(Entry {
        id: EntryId(1),
        kind: EntryKind::Agent { text: "hi".into() },
    });
    let w1 = ReplyWatermark::from_transcript(&transcript);
    transcript.entries.push(Entry {
        id: EntryId(2),
        kind: EntryKind::User {
            text: "follow up".into(),
            files: 0,
            note: None,
            guest: None,
        },
    });
    let w2 = ReplyWatermark::from_transcript(&transcript);
    assert_eq!(w1, w2);

    // Streaming agent text growth advances the watermark.
    transcript.entries.push(Entry {
        id: EntryId(3),
        kind: EntryKind::Agent {
            text: "answering...".into(),
        },
    });
    let w3 = ReplyWatermark::from_transcript(&transcript);
    assert_ne!(w2, w3);
}

#[test]
fn workspace_from_cwd_maps_repo_and_default_paths() {
    let (key, name, path) = workspace_from_cwd(Some("/Users/bobo/Documents/bobo/sheprd/"));
    assert_eq!(key, "/Users/bobo/Documents/bobo/sheprd");
    assert_eq!(name, "sheprd");
    assert_eq!(
        path,
        Some(PathBuf::from("/Users/bobo/Documents/bobo/sheprd"))
    );

    let (key_none, name_none, path_none) = workspace_from_cwd(None);
    assert_eq!(key_none, DEFAULT_WORKSPACE_KEY);
    assert_eq!(name_none, DEFAULT_WORKSPACE_NAME);
    assert_eq!(path_none, None);
}

#[test]
fn added_workspaces_appear_even_without_sessions() {
    let sessions = vec![sample_session("s1", "Existing", "/repo/old", "old", 100)];
    let mut prefs = SidebarPrefs::default();
    prefs.added_workspaces.push(AddedWorkspace {
        name: "brand-new".into(),
        path: PathBuf::from("/repo/brand-new"),
        added_at: 500,
    });

    let open = HashSet::new();
    let grouped = group_session_indices(&sessions, &prefs, &open, SessionFilter::All, "", None);
    assert_eq!(grouped.len(), 2);
    // Newly added workspace (added_at=500) surfaces ahead of older inactive repo (ts=100).
    assert_eq!(grouped[0].name, "brand-new");
    assert!(grouped[0].session_indices.is_empty());
    assert_eq!(grouped[0].path, Some(PathBuf::from("/repo/brand-new")));
    assert_eq!(grouped[1].name, "old");

    // Search matches the empty added workspace by name.
    let matched =
        group_session_indices(&sessions, &prefs, &open, SessionFilter::All, "brand", None);
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].name, "brand-new");
}

#[test]
fn parses_remote_snapshot_and_fts_payloads() {
    let payload = br#"{
        "home": "/Users/bobo",
        "sessions": [
            ["s1", "Remote Task", "[\"file:///Users/bobo/Documents/bobo/sheprd\"]", "2026-12-18 06:00:00+00:00"],
            ["s2", "Home Chat", "[\"file:///Users/bobo\"]", "2026-12-17 05:00:00+00:00"]
        ],
        "prefs": {
            "active_view": true,
            "pinned": ["s1"],
            "renamed": {"s2": "Custom Remote"}
        }
    }"#;
    let snap = parse_remote_snapshot(payload).unwrap();
    assert_eq!(snap.home, Some(PathBuf::from("/Users/bobo")));
    assert_eq!(snap.sessions.len(), 2);
    assert_eq!(snap.sessions[0].id, "s1");
    assert_eq!(snap.sessions[0].workspace_name, "sheprd");
    assert_eq!(snap.sessions[1].workspace_key, DEFAULT_WORKSPACE_KEY);
    let prefs = snap.prefs.unwrap();
    assert!(prefs.pinned.contains("s1"));
    assert_eq!(
        prefs.renamed.get("s2").map(String::as_str),
        Some("Custom Remote")
    );

    let hits = parse_remote_fts_hits(br#"["s1", "s2"]"#).unwrap();
    assert!(hits.contains("s1") && hits.contains("s2"));

    // Remote macOS home dir maps to DEFAULT_WORKSPACE_KEY even when parsed on Linux.
    let (key, name, path) = workspace_from_cwd_with_home(
        Some("/Users/bobo/"),
        Some(std::path::Path::new("/Users/bobo")),
    );
    assert_eq!(key, DEFAULT_WORKSPACE_KEY);
    assert_eq!(name, DEFAULT_WORKSPACE_NAME);
    assert_eq!(path, None);
}
