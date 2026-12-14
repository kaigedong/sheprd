//! The contract with Sheprd Agent, spoken by both `macos/sheprd-machine-agent/`
//! and `linux/sheprd-machine-agent/`: JSON requests and replies, each
//! prefixed by a 4-byte big-endian length. The caller owns the transport.

mod error;
mod framing;

use base64::Engine as _;
pub use error::{Error, Result};
pub use framing::{MAX_REPLY, PORT, exchange, exchange_with_auth, read_reply};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::time::Duration;

/// The most text `machine type` posts at once.
pub const MAX_MACHINE_TYPE_CHARS: usize = 4096;
/// The pause Sheprd Agent takes after each character it types, so apps see
/// them in order.
pub const MACHINE_TYPE_GAP_MS: u64 = 8;
/// How long the longest `machine type` takes in the guest.
pub const MACHINE_TYPE_SECONDS: u64 =
    (MAX_MACHINE_TYPE_CHARS as u64 * MACHINE_TYPE_GAP_MS).div_ceil(1000);

/// Which mouse button a guest click presses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineButton {
    #[default]
    Left,
    Right,
}

/// A key held while `machine key` presses another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineModifier {
    // keep-sorted start
    Cmd,
    Control,
    Fn,
    Option,
    Shift,
    // keep-sorted end
}

impl MachineModifier {
    /// The modifier as a key combination spells it: `cmd` in `cmd+q`.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "cmd" | "command" => Self::Cmd,
            "control" | "ctrl" => Self::Control,
            "fn" => Self::Fn,
            "option" | "alt" | "opt" => Self::Option,
            "shift" => Self::Shift,
            _ => return None,
        })
    }
}

/// OS-neutral capabilities reported by a guest agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCapabilities {
    pub exec: bool,
    pub screenshot: bool,
    pub pointer: bool,
    pub keyboard: bool,
    pub text: bool,
    pub desktop_ready: bool,
}

impl AgentCapabilities {
    /// Derives common capabilities from legacy macOS permission booleans when
    /// talking to an older macOS guest agent.
    pub const fn from_macos_permissions(accessibility: bool, screen_recording: bool) -> Self {
        Self {
            exec: true,
            screenshot: screen_recording,
            pointer: accessibility,
            keyboard: accessibility,
            text: accessibility,
            desktop_ready: true,
        }
    }
}

/// Maximum accepted screenshot width or height in pixels.
const MAX_PNG_DIMENSION: u32 = 16_384;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Hello,
    Exec {
        argv: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        timeout_ms: u64,
    },
    Screenshot,
    Frame {
        width: u32,
        quality: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        since: Option<String>,
    },
    Stream {
        width: u32,
        quality: u8,
        max_fps: u8,
    },
    Click {
        x: u32,
        y: u32,
        button: MachineButton,
        count: u8,
    },
    Type {
        text: String,
    },
    Key {
        key: String,
        modifiers: Vec<MachineModifier>,
    },
}

impl Request {
    /// How long the agent may take to post this input: its own typing, after
    /// any typing already under way, as it posts one request's input at a time.
    pub fn posting_time(&self) -> Duration {
        let characters = match self {
            Request::Type { text } => text.chars().count(),
            _ => 0,
        };
        let gap = Duration::from_millis(MACHINE_TYPE_GAP_MS);
        gap.saturating_mul(u32::try_from(characters).unwrap_or(u32::MAX))
            + Duration::from_secs(MACHINE_TYPE_SECONDS)
    }
}

/// Why the agent did not do what it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// macOS does not let it post input yet.
    Accessibility,
    /// macOS does not let it see the screen yet.
    ScreenRecording,
    /// The guest's graphical desktop session is not ready yet.
    NotReady,
    /// The guest does not support the requested operation or permission.
    Unsupported,
    Invalid,
    Failed,
}

