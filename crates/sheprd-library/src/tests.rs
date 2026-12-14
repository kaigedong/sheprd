use crate::{
    Author, Content, Error, Filter, Host, Kind, Library, New, Source,
    capture::Chat,
    extract::{Found, of_agent},
    import, sync,
};
use std::path::Path;

mod copies;
mod messages;
mod replication;
mod threads;
mod video_cards;

fn host(name: &str) -> Host {
    Host {
        id: format!("{name}-id"),
        label: name.to_owned(),
    }
}

fn open(dir: &Path) -> Library {
    Library::open(&dir.join("library").join("library.sqlite3")).unwrap()
}

fn new(kind: Kind, at: i64, content: Content) -> New {
    New {
        kind,
        author: Author::Agent,
        at,
        title: None,
        detail: None,
        url: None,
        name: None,
        mime: None,
        content,
        source: Source {
            agent: "claude".into(),
            chat: "Settings button ideas".into(),
            entry: 4,
            pane: Some("p_1".into()),
            repository: Some("sheprd".into()),
            session: "thread-1".into(),
        },
    }
}

fn link(url: &str, session: &str, at: i64) -> New {
    let mut new = new(Kind::Link, at, Content::Address);
    new.url = Some(url.into());
    new.source.session = session.into();
    new
}

fn png(side: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(side, side)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

fn labels(library: &Library, filter: &Filter) -> Vec<String> {
    library
        .list(filter, 50)
        .unwrap()
        .iter()
        .map(|item| item.label().to_owned())
        .collect()
}

#[test]
fn items_list_newest_first_and_narrow_by_kind_host_and_words() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    let mut picture = new(Kind::Media, 10, Content::Bytes(png(900)));
    picture.title = Some("Variant A · glass pill".into());
    picture.detail = Some("Matches the viewer's buttons".into());
    let id = library.record(&host("m4max"), picture).unwrap();
    library
        .record(
            &host("m4max"),
            link("https://m3.material.io/", "thread-2", 20),
        )
        .unwrap();
    let mut mockup = new(Kind::Mockup, 30, Content::Bytes(b"<h1>100%</h1>".to_vec()));
    mockup.title = Some("100% wide".into());
    library.record(&host("studio"), mockup).unwrap();

    let all = labels(&library, &Filter::default());
    assert_eq!(
        all,
        [
            "100% wide",
            "https://m3.material.io/",
            "Variant A · glass pill"
        ]
    );
    let words = |query: &str| {
        labels(
            &library,
            &Filter {
                query: query.into(),
                ..Filter::default()
            },
        )
    };
    assert_eq!(words("GLASS buttons"), ["Variant A · glass pill"]);
    // A wildcard in a search is only itself.
    assert_eq!(words("100%"), ["100% wide"]);
    assert!(words("_00").is_empty());
    let on_studio = Filter {
        host: Some("studio-id".into()),
        ..Filter::default()
    };
    assert_eq!(labels(&library, &on_studio), ["100% wide"]);
    let counts = library
        .counts(&Filter {
            kind: Some(Kind::Link),
            ..Filter::default()
        })
        .unwrap();
    assert_eq!((counts.media, counts.mockup, counts.link), (1, 1, 1));
    assert_eq!(counts.total(), 3);
    assert_eq!(library.hosts().unwrap(), [host("m4max"), host("studio")]);
    assert_eq!(library.repositories().unwrap(), ["sheprd"]);

    let item = library.get(id).unwrap().unwrap();
    assert!(item.has_thumb && item.kept);
    let thumb = library.thumb(id).unwrap().unwrap();
    assert!(thumb.starts_with(&[0xff, 0xd8]) && thumb.len() <= crate::MAX_THUMB);
}

#[test]
fn pages_follow_the_last_item_even_at_the_same_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    for number in 0..5 {
        library
            .record(
                &host("a"),
                link(&format!("https://example.com/{number}"), "t", 7),
            )
            .unwrap();
    }
    let mut seen = Vec::new();
    let mut filter = Filter::default();
    loop {
        let page = library.list(&filter, 2).unwrap();
        let Some(last) = page.last() else { break };
        filter.before = Some((last.at, last.id));
        seen.extend(page.into_iter().map(|item| item.id));
    }
    let total = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!((total, seen.len()), (5, 5));
}

#[test]
fn a_link_sent_in_several_chats_is_one_row_with_a_count() {
    let dir = tempfile::tempdir().unwrap();
    let mut library = open(dir.path());
    let url = "https://github.com/sheprd-labs/sheprd/pull/2170";
    library.record(&host("a"), link(url, "one", 10)).unwrap();
    library.record(&host("a"), link(url, "two", 30)).unwrap();
    // Sent again in the same chat: the same item, moved to its newest time.
    library.record(&host("a"), link(url, "one", 40)).unwrap();
    // An older replay of it changes nothing.
    library.record(&host("a"), link(url, "one", 5)).unwrap();
    let items = library.list(&Filter::default(), 10).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!((items[0].shared, items[0].at), (2, 40));
    assert_eq!(items[0].source.session, "one");
    assert_eq!(library.counts(&Filter::default()).unwrap().link, 1);
    let one = Filter {
        session: Some("two".into()),
        ..Filter::default()
    };
    assert_eq!(library.list(&one, 10).unwrap()[0].shared, 1);
}

#[test]
fn a_newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library").join("library.sqlite3");
    assert!(Library::open_read_only(&path).unwrap().is_none());
    drop(Library::open(&path).unwrap());
    assert!(Library::open_read_only(&path).unwrap().is_some());
    rusqlite::Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    assert!(matches!(
        Library::open(&path),
        Err(Error::NewerSchema { found: 99, .. })
    ));
}
