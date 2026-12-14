//! Live VM session tracking and low-bandwidth adaptive frame capture shared
//! by the desktop ACP chat viewer and the remote control daemon for phones.
//!
//! Tracks which chat panes are using which local or borrowed virtual machines,
//! provides adaptive frame pacing (fast when changing or when an agent acts on
//! the VM, exponential backoff when idle, plus an ultra-low-bandwidth Slow/Eco
//! mode), and caches captured frames briefly so concurrent desktop + mobile
//! viewers share one guest capture.

mod bindings;
mod cadence;
use bindings::{BINDING_TTL, PaneBinding, PaneMachines};
pub(crate) use cadence::{Cadence, StreamMode};

#[cfg(any(target_os = "macos", target_os = "linux"))]
use crate::machine::{agent, remote::frame::Frame};
use crate::{
    browser::{Location, Store},
    control::protocol::{
        lend::{LendAnswer, LendCall, LendRequest, MAX_FRAME_WIDTH, MIN_FRAME_WIDTH},
        tabs::{MachineButton, MachineModifier, TabOp},
    },
    machine::remote::link,
    teleport::Host,
};
use base64::Engine as _;
use gpui::{App, AsyncApp, Global, RenderImage, Task};
use sheprd_chat_protocol::{EntryKind, ToolKind, Transcript};
use sheprd_remote_control::control::machines::{
    FrameAnswer, FrameFailure, MAX_ACTION_CHARS, MAX_FRAME_JPEG_BYTES, MAX_LINKS_PER_MACHINE,
    MAX_MACHINES, MachineSession, MachineSessions, normalize_quality, normalize_width,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
    time::{Duration, Instant},
};

/// Short TTL for sharing one captured frame across desktop + mobile viewers.
const CACHE_TTL: Duration = Duration::from_millis(200);
/// Maximum cached frames across all VMs and size buckets.
const MAX_CACHED: usize = 16;
/// Maximum pane bindings kept in memory.
const MAX_BINDINGS: usize = 128;

/// Resolved VM associated with a chat pane.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BoundMachine {
    pub(crate) name: String,
    pub(crate) os: String,
    pub(crate) state: String,
    /// `(endpoint_id, label)` when borrowed from another Mac; `None` when local.
    pub(crate) remote: Option<(String, String)>,
    pub(crate) claimed: bool,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct FrameCacheKey {
    name: String,
    remote_endpoint: Option<String>,
    width: u32,
    quality: u8,
}

#[derive(Clone)]
struct CachedFrame {
    hash: String,
    width: u32,
    height: u32,
    jpeg: Arc<[u8]>,
    captured_at: Instant,
}

/// Captured frame ready for desktop painting or forwarding to phones.
#[derive(Clone, Debug)]
pub(crate) struct CapturedFrame {
    pub(crate) hash: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// `None` when unchanged since the requested `since` hash.
    pub(crate) jpeg: Option<Arc<[u8]>>,
}

impl CapturedFrame {
    /// The frame with its picture decoded, when it has a new one. Slow: run it
    /// on a worker.
    pub(crate) fn decode(self) -> Result<(Self, Option<Arc<RenderImage>>), FrameFailure> {
        let picture = self
            .jpeg
            .as_deref()
            .map(|jpeg| super::picture::decode(jpeg, image::ImageFormat::Jpeg))
            .transpose()
            .map_err(|_| FrameFailure::Unavailable)?;
        Ok((self, picture))
    }
}

/// Kind of agent interaction recorded on a VM, used for live Muse-style overlays.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ActionKind {
    Click { x: u32, y: u32, count: u8 },
    Type,
    Key,
    Exec,
    Screenshot,
}

/// Most recent agent interaction on a VM.
#[derive(Clone, Debug)]
pub(crate) struct MachineAction {
    pub(crate) seq: u64,
    pub(crate) kind: ActionKind,
    pub(crate) label: String,
    pub(crate) at: Instant,
}

