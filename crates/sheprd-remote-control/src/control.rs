//! The wire between Sheprd and the daemon: one request and one response
//! per connection, as length-prefixed JSON frames over a private endpoint
//! (`sheprd_client::private_endpoint`) in the daemon's state directory, so
//! only this user reaches it. No Tokio: Sheprd calls [`request`] from a
//! background thread.
//!
//! Pairing offers, borrowed GitHub tokens and approved voice accounts are
//! sensitive. Device keys and session tokens stay in the daemon.

pub use sheprd_chat_protocol::{SlashCommand, inbox};
use sheprd_chat_protocol::{read_frame, write_frame};
pub mod app_update;
pub mod browser_live;
pub mod browser_tabs;
pub mod changes;
pub mod desktop;
pub mod device_live;
pub mod displays;
pub mod edited;
pub mod favorites;
pub mod fleet;
pub mod github;
pub mod host_relay;
pub mod hosts;
pub mod labels;
pub mod layout;
pub mod machines;
pub mod pairing_link;
pub mod phone;
pub mod pull_requests;
pub mod push;
pub mod read;
pub mod recent_workspace;
pub mod relays;
pub mod sharing;
pub mod shortcuts;
pub mod signing;
pub mod tags;
pub mod usage;
pub mod vault;
pub mod voice;
use serde::{Deserialize, Serialize};
use std::{
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    time::Duration,
};

/// How long a request waits for a pipe instance on Windows.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// How long a client waits for the daemon's answer.
pub const RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a client waits for a share operation that may dial a relay or
/// attach to a remote host over SSH.
const SHARE_TIMEOUT: Duration = Duration::from_secs(20);
/// How long `Request::ChangeAsks` waits for a phone's question: within
/// [`RESPONSE_TIMEOUT`], so an empty answer is not taken for a dead daemon.
pub const ASK_WAIT: Duration = Duration::from_secs(4);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("could not reach the remote control daemon")]
    Connect(#[source] std::io::Error),
    #[error("the remote control daemon refused: {message}")]
    Daemon { code: ErrorCode, message: String },
    #[error(transparent)]
    Frame(#[from] sheprd_chat_protocol::Error),
    #[error("the remote control daemon closed the connection without answering")]
    NoAnswer,
    // keep-sorted end
}

/// Where the daemon whose state lives in `state_dir` listens for Sheprd.
pub fn address(state_dir: &Path) -> PathBuf {
    if cfg!(windows) {
        // A pipe name, unique per state directory.
        let digest = uuid::Uuid::new_v5(
            &uuid::Uuid::NAMESPACE_URL,
            state_dir.to_string_lossy().as_bytes(),
        );
        return PathBuf::from(format!(r"\\.\pipe\herdr-remote-{}", digest.simple()));
    }
    state_dir.join("control.sock")
}

/// Removes what a daemon's listener left in `state_dir`.
pub fn release(state_dir: &Path) {
    sheprd_client::private_endpoint::release(&address(state_dir));
}

/// Whether a daemon accepts connections at `address` within `limit`. Sends
/// nothing, so a daemon that is exiting cannot hold the caller for a reply.
/// Blocking.
pub fn answers(address: &Path, limit: Duration) -> bool {
    sheprd_client::private_endpoint::Connection::connect(address, limit).is_ok()
}

fn response_timeout(request: &Request) -> Duration {
    match request {
        // Opening an install link may wait for a relay to start listening.
        Request::InstallLink { .. }
        | Request::ShareCreate { .. }
        | Request::ShareRelayInfo { .. }
        | Request::SharePreview {
            source: Some(_), ..
        } => SHARE_TIMEOUT,
        Request::Fleet(ask)
            if matches!(
                ask.as_ref(),
                fleet::sync::Ask::Apply(_)
                    | fleet::sync::Ask::Admit { .. }
                    | fleet::sync::Ask::AddHost { .. }
                    | fleet::sync::Ask::Scrub { .. }
            ) =>
        {
            SHARE_TIMEOUT
        }
        _ => RESPONSE_TIMEOUT,
    }
}

/// Sends one request and waits for its response. Blocking.
pub fn request(address: &Path, request: &Request) -> Result<Response, Error> {
    let connection = sheprd_client::private_endpoint::Connection::connect(address, CONNECT_TIMEOUT)
        .map_err(Error::Connect)?;
    let (mut reader, writer, closer) = connection.split().map_err(Error::Connect)?;
    reader
        .set_timeout(Some(response_timeout(request)))
        .map_err(Error::Connect)?;
    let mut writer = BufWriter::new(writer);
    write_frame(&mut writer, request)?;
    writer.flush().map_err(Error::Connect)?;
    let answer = read_frame::<_, Response>(&mut BufReader::new(reader));
    closer.close();
    match answer?.ok_or(Error::NoAnswer)? {
        Response::Error { code, message } => Err(Error::Daemon { code, message }),
        response => Ok(response),
    }
}

/// How long a shared app's install link stays open on a relay after it is
/// asked for, in seconds.
pub const INSTALL_LINK_SECS: u64 = 60 * 60;

/// A shared mobile app's install link, open on a relay for an hour: the
/// page with its Install button, and the direct install URL (`itms-services`
/// for iOS, `app.apk` for Android).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InstallLink {
    pub page: String,
    pub install: String,
    pub title: String,
    pub version: String,
    /// When the relay closes the link, in seconds since the Unix epoch:
    /// [`INSTALL_LINK_SECS`] after the daemon opened it. Older daemons
    /// leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<u64>,
}

