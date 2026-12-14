//! Toasts, OS notifications, agent sound volume, and the terminal bell.
use chrono::Timelike;
use serde::Deserialize;
/// Where notices go. Sheprd's own `[notifications] delivery`, never Herdr's
/// shared `[ui.toast]` setting.
pub(crate) use sheprd_notify::Delivery as NotificationDelivery;
pub use sheprd_notify::QuietHours;
/// The `[notifications]` table as written, each key on its own; shared with
/// the `sheprd-notify` daemon, which reads the same file.
pub(crate) use sheprd_notify::Settings as NotificationSettings;

/// Where the "copied to clipboard" flash sits, and whether it appears at all.
/// Resolved from the daemon's `[ui.toast.clipboard]`, then from this GUI's own
/// `[clipboard_toast]`, so one terminal preference covers both clients.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipboardToast {
    pub enabled: bool,
    pub position: ClipboardToastPosition,
}

impl Default for ClipboardToast {
    fn default() -> Self {
        // herdr's own defaults, so an unconfigured pair of clients agrees.
        Self {
            enabled: true,
            position: ClipboardToastPosition::BottomCenter,
        }
    }
}

/// From herdr src/config/model.rs.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ClipboardToastPosition {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    #[default]
    BottomCenter,
    BottomRight,
}

/// What a pane's terminal bell does. Herdr forwards each bell to its
/// foreground client and leaves the reaction to it, as an outer terminal's
/// own bell settings would, so this is the GUI's `[bell]` alone.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct BellConfig {
    /// Ask for attention (bounce the Dock icon) while the window is inactive.
    pub attention: bool,
    /// Play the system alert sound.
    pub sound: bool,
}

impl Default for BellConfig {
    fn default() -> Self {
        Self {
            attention: true,
            sound: false,
        }
    }
}

// The desktop's sound choices, in Settings order.
macro_rules! sound_themes {
    ($($theme:ident => $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
        pub enum SoundTheme {
            $(#[serde(rename = $name)] $theme,)+
        }

        impl SoundTheme {
            pub const ALL: &[Self] = &[$(Self::$theme,)+];

            pub fn as_str(self) -> &'static str {
                match self { $(Self::$theme => $name,)+ }
            }
        }
    };
}

sound_themes! {
    Classic => "classic",
    Orc => "orc",
    Duck => "duck",
    Arcade => "arcade",
}

/// Sheprd's local preferences leave Herdr's shared sound settings untouched.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct SoundConfig {
    pub enabled: bool,
    pub theme: SoundTheme,
    /// Percent of the sound file's own loudness, inclusive 0..=100.
    #[serde(deserialize_with = "sound_volume")]
    pub volume: u8,
}

impl SoundConfig {
    /// The loudest volume; a percentage above it is refused.
    pub const MAX_VOLUME: u8 = 100;

    /// Automatic chat cues share the mute switch with agent notifications.
    pub(crate) fn cue_volume(self) -> u8 {
        if self.enabled { self.volume } else { 0 }
    }
}

impl Default for SoundConfig {
    fn default() -> Self {
        // The bundled sounds are mastered loud; full level startles.
        Self {
            enabled: true,
            theme: SoundTheme::Classic,
            volume: 50,
        }
    }
}

fn sound_volume<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    u8::try_from(u64::deserialize(d)?)
        .ok()
        .filter(|volume| *volume <= SoundConfig::MAX_VOLUME)
        // Part of TOML's parser text, which errors show as written.
        // i18n: data
        .ok_or_else(|| serde::de::Error::custom("sound.volume must be between 0 and 100"))
}

/// The notification settings as the app applies them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotificationConfig {
    /// In-app toasts.
    pub enabled: bool,
    /// OS notifications.
    pub system: bool,
    pub delay_seconds: u64,
    pub position: sheprd_client::protocol::ToastHerdrPosition,
    /// Present "finished" notices. Turning it off keeps "needs attention"
    /// and custom notifications, so a hook can post its own summary in
    /// their place.
    pub finished: bool,
    /// The badge and the Overview keep updating through them.
    pub quiet_hours: Option<QuietHours>,
    /// Post OS notifications while no window runs, through `sheprd-notify`.
    pub when_closed: bool,
}

/// What a window holds before any config is read: quiet, so a test window
/// or a fixture posts nothing. A config file without the table resolves to
/// [`NotificationSettings`]'s defaults instead (`resolve`).
impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            system: false,
            delay_seconds: sheprd_notify::settings::DEFAULT_DELAY_SECONDS,
            position: sheprd_client::protocol::ToastHerdrPosition::BottomRight,
            finished: true,
            quiet_hours: None,
            when_closed: true,
        }
    }
}

/// Each key overrides the daemon's answer on its own, so naming one of them
/// here does not silently reset the other to a GUI default.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct ClipboardToastSettings {
    enabled: Option<bool>,
    position: Option<ClipboardToastPosition>,
}

impl ClipboardToastSettings {
    /// The GUI's own `enabled` override, if one is set.
    pub(crate) fn enabled(self) -> Option<bool> {
        self.enabled
    }

    /// The GUI's own `position` override, if one is set.
    pub(crate) fn position(self) -> Option<ClipboardToastPosition> {
        self.position
    }

    pub(super) fn resolve(self, base: ClipboardToast) -> ClipboardToast {
        ClipboardToast {
            enabled: self.enabled.unwrap_or(base.enabled),
            position: self.position.unwrap_or(base.position),
        }
    }
}

impl NotificationConfig {
    pub(crate) fn delivery(self) -> NotificationDelivery {
        if self.enabled {
            NotificationDelivery::App
        } else if self.system {
            NotificationDelivery::System
        } else {
            NotificationDelivery::Off
        }
    }

    /// Whether this moment falls in the quiet hours, by this machine's clock.
    pub(crate) fn quiet(self) -> bool {
        self.quiet_hours.is_some_and(|hours| {
            let now = chrono::Local::now();
            hours.holds((now.hour() * 60 + now.minute()) as u16)
        })
    }
}

/// The `[notifications]` table as the app applies it.
pub(crate) fn resolve(settings: &NotificationSettings) -> NotificationConfig {
    let delivery = settings.delivery();
    NotificationConfig {
        enabled: delivery == NotificationDelivery::App,
        system: delivery == NotificationDelivery::System,
        delay_seconds: settings
            .delay_seconds()
            .unwrap_or(sheprd_notify::settings::DEFAULT_DELAY_SECONDS),
        position: settings
            .position()
            .unwrap_or(NotificationConfig::default().position),
        finished: settings.finished(),
        quiet_hours: settings.quiet_hours(),
        when_closed: settings.when_closed(),
    }
}
