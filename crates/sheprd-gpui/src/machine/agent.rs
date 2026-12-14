//! Schedules guest operations and applies host output limits and frame fallback.
//! The VM backend opens the connection. The shared protocol handles framed
//! exchanges and reply validation on background threads.

mod error;

pub use error::Error;
pub(crate) use wire::{Exec, Hello, Refusal, Request};

use crate::machine::{
    Name,
    metadata::GuestOs,
    remote::frame::{self, Frame},
    stream, vm,
};
use base64::Engine as _;
use gpui::{App, AsyncApp, Task};
use sheprd_machine_protocol as wire;
use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

thread_local! {
    /// Use PNG until the next probe, or until restart for agents without `frame`.
    static SCREENSHOT_FALLBACK: RefCell<HashMap<Name, Option<Instant>>> = RefCell::default();
}

fn use_screenshot(name: &Name, now: Instant) -> bool {
    SCREENSHOT_FALLBACK.with(|cache| {
        cache
            .borrow()
            .get(name)
            .is_some_and(|retry| retry.is_none_or(|at| now < at))
    })
}

/// Forgets cached `frame`-op fallback for `name`, e.g. when the VM restarts.
pub(crate) fn reset_frame_capability(name: &Name) {
    SCREENSHOT_FALLBACK.with(|cache| {
        cache.borrow_mut().remove(name);
    });
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// How long the guest may take to accept a transport connection.
pub(crate) const CONNECT: Duration = Duration::from_secs(5);
/// How long a reply may take, beyond what the request waits for itself.
const SLACK: Duration = Duration::from_secs(20);
/// The most `exec` hands back of each stream, as `cloud exec` does.
const STDOUT_LIMIT: usize = 64 * 1024;
const STDERR_LIMIT: usize = 32 * 1024;

/// What the agent in machine `name` reports.
pub(crate) fn hello(name: &Name, cx: &mut App) -> Task<Result<Hello>> {
    let call = call(name, Request::Hello, Duration::ZERO, cx);
    cx.background_executor()
        .spawn(async move { Ok(wire::parse(&call.await?)?) })
}

/// Runs `argv` in machine `name` for at most `timeout`. Each stream comes
/// back cut to its end.
pub(crate) fn exec(
    name: &Name,
    argv: Vec<String>,
    cwd: Option<String>,
    timeout: Duration,
    cx: &mut App,
) -> Task<Result<Exec>> {
    let timeout_ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX);
    let request = Request::Exec {
        argv,
        cwd,
        timeout_ms,
    };
    let call = call(name, request, timeout, cx);
    cx.background_executor().spawn(async move {
        let mut exec: Exec = wire::parse(&call.await?)?;
        exec.limit_output(STDOUT_LIMIT, STDERR_LIMIT);
        Ok(exec)
    })
}

/// Writes a PNG of machine `name`'s screen to `path`, and hands back its
/// size in pixels.
pub(crate) fn screenshot(name: &Name, path: PathBuf, cx: &mut App) -> Task<Result<(u32, u32)>> {
    let call = call(name, Request::Screenshot, Duration::ZERO, cx);
    cx.background_executor().spawn(async move {
        let picture: wire::Picture = wire::parse(&call.await?)?;
        let png = picture.decode_png()?;
        std::fs::write(&path, png).map_err(|source| Error::Write { path, source })?;
        Ok((picture.width, picture.height))
    })
}

/// Captures a scaled JPEG frame of machine `name`'s screen, or hash-only when
/// unchanged since `since`. Uses the fast guest-side `frame` op when supported
/// and falls back to host-side scaling when the guest cannot encode JPEG.
pub(crate) fn frame(
    name: &Name,
    width: u32,
    quality: u8,
    since: Option<String>,
    cx: &mut App,
) -> Task<Result<Frame>> {
    frame_with(
        name,
        vm::guest_os(name),
        width,
        quality,
        since,
        cx,
        |name, request, cx| call(name, request, Duration::ZERO, cx),
    )
}

