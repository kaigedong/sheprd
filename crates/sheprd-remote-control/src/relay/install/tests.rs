#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn relays() -> (tempfile::TempDir, Relays) {
    let dir = tempfile::tempdir().unwrap();
    let relays = Relays::load(dir.path(), Vec::new()).unwrap();
    (dir, relays)
}

#[test]
fn a_files_link_is_its_own_and_lasts_across_restarts() {
    let (dir, relays) = relays();
    let one = relays.install_secret("a-Sheprd.ipa");
    assert_eq!(one, relays.install_secret("a-Sheprd.ipa"));
    assert_ne!(one, relays.install_secret("b-Sheprd.ipa"));
    let again = Relays::load(dir.path(), Vec::new()).unwrap();
    assert_eq!(one, again.install_secret("a-Sheprd.ipa"));
    // Another computer's links to the same file differ.
    let (_other_dir, other) = self::relays();
    assert_ne!(one, other.install_secret("a-Sheprd.ipa"));
}

#[test]
fn an_open_link_names_its_dial_key_until_more_close_it() {
    let (_dir, relays) = relays();
    assert!(relays.install_keys().is_empty());
    let changed = relays.changed.subscribe();
    let (route, secret) = relays.open_install("a-Sheprd.ipa");
    assert_eq!(route, relays.keys.route());
    assert!(changed.has_changed().unwrap());
    let key = sheprd_relay::client::public(&sheprd_relay::route::install_dial_key(&secret));
    assert_eq!(relays.install_keys(), vec![key]);
    assert_eq!(relays.install_file(&key).as_deref(), Some("a-Sheprd.ipa"));
    // Asking again keeps one link.
    relays.open_install("a-Sheprd.ipa");
    assert_eq!(relays.install_keys().len(), 1);
    for n in 0..MAX_OPEN {
        relays.open_install(&format!("{n}-Other.ipa"));
    }
    assert_eq!(relays.install_keys().len(), MAX_OPEN);
    assert_eq!(relays.install_file(&key), None);
    assert!(!relays.install_keys().contains(&key));
}

#[test]
fn links_are_given_on_the_nearest_relay_that_serves_them() {
    let (_dir, relays) = relays();
    let app = App {
        bundle: "so.pen.app".into(),
        version: "1.0".into(),
        title: "App".into(),
        platform: Platform::Ios,
    };
    assert!(matches!(
        relays.install_link("a-App.ipa", &app, 4, Duration::ZERO),
        Err(Refusal::NoRelay)
    ));
    // A link no relay could serve does not stay open.
    assert!(relays.install_keys().is_empty());
    let far = Endpoint::parse("https://far.example").unwrap();
    let near = Endpoint::parse("https://near.example/relay").unwrap();
    let plain = Endpoint::parse("https://plain.example").unwrap();
    relays.set_install_links(&far, Some(true));
    relays.set_install_links(&near, Some(true));
    relays.set_install_links(&plain, Some(false));
    relays.set_rtt(&far, Some(Duration::from_millis(80)));
    relays.set_rtt(&near, Some(Duration::from_millis(20)));
    relays.set_rtt(&plain, Some(Duration::from_millis(1)));
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let link = relays
        .install_link("a-App.ipa", &app, 4, Duration::ZERO)
        .unwrap();
    // The deadline is the one the relay keeps: an hour from opening.
    let expires = link.expires.unwrap();
    assert!((before + WINDOW.as_secs()..=before + WINDOW.as_secs() + 5).contains(&expires));
    let secret = URL_SAFE_NO_PAD.encode(relays.install_secret("a-App.ipa"));
    let route = relays.keys.route();
    assert_eq!(
        link.page,
        format!("https://near.example/relay/install/{route}/{secret}?b=so.pen.app&v=1.0&t=App")
    );
    let manifest = format!(
        "https://near.example/relay/install/{route}/{secret}/manifest.plist?b=so.pen.app&v=1.0&t=App"
    );
    assert_eq!(
        link.install,
        sheprd_relay::install::itms_services(&manifest)
    );
    relays.set_install_links(&near, None);
    assert!(
        relays
            .install_link("a-App.ipa", &app, 4, Duration::ZERO)
            .unwrap()
            .page
            .starts_with("https://far.example/install/")
    );
}

#[tokio::test]
async fn a_fetch_gets_the_files_length_and_bytes_or_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Sheprd.ipa");
    std::fs::write(&source, b"PK an app").unwrap();
    let url = crate::app::shared_files::publish(dir.path(), &source).unwrap();
    let key = crate::app::shared_files::link_key(&url).unwrap().to_owned();
    let (mut ours, theirs) = tokio::io::duplex(1024);
    send(dir.path(), &key, theirs).await.unwrap();
    let mut got = Vec::new();
    ours.read_to_end(&mut got).await.unwrap();
    assert_eq!(&got[..8], &9u64.to_be_bytes());
    assert_eq!(&got[8..], b"PK an app");

    let (mut ours, theirs) = tokio::io::duplex(1024);
    let gone = "00000000-0000-0000-0000-000000000000-Gone.ipa";
    send(dir.path(), gone, theirs).await.unwrap();
    let mut got = Vec::new();
    ours.read_to_end(&mut got).await.unwrap();
    assert_eq!(got, 0u64.to_be_bytes());
}