/// A pairing in progress, named by the daemon.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PairingId(pub String);

/// A paired device, named by the daemon.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DeviceId(pub String);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "request")]
pub enum Request {
    /// Whether the daemon runs, where it listens, and who is connected.
    Status,
    /// Recheck one phone-selected workspace immediately before a queued run.
    VerifyAutomationSpace {
        space: Box<sheprd_automation::report::ConfirmedSpace>,
    },
    /// Starts a pairing, or rotates the token of the open one: the QR the
    /// dialog shows. Each call voids the previous token.
    Pair,
    /// Where the pairing stands; the dialog polls it.
    Pairing {
        id: PairingId,
    },
    /// The user's answer to a claimed pairing in the desktop dialog, with
    /// the matching code it showed: an approval for any other claim is
    /// refused.
    Approve {
        id: PairingId,
        allow: bool,
        code: String,
        /// The hosts ticked in the dialog, for the phone to be paired
        /// with too (`hosts`).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hosts: Vec<hosts::HostId>,
        /// The hosts the dialog listed and the user left unticked, which
        /// stay asking (`hosts`), even ones this daemon no longer lists.
        /// An older Sheprd sends none; the hosts listed here and not
        /// ticked are declined either way.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        declined: Vec<hosts::HostId>,
        /// Whether the phone may borrow this computer's GitHub sign-in
        /// (`github`), as the dialog's switch says. On unless an approval
        /// says otherwise, as an older Sheprd's never does.
        #[serde(default = "yes", skip_serializing_if = "is_yes")]
        share_github: bool,
        /// The fleet the dialog's fleet line agreed to, hex, when it was
        /// shown ticked: a computer that claimed joins it, or this computer
        /// joins the claimant's. One the fleet no longer matches is refused.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fleet: Option<String>,
    },
    /// A pairing link for the open, unclaimed pairing `id`
    /// (`pairing_link`): a second token, claimable for two minutes through
    /// this computer's relays, which the dialog copies so another Sheprd
    /// can pair from any network. Refused while no relay listens. A new
    /// link replaces the previous one.
    PairLink {
        id: PairingId,
    },
    /// Closes the dialog's pairing; its token stops working.
    CancelPairing {
        id: PairingId,
    },
    Devices,
    /// Revokes a device: its sessions end and its push subscription is
    /// dropped at once. Sheprd asks the user before sending it.
    Revoke {
        device: DeviceId,
    },
    /// Whether `device` may borrow this computer's GitHub sign-in. Turned
    /// off, the device gets no further token; one it holds keeps working
    /// until it expires, or, from `gh`, until `gh` signs out.
    #[serde(rename = "share_github")]
    ShareGitHub {
        device: DeviceId,
        share: bool,
    },
    /// Stops the daemon. The service manager does not restart it.
    Shutdown,
    /// The status marks the user picked in Sheprd, by its config name
    /// (`ui.status_icons`), for the phone's lists to draw the same. A set
    /// the phone cannot draw shows as dots.
    Indicators {
        set: String,
    },
    /// The desktop's cached PR badges, fenced by daemon boot and workspace identity.
    PullRequests {
        snapshot: pull_requests::PullRequests,
    },
    /// The desktop's browser tabs, fenced by daemon boot, which phones list
    /// in their workspaces and open through this daemon.
    BrowserTabs {
        snapshot: browser_tabs::BrowserTabs,
    },
    /// Active remote host displays and ADB-connected Android devices, fenced
    /// by daemon boot, so paired phones can stream them in chat sessions.
    Displays {
        snapshot: displays::DisplaySessions,
    },
    /// Long-polls up to [`ASK_WAIT`] for phones' on-demand live display frame requests.
    DisplayFrameAsks,
    BrowserLiveAsk,
    BrowserLiveAnswer {
        boot: String,
        id: changes::AskId,
        answer: browser_live::Answer,
    },
    DeviceLiveAsk,
    DeviceLiveAnswer {
        boot: String,
        id: changes::AskId,
        answer: device_live::Answer,
    },
    /// Sheprd's answer to a phone's [`displays::DisplayFrameAsk`].
    DisplayFrameAnswer {
        id: changes::AskId,
        answer: machines::FrameAnswer,
    },
    /// The desktop's local LLM provider plan usage snapshot, for phones'
    /// Settings > LLM Providers screen. Answered with whether a phone asked to
    /// refresh it.
    Usage {
        snapshot: usage::ProviderUsage,
    },
    /// Active virtual machine sessions on or borrowed by this computer, fenced
    /// by daemon boot, so paired phones know which chats are using a VM.
    Machines {
        snapshot: machines::MachineSessions,
    },
    /// Long-polls up to [`ASK_WAIT`] for phones' on-demand live VM frame requests.
    MachineFrameAsks,
    /// Sheprd's answer to a phone's [`machines::FrameAsk`].
    MachineFrameAnswer {
        id: changes::AskId,
        answer: machines::FrameAnswer,
    },
    /// A phone nearby starts pairing over Bluetooth, which Sheprd relays:
    /// the first step of the code exchange (`docs/ios-app-plan.md`,
    /// "Nearby pairing, exactly"). Refused unless a pairing dialog is open.
    NearbyStart {
        /// The phone's one-time P-256 key, SEC1 uncompressed, base64url.
        public_key: String,
    },
    /// The second step: the phone's nonce, answered with the daemon's and
    /// the sealed pairing token.
    NearbyReveal {
        session: String,
        nonce: String,
    },
    /// A paired phone near over Bluetooth says hello with its daily hint,
    /// which Sheprd relays: answered with a nonce, signed by this
    /// computer's CA (`docs/ios-app-plan.md`, "Presence, exactly").
    PresenceChallenge {
        hint: String,
    },
    /// The phone's signature over `herdr-presence-v1 || CA fingerprint ||
    /// nonce`; the nonce names the device it was given for.
    PresenceProve {
        nonce: String,
        signature: String,
    },
    /// Whether a proven phone's owner is at this computer: while near, the
    /// device's alerts are held. A mark not renewed lapses after two
    /// minutes.
    PresenceSet {
        device: DeviceId,
        near: bool,
    },
    /// The SSH and cloud hosts Sheprd connects to, which a phone paired
    /// here may be paired with too. Replaces the previous list.
    Hosts {
        hosts: Vec<hosts::Host>,
    },
    /// Takes the phones' requests to be paired with hosts that Sheprd
    /// has not taken yet.
    HostPairings,
    /// How Sheprd's attempt to pair `device` with `host` ended.
    HostPaired {
        device: DeviceId,
        host: hosts::HostId,
        /// The key of the request it took (`HostPairing::public_key`), so
        /// an attempt that outlasted a retry cannot answer the retry.
        /// Absent from an older Sheprd, which matches any request.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        public_key: Option<String>,
        outcome: hosts::HostOutcome,
    },
    /// The devices revoked here that hosts still hold.
    HostRevokes,
    /// A host no longer holds the device.
    HostRevoked(hosts::HostRevoke),
    /// This computer's tags: offers Sheprd's copy, if any, and answers with
    /// the ones that stand (`tags`).
    Tags {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        offer: Option<tags::ComputerTags>,
    },
    Labels {
        target: labels::Target,
        worktree: bool,
        edit: labels::Edit,
    },
    /// This computer's favorite agents: stars or unstars one pane, if
    /// `change` says so, and answers with the favorites that stand
    /// (`favorites`).
    Favorites {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        change: Option<favorites::Change>,
    },
    /// Which agents' replies were read here: marks panes read or unread,
    /// if `change` says so, and answers with the panes unread now (`read`).
    Read {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        change: Option<read::Change>,
    },
    /// This computer's text shortcuts: offers Sheprd's copy, if any, and
    /// answers with the ones that stand (`shortcuts`).
    Shortcuts {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        offer: Option<shortcuts::TextShortcuts>,
    },
    /// Relays Sheprd on another computer shares with this one, replacing
    /// what that computer shared before (`relays`). Answered with every
    /// relay the daemon listens on now. Sheprd never sends it to its own
    /// daemon, which follows `[remote] relays`.
    ShareRelays(relays::Offer),
    /// This computer's listen tokens changed (`app::relay_tokens`): read
    /// them again and reconnect the relays whose token changed. Answered
    /// with [`Response::Done`].
    RelayTokens,
    /// On a host: adds a phone another computer's user allowed, as
    /// `herdr-remote-control enroll` asks. Sheprd never sends it to its
    /// own daemon.
    Enroll(hosts::Enroll),
    /// On a host: adds a desktop another computer reached over SSH, as
    /// `sheprd-remote-control desktop-enroll` asks. Sheprd never sends it to
    /// its own daemon.
    DesktopEnroll(Box<desktop::DesktopEnroll>),
    /// The fleet (`fleet::sync::Ask`): its state, founding it, admitting
    /// and removing members, sharing hosts, and operations carried from
    /// another member.
    Fleet(Box<fleet::sync::Ask>),
    /// Where the app's updater stands, sent with each poll while a window
    /// runs it. Answered with whether a phone asked to update. `instance`
    /// names this run of the app: a request is only for the run a phone saw.
    AppUpdate {
        instance: u32,
        update: app_update::AppUpdate,
    },
    /// Takes pending exchanges during approved voice account pairings.
    VoiceAsks,
    VoiceAnswer {
        id: changes::AskId,
        answer: Option<voice::Answer>,
    },
    /// Takes phones' workspace questions, waiting up to [`ASK_WAIT`].
    ChangeAsks,
    /// What Sheprd found for an [`changes::Ask`].
    ChangeAnswer {
        id: changes::AskId,
        answer: changes::Answer,
    },
    /// What Sheprd did with a [`layout::Ask`].
    LayoutAnswer {
        id: changes::AskId,
        answer: layout::Answer,
    },
    /// Takes the phones' requests to carry their relay keys to another of
    /// their computers (`host_relay`) that Sheprd has not taken yet. An
    /// older daemon refuses it, and Sheprd then carries none.
    HostRelays,
    /// What carrying `relay` came to.
    HostRelayed {
        /// The phone, as this computer knows it.
        device: DeviceId,
        /// Boxed, as the largest request, so every request stays small.
        relay: Box<host_relay::Request>,
        outcome: Box<host_relay::Outcome>,
    },
    /// On a host: keeps a phone's relay keys, signed with its own device
    /// key there, as `herdr-remote-control relay-enroll` asks.
    RelayEnroll(Box<host_relay::Request>),
    /// Takes the phones' asks for Sheprd's GitHub sign-in, waiting up to
    /// [`ASK_WAIT`] for one. Sheprd sends it while a phone is connected or
    /// its status counts asks waiting (`Status::github_asks`).
    #[serde(rename = "github_lease_asks")]
    GitHubLeaseAsks {
        /// Sheprd's main github.com account now, which phones are told
        /// this computer lends; `None` when it has none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        login: Option<String>,
    },
    /// Sheprd's answer to a [`github::LeaseAsk`].
    #[serde(rename = "github_lease")]
    GitHubLease {
        id: changes::AskId,
        answer: github::LeaseAnswer,
    },
    /// How iPhone pushes leave this computer and how the last of each kind
    /// went (`push`). Read-only, and it names no token, handle, or device.
    /// An older daemon closes without answering.
    PushStatus,
    /// The pull request badges this daemon shows phones now, whether the
    /// desktop's lookups or its own: what Sheprd on another computer shows
    /// for this computer's workspaces, read with this computer's accounts.
    /// Read-only. An older daemon closes without answering.
    ShownPullRequests,
    /// Reserve a delegated chat on its coordinating Live Activity before its
    /// tab opens. An absent label withdraws a launch that failed.
    DelegatedLaunch {
        owner: sheprd_chat_protocol::brief::Delegation,
        child: sheprd_chat_protocol::EndpointId,
        label: Option<String>,
    },
    /// Sends each phone registered for alerts one sealed test alert now,
    /// through the push relay, as the phone's own Send Test Push does, and
    /// answers what came of each, within [`ASK_WAIT`]. An older daemon
    /// closes without answering.
    TestPush,
    /// Opens the install link of the shared `.ipa` whose store key is
    /// `file` (`sheprd://file/{file}`), on the nearest relay that serves
    /// them, as a phone asking for it does: [`Response::InstallLink`].
    InstallLink {
        file: String,
    },
    /// Agents driving a paired phone's app (`phone`): the phones that let
    /// them, or a drive, answered once the phone says what it did or
    /// [`ASK_WAIT`] passes. An older daemon closes without answering.
    Phone(phone::Ask),
    /// Active read-only session shares on this host, without any secrets.
    ShareList,
    /// Runs the exact host-side allowlist projection for `pane` under the
    /// chosen history/tool policy, without creating a share or grant, and
    /// draws the card its link would show.
    SharePreview {
        pane: String,
        #[serde(default)]
        mode: sharing::ShareMode,
        #[serde(default)]
        history: sharing::ShareHistory,
        #[serde(default)]
        include_tools: bool,
        #[serde(default)]
        card: sharing::ShareCard,
        /// How long the link would last, for the card's expiry.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lifetime_secs: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        endpoint: Option<sheprd_chat_protocol::EndpointId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<sharing::ShareSource>,
    },
    /// Owner-confirmed creation of a read-only share for `pane` and its first
    /// single-relay HTTPS invitation link.
    ShareCreate {
        pane: String,
        #[serde(default)]
        mode: sharing::ShareMode,
        #[serde(default)]
        history: sharing::ShareHistory,
        #[serde(default)]
        include_tools: bool,
        #[serde(default)]
        card: sharing::ShareCard,
        /// The previewed card to publish ([`sharing::CardImage::token`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_token: Option<String>,
        lifetime_secs: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        relay: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        endpoint: Option<sheprd_chat_protocol::EndpointId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<sharing::ShareSource>,
    },
    /// Queries a configured HTTPS relay's `/v1/info` capabilities for sharing
    /// (such as its static snapshot maximum duration).
    ShareRelayInfo {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        relay: Option<String>,
    },
    /// Revokes one grant on `share`, or stops the whole share when `grant` is
    /// omitted.
    ShareRevoke {
        share: uuid::Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grant: Option<uuid::Uuid>,
    },
    /// Owner kill switch: stops every active share and closes guest streams
    /// without touching agents or paired phones.
    ShareStopAll,
    /// The `sheprd modal secret` cards open in Sheprd, for phones to answer
    /// (`vault::Offer`). An older daemon closes without answering.
    SecretRequests(vault::Offer),
    /// A commit or tag to sign on a paired device (`signing`). An older
    /// daemon closes without answering.
    Signing(signing::Ask),
    /// Public identity and relay route of this daemon, for headless server
    /// bootstrapping (`sheprd-remote-control relay-info`).
    RelayInfo,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "response")]
