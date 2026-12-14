use super::*;
use crate::config::FontFace;
use core::prelude::v1::test;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

mod activity_bar_windows;
mod appearance_messages;
mod auto_pull;
mod chat_agents;
#[cfg(feature = "cloud")]
mod cloud_switches;
mod config_watch;
mod daemon_restarts;
mod disk_settings;
mod en_xa;
mod fleet;
mod fleet_cards;
mod fleet_needs_remote;
mod fleet_notice;
mod fleet_plain;
mod fleet_removal;
mod fleet_unsaved;
mod fleet_updates;
mod gpu_settings;
mod guidance;
#[cfg(unix)]
mod herdr_draft_contrast;
mod language_picker;
mod language_reload;
#[cfg(any(windows, target_os = "linux"))]
mod launch_at_login;
mod layout_drafts;
mod load_save;
mod macos_navigation;
mod navigation_groups;
mod navigation_resize;
mod navigation_scroll;
mod page_messages;
mod pages_behaviour;
mod providers;
mod quit_saves;
mod remote_control;
mod remote_github;
mod remote_history_reload;
mod remote_push_hosts;
mod remote_push_relay;
mod remote_relay_deploy;
mod remote_relay_labels;
mod remote_relay_tokens;
mod remote_relays;
mod remote_test_push;
mod rtl;
mod save_now;
mod scrollbars;
mod search;
mod section_order;
mod sidebar_drafts;
mod tab_layout;
mod text_shortcuts;
mod theme_drafts;
// Saving a shared Herdr theme is Unix-only.
mod theme_hover;
mod theme_mode;
#[cfg(unix)]
mod theme_recovery;
mod theme_sources;
mod window_commands;
mod window_lifecycle;

fn fixture_load() -> crate::Result<Loaded> {
    Ok(fixture())
}

type SizeWrites = Arc<Mutex<Vec<Vec<(FontFace, f32)>>>>;

fn recording_sizes(writes: SizeWrites) -> SizeIo {
    SizeIo {
        write: Arc::new(move |sizes| {
            writes.lock().unwrap().push(sizes);
            Ok(())
        }),
        load: fixture_load,
    }
}

fn recording_themes(writes: Arc<Mutex<Vec<String>>>, fail: bool) -> themes::ThemeIo {
    let disk = Arc::new(Mutex::new("Default".to_owned()));
    let saved = disk.clone();
    themes::ThemeIo {
        shared: None,
        resolve: None,
        write: Arc::new(move |name, shared| {
            assert!(shared.is_none());
            writes.lock().unwrap().push(name.clone());
            if fail {
                return Err(crate::Error::MissingHome);
            }
            *saved.lock().unwrap() = name;
            Ok(())
        }),
        load: Arc::new(move || {
            let mut loaded = fixture();
            loaded.config.theme = disk.lock().unwrap().clone();
            loaded.theme = loaded.config.theme(false)?;
            Ok(loaded)
        }),
    }
}

fn recording_layouts(
    writes: Arc<Mutex<Vec<crate::config::LayoutMode>>>,
    fail: bool,
) -> layouts::LayoutIo {
    let disk = Arc::new(Mutex::new(Config::default().layout.mode));
    let saved = disk.clone();
    layouts::LayoutIo {
        write: Arc::new(move |mode| {
            writes.lock().unwrap().push(mode);
            if fail {
                return Err(crate::Error::MissingHome);
            }
            *saved.lock().unwrap() = mode;
            Ok(())
        }),
        load: Arc::new(move || {
            let mut loaded = fixture();
            loaded.config.layout.mode = *disk.lock().unwrap();
            Ok(loaded)
        }),
    }
}

fn choose(view: &mut SettingsWindow, name: &str, cx: &mut Context<SettingsWindow>) {
    view.accept_theme_choice(
        themes::Choice {
            scope: themes::Scope::App,
            name: name.into(),
        },
        cx,
    );
}

pub(super) fn fixture() -> Loaded {
    Loaded {
        config: Config::default(),
        theme: Theme::default(),
        shared: None,
        error: None,
    }
}

fn open_fixture(source: WeakEntity<SheprdWindow>, cx: &mut App) {
    open_with(source, cx, |_, _, _| {});
}

pub(super) fn skill_fixture(
    window: &mut Window,
    cx: &mut Context<SettingsWindow>,
) -> SettingsWindow {
    let source = cx.new(|cx| crate::sidebar::layout_tests::fixture_window(window, cx));
    let mut view = SettingsWindow::new(source.downgrade(), cx);
    view.section = Section::General;
    view
}

pub(super) fn skill_load() -> crate::Result<Loaded> {
    Ok(Loaded {
        config: Config::default(),
        theme: Default::default(),
        shared: None,
        error: None,
    })
}
