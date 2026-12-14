//! The JSON API: pairing, sessions, chat commands, new workspaces and
//! chats, and push subscriptions. Auth calls that write to disk run on the
//! blocking pool.

use crate::web::{
    ApiError, Device, Peer, Shared, TypedFrom,
    fragments::folders,
    render::{now_ms, urlencode},
};
use crate::{
    auth::{ChallengeId, ClaimId},
    control::{DeviceId, PairingState},
    push::Subscription,
};
use axum::{
    Json,
    extract::{ConnectInfo, Path, State},
    http::{HeaderMap, header},
};
use secrecy::{ExposeSecret as _, SecretString};
use serde::Deserialize;
use serde_json::{Value, json};
use sheprd_chat_protocol::{Agent, Command};
use std::time::Duration;

/// How long starting a chat waits for it to open before answering with the
/// list instead.
pub(crate) const NEW_CHAT_WAIT: Duration = Duration::from_secs(10);

/// Runs `action` with the auth state on the blocking pool.
pub(super) async fn with_auth<T: Send + 'static>(
    state: &Shared,
    action: impl FnOnce(&mut crate::auth::Auth) -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    let state = state.clone();
    tokio::task::spawn_blocking(move || action(&mut state.auth()))
        .await
        .map_err(|_| ApiError::Invalid("the request was interrupted"))?
}

/// Says which computer answers, by its certificate's fingerprint: an
/// address a phone saved may belong to another computer on another network.
pub(super) async fn ping(State(state): State<Shared>) -> Json<Value> {
    Json(json!({ "ok": true, "computer": state.computer, "fingerprint": state.fingerprint }))
}

#[derive(Deserialize)]
pub(super) struct ClaimRequest {
    token: SecretString,
    name: String,
    public_key: String,
    /// The phone's relay keys, when the computer's nearby offer named
    /// relays: stored with the device when approved.
    #[serde(default)]
    relay: Option<RelayKeysRequest>,
    /// Another computer's Sheprd asking to open terminals here over SSH
    /// through the relays (`crate::ssh_access`): its `ssh-ed25519` key.
    #[serde(default)]
    ssh: Option<SshRequest>,
    /// That desktop asking to join this computer's fleet, or inviting this
    /// computer into its own (`crate::fleet::bluetooth`).
    #[serde(default)]
    fleet: Option<crate::control::fleet::bluetooth::ClaimFleet>,
}

#[derive(Deserialize)]
pub(super) struct SshRequest {
    public_key: String,
}

#[derive(Deserialize)]
pub(super) struct RelayKeysRequest {
    dial: String,
    tunnel: String,
}

/// A claim from an app installed from another computer carries that app's
/// origin, which approving the claim admits; a claim from this computer's
/// own page carries none.
pub(super) async fn claim(
    State(state): State<Shared>,
    ConnectInfo(Peer(peer)): ConnectInfo<Peer>,
    headers: HeaderMap,
    Json(request): Json<ClaimRequest>,
) -> Result<Json<Value>, ApiError> {
    let app = headers
        .get(header::ORIGIN)
        .and_then(|origin| origin.to_str().ok())
        // Every device paired from another computer's app records that
        // origin, even one already admitted for another device, so revoking
        // one leaves the others working.
        .filter(|origin| !state.serves(origin))
        .map(|origin| app_origin(origin).ok_or(ApiError::Invalid("the app's origin is not valid")))
        .transpose()?;
    let ssh = desktop_key(&state, request.ssh.as_ref(), request.relay.as_ref()).await?;
    let fleet = claimed_fleet(&state, &request, ssh.as_ref()).await?;
    let claim = with_auth(&state, move |auth| {
        if ssh.is_some() {
            auth.ssh_access()?;
        }
        let claim = auth.claim(
            peer.ip(),
            request.token.expose_secret(),
            &request.name,
            &request.public_key,
            now_ms(),
        )?;
        if let Some(app) = app {
            auth.claimed_from(&claim.id, app);
        }
        if let Some(key) = ssh {
            auth.claimed_ssh(&claim.id, key);
        }
        if let Some(fleet) = fleet {
            auth.pairings().claimed_fleet(&claim.id, fleet);
        }
        if let Some(relay) = request.relay {
            let keys = crate::auth::devices::RelayKeys {
                dial: relay.dial,
                tunnel: relay.tunnel,
            };
            // Keys that are not keys are left out; the phone can send them
            // again once paired.
            if keys.dial_key().is_some() && keys.tunnel_key().is_some() {
                auth.claimed_relay(&claim.id, keys);
            }
        }
        Ok(claim)
    })
    .await?;
    Ok(Json(json!({
        "claim": claim.id.0,
        "code": claim.code,
        "expires_ms": claim.expires_ms,
    })))
}

