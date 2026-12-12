use super::*;
use axum::{body::Body, extract::connect_info::MockConnectInfo, http::Request};
use http_body_util::BodyExt;
use tower::ServiceExt;

#[tokio::test]
async fn crawler_only_receives_a_static_landing_page_on_a_websocket_relay() {
    let quic = crate::endpoint::QuicInfo {
        pin: crate::endpoint::encode_pin(&[0; 32]),
        port: 8443,
    };
    for (enabled, public, udp) in [
        (false, true, true),
        (true, false, true),
        (true, true, false),
        (true, true, true),
    ] {
        let capable = enabled && public && udp;
        let options = Options {
            share_viewer: enabled,
            public_host: public.then(|| "relay.example".into()),
            ..Options::default()
        };
        let (app, hub) = app(&options, udp.then(|| quic.clone())).unwrap();
        let app = app.layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 443))));
        let response = app
            .clone()
            .oneshot(Request::get("/v1/info").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let info: crate::endpoint::Info = serde_json::from_slice(&body).unwrap();
        assert_eq!(info.share_viewer, capable);
        for path in [
            "",
            "viewer.js",
            "rich.js",
            "worker.js",
            "guest.js",
            "guest_bg.wasm",
            "viewer.css",
        ] {
            let request = Request::get(format!("/share/{path}"))
                .header("user-agent", "LinkPreview")
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            if !capable {
                assert_eq!(response.status(), 404);
                continue;
            }
            assert_eq!(response.status(), 200);
            let headers = response.headers();
            assert_eq!(headers["cache-control"], "no-store");
            assert_eq!(headers["referrer-policy"], "no-referrer");
            assert_eq!(headers["x-frame-options"], "DENY");
            let policy = headers["content-security-policy"].to_str().unwrap();
            assert!(policy.contains("frame-ancestors 'none'"));
            assert!(!policy.contains("'unsafe-inline'") && !policy.contains("'unsafe-eval'"));
            if path.is_empty() {
                let body = response.into_body().collect().await.unwrap().to_bytes();
                assert_eq!(&body[..], include_bytes!("../../viewer/assets/index.html"));
            }
        }
        let bare = app
            .clone()
            .oneshot(Request::get("/share").body(Body::empty()).unwrap())
            .await
            .unwrap();
        if !capable {
            assert_eq!(bare.status(), 404);
        } else {
            assert_eq!(bare.status(), 307);
            assert_eq!(bare.headers()["location"], "share/");
            assert_eq!(bare.headers()["cache-control"], "no-store");
            assert_eq!(bare.headers()["referrer-policy"], "no-referrer");
            assert_eq!(bare.headers()["x-robots-tag"], "noindex, nofollow");
        }
        assert_eq!(hub.metrics.read(crate::metrics::Gauge::Listeners), 0);
    }
}

#[tokio::test]
async fn invitations_are_served_while_their_listener_listens_and_within_budget() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use std::time::Duration;
    let quic = crate::endpoint::QuicInfo {
        pin: crate::endpoint::encode_pin(&[0; 32]),
        port: 8443,
    };
    let get = |app: axum::Router, path: String, site: &'static str| async move {
        let request = Request::get(path)
            .header("sec-fetch-site", site)
            .body(Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, headers, body)
    };
    let path = |id: &[u8; 16]| format!("/v1/invitation/{}", URL_SAFE_NO_PAD.encode(id));

    // Without the browser guest there is nothing to fetch invitations for.
    let (plain, hub) = app(&Options::default(), Some(quic.clone())).unwrap();
    let plain = plain.layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 443))));
    let (_, _, body) = get(plain.clone(), "/v1/info".into(), "none").await;
    let info: crate::endpoint::Info = serde_json::from_slice(&body).unwrap();
    assert!(!info.invitations);
    let listener = hub
        .register(RouteId::from_bytes([1; 32]), "127.0.0.2".parse().unwrap())
        .unwrap();
    assert!(listener.add_invitation([5; 16], vec![1; 32], Duration::from_secs(60)));
    assert_eq!(get(plain, path(&[5; 16]), "same-origin").await.0, 404);

    let options = Options {
        share_viewer: true,
        public_host: Some("relay.example".into()),
        ..Options::default()
    };
    let (viewer, hub) = app(&options, Some(quic)).unwrap();
    let app = viewer.layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 443))));
    let (_, _, body) = get(app.clone(), "/v1/info".into(), "none").await;
    let info: crate::endpoint::Info = serde_json::from_slice(&body).unwrap();
    assert!(info.invitations);
    let address = "127.0.0.2".parse().unwrap();
    let listener = hub.register(RouteId::from_bytes([1; 32]), address).unwrap();
    let other = hub.register(RouteId::from_bytes([2; 32]), address).unwrap();
    assert!(listener.add_invitation([5; 16], b"sealed".to_vec(), Duration::from_secs(60)));
    // Another listener cannot take or replace it.
    assert!(!other.add_invitation([5; 16], b"forged".to_vec(), Duration::from_secs(60)));

    let (status, headers, body) = get(app.clone(), path(&[5; 16]), "same-origin").await;
    assert_eq!(status, 200);
    assert_eq!(&body[..], b"sealed");
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert_eq!(get(app.clone(), path(&[5; 16]), "cross-site").await.0, 403);
    assert_eq!(get(app.clone(), path(&[6; 16]), "same-origin").await.0, 404);
    let bad = "/v1/invitation/not-an-id".to_owned();
    assert_eq!(get(app.clone(), bad, "same-origin").await.0, 404);

    for n in 1..crate::hub::invitations::MAX_PER_LISTENER {
        let id = [u8::try_from(100 + n).unwrap(); 16];
        assert!(listener.add_invitation(id, vec![1; 8], Duration::from_secs(60)));
    }
    assert!(!listener.add_invitation([99; 16], vec![1; 8], Duration::from_secs(60)));
    // Its own id again is a refresh, not another.
    assert!(listener.add_invitation([5; 16], b"sealed".to_vec(), Duration::from_secs(60)));

    // A replaced or departed listener's invitations go with it.
    drop(listener);
    assert_eq!(get(app.clone(), path(&[5; 16]), "same-origin").await.0, 404);
    assert!(other.add_invitation([5; 16], b"now mine".to_vec(), Duration::from_secs(60)));
    let replacement = hub.register(RouteId::from_bytes([2; 32]), address).unwrap();
    assert_eq!(get(app.clone(), path(&[5; 16]), "same-origin").await.0, 404);
    assert!(replacement.add_invitation([7; 16], vec![1; 8], Duration::from_millis(1)));
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert_eq!(get(app, path(&[7; 16]), "same-origin").await.0, 404);
}

