//! The push tokens one device registers: its app's push-to-start token,
//! which starts an activity while the app is closed, one token per
//! activity it shows, which updates and ends it, and its alert token with
//! the key sealed alerts are opened with. Each may be a push relay handle
//! instead of a token ([`Recipient`]). The device store keeps a
//! [`Registration`] as opaque JSON, as it keeps a Web Push subscription.
//!
//! `POST /api/apns` takes the same shape:
//!
//! ```json
//! { "push_to_start": "80a1…", "activities": [{ "pane": "w1-p3", "token": "5c3e…" }],
//!   "alert": "9f02…", "notify_key": "BHk3…", "activity_detail": "generic" }
//! ```
//!
//! A missing `push_to_start`, `alert`, or `notify_key` keeps what the device
//! registered before. An explicit `null` for `push_to_start` or `alert`
//! clears it ([`Update`]): the app sends that when its push relay is turned
//! off, so the computer stops pushing through the handles it held even when
//! the phone could not revoke them at the push relay. Older daemons read
//! `null` as missing, and older apps never send it.
//!
//! The app sends `activity_detail` only when the phone keeps its activities
//! generic, so a phone on the default still registers with older daemons,
//! which refuse a key they do not know. Through the relay, each token is a
//! handle object instead (`recipient`), and `notify_key` is also what Live
//! Activity content is sealed to.

use super::{Error, Recipient, Result, recipient::Handle};
use crate::app::config::ActivityDetail;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::PublicKey;
use serde::{Deserialize, Serialize};

/// The most activities one device registers; iOS shows only a few at once.
pub(crate) const MAX_ACTIVITIES: usize = 32;
const MAX_PANE: usize = 128;

/// The P-256 key-agreement key alerts are sealed to (`seal`), as the app
/// sends it: base64url without padding of the 65-byte uncompressed point.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) struct NotifyKey {
    encoded: String,
    key: PublicKey,
}

impl NotifyKey {
    pub(crate) fn parse(encoded: &str) -> Result<Self> {
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded.trim())
            .map_err(|_| Error::NotifyKey)?;
        if bytes.len() != 65 {
            return Err(Error::NotifyKey);
        }
        let key = PublicKey::from_sec1_bytes(&bytes).map_err(|_| Error::NotifyKey)?;
        Ok(Self {
            encoded: URL_SAFE_NO_PAD.encode(&bytes),
            key,
        })
    }

    pub(crate) fn key(&self) -> &PublicKey {
        &self.key
    }
}

impl TryFrom<String> for NotifyKey {
    type Error = Error;

    fn try_from(encoded: String) -> Result<Self> {
        Self::parse(&encoded)
    }
}

impl From<NotifyKey> for String {
    fn from(key: NotifyKey) -> Self {
        key.encoded
    }
}

/// The token or handle that updates the activity for the chat in `pane`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ActivityToken {
    pub(crate) pane: String,
    pub(crate) token: Recipient,
}

/// Everything one device registered.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Registration {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) single_activity: bool,
    /// This phone opted into workspace pull request alerts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) pr_ready: bool,
    /// Changes when the phone ends all cards (for example on entering Private).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) activity_epoch: Option<uuid::Uuid>,
    #[serde(default)]
    pub(crate) activities: Vec<ActivityToken>,
    /// How much this phone's activities may say.
    #[serde(default, skip_serializing_if = "ActivityDetail::is_detailed")]
    pub(crate) activity_detail: ActivityDetail,
    /// The app's own device token, for alerts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) alert: Option<Recipient>,
    /// The key alerts to `alert` are sealed to, and through the relay,
    /// Live Activity content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) notify_key: Option<NotifyKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) push_to_start: Option<Recipient>,
}

impl Registration {
    /// Reads a `POST /api/apns` body, checking its bounds, without what it
    /// clears ([`Update::parse`] keeps that).
    #[cfg(test)]
    pub(crate) fn parse(body: &[u8]) -> Result<Self> {
        Update::parse(body).map(|update| update.registration)
    }

    /// Reads what the device store kept; anything unreadable is nothing.
    pub(crate) fn from_stored(value: Option<&serde_json::Value>) -> Self {
        value
            .and_then(|value| Self::deserialize(value).ok())
            .filter(|registration| registration.check().is_ok())
            .unwrap_or_default()
    }

    /// The JSON the device store keeps, or `None` when nothing is left.
    pub(crate) fn to_stored(&self) -> Result<Option<serde_json::Value>> {
        if self.is_empty() {
            return Ok(None);
        }
        Ok(Some(serde_json::to_value(self)?))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.push_to_start.is_none()
            && self.activities.is_empty()
            && self.alert.is_none()
            && self.notify_key.is_none()
    }