/// App-wide live VM binding registry and short-TTL frame cache.
#[derive(Default)]
pub(crate) struct LiveMachines {
    panes: HashMap<String, PaneMachines>,
    activity: HashMap<(String, Option<String>), u64>,
    actions: HashMap<(String, Option<String>), MachineAction>,
    cache: HashMap<FrameCacheKey, CachedFrame>,
    version: u64,
}

impl Global for LiveMachines {}

impl LiveMachines {
    fn bump_version(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    fn prune(&mut self, now: Instant) {
        self.panes.retain(|_, machines| machines.prune(now));
        self.cache
            .retain(|_, cached| now.saturating_duration_since(cached.captured_at) <= CACHE_TTL * 4);
    }
}

/// Records that `pane` used or claimed VM `name` (locally or on `remote`).
pub(crate) fn note_pane_use(
    pane: Option<String>,
    name: String,
    remote: Option<(String, String)>,
    claimed: bool,
    cx: &mut App,
) {
    let now = Instant::now();
    let host_id = remote.as_ref().map(|(id, _)| id.clone());
    let live = cx.default_global::<LiveMachines>();
    live.prune(now);
    *live.activity.entry((name.clone(), host_id)).or_default() += 1;
    if let Some(pane) = pane.filter(|p| !p.is_empty()) {
        if live.panes.len() >= MAX_BINDINGS
            && !live.panes.contains_key(&pane)
            && let Some(oldest) = live
                .panes
                .iter()
                .min_by_key(|(_, machines)| machines.last_used())
                .map(|(k, _)| k.clone())
        {
            live.panes.remove(&oldest);
        }
        live.panes.entry(pane).or_default().note(
            PaneBinding {
                name,
                remote,
                claimed,
                updated_at: now,
            },
            in_use,
        );
    }
    live.bump_version();
}

/// Records an agent interaction (`click`, `type`, `key`, `exec`, `screenshot`)
/// on VM `name` so desktop chats auto-surface with live overlays and phones in
/// "On action" mode capture a fresh frame immediately.
pub(crate) fn note_action(
    pane: Option<String>,
    name: String,
    remote: Option<(String, String)>,
    kind: ActionKind,
    label: String,
    cx: &mut App,
) {
    let host_id = remote.as_ref().map(|(id, _)| id.clone());
    note_pane_use(pane, name.clone(), remote, false, cx);
    let sanitized = sanitize_action_label(&label);
    let key = (name, host_id);
    let live = cx.default_global::<LiveMachines>();
    let seq = live.activity.get(&key).copied().unwrap_or(1);
    live.actions.insert(
        key,
        MachineAction {
            seq,
            kind,
            label: sanitized,
            at: Instant::now(),
        },
    );
    live.bump_version();
    cx.refresh_windows();
}

/// Advances `action_seq` once an agent action completes so mobile viewers in
/// "On action" mode capture the final post-action screen (without re-firing
/// desktop click ripples).
pub(crate) fn note_action_finished(name: String, host_id: Option<String>, cx: &mut App) {
    let key = (name, host_id);
    let live = cx.default_global::<LiveMachines>();
    let seq = {
        let entry = live.activity.entry(key.clone()).or_default();
        *entry += 1;
        *entry
    };
    if let Some(action) = live.actions.get_mut(&key) {
        action.seq = seq;
    }
    live.bump_version();
    cx.refresh_windows();
}

/// Summarizes an interactive VM `TabOp` into an `ActionKind` and a concise,
/// privacy-safe label for live overlays (never exposing typed text or command
/// arguments).
pub(crate) fn describe_tab_op(op: &TabOp) -> Option<(ActionKind, String)> {
    match op {
        TabOp::MachineClick {
            x,
            y,
            button,
            count,
            ..
        } => {
            let verb = match (button, *count) {
                (MachineButton::Right, _) => "Right-clicking",
                (MachineButton::Left, 2) => "Double-clicking",
                (MachineButton::Left, 3) => "Triple-clicking",
                (MachineButton::Left, _) => "Clicking",
            };
            Some((
                ActionKind::Click {
                    x: *x,
                    y: *y,
                    count: *count,
                },
                format!("{verb} ({x}, {y})"),
            ))
        }
        TabOp::MachineType { text, .. } => {
            let n = text.chars().count();
            Some((ActionKind::Type, format!("Typing {n} chars")))
        }
        TabOp::MachineKey { key, modifiers, .. } => {
            let mut combo = String::new();
            for m in modifiers {
                combo.push_str(match m {
                    MachineModifier::Cmd => "⌘",
                    MachineModifier::Control => "⌃",
                    MachineModifier::Option => "⌥",
                    MachineModifier::Shift => "⇧",
                    MachineModifier::Fn => "fn+",
                });
            }
            combo.push_str(key);
            Some((ActionKind::Key, format!("Pressing {combo}")))
        }
        TabOp::MachineExec { command, .. } => {
            let bin = command
                .first()
                .and_then(|s| s.rsplit('/').next())
                .filter(|s| !s.is_empty())
                .unwrap_or("command");
            Some((ActionKind::Exec, format!("Running {bin}")))
        }
        TabOp::MachineScreenshot { .. } => {
            Some((ActionKind::Screenshot, "Taking screenshot".into()))
        }
        _ => None,
    }
}

/// Returns the most recent agent interaction on VM `(name, host_id)`, if any.
pub(crate) fn last_action(name: &str, host_id: Option<&str>, cx: &App) -> Option<MachineAction> {
    let key = (name.to_owned(), host_id.map(str::to_owned));
    cx.try_global::<LiveMachines>()
        .and_then(|live| live.actions.get(&key).cloned())
}

fn sanitize_action_label(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_ACTION_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Working".into()
    } else {
        trimmed.to_owned()
    }
}

