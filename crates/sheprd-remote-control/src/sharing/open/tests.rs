use super::{history::History, *};
use sheprd_chat_protocol::{Entry, EntryId, EntryKind, sharing::admission::MAX_LINK_BYTES};
use sheprd_share_viewer::guest::Page;

mod relay;

fn agent(id: u64) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent {
            text: format!("message {id}"),
        },
    }
}

fn ids(entries: &[Entry]) -> Vec<u64> {
    entries.iter().map(|entry| entry.id.0).collect()
}

fn view(range: std::ops::Range<u64>) -> Transcript {
    Transcript {
        entries: range.map(agent).collect(),
        truncated: true,
        ..Transcript::default()
    }
}

#[test]
fn links_name_an_https_relay_the_viewer_path_and_a_fragment() {
    for (text, landing) in [
        (
            "https://relay.example/share/#c2VjcmV0",
            "https://relay.example/share/",
        ),
        // A short link with its preview card's id.
        (
            "https://relay.example/share/Q2FyZC1pZF8x#c2VjcmV0",
            "https://relay.example/share/",
        ),
        (
            "  https://relay.example:8443/relay/share/#s.c2VjcmV0\n",
            "https://relay.example:8443/relay/share/",
        ),
    ] {
        let link = Link::parse(text).unwrap();
        assert_eq!(link.landing, landing);
        assert_eq!(format!("{}/share/", link.base), landing);
        assert!(link.relay.is_secure());
        assert!(!format!("{link:?}").contains("c2VjcmV0"));
    }
    let oversized = format!(
        "https://relay.example/share/#{}",
        "a".repeat(MAX_LINK_BYTES)
    );
    for text in [
        "",
        "http://relay.example/share/#c2VjcmV0",
        "wss://relay.example/share/#c2VjcmV0",
        "https://relay.example/viewer/#c2VjcmV0",
        "https://relay.example/share#c2VjcmV0",
        "https://relay.example/share/",
        "https://relay.example/share/#",
        "https://relay.example/share/#two words",
        "https://relay.example/share/card?x=1#c2VjcmV0",
        "https://user@relay.example/share/#c2VjcmV0",
        "https://Relay.Example/share/#c2VjcmV0",
        "relay.example/share/#c2VjcmV0",
        &oversized,
    ] {
        let error = Link::parse(text).unwrap_err();
        assert_eq!(error.exit_code(), 2, "{text}: {error:?}");
    }
}

#[test]
fn links_are_read_bounded_from_stdin() {
    let link = read_link("https://relay.example/share/#abc\n".as_bytes()).unwrap();
    assert_eq!(link.trim(), "https://relay.example/share/#abc");
    let endless = std::io::repeat(b'a');
    assert!(matches!(read_link(endless), Err(Error::Link)));
    assert!(matches!(read_link(&[0xff, 0xfe][..]), Err(Error::Link)));
}

#[test]
fn a_fragment_that_is_not_an_invitation_is_invalid() {
    let link = Link::parse("https://relay.example/share/#bm90LWpzb24").unwrap();
    let net = Endpoint::parse("http://127.0.0.1:9").unwrap();
    let error = fetch(&link, &net, Instant::now() + DEADLINE).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error:?}");
    assert_eq!(error.exit_code(), 2);
}

#[test]
fn exit_codes_follow_the_contract() {
    use sheprd_relay::{client_ws, wire::Status};
    let viewer = sheprd_share_viewer::Error::Invalid;
    for (error, code) in [
        (Error::Link, 2),
        (Error::Invalid(sheprd_share_viewer::Error::Invalid), 2),
        (Error::Gone, 3),
        (Error::Expired, 4),
        (Error::Status(502), 5),
        (Error::Timeout, 5),
        (Error::Closed, 5),
        (Error::Relay(client_ws::Error::Refused(Status::Offline)), 5),
        (Error::Relay(client_ws::Error::Malformed), 1),
        (Error::Version, 6),
        (Error::Protocol(viewer), 1),
        (Error::Limit, 1),
    ] {
        assert_eq!(error.exit_code(), code, "{error:?}");
    }
    assert!(matches!(
        Error::opening(sheprd_share_viewer::Error::Version),
        Error::Version
    ));
    assert!(matches!(
        Error::session(sheprd_share_viewer::Error::Closed),
        Error::Closed
    ));
}

