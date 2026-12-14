//! The `[remote]` table: remote control from a phone, served by the
//! `herdr-remote-control` daemon that Sheprd installs as a user service.
//!
//! ```toml
//! [remote]
//! enabled = true
//! port = 7443
//! bind = "all"                 # or one interface address, "192.168.1.20"
//! certificate = "own"          # or { cert = "/path/cert.pem", key = "/path/key.pem" }
//! keep_running = true          # the daemon outlives Sheprd
//! notifications = "generic"    # or "excerpt": a short excerpt in each push
//! live_activities = "detailed" # or "generic": no chat names or steps
//! device_idle_days = 30         # 0 never forgets a device
//! presence = true              # hold phone alerts while its owner is at this computer
//! push_relay = true            # iPhone pushes through push.sheprd.org, the only way they go
//! relays = ["https://relay.example.org"]  # reach this computer from any network
//! web_share = true             # the web app at a public HTTPS address, through the first relay
//! github_hosts = ["ghe.example.com"]       # Enterprise Server hosts besides gh's
//! ```
//!
//! A relay may also carry a label, so lists tell relays apart:
//!
//! ```toml
//! [remote]
//! relays = [
//!   "https://relay.example.org",
//!   { endpoint = "https://fra3.example.org", name = "fra3",
//!     description = "not for public use", tags = ["eu", "private"] },
//! ]
//! ```
//!
//! One of Sheprd's own relays, added from its signed list, also keeps that
//! list's `pin` for its QUIC certificate, so the daemon trusts only that
//! certificate, whatever the relay's `/v1/info` reports:
//!
//! ```toml
//! [remote]
//! relays = [{ endpoint = "https://fra1.relay.sheprd.org", name = "Frankfurt",
//!             pin = "base64url SHA-256 of its QUIC certificate" }]
//! ```
//!
//! Settings that do not set `relays` have not decided: the daemon listens
//! on none, and Sheprd asks before pairing the next device whether to use
//! its own relays ([`sheprd_relays`]), then writes the answer here, those
//! relays with their pins or `relays = []`. Even then the daemon connects to
//! a relay only while a paired device can dial in through it
//! (`crate::relay`).
//!
//! Secrets and device keys never go here: the daemon keeps them in its own
//! private state directory.

use crate::app::Error;
use crate::relay_label::RelayLabel;
use serde::{Deserialize, Serialize};
use std::{fmt, net::IpAddr, ops::RangeInclusive, path::PathBuf};

pub const DEFAULT_PORT: u16 = 7443;
const DEFAULT_IDLE_DAYS: u16 = 30;
/// How long a paired device may stay away before the daemon forgets it;
/// 0 keeps it until it is revoked.
pub const IDLE_DAYS: RangeInclusive<u16> = 0..=365;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RemoteConfig {
    // keep-sorted start
    /// Where HTTPS listens: every interface, or one address.
    pub bind: Bind,
    pub certificate: Certificate,
    pub device_idle_days: u16,
    /// Whether the daemon is installed as a user service and runs.
    pub enabled: bool,
    /// Permit paired phones to read PRs with this host's GitHub CLI sign-in.
    pub github_cli: bool,
    /// GitHub Enterprise Server hosts whose remotes phones are told are on
    /// GitHub, besides github.com, `*.ghe.com`, and the hosts `gh` is signed
    /// in to; lowercase host names, without a scheme or port.
    pub github_hosts: Vec<String>,
    /// Permit paired devices to publish via this host's GitHub.com CLI account.
    pub github_publish: bool,
    /// Whether the daemon keeps serving phones after Sheprd quits.
    pub keep_running: bool,
    pub live_activities: ActivityDetail,
    pub notifications: Privacy,
    pub port: u16,
    /// Whether paired iPhones near this computer over Bluetooth hold their
    /// alerts while the desktop is in use (`sheprd-nearby`), here and on
    /// the hosts this app pairs them with. On by default: a phone is
    /// for when its owner is away.
    pub presence: bool,
    /// Whether iPhone alerts and Live Activities go through the Sheprd push
    /// relay, sealed (`docs/apns-relay-plan.md`, Opt-in). It is the only way
    /// they leave this computer: off, the iPhone app gets no notifications
    /// from it, and only a subscribed browser app gets Web Push. On by
    /// default: nothing reaches the push relay until a phone opts in and
    /// gives this computer handles, so every linked computer pushes without
    /// a setting each.
    pub push_relay: bool,
    /// Relays the daemon listens on, so paired phones reach this computer
    /// from any network (`docs/relay-plan.md`); `None` until the user
    /// decided, which listens on none ([`Self::relays`]).
    pub relays: Option<Vec<Relay>>,
    /// Whether the web app is also served at a public HTTPS address under
    /// the first relay's web zone (`docs/web-share-plan.md`); off by default.
    pub web_share: bool,
    // keep-sorted end
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            // keep-sorted start
            bind: Bind::default(),
            certificate: Certificate::default(),
            device_idle_days: DEFAULT_IDLE_DAYS,
            enabled: false,
            github_cli: false,
            github_hosts: Vec::new(),
            github_publish: false,
            keep_running: true,
            live_activities: ActivityDetail::default(),
            notifications: Privacy::default(),
            port: DEFAULT_PORT,
            presence: true,
            push_relay: true,
            relays: None,
            web_share: false,
            // keep-sorted end
        }
    }
}