pub enum Response {
    Status(Status),
    /// An install link opened for a shared app.
    InstallLink(InstallLink),
    Offer(Offer),
    Pairing(PairingState),
    /// A pairing link, and how long it may be claimed.
    PairLink {
        link: String,
        expires_in_ms: u64,
    },
    Devices {
        devices: Vec<Device>,
    },
    /// The request was carried out.
    Done,
    Error {
        code: ErrorCode,
        message: String,
    },
    NearbyStarted(NearbyStarted),
    NearbyRevealed(NearbyRevealed),
    /// The nonce a presence challenge asks the phone to sign, with this
    /// computer's CA certificate (DER) and its signature over
    /// `herdr-presence-challenge-v1 || nonce || device id`, all base64url.
    PresenceChallenge {
        certificate: String,
        nonce: String,
        signature: String,
    },
    /// The phone proved it is `device`. `addresses` is the computer's
    /// current origins sealed to the device's notify key, for the phone to
    /// find it again when its address changed; `None` when the device
    /// registered no key.
    PresenceProven {
        device: DeviceId,
        addresses: Option<String>,
    },
    HostPairings {
        pairings: Vec<hosts::HostPairing>,
    },
    HostRevokes {
        revokes: Vec<hosts::HostRevoke>,
    },
    Enrolled(hosts::Enrolled),
    DesktopEnrolled(desktop::DesktopEnrolled),
    Fleet(Box<fleet::sync::Answer>),
    Tags(tags::ComputerTags),
    Labels {
        tags: Vec<String>,
    },
    Favorites(favorites::Favorites),
    Read(read::Unread),
    Shortcuts(shortcuts::TextShortcuts),
    /// The relays the daemon listens on, its own and those shared with it.
    Relays {
        relays: Vec<String>,
    },
    /// Which of the offered secret requests phones answered.
    SecretRequests {
        answered: Vec<vault::Answered>,
    },
    AppUpdate {
        /// A phone asked to update since the last report. Taken by reading.
        requested: bool,
    },
    Usage {
        /// A phone asked to refresh LLM provider usage since the last report.
        /// Taken by reading.
        refresh_requested: bool,
    },
    VoiceAsks {
        asks: Vec<voice::Ask>,
    },
    ChangeAsks {
        asks: Vec<changes::Ask>,
        /// Changes phones ask for in Herdr 2 tabs' layouts. An older
        /// daemon sends none, and an older Sheprd leaves them to time out.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        layout: Vec<layout::Ask>,
    },
    HostRelays {
        jobs: Vec<host_relay::Job>,
    },
    Relayed(host_relay::Outcome),
    #[serde(rename = "github_lease_asks")]
    GitHubLeaseAsks {
        asks: Vec<github::LeaseAsk>,
    },
    PushStatus(push::PushStatus),
    ShownPullRequests(pull_requests::PullRequests),
    TestPushed(push::TestPushes),
    Phone(phone::Answer),
    Shares {
        shares: Vec<sharing::ShareSummary>,
    },
    SharePreview(sharing::SharePreview),
    ShareCreated(sharing::ShareCreated),
    ShareRelayInfo {
        relay: String,
        static_share_max_secs: Option<u32>,
    },
    BrowserLiveAsk {
        ask: Option<Box<browser_live::Ask>>,
    },
    DeviceLiveAsk {
        ask: Option<Box<device_live::Ask>>,
    },
    DisplayFrameAsks {
        asks: Vec<displays::DisplayFrameAsk>,
    },
    MachineFrameAsks {
        asks: Vec<machines::FrameAsk>,
    },
    RelayInfo(Box<RelayInfoReport>),
    Signing(signing::Answer),
}

