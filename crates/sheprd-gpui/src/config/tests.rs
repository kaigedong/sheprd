use super::*;
use anyhow::Context as _;
use std::env;
use std::sync::atomic::{AtomicU64, Ordering};

mod accent;
mod activity_bar;
mod agent_skill;
mod agents_header;
mod agents_placement;
mod auto_pull;
mod backdrop;
mod bitmap_fonts;
mod bold_color;
mod change_counts;
mod changes_panel;
mod cjk_fonts;
mod cloud_setup;
mod code;
mod code_navigation;
mod code_start;
mod coordinator_suffix;
mod default_fonts;
mod default_theme;
mod device_footer;
mod device_icons;
mod device_theme;
mod diagnostic_text;
mod discovery;
mod edge_light;
mod edit;
mod favorite_themes;
mod features;
mod finished_notifications;
mod focus_follows_mouse;
mod font_aliases;
mod font_weight;
mod fonts;
mod github;
mod github_accounts;
mod herdr_2_scrollback;
mod herdr_2_terminals;
mod icon_font;
mod interface_fallbacks;
mod keybindings;
mod language;
mod line_height;
mod link_handlers;
mod loading;
mod lock_access;
mod locks;
mod menu_bar;
mod migration;
mod missing_fonts;
mod notification_settings;
mod omarchy_theme;
mod preferences;
mod px0;
mod quiet_hours;
mod record_capacity;
mod remote;
mod remote_relays;
mod repository_icons;
mod reviews;
mod scrollbar;
mod sidebar_agent_tab_names;
mod sidebar_scope;
mod sidebar_search;
mod sidebar_settings;
mod sidebar_style;
mod sound_theme;
mod sound_volume;
mod ssh_hosts;
mod status_bar;
mod status_bar_awake_scope;
mod status_bar_disk;
mod status_bar_gpu;
mod status_icons;
mod system_themes;
mod tab_labels;
mod tab_layout;
mod terminal_padding;
mod theme_files;
mod themes;
mod undo_close;
mod update_channel;
mod usage_inline;
mod use_xwayland;
mod worktrees;
mod zen;

/// The diagnostic as English reads it, without the isolation marks Fluent
/// puts around each placeable.
fn plain(diagnostic: Option<String>) -> Option<String> {
    diagnostic.map(|text| text.replace(['\u{2068}', '\u{2069}'], ""))
}

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> std::io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = env::temp_dir().join(format!(
                "herdr-theme-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