#[test]
fn a_link_whose_key_would_not_fit_on_the_relay_is_refused() {
    let (_dir, relays) = relays();
    let app = App {
        bundle: "so.pen.app".into(),
        version: "1.0".into(),
        title: "App".into(),
        platform: Platform::Ios,
    };
    let relay = Endpoint::parse("https://relay.example").unwrap();
    relays.set_install_links(&relay, Some(true));
    // Devices fill every slot: no link at all.
    assert!(matches!(
        relays.install_link("a-App.ipa", &app, 0, Duration::ZERO),
        Err(Refusal::Full)
    ));
    assert!(relays.install_keys().is_empty());
    // Room for one: opening another closes the older one so the new link's
    // key still fits on the relay.
    assert!(
        relays
            .install_link("a-App.ipa", &app, 1, Duration::ZERO)
            .is_ok()
    );
    assert!(
        relays
            .install_link("a-App.ipa", &app, 1, Duration::ZERO)
            .is_ok()
    );
    assert!(
        relays
            .install_link("b-App.ipa", &app, 1, Duration::ZERO)
            .is_ok()
    );
    let b_key = sheprd_relay::client::public(&sheprd_relay::route::install_dial_key(
        &relays.install_secret("b-App.ipa"),
    ));
    assert_eq!(relays.install_keys(), vec![b_key]);
    assert_eq!(relays.install_file(&b_key).as_deref(), Some("b-App.ipa"));
}

#[test]
fn a_name_is_an_app_only_by_its_ascii_suffix() {
    assert!(is_ipa("x-Sheprd.ipa") && is_ipa("x-Sheprd.IPA") && is_ipa("aé.ipa"));
    assert!(!is_ipa(".ipa") && !is_ipa("x.mp4"));
    assert!(is_apk("x-Sheprd.apk") && is_apk("x-Sheprd.APK") && is_apk("aé.apk"));
    assert!(!is_apk(".apk") && !is_apk("x.ipa"));
    assert_eq!(package_platform("x-Sheprd.ipa"), Some(Platform::Ios));
    assert_eq!(package_platform("x-Sheprd.apk"), Some(Platform::Android));
    assert_eq!(package_platform("x-Sheprd.zip"), None);
    // A multibyte character where the suffix would start does not panic.
    assert!(!is_ipa("aéabc") && !is_ipa("éé"));
    assert!(!is_apk("aéabc") && !is_apk("éé"));
}

#[test]
fn android_install_link_points_at_app_apk_and_marks_platform() {
    let (_dir, relays) = relays();
    let app = App {
        bundle: "org.sheprd.remote".into(),
        version: "20261206.1".into(),
        title: "Sheprd".into(),
        platform: Platform::Android,
    };
    let relay = Endpoint::parse("https://relay.example").unwrap();
    relays.set_install_links(&relay, Some(true));
    let link = relays
        .install_link("a-Sheprd.apk", &app, 4, Duration::ZERO)
        .unwrap();
    let secret = URL_SAFE_NO_PAD.encode(relays.install_secret("a-Sheprd.apk"));
    let route = relays.keys.route();
    assert_eq!(
        link.page,
        format!(
            "https://relay.example/install/{route}/{secret}?b=org.sheprd.remote&v=20261206.1&t=Sheprd&p=android"
        )
    );
    assert_eq!(
        link.install,
        format!("https://relay.example/install/{route}/{secret}/app.apk")
    );
}

#[test]
fn opening_a_second_link_waits_for_its_dial_key_on_the_relay() {
    let (_dir, relays) = relays();
    let app = App {
        bundle: "org.sheprd.remote".into(),
        version: "20261206.1".into(),
        title: "Sheprd".into(),
        platform: Platform::Android,
    };
    let relay = Endpoint::parse("https://relay.example").unwrap();
    let (_, first_secret) = relays.open_install("first-Sheprd.ipa");
    let first_key =
        sheprd_relay::client::public(&sheprd_relay::route::install_dial_key(&first_secret));
    // The relay has acknowledged only the first link's dial key so far.
    relays.set_install_keys(&relay, vec![first_key]);
    assert!(matches!(
        relays.install_link("second-Sheprd.apk", &app, 4, Duration::ZERO),
        Err(Refusal::NoRelay)
    ));
    // Once the relay acknowledges the second link's key too, install_link succeeds.
    let second_key = sheprd_relay::client::public(&sheprd_relay::route::install_dial_key(
        &relays.install_secret("second-Sheprd.apk"),
    ));
    relays.set_install_keys(&relay, vec![first_key, second_key]);
    assert!(
        relays
            .install_link("second-Sheprd.apk", &app, 4, Duration::ZERO)
            .is_ok()
    );
}
