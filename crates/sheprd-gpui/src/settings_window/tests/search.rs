//! Settings search: the catalog finds rows by title, description or page, and
//! the results page replaces the body until a result is picked.
use super::*;
use gpui::{px, size};

#[test]
fn catalog_search_matches_title_description_and_page() {
    for query in ["Warcraft", "duck", "arcade"] {
        assert!(
            catalog::search(query)
                .iter()
                .any(|&i| catalog::CATALOG[i].id == "sound-theme")
        );
    }
    let hits = catalog::search("indent");
    assert_eq!(hits.len(), 1);
    assert_eq!(catalog::CATALOG[hits[0]].id, "sidebar-indent");
    assert!(catalog::search("TOAST").iter().all(|i| {
        matches!(
            catalog::CATALOG[*i].section,
            Section::Notifications | Section::General | Section::Labs
        )
    }));
    assert!(
        catalog::search("tabs")
            .iter()
            .any(|i| catalog::CATALOG[*i].section == Section::Tabs),
        "page label matches"
    );
    assert!(catalog::search("").is_empty());
    assert!(catalog::search("   ").is_empty());
    assert!(catalog::search("zzzz").is_empty());
}

#[test]
fn every_feature_flag_has_a_catalog_entry_in_its_owning_section() {
    for &feature in crate::config::Feature::ALL {
        let expected = if feature.is_cloud() {
            #[cfg(feature = "cloud")]
            {
                Section::CloudDevices
            }
            #[cfg(not(feature = "cloud"))]
            {
                Section::Labs
            }
        } else {
            Section::Labs
        };
        assert!(
            catalog::CATALOG
                .iter()
                .any(|entry| entry.id == feature.setting_id() && entry.section == expected),
            "{} -> {expected:?}",
            feature.key()
        );
    }
}

#[test]
fn every_catalog_id_is_unique_and_belongs_to_its_section() {
    let mut seen = std::collections::HashSet::new();
    for entry in catalog::CATALOG {
        assert!(seen.insert(entry.id), "duplicate {}", entry.id);
        let ok = match entry.section {
            Section::Theme => entry.id.starts_with("theme-"),
            Section::Sidebar => entry.id.starts_with("sidebar-"),
            Section::Indicators => entry.id.starts_with("indicators-"),
            Section::Fonts => entry.id.starts_with("fonts-"),
            Section::General => entry.id.starts_with("general-"),
            Section::Tabs => entry.id.starts_with("tabs-"),
            Section::Chat => entry.id.starts_with("chat-"),
            Section::Notifications => entry.id.starts_with("notif-"),
            Section::Sound => entry.id.starts_with("sound-") || entry.id == "notif-volume",
            Section::Voice => entry.id.starts_with("voice-"),
            Section::TextShortcuts => entry.id.starts_with("text-shortcuts-"),
            Section::StatusBar => entry.id.starts_with("status-"),
            Section::Code => entry.id.starts_with("code-"),
            Section::Integrations => entry.id.starts_with("integrations-"),
            Section::Plugins => entry.id.starts_with("plugins-"),
            #[cfg(feature = "mcp")]
            Section::Mcp => entry.id.starts_with("mcp-"),
            Section::Providers => entry.id.starts_with("providers-"),
            #[cfg(feature = "cloud")]
            Section::CloudDevices => {
                entry.id.starts_with("cloud-") || entry.id.starts_with("general-feature-cloud_")
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Section::Machines => entry.id.starts_with("machine-"),
            Section::RemoteControl => entry.id.starts_with("remote-"),
            Section::ServerDeploy => entry.id.starts_with("server-deploy-"),
            Section::Fleet => entry.id.starts_with("fleet-"),
            Section::Labs => entry.id.starts_with("general-"),
            Section::Configuration => entry.id.starts_with("config-"),
        };
        assert!(ok, "{} in {:?}", entry.id, entry.section);
    }
}

#[gpui::test]
fn every_catalog_id_is_a_rendered_row(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(3000.)));
    for section in Section::ALL.iter().copied() {
        view.update(cx, |view, _| view.section = section);
        cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
        for entry in catalog::CATALOG.iter().filter(|e| e.section == section) {
            // A row the fixture's state does not render, such as the theme
            // side row outside following, has its own test.
            if !view.read_with(cx, |view, _| view.available(entry.availability)) {
                continue;
            }
            assert!(
                cx.debug_bounds(entry.id).is_some(),
                "{:?} page renders no {}",
                section,
                entry.id
            );
        }
    }
}

