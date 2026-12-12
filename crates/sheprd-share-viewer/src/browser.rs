//! The worker's `wasm_bindgen` face of [`crate::guest`]. Errors reach the
//! worker as three strings only: `"version"`, `"closed"`, and `"invalid"`.
use crate::{Error, guest};
use sheprd_chat_protocol::sharing::MAX_RESPONSE_BYTES;
use wasm_bindgen::prelude::*;

type Result<T> = std::result::Result<T, JsError>;

fn js(error: Error) -> JsError {
    JsError::new(match error {
        Error::Version => "version",
        Error::Closed => "closed",
        _ => "invalid",
    })
}

fn invalid(_: impl std::fmt::Debug) -> JsError {
    JsError::new("invalid")
}

/// The id to fetch a short link's sealed invitation by, from the relay's
/// `/v1/invitation/{id}`, or nothing for a long link. The secret itself
/// never leaves this worker.
#[wasm_bindgen(js_name = invitationId)]
pub fn invitation_id(fragment: &str) -> Option<String> {
    guest::invitation_id(fragment)
}

/// The id to fetch a static snapshot by, from the relay's `/v1/snapshot/{id}`,
/// or nothing when `fragment` is not a static snapshot link. The secret never
/// leaves this worker.
#[wasm_bindgen(js_name = staticId)]
pub fn static_id(fragment: &str) -> Option<String> {
    guest::static_id(fragment)
}

/// Opens and validates an encrypted static snapshot against `landing` and the
/// secret in `fragment`. Returns the validated snapshot JSON for the viewer.
#[wasm_bindgen(js_name = openStatic)]
pub fn open_static(landing: &str, fragment: &str, sealed_bytes: &[u8]) -> Result<String> {
    let snapshot = guest::open_static(landing, fragment, sealed_bytes).map_err(js)?;
    serde_json::to_string(&snapshot).map_err(invalid)
}

/// An agent's reply as the page draws it ([`crate::rich`]), as JSON.
#[wasm_bindgen(js_name = richText)]
pub fn rich_text(text: &str) -> Result<String> {
    if text.len() > MAX_RESPONSE_BYTES {
        return Err(invalid(()));
    }
    serde_json::to_string(&crate::rich::read(text)).map_err(invalid)
}

#[wasm_bindgen]
pub struct Guest(guest::Guest);

#[wasm_bindgen]
impl Guest {
    /// `sealed` is what the relay holds for a short link's fragment.
    #[wasm_bindgen(constructor)]
    pub fn new(landing: &str, fragment: &str, sealed: Option<Vec<u8>>) -> Result<Guest> {
        guest::Guest::new(landing, fragment, sealed)
            .map(Self)
            .map_err(js)
    }

    pub fn expiry(&self) -> u64 {
        self.0.expiry()
    }

    pub fn url(&self) -> String {
        self.0.relay().dial(self.0.route()).to_string()
    }

    pub fn hello(&self, challenge: &str, enrollment: bool) -> Result<String> {
        self.0.hello(challenge, enrollment).map_err(js)
    }

    pub fn begin(&mut self) -> Result<Vec<u8>> {
        self.0.begin().map_err(js)
    }

    pub fn admit(&mut self, answer: &[u8], enrollment: bool) -> Result<Vec<u8>> {
        self.0.admit(answer, enrollment).map_err(js)
    }

    pub fn read(&mut self) -> Result<Vec<u8>> {
        self.0.read().map_err(js)
    }

    /// A request for the entries before the oldest one shown, or nothing
    /// before the first view or when it holds no entries.
    pub fn older(&mut self) -> Result<Option<Vec<u8>>> {
        self.0.older().map_err(js)
    }

    /// The epoch of the IDs shown. A new one replaces every entry shown.
    pub fn epoch(&self) -> Option<String> {
        self.0.cursor().map(|cursor| cursor.epoch.to_string())
    }

    /// `{"entries":[...],"more":bool}` for the last page received, once.
    pub fn take_page(&mut self) -> Option<String> {
        let page = self.0.take_page()?;
        serde_json::to_string(&serde_json::json!({
            "entries": page.entries,
            "more": page.more,
        }))
        .ok()
    }

    pub fn open(&mut self, bytes: &[u8]) -> Result<Vec<u8>> {
        self.0.open(bytes).map_err(js)
    }

    pub fn update(&mut self, bytes: &[u8]) -> Result<Option<String>> {
        if !self.0.update(bytes).map_err(js)? {
            return Ok(None);
        }
        let json = serde_json::to_string(self.0.transcript()).map_err(invalid)?;
        if json.len() > MAX_RESPONSE_BYTES {
            return Err(invalid(()));
        }
        Ok(Some(json))
    }
}
