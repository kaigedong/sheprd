use super::*;
use crate::config::preferences::Preference;
use crate::herdr_settings::TabBarPosition;
use crate::settings_window::inputs::NumberField;
use std::sync::{Arc, Mutex};

fn recording(view: &mut SettingsWindow) -> Arc<Mutex<Vec<Preference>>> {
    let edits = Arc::new(Mutex::new(Vec::new()));
    let captured = edits.clone();
    view.controls.preference_io = Some(controls::preferences::PreferenceIo::recording(
        move |edit| captured.lock().unwrap().push(edit),
    ));
    edits
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
}

fn show(view: &Entity<SettingsWindow>, section: Section, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.section = section;
        cx.notify();
    });
    draw(cx);
}

#[gpui::test]
fn transcription_providers_ask_for_an_address_only_when_compatible(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(1000.)));
    show(&view, Section::Voice, cx);
    assert!(cx.debug_bounds("voice-transcription-key").is_none());
    // OpenAI, then OpenAI-compatible.
    for (selector, address) in [
        ("voice-transcriber-0", false),
        ("voice-transcriber-6", true),
    ] {
        let point = cx
            .debug_bounds("voice-transcription-change")
            .unwrap()
            .center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        draw(cx);
        let point = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        draw(cx);
        assert!(cx.debug_bounds("voice-transcription-key").is_some());
        assert!(cx.debug_bounds("voice-transcription-model").is_some());
        assert_eq!(
            cx.debug_bounds("voice-transcription-address").is_some(),
            address
        );
        assert!(cx.debug_bounds("voice-transcription-save").is_some());
        let point = cx.debug_bounds("voice-sheet-close").unwrap().center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        draw(cx);
        assert!(cx.debug_bounds("voice-transcription-key").is_none());
    }
}

#[gpui::test]
fn voice_providers_show_their_account_controls(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(1000.)));
    show(&view, Section::Voice, cx);
    assert!(cx.debug_bounds("voice-preview").is_none());
    let point = cx.debug_bounds("voice-change").unwrap().center();
    cx.simulate_click(point, Default::default());
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("voice-option-0").is_none());
    // ElevenLabs, OpenAI, Gemini, Deepgram, OpenRouter, in `Provider::ALL`'s order.
    for (selector, sign_in, voices) in [
        ("voice-option-4", true, false),
        ("voice-option-0", false, true),
        ("voice-option-3", false, false),
        ("voice-option-2", false, false),
        ("voice-option-1", false, false),
    ] {
        let point = cx.debug_bounds("voice-change").unwrap().center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        draw(cx);
        let point = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        draw(cx);
        assert_eq!(cx.debug_bounds("voice-sign-in").is_some(), sign_in);
        assert_eq!(cx.debug_bounds("voice-refresh").is_some(), voices);
        assert!(cx.debug_bounds("voice-preview").is_some());
        let point = cx.debug_bounds("voice-sheet-close").unwrap().center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        draw(cx);
        assert!(cx.debug_bounds("voice-preview").is_none());
    }
}

#[gpui::test]
fn a_custom_speaking_voice_asks_for_its_address_and_model(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(1000.)));
    show(&view, Section::Voice, cx);
    // OpenAI, then a service at an address of the user's own, in
    // `Provider::ALL`'s order.
    for (selector, named) in [("voice-option-1", false), ("voice-option-5", true)] {
        let point = cx.debug_bounds("voice-change").unwrap().center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        draw(cx);
        let point = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        draw(cx);
        assert!(cx.debug_bounds("voice-key").is_some());
        assert_eq!(cx.debug_bounds("voice-address").is_some(), named);
        assert_eq!(cx.debug_bounds("voice-model").is_some(), named);
        // Discover queries a service at an address of the user's own, and only
        // for such a provider; it now sits above the Model field it fills.
        assert_eq!(cx.debug_bounds("voice-discover").is_some(), named);
        if named {
            // The Custom dialog makes Model and Voice editable comboboxes and
            // drops the separate voice picker button.
            let discover_y = cx.debug_bounds("voice-discover").unwrap().center().y;
            let model_y = cx.debug_bounds("voice-model-combo").unwrap().center().y;
            assert!(discover_y < model_y, "Discover should sit above Model");
            assert!(cx.debug_bounds("voice-combo").is_some());
            assert!(cx.debug_bounds("voice-choice").is_none());
        } else {
            // Other providers keep the plain model input and the voice picker.
            assert!(cx.debug_bounds("voice-model-combo").is_none());
            assert!(cx.debug_bounds("voice-combo").is_none());
            assert!(cx.debug_bounds("voice-choice").is_some());
        }
        let point = cx.debug_bounds("voice-sheet-close").unwrap().center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        draw(cx);
        assert!(cx.debug_bounds("voice-key").is_none());
    }
}

