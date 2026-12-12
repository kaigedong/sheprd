//! Paired phones act for the owner. Unpaired recipients prove a separate
//! invitation key, and never enter Device authentication or the chat hub.
use super::{Device, Shared};
use crate::bots::{self, Error, Owner, Signed, View};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    routing::post,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

type Failure = (StatusCode, Json<Value>);
static NONCES: LazyLock<Mutex<HashMap<Uuid, Instant>>> = LazyLock::new(Mutex::default);
const TTL: Duration = Duration::from_secs(60);
static REQUESTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route(
            "/api/v2/bots",
            post(owner).layer(DefaultBodyLimit::max(32 * 1024)),
        )
        .route("/api/v2/bots/challenge", post(challenge))
        .route(
            "/api/v2/bots/recipient",
            post(recipient).layer(DefaultBodyLimit::max(32 * 1024)),
        )
}

fn refusal(error: Error) -> Failure {
    let code = match error {
        Error::Denied => StatusCode::FORBIDDEN,
        Error::Conflict | Error::Busy => StatusCode::CONFLICT,
        Error::Limit => StatusCode::TOO_MANY_REQUESTS,
        Error::Model => StatusCode::BAD_GATEWAY,
        Error::Clock | Error::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::BAD_REQUEST,
    };
    (code, Json(json!({"error":error.to_string()})))
}

async fn challenge(State(state): State<Shared>) -> Result<Json<Value>, Failure> {
    if state.demo {
        return Err(refusal(Error::Denied));
    }
    let mut table = NONCES.lock().map_err(|_| refusal(Error::Denied))?;
    table.retain(|_, v| v.elapsed() < TTL);
    if table.len() >= 256 {
        return Err(refusal(Error::Busy));
    }
    let nonce = Uuid::new_v4();
    table.insert(nonce, Instant::now());
    Ok(Json(json!({"nonce":nonce})))
}

async fn recipient(
    State(state): State<Shared>,
    Json(request): Json<Signed>,
) -> Result<Json<View>, Failure> {
    let permit = REQUESTS.try_acquire().map_err(|_| refusal(Error::Busy))?;
    let valid = NONCES
        .lock()
        .map_err(|_| refusal(Error::Denied))?
        .remove(&request.nonce)
        .is_some_and(|v| v.elapsed() < TTL);
    if state.demo || !valid {
        return Err(refusal(Error::Denied));
    }
    let dir = state.auth().state_dir().to_owned();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        bots::recipient(&dir, request)
    })
    .await
    .map_err(|_| refusal(Error::Busy))?
    .map(Json)
    .map_err(refusal)
}

async fn owner(
    State(state): State<Shared>,
    _: Device,
    Json(request): Json<Owner>,
) -> Result<Json<View>, Failure> {
    if state.demo {
        return Err(refusal(Error::Denied));
    }
    let dir = state.auth().state_dir().to_owned();
    let mut view = tokio::task::spawn_blocking(move || bots::owner(&dir, request))
        .await
        .map_err(|_| refusal(Error::Busy))?
        .map_err(refusal)?;
    if let Some(origin) = state.origins().first() {
        view.address = format!("{origin} {}", state.fingerprint);
    }
    Ok(Json(view))
}
