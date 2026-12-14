use super::{terminal::authorized, *};
use sheprd_library::{Author, Content, Host, Kind, Library, Listing, New, Purged, Source};

fn record(state: &Shared, title: &str, at: i64, kind: Kind, content: &[u8]) -> uuid::Uuid {
    let new = New {
        kind,
        author: Author::Agent,
        at,
        title: Some(title.into()),
        detail: None,
        url: None,
        name: None,
        mime: Some("text/html".into()),
        content: Content::Bytes(content.to_vec()),
        source: Source::default(),
    };
    let host = Host {
        id: "h".into(),
        label: "studio".into(),
    };
    Library::open(state.library.as_deref().unwrap())
        .unwrap()
        .record(&host, new)
        .unwrap()
}

async fn listing(state: &Shared, token: &str, query: &str) -> Listing {
    let request = authorized(get(&format!("/api/v2/library?{query}")), token);
    let (status, _, body) = send(state, request).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn the_library_needs_a_paired_phone() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let id = record(&state, "Private", 1, Kind::Mockup, b"<p>");
    for request in [
        get("/api/v2/library"),
        post("/api/v2/library/video", json!({})),
        get(&format!("/api/v2/library/{id}/thumb")),
        get(&format!("/api/v2/library/{id}/file")),
        post("/api/v2/library/purge", json!({"before": 2})),
    ] {
        assert_eq!(send(&state, request).await.0, StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn phones_page_search_download_and_purge() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let (_, token) = signed_in(&state, 1);
    // No chat has sent anything yet.
    assert_eq!(listing(&state, &token, "").await, Listing::default());

    let old = record(&state, "Settings ideas", 10, Kind::Mockup, b"<h1>old</h1>");
    record(&state, "Usage heatmap", 20, Kind::Mockup, b"<h1>new</h1>");
    let page = listing(&state, &token, "limit=1").await;
    assert!(page.more && page.counts.mockup == 2 && page.hosts.len() == 1);
    assert_eq!(page.here.as_ref().unwrap().label, "studio");
    let last = &page.items[0];
    assert_eq!(last.label(), "Usage heatmap");
    let next = format!("limit=1&before={}&before_id={}", last.at, last.id);
    let page = listing(&state, &token, &next).await;
    assert_eq!((page.items[0].id, page.more), (old, false));
    let found = listing(&state, &token, "q=settings&kind=mockup").await;
    assert_eq!(found.items.len(), 1);
    let (status, ..) = send(
        &state,
        authorized(get("/api/v2/library?kind=secret"), &token),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let file = format!("/api/v2/library/{old}/file");
    let (status, headers, body) = send(&state, authorized(get(&file), &token)).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "<h1>old</h1>"));
    // An agent's page never runs as this server's own.
    assert_eq!(headers[header::CONTENT_TYPE], "application/octet-stream");
    assert_eq!(headers[header::CONTENT_DISPOSITION], "attachment");
    let thumb = get(&format!("/api/v2/library/{old}/thumb"));
    let (status, ..) = send(&state, authorized(thumb, &token)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let purge = |dry_run| {
        post(
            "/api/v2/library/purge",
            json!({"before": 15, "dry_run": dry_run}),
        )
    };
    for dry_run in [true, false] {
        let (status, _, body) = send(&state, authorized(purge(dry_run), &token)).await;
        assert_eq!(status, StatusCode::OK);
        let purged: Purged = serde_json::from_str(&body).unwrap();
        assert_eq!((purged.files, purged.bytes), (1, 12));
    }
    let (status, ..) = send(&state, authorized(get(&file), &token)).await;
    assert_eq!(status, StatusCode::GONE);
    assert_eq!(listing(&state, &token, "").await.items.len(), 2);
}