/// The SSH key a desktop claims with, checked before its token is spent:
/// a desktop reaches this computer only through the relays, so it must send
/// relay keys too, and an SSH server must be listening to splice it to.
async fn desktop_key(
    state: &Shared,
    ssh: Option<&SshRequest>,
    relay: Option<&RelayKeysRequest>,
) -> Result<Option<crate::ssh_access::SshKey>, ApiError> {
    let Some(ssh) = ssh else {
        return Ok(None);
    };
    let key =
        crate::ssh_access::SshKey::parse(&ssh.public_key).map_err(crate::auth::Error::from)?;
    let reachable = relay.is_some_and(|relay| {
        let keys = crate::auth::devices::RelayKeys {
            dial: relay.dial.clone(),
            tunnel: relay.tunnel.clone(),
        };
        keys.dial_key().is_some() && keys.tunnel_key().is_some()
    });
    if !reachable {
        return Err(ApiError::Invalid("a desktop must send relay keys"));
    }
    let access = with_auth(state, |auth| Ok(auth.ssh_access()?.clone())).await?;
    let listening = tokio::task::spawn_blocking(move || access.server_listening())
        .await
        .unwrap_or(false);
    if !listening {
        return Err(crate::auth::Error::from(crate::ssh_access::Error::ServerOff).into());
    }
    Ok(Some(key))
}

/// What a desktop's claim asks of the fleet, checked before its token is
/// spent: only a desktop, which sends its SSH and relay keys, asks, and a
/// join must carry those very keys, bound to this claim's token.
async fn claimed_fleet(
    state: &Shared,
    request: &ClaimRequest,
    ssh: Option<&crate::ssh_access::SshKey>,
) -> Result<Option<crate::fleet::bluetooth::Claimed>, ApiError> {
    let (Some(asked), Some(fleet)) = (request.fleet.clone(), state.fleet.clone()) else {
        return Ok(None);
    };
    let (Some(ssh), Some(relay)) = (ssh.cloned(), request.relay.as_ref()) else {
        return Err(ApiError::Invalid("only a desktop asks to join a fleet"));
    };
    let token: [u8; 32] = crate::auth::decode_fixed(request.token.expose_secret())
        .map_err(|_| crate::auth::Error::InvalidToken)?;
    // Nothing the fleet part carries is read for a peer without the token.
    let holds = with_auth(state, move |auth| {
        Ok(auth.pairings().holds(&token, now_ms()))
    })
    .await?;
    if !holds {
        return Err(crate::auth::Error::InvalidToken.into());
    }
    let relay = crate::auth::devices::RelayKeys {
        dial: relay.dial.clone(),
        tunnel: relay.tunnel.clone(),
    };
    tokio::task::spawn_blocking(move || {
        crate::fleet::bluetooth::check_claim(&fleet, asked, &token, &relay, &ssh)
    })
    .await
    .map_err(|_| ApiError::Invalid("the request was interrupted"))?
    .map(Some)
    .map_err(ApiError::from)
}

/// `origin` when it is an `https://` origin as a browser sends it: a host
/// and an optional port, nothing more, at most 255 bytes.
pub(super) fn app_origin(origin: &str) -> Option<String> {
    let host = origin.strip_prefix("https://")?;
    let valid = !host.is_empty()
        && origin.len() <= 255
        && host.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':' | b'[' | b']')
        });
    valid.then(|| origin.to_owned())
}

pub(super) async fn claim_status(
    State(state): State<Shared>,
    Path(claim): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (pairing, login, fleet) = with_auth(&state, move |auth| {
        let pairing = auth.claim_status(&ClaimId(claim), now_ms())?;
        // A desktop learns who to log in as, and which host keys to pin,
        // only once allowed.
        // A desktop learns it was approved only once the fleet acted on
        // the approval, with what came of it.
        let pairing = match pairing {
            PairingState::Approved { device } if auth.pairings().fleet_settling(&device) => {
                PairingState::Waiting {
                    expires_in_ms: 0,
                    nearby_code: None,
                }
            }
            pairing => pairing,
        };
        let (login, fleet) = match &pairing {
            PairingState::Approved { device } => (
                auth.desktop_login(device)?,
                auth.pairings().fleet_for(device),
            ),
            _ => (None, None),
        };
        Ok((pairing, login, fleet))
    })
    .await?;
    Ok(Json(match pairing {
        PairingState::Approved { device } => {
            let mut approved = json!({
                "state": "approved",
                "voice_exchange": true,
                "device": device.0,
                "origins": state.origins(),
                "fingerprint": state.fingerprint,
                "computer": state.computer,
            });
            if let Some(login) = login {
                approved["ssh"] = json!(login);
            }
            if let Some(fleet) = fleet {
                approved["fleet"] = json!(fleet);
            }
            approved
        }
        PairingState::Claimed { .. } | PairingState::Waiting { .. } => json!({"state": "claimed"}),
        PairingState::Denied => json!({"state": "denied"}),
        PairingState::Expired => json!({"state": "expired"}),
    }))
}

