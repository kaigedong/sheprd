#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn the_latest_branch_handoff_beats_repo_notes_and_other_branches_are_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private/memory.sqlite3");
    assert!(handoff(&path, Some("topic")).is_none());
    assert!(!path.exists());
    let mut db = Memory::open(&path).unwrap();
    for (at, branch, text) in [
        (1, Some("topic"), "Old plan"),
        (2, Some("topic"), "Updated plan"),
        (3, None, "Shared plan"),
        (4, Some("other"), "Unrelated plan"),
    ] {
        db.add(
            &sheprd_memory::New {
                branch,
                text,
                kind: Kind::Handoff,
                ..Default::default()
            },
            at,
        )
        .unwrap();
    }
    assert_eq!(handoff(&path, Some("topic")).unwrap().1, "Updated plan");
    assert_eq!(handoff(&path, Some("new")).unwrap().1, "Shared plan");
    assert_eq!(handoff(&path, None).unwrap().1, "Shared plan");
}

#[test]
fn a_shared_read_starts_once_and_never_evicts_work_in_flight() {
    let mut cache = HashMap::<PathBuf, Read<Vec<Resumable>>>::new();
    let repo = Path::new("repo");
    assert!(begin(&mut cache, repo));
    assert!(!begin(&mut cache, repo));
    for index in 0..32 {
        begin(&mut cache, Path::new(&index.to_string()));
    }
    assert!(!begin(&mut cache, Path::new("extra")));
    cache.get_mut(repo).unwrap().updated = Some(Instant::now());
    assert!(!begin(&mut cache, repo));
    assert!(begin(&mut cache, Path::new("extra")));
    assert!(!cache.contains_key(repo));
}