/// Records that `pane` released its claim on VM `name`, local or on the
/// computer `host_id`.
pub(crate) fn note_pane_release(
    pane: Option<String>,
    name: &str,
    host_id: Option<&str>,
    cx: &mut App,
) {
    let live = cx.default_global::<LiveMachines>();
    if let Some(pane) = pane
        && let Some(binding) = live
            .panes
            .get_mut(&pane)
            .and_then(|machines| machines.get_mut(name, host_id))
    {
        binding.claimed = false;
        binding.updated_at = Instant::now();
    }
    let key = (name.to_owned(), host_id.map(str::to_owned));
    *live.activity.entry(key).or_default() += 1;
    live.bump_version();
}

/// Current activity sequence number for VM `(name, host_id)`.
pub(crate) fn activity_seq(name: &str, host_id: Option<&str>, cx: &App) -> u64 {
    let key = (name.to_owned(), host_id.map(str::to_owned));
    cx.try_global::<LiveMachines>()
        .and_then(|live| live.activity.get(&key).copied())
        .unwrap_or(0)
}

/// Monotonic version of the pane->machine binding table.
pub(crate) fn registry_version(cx: &App) -> u64 {
    cx.try_global::<LiveMachines>()
        .map_or(0, |live| live.version)
}

/// Resolves the active VM for a chat pane, checking:
/// 1. Direct pane binding (from `sheprd machine` commands / claims).
/// 2. Open VM tab in the chat's workspace.
/// 3. Recent `sheprd machine` tool call in the chat transcript matching a running VM.
pub(crate) fn for_chat(
    pane_id: &str,
    workspace_id: Option<&str>,
    transcript: &Transcript,
    cx: &App,
) -> Option<BoundMachine> {
    if let Some(binding) = cx
        .try_global::<LiveMachines>()
        .and_then(|live| live.panes.get(pane_id))
        .and_then(|machines| machines.shown(in_use))
    {
        return Some(bound(binding));
    }

    if let Some(workspace_id) = workspace_id
        && let Some(store) = cx.try_global::<Store>()
    {
        for tab in store.tabs() {
            if tab.workspace_id != workspace_id {
                continue;
            }
            match tab.location.as_ref() {
                Some(Location::Machine { name }) => {
                    let (os, state) = machine_os_and_state(name.as_str(), false);
                    if matches!(state.as_str(), "running" | "starting") {
                        return Some(BoundMachine {
                            name: name.to_string(),
                            os,
                            state,
                            remote: None,
                            claimed: false,
                        });
                    }
                }
                Some(Location::RemoteMachine { endpoint, name }) => {
                    return Some(BoundMachine {
                        name: name.to_string(),
                        os: "macos".into(),
                        state: "running".into(),
                        remote: Some((endpoint.clone(), endpoint.clone())),
                        claimed: false,
                    });
                }
                _ => {}
            }
        }
    }

    if let Some(name) = mentioned_running_machine(transcript) {
        let (os, state) = machine_os_and_state(&name, false);
        return Some(BoundMachine {
            name,
            os,
            state,
            remote: None,
            claimed: false,
        });
    }

    None
}

