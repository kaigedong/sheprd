//! A phone's way to share one of this computer's chats read-only, as the
//! desktop's Share this session dialog does (`docs/session-sharing/`):
//!
//! - `GET /api/v2/chat/{pane}/share`: available relays, the selected
//!   relay's snapshot limit (optional `?relay=`), and the chat's active shares.
//! - `POST /api/v2/chat/{pane}/share/preview`: exactly what a guest would
//!   see under a policy, with the link-preview card when one is asked for.
//! - `POST /api/v2/chat/{pane}/share`: creates the share and returns its
//!   one-time link.
//! - `POST /api/v2/shares/{share}/stop`: ends a share and every link to it.
//!
//! The same host service answers the desktop's control socket, so a phone
//! gets the same filter, limits, and relay choice. Nothing starts until the
//! person confirms creating a share.

use super::{ApiError, Device, Shared};
use crate::{
    control::sharing::{
        ShareCard, ShareCreated, ShareHistory, ShareMode, SharePreview, ShareSummary,
    },
    sharing::{
        MAX_LIFETIME, ShareId,
        service::{CreateRequest, Policy, Service, ServiceError},
    },
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sheprd_relay::{Endpoint, wire::MAX_STATIC_SHARE_SECS};
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

/// The shortest link a phone may ask for, so a typo cannot make a link that
/// ends before it is sent.
const MIN_LIFETIME: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("session sharing is not available on this computer")]
    Unavailable,
    #[error(transparent)]
    Service(#[from] ServiceError),
    #[error("the preview could not be drawn")]
    Join,
}

impl Error {
    pub(super) fn status(&self) -> StatusCode {
        match self {
            Self::Unavailable
            | Self::Service(
                ServiceError::NoRelays
                | ServiceError::NotReady
                | ServiceError::StaticUnsupported
                | ServiceError::StaticLimitReached
                | ServiceError::EmptySnapshot,
            ) => StatusCode::CONFLICT,
            Self::Service(ServiceError::UnknownChat(_) | ServiceError::UnknownShare) => {
                StatusCode::NOT_FOUND
            }
            Self::Service(
                ServiceError::Relay(_)
                | ServiceError::RemoteAttach(_)
                | ServiceError::StaticDeleteFailed { .. },
            ) => StatusCode::BAD_GATEWAY,
            Self::Service(ServiceError::Sharing(_) | ServiceError::StaticSaveFailed(_))
            | Self::Join => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct Selection {
    relay: Option<Endpoint>,
}

/// What the share sheet opens with.
#[derive(Debug, Serialize)]
pub(super) struct Overview {
    /// Trusted HTTPS destinations, default first.
    relays: Vec<Endpoint>,
    /// The requested relay (or default), absent if no longer available.
    relay: Option<Endpoint>,
    /// Longest static snapshot lifetime (seconds) the selected relay supports,
    /// or `None` when static shares are unavailable on that relay.
    #[serde(skip_serializing_if = "Option::is_none")]
    static_share_max_secs: Option<u32>,
    /// This chat's shares, newest first.
    active: Vec<ShareSummary>,
}

/// A guest's view, as the person chooses it.
#[derive(Debug, Deserialize)]
pub(super) struct Choice {
    /// Older clients leave relay selection to the host.
    relay: Option<String>,
    #[serde(default)]
    mode: ShareMode,
    #[serde(default)]
    history: ShareHistory,
    #[serde(default)]
    include_tools: bool,
    #[serde(default)]
    card: ShareCard,
    /// How long the link lasts.
    lifetime_secs: u64,
    /// The previewed card to publish, from [`SharePreview::card`]; without
    /// it the link has no image.
    #[serde(default)]
    card_token: Option<String>,
}

impl Choice {
    fn create_request<'a>(&'a self, pane: &'a str) -> CreateRequest<'a> {
        CreateRequest {
            pane,
            endpoint: None,
            mode: self.mode,
            history: self.history,
            include_tools: self.include_tools,
            card: self.card,
            card_token: self.card_token.as_deref(),
            lifetime: self.lifetime(),
            relay: self.relay.as_deref(),
            source: None,
        }
    }

    fn policy(&self) -> Policy {
        Policy {
            mode: self.mode,
            history: self.history,
            include_tools: self.include_tools,
            card: self.card,
        }
    }

    fn lifetime(&self) -> Duration {
        let max = match self.mode {
            ShareMode::Live => MAX_LIFETIME,
            ShareMode::Static => Duration::from_secs(u64::from(MAX_STATIC_SHARE_SECS)),
        };
        Duration::from_secs(self.lifetime_secs).clamp(MIN_LIFETIME, max)
    }
}

fn service(state: &Shared) -> Result<&Arc<Service>, ApiError> {
    state
        .sharing
        .as_ref()
        .ok_or(ApiError::Share(Error::Unavailable))
}

pub(super) async fn overview(
    State(state): State<Shared>,
    _device: Device,
    Path(pane): Path<String>,
    Query(selection): Query<Selection>,
) -> Result<Json<Overview>, ApiError> {
    let sharing = service(&state)?;
    let mut active: Vec<ShareSummary> = sharing
        .list()
        .into_iter()
        .filter(|share| share.pane == pane)
        .collect();
    active.sort_by_key(|share| std::cmp::Reverse(share.created_ms));
    let relays = state
        .relay
        .as_deref()
        .map(crate::relay::Relays::share_relays)
        .unwrap_or_default();
    // Probe only the selected endpoint, even on hosts with many relays.
    let relay = match selection.relay {
        Some(requested) => relays.contains(&requested).then_some(requested),
        None => relays.first().cloned(),
    };
    let static_share_max_secs = match (state.relay.as_deref(), relay.as_ref()) {
        (Some(relays), Some(endpoint)) => relays.fetch_static_max(endpoint).await,
        _ => None,
    };
    Ok(Json(Overview {
        relays,
        relay,
        static_share_max_secs,
        active,
    }))
}

pub(super) async fn preview(
    State(state): State<Shared>,
    _device: Device,
    Path(pane): Path<String>,
    Json(choice): Json<Choice>,
) -> Result<Json<SharePreview>, ApiError> {
    let sharing = Arc::clone(service(&state)?);
    let expires_ms = super::now_ms()
        .saturating_add(u64::try_from(choice.lifetime().as_millis()).unwrap_or(u64::MAX));
    // Drawing a card takes a moment; it runs off the server's threads.
    let preview = tokio::task::spawn_blocking(move || {
        sharing.preview(&state.hub, &pane, None, choice.policy(), Some(expires_ms))
    })
    .await
    .map_err(|_| Error::Join)?
    .map_err(Error::from)?;
    Ok(Json(preview))
}

pub(super) async fn create(
    State(state): State<Shared>,
    _device: Device,
    Path(pane): Path<String>,
    Json(choice): Json<Choice>,
) -> Result<Json<ShareCreated>, ApiError> {
    let sharing = service(&state)?;
    let created = sharing
        .create(
            &state.hub,
            state.relay.as_deref(),
            choice.create_request(&pane),
        )
        .await
        .map_err(Error::from)?;
    tracing::info!(share = %created.share.share, pane = %pane, "a phone shared a chat");
    Ok(Json(created))
}

pub(super) async fn stop(
    State(state): State<Shared>,
    _device: Device,
    Path(share): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    service(&state)?
        .revoke(state.relay.as_deref(), ShareId(share), None)
        .await
        .map_err(Error::from)?;
    Ok(Json(json!({})))
}

#[cfg(test)]
mod tests;
