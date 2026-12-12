use crate::shortcut_hint::{
    MAX_HINT_TITLE_CHARS, MAX_SHORTCUT_HINTS, ShortcutHint, bounded, shortcut_id,
};
use crate::{Device, Origin, Via};

fn hint(id: &str, title: &str) -> ShortcutHint {
    ShortcutHint {
        id: id.into(),
        title: title.into(),
    }
}

#[test]
fn a_suggestion_names_a_shortcut_by_its_id() {
    assert_eq!(
        shortcut_id("shortcut:3F2A1B7C-0000-4000-8000-000000000001"),
        Some("3F2A1B7C-0000-4000-8000-000000000001")
    );
    assert_eq!(shortcut_id("shortcut: ship_it.v2 "), Some("ship_it.v2"));
    for step in [
        "Commit and open a PR",
        "shortcut:",
        "shortcut:two words",
        "shortcut:<b>",
        "Shortcut:ship",
        "run shortcut:ship",
    ] {
        assert_eq!(shortcut_id(step), None, "{step:?}");
    }
    assert_eq!(shortcut_id(&format!("shortcut:{}", "a".repeat(65))), None);
}

#[test]
fn hints_are_bounded_one_line_and_unique() {
    let mut hints = vec![
        hint("a", "  Ship\nit\u{7}  "),
        hint("a", "again"),
        hint("bad id", "dropped"),
        hint("b", ""),
        hint("c", &"x".repeat(200)),
    ];
    hints.extend((0..20).map(|n| hint(&format!("n{n}"), "more")));
    let kept = bounded(hints);
    assert_eq!(kept.len(), MAX_SHORTCUT_HINTS);
    assert_eq!(kept[0], hint("a", "Ship it"));
    assert_eq!(kept[1], hint("b", "b"));
    assert_eq!(kept[2].title.chars().count(), MAX_HINT_TITLE_CHARS);
    assert_eq!(kept[3].id, "n0");
}

#[test]
fn an_origin_carries_hints_only_when_it_has_some() {
    let plain = Origin::new(Device::PhoneApp, Via::Relay);
    let json = serde_json::to_string(&plain).unwrap();
    assert!(!json.contains("shortcuts"), "{json}");
    let with: Origin = serde_json::from_str(
        r#"{"device":"phone_app","via":"relay","suggests":true,"shortcuts":[{"id":"a","title":"Ship it"}]}"#,
    )
    .unwrap();
    assert_eq!(with.shortcuts, vec![hint("a", "Ship it")]);
}
