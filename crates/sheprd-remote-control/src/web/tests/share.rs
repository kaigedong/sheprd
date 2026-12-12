//! `/api/v2/chat/{pane}/share` and `/api/v2/shares/{share}/stop`: a phone
//! shares a chat read-only through the same host service as the desktop.

use super::*;
use serde_json::{Value, json};

fn authorized(mut request: HttpRequest<Body>, token: &str) -> HttpRequest<Body> {
    request.headers_mut().insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    request
        .headers_mut()
        .insert(header::ORIGIN, HeaderValue::from_static(ORIGIN));
    request
}

/// A state whose daemon can share, with a private sharing store.
fn sharing_state(dir: &std::path::Path) -> Shared {
    let mut state = state(dir);
    let service = crate::sharing::service::Service::open(&dir.join("sharing")).unwrap();
    Arc::get_mut(&mut state).unwrap().sharing = Some(Arc::new(service));
    state
}

fn choice() -> Value {
    json!({"history": "from_now", "include_tools": false, "card": "none", "lifetime_secs": 3600})
}

#[tokio::test]
async fn sharing_needs_a_session() {
    let dir = tempfile::tempdir().unwrap();
    let state = sharing_state(dir.path());
    let request = post("/api/v2/chat/p1/share", choice());
    assert_eq!(send(&state, request).await.0, StatusCode::UNAUTHORIZED);
    let request = get("/api/v2/chat/p1/share");
    assert_eq!(send(&state, request).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_computer_that_cannot_share_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let (_, token) = signed_in(&state, 1);
    let request = authorized(get("/api/v2/chat/p1/share"), &token);
    let (status, _, body) = send(&state, request).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body.contains("not available"), "{body}");
}

#[tokio::test]
async fn a_chat_with_no_relay_and_no_shares_opens_empty() {
    let dir = tempfile::tempdir().unwrap();
    let state = sharing_state(dir.path());
    let (_, token) = signed_in(&state, 1);
    let request = authorized(get("/api/v2/chat/p1/share"), &token);
    let (status, _, body) = send(&state, request).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"relay": null, "relays": [], "active": []})
    );
}

#[tokio::test]
async fn the_phone_can_check_another_trusted_relays_snapshot_limit() {
    use sheprd_relay::Endpoint;

    let dir = tempfile::tempdir().unwrap();
    let mut state = sharing_state(dir.path());
    let local = Endpoint::parse("http://127.0.0.1:9").unwrap();
    let live = Endpoint::parse("https://live.example").unwrap();
    let snapshots = Endpoint::parse("https://relay.example:8443/team").unwrap();
    let relays = crate::relay::Relays::load(
        dir.path(),
        vec![local.into(), live.clone().into(), snapshots.clone().into()],
    )
    .unwrap();
    relays.set_static_max(&live, None);
    relays.set_static_max(&snapshots, Some(900));
    assert_eq!(
        relays.share_relay(Some(&snapshots.to_string())),
        Some(snapshots.clone())
    );
    assert!(relays.share_relay(Some("https://other.example")).is_none());
    Arc::get_mut(&mut state).unwrap().relay = Some(Arc::new(relays));
    let (_, token) = signed_in(&state, 1);

    for (query, selected, limit) in [
        ("", Some(live.to_string()), None),
        (
            "?relay=https%3A%2F%2Frelay.example%3A8443%2Fteam",
            Some(snapshots.to_string()),
            Some(900),
        ),
        ("?relay=https://other.example", None, None),
        ("?relay=http://127.0.0.1:9", None, None),
    ] {
        let path = format!("/api/v2/chat/p1/share{query}");
        let (status, _, body) = send(&state, authorized(get(&path), &token)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let overview: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            overview["relays"],
            json!([live.to_string(), snapshots.to_string()])
        );
        assert_eq!(overview["relay"], json!(selected));
        assert_eq!(overview["static_share_max_secs"], json!(limit));
    }
}

#[tokio::test]
async fn an_unknown_chat_or_share_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let state = sharing_state(dir.path());
    let (_, token) = signed_in(&state, 1);
    for path in ["/api/v2/chat/p1/share/preview", "/api/v2/chat/p1/share"] {
        let request = authorized(post(path, choice()), &token);
        assert_eq!(
            send(&state, request).await.0,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    let stop = format!("/api/v2/shares/{}/stop", uuid::Uuid::new_v4());
    let request = authorized(post(&stop, json!({})), &token);
    assert_eq!(send(&state, request).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_choice_without_a_lifetime_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let state = sharing_state(dir.path());
    let (_, token) = signed_in(&state, 1);
    let request = authorized(
        post("/api/v2/chat/p1/share", json!({"history": "all"})),
        &token,
    );
    assert!(send(&state, request).await.0.is_client_error());
    assert!(state.sharing.as_ref().unwrap().list().is_empty());
}
