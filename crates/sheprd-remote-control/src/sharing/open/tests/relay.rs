//! `share-open` against a real relay on loopback and a real share service:
//! the host listens over QUIC, the guest reads over WebSockets and HTTP.
use super::*;
use crate::{
    control::sharing::{ShareCard, ShareHistory, ShareMode},
    sharing::{
        ShareId,
        service::{Policy, Service, Support},
        worker::Snapshot,
    },
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sheprd_chat_protocol::{Cursor, EndpointId, SessionInfo};
use sheprd_relay::client;
use std::{net::SocketAddr, sync::Arc};
use tokio::{net::TcpListener, sync::watch};

struct TestRelay {
    /// What links name: the relay as guests on the web reach it.
    public: Endpoint,
    /// The same relay over plain HTTP, which tests reach it by.
    net: Endpoint,
    quic: SocketAddr,
    pin: [u8; 32],
}

impl TestRelay {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (endpoint, info) =
            sheprd_relay::bind_quic("127.0.0.1:0".parse().unwrap(), None, None).unwrap();
        let quic = endpoint.local_addr().unwrap();
        let pin = URL_SAFE_NO_PAD
            .decode(&info.pin)
            .unwrap()
            .try_into()
            .unwrap();
        let options = sheprd_relay::Options {
            public_host: Some(address.to_string()),
            share_viewer: true,
            max_static_share_duration: Some(Some(Duration::from_secs(1800))),
            ..Default::default()
        };
        let (router, hub) = sheprd_relay::app(&options, Some(info)).unwrap();
        tokio::spawn(sheprd_relay::quic::run(endpoint, hub));
        tokio::spawn(async move {
            axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });
        Self {
            public: Endpoint::parse(&format!("https://{address}")).unwrap(),
            net: Endpoint::parse(&format!("http://{address}")).unwrap(),
            quic,
            pin,
        }
    }

    /// Opens `link` as `share-open` does, on a thread of its own as the
    /// command has no runtime around it.
    async fn open(&self, link: &str) -> Result<Opened, Error> {
        let link = Link::parse(link)?;
        let net = self.net.clone();
        let thread = std::thread::spawn(move || fetch(&link, &net, Instant::now() + DEADLINE));
        tokio::task::spawn_blocking(move || thread.join().unwrap())
            .await
            .unwrap()
    }
}

fn history(count: u64) -> Transcript {
    Transcript {
        agent: "Codex".into(),
        // A live share follows one session.
        session: Some(SessionInfo {
            restored_entries: Default::default(),
            can_steer: false,
            id: "session-share-open".into(),
            cwd: None,
            title: None,
            continued: None,
        }),
        entries: (0..count)
            .map(|n| Entry {
                id: EntryId(10 + n),
                kind: EntryKind::Agent {
                    text: format!("History message {n}"),
                },
            })
            .collect(),
        ..Transcript::default()
    }
}

fn texts(transcript: &Transcript) -> Vec<String> {
    transcript
        .entries
        .iter()
        .map(|entry| match &entry.kind {
            EntryKind::Agent { text } => text.clone(),
            other => panic!("unexpected entry {other:?}"),
        })
        .collect()
}

async fn live_share(
    service: &Service,
    relay: &TestRelay,
    transcript: &Transcript,
    invitations: bool,
) -> (
    crate::control::sharing::ShareCreated,
    watch::Sender<Option<Snapshot>>,
) {
    let (tx, feed) = watch::channel(Some(Snapshot {
        endpoint: EndpointId::random(),
        cursor: Cursor::new_epoch(),
        transcript: Arc::new(transcript.clone()),
    }));
    let created = service
        .create_on(
            "w1:p1",
            feed,
            tokio::spawn(std::future::pending()),
            &relay.public,
            client::connect(relay.quic, relay.pin).await.unwrap(),
            Support {
                invitations,
                cards: false,
                static_max_secs: None,
            },
            &[],
            Policy {
                mode: ShareMode::Live,
                history: ShareHistory::All,
                include_tools: false,
                card: ShareCard::None,
            },
            None,
            Duration::from_secs(600),
        )
        .await
        .unwrap();
    (created, tx)
}

async fn service() -> (tempfile::TempDir, Service) {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("sharing");
    let service = tokio::task::spawn_blocking(move || Service::open(&store))
        .await
        .unwrap()
        .unwrap();
    (dir, service)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_share_opens_with_every_older_page_then_ends() {
    let relay = TestRelay::start().await;
    let (_dir, service) = service().await;
    // More than one view holds, so older entries arrive in pages.
    let transcript = history(700);
    let (created, _feed) = live_share(&service, &relay, &transcript, true).await;
    let link = created.link.expose().to_owned();
    assert!(
        link.starts_with(&format!("{}/share/", relay.public)),
        "a short link"
    );

    let opened = relay.open(&link).await.unwrap();
    assert_eq!(opened.mode(), Mode::Live);
    assert_eq!(texts(opened.transcript()), texts(&transcript));
    assert!(!opened.transcript().truncated);
    let json = serde_json::to_value(&opened).unwrap();
    assert_eq!(json["version"], 1);
    assert_eq!(json["mode"], "live");
    assert_eq!(json["relay"], format!("{}/", relay.public));
    assert_eq!(json["transcript"]["agent"], "Codex");

    service
        .revoke(None, ShareId(created.share.share), None)
        .await
        .unwrap();
    // The relay forgets the invitation once the host's route is gone.
    let deadline = Instant::now() + Duration::from_secs(10);
    let error = loop {
        match relay.open(&link).await {
            Err(Error::Gone) => break Error::Gone,
            other if Instant::now() >= deadline => panic!("still open: {other:?}"),
            _ => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    };
    assert_eq!(error.exit_code(), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn long_link_opens_and_is_offline_once_revoked() {
    let relay = TestRelay::start().await;
    let (_dir, service) = service().await;
    let transcript = history(3);
    let (created, _feed) = live_share(&service, &relay, &transcript, false).await;
    let link = created.link.expose().to_owned();

    let opened = relay.open(&link).await.unwrap();
    assert_eq!(texts(opened.transcript()), texts(&transcript));

    service
        .revoke(None, ShareId(created.share.share), None)
        .await
        .unwrap();
    // A long link holds its own invitation: only the dial can fail, as the
    // browser's does.
    let error = relay.open(&link).await.unwrap_err();
    assert_eq!(error.exit_code(), 5, "{error:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn static_snapshot_opens_and_a_missing_one_is_gone() {
    let relay = TestRelay::start().await;
    let (_dir, service) = service().await;
    let mut transcript = history(5);
    transcript.session = None;
    let created = service
        .create_static_on(
            "w1:p1",
            &transcript,
            &relay.public,
            client::connect(relay.quic, relay.pin).await.unwrap(),
            Support {
                invitations: true,
                cards: false,
                static_max_secs: Some(1800),
            },
            &[],
            false,
            ShareCard::None,
            None,
            Duration::from_secs(600),
        )
        .await
        .unwrap();
    let link = created.link.expose().to_owned();

    let opened = relay.open(&link).await.unwrap();
    assert_eq!(opened.mode(), Mode::Static);
    assert_eq!(texts(opened.transcript()), texts(&transcript));
    assert!(opened.transcript().read_only);

    let missing = format!(
        "{}/share/#s.{}",
        relay.public,
        URL_SAFE_NO_PAD.encode([5; 32])
    );
    assert!(matches!(relay.open(&missing).await, Err(Error::Gone)));
}
