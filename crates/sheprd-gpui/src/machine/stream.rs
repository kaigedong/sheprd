//! Persistent raw-binary push stream hub over vsock for local VMs.
//!
//! Opens at most one vsock connection (`op: "stream"`) per actively watched
//! local VM. The guest pushes raw JPEG frames only when the display actually
//! changes (native `SCStream` compositor damage on macOS; cached Wayland loop
//! woken on guest actions on Linux). Multiple desktop panes and paired phones
//! share the single stream, dynamically reconfiguring resolution/quality/fps
//! via 12-byte `SHCF` control frames and closing the vsock immediately when
//! the last viewer leaves so idle CPU returns to 0%.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::metadata::GuestOs;
#[cfg(target_os = "macos")]
use super::picture;
use gpui::{App, Global, RenderImage};
#[cfg(test)]
use sheprd_chat_protocol::screen::FRAME_MAGIC;
#[cfg(any(unix, test))]
pub(crate) use sheprd_chat_protocol::screen::MAX_STREAM_JPEG_BYTES;
#[cfg(any(target_os = "macos", test))]
use sheprd_chat_protocol::screen::{
    FLAG_HEARTBEAT, FrameHeader, HEADER_LEN, RateVerdict, StreamRateLimiter, decode_header,
    encode_config,
};
pub(crate) use sheprd_chat_protocol::screen::{
    MAX_SCREEN_DIMENSION, StreamSpec, validate_jpeg_dimensions,
};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// Most recent decoded frame published by a guest push stream.
#[derive(Clone)]
pub(crate) struct StreamFrame {
    pub(crate) feed: crate::display::recording::Feed,
    pub(crate) hash: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Actual pixel width of the encoded JPEG payload (may be larger than what
    /// an Eco phone requested if a desktop viewer is also attached).
    pub(crate) encoded_width: u32,
    /// JPEG quality used to encode this payload.
    pub(crate) encoded_quality: u8,
    pub(crate) jpeg: Arc<[u8]>,
    /// The frame decoded on the stream thread, ready to paint without a
    /// blank frame while it loads.
    pub(crate) texture: Arc<RenderImage>,
    pub(crate) seq: u64,
    pub(crate) received_at: Instant,
}

/// Current state of a local VM's push stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StreamStatus {
    Connecting,
    Streaming,
    Unsupported,
    Failed(String),
    Stopped,
}

/// Point-in-time snapshot read by desktop viewers or remote frame requests.
#[derive(Clone)]
pub(crate) struct StreamSnapshot {
    pub(crate) status: StreamStatus,
    pub(crate) frame: Option<Arc<StreamFrame>>,
}

struct ViewerLease {
    spec: StreamSpec,
    expires_at: Instant,
}

struct SharedState {
    feed: crate::display::recording::Feed,
    latest: Mutex<Option<Arc<StreamFrame>>>,
    status: Mutex<StreamStatus>,
    desired: Mutex<StreamSpec>,
    stop: AtomicBool,
    /// Latest viewer expiry as milliseconds since `origin`, so the background
    /// reader exits cleanly if all viewers stop refreshing without unsubscribing.
    origin: Instant,
    lease_until_ms: AtomicU64,
    #[cfg(target_os = "macos")]
    writer: Mutex<Option<std::os::unix::net::UnixStream>>,
}

impl SharedState {
    fn new(spec: StreamSpec, lease_until: Instant) -> Self {
        let origin = Instant::now();
        let ms = lease_until
            .saturating_duration_since(origin)
            .as_millis()
            .try_into()
            .unwrap_or(u64::MAX);
        Self {
            feed: Default::default(),
            latest: Mutex::new(None),
            status: Mutex::new(StreamStatus::Connecting),
            desired: Mutex::new(spec),
            stop: AtomicBool::new(false),
            origin,
            lease_until_ms: AtomicU64::new(ms),
            #[cfg(target_os = "macos")]
            writer: Mutex::new(None),
        }
    }

    fn extend_lease(&self, until: Instant) {
        let ms: u64 = until
            .saturating_duration_since(self.origin)
            .as_millis()
            .try_into()
            .unwrap_or(u64::MAX);
        self.lease_until_ms.store(ms, Ordering::Release);
    }

    #[cfg(target_os = "macos")]
    fn is_expired(&self) -> bool {
        let elapsed: u64 = self
            .origin
            .elapsed()
            .as_millis()
            .try_into()
            .unwrap_or(u64::MAX);
        elapsed > self.lease_until_ms.load(Ordering::Acquire)
    }