/// Public identity and relay info reported by `sheprd-remote-control relay-info`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RelayInfoReport {
    pub computer: String,
    pub fingerprint: String,
    pub origins: Vec<String>,
    pub identity: String,
    pub route: String,
    pub relays: Vec<String>,
}

/// The daemon's answer to a nearby phone's first step, the same JSON over
/// `POST /api/nearby/start` and the control socket.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NearbyStarted {
    pub session: String,
    /// The name the phone shows for this computer.
    pub computer: String,
    /// SHA-256 of the certificate authority, 64 uppercase hex digits.
    pub fingerprint: String,
    /// The daemon's one-time P-256 key, SEC1 uncompressed, base64url.
    pub public_key: String,
    /// SHA-256 of the domain, both keys, and the daemon's nonce, base64url:
    /// the daemon cannot change its nonce after seeing the phone's.
    pub commit: String,
}

/// The daemon's answer to the second step.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NearbyRevealed {
    /// The daemon's nonce, base64url.
    pub nonce: String,
    /// AES-256-GCM nonce then ciphertext of `{"token", "origins"}`, base64url.
    pub sealed: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// No such pairing, or it expired.
    UnknownPairing,
    /// No such device.
    UnknownDevice,
    /// The pairing is not waiting for an answer (not claimed yet, or done).
    NotClaimed,
    /// The request does not fit this daemon's version.
    Unsupported,
    /// Nearby pairing needs the pairing dialog open on the computer.
    NoPairing,
    /// A pairing link needs this computer to listen on a relay; an install
    /// link, on one that serves them.
    NoRelays,
    /// The shared file is not an iOS app that can be installed.
    NotAnApp,
    /// The daemon could not write its state; nothing changed, and the
    /// same request may succeed later.
    Unsaved,
    /// No such chat pane is attached on this daemon.
    UnknownChat,
    /// No such active share or grant.
    UnknownShare,
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Status {
    /// The local Herdr session whose workspaces this daemon exposes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub boot_id: String,
    /// Interface metadata keyed by advertised origin; absent on older daemons.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub address_details: std::collections::BTreeMap<String, AddressDetails>,
    /// The daemon's version, for Sheprd to restart an older one.
    pub version: String,
    /// The port HTTPS listens on.
    pub port: u16,
    /// Who holds `port` while the daemon serves phones through its relays
    /// alone, until the port frees; absent when it has the port, or the
    /// daemon is older.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port_held_by: Option<String>,
    /// Every `https://` origin the certificate covers, Tailscale first, then LAN.
    pub addresses: Vec<String>,
    /// SHA-256 of the certificate authority, colon-separated hex.
    pub fingerprint: String,
    /// The name this computer gives itself, which phones show.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub computer: String,
    /// Whether the daemon reaches a Herdr daemon on this machine.
    pub herdr: bool,
    pub chats: usize,
    pub devices: usize,
    /// Devices with an open stream now.
    pub connected: usize,
    /// Phones' asks for Sheprd's GitHub sign-in waiting to be taken
    /// (`Request::GitHubLeaseAsks`); an older daemon has none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub github_asks: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub voice_asks: usize,
    /// Each relay this computer listens on, by endpoint; absent when it
    /// listens on none, or the daemon is older.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub relays: std::collections::BTreeMap<String, RelayStatus>,
    /// Each pane this computer shares now, with how many guests read it;
    /// absent when it shares none, or the daemon is older.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub shares: std::collections::BTreeMap<String, usize>,
    /// The web share (`[remote] web_share`), when it is on; an older daemon
    /// leaves it out. Boxed, as it is rare and the status is kept by value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<Box<WebShareState>>,
}