/// A token the paired browser puts in its Home Screen app's start address.
pub(super) async fn handoff(
    State(state): State<Shared>,
    Device(device): Device,
) -> Result<Json<Value>, ApiError> {
    let handoff = with_auth(&state, move |auth| Ok(auth.handoff(&device, now_ms())?)).await?;
    Ok(Json(json!({
        "token": handoff.token.expose_secret(),
        "expires_ms": handoff.expires_ms,
    })))
}

#[derive(Deserialize)]
pub(super) struct RedeemRequest {
    token: SecretString,
    public_key: String,
}

/// The Home Screen app takes over its browser's device with its own key;
/// it answers as an approved claim does.
pub(super) async fn redeem(
    State(state): State<Shared>,
    ConnectInfo(Peer(peer)): ConnectInfo<Peer>,
    Json(request): Json<RedeemRequest>,
) -> Result<Json<Value>, ApiError> {
    let device = with_auth(&state, move |auth| {
        Ok(auth.redeem(
            peer.ip(),
            request.token.expose_secret(),
            &request.public_key,
            now_ms(),
        )?)
    })
    .await?;
    Ok(Json(json!({
        "device": device.0,
        "origins": state.origins(),
        "fingerprint": state.fingerprint,
        "computer": state.computer,
    })))
}

#[derive(Deserialize)]
pub(super) struct ChallengeRequest {
    device: String,
}

pub(super) async fn challenge(
    State(state): State<Shared>,
    ConnectInfo(Peer(peer)): ConnectInfo<Peer>,
    Json(request): Json<ChallengeRequest>,
) -> Result<Json<Value>, ApiError> {
    let challenge = with_auth(&state, move |auth| {
        Ok(auth.challenge(peer.ip(), &DeviceId(request.device), now_ms())?)
    })
    .await?;
    Ok(Json(json!({
        "challenge": challenge.id.0,
        "nonce": challenge.nonce,
        "expires_ms": challenge.expires_ms,
    })))
}

#[derive(Deserialize)]
pub(super) struct SessionRequest {
    challenge: String,
    signature: String,
}

pub(super) async fn session(
    State(state): State<Shared>,
    Json(request): Json<SessionRequest>,
) -> Result<Json<Value>, ApiError> {
    let session = with_auth(&state, move |auth| {
        Ok(auth.verify(
            &ChallengeId(request.challenge),
            &request.signature,
            now_ms(),
        )?)
    })
    .await?;
    // The addresses served now, so an installed app that paired on another
    // network can still find this computer later.
    Ok(Json(json!({
        "token": session.token.expose_secret(),
        "expires_ms": session.expires_ms,
        "origins": state.origins(),
    })))
}

/// The addresses served now, for a phone that signed in earlier: networks
/// change while a session lasts, and its saved list must follow them.
pub(super) async fn origins(State(state): State<Shared>, _device: Device) -> Json<Value> {
    Json(json!({ "origins": state.origins() }))
}

#[derive(Deserialize)]
pub(super) struct CommandTarget {
    context_epoch: Option<String>,
}