    fn shutdown(&self) {
        self.feed.end();
        self.stop.store(true, Ordering::Release);
        #[cfg(target_os = "macos")]
        if let Some(stream) = self
            .writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    fn update_spec(&self, spec: StreamSpec) {
        let mut desired = self.desired.lock().unwrap_or_else(PoisonError::into_inner);
        if *desired == spec {
            return;
        }
        *desired = spec;
        drop(desired);
        #[cfg(target_os = "macos")]
        {
            let packet = encode_config(spec);
            let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(stream) = writer.as_mut() {
                use std::io::Write as _;
                let _ = stream.write_all(&packet);
                let _ = stream.flush();
            }
        }
    }

    fn snapshot(&self) -> StreamSnapshot {
        let status = self
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let frame = self
            .latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        StreamSnapshot { status, frame }
    }
}

struct MachineStream {
    viewers: HashMap<String, ViewerLease>,
    shared: Arc<SharedState>,
    retry_after: Option<Instant>,
}

/// App-wide hub managing persistent binary push streams for local VMs.
#[derive(Default)]
pub(crate) struct StreamHub {
    streams: HashMap<String, MachineStream>,
    unsupported: HashMap<String, Option<Instant>>,
}

impl Global for StreamHub {}

impl StreamHub {
    fn use_polling(&self, name: &str, now: Instant) -> bool {
        self.unsupported
            .get(name)
            .is_some_and(|retry| retry.is_none_or(|at| now < at))
    }

    fn remember_fallback(&mut self, name: &str, guest: Option<GuestOs>, now: Instant) {
        // Linux can also reach this path on a slow first frame. Give the
        // stream another chance without reopening it for every poll.
        let retry = (guest == Some(GuestOs::Linux)).then(|| now + Duration::from_secs(60));
        self.unsupported.insert(name.to_owned(), retry);
    }
}

/// Clears cached `stream`-op fallback for `name`, e.g. when a VM restarts.
pub(crate) fn reset_capability(name: &str, cx: &mut App) {
    if cx.has_global::<StreamHub>() {
        let hub = cx.global_mut::<StreamHub>();
        hub.unsupported.remove(name);
        if let Some(entry) = hub.streams.remove(name) {
            entry.shared.shutdown();
        }
    }
}

/// Registers or refreshes a viewer lease on local VM `name`, starting or
/// reconfiguring the shared guest push stream as needed, and returns the
/// latest stream snapshot.
pub(crate) fn subscribe(
    viewer_id: &str,
    name: &str,
    spec: StreamSpec,
    ttl: Duration,
    cx: &mut App,
) -> StreamSnapshot {
    let spec = StreamSpec::new(spec.width, spec.quality, spec.max_fps);
    let now = Instant::now();
    let expires_at = now + ttl;

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (viewer_id, name, spec, expires_at, cx);
        StreamSnapshot {
            status: StreamStatus::Unsupported,
            frame: None,
        }
    }