#[tokio::test]
async fn a_card_link_names_its_card_to_link_previewers_while_it_is_held() {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use std::time::Duration;
    let quic = crate::endpoint::QuicInfo {
        pin: crate::endpoint::encode_pin(&[0; 32]),
        port: 8443,
    };
    let options = Options {
        share_viewer: true,
        public_host: Some("relay.example/prefix".into()),
        ..Options::default()
    };
    let (viewer, hub) = app(&options, Some(quic)).unwrap();
    let app = viewer.layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 443))));
    let get = |path: String| {
        let app = app.clone();
        async move {
            // Link previewers fetch from their own servers, cross-site.
            let request = Request::get(path)
                .header("sec-fetch-site", "cross-site")
                .header("user-agent", "Twitterbot/1.0")
                .body(Body::empty())
                .unwrap();
            let response = app.oneshot(request).await.unwrap();
            let status = response.status();
            let headers = response.headers().clone();
            let body = response.into_body().collect().await.unwrap().to_bytes();
            (status, headers, body)
        }
    };
    let (_, _, body) = get("/v1/info".into()).await;
    let info: crate::endpoint::Info = serde_json::from_slice(&body).unwrap();
    assert!(info.cards);

    let id = [4; 16];
    let encoded = URL_SAFE_NO_PAD.encode(id);
    let listener = hub
        .register(RouteId::from_bytes([1; 32]), "127.0.0.2".parse().unwrap())
        .unwrap();
    assert!(listener.add_card(id, b"\x89PNG card".to_vec(), Duration::from_secs(60)));

    let (status, headers, body) = get(format!("/share/{encoded}")).await;
    assert_eq!(status, 200);
    assert!(
        headers["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("frame-ancestors 'none'")
    );
    let page = String::from_utf8(body.to_vec()).unwrap();
    let image = format!("https://relay.example/prefix/v1/card/{encoded}");
    assert!(page.contains(r#"content="summary_large_image""#));
    assert!(page.contains(&format!(r#"<meta property="og:image" content="{image}">"#)));
    assert!(page.contains(&format!(
        r#"<meta property="og:image:secure_url" content="{image}">"#
    )));
    assert!(page.contains(r#"<meta property="og:image:type" content="image/png">"#));
    assert!(page.contains(r#"<meta property="og:image:alt""#));
    assert!(page.contains(r#"<meta name="twitter:image:alt""#));
    assert!(!page.contains("og:url"));
    assert!(page.contains(r#"<script src="viewer.js"></script>"#));

    let head = app
        .clone()
        .oneshot(
            Request::head(format!("/v1/card/{encoded}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(head.status(), 200);
    assert_eq!(head.headers()["content-type"], "image/png");

    let (status, headers, body) = get(format!("/v1/card/{encoded}")).await;
    assert_eq!(status, 200);
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(&body[..], b"\x89PNG card");

    // Unknown, malformed, or gone: the plain page, and no card.
    for path in [
        format!("/share/{}", URL_SAFE_NO_PAD.encode([5; 16])),
        "/share/x".into(),
    ] {
        let (status, _, body) = get(path).await;
        assert_eq!(status, 200);
        assert_eq!(&body[..], include_bytes!("../../viewer/assets/index.html"));
    }
    drop(listener);
    assert_eq!(get(format!("/v1/card/{encoded}")).await.0, 404);
    let (_, _, body) = get(format!("/share/{encoded}")).await;
    assert!(!String::from_utf8_lossy(&body).contains("og:image"));
}
