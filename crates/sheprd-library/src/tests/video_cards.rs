use crate::{
    Content, Error, Filter, Kind, Library,
    tests::{host, new, open},
};
use std::{fs, path::Path};

fn clip(path: &Path, session: &str, entry: u64, at: i64) -> crate::New {
    let mut video = new(Kind::Media, at, Content::File(path.to_owned()));
    video.mime = Some("video/mp4".into());
    video.name = Some("clip.mp4".into());
    video.source.session = session.to_owned();
    video.source.entry = entry;
    video
}

#[test]
fn repeats_keep_every_reply_including_imports_with_equal_timestamps() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    let path = dir.path().join("clip.mp4");
    let alias = dir.path().join("same.mp4");
    fs::write(&path, b"clip").unwrap();
    fs::copy(&path, &alias).unwrap();
    let id = library
        .record(&host("mac"), clip(&path, "a", 1, 10))
        .unwrap();
    for (entry, at, file) in [(2, 20, &path), (3, 20, &path), (4, 30, &alias)] {
        assert_eq!(
            library
                .record(&host("mac"), clip(file, "a", entry, at))
                .unwrap(),
            id
        );
    }
    assert_eq!(library.list(&Filter::default(), 10).unwrap().len(), 1);
    let path = path.to_str().unwrap();
    for entry in 1..=3 {
        assert_eq!(library.chat_video("a", entry, path).unwrap().id, id);
    }
    assert_eq!(
        library
            .chat_video("a", 4, alias.to_str().unwrap())
            .unwrap()
            .id,
        id
    );
    assert!(matches!(
        library.chat_video("a", 4, path),
        Err(Error::NotFound)
    ));
}

#[test]
fn identical_entry_and_path_in_two_chats_never_cross() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    let path = dir.path().join("clip.mp4");
    fs::write(&path, b"first").unwrap();
    let first = library
        .record(&host("mac"), clip(&path, "a", 1, 10))
        .unwrap();
    fs::write(&path, b"second").unwrap();
    let second = library
        .record(&host("mac"), clip(&path, "b", 1, 20))
        .unwrap();
    fs::remove_file(&path).unwrap();
    let path = path.to_str().unwrap();
    assert_ne!(first, second);
    assert_eq!(library.chat_video("a", 1, path).unwrap().id, first);
    assert_eq!(library.chat_video("b", 1, path).unwrap().id, second);
    assert!(matches!(
        library.chat_video("c", 1, path),
        Err(Error::NotFound)
    ));
    assert!(matches!(
        library.chat_video("a", 2, path),
        Err(Error::NotFound)
    ));
}

#[test]
fn a_pre_index_card_survives_the_first_repeat_after_upgrade() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    let path = dir.path().join("clip.mp4");
    fs::write(&path, b"original").unwrap();
    let id = library
        .record(&host("mac"), clip(&path, "a", 1, 10))
        .unwrap();
    let db = dir.path().join("library/library.sqlite3");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("DROP TRIGGER video_cards_ad; DROP TABLE video_cards;")
        .unwrap();
    let read = |entry| {
        Library::open_read_only(&db)
            .unwrap()
            .unwrap()
            .chat_video("a", entry, path.to_str().unwrap())
            .unwrap()
            .id
    };
    assert_eq!(read(1), id);
    library
        .record(&host("mac"), clip(&path, "a", 2, 20))
        .unwrap();
    assert_eq!(read(1), id);
    assert_eq!(read(2), id);
}