    #[cfg(target_os = "macos")]
    {
        let unsupported = cx
            .try_global::<StreamHub>()
            .is_some_and(|hub| hub.use_polling(name, now));
        if unsupported {
            return StreamSnapshot {
                status: StreamStatus::Unsupported,
                frame: None,
            };
        }

        let Ok(parsed_name) = super::Name::try_from(name.to_owned()) else {
            return StreamSnapshot {
                status: StreamStatus::Failed("Unknown machine".into()),
                frame: None,
            };
        };
        if super::status(&parsed_name) != super::Status::Running {
            return StreamSnapshot {
                status: StreamStatus::Stopped,
                frame: None,
            };
        }

        let hub = cx.default_global::<StreamHub>();
        // Prune expired leases across this machine and decide whether we need to start.
        let mut need_spawn: Option<(Arc<SharedState>, StreamSpec)> = None;
        let snapshot = if let Some(entry) = hub.streams.get_mut(name) {
            entry.viewers.retain(|_, lease| lease.expires_at > now);
            entry
                .viewers
                .insert(viewer_id.to_owned(), ViewerLease { spec, expires_at });
            let max_expiry = entry
                .viewers
                .values()
                .map(|lease| lease.expires_at)
                .max()
                .unwrap_or(expires_at);
            let desired = StreamSpec::merge(entry.viewers.values().map(|l| l.spec)).unwrap_or(spec);

            let snap = entry.shared.snapshot();
            match snap.status {
                StreamStatus::Unsupported => {
                    entry.shared.shutdown();
                    hub.streams.remove(name);
                    hub.remember_fallback(name, super::guest_os(&parsed_name), now);
                    return StreamSnapshot {
                        status: StreamStatus::Unsupported,
                        frame: None,
                    };
                }
                StreamStatus::Stopped | StreamStatus::Failed(_) => {
                    let can_retry = entry.retry_after.is_none_or(|at| now >= at);
                    if can_retry {
                        let shared = Arc::new(SharedState::new(desired, max_expiry));
                        // Preserve the last rendered frame while reconnecting so the UI never flickers.
                        if let Some(prev) = snap.frame.clone() {
                            *shared.latest.lock().unwrap_or_else(PoisonError::into_inner) =
                                Some(prev);
                        }
                        entry.shared.shutdown();
                        entry.shared = shared.clone();
                        entry.retry_after = Some(now + Duration::from_secs(2));
                        need_spawn = Some((shared, desired));
                        entry.shared.snapshot()
                    } else {
                        snap
                    }
                }
                StreamStatus::Connecting | StreamStatus::Streaming => {
                    entry.shared.extend_lease(max_expiry);
                    entry.shared.update_spec(desired);
                    snap
                }
            }
        } else {
            let shared = Arc::new(SharedState::new(spec, expires_at));
            let mut viewers = HashMap::new();
            viewers.insert(viewer_id.to_owned(), ViewerLease { spec, expires_at });
            let snap = shared.snapshot();
            hub.streams.insert(
                name.to_owned(),
                MachineStream {
                    viewers,
                    shared: shared.clone(),
                    retry_after: Some(now + Duration::from_secs(2)),
                },
            );
            need_spawn = Some((shared, spec));
            snap
        };

        if let Some((shared, initial_spec)) = need_spawn {
            spawn_macos_stream(parsed_name, initial_spec, shared, cx);
        }
        snapshot
    }
}

/// Releases a viewer's lease on `name`, downgrading the guest stream spec or
/// closing the vsock immediately if no viewers remain.
pub(crate) fn unsubscribe(viewer_id: &str, name: &str, cx: &mut App) {
    if !cx.has_global::<StreamHub>() {
        return;
    }
    let hub = cx.global_mut::<StreamHub>();
    let now = Instant::now();
    let should_remove = if let Some(entry) = hub.streams.get_mut(name) {
        entry.viewers.remove(viewer_id);
        entry.viewers.retain(|_, lease| lease.expires_at > now);
        if entry.viewers.is_empty() {
            entry.shared.shutdown();
            true
        } else {
            if let Some(max_expiry) = entry.viewers.values().map(|l| l.expires_at).max() {
                entry.shared.extend_lease(max_expiry);
            }
            if let Some(desired) = StreamSpec::merge(entry.viewers.values().map(|l| l.spec)) {
                entry.shared.update_spec(desired);
            }
            false
        }
    } else {
        false
    };
    if should_remove {
        hub.streams.remove(name);
    }
}

/// Touches an ephemeral phone/remote viewer lease and returns an immediately
/// available push-stream frame if one is active (zero extra guest capture).
pub(crate) fn touch_remote_frame(
    name: &str,
    width: u32,
    quality: u8,
    cx: &mut App,
) -> Option<Arc<StreamFrame>> {
    let snap = subscribe(
        "remote-http",
        name,
        StreamSpec::new(width, quality, 6),
        Duration::from_secs(10),
        cx,
    );
    if snap.status == StreamStatus::Streaming {
        snap.frame
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
fn spawn_macos_stream(
    name: super::Name,
    initial_spec: StreamSpec,
    shared: Arc<SharedState>,
    cx: &mut App,
) {
    use gpui::AsyncApp;
    use sheprd_machine_protocol as wire;
    use std::{os::unix::net::UnixStream, sync::mpsc};

    let guest = super::guest_os(&name);
    let connecting = super::vm::connect_agent(&name, wire::PORT, cx);
    let background = cx.background_executor().clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let fd = match connecting.await {
            Ok(fd) => fd,
            Err(error) => {
                *shared.status.lock().unwrap_or_else(PoisonError::into_inner) =
                    StreamStatus::Failed(error.to_string());
                cx.update(|cx| cx.refresh_windows());
                return;
            }
        };
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        let (wake_tx, mut wake_rx) = mpsc::sync_channel::<()>(1);
        let stream = UnixStream::from(fd);
        if std::thread::Builder::new()
            .name(format!("sheprd-vm-stream-{name}"))
            .spawn(move || run_reader(stream, guest, initial_spec, shared, wake_tx))
            .is_err()
        {
            return;
        }
        while let Some(rx) = background
            .spawn(async move { wake_rx.recv().ok().map(|()| wake_rx) })
            .await
        {
            wake_rx = rx;
            cx.update(|cx| cx.refresh_windows());
        }
    })
    .detach();
}

