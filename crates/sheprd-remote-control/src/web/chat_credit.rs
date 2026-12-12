//! `POST /api/v2/chat/{pane}/credit`: one chat's plan credit for the phones,
//! as the desktop composer shows it (`sheprd_traces::credit::chat`): what a
//! prompt costs at the chat's model and thinking level, what the chat and
//! the last hour used, each other choice's factor, and a lighter or
//! stronger model for the draft. The draft travels in the body, never the
//! URL, as it is the person's unsent words. The answer is `null` while
//! nothing is known about the chat's model.
//!
//! The estimate learns from two weeks of this computer's replies and plan
//! reads, so one is kept for [`FRESH`] and shared by every phone and chat.

use super::{ApiError, Device, Shared};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use sheprd_chat_protocol::{OptionCategory, OptionKind, Status, Transcript};
use sheprd_traces::{
    Store,
    credit::{
        Ledger,
        chat::{self, ChatCredit, Setting},
        estimate::Estimate,
    },
};
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// How long a learned estimate is shown before it is learned again.
const FRESH: Duration = Duration::from_secs(2 * 60);
/// The longest draft read for a suggestion, in bytes; longer is deep work
/// anyway.
pub(super) const MAX_DRAFT: usize = 16 * 1024;
/// The largest body: a [`MAX_DRAFT`] draft with every byte escaped as JSON's
/// six-byte `\u00XX`, and room for the rest of the object. The decoded
/// draft is checked against [`MAX_DRAFT`] itself.
pub(super) const MAX_BODY: usize = MAX_DRAFT * 6 + 1024;

static LEARNED: Mutex<Option<(Instant, Arc<Estimate>)>> = Mutex::new(None);

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("draft is longer than {MAX_DRAFT} bytes")]
    Draft,
    #[error("no state directory for the traces index")]
    NoIndex,
    #[error("could not learn plan credit: {0}")]
    Read(#[from] sheprd_traces::Error),
    #[error("learning plan credit stopped")]
    Stopped,
}

impl Error {
    pub(super) fn status(&self) -> StatusCode {
        match self {
            Self::Draft => StatusCode::PAYLOAD_TOO_LARGE,
            Self::NoIndex | Self::Read(_) | Self::Stopped => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct Request {
    #[serde(default)]
    draft: String,
}

pub(super) async fn post(
    State(state): State<Shared>,
    _device: Device,
    Path(pane): Path<String>,
    Json(request): Json<Request>,
) -> Result<Json<Option<ChatCredit>>, ApiError> {
    if request.draft.len() > MAX_DRAFT {
        return Err(Error::Draft.into());
    }
    if state.hub.layout().chat(&pane).is_none() {
        return Err(ApiError::NotFound);
    }
    let link = state.hub.chat(&pane).ok_or(ApiError::NotFound)?;
    let (transcript, _) = link.base();
    let chat = inputs(&transcript);
    let estimate = tokio::task::spawn_blocking(estimate)
        .await
        .map_err(|_| Error::Stopped)??;
    Ok(Json(chat::credit(&chat, &estimate, &request.draft)))
}

/// The chat's settings, session, and state as the credit takes them.
pub(crate) fn inputs(transcript: &Transcript) -> chat::Chat {
    let setting = |category| {
        let option = transcript.option(category)?;
        let OptionKind::Select { choices, current } = &option.kind else {
            return None;
        };
        Some(Setting {
            id: option.id.clone(),
            current: current.clone(),
            choices: choices
                .iter()
                .map(|choice| (choice.id.clone(), choice.name.clone()))
                .collect(),
        })
    };
    chat::Chat {
        model: setting(OptionCategory::Model),
        effort: setting(OptionCategory::ThoughtLevel),
        session: transcript
            .session
            .as_ref()
            .map(|session| session.id.clone()),
        idle: transcript.status == Status::Idle,
    }
}

/// The estimate learned within [`FRESH`], or a new one.
fn estimate() -> Result<Arc<Estimate>, Error> {
    let now = Instant::now();
    if let Some((at, estimate)) = LEARNED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        && now.duration_since(*at) < FRESH
    {
        return Ok(estimate.clone());
    }
    let learned = Arc::new(learn()?);
    *LEARNED.lock().unwrap_or_else(PoisonError::into_inner) = Some((now, learned.clone()));
    Ok(learned)
}

fn learn() -> Result<Estimate, Error> {
    let now = i64::try_from(super::now_ms()).unwrap_or(i64::MAX);
    let index = sheprd_traces::path().ok_or(Error::NoIndex)?;
    let ledger = sheprd_traces::credit::path().ok_or(Error::NoIndex)?;
    let Some(store) = Store::open_read_only(&index)? else {
        return Ok(Estimate::default());
    };
    Ok(sheprd_traces::credit::learn(
        &store,
        &Ledger::open(&ledger, now)?,
        now,
    )?)
}