#[gpui::test]
fn typing_shows_results_and_clearing_returns_to_the_previous_page(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(900.)));
    view.update(cx, |view, cx| {
        view.section = Section::Fonts;
        view.set_search_query("host colour", cx);
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("settings-search-result-0").is_some());
    view.update(cx, |view, cx| view.set_search_query("zzzz", cx));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("settings-search-empty").is_some());
    view.update(cx, |view, cx| view.set_search_query("host colour", cx));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let first = cx
        .debug_bounds("settings-search-result-0")
        .unwrap()
        .center();
    cx.simulate_click(first, Default::default());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.section, Section::Sidebar);
        assert!(view.search_results.is_none());
    });
    view.update(cx, |view, cx| {
        view.section = Section::Fonts;
        view.set_search_query("indent", cx);
        view.set_search_query("", cx);
    });
    view.read_with(cx, |view, _| {
        assert_eq!(view.section, Section::Fonts);
        assert!(view.search_results.is_none());
    });
}

#[gpui::test]
fn picking_a_result_scrolls_its_row_into_view(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(560.)));
    view.update(cx, |view, cx| view.set_search_query("host gap", cx));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let first = cx
        .debug_bounds("settings-search-result-0")
        .unwrap()
        .center();
    cx.simulate_click(first, Default::default());
    // The scroll waits for the frame that paints the page, then one more.
    for _ in 0..3 {
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
        });
    }
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.section, Section::Sidebar);
        assert!(
            view.body_scroll.offset().y < px(0.),
            "scrolled down to the row"
        );
    });
}

#[gpui::test]
fn enter_picks_the_first_result_and_escape_clears(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(900.)));
    let search = view.read_with(cx, |view, _| view.nav_search.clone());
    let focus = search.read_with(cx, |input, _| input.focus.clone());
    cx.update(|window, cx| focus.focus(window, cx));
    view.update(cx, |view, cx| view.set_search_query("tabs", cx));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |view, _| assert!(view.search_results.is_none()));
    view.update(cx, |view, cx| view.set_search_query("confirm before", cx));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let focus = search.read_with(cx, |input, _| input.focus.clone());
    cx.update(|window, cx| focus.focus(window, cx));
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |view, _| {
        assert_eq!(view.section, Section::Tabs);
        assert!(view.search_results.is_none());
    });
}

#[gpui::test]
fn search_offers_the_editing_row_only_while_following_a_pair(cx: &mut TestAppContext) {
    use crate::config::ThemeName;
    let (view, cx) = cx.add_window_view(skill_fixture);
    let side = |view: &SettingsWindow| {
        view.visible_results()
            .iter()
            .any(|index| catalog::CATALOG[*index].id == "theme-side")
    };
    view.update(cx, |view, cx| {
        assert!(!ThemeName::follows_system(view.drafted_theme()));
        view.set_search_query("editing", cx);
        assert!(
            view.search_results
                .iter()
                .flatten()
                .any(|index| catalog::CATALOG[*index].id == "theme-side"),
            "the catalog still knows the row"
        );
        assert!(!side(view), "a single theme renders no Editing row");
        view.config.theme = ThemeName::system("Catppuccin Latte", "Catppuccin Mocha");
        assert!(ThemeName::follows_system(view.drafted_theme()));
        assert!(side(view), "a following pair does");
    });
}

#[gpui::test]
fn search_offers_the_wizz_shake_only_while_message_effects_play(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let shake = |view: &SettingsWindow| {
        view.visible_results()
            .iter()
            .any(|index| catalog::CATALOG[*index].id == "chat-wizz-shake")
    };
    view.update(cx, |view, cx| {
        view.set_search_query("wizz", cx);
        assert!(view.config.chat.message_effects);
        assert!(shake(view), "the Chat page shows the slider");
        view.config.chat.message_effects = false;
        assert!(!shake(view), "the Chat page hides the slider");
    });
}

