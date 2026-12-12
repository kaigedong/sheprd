//! Browser tabs: web pages shown in place of the terminal, or beside it in
//! another editor group, next to a workspace's Herdr tabs. Herdr panes are always
//! terminals, so these tabs belong to this client alone; the daemon and its
//! other clients never see them. Pages are native web views. On macOS they lie
//! beneath the window's own drawing, so its menus and toasts show over them;
//! on Windows they lie above it, so the window hides a page that one of its
//! overlays reaches. Each workspace may also show VS Code in a panel to the
//! right of its groups, or as a tab in its groups.
// i18n: migrated

mod annotate;
mod annotate_view;
#[cfg(windows)]
mod building;
mod chat_pages;
mod closed;
mod code;
mod code_group;
mod code_host;
mod code_start;
mod code_view;
mod editor;
mod favicon;
mod feedback;
mod group_motion;
mod groups;
mod groups_view;
mod hidden;
pub(crate) mod host_file;
mod kit;
mod layouts;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
mod local_files;
mod location;
#[cfg(any(not(any(target_os = "macos", windows)), test))]
pub(crate) mod loopback;
#[cfg(any(not(any(target_os = "macos", windows)), test))]
mod loopback_confirm;
#[cfg(target_os = "linux")]
mod machine_display;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod machine_guide;
mod machine_tab;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) use machine_tab::open_in as open_machine_in;
mod markdown;
mod native;
mod page;
#[cfg(target_os = "macos")]
mod page_keys;
#[cfg(target_os = "macos")]
mod parking;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod popup;
mod preview;
mod px0;
mod remote_machine_tab;
mod shown_pages;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod snapshot;
#[cfg(target_os = "macos")]
mod stacking;
mod store;
mod tab_appear;
pub(crate) mod tab_body;
mod tab_move;
mod tab_scroll;
#[cfg(target_os = "macos")]
mod underlay;
mod undo_close;
mod view;
#[cfg(test)]
mod view_tests;
mod zoom;

pub(crate) use annotate_view::Annotations;
pub(crate) use chat_pages::{ChatPagePost, chat_page_visible};
pub(crate) use closed::ClosedHerdrTab;
pub(crate) use editor::Editor;
pub(crate) use feedback::{Batch, Feedback, FeedbackKey, FeedbackLease};
pub(crate) use feedback::{TAKE_BUDGET, json_size};
pub(crate) use group_motion::Fold;
#[cfg(test)]
pub(crate) use groups::GroupIds;
pub(crate) use groups::{GroupId, Pick, Shown, Slot};
pub(crate) use layouts::Layouts;
pub(crate) use location::PostedFrom;
pub(crate) use location::{LocalFile, Location, OrchestratorRepo, ReviewCheckout};
pub(crate) use native::Pages;
#[cfg(target_os = "macos")]
pub(crate) use page_keys::bind as bind_page_keys;
/// A page screenshot as PNG, for `browser screenshot`.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) use snapshot::{Capture as PageCapture, png as page_png};
#[cfg(feature = "rex")]
pub(crate) use store::rex_space_id;
pub(crate) use store::spaces as shared;
pub(crate) use store::{
    ClosedProject, Ending, HerdrSpace, HerdrSpaces, HerdrTab, MAX_HOST_WORKSPACES, MAX_WORKSPACES,
    Refused, Scope, Store, Tab, TabId, herdr_app_id, is_herdr_app, is_kept_id, is_t3, t3_id,
};
pub(crate) use tab_appear::{Leaving, Listed};
pub(crate) use tab_scroll::{Thumb, ThumbDrag};
#[cfg(target_os = "macos")]
pub(crate) use underlay::{
    AroundPages, around as around_pages, ground as ground_around_pages,
    picture as picture_around_pages,
};
pub(crate) use view::present::Overlay;
pub(crate) use view::{Browser, PageOpened, scope};
pub(crate) use zoom::Zoom;

/// Whether this session can show a page inside the window: always true on
/// macOS and Windows, and true on Linux when running on X11/XWayland with GTK
/// initialized. Elsewhere (such as Wayland) pages open in the system browser
/// (with local pages served over loopback HTTP).
pub(crate) fn embedded() -> bool {
    #[cfg(any(target_os = "macos", windows))]
    {
        true
    }
    #[cfg(target_os = "linux")]
    {
        linux::embedded()
    }
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    {
        false
    }
}

const MAX_URL_BYTES: usize = 8192;

/// The explainer kit's theme sheet for `theme`, as local pages get it.
pub(crate) fn kit_theme(theme: &crate::config::Theme) -> String {
    kit::theme_css(theme)
}

/// An address a browser tab may show: http or https with a host, bounded,
/// and free of whitespace and control characters. Anything that reaches a
/// page, from a terminal link, an agent, or the address field, is parsed into
/// this first.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct WebUrl(url::Url);

impl WebUrl {
    pub(crate) fn as_str(&self) -> &str {
        self.0.as_str()
    }

    pub(crate) fn host(&self) -> &str {
        self.0.host_str().unwrap_or_default()
    }

    /// The scheme, host, and port, as in `http://127.0.0.1:8000`.
    pub(crate) fn origin(&self) -> String {
        self.0.origin().ascii_serialization()
    }

    /// The host and port, as in `127.0.0.1:8000`: what to name in a message,
    /// since the path and query may hold a secret such as a token.
    pub(crate) fn address(&self) -> String {
        match self.0.port_or_known_default() {
            Some(port) => format!("{}:{port}", self.host()),
            None => self.host().to_owned(),
        }
    }