    /// Where sealed alerts go: the alert token and the key to seal to,
    /// once the device registered both.
    pub(crate) fn alerts(&self) -> Option<(&Recipient, &PublicKey)> {
        Some((self.alert.as_ref()?, self.notify_key.as_ref()?.key()))
    }

    /// Every relay handle this registration holds, each once: what
    /// unpairing the device revokes at the relay. Plain tokens are left
    /// out: nothing is ever sent to them.
    pub(crate) fn handles(&self) -> Vec<Handle> {
        let mut handles: Vec<Handle> = Vec::new();
        let recipients = self
            .push_to_start
            .iter()
            .chain(&self.alert)
            .chain(self.activities.iter().map(|activity| &activity.token));
        for recipient in recipients {
            if let Recipient::Handle(handle) = recipient
                && !handles.contains(handle)
            {
                handles.push(handle.clone());
            }
        }
        handles
    }

    fn check(&self) -> Result<()> {
        if self.activities.len() > MAX_ACTIVITIES {
            return Err(Error::TooManyActivities {
                len: self.activities.len(),
            });
        }
        let valid_pane = |pane: &str| {
            (1..=MAX_PANE).contains(&pane.chars().count()) && !pane.chars().any(char::is_control)
        };
        if !self
            .activities
            .iter()
            .all(|activity| valid_pane(&activity.pane))
        {
            return Err(Error::Pane);
        }
        Ok(())
    }

    /// Applies what the app sent: a push-to-start token, an alert token,
    /// or a notify key replaces the old one when present, and the activity
    /// list and detail replace the old ones, since the app sends every
    /// activity it still shows and its current choice. A later token for one
    /// pane wins over an earlier one.
    pub(crate) fn merge(&mut self, update: Self) {
        self.activity_detail = update.activity_detail;
        if update.push_to_start.is_some() {
            self.push_to_start = update.push_to_start;
        }
        if update.alert.is_some() {
            self.alert = update.alert;
        }
        if update.notify_key.is_some() {
            self.notify_key = update.notify_key;
        }
        self.activities.clear();
        for activity in update.activities.into_iter().rev() {
            if !self
                .activities
                .iter()
                .any(|kept| kept.pane == activity.pane)
            {
                self.activities.push(activity);
            }
        }
        self.activities.reverse();
    }

    /// Applies a `POST /api/apns` body: [`Self::merge`], then drops the
    /// recipients it cleared with an explicit `null`.
    pub(crate) fn apply(&mut self, update: Update) {
        self.merge(update.registration);
        if update.clears_push_to_start {
            self.push_to_start = None;
        }
        if update.clears_alert {
            self.alert = None;
        }
    }

    /// The token for the chat in `pane`'s activity.
    pub(crate) fn activity(&self, pane: &str) -> Option<&Recipient> {
        self.activities
            .iter()
            .find(|activity| activity.pane == pane)
            .map(|activity| &activity.token)
    }

    /// Forgets `token` after APNs or the relay called it gone; `true` when
    /// it was there.
    pub(crate) fn forget(&mut self, token: &Recipient) -> bool {
        let before = self.activities.len();
        self.activities.retain(|activity| &activity.token != token);
        let mut forgot = self.activities.len() != before;
        if self.push_to_start.as_ref() == Some(token) {
            self.push_to_start = None;
            forgot = true;
        }
        if self.alert.as_ref() == Some(token) {
            self.alert = None;
            forgot = true;
        }
        forgot
    }

    /// Forgets the activity of a chat whose turn ended.
    pub(crate) fn end(&mut self, pane: &str) -> bool {
        let before = self.activities.len();
        self.activities.retain(|activity| activity.pane != pane);
        self.activities.len() != before
    }
}

/// A `POST /api/apns` body: what it registers, and which recipients it
/// clears with an explicit `null` rather than leaving out.
#[derive(Debug)]
pub(crate) struct Update {
    registration: Registration,
    clears_alert: bool,
    clears_push_to_start: bool,
}

impl Update {
    /// Reads a `POST /api/apns` body, checking its bounds.
    pub(crate) fn parse(body: &[u8]) -> Result<Self> {
        let object: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(body)?;
        let cleared = |key: &str| object.get(key).is_some_and(serde_json::Value::is_null);
        let (clears_alert, clears_push_to_start) = (cleared("alert"), cleared("push_to_start"));
        let registration = Registration::deserialize(serde_json::Value::Object(object))?;
        registration.check()?;
        Ok(Self {
            registration,
            clears_alert,
            clears_push_to_start,
        })
    }
}