// Some Linux agents acknowledge the stream before running grim, then retry
// silently forever without JPEG support. Only fall back on a first-frame
// timeout. A static desktop after the first frame is normal.
fn poll_after_timeout(guest: Option<GuestOs>, initial_seq: u64, seq: u64) -> bool {
    guest == Some(GuestOs::Linux) && seq == initial_seq
}

#[cfg(target_os = "macos")]
fn run_reader(
    mut stream: std::os::unix::net::UnixStream,
    guest: Option<GuestOs>,
    initial_spec: StreamSpec,
    shared: Arc<SharedState>,
    wake: std::sync::mpsc::SyncSender<()>,
) {
    use sheprd_machine_protocol as wire;
    use std::io::{ErrorKind, Read as _, Write as _};

    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let request = wire::Request::Stream {
        width: initial_spec.width,
        quality: initial_spec.quality,
        max_fps: initial_spec.max_fps,
    };
    let reply_raw = match wire::exchange(&stream, &request) {
        Ok(raw) => raw,
        Err(error) => {
            set_status(&shared, StreamStatus::Failed(error.to_string()), &wake);
            return;
        }
    };
    let reply = match wire::parse::<wire::StreamReply>(&reply_raw) {
        Ok(reply) if reply.stream => reply,
        Ok(_) => {
            set_status(&shared, StreamStatus::Unsupported, &wake);
            return;
        }
        Err(wire::Error::Refused {
            refusal: wire::Refusal::Invalid,
            ..
        }) => {
            set_status(&shared, StreamStatus::Unsupported, &wake);
            return;
        }
        Err(error) => {
            set_status(&shared, StreamStatus::Failed(error.to_string()), &wake);
            return;
        }
    };
    let _ = (reply.width, reply.height);

    if let Ok(writer) = stream.try_clone() {
        let _ = writer.set_write_timeout(Some(Duration::from_secs(2)));
        *shared.writer.lock().unwrap_or_else(PoisonError::into_inner) = Some(writer);
    }

    // If a viewer changed desired spec while connecting, send SHCF immediately.
    let current_desired = *shared
        .desired
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if current_desired != initial_spec {
        let packet = encode_config(current_desired);
        let _ = stream.write_all(&packet);
        let _ = stream.flush();
    }

    set_status(&shared, StreamStatus::Streaming, &wake);

    let mut seq: u64 = shared
        .latest
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map_or(0, |f| f.seq);
    let initial_seq = seq;
    let stream_origin = Instant::now();
    let mut limiter = StreamRateLimiter::new(Duration::ZERO, current_desired.max_fps);
    // Single-slot buffer holding the newest frame deferred by `max_fps` pacing
    // so buffered bursts never lose the final resting screen.
    let mut deferred: Option<(FrameHeader, Vec<u8>, u8)> = None;

    loop {
        if shared.stop.load(Ordering::Acquire) || shared.is_expired() {
            break;
        }

        // Flush any deferred final frame once the negotiated frame interval elapses.
        let spec = *shared
            .desired
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let read_wait = if deferred.is_some() {
            let remaining = limiter.time_until_ready(stream_origin.elapsed(), spec.max_fps);
            if remaining.is_zero() {
                if let Some((hdr, bytes, quality)) = deferred.take() {
                    if !publish_stream_frame(&shared, &wake, &mut seq, hdr, bytes, quality) {
                        return;
                    }
                    limiter.mark_published(stream_origin.elapsed());
                }
                Duration::from_secs(2)
            } else {
                remaining.clamp(Duration::from_millis(5), Duration::from_secs(2))
            }
        } else {
            Duration::from_secs(2)
        };

        // Wait on the first byte with a bounded timeout so we check lease expiry
        // and flush deferred frames without ever splitting a partial header.
        let _ = stream.set_read_timeout(Some(read_wait));
        let mut header_buf = [0u8; HEADER_LEN];
        match stream.read(&mut header_buf[..1]) {
            Ok(0) => {
                if let Some((hdr, bytes, quality)) = deferred.take() {
                    let _ = publish_stream_frame(&shared, &wake, &mut seq, hdr, bytes, quality);
                }
                break;
            }
            Ok(_) => {}
            Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                if deferred.is_none() && poll_after_timeout(guest, initial_seq, seq) {
                    shared.shutdown();
                    set_status(&shared, StreamStatus::Unsupported, &wake);
                    return;
                }
                continue;
            }
            Err(err) => {
                if !shared.stop.load(Ordering::Acquire) {
                    set_status(&shared, StreamStatus::Failed(err.to_string()), &wake);
                }
                return;
            }
        }

        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        if let Err(err) = stream.read_exact(&mut header_buf[1..]) {
            if !shared.stop.load(Ordering::Acquire) {
                set_status(&shared, StreamStatus::Failed(err.to_string()), &wake);
            }
            return;
        }

        let header = match decode_header(&header_buf) {
            Ok(h) => h,
            Err(err) => {
                set_status(&shared, StreamStatus::Failed(err.to_string()), &wake);
                return;
            }
        };

        let spec = *shared
            .desired
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let elapsed = stream_origin.elapsed();
        if header.flags & FLAG_HEARTBEAT != 0 {
            if !limiter.record_budget(elapsed, HEADER_LEN, spec.max_fps) {
                shared.shutdown();
                set_status(
                    &shared,
                    StreamStatus::Failed("stream frame rate exceeded safe budget".into()),
                    &wake,
                );
                return;
            }
            continue;
        }

        let verdict = limiter.check(
            elapsed,
            HEADER_LEN.saturating_add(header.jpeg_len),
            spec.max_fps,
        );
        if verdict == RateVerdict::Flood {
            shared.shutdown();
            set_status(
                &shared,
                StreamStatus::Failed("stream frame rate exceeded safe budget".into()),
                &wake,
            );
            return;
        }

        let mut jpeg = vec![0u8; header.jpeg_len];
        if !jpeg.is_empty()
            && let Err(err) = stream.read_exact(&mut jpeg)
        {
            if !shared.stop.load(Ordering::Acquire) {
                set_status(&shared, StreamStatus::Failed(err.to_string()), &wake);
            }
            return;
        }
        if jpeg.len() < 4 || jpeg[0] != 0xff || jpeg[1] != 0xd8 {
            continue;
        }
        match verdict {
            RateVerdict::Accept => {
                deferred = None;
                if !publish_stream_frame(&shared, &wake, &mut seq, header, jpeg, spec.quality) {
                    return;
                }
            }
            RateVerdict::Defer => {
                deferred = Some((header, jpeg, spec.quality));
            }
            RateVerdict::Flood => return,
        }
    }

    shared.shutdown();
    set_status(&shared, StreamStatus::Stopped, &wake);
}