pub(super) async fn command(
    State(state): State<Shared>,
    device: Device,
    TypedFrom(origin): TypedFrom,
    Path(pane): Path<String>,
    axum::extract::Query(target): axum::extract::Query<CommandTarget>,
    Json(command): Json<Command>,
) -> Result<Json<Value>, ApiError> {
    // A phone names only pictures it uploaded, never a path here, and the
    // connection says where it typed, whatever the phone claims. Only
    // whether the person spoke comes from the phone.
    let command = match command {
        Command::EditQueued {
            id,
            edit_token,
            text,
            keep,
            attachments,
        } => {
            if attachments.len() > 4 {
                return Err(ApiError::Invalid("too many new photos"));
            }
            Command::EditQueued {
                id,
                edit_token,
                text,
                keep,
                attachments: state.uploads.resolve(&attachments, now_ms())?,
            }
        }
        Command::AnswerWithFile {
            permission,
            file_token,
            text,
            attachment,
        } => {
            let scope = super::uploads::AnswerScope {
                device: device.0,
                pane: pane.clone(),
                permission,
                token: file_token,
            };
            let path = state
                .uploads
                .scoped_path(&attachment.path, now_ms(), Some(&scope))?;
            Command::AnswerWithFile {
                permission,
                file_token,
                text,
                attachment: sheprd_chat_protocol::Attachment {
                    path: path.to_string_lossy().into_owned(),
                },
            }
        }
        Command::BoundPrompt { .. } => return Err(ApiError::Invalid("local automation only")),
        Command::DeliverPrompt { .. } => {
            return Err(ApiError::Invalid("use the delivery endpoint"));
        }
        Command::Prompt {
            text,
            attachments,
            origin: claimed,
        } => Command::Prompt {
            text,
            attachments: state.uploads.resolve(&attachments, now_ms())?,
            origin: Some(TypedFrom::prompt(origin, claimed.as_ref(), &device.0)),
        },
        command => command,
    };
    // A queued row or question may outlive a connection. Check the same
    // chat we will write to, so a replacement (including an older adapter)
    // never receives an unadvertised command. ACP rechecks on application.
    let chat = state
        .hub
        .chat(&pane)
        .ok_or(crate::hub::Error::UnknownChat)?;
    let stale = match &command {
        Command::EditQueued { id, edit_token, .. } => chat.read(|t| {
            t.read_only
                || !t.queued.iter().any(|q| {
                    q.id == *id
                        && q.edit_token == Some(*edit_token)
                        && !q.steered
                        && q.guest.is_none()
                })
        }),
        Command::AnswerWithFile {
            permission,
            file_token,
            ..
        } => chat.read(|t| !accepts_answer_file(t, *permission, *file_token)),
        _ => false,
    };
    if stale {
        return Ok(Json(
            json!({ "rejected": "This message or question changed. Check the chat." }),
        ));
    }
    let rejected = chat
        .command_for_epoch(command, target.context_epoch.as_deref())
        .await?;
    Ok(Json(
        json!({ "rejected": rejected.map(|rejection| rejection.to_string()) }),
    ))
}

fn accepts_answer_file(
    transcript: &sheprd_chat_protocol::Transcript,
    permission: sheprd_chat_protocol::PermissionId,
    token: sheprd_chat_protocol::CommandId,
) -> bool {
    !transcript.read_only
        && transcript.permissions.iter().any(|p| {
            p.id == permission && p.question.as_ref().and_then(|q| q.file_token) == Some(token)
        })
}

#[derive(Deserialize)]
pub(super) struct AnswerFile {
    name: String,
}

pub(super) async fn answer_file(
    State(state): State<Shared>,
    Device(device): Device,
    Path((pane, permission, token)): Path<(String, u64, uuid::Uuid)>,
    axum::extract::Query(file): axum::extract::Query<AnswerFile>,
    bytes: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let scope = super::uploads::AnswerScope {
        device,
        pane,
        permission: sheprd_chat_protocol::PermissionId(permission),
        token: sheprd_chat_protocol::CommandId(token),
    };
    let chat = state.hub.chat(&scope.pane).ok_or(ApiError::NotFound)?;
    if bytes.is_empty() || !chat.read(|t| accepts_answer_file(t, scope.permission, scope.token)) {
        return Err(ApiError::Invalid("empty file or inactive question"));
    }
    let id = crate::auth::random_id()?;
    let id = tokio::task::spawn_blocking(move || {
        state
            .uploads
            .store_answer(scope, id, &file.name, &bytes, now_ms())
    })
    .await
    .map_err(|_| ApiError::Invalid("the upload was interrupted"))??;
    Ok(Json(json!({ "id": id })))
}

pub(super) async fn upload(
    State(state): State<Shared>,
    _device: Device,
    Path(pane): Path<String>,
    bytes: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    state.hub.chat(&pane).ok_or(ApiError::NotFound)?;
    let id = crate::auth::random_id()?;
    let stored = state.clone();
    let id = tokio::task::spawn_blocking(move || stored.uploads.store(id, &bytes, now_ms()))
        .await
        .map_err(|_| ApiError::Invalid("the upload was interrupted"))??;
    Ok(Json(json!({ "id": id })))
}