#[test]
fn pages_go_before_the_view_oldest_first_until_none_remain() {
    let epoch = uuid::Uuid::new_v4();
    let mut history = History::new(MAX_ENTRIES, MAX_TRANSCRIPT_BYTES);
    history.shown(epoch, &view(20..30));
    history.page(
        epoch,
        Page {
            entries: (10..20).map(agent).collect(),
            more: true,
        },
    );
    assert!(history.wants_more());
    // Entries not below the oldest held are not the page's.
    history.page(
        epoch,
        Page {
            entries: [1, 2, 15].into_iter().map(agent).collect(),
            more: false,
        },
    );
    assert!(!history.wants_more());
    let merged = history.finish(view(20..30));
    let mut expected = vec![1, 2];
    expected.extend(10..30);
    assert_eq!(ids(&merged.entries), expected);
    assert!(!merged.truncated, "every older entry arrived");
}

#[test]
fn entries_that_slide_out_of_the_view_stay_before_it() {
    let epoch = uuid::Uuid::new_v4();
    let mut history = History::new(MAX_ENTRIES, MAX_TRANSCRIPT_BYTES);
    history.shown(epoch, &view(10..20));
    history.shown(epoch, &view(15..25));
    let merged = history.finish(view(15..25));
    assert_eq!(ids(&merged.entries), (10..25).collect::<Vec<_>>());
    assert!(merged.truncated, "the host was never asked for more");
}

#[test]
fn a_new_epoch_drops_what_was_gathered() {
    let mut history = History::new(MAX_ENTRIES, MAX_TRANSCRIPT_BYTES);
    let first = uuid::Uuid::new_v4();
    history.shown(first, &view(20..30));
    history.page(
        first,
        Page {
            entries: (10..20).map(agent).collect(),
            more: false,
        },
    );
    let second = uuid::Uuid::new_v4();
    history.shown(second, &view(5..8));
    assert!(history.wants_more());
    // A page of the old numbering is ignored.
    history.page(
        first,
        Page {
            entries: (1..3).map(agent).collect(),
            more: false,
        },
    );
    assert_eq!(ids(&history.finish(view(5..8)).entries), vec![5, 6, 7]);
}

#[test]
fn caps_keep_the_newest_older_entries_and_stay_truncated() {
    let epoch = uuid::Uuid::new_v4();
    let mut history = History::new(15, MAX_TRANSCRIPT_BYTES);
    history.shown(epoch, &view(20..30));
    history.page(
        epoch,
        Page {
            entries: (10..20).map(agent).collect(),
            more: true,
        },
    );
    assert!(!history.wants_more());
    let merged = history.finish(view(20..30));
    assert_eq!(ids(&merged.entries), (15..30).collect::<Vec<_>>());
    assert!(merged.truncated);

    // The byte cap: room for the view and about three more entries.
    let size = serde_json::to_vec(&view(20..30)).unwrap().len();
    let entry = serde_json::to_vec(&agent(19)).unwrap().len() + 1;
    let mut history = History::new(MAX_ENTRIES, size + 3 * entry);
    history.shown(epoch, &view(20..30));
    history.page(
        epoch,
        Page {
            entries: (10..20).map(agent).collect(),
            more: false,
        },
    );
    let merged = history.finish(view(20..30));
    assert_eq!(ids(&merged.entries), (17..30).collect::<Vec<_>>());
    assert!(merged.truncated);
}

#[test]
fn a_share_at_the_limit_still_opens_with_its_newest_messages() {
    // The longest relay a link names, and older pages past the budget.
    let path = "r".repeat(MAX_LINK_BYTES - 64);
    let link = Link::parse(&format!("https://relay.example/{path}/share/#c2VjcmV0")).unwrap();
    let big = |id: u64| Entry {
        id: EntryId(id),
        kind: EntryKind::Agent {
            text: "x".repeat(1024),
        },
    };
    let live = Transcript {
        entries: (4990..5000).map(big).collect(),
        truncated: true,
        ..Transcript::default()
    };
    let epoch = uuid::Uuid::new_v4();
    let mut history = History::new(MAX_ENTRIES, TRANSCRIPT_ROOM);
    history.shown(epoch, &live);
    history.page(
        epoch,
        Page {
            entries: (0..4990).map(big).collect(),
            more: false,
        },
    );
    let merged = history.finish(live);
    assert!(merged.truncated);
    assert_eq!(merged.entries.last().map(|entry| entry.id.0), Some(4999));
    let opened = Opened::new(&link, Mode::Live, merged).unwrap();
    let json = serde_json::to_vec(&opened).unwrap();
    assert!(
        json.len() > MAX_TRANSCRIPT_BYTES - MAX_LINK_BYTES - 4096,
        "{}",
        json.len()
    );
}