fn frame_with(
    name: &Name,
    guest: Option<GuestOs>,
    width: u32,
    quality: u8,
    since: Option<String>,
    cx: &mut App,
    mut send: impl FnMut(&Name, Request, &mut App) -> Task<Result<Vec<u8>>> + 'static,
) -> Task<Result<Frame>> {
    if use_screenshot(name, Instant::now()) {
        let shot = send(name, Request::Screenshot, cx);
        return frame_via_screenshot(shot, width, quality, since, cx);
    }
    let request = Request::Frame {
        width,
        quality,
        since: since.clone(),
    };
    let call_task = send(name, request, cx);
    let name = name.clone();
    let background = cx.background_executor().clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let raw = call_task.await?;
        let parsed = background
            .spawn(async move { parse_frame_reply(&raw) })
            .await;
        let retry = match parsed {
            Err(wire::Error::Refused {
                refusal: Refusal::Invalid,
                ..
            }) => None,
            // Ubuntu's grim can capture PNG but lack JPEG support. Existing
            // Linux agents report only Failed, also used for transient errors.
            // Confirm PNG works before caching and periodically retry JPEG.
            Err(wire::Error::Refused {
                refusal: Refusal::Failed,
                ..
            }) if guest == Some(GuestOs::Linux) => Some(Instant::now() + Duration::from_secs(60)),
            other => return other.map_err(Error::from),
        };
        let fallback = cx.update(|cx| {
            let shot = send(&name, Request::Screenshot, cx);
            frame_via_screenshot(shot, width, quality, since, cx)
        });
        let result = fallback.await;
        if retry.is_none() || result.is_ok() {
            SCREENSHOT_FALLBACK.with(|cache| {
                cache.borrow_mut().insert(name, retry);
            });
        }
        result
    })
}

fn frame_via_screenshot(
    call_task: Task<Result<Vec<u8>>>,
    width: u32,
    quality: u8,
    since: Option<String>,
    cx: &mut App,
) -> Task<Result<Frame>> {
    cx.background_executor().spawn(async move {
        let picture: wire::Picture = wire::parse(&call_task.await?)?;
        let png = picture.decode_png()?;
        frame::make_with_quality(&png, width, quality, since.as_deref()).map_err(|error| {
            wire::Error::Refused {
                refusal: Refusal::Failed,
                message: error.to_string(),
            }
            .into()
        })
    })
}

fn parse_frame_reply(raw: &[u8]) -> wire::Result<Frame> {
    let reply: wire::FrameReply = wire::parse(raw)?;
    if reply.hash.is_empty()
        || reply.width == 0
        || reply.height == 0
        || reply.width > stream::MAX_SCREEN_DIMENSION
        || reply.height > stream::MAX_SCREEN_DIMENSION
    {
        return Err(wire::Error::NotPng);
    }
    let jpeg = match reply.jpeg {
        Some(encoded) => {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(wire::Error::Picture)?;
            if bytes.len() > stream::MAX_STREAM_JPEG_BYTES
                || stream::validate_jpeg_dimensions(&bytes, (reply.width, reply.height)).is_none()
            {
                return Err(wire::Error::NotPng);
            }
            Some(bytes)
        }
        None => None,
    };
    Ok(Frame {
        hash: reply.hash,
        width: reply.width,
        height: reply.height,
        jpeg,
    })
}

/// Posts a click, text, or a key: whatever has nothing to hand back.
pub(crate) fn post(name: &Name, request: Request, cx: &mut App) -> Task<Result<()>> {
    let wait = request.posting_time();
    let call = call(name, request, wait, cx);
    cx.background_executor().spawn(async move {
        let wire::Done {} = wire::parse(&call.await?)?;
        Ok(())
    })
}

/// Sends `request` to the agent in machine `name`, and hands back the reply
/// it read, given `wait` beyond the usual time.
fn call(name: &Name, request: Request, wait: Duration, cx: &mut App) -> Task<Result<Vec<u8>>> {
    vm::exchange_agent(name, wire::PORT, request, wait + SLACK, SLACK, cx)
}

#[cfg(test)]
mod tests;