/// A picture of the phone's window, which an agent asked for with `sheprd
/// phone snapshot`; the phone's answer to that drive names it by this id.
pub(super) async fn snapshot(
    State(state): State<Shared>,
    _device: Device,
    bytes: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    store_image(&state, bytes).await
}

/// `POST /api/v2/uploads`: stores a picture before its workspace or chat
/// pane exists (such as a screenshot from the share sheet), returning the
/// opaque upload id that `POST /api/v2/creations`, `/api/v2/workspaces`,
/// or `/api/v2/workspaces/{workspace}/chats` attaches to its first prompt.
pub(super) async fn upload_image(
    State(state): State<Shared>,
    _device: Device,
    bytes: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    store_image(&state, bytes).await
}

async fn store_image(state: &Shared, bytes: axum::body::Bytes) -> Result<Json<Value>, ApiError> {
    let id = crate::auth::random_id()?;
    let stored = state.clone();
    let id = tokio::task::spawn_blocking(move || stored.uploads.store(id, &bytes, now_ms()))
        .await
        .map_err(|_| ApiError::Invalid("the upload was interrupted"))??;
    Ok(Json(json!({ "id": id })))
}

#[derive(Deserialize)]
pub(super) struct NewWorkspace {
    cwd: String,
    #[serde(default)]
    branch: String,
    agent: String,
}

pub(super) async fn create_workspace(
    State(state): State<Shared>,
    _device: Device,
    Json(request): Json<NewWorkspace>,
) -> Result<Json<Value>, ApiError> {
    let (agent, branch) =
        check_new_workspace(&state, &request.cwd, &request.branch, &request.agent).await?;
    state
        .hub
        .create_workspace(crate::hub::NewWorkspace {
            base: None,
            checkout: None,
            shell: false,
            agent,
            branch: branch.as_deref(),
            cwd: &request.cwd,
            separate: false,
            session: None,
            title: None,
        })
        .await?;
    Ok(Json(json!({ "location": "/" })))
}

/// The agent a request names, by its `name()`.
pub(crate) fn parse_agent(name: &str) -> Result<Agent, ApiError> {
    name.parse().map_err(|_| ApiError::Invalid("unknown agent"))
}

/// Checks a new workspace request: a known agent, a folder the form
/// offers (never a path the phone made up), and a valid branch if any.
/// Answers the agent and the trimmed branch, `None` for no worktree.
pub(crate) async fn check_new_workspace(
    state: &Shared,
    cwd: &str,
    branch: &str,
    agent: &str,
) -> Result<(Agent, Option<String>), ApiError> {
    let agent = parse_agent(agent)?;
    let layout = state.hub.layout();
    let wanted = cwd.to_owned();
    // `offers` may look at the disk too.
    let offered = tokio::task::spawn_blocking(move || folders(&layout).offers(&wanted))
        .await
        .map_err(|_| ApiError::Folder)?;
    if !offered {
        return Err(ApiError::Folder);
    }
    let branch = branch.trim();
    if !branch.is_empty() {
        if state.demo {
            return Err(ApiError::Invalid("demo mode does not create git worktrees"));
        }
        if !valid_branch(branch) {
            return Err(ApiError::Invalid("that is not a valid branch name"));
        }
    }
    Ok((agent, (!branch.is_empty()).then(|| branch.to_owned())))
}

/// A conservative subset of Git's branch name rules.
pub(crate) fn valid_branch(name: &str) -> bool {
    name.len() <= 200
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.ends_with(".lock")
        && !name.contains("..")
        && !name.contains("//")
        && !name.contains("@{")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '.'))
}

#[derive(Deserialize)]
pub(super) struct NewChat {
    agent: String,
}

pub(super) async fn start_chat(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
    Json(request): Json<NewChat>,
) -> Result<Json<Value>, ApiError> {
    let agent = parse_agent(&request.agent)?;
    let pane = state.hub.start_chat(&workspace, agent, None).await?;
    // The chat is listed once its program reports in; open it then, or
    // the list when it is slow to start.
    let location = if state.hub.chat_ready(&pane, NEW_CHAT_WAIT).await {
        format!("/chat/{}", urlencode(&pane))
    } else {
        "/".to_owned()
    };
    Ok(Json(json!({ "location": location })))
}