/// Where the web share stands (`docs/web-share-plan.md`): this computer's
/// own web app at a public HTTPS address under its relay's web zone.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum WebShareState {
    /// Waiting for the first relay to answer.
    Waiting,
    /// The first relay offers no web shares.
    NoZone { relay: String },
    /// Getting the share's certificate from the ACME CA.
    Issuing { url: String },
    /// Browsers reach the web app at `url` until the certificate expires,
    /// in seconds since the Unix epoch; it is renewed well before.
    /// `warning` is set if Certificate Transparency lists an unexpired
    /// certificate for this host that this computer did not request.
    Ready {
        url: String,
        expires: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        warning: Option<String>,
    },
    /// The last attempt failed; another follows.
    Failed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        error: String,
    },
}

/// One relay as `sheprd remote status` shows it: where it stands, and the
/// label `[remote] relays` gives it, whose fields an older daemon omits.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RelayStatus {
    #[serde(flatten)]
    pub label: crate::relay_label::RelayLabel,
    #[serde(flatten)]
    pub state: RelayState,
    /// Whether the daemon listens there with a listen token, its own or
    /// one shared with it. An older daemon leaves it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub token: bool,
    /// Longest lifetime (seconds) this relay holds static snapshots, when
    /// known from `/v1/info`; absent on older daemons or relays without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_share_max_secs: Option<u32>,
}