    /// The port of an address on the loopback of whichever machine opens
    /// it, such as `localhost:3000`, which on another host names that host.
    pub(crate) fn loopback_port(&self) -> Option<std::num::NonZeroU16> {
        let loopback = match self.0.host()? {
            url::Host::Domain(name) => name == "localhost" || name.ends_with(".localhost"),
            url::Host::Ipv4(address) => address.is_loopback() || address.is_unspecified(),
            url::Host::Ipv6(address) => address.is_loopback() || address.is_unspecified(),
        };
        if !loopback {
            return None;
        }
        std::num::NonZeroU16::new(self.0.port_or_known_default()?)
    }

    /// This address at `127.0.0.1:port`, keeping its scheme, path, query,
    /// and fragment: a forwarded port listens on IPv4 loopback only.
    pub(crate) fn at_local_port(&self, port: u16) -> Option<Self> {
        let mut url = self.0.clone();
        url.set_host(Some("127.0.0.1")).ok()?;
        url.set_port(Some(port)).ok()?;
        Some(Self(url))
    }

    /// What someone typed into the address field: a bare host such as
    /// `localhost:3000` or `example.com/docs` gets a scheme, local hosts plain
    /// http and everything else https.
    pub(crate) fn from_typed(text: &str) -> crate::Result<Self> {
        let text = text.trim();
        if let Ok(url) = Self::try_from(text) {
            return Ok(url);
        }
        if text.contains("://") {
            return Err(crate::Error::InvalidBrowserUrl);
        }
        let host = text.split(['/', ':', '?', '#']).next().unwrap_or_default();
        let local =
            matches!(host, "localhost" | "127.0.0.1" | "[::1]") || host.ends_with(".localhost");
        let scheme = if local { "http" } else { "https" };
        Self::try_from(format!("{scheme}://{text}").as_str())
    }
}

impl TryFrom<&str> for WebUrl {
    type Error = crate::Error;

    fn try_from(value: &str) -> crate::Result<Self> {
        if value.len() > MAX_URL_BYTES || value.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(crate::Error::InvalidBrowserUrl);
        }
        let url = url::Url::parse(value).map_err(|_| crate::Error::InvalidBrowserUrl)?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none_or(str::is_empty) {
            return Err(crate::Error::InvalidBrowserUrl);
        }
        // Serialization can lengthen an address, for example by
        // percent-encoding, so the bound applies to what a page is given too.
        if url.as_str().len() > MAX_URL_BYTES {
            return Err(crate::Error::InvalidBrowserUrl);
        }
        Ok(Self(url))
    }
}

impl TryFrom<String> for WebUrl {
    type Error = crate::Error;

    fn try_from(value: String) -> crate::Result<Self> {
        Self::try_from(value.as_str())
    }
}

impl From<WebUrl> for String {
    fn from(url: WebUrl) -> Self {
        url.0.into()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn only_bounded_web_addresses_with_a_host_are_accepted() {
        for valid in [
            "http://localhost:3000/",
            "https://example.com/a?b#c",
            "https://[::1]:8080/",
        ] {
            assert!(WebUrl::try_from(valid).is_ok(), "{valid}");
        }
        for invalid in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,hi",
            "vscode://open",
            "https://",
            "https://a.test/\nb",
            "https://a.test/ b",
            "not a url",
        ] {
            assert!(
                matches!(
                    WebUrl::try_from(invalid),
                    Err(crate::Error::InvalidBrowserUrl)
                ),
                "{invalid}"
            );
        }
        let long = format!("https://a.test/{}", "x".repeat(MAX_URL_BYTES));
        assert!(WebUrl::try_from(long.as_str()).is_err());
    }

    #[test]
    fn typed_addresses_gain_a_scheme() {
        let typed = |text| WebUrl::from_typed(text).map(|url| url.as_str().to_owned());
        assert_eq!(typed("localhost:3000").unwrap(), "http://localhost:3000/");
        assert_eq!(typed("app.localhost/x").unwrap(), "http://app.localhost/x");
        assert_eq!(
            typed(" example.com/docs ").unwrap(),
            "https://example.com/docs"
        );
        assert_eq!(typed("http://a.test").unwrap(), "http://a.test/");
        assert!(typed("file:///etc/passwd").is_err());
        assert!(typed("ftp://a.test").is_err());
        assert!(typed("").is_err());
    }

    #[test]
    fn loopback_addresses_move_to_a_forwarded_port() {
        let url = |text| WebUrl::from_typed(text).unwrap();
        for (text, port) in [
            ("localhost:3000/app?x=1", 3000),
            ("http://127.0.0.1:8080/", 8080),
            ("http://[::1]/", 80),
            ("https://app.localhost/", 443),
            ("http://0.0.0.0:5173/", 5173),
        ] {
            assert_eq!(
                url(text).loopback_port().map(|p| p.get()),
                Some(port),
                "{text}"
            );
        }
        for text in ["https://example.com:3000/", "http://10.0.0.2:3000/"] {
            assert_eq!(url(text).loopback_port(), None, "{text}");
        }
        let moved = url("localhost:3000/app?x=1#top")
            .at_local_port(13000)
            .unwrap();
        assert_eq!(moved.as_str(), "http://127.0.0.1:13000/app?x=1#top");
    }

    #[test]
    fn saved_addresses_are_validated_when_read() {
        assert!(serde_json::from_str::<WebUrl>(r#""https://a.test/""#).is_ok());
        assert!(serde_json::from_str::<WebUrl>(r#""file:///etc/passwd""#).is_err());
    }
}
