//! Machine tabs: a virtual Mac in a tab, as a browser tab shows a page.
//!
//! The virtual Mac runs inside the app, so it stops with the app, as a page
//! does. Its picture is Apple's own view, which only works in the process
//! that runs the machine. That view takes a page's place in the window
//! ([`crate::browser::page`]), so the window's menus and toasts draw over it.
//! Only Apple silicon Macs can run one; elsewhere a saved tab says so.
//!
//! A machine outlives its tab: closing the tab leaves it running, which the
//! status bar shows. Quitting the app saves it, and it resumes when next shown.

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) mod agent;
pub(crate) mod backend;
pub(crate) mod borrow;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod configuration;
mod error;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) mod guide;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) mod image;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) mod install;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) mod known;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) mod lend;
pub(crate) mod live;
pub(crate) mod metadata;
pub(crate) mod picture;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod quit;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) mod readiness;
pub(crate) mod remote;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod settings;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) mod settings_request;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod store;
pub(crate) mod stream;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod vm;

pub use error::{Error, Result};

/// The most pixels on a side of a machine's screen.
const MAX_DISPLAY_SIDE: u16 = 8192;
#[cfg(target_os = "linux")]
pub(crate) use {
    store::{EMPTY_DISK_BYTES, attach_custom_iso, custom_config_path, eject_custom_iso},
    vm::{custom_unbootable_hint, display_session},
};

/// Applies `[machine]` settings at startup and keeps them updated on config reload.
#[cfg(target_os = "linux")]
pub(crate) fn install_config(config: &crate::config::MachineConfig, cx: &mut gpui::App) {
    settings::set_max_active(config.max_active);
    crate::config::watch::follow(
        cx,
        "machine",
        |config| config.machine,
        |_, machine| settings::set_max_active(machine.max_active),
    )
    .detach();
}

/// An action can originate in the editor itself. Wait for its window to
/// become available before checking drafts, then begin platform shutdown.
pub(crate) fn request_quit(cx: &mut gpui::App) {
    cx.defer(|cx| {
        if crate::window::hold_editor_quit(cx) {
            return;
        }
        #[cfg(target_os = "linux")]
        quit::request_quit(cx);
        #[cfg(not(target_os = "linux"))]
        cx.quit();
    });
}
#[cfg(target_os = "macos")]
pub(crate) use vm::{install_quit, release, view};
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) use {
    settings::{Display, Limits, Patch, Settings},
    store::{
        Listing, discard_state, drain_settings, list, queue_settings, queued_settings,
        resolve_name, update_settings_with_guest,
    },
    vm::{
        Status, capacity, check_capacity, check_capacity_in, delete, guest_os, running, save_image,
        shut_down, start, status, suspend,
    },
};

use serde::{Deserialize, Serialize};
use std::fmt;

/// The longest name a machine takes.
const MAX_NAME_BYTES: usize = 64;

/// A machine's name, which is the name of its folder. It comes from the
/// command line and from saved tabs, so it is checked whenever it is read.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Name(String);

impl Name {
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Name {
    type Error = Error;

    /// ASCII letters, digits, `-`, and `_`, starting with a letter or digit,
    /// so a name can neither leave the machines' folder nor look like an
    /// option.
    fn try_from(name: String) -> Result<Self> {
        let valid = !name.is_empty()
            && name.len() <= MAX_NAME_BYTES
            && name.starts_with(|first: char| first.is_ascii_alphanumeric())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        if valid {
            Ok(Self(name))
        } else {
            Err(Error::InvalidName)
        }
    }
}

impl From<Name> for String {
    fn from(name: Name) -> Self {
        name.0
    }
}

impl fmt::Display for Name {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests;
