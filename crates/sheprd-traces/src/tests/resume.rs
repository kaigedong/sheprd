use super::*;

fn indexed() -> (tempfile::TempDir, Store) {
    let home = tempfile::tempdir().unwrap();
    write(&claude_file(home.path()), fixtures::CLAUDE);
    let mut store = Store::in_memory().unwrap();
    index(&mut store, &host(), &roots(home.path()), &redactor(), NOW).unwrap();
    (home, store)
}

#[test]
fn sessions_under_a_folder_are_read_from_the_whole_index() {
    let (_home, store) = indexed();
    let id = host().id;
    let under = |folders: &[&str]| -> Vec<String> {
        store
            .sessions_under(&id, folders, 10)
            .unwrap()
            .into_iter()
            .map(|session| session.native_id)
            .collect()
    };
    assert_eq!(under(&["/home/me/code/app"]), ["0b5c7d1e"]);
    assert_eq!(under(&["/elsewhere", "/home/me/code"]), ["0b5c7d1e"]);
    assert_eq!(under(&["/home/me/code/app/"]), ["0b5c7d1e"]);
    // A folder whose name only starts the same is another folder.
    assert!(under(&["/home/me/code/ap"]).is_empty());
    assert!(under(&["/home/me/code/a%"]).is_empty());
    assert!(under(&[]).is_empty());
    assert!(
        store
            .sessions_under("another-host", &["/home/me/code/app"], 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_session_is_found_by_its_agents_own_id() {
    let (_home, store) = indexed();
    let id = host().id;
    // What the app reads the local host by.
    assert_eq!(store.local_host_id().unwrap(), Some(id.clone()));
    let found = store.sessions_named(&id, "0b5c7d1e").unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].cwd.as_deref(), Some("/home/me/code/app"));
    assert!(store.sessions_named(&id, "missing").unwrap().is_empty());
    assert!(
        store
            .sessions_named("another-host", "0b5c7d1e")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn windows_folders_match_with_either_separator() {
    let store = Store::in_memory().unwrap();
    let db = &store.connection;
    db.execute(
        "INSERT INTO hosts(host_id,label,os,kind) VALUES ('pc','pc','windows','local')",
        [],
    )
    .unwrap();
    for (id, cwd) in [
        ("root", r"C:\code\app"),
        ("child", r"C:\code\app\src"),
        ("forward", "C:/code/app/docs"),
        ("sibling", r"C:\code\application"),
    ] {
        db.execute(
            "INSERT INTO sessions(session_id,host_id,native_id,user,agent,cwd)
             VALUES (?1,'pc',?1,'me','claude',?2)",
            [id, cwd],
        )
        .unwrap();
    }
    let under = |folder: &str| -> Vec<String> {
        let mut ids: Vec<String> = store
            .sessions_under("pc", &[folder], 10)
            .unwrap()
            .into_iter()
            .map(|session| session.native_id)
            .collect();
        ids.sort();
        ids
    };
    // Git names the folder with `/`; the agents wrote `\` or `/`.
    assert_eq!(under("C:/code/app"), ["child", "forward", "root"]);
    assert_eq!(under(r"C:\code\app\"), ["child", "forward", "root"]);
    assert_eq!(under("C:/code/app/src"), ["child"]);
}

#[test]
fn continuation_keeps_recent_messages_after_a_long_tool_run() {
    let (_home, store) = indexed();
    let session = &store.sessions_named(&host().id, "0b5c7d1e").unwrap()[0].id;
    let db = &store.connection;
    db.execute("DELETE FROM events WHERE session_id = ?1", [session])
        .unwrap();
    let limit = crate::MAX_LIMIT as i64;
    let insert = |seq: i64, kind: &str| {
        db.execute(
            "INSERT INTO events(session_id, seq, kind, text) VALUES (?1, ?2, ?3, 'message')",
            rusqlite::params![session, seq, kind],
        )
        .unwrap();
    };
    for seq in 0..limit {
        insert(seq, "user");
        insert(limit + seq + 1, "tool_result");
    }
    let (messages, omitted) = store.recent_messages(session).unwrap();
    assert!(!omitted);
    assert_eq!(messages.len(), crate::MAX_LIMIT);
    insert(limit, "agent");
    let (messages, omitted) = store.recent_messages(session).unwrap();
    assert!(omitted);
    assert_eq!(messages.len(), crate::MAX_LIMIT);
    assert_eq!(messages[0].seq, 1);
    assert_eq!(messages.last().unwrap().seq, limit);
    assert_eq!(messages.last().unwrap().kind, EventKind::Agent);
    assert!(store.recent_messages("elsewhere").unwrap().0.is_empty());
}