impl RemoteConfig {
    /// The relays to listen on: none until the user decided.
    pub fn relays(&self) -> &[Relay] {
        self.relays.as_deref().unwrap_or_default()
    }

    /// Whether the user has not said yet whether to use relays, so Sheprd
    /// asks before pairing a device.
    pub fn relays_undecided(&self) -> bool {
        self.relays.is_none()
    }

    /// Refuses values the daemon could not start with.
    pub fn check(&self) -> Result<(), Error> {
        if self.port == 0 {
            return Err(Error::Port);
        }
        if !IDLE_DAYS.contains(&self.device_idle_days) {
            return Err(Error::IdleDays);
        }
        if let Some(host) = self
            .github_hosts
            .iter()
            .find(|host| !crate::control::github::valid_host(host))
        {
            return Err(Error::GitHubHost { host: host.clone() });
        }
        for relay in self.relays() {
            sheprd_relay::Endpoint::parse(&relay.endpoint).map_err(|source| Error::Relay {
                relay: relay.endpoint.clone(),
                source,
            })?;
            relay.label.check().map_err(|source| Error::RelayLabel {
                relay: relay.endpoint.clone(),
                source,
            })?;
        }
        if let Certificate::Files { cert, key } = &self.certificate {
            for (which, path) in [("cert", cert), ("key", key)] {
                if !path.is_absolute() {
                    return Err(Error::CertificatePath { which });
                }
            }
        }
        Ok(())
    }
}

/// Sheprd's relays as its signed list (`website/site/relays.json`) named
/// them when this build was made: endpoint, name, and QUIC certificate pin.
/// A test keeps the two the same.
const SHEPRD_RELAYS: [(&str, &str, &str); 2] = [
    (
        "https://sfo3.relay.sheprd.org",
        "San Francisco",
        "CwavFJ088phCb422oqSczCoLrBYTe4rOm1L5pvaSmj4",
    ),
    (
        "https://ams3.relay.sheprd.org",
        "Amsterdam",
        "EPheL3TQ_cfMtzIEHjaV1lPx2Ynm-ygKbPRJcyfoj5U",
    ),
];

/// Sheprd's own relays, each with its name and pin: what `[remote] relays`
/// becomes when the user agrees to relays while pairing a device. They are
/// open, so they need no token.
pub fn sheprd_relays() -> Vec<Relay> {
    SHEPRD_RELAYS
        .iter()
        .map(|(endpoint, name, pin)| Relay {
            endpoint: (*endpoint).to_owned(),
            label: RelayLabel {
                name: Some((*name).to_owned()),
                ..RelayLabel::default()
            },
            pin: sheprd_relay::endpoint::decode_pin(pin),
        })
        .collect()
}

/// One relay in `[remote] relays`: its address, what the user calls it,
/// and, for one of Sheprd's relays, the QUIC certificate pin its signed
/// list carries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Relay {
    pub endpoint: String,
    pub label: RelayLabel,
    /// The SHA-256 of the relay's QUIC certificate, the only one the
    /// daemon then trusts on it.
    pub pin: Option<[u8; 32]>,
}

impl From<String> for Relay {
    fn from(endpoint: String) -> Self {
        Self {
            endpoint,
            ..Self::default()
        }
    }
}

impl From<&str> for Relay {
    fn from(endpoint: &str) -> Self {
        endpoint.to_owned().into()
    }
}