#[gpui::test]
fn behaviour_pages_route_every_row_to_its_preference(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let edits = view.update(cx, |view, _| recording(view));
    cx.simulate_resize(size(px(960.), px(2000.)));
    let delay = view.read_with(cx, |view, _| view.config.notifications.delay_seconds);
    for (section, selector, expected) in [
        (
            Section::Sound,
            "sound-enabled-toggle",
            Preference::SoundEnabled(false),
        ),
        (
            Section::Sound,
            "sound-orc-select",
            Preference::SoundTheme(crate::config::SoundTheme::Orc),
        ),
        (
            Section::StatusBar,
            "status-system-load-toggle",
            Preference::ShowSystemLoad(false),
        ),
        (
            Section::StatusBar,
            "status-network-quality-toggle",
            Preference::ShowNetworkQuality(true),
        ),
        (
            Section::General,
            "general-ports-toggle",
            Preference::ShowListeningPorts(false),
        ),
        #[cfg(target_os = "linux")]
        (
            Section::General,
            "general-xwayland-toggle",
            Preference::UseXwayland(true),
        ),
        (
            Section::General,
            "general-checkpoints-toggle",
            Preference::AgentCheckpoints(false),
        ),
        (
            Section::Tabs,
            "tabs-confirm-tab-toggle",
            Preference::ConfirmCloseTab(false),
        ),
        (
            Section::Tabs,
            "tabs-confirm-pane-toggle",
            Preference::ConfirmClosePane(false),
        ),
        (
            Section::Notifications,
            "notif-delay-control-plus",
            Preference::NotificationDelay(Some(delay + 1)),
        ),
    ] {
        show(&view, section, cx);
        let point = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector}"))
            .center();
        cx.simulate_click(point, Default::default());
        cx.run_until_parked();
        assert_eq!(edits.lock().unwrap().last(), Some(&expected), "{selector}");
    }
}

#[gpui::test]
fn override_dropdowns_offer_the_shared_value_first(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let edits = view.update(cx, |view, _| recording(view));
    cx.simulate_resize(size(px(960.), px(2000.)));
    show(&view, Section::Notifications, cx);
    let button = cx.debug_bounds("notif-position-control").unwrap().center();
    cx.simulate_click(button, Default::default());
    cx.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("notif-position-control-option-0").is_some(),
        "dropdown open"
    );
    let option = cx
        .debug_bounds("notif-position-control-option-0")
        .unwrap()
        .center();
    cx.simulate_click(option, Default::default());
    cx.run_until_parked();
    assert_eq!(
        edits.lock().unwrap().last(),
        Some(&Preference::NotificationPosition(None)),
        "first option follows Herdr"
    );
    show(&view, Section::Notifications, cx);
    let button = cx.debug_bounds("notif-position-control").unwrap().center();
    cx.simulate_click(button, Default::default());
    cx.run_until_parked();
    draw(cx);
    let option = cx
        .debug_bounds("notif-position-control-option-2")
        .unwrap()
        .center();
    cx.simulate_click(option, Default::default());
    cx.run_until_parked();
    assert_eq!(
        edits.lock().unwrap().last(),
        Some(&Preference::NotificationPosition(Some(
            sheprd_client::protocol::ToastHerdrPosition::TopRight
        )))
    );
}

