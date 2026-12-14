//! Paired phones act for the owner. Unpaired recipients prove a separate
//! invitation key, and never enter Device authentication or the chat hub.
use super::{Device, Peer, Shared, now_ms};
use crate::auth::RateLimiter;
use crate::bots::{self, Error, Owner, Signed, View};
use axum::{
    Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, State},
    http::StatusCode,
    routing::post,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv6Addr},
    time::{Duration, Instant},
};
use uuid::Uuid;

type Failure = (StatusCode, Json<Value>);
const MAX_NONCES: usize = 256;
const PER_SOURCE: usize = 16;
const TTL: Duration = Duration::from_secs(60);
static REQUESTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);

/// Keep issuance and consumption under one lock for this host. Rate limits
/// survive consumption so invalid signatures cannot recycle the same slots.
pub(crate) struct Challenges {
    issued: HashMap<Uuid, (IpAddr, Instant)>,
    rate: RateLimiter<IpAddr>,
}

impl Default for Challenges {
    fn default() -> Self {
        Self {
            issued: HashMap::new(),
            rate: RateLimiter::new(32, 1_000, MAX_NONCES),
        }
    }
}

// Charge IPv4-mapped addresses as IPv4 and IPv6 privacy addresses in the
// same /64 together. Source ports and forwarded headers are not identities.
fn source(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & (u128::MAX << 64))),
        v4 => v4,
    }
}

impl Challenges {
    fn issue(&mut self, ip: IpAddr) -> Result<Uuid, Failure> {
        let bucket = source(ip);
        if !self.rate.allow(bucket, now_ms()) {
            return Err(throttled());
        }
        self.issued.retain(|_, (_, at)| at.elapsed() < TTL);
        if self.issued.len() >= MAX_NONCES
            || self
                .issued
                .values()
                .filter(|(peer, _)| source(*peer) == bucket)
                .count()
                >= PER_SOURCE
        {
            return Err(throttled());
        }
        let nonce = Uuid::new_v4();
        self.issued
            .insert(nonce, (ip.to_canonical(), Instant::now()));
        Ok(nonce)
    }

    fn consume(&mut self, ip: IpAddr, nonce: Uuid) -> bool {
        let Some(&(peer, at)) = self.issued.get(&nonce) else {
            return false;
        };
        if peer != ip.to_canonical() {
            return false;
        }
        self.issued.remove(&nonce);
        at.elapsed() < TTL
    }
}

fn throttled() -> Failure {
    (
        StatusCode::TOO_MANY_REQUESTS,
        Json(json!({"error":"Too many bot challenges. Try again in a minute."})),
    )
}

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
        Error::Model | Error::Credentials | Error::Sandbox => StatusCode::BAD_GATEWAY,
        Error::Clock | Error::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::BAD_REQUEST,
    };
    (code, Json(json!({"error":error.to_string()})))
}

async fn challenge(
    State(state): State<Shared>,
    ConnectInfo(Peer(peer)): ConnectInfo<Peer>,
) -> Result<Json<Value>, Failure> {
    if state.demo {
        return Err(refusal(Error::Denied));
    }
    let nonce = state
        .bot_challenges
        .lock()
        .map_err(|_| refusal(Error::Denied))?
        .issue(peer.ip())?;
    Ok(Json(json!({"nonce":nonce})))
}

async fn recipient(
    State(state): State<Shared>,
    ConnectInfo(Peer(peer)): ConnectInfo<Peer>,
    Json(request): Json<Signed>,
) -> Result<Json<View>, Failure> {
    if state.demo
        || !state
            .bot_challenges
            .lock()
            .map_err(|_| refusal(Error::Denied))?
            .consume(peer.ip(), request.nonce)
    {
        return Err(refusal(Error::Denied));
    }
    let permit = REQUESTS.try_acquire().map_err(|_| refusal(Error::Busy))?;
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