#[cfg(target_os = "macos")]
fn publish_stream_frame(
    shared: &Arc<SharedState>,
    wake: &std::sync::mpsc::SyncSender<()>,
    seq: &mut u64,
    header: FrameHeader,
    jpeg: Vec<u8>,
    encoded_quality: u8,
) -> bool {
    let Some((encoded_width, _)) =
        validate_jpeg_dimensions(&jpeg, (header.screen_w, header.screen_h))
    else {
        shared.shutdown();
        set_status(
            shared,
            StreamStatus::Failed("stream frame dimensions exceed safe bounds".into()),
            wake,
        );
        return false;
    };
    // A frame that passed the size checks but does not decode is skipped.
    let Ok(texture) = picture::decode(&jpeg, image::ImageFormat::Jpeg) else {
        return true;
    };
    *seq = seq.wrapping_add(1);
    let frame = Arc::new(StreamFrame {
        feed: shared.feed.clone(),
        hash: format!("{:016x}", header.hash),
        width: header.screen_w,
        height: header.screen_h,
        encoded_width,
        encoded_quality,
        jpeg: Arc::<[u8]>::from(jpeg),
        texture,
        seq: *seq,
        received_at: Instant::now(),
    });
    shared
        .feed
        .jpeg(frame.jpeg.clone(), (frame.width, frame.height));
    *shared.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(frame);
    let _ = wake.try_send(());
    true
}

#[cfg(target_os = "macos")]
fn set_status(
    shared: &Arc<SharedState>,
    status: StreamStatus,
    wake: &std::sync::mpsc::SyncSender<()>,
) {
    if !matches!(status, StreamStatus::Connecting | StreamStatus::Streaming) {
        shared.feed.end();
    }
    *shared.status.lock().unwrap_or_else(PoisonError::into_inner) = status;
    let _ = wake.try_send(());
}

#[cfg(test)]
mod tests;