impl<'de> Deserialize<'de> for Relay {
    /// `"ENDPOINT"`, or `{ endpoint = "ENDPOINT", name, description, tags,
    /// pin }`. A pin that is not 32 bytes in base64url is an error.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Labeled {
            endpoint: String,
            #[serde(default)]
            name: Option<String>,
            #[serde(default)]
            description: Option<String>,
            #[serde(default)]
            tags: Vec<String>,
            #[serde(default)]
            pin: Option<String>,
        }
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Relay;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a relay address, or { endpoint, name, description, tags, pin }")
            }

            fn visit_str<E: serde::de::Error>(self, endpoint: &str) -> Result<Relay, E> {
                Ok(endpoint.into())
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Relay, A::Error> {
                let Labeled {
                    endpoint,
                    name,
                    description,
                    tags,
                    pin,
                } = Labeled::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                let pin = pin
                    .map(|text| {
                        sheprd_relay::endpoint::decode_pin(&text).ok_or_else(|| {
                            serde::de::Error::invalid_value(
                                serde::de::Unexpected::Str(&text),
                                &"a QUIC certificate pin: 32 bytes in base64url",
                            )
                        })
                    })
                    .transpose()?;
                Ok(Relay {
                    endpoint,
                    label: RelayLabel {
                        description,
                        name,
                        tags,
                    },
                    pin,
                })
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// Where the daemon's HTTPS server listens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bind {
    /// Every interface: the LAN, and Tailscale when it runs.
    #[default]
    All,
    /// One interface's address.
    Address(IpAddr),
}

impl fmt::Display for Bind {
    /// As the config file and the daemon's `--bind` write it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::All => f.write_str("all"),
            Self::Address(address) => address.fmt(f),
        }
    }
}

impl<'de> Deserialize<'de> for Bind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text == "all" {
            return Ok(Self::All);
        }
        text.parse().map(Self::Address).map_err(|_| {
            serde::de::Error::invalid_value(
                serde::de::Unexpected::Str(&text),
                &"\"all\" or an IP address",
            )
        })
    }
}

/// The certificate HTTPS presents.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Certificate {
    /// The daemon's own certificate authority, trusted once on the phone.
    #[default]
    Own,
    /// A certificate and key the user has, such as for their own domain.
    Files { cert: PathBuf, key: PathBuf },
}

impl<'de> Deserialize<'de> for Certificate {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Files {
            cert: PathBuf,
            key: PathBuf,
        }
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Name(String),
            Files(Files),
        }
        match Raw::deserialize(deserializer)? {
            Raw::Name(name) if name == "own" => Ok(Self::Own),
            Raw::Name(name) => Err(serde::de::Error::invalid_value(
                serde::de::Unexpected::Str(&name),
                &"\"own\" or { cert = PATH, key = PATH }",
            )),
            Raw::Files(Files { cert, key }) => Ok(Self::Files { cert, key }),
        }
    }
}

/// What a push notification says about the chat it is for.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Privacy {
    /// Workspace and status only, without message text.
    Generic,
    /// Also a short excerpt of the message, and on a Live Activity the
    /// question with its answer buttons.
    #[default]
    Excerpt,
}

impl Privacy {
    /// As the config file and the daemon's `--privacy` write it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Generic => "generic",
            Self::Excerpt => "excerpt",
        }
    }
}

/// How much a Live Activity says about its chat. A computer and each phone
/// choose for themselves, and the more private choice wins.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ActivityDetail {
    /// The chat's name and current step; [`Privacy`] decides about the rest.
    #[default]
    Detailed,
    /// The agent and what it is doing in general, nothing about the chat.
    Generic,
}

impl ActivityDetail {
    /// As the config file and the daemon's `--live-activities` write it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Detailed => "detailed",
            Self::Generic => "generic",
        }
    }

    pub const fn is_detailed(&self) -> bool {
        matches!(self, Self::Detailed)
    }

    /// The more private of two choices.
    pub const fn stricter(self, other: Self) -> Self {
        match (self, other) {
            (Self::Detailed, Self::Detailed) => Self::Detailed,
            _ => Self::Generic,
        }
    }
}