/// Older phones register per-pane cards. A phone that supports host cards
/// opts in without changing the registration body accepted by older hosts.
#[derive(Deserialize)]
pub(super) struct ActivityMode {
    #[serde(default)]
    single: bool,
    #[serde(default)]
    pr_ready: bool,
    epoch: Option<uuid::Uuid>,
}

/// The iOS companion's Live Activity tokens or push relay handles: the
/// push-to-start token when it changed, and every activity it still shows.
/// The answer names the delivery, `push_relay`, the only one there is.
pub(super) async fn register_apns(
    axum::extract::Query(mode): axum::extract::Query<ActivityMode>,
    State(state): State<Shared>,
    Device(device): Device,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    if state.apns.is_off() {
        return Err(ApiError::NoPush);
    }
    // An explicit `null` alert or push-to-start clears it: the phone sends
    // that when its push relay goes off (`apns::Update`).
    let update = crate::apns::Update::parse(&body)
        .map_err(|_| ApiError::Invalid("that registration is not valid"))?;
    with_auth(&state, move |auth| {
        let devices = auth.devices_mut();
        let mut stored = crate::apns::Registration::from_stored(
            devices.get(&device).and_then(|record| record.apns.as_ref()),
        );
        stored.apply(update);
        stored.single_activity = mode.single;
        stored.pr_ready = mode.pr_ready;
        stored.activity_epoch = mode.epoch;
        let value = stored
            .to_stored()
            .map_err(|_| ApiError::Invalid("that registration cannot be stored"))?;
        Ok(devices.set_apns(&device, value)?)
    })
    .await?;
    // Which way this computer's pushes leave it, for the phone's Settings;
    // older phones ignore it.
    Ok(Json(
        json!({ "ok": true, "delivery": state.apns.wire_name() }),
    ))
}

pub(super) async fn push_key(
    State(state): State<Shared>,
    _device: Device,
) -> Result<Json<Value>, ApiError> {
    let sender = state.push.as_ref().ok_or(ApiError::NoPush)?;
    Ok(Json(json!({ "key": sender.vapid().public_key_b64url() })))
}

pub(super) async fn subscribe_push(
    State(state): State<Shared>,
    Device(device): Device,
    Json(subscription): Json<Subscription>,
) -> Result<Json<Value>, ApiError> {
    if state.push.is_none() {
        return Err(ApiError::NoPush);
    }
    // Deserializing validated it: an allowed push service, sound keys.
    let value = serde_json::to_value(&subscription)
        .map_err(|_| ApiError::Invalid("that subscription cannot be stored"))?;
    with_auth(&state, move |auth| {
        Ok(auth.devices_mut().set_push(&device, Some(value))?)
    })
    .await?;
    Ok(Json(json!({ "ok": true })))
}

pub(super) async fn unsubscribe_push(
    State(state): State<Shared>,
    Device(device): Device,
) -> Result<Json<Value>, ApiError> {
    with_auth(&state, move |auth| {
        Ok(auth.devices_mut().set_push(&device, None)?)
    })
    .await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub(super) struct VoiceExchange {
    claim: String,
    #[serde(flatten)]
    offer: crate::control::voice::Offer,
}

/// The approved claim alone is public polling information. A fresh, matching
/// device session proves possession of the device key before any secret moves.
pub(super) async fn pair_voice(
    State(state): State<Shared>,
    Device(device): Device,
    headers: HeaderMap,
    Json(request): Json<VoiceExchange>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    if headers.contains_key(header::ORIGIN) || request.claim.len() > 128 {
        return Err(ApiError::Unauthorized);
    }
    let now = now_ms();
    {
        let mut auth = state.auth();
        let approved = auth.claim_status(&ClaimId(request.claim), now)?;
        if !matches!(approved, PairingState::Approved { device: paired } if paired == device)
            || !auth.devices().get(&device).is_some_and(|record| {
                record.via.is_none()
                    && record.app.is_none()
                    && record.ssh.is_none()
                    && now.saturating_sub(record.created_ms) < 120_000
            })
        {
            return Err(ApiError::Unauthorized);
        }
    }
    if !request.offer.valid() {
        return Err(ApiError::Invalid("invalid voice account"));
    }
    let mut pending = state.changes.ask_voice(request.offer)?;
    let answer = tokio::time::timeout(Duration::from_secs(15), pending.answer())
        .await
        .ok()
        .flatten()
        .flatten()
        .ok_or(ApiError::Invalid(
            "The desktop could not access its voice account.",
        ))?;
    if state.auth().devices().get(&device).is_none() {
        return Err(ApiError::Unauthorized);
    }
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(answer)))
}
