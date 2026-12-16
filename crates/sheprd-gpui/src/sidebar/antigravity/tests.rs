#![allow(clippy::unwrap_used)]

use std::{collections::HashSet, path::PathBuf};

use rusqlite::Connection;

use super::store::{
    AntigravitySession, DEFAULT_WORKSPACE_KEY, DEFAULT_WORKSPACE_NAME, SessionFilter, SidebarPrefs,
    WorkspaceOverride, build_fts_query, format_relative_time, group_session_indices, load_sessions,
    parse_timestamp, parse_workspace_uri, search_fts,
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
