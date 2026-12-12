use super::*;
use sheprd_chat_protocol::{
    EntryKind,
    sharing::admission::{GrantId, ShareId},
};

const LANDING: &str = "https://relay.example/share/";

fn snapshot(version: u32) -> StaticSnapshot {
    StaticSnapshot {
        version,
        relay: "https://relay.example".into(),
        created_ms: 1,
        expires_ms: 2,
        transcript: Box::new(Transcript {
            agent: "Codex".into(),
            read_only: true,
            entries: vec![Entry {
                id: EntryId(1),
                kind: EntryKind::Agent {
                    text: "Frozen answer".into(),
                },
            }],
            ..Transcript::default()
        }),
    }
}

fn sealed_static(snapshot: &StaticSnapshot) -> (String, Vec<u8>) {
    let secret = sealed::secret().unwrap();
    let bytes = sealed::seal(&secret, &serde_json::to_vec(snapshot).unwrap()).unwrap();
    (
        format!("{STATIC_FRAGMENT_PREFIX}{}", B64.encode(secret)),
        bytes,
    )
}

fn envelope(version: u32, relay: &str) -> Envelope {
    Envelope {
        version,
        relay: relay.into(),
        share: ShareId(uuid::Uuid::from_u128(1)),
        grant: GrantId(uuid::Uuid::from_u128(2)),
        expires_ms: 99,
        route: RouteId::from_bytes([1; 32]).to_string(),
        identity: B64.encode(Keys::generate().unwrap().identity().to_bytes()),
        bootstrap: B64.encode([7; 32]),
        capability: B64.encode([9; 32]),
    }
}

fn long_fragment(envelope: &Envelope) -> String {
    admission::split_fragment(&B64.encode(serde_json::to_vec(envelope).unwrap()))
}

#[test]
fn ids_tell_static_snapshots_from_short_links() {
    let secret = B64.encode([3; 32]);
    let fixed = B64.encode(sealed::id(&[3; 32]));
    assert_eq!(invitation_id(&secret), Some(fixed.clone()));
    assert_eq!(static_id(&secret), None);
    let fragment = format!("{STATIC_FRAGMENT_PREFIX}{secret}");
    assert_eq!(static_id(&fragment), Some(fixed));
    assert_eq!(invitation_id(&fragment), None);
    assert_eq!(invitation_id("not-a-secret"), None);
}

#[test]
fn static_snapshot_opens_only_on_its_relay_with_its_secret() {
    let (fragment, bytes) = sealed_static(&snapshot(VERSION));
    let opened = open_static(LANDING, &fragment, &bytes).unwrap();
    assert_eq!(opened, snapshot(VERSION));

    for landing in [
        "http://relay.example/share/",
        "https://relay.example/viewer/",
        "https://other.example/share/",
    ] {
        assert!(
            open_static(landing, &fragment, &bytes).is_err(),
            "{landing}"
        );
    }
    let (other, _) = sealed_static(&snapshot(VERSION));
    assert!(matches!(
        open_static(LANDING, &other, &bytes),
        Err(Error::Tunnel(_))
    ));
    assert!(matches!(
        open_static(LANDING, &fragment, &[]),
        Err(Error::Invalid)
    ));
    let (newer, bytes) = sealed_static(&snapshot(VERSION + 1));
    assert!(matches!(
        open_static(LANDING, &newer, &bytes),
        Err(Error::Version)
    ));
}

#[test]
fn guest_takes_a_long_link_for_its_own_relay() {
    let fragment = long_fragment(&envelope(VERSION, "https://relay.example"));
    let guest = Guest::new(LANDING, &fragment, None).unwrap();
    assert_eq!(guest.expiry(), 99);
    assert_eq!(guest.relay().to_string(), "https://relay.example");
    assert_eq!(guest.route(), &RouteId::from_bytes([1; 32]));
    assert!(guest.cursor().is_none());

    let other = long_fragment(&envelope(VERSION, "https://other.example"));
    assert!(matches!(
        Guest::new(LANDING, &other, None),
        Err(Error::Invalid)
    ));
    let newer = long_fragment(&envelope(VERSION + 1, "https://relay.example"));
    assert!(matches!(
        Guest::new(LANDING, &newer, None),
        Err(Error::Version)
    ));
    // A short link needs the invitation the relay holds for it.
    assert!(matches!(
        Guest::new(LANDING, &B64.encode([3; 32]), None),
        Err(Error::Invalid)
    ));
}

#[test]
fn admission_replies_say_whether_the_host_pages() {
    assert!(!admitted(br#"{"type":"registered","version":0}"#, true).unwrap());
    assert!(admitted(br#"{"type":"ready","version":0,"pages":true}"#, false).unwrap());
    assert!(!admitted(br#"{"type":"ready","version":0}"#, false).unwrap());
    assert!(matches!(
        admitted(br#"{"type":"ready","version":0}"#, true),
        Err(Error::Invalid)
    ));
    assert!(matches!(
        admitted(br#"{"type":"ready","version":1}"#, false),
        Err(Error::Version)
    ));
    assert!(admitted(&[b' '; MAX_ADMISSION_BYTES + 1], false).is_err());
}