fn bound(binding: &PaneBinding) -> BoundMachine {
    let (os, state) = machine_os_and_state(&binding.name, binding.remote.is_some());
    BoundMachine {
        name: binding.name.clone(),
        os,
        state,
        remote: binding.remote.clone(),
        claimed: binding.claimed,
    }
}

/// Whether the machine runs or starts, so a viewer has something to show.
fn in_use(binding: &PaneBinding) -> bool {
    let state = machine_state(&binding.name, binding.remote.is_some());
    matches!(state, "running" | "starting")
}

/// The running machines `pane_id` uses, by name: what its viewer can turn to.
pub(crate) fn machines_of(pane_id: &str, cx: &App) -> Vec<BoundMachine> {
    let mut machines: Vec<BoundMachine> = cx
        .try_global::<LiveMachines>()
        .and_then(|live| live.panes.get(pane_id))
        .into_iter()
        .flat_map(PaneMachines::iter)
        .filter(|binding| in_use(binding))
        .map(bound)
        .collect();
    // Not by last use, so the choices keep their places.
    machines.sort_by(|a, b| (&a.name, &a.remote).cmp(&(&b.name, &b.remote)));
    machines
}

/// Keeps `pane_id`'s viewer on the machine the person picked until it stops.
pub(crate) fn pick_machine(pane_id: &str, name: &str, host_id: Option<&str>, cx: &mut App) {
    let live = cx.default_global::<LiveMachines>();
    if let Some(machines) = live.panes.get_mut(pane_id) {
        machines.pick(name, host_id);
        live.bump_version();
    }
}