#[derive(Deserialize)]
struct Envelope {
    ok: bool,
    #[serde(default)]
    error: Option<Refusal>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Hello {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    #[serde(default)]
    pub accessibility: bool,
    #[serde(default)]
    pub screen_recording: bool,
    #[serde(default)]
    pub capabilities: Option<AgentCapabilities>,
}

impl Hello {
    /// Whether input and screen capture are ready, in that order.
    pub fn permissions(&self) -> (bool, bool) {
        let caps = self.effective_capabilities();
        let input = self.accessibility
            || (caps.desktop_ready && caps.pointer && caps.keyboard && caps.text);
        let screen = self.screen_recording || (caps.desktop_ready && caps.screenshot);
        (input, screen)
    }

    /// Common capabilities reported by the agent, falling back to legacy macOS
    /// permission booleans when talking to an older macOS guest agent.
    pub fn effective_capabilities(&self) -> AgentCapabilities {
        self.capabilities.unwrap_or_else(|| {
            AgentCapabilities::from_macos_permissions(self.accessibility, self.screen_recording)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Exec {
    /// The exit code; none when a signal ended the command.
    #[serde(default)]
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub timed_out: bool,
}

impl Exec {
    /// Keep the last whole characters of each stream within its byte budget.
    pub fn limit_output(&mut self, stdout_bytes: usize, stderr_bytes: usize) {
        self.truncated |= tail(&mut self.stdout, stdout_bytes);
        self.truncated |= tail(&mut self.stderr, stderr_bytes);
    }
}

#[derive(Debug, Deserialize)]
pub struct Picture {
    pub png: String,
    pub width: u32,
    pub height: u32,
}

impl Picture {
    /// Decode the screenshot and check its header against the declared size.
    /// This does not decode pixels or verify the complete PNG.
    pub fn decode_png(&self) -> Result<Vec<u8>> {
        let png = base64::engine::general_purpose::STANDARD
            .decode(&self.png)
            .map_err(Error::Picture)?;
        if png_size(&png) != Some((self.width, self.height)) {
            return Err(Error::NotPng);
        }
        Ok(png)
    }
}

#[derive(Debug, Deserialize)]
pub struct FrameReply {
    pub hash: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub jpeg: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct StreamReply {
    #[serde(default)]
    pub stream: bool,
    pub width: u32,
    pub height: u32,
}

/// Nothing beyond `ok`.
#[derive(Debug, Deserialize)]
pub struct Done {}

/// The reply in `body`, or the agent's refusal.
pub fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T> {
    // Serde also accepts positional arrays for structs. Only objects carry an ok field.
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(Error::InvalidEnvelope);
    }
    let envelope: Envelope = serde_json::from_slice(body).map_err(Error::Reply)?;
    envelope.check()?;
    serde_json::from_slice(body).map_err(Error::Reply)
}

/// Checks an already parsed reply and moves its payload (including base64 strings) into T.
pub fn parse_value<T: DeserializeOwned>(value: serde_json::Value) -> Result<T> {
    if !value.is_object() {
        return Err(Error::InvalidEnvelope);
    }
    Envelope::deserialize(&value)
        .map_err(Error::Reply)?
        .check()?;
    serde_json::from_value(value).map_err(Error::Reply)
}

impl Envelope {
    fn check(self) -> Result<()> {
        if self.ok {
            return Ok(());
        }
        Err(Error::Refused {
            refusal: self.error.unwrap_or(Refusal::Failed),
            message: self.message.unwrap_or_default(),
        })
    }
}

/// A PNG's size in pixels, from its header, or `None` if `bytes` do not
/// start as a PNG does: the signature, then the IHDR chunk.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    let header = bytes.get(..24)?;
    if &header[..8] != SIGNATURE
        || header[8..12] != 13_u32.to_be_bytes()
        || &header[12..16] != b"IHDR"
    {
        return None;
    }
    let number = |at: usize| Some(u32::from_be_bytes(header.get(at..at + 4)?.try_into().ok()?));
    let (width, height) = (number(16)?, number(20)?);
    if width == 0 || height == 0 || width > MAX_PNG_DIMENSION || height > MAX_PNG_DIMENSION {
        return None;
    }
    Some((width, height))
}

fn tail(text: &mut String, limit: usize) -> bool {
    if text.len() <= limit {
        return false;
    }
    text.drain(..text.ceil_char_boundary(text.len() - limit));
    true
}