impl From<RelayState> for RelayStatus {
    fn from(state: RelayState) -> Self {
        Self {
            label: crate::relay_label::RelayLabel::default(),
            state,
            token: false,
            static_share_max_secs: None,
        }
    }
}

/// Where one relay stands.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum RelayState {
    /// Configured, not connected: no paired device can dial in yet, so the
    /// daemon connects once one gives its relay keys or a pairing opens.
    Standby,
    Connecting,
    Listening {
        /// The round trip to the relay, in milliseconds, which tells how
        /// near it is; absent until measured, or from an older daemon. An
        /// older app reads the state and ignores it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rtt_ms: Option<u32>,
    },
    /// The last attempt failed; another follows.
    Failed {
        error: String,
    },
}

/// What the pairing dialog shows: a QR of `url`, valid until `expires_in_ms`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub address_details: std::collections::BTreeMap<String, AddressDetails>,
    pub id: PairingId,
    /// `https://ADDRESS:PORT/pair#t=TOKEN&fp=FINGERPRINT`.
    pub url: String,
    pub fingerprint: String,
    pub expires_in_ms: u64,
    /// Every origin the phone may reach this computer at.
    pub addresses: Vec<String>,
}

/// Observed on the daemon's host, never inferred from the GUI host's adapters.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AddressDetails {
    pub interfaces: Vec<String>,
    pub kind: AddressKind,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddressKind {
    // keep-sorted start
    Bridge,
    Local,
    Loopback,
    Tailscale,
    // keep-sorted end
    // Serde's forward-compatible fallback must be last.
    #[default]
    #[serde(other)]
    Other,
}