#[gpui::test]
fn quiet_hours_are_picked_from_common_windows(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let edits = view.update(cx, |view, _| recording(view));
    cx.simulate_resize(size(px(960.), px(2000.)));
    show(&view, Section::Notifications, cx);
    let button = cx
        .debug_bounds("notif-quiet-hours-control")
        .unwrap()
        .center();
    cx.simulate_click(button, Default::default());
    cx.run_until_parked();
    draw(cx);
    let option = cx
        .debug_bounds("notif-quiet-hours-control-option-4")
        .unwrap()
        .center();
    cx.simulate_click(option, Default::default());
    cx.run_until_parked();
    assert_eq!(
        edits.lock().unwrap().last(),
        Some(&Preference::NotificationQuietHours(Some(
            crate::config::QuietHours::at_hours(22, 8)
        )))
    );
}

#[test]
fn quiet_hours_set_by_hand_stay_on_offer() {
    use super::super::pages::quiet_hours_choices;
    let common = quiet_hours_choices(None);
    assert_eq!(common[0], None, "off comes first");
    let custom = crate::config::QuietHours::parse("01:30-02:45");
    let choices = quiet_hours_choices(custom);
    assert_eq!(choices.len(), common.len() + 1);
    assert_eq!(choices.last(), Some(&custom));
    assert_eq!(quiet_hours_choices(common[1]).len(), common.len());
}

#[gpui::test]
fn a_failed_preference_write_reports_and_reloads(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    view.update(cx, |view, _| {
        view.controls.preference_io = Some(controls::preferences::PreferenceIo::failing());
    });
    cx.simulate_resize(size(px(960.), px(2000.)));
    show(&view, Section::Tabs, cx);
    let toggle = cx.debug_bounds("tabs-confirm-tab-toggle").unwrap().center();
    cx.simulate_click(toggle, Default::default());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.error.is_some());
        assert!(!view.busy());
    });
}

#[gpui::test]
fn dropdown_keys_move_pick_and_escape(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let edits = view.update(cx, |view, _| recording(view));
    cx.simulate_resize(size(px(960.), px(2000.)));
    cx.update(|window, _| window.activate_window());
    show(&view, Section::Notifications, cx);
    for (keys, expected) in [
        ("escape", None),
        (
            "down enter",
            Some(Preference::NotificationPosition(Some(
                sheprd_client::protocol::ToastHerdrPosition::TopLeft,
            ))),
        ),
    ] {
        let button = cx.debug_bounds("notif-position-control").unwrap().center();
        cx.simulate_click(button, Default::default());
        cx.run_until_parked();
        draw(cx);
        assert!(view.read_with(cx, |view, _| view.dropdown.is_some()));
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        view.read_with(cx, |view, _| assert!(view.dropdown.is_none(), "{keys}"));
        assert_eq!(edits.lock().unwrap().last(), expected.as_ref(), "{keys}");
        draw(cx);
    }
}

#[gpui::test]
fn the_delay_field_commits_valid_numbers_and_holds_invalid_ones(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let edits = view.update(cx, |view, _| recording(view));
    cx.simulate_resize(size(px(960.), px(2000.)));
    cx.update(|window, _| window.activate_window());
    show(&view, Section::Notifications, cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.begin_number_edit(NumberField::ToastDelay, 1., window, cx)
        })
    });
    // One frame: the field's, not a second one around the typed text.
    view.read_with(cx, |view, cx| {
        assert!(!view.number_edit.as_ref().unwrap().input.read(cx).framed());
    });
    cx.simulate_input("4000");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |view, _| {
        assert!(view.number_edit.as_ref().unwrap().invalid);
    });
    assert!(edits.lock().unwrap().is_empty());
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |view, _| assert!(view.number_edit.is_none()));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.begin_number_edit(NumberField::ToastDelay, 1., window, cx)
        })
    });
    cx.simulate_input("30");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        edits.lock().unwrap().last(),
        Some(&Preference::NotificationDelay(Some(30)))
    );
}