/// The catalog names its rows' messages as data, which `fl!` cannot check.
#[test]
fn every_catalog_row_names_english_messages_without_arguments() {
    let none: &[&str] = &[];
    for entry in catalog::CATALOG {
        assert_eq!(crate::i18n::takes(entry.title), Some(none), "{}", entry.id);
        if !entry.description.is_empty() {
            assert_eq!(
                crate::i18n::takes(entry.description),
                Some(none),
                "{}",
                entry.id
            );
        }
    }
    for section in Section::ALL {
        assert_eq!(crate::i18n::takes(section.message()), Some(none));
    }
}

#[gpui::test]
fn keep_awake_on_launch_is_searchable_modified_and_toggleable_inline(cx: &mut TestAppContext) {
    use crate::config::{preferences::Preference, status_bar::Edit};
    use crate::settings_window::controls::preferences::PreferenceIo;
    use std::sync::{Arc, Mutex};

    let hits = catalog::search("keep awake on launch");
    assert!(hits.iter().any(|&index| {
        catalog::CATALOG[index].id == "status-keep-awake-on-launch"
            && catalog::CATALOG[index].section == Section::StatusBar
    }));

    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(900.)));
    let edits = Arc::new(Mutex::new(Vec::new()));
    let captured = edits.clone();
    view.update(cx, |view, cx| {
        view.controls.preference_io = Some(PreferenceIo::recording(move |edit| {
            captured.lock().unwrap().push(edit);
        }));
        assert!(!view.is_modified("status-hosts"));
        view.config.status_bar.hosts = false;
        assert!(
            view.is_modified("status-hosts"),
            "the Modified filter lists Devices off"
        );
        view.config.status_bar.hosts = true;
        assert!(!view.is_modified("status-keep-awake-on-launch"));
        view.config.status_bar.keep_awake_on_launch = true;
        assert!(view.is_modified("status-keep-awake-on-launch"));
        view.set_search_query("keep awake on launch", cx);
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let toggle = cx
        .debug_bounds("search-inline-status-keep-awake-on-launch")
        .unwrap()
        .center();
    cx.simulate_click(toggle, Default::default());
    cx.run_until_parked();
    assert_eq!(
        edits.lock().unwrap().pop(),
        Some(Preference::StatusBar(Edit::KeepAwakeOnLaunch(false)))
    );
}

#[gpui::test]
fn search_result_rows_span_full_inner_width_and_height_of_their_card(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(900.)));
    view.update(cx, |view, cx| view.set_search_query("close", cx));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));

    let count = view.read_with(cx, |view, _| view.visible_results().len());
    assert!(
        count >= 2,
        "expected multiple matches for 'close', got {count}"
    );

    let card = cx.debug_bounds("settings-search-results-card").unwrap();
    let first = cx.debug_bounds("settings-search-result-0").unwrap();
    let last_selector: &'static str =
        Box::leak(format!("settings-search-result-{}", count - 1).into_boxed_str());
    let last = cx.debug_bounds(last_selector).unwrap();
    let title = cx.debug_bounds("settings-search-result-0-title").unwrap();

    for (label, row) in [("first", first), ("last", last)] {
        assert!(
            (row.left() - (card.left() + px(1.))).abs() < px(0.5),
            "{label} row should sit flush against card left border: row={row:?} card={card:?}"
        );
        assert!(
            (row.right() - (card.right() - px(1.))).abs() < px(0.5),
            "{label} row should sit flush against card right border: row={row:?} card={card:?}"
        );
    }
    assert!(
        (first.top() - (card.top() + px(1.))).abs() < px(0.5),
        "first row should sit flush against card top border: first={first:?} card={card:?}"
    );
    assert!(
        (last.bottom() - (card.bottom() - px(1.))).abs() < px(0.5),
        "last row should sit flush against card bottom border: last={last:?} card={card:?}"
    );
    assert!(
        (title.left() - (first.left() + px(14.))).abs() < px(0.5),
        "row text stays inset inside the full-width row: title={title:?} first={first:?}"
    );
}