impl AddressKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bridge => "Network bridge",
            Self::Local => "Local network",
            Self::Loopback => "This computer only",
            Self::Other => "Network address",
            Self::Tailscale => "Tailscale",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum PairingState {
    /// No phone has claimed the token yet.
    Waiting {
        expires_in_ms: u64,
        /// The code a nearby phone or computer agreed on over Bluetooth and
        /// shows already, before it claims: the dialog shows it too, so
        /// both screens show it at once. The claim brings it again.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        nearby_code: Option<String>,
    },
    /// A phone claimed it: the dialog shows its name and the matching code
    /// and asks the user.
    Claimed {
        device_name: String,
        code: String,
        /// The origin of the Home Screen app that claimed it, when that app
        /// was installed from another computer: approving admits it to this
        /// computer's API, so the dialog names it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<String>,
        /// Another computer's Sheprd asking to open terminals here over SSH,
        /// through this computer's relays: approving adds its key to
        /// `~/.ssh/authorized_keys`, so the dialog says so.
        #[serde(default, skip_serializing_if = "is_no")]
        ssh: bool,
        /// What that computer asked of the fleet beside pairing: to join
        /// this computer's, or to bring this computer into its own
        /// (`fleet::bluetooth`). The dialog says so, with a line to agree.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fleet: Option<fleet::bluetooth::Asked>,
    },
    Approved {
        device: DeviceId,
    },
    Denied,
    Expired,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    /// Milliseconds since the Unix epoch.
    pub created_ms: u64,
    pub last_seen_ms: Option<u64>,
    /// Whether it receives push notifications.
    pub push: bool,
    /// Whether it has a stream open now.
    pub connected: bool,
    /// Whether it may borrow this computer's GitHub sign-in (`github`).
    #[serde(default = "yes")]
    pub share_github: bool,
    /// The computer that vouched for it, when another computer's user
    /// allowed it (`hosts`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// The other hosts it was paired with from here, or may be.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<hosts::HostLink>,
}

mod defaults;
use defaults::{is_no, is_yes, is_zero, yes};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
