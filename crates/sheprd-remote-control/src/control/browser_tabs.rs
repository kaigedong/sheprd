//! The desktop's browser tabs, as phones list and open them: a local file
//! the daemon serves from its folder, a page on this computer's loopback
//! the daemon passes requests to, or a page anyone can open.
use serde::{Deserialize, Serialize};
use std::path::{Component, Path};

/// The most tabs a snapshot carries, as many as the desktop keeps.
pub const MAX_BROWSER_TABS: usize = 256;
/// The longest address kept, as the desktop bounds its own.
pub const MAX_URL_BYTES: usize = 8192;
/// The longest title kept, as the desktop bounds its own.
pub const MAX_TITLE_CHARS: usize = 200;
/// The largest theme sheet kept for the explainer kit.
pub const MAX_THEME_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct BrowserTabs {
    pub boot_id: String,
    pub tabs: Vec<BrowserTab>,
    /// The desktop's theme for `/.sheprd/theme.css`, so a mockup looks on a
    /// phone as it does beside the chat.
    #[serde(default)]
    pub theme_css: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BrowserTab {
    /// The desktop's own tab id, unique among its tabs.
    pub id: u64,
    pub workspace_id: String,
    pub title: String,
    pub page: TabPage,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TabPage {
    /// `entry`, a `/`-separated path under the folder `root`.
    File {
        root: String,
        entry: String,
    },
    Web {
        url: String,
    },
}

impl BrowserTabs {
    pub fn valid(&self) -> bool {
        !self.boot_id.is_empty()
            && self.boot_id.len() <= 128
            && self.theme_css.len() <= MAX_THEME_BYTES
            && self.tabs.len() <= MAX_BROWSER_TABS
            && self.tabs.iter().all(BrowserTab::valid)
            && self
                .tabs
                .iter()
                .map(|tab| tab.id)
                .collect::<std::collections::HashSet<_>>()
                .len()
                == self.tabs.len()
    }

    pub fn get(&self, id: u64) -> Option<&BrowserTab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }
}

impl BrowserTab {
    pub fn valid(&self) -> bool {
        !self.workspace_id.is_empty()
            && self.workspace_id.len() <= 256
            && self.title.chars().count() <= MAX_TITLE_CHARS
            && self.page.valid()
    }
}

impl TabPage {
    pub fn valid(&self) -> bool {
        match self {
            Self::File { root, entry } => plain_root(Path::new(root)) && plain_entry(entry),
            Self::Web { url } => web_url(url).is_some(),
        }
    }

    /// The loopback port a web page is on, which only this computer's own
    /// pages are; the daemon passes a phone's requests to it.
    pub fn loopback_port(&self) -> Option<u16> {
        let Self::Web { url } = self else {
            return None;
        };
        let url = web_url(url)?;
        let loopback = match url.host()? {
            url::Host::Domain(name) => name == "localhost" || name.ends_with(".localhost"),
            url::Host::Ipv4(address) => address.is_loopback() || address.is_unspecified(),
            url::Host::Ipv6(address) => address.is_loopback() || address.is_unspecified(),
        };
        loopback.then(|| url.port_or_known_default()).flatten()
    }
}

fn web_url(url: &str) -> Option<url::Url> {
    if url.len() > MAX_URL_BYTES || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let parsed = url::Url::parse(url).ok()?;
    (matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some_and(|host| !host.is_empty()))
    .then_some(parsed)
}

/// A folder the desktop could serve a page from: absolute, plain, never
/// hidden, and not one holding the home folder, which would expose all of it.
pub fn plain_root(root: &Path) -> bool {
    let named = root
        .components()
        .any(|part| matches!(part, Component::Normal(_)));
    let plain = root.components().all(|part| match part {
        Component::RootDir | Component::Prefix(_) => true,
        Component::Normal(name) => name.to_str().is_some_and(|name| !name.starts_with('.')),
        Component::CurDir | Component::ParentDir => false,
    });
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let exposes_home = home.is_some_and(|home| home.starts_with(root));
    root.is_absolute() && named && plain && !exposes_home && root.as_os_str().len() <= 4096
}

/// A `/`-separated relative path of plain names: no `..`, nothing hidden,
/// nothing empty.
pub fn plain_entry(entry: &str) -> bool {
    entry.len() <= 4096 && entry.split('/').all(plain_component)
}

/// A plain file or folder name: not empty, not hidden, no separators.
pub fn plain_component(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0'])
        && !name.chars().any(char::is_control)
}
