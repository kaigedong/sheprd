use crate::action_button::{ActionButton, MAX_LABEL_CHARS, button_line, expiry_suffix};

#[test]
fn a_button_line_holds_its_label_and_link() {
    assert_eq!(
        button_line("::button[Install with OTA](https://x.test/ota?a=1)"),
        Some(ActionButton {
            label: "Install with OTA",
            url: "https://x.test/ota?a=1",
            expires: None,
        })
    );
    assert_eq!(
        button_line("   ::button[ Open ]( sheprd://chat/p1 )  "),
        Some(ActionButton {
            label: "Open",
            url: "sheprd://chat/p1",
            expires: None,
        })
    );
}

#[test]
fn anything_else_is_not_one() {
    let long = format!(
        "::button[{}](https://x.test)",
        "a".repeat(MAX_LABEL_CHARS + 1)
    );
    for line in [
        "::button",
        "::button[]()",
        "::button[Open]()",
        "::button[](https://x.test)",
        "::button[Open](https://x.test) and more",
        "::button[Open](https://x.test/a b)",
        "::button[Op]en](https://x.test)",
        "    ::button[Open](https://x.test)",
        "\t::button[Open](https://x.test)",
        "Tap ::button[Open](https://x.test)",
        long.as_str(),
    ] {
        assert_eq!(button_line(line), None, "{line:?}");
    }
}

#[test]
fn a_reader_without_buttons_shows_a_link() {
    let button = button_line("::button[Open](https://x.test)").unwrap();
    assert_eq!(button.markdown(), "[Open](https://x.test)");
}

#[test]
fn an_expiring_button_names_when_its_link_stops() {
    let button =
        button_line("::button[Install](https://x.test/ota){expires=2026-12-11T18:42:05Z}").unwrap();
    assert_eq!(button.url, "https://x.test/ota");
    assert_eq!(button.expires, Some(1_797_014_525));
    assert!(!button.expired(1_797_014_524));
    assert!(button.expired(1_797_014_525));
    assert_eq!(button.markdown(), "[Install](https://x.test/ota)");
    let plain = button_line("::button[Open](https://x.test)").unwrap();
    assert!(!plain.expired(u64::MAX));
}

#[test]
fn its_suffix_round_trips() {
    for stamp in [0, 951_782_400, 1_797_014_525, 4_102_444_799] {
        let line = format!("::button[Open](https://x.test){}", expiry_suffix(stamp));
        assert_eq!(button_line(&line).unwrap().expires, Some(stamp), "{line}");
    }
    assert_eq!(expiry_suffix(951_782_400), "{expires=2000-02-29T00:00:00Z}");
}

#[test]
fn a_malformed_expiry_is_not_a_button() {
    for line in [
        "::button[Open](https://x.test){expires=2026-12-11T18:42:05}",
        "::button[Open](https://x.test){expires=2026-12-11 18:42:05Z}",
        "::button[Open](https://x.test){expires=2026-02-30T00:00:00Z}",
        "::button[Open](https://x.test){expires=2026-13-01T00:00:00Z}",
        "::button[Open](https://x.test){expires=1969-12-31T23:59:59Z}",
        "::button[Open](https://x.test){expires=+026-12-11T18:42:05Z}",
        "::button[Open](https://x.test){until=2026-12-11T18:42:05Z}",
        "::button[Open](https://x.test) {expires=2026-12-11T18:42:05Z}",
    ] {
        assert_eq!(button_line(line), None, "{line:?}");
    }
}
