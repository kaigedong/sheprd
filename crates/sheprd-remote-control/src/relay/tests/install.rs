//! An install link end to end: a phone asks for a shared app's link, and
//! iOS, signed in nowhere, fetches the app through a relay that serves
//! links.

use super::*;
use crate::relay::install::{apk::tests::apk, ipa::tests::ipa};

#[tokio::test(flavor = "multi_thread")]
async fn a_shared_app_installs_through_a_relay_that_serves_links() {
    // The relay knows its public name, as a deployed one does.
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let http = tcp.local_addr().unwrap();
    let (endpoint, info) =
        sheprd_relay::bind_quic("127.0.0.1:0".parse().unwrap(), None, None).unwrap();
    let options = RelayOptions {
        metrics: None,
        install_links: true,
        public_host: Some(http.to_string()),
        ..RelayOptions::default()
    };
    let (router, hub) = sheprd_relay::app(&options, Some(info)).unwrap();
    tokio::spawn(sheprd_relay::quic::run(endpoint, hub));
    tokio::spawn(async move {
        axum::serve(
            tcp,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });

    let dir = tempfile::tempdir().unwrap();
    let mut shared = state(dir.path());
    let endpoint = Endpoint::parse(&format!("http://{http}")).unwrap();
    let relays = Arc::new(Relays::load(dir.path(), vec![endpoint.into()]).unwrap());
    Arc::get_mut(&mut shared).unwrap().relay = Some(Arc::clone(&relays));
    let (_device, token) = signed_in(&shared, 9);
    // No device gave relay keys, so the relay stands by: opening the link
    // is what makes this computer listen.
    let (_stop, stopped) = watch::channel(false);
    let (served, _client) = served(dir.path(), &shared);
    relays.start(served, stopped);
    assert!(relays.install_relay().is_none());

    let package = ipa(
        &[
            ("CFBundleIdentifier", "so.pen.herdr.remote"),
            ("CFBundleShortVersionString", "1.4"),
            ("CFBundleVersion", "42"),
            ("SheprdInstallVerification", "1"),
            ("CFBundleDisplayName", "Sheprd"),
        ],
        true,
    );
    let source = dir.path().join("Sheprd.ipa");
    std::fs::write(&source, &package).unwrap();
    let url = crate::app::shared_files::publish(dir.path(), &source).unwrap();
    let key = crate::app::shared_files::link_key(&url).unwrap().to_owned();

    // Only a signed-in device may open a link.
    let path = format!("/api/v2/files/{key}/install");
    let (status, _, _) = send(&shared, crate::web::tests::get(&path)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let mut request = crate::web::tests::get(&path);
    request.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    let (status, _, body) = send(&shared, request).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let link: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(link["title"], "Sheprd");
    assert_eq!(link["version"], "1.4");
    assert_eq!(link["ios"]["bundle"], "so.pen.herdr.remote");
    assert_eq!(link["ios"]["build"], "42");
    assert_eq!(link["ios"]["verification"], true);
    let page = link["page"].as_str().unwrap();
    assert!(
        page.starts_with(&format!("http://{http}/install/")),
        "{page}"
    );
    assert!(
        link["install"]
            .as_str()
            .unwrap()
            .starts_with("itms-services://?action=download-manifest&url=http%3A%2F%2F")
    );

    // iOS reads the manifest, then fetches the app it names, in the clear.
    let base = page.split('?').next().unwrap();
    let agent = ureq::Agent::new_with_defaults();
    let manifest = tokio::task::spawn_blocking({
        let url = page.replacen('?', "/manifest.plist?", 1);
        let agent = agent.clone();
        move || {
            agent
                .get(&url)
                .call()
                .unwrap()
                .body_mut()
                .read_to_string()
                .unwrap()
        }
    })
    .await
    .unwrap();
    assert!(manifest.contains("<string>so.pen.herdr.remote</string>"));
    let fetched = tokio::task::spawn_blocking({
        let url = format!("{base}/app.ipa");
        move || {
            agent
                .get(&url)
                .call()
                .unwrap()
                .body_mut()
                .with_config()
                .limit(16 * 1024 * 1024)
                .read_to_vec()
                .unwrap()
        }
    })
    .await
    .unwrap();
    assert_eq!(fetched, package);

    // Another file's link, never opened, reaches nothing.
    let closed = base.rsplit_once('/').unwrap().0.to_owned() + "/" + &"A".repeat(43) + "/app.ipa";
    let status = tokio::task::spawn_blocking(move || {
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .new_agent()
            .get(&closed)
            .call()
            .unwrap()
            .status()
    })
    .await
    .unwrap();
    assert_eq!(status, 404);

    // An Android APK opens an Android install link and streams app.apk through the same relay.
    let android_pkg = apk(
        "org.sheprd.remote.debug",
        Some("1.0.0-debug"),
        Some(179659900),
        Some("Sheprd"),
        true,
    );
    let apk_source = dir.path().join("Sheprd-android.apk");
    std::fs::write(&apk_source, &android_pkg).unwrap();
    let apk_url = crate::app::shared_files::publish(dir.path(), &apk_source).unwrap();
    let apk_key = crate::app::shared_files::link_key(&apk_url)
        .unwrap()
        .to_owned();

    let mut request = crate::web::tests::get(&format!("/api/v2/files/{apk_key}/install"));
    request.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    let (status, _, body) = send(&shared, request).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let apk_link: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(apk_link["title"], "Sheprd");
    assert_eq!(apk_link["version"], "1.0.0-debug");
    let apk_page = apk_link["page"].as_str().unwrap().to_owned();
    let apk_install = apk_link["install"].as_str().unwrap().to_owned();
    assert!(apk_page.contains("p=android"), "{apk_page}");
    assert!(apk_install.ends_with("/app.apk"), "{apk_install}");

    let agent = ureq::Agent::new_with_defaults();
    let html = tokio::task::spawn_blocking({
        let agent = agent.clone();
        move || {
            agent
                .get(&apk_page)
                .call()
                .unwrap()
                .body_mut()
                .read_to_string()
                .unwrap()
        }
    })
    .await
    .unwrap();
    assert!(html.contains("/app.apk"), "{html}");
    let fetched_apk = tokio::task::spawn_blocking(move || {
        agent
            .get(&apk_install)
            .call()
            .unwrap()
            .body_mut()
            .with_config()
            .limit(16 * 1024 * 1024)
            .read_to_vec()
            .unwrap()
    })
    .await
    .unwrap();
    assert_eq!(fetched_apk, android_pkg);
}