/// Builds the bounded `MachineSessions` snapshot advertised to paired phones.
pub(crate) fn remote_snapshot(boot_id: String, cx: &App) -> MachineSessions {
    let mut by_key: BTreeMap<(String, Option<String>), MachineSession> = BTreeMap::new();

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    for name in crate::machine::running() {
        let (os, state) = machine_os_and_state(name.as_str(), false);
        by_key.insert(
            (name.to_string(), None),
            MachineSession {
                name: name.to_string(),
                os,
                state,
                host: None,
                host_id: None,
                panes: Vec::new(),
                workspaces: Vec::new(),
                action_seq: 0,
                last_action: None,
            },
        );
    }

    if let Some(live) = cx.try_global::<LiveMachines>() {
        let now = Instant::now();
        for (pane_id, machines) in &live.panes {
            // Only the shown one: phones take the first that lists the pane.
            let Some(binding) = machines.shown(in_use) else {
                continue;
            };
            if !binding.claimed && now.saturating_duration_since(binding.updated_at) >= BINDING_TTL
            {
                continue;
            }
            let host_id = binding.remote.as_ref().map(|(id, _)| id.clone());
            let host = binding.remote.as_ref().map(|(_, label)| label.clone());
            let (os, state) = machine_os_and_state(&binding.name, binding.remote.is_some());
            if !binding.claimed && !matches!(state.as_str(), "running" | "starting") {
                continue;
            }
            let entry = by_key
                .entry((binding.name.clone(), host_id.clone()))
                .or_insert_with(|| MachineSession {
                    name: binding.name.clone(),
                    os,
                    state,
                    host,
                    host_id,
                    panes: Vec::new(),
                    workspaces: Vec::new(),
                    action_seq: 0,
                    last_action: None,
                });
            if entry.panes.len() < MAX_LINKS_PER_MACHINE && !entry.panes.contains(pane_id) {
                entry.panes.push(pane_id.clone());
            }
        }
    }

    if let Some(store) = cx.try_global::<Store>() {
        for tab in store.tabs() {
            match tab.location.as_ref() {
                Some(Location::Machine { name }) => {
                    if let Some(entry) = by_key.get_mut(&(name.to_string(), None))
                        && entry.workspaces.len() < MAX_LINKS_PER_MACHINE
                        && !entry.workspaces.contains(&tab.workspace_id)
                    {
                        entry.workspaces.push(tab.workspace_id.clone());
                    }
                }
                Some(Location::RemoteMachine { endpoint, name }) => {
                    let entry = by_key
                        .entry((name.to_string(), Some(endpoint.clone())))
                        .or_insert_with(|| MachineSession {
                            name: name.to_string(),
                            os: "macos".into(),
                            state: "running".into(),
                            host: Some(endpoint.clone()),
                            host_id: Some(endpoint.clone()),
                            panes: Vec::new(),
                            workspaces: Vec::new(),
                            action_seq: 0,
                            last_action: None,
                        });
                    if entry.workspaces.len() < MAX_LINKS_PER_MACHINE
                        && !entry.workspaces.contains(&tab.workspace_id)
                    {
                        entry.workspaces.push(tab.workspace_id.clone());
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(live) = cx.try_global::<LiveMachines>() {
        let now = Instant::now();
        for (key, session) in &mut by_key {
            if let Some(action) = live.actions.get(key) {
                session.action_seq = action.seq;
                if now.saturating_duration_since(action.at) < Duration::from_secs(12) {
                    session.last_action = Some(action.label.clone());
                }
            } else if let Some(&seq) = live.activity.get(key) {
                session.action_seq = seq;
            }
        }
    }

    for session in by_key.values_mut() {
        session.panes.sort();
        session.workspaces.sort();
    }
    let machines: Vec<MachineSession> = by_key.into_values().take(MAX_MACHINES).collect();
    MachineSessions { boot_id, machines }
}

/// Captures a scaled JPEG frame for a local or borrowed VM, checking the short
/// host-side cache first so concurrent desktop + mobile viewers share one capture.
pub(crate) fn capture(
    name: String,
    remote: Option<(Host, String, String)>,
    width: u32,
    quality: u8,
    since: Option<String>,
    cx: &mut App,
) -> Task<Result<CapturedFrame, FrameFailure>> {
    let width = normalize_width(Some(width));
    let quality = normalize_quality(Some(quality));
    let cache_key = FrameCacheKey {
        name: name.clone(),
        remote_endpoint: remote.as_ref().map(|(_, endpoint, _)| endpoint.clone()),
        width,
        quality,
    };
    if let Some(cached) = cx
        .try_global::<LiveMachines>()
        .and_then(|live| live.cache.get(&cache_key))
        .filter(|cached| cached.captured_at.elapsed() <= CACHE_TTL)
    {
        let jpeg = if since.as_deref() == Some(cached.hash.as_str()) {
            None
        } else {
            Some(cached.jpeg.clone())
        };
        return Task::ready(Ok(CapturedFrame {
            hash: cached.hash.clone(),
            width: cached.width,
            height: cached.height,
            jpeg,
        }));
    }

    if let Some((host, _endpoint, label)) = remote {
        let request = LendRequest::Frame {
            name: name.clone(),
            width: width.clamp(MIN_FRAME_WIDTH, MAX_FRAME_WIDTH),
            since,
        };
        let background = cx.background_executor().clone();
        let fetched = background.spawn(async move {
            let call = LendCall {
                borrower: link::BORROWER.clone(),
                owner: "live session viewer".to_owned(),
                request,
            };
            match link::run(
                &host,
                &label,
                &call,
                Duration::from_secs(15),
                &Default::default(),
            ) {
                Ok(LendAnswer::Frame {
                    hash,
                    width,
                    height,
                    jpeg,
                }) => {
                    if width == 0
                        || height == 0
                        || width > super::stream::MAX_SCREEN_DIMENSION
                        || height > super::stream::MAX_SCREEN_DIMENSION
                    {
                        return Err(FrameFailure::Unavailable);
                    }
                    let bytes = match jpeg {
                        Some(encoded) => {
                            let raw = base64::engine::general_purpose::STANDARD
                                .decode(encoded)
                                .map_err(|_| FrameFailure::Unavailable)?;
                            if raw.is_empty()
                                || raw.len() > MAX_FRAME_JPEG_BYTES
                                || super::stream::validate_jpeg_dimensions(&raw, (width, height))
                                    .is_none()
                            {
                                return Err(FrameFailure::Unavailable);
                            }
                            Some(Arc::<[u8]>::from(raw))
                        }
                        None => None,
                    };
                    Ok(CapturedFrame {
                        hash,
                        width,
                        height,
                        jpeg: bytes,
                    })
                }
                Ok(_) | Err(_) => Err(FrameFailure::Unavailable),
            }
        });
        return cx.spawn(async move |cx: &mut AsyncApp| {
            let result = fetched.await;
            if let Ok(ref captured) = result {
                cache_frame(cache_key, captured, cx);
            }
            result
        });
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let Ok(parsed_name) = crate::machine::Name::try_from(name.clone()) else {
            return Task::ready(Err(FrameFailure::NotFound));
        };
        if crate::machine::status(&parsed_name) != crate::machine::Status::Running {
            return Task::ready(Err(FrameFailure::NotRunning));
        }
        // Serve directly from the persistent guest push stream when active
        // (zero extra guest capture). When a higher-res/higher-quality desktop
        // viewer is sharing the stream, downscale/re-encode on the host and
        // cache so Eco phones never download desktop-sized JPEGs.
        if let Some(streamed) = super::stream::touch_remote_frame(&name, width, quality, cx) {
            if streamed.encoded_width <= width && streamed.encoded_quality <= quality {
                let jpeg = if since.as_deref() == Some(streamed.hash.as_str()) {
                    None
                } else {
                    Some(streamed.jpeg.clone())
                };
                return Task::ready(Ok(CapturedFrame {
                    hash: streamed.hash.clone(),
                    width: streamed.width,
                    height: streamed.height,
                    jpeg,
                }));
            }
            let derived_hash = format!("{}-{width}-{quality}", streamed.hash);
            if since.as_deref() == Some(derived_hash.as_str()) {
                return Task::ready(Ok(CapturedFrame {
                    hash: derived_hash,
                    width: streamed.width,
                    height: streamed.height,
                    jpeg: None,
                }));
            }
            let background = cx.background_executor().clone();
            let transcoded = background.spawn(async move {
                crate::machine::remote::frame::transcode_jpeg(
                    &streamed.jpeg,
                    (streamed.width, streamed.height),
                    &streamed.hash,
                    width,
                    quality,
                    since.as_deref(),
                )
                .map(|frame| CapturedFrame {
                    hash: frame.hash,
                    width: frame.width,
                    height: frame.height,
                    jpeg: frame.jpeg.map(Arc::<[u8]>::from),
                })
                .map_err(|_| FrameFailure::Unavailable)
            });
            return cx.spawn(async move |cx: &mut AsyncApp| {
                let result = transcoded.await;
                if let Ok(ref captured) = result {
                    cache_frame(cache_key, captured, cx);
                }
                result
            });
        }
        use sheprd_machine_protocol::Error::Refused;

        let task = agent::frame(&parsed_name, width, quality, since, cx);
        cx.spawn(async move |cx: &mut AsyncApp| {
            let result = match task.await {
                Ok(Frame {
                    hash,
                    width,
                    height,
                    jpeg,
                }) => {
                    let jpeg = jpeg.map(Arc::<[u8]>::from);
                    Ok(CapturedFrame {
                        hash,
                        width,
                        height,
                        jpeg,
                    })
                }
                Err(agent::Error::NotRunning(_)) => Err(FrameFailure::NotRunning),
                Err(agent::Error::Protocol(Refused {
                    refusal: agent::Refusal::NotReady,
                    ..
                })) => Err(FrameFailure::NotReady),
                Err(agent::Error::Protocol(Refused {
                    refusal: agent::Refusal::Unsupported,
                    ..
                })) => Err(FrameFailure::Unsupported),
                Err(_) => Err(FrameFailure::Unavailable),
            };
            if let Ok(ref captured) = result {
                cache_frame(cache_key, captured, cx);
            }
            result
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (cache_key, since);
        Task::ready(Err(FrameFailure::Unsupported))
    }
}

/// Converts a captured frame result into the remote control `FrameAnswer`.
pub(crate) fn to_remote_answer(result: Result<CapturedFrame, FrameFailure>) -> FrameAnswer {
    match result {
        Ok(captured) => FrameAnswer::Frame {
            hash: captured.hash,
            width: captured.width,
            height: captured.height,
            jpeg: captured
                .jpeg
                .map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes)),
        },
        Err(failure) => FrameAnswer::Failed { failure },
    }
}

fn cache_frame(key: FrameCacheKey, captured: &CapturedFrame, cx: &mut AsyncApp) {
    let Some(jpeg) = captured.jpeg.clone() else {
        return;
    };
    let hash = captured.hash.clone();
    let (width, height) = (captured.width, captured.height);
    cx.update(|cx| {
        let live = cx.default_global::<LiveMachines>();
        if live.cache.len() >= MAX_CACHED
            && !live.cache.contains_key(&key)
            && let Some(oldest) = live
                .cache
                .iter()
                .min_by_key(|(_, entry)| entry.captured_at)
                .map(|(k, _)| k.clone())
        {
            live.cache.remove(&oldest);
        }
        live.cache.insert(
            key,
            CachedFrame {
                hash,
                width,
                height,
                jpeg,
                captured_at: Instant::now(),
            },
        );
    });
}

fn machine_os_and_state(name: &str, remote: bool) -> (String, String) {
    let state = machine_state(name, remote).to_owned();
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if !remote
        && let Some(os) = crate::machine::Name::try_from(name.to_owned())
            .ok()
            .and_then(|name| crate::machine::guest_os(&name))
    {
        return (os.name().to_owned(), state);
    }
    ("macos".into(), state)
}

fn machine_state(name: &str, remote: bool) -> &'static str {
    if remote {
        return "running";
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let Ok(parsed) = crate::machine::Name::try_from(name.to_owned()) {
        return match crate::machine::status(&parsed) {
            crate::machine::Status::Running => "running",
            crate::machine::Status::Starting => "starting",
            crate::machine::Status::Saving => "saving",
            crate::machine::Status::Stopped => "stopped",
            crate::machine::Status::Failed(_) => "failed",
        };
    }
    let _ = name;
    "stopped"
}

/// Scans the most recent tool calls in `transcript` for a `sheprd machine`
/// invocation targeting a currently running local VM.
fn mentioned_running_machine(transcript: &Transcript) -> Option<String> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let running: BTreeSet<String> = crate::machine::running()
        .into_iter()
        .map(|name| name.to_string())
        .collect();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let running: BTreeSet<String> = BTreeSet::new();

    if running.is_empty() {
        return None;
    }
    for entry in transcript.entries.iter().rev().take(64) {
        let EntryKind::Tool(tool) = &entry.kind else {
            continue;
        };
        if tool.kind != ToolKind::Execute {
            continue;
        }
        if let Some(name) = extract_machine_from_command(&tool.title, &running) {
            return Some(name);
        }
    }
    None
}

/// Extracts a running VM name from a shell command string like
/// `sheprd machine exec linux-dev -- ls` or `sheprd machine claim my-mac`.
pub(crate) fn extract_machine_from_command(
    command: &str,
    running: &BTreeSet<String>,
) -> Option<String> {
    let tokens: Vec<&str> = command.split_whitespace().collect();
    for window in tokens.windows(2) {
        let is_sheprd = window[0] == "sheprd" || window[0].ends_with("/sheprd");
        if is_sheprd && window[1] == "machine" {
            for token in tokens.iter().skip(2) {
                let cleaned = token.trim_matches(|c| c == '"' || c == '\'');
                if running.contains(cleaned) {
                    return Some(cleaned.to_owned());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests;