/// One change to the `[remote]` table, from Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Bind(Bind),
    Certificate(Certificate),
    DeviceIdleDays(u16),
    Enabled(bool),
    KeepRunning(bool),
    LiveActivities(ActivityDetail),
    Notifications(Privacy),
    Port(u16),
    Presence(bool),
    /// Whether iPhone pushes go through the push relay
    /// (`push.sheprd.org`), the only way they leave a computer.
    PushRelay(bool),
    /// The whole list, as Settings shows it after adding or removing one;
    /// each keeps its label.
    Relays(Vec<Relay>),
    /// Whether the web app is served through the first relay as a web
    /// share.
    WebShare(bool),
}

impl Edit {
    /// The key and value the edit writes, or why it may not.
    pub fn entry(self) -> Result<(&'static str, toml_edit::Value), Error> {
        Ok(match self {
            Self::Bind(bind) => ("bind", bind.to_string().into()),
            Self::Certificate(Certificate::Own) => ("certificate", "own".into()),
            Self::Certificate(Certificate::Files { cert, key }) => {
                let text = |which, path: PathBuf| {
                    path.is_absolute()
                        .then(|| path.to_str().map(str::to_owned))
                        .flatten()
                        .ok_or(Error::CertificatePath { which })
                };
                let mut table = toml_edit::InlineTable::new();
                table.insert("cert", text("cert", cert)?.into());
                table.insert("key", text("key", key)?.into());
                ("certificate", toml_edit::Value::InlineTable(table))
            }
            Self::DeviceIdleDays(days) => {
                if !IDLE_DAYS.contains(&days) {
                    return Err(Error::IdleDays);
                }
                ("device_idle_days", i64::from(days).into())
            }
            Self::Enabled(enabled) => ("enabled", enabled.into()),
            Self::KeepRunning(keep) => ("keep_running", keep.into()),
            Self::LiveActivities(detail) => ("live_activities", detail.name().into()),
            Self::Notifications(privacy) => ("notifications", privacy.name().into()),
            Self::Port(0) => return Err(Error::Port),
            Self::Port(port) => ("port", i64::from(port).into()),
            Self::Presence(on) => ("presence", on.into()),
            Self::PushRelay(on) => ("push_relay", on.into()),
            Self::WebShare(on) => ("web_share", on.into()),
            Self::Relays(relays) => {
                // Written as the daemon names them, each once, so the
                // list matches the relays its status reports.
                // A relay named twice keeps its first place and the label
                // the daemon goes by: the last one given.
                // A pin given for either is kept, the last one winning.
                let mut merged: Vec<Relay> = Vec::new();
                for Relay {
                    endpoint,
                    label,
                    pin,
                } in relays
                {
                    let address = relay_address(&endpoint)?;
                    label.check().map_err(|source| Error::RelayLabel {
                        relay: address.clone(),
                        source,
                    })?;
                    match merged.iter_mut().find(|kept| kept.endpoint == address) {
                        Some(kept) => {
                            if !label.is_empty() {
                                kept.label = label;
                            }
                            if pin.is_some() {
                                kept.pin = pin;
                            }
                        }
                        None => merged.push(Relay {
                            endpoint: address,
                            label,
                            pin,
                        }),
                    }
                }
                let listed = merged.into_iter().map(relay_value).collect();
                ("relays", toml_edit::Value::Array(listed))
            }
        })
    }
}

/// A relay as the config file writes it: its address alone, or a table
/// with its label and pin.
fn relay_value(
    Relay {
        endpoint,
        label,
        pin,
    }: Relay,
) -> toml_edit::Value {
    if label.is_empty() && pin.is_none() {
        return endpoint.into();
    }
    let mut table = toml_edit::InlineTable::new();
    table.insert("endpoint", endpoint.into());
    if let Some(name) = label.name {
        table.insert("name", name.into());
    }
    if let Some(description) = label.description {
        table.insert("description", description.into());
    }
    if !label.tags.is_empty() {
        table.insert(
            "tags",
            label.tags.iter().collect::<toml_edit::Array>().into(),
        );
    }
    if let Some(pin) = pin {
        table.insert("pin", sheprd_relay::endpoint::encode_pin(&pin).into());
    }
    toml_edit::Value::InlineTable(table)
}

/// A relay's address as the daemon names it in its status and saves it:
/// what was typed, trimmed, without the trailing slash of an empty path.
/// Refuses what is not a relay address, as [`RemoteConfig::check`] does.
pub fn relay_address(text: &str) -> Result<String, Error> {
    let text = text.trim();
    sheprd_relay::Endpoint::parse(text)
        .map(|endpoint| endpoint.to_string())
        .map_err(|source| Error::Relay {
            relay: text.to_owned(),
            source,
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