#[gpui::test]
fn shared_rows_say_why_they_are_disabled(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(3000.)));
    for (section, ids) in [
        (Section::General, &["general-copy-on-select-reason"][..]),
        (
            Section::Tabs,
            &[
                "tabs-position-reason",
                "tabs-hide-single-reason",
                "tabs-pane-history-reason",
            ],
        ),
        // Delivery is Sheprd's own setting, so only the sound waits.
        (Section::Notifications, &["notif-sound-reason"]),
    ] {
        show(&view, section, cx);
        for id in ids {
            assert!(cx.debug_bounds(id).is_some(), "{id}");
        }
    }
    assert!(cx.debug_bounds("notif-delivery-reason").is_none());
    view.update(cx, |view, _| {
        view.shared = Some(herdr_settings::Settings::parse_text("").unwrap());
    });
    show(&view, Section::Tabs, cx);
    let gate = view.read_with(cx, |view, _| view.shared_gate());
    if cfg!(unix) {
        // Loaded shared settings make the rows editable again.
        assert_eq!(gate, None);
        assert!(cx.debug_bounds("tabs-position-reason").is_none());
        assert!(cx.debug_bounds("tabs-pane-history-reason").is_none());
        assert!(cx.debug_bounds("tabs-pane-history-description").is_some());
    } else {
        // Elsewhere Herdr's file cannot be written, so loading it changes
        // nothing: the rows keep the platform's reason over their description.
        assert_eq!(gate, Some(crate::i18n::fl!("settings-shared-read-only")));
        assert!(cx.debug_bounds("tabs-position-reason").is_some());
        assert!(cx.debug_bounds("tabs-pane-history-reason").is_some());
        assert!(cx.debug_bounds("tabs-pane-history-description").is_none());
    }
}

#[gpui::test]
fn configuration_lists_files_and_reload(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(1400.)));
    show(&view, Section::Configuration, cx);
    for id in ["config-local", "config-shared", "config-reload"] {
        assert!(cx.debug_bounds(id).is_some(), "{id}");
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    for id in ["config-local-reveal", "config-local-open"] {
        assert!(cx.debug_bounds(id).is_some(), "{id}");
    }
    assert!(cx.debug_bounds("config-reload-button").is_some());
}

#[gpui::test]
fn shared_controls_hold_while_a_save_is_in_flight(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(2200.)));
    view.update(cx, |view, cx| {
        view.section = Section::Tabs;
        view.shared = Some(
            herdr_settings::Settings::parse_text(
                "[ui]\ncopy_on_select = false\ntab_bar_position = 'bottom'",
            )
            .unwrap(),
        );
        view.saving = true;
        cx.notify();
    });
    draw(cx);
    // The unselected segment is the Top one; the rows show the loaded values.
    for id in [
        "tabs-position-control-0",
        "tabs-hide-single-toggle",
        "tabs-pane-history-toggle",
    ] {
        let control = cx.debug_bounds(id).unwrap();
        cx.simulate_click(control.center(), Default::default());
        view.read_with(cx, |view, _| {
            assert!(view.save_completion.is_none(), "{id}");
            let shared = view.shared.as_ref().unwrap();
            assert!(!shared.copy_on_select);
            assert_eq!(shared.tab_bar_position, TabBarPosition::Bottom);
            assert!(!shared.hide_tab_bar_when_single_tab);
            assert!(!shared.pane_history);
        });
    }
    show(&view, Section::General, cx);
    let control = cx.debug_bounds("general-copy-on-select-toggle").unwrap();
    cx.simulate_click(control.center(), Default::default());
    view.read_with(cx, |view, _| {
        assert!(view.save_completion.is_none());
        assert!(!view.shared.as_ref().unwrap().copy_on_select);
    });
}
