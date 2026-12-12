//! The attach wire between the `herdr-acp` chat program and its clients.
#![doc = include_str!("../README.md")]

pub mod action_button;
pub mod agent_manage;
mod agents;
pub mod assist;
pub mod auth;
pub mod brief;
mod change;
pub mod component;
mod delta;
pub mod directive;
pub mod display;
mod draft;
mod endpoint;
mod error;
pub mod excerpt;
pub mod find;
mod frame;
mod guest;
pub mod handoff;
mod harnesses;
pub mod inventory;
mod media;
mod model;
pub mod mux;
pub mod naming;
pub mod next_step;
mod origin;
pub mod outline;
pub mod picks;
mod private;
pub mod rail;
pub mod restore;
pub mod screen;
mod settings;
pub mod sharing;
pub mod shortcut_hint;
pub mod thread;
mod wire;
pub mod worktree_rail;

pub use agent_manage::{
    AgentInstallStage, AgentInstallStatus, MAX_AGENT_DETAIL_BYTES, MAX_AUTH_CODE_BYTES,
    ManagedAgent, ManagedAgentsStatus, StartAgentAuthRequest, SubmitAgentAuthRequest,
};
pub use agents::{Agent, PI_PROGRAM_ENV, PiProgram, UnknownAgent};
pub use auth::{AuthMethodKind, AuthOption, AuthPrompt, AuthState};
pub use brief::{Brief, MAX_BRIEFS};
pub use change::Change;
pub use delta::{DeltaSnapshot, TranscriptMeta};
pub use draft::{Draft, DraftSync, EditorId};
pub use endpoint::{
    AGENT_CHAT_ENV, ENDPOINT_ENV, EndpointId, TOKEN, endpoint_address, endpoint_dir,
    endpoint_dir_with, endpoint_path,
};
pub use error::{Error, Result};
pub use frame::{
    MAX_FRAME_SIZE, encode_frame, encode_frame_into, read_frame, write_frame, write_frame_buffered,
};
pub use guest::{
    GUEST_ALLOW, GUEST_DENY, Guest, GuestPrompt, MAX_GUEST_NAME, MAX_GUEST_PROMPT_SIZE,
    MAX_GUEST_TOOL, MAX_GUESTS_WAITING, shows_as_written,
};
pub use harnesses::Harnesses;
pub use inventory::{AgentInfo, HostAgents, MAX_INVENTORY_BYTES};
pub use media::{
    Author, Image, ImageType, MAX_CAPTION, MAX_IMAGE_DATA, MEDIA_ID_LEN, sha256_hex, valid_media_id,
};
pub use model::*;
pub use origin::{Device, Origin, SPOKEN_TAG, Via, note_is_spoken};
pub use outline::{OutlineGap, OutlineTurn};
pub use rail::{
    MAX_RAIL_PANELS, MAX_WORKTREE_RAIL_PANELS, RailAction, RailBadge, RailButton, RailCell,
    RailCheckItem, RailComponent, RailError, RailKvRow, RailListItem, RailLogLine, RailMetric,
    RailPanel, RailProgress, RailScope, RailSegment, RailSource, RailStat, RailTone, RailWhen,
    WorktreeRailPanel,
};
pub use settings::{MAX_SETTINGS, SETTINGS_ENV, Setting, Settings};
pub use shortcut_hint::ShortcutHint;
pub use wire::*;

#[cfg(test)]
mod tests;
