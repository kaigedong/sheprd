//! Control server handler for `sheprd share catalog` / `dispatch` and the
//! macOS Share Sheet extension (`macos/sheprd-share`).

mod catalog;
mod existing_worktree;
mod inbox;
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests;

use self::existing_worktree::ExistingWorktreeJob;
use self::inbox::{DispatchSink, StagedInbox};
use super::{Watches, in_window, main_windows, not_found, socket, window_for, work::bring_forward};
use crate::{
    SheprdWindow,
    control::protocol::{
        Call, Caller, ErrorCode, Response,
        share::{
            DISPATCH_WAIT_SECONDS, DispatchRequest, DispatchTarget, ExistingWorktreeTarget,
            MAX_SHARE_ATTACHMENTS, MAX_SHARE_PROMPT, NewWorktreeTarget, Reply, ShareOp,
        },
    },
};
use gpui::{App, Context, Window};
use sheprd_chat_protocol::{
    Agent, Attachment, Command, EndpointId, OptionValue, Setting, Settings, Status,
};
use sheprd_client::ConnectTarget;
use sheprd_remote::work;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Maximum size of a single shared image file (16 MiB).
const MAX_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
/// How often the cached `share-catalog.json` refreshes in the background.
const CATALOG_REFRESH: Duration = Duration::from_secs(5);
/// How often local project roots (`~/code`, `~/projects`, …) are re-scanned off the UI thread.
const LOCAL_SCAN_REFRESH: Duration = Duration::from_secs(60);
/// How often `share-inbox/` is checked for requests staged while closed.
const INBOX_POLL: Duration = Duration::from_secs(1);
/// How often `share-uploads/` is pruned for screenshots older than 24 hours.
const UPLOAD_PRUNE_INTERVAL: Duration = Duration::from_secs(600);
/// Maximum lifetime of staged screenshots in `share-uploads/`.
const UPLOAD_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

type UploadResult = Arc<Mutex<Option<Result<Vec<String>, String>>>>;
type WorktreeSetupResult = Arc<Mutex<Option<Result<(String, Vec<Attachment>), String>>>>;

fn local_folders_cache() -> &'static Mutex<Vec<String>> {
    static CACHE: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn cached_local_folders() -> Vec<String> {
    local_folders_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Per-server bookkeeping for periodic catalog refresh and offline inbox drain.
#[derive(Default)]
pub(super) struct TickState {
    last_catalog: Option<Instant>,
    last_catalog_hash: Option<u64>,
    last_local_scan: Option<Instant>,
    local_scan_running: Arc<AtomicBool>,
    labels_scan_running: Arc<AtomicBool>,
    last_inbox: Option<Instant>,
    inbox_recovered: bool,
    inbox_running: Arc<AtomicBool>,
    inbox_queue: Arc<Mutex<Vec<StagedInbox>>>,
    last_upload_prune: Option<Instant>,
}

/// Called from the control server's 50 ms tick loop.
pub(super) fn tick(state: &mut TickState, watches: &mut Watches, cx: &mut App) {
    let now = Instant::now();
    if state
        .last_local_scan
        .is_none_or(|last| now.duration_since(last) >= LOCAL_SCAN_REFRESH)
        && state
            .local_scan_running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    {
        state.last_local_scan = Some(now);
        let running = state.local_scan_running.clone();
        cx.background_executor()
            .spawn(async move {
                let scanned = catalog::scan_local_project_folders();
                *local_folders_cache()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = scanned;
                running.store(false, Ordering::Release);
            })
            .detach();
    }
    if state
        .last_catalog
        .is_none_or(|last| now.duration_since(last) >= CATALOG_REFRESH)
    {
        state.last_catalog = Some(now);
        if state
            .labels_scan_running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let running = state.labels_scan_running.clone();
            cx.background_executor()
                .spawn(async move {
                    catalog::store_worktree_labels(catalog::load_worktree_labels());
                    running.store(false, Ordering::Release);
                })
                .detach();
        }
        refresh_cached_catalog(state, cx);
    }
    if state
        .last_upload_prune
        .is_none_or(|last| now.duration_since(last) >= UPLOAD_PRUNE_INTERVAL)
    {
        state.last_upload_prune = Some(now);
        cx.background_executor()
            .spawn(async move {
                catalog::prune_stale_uploads(UPLOAD_MAX_AGE);
            })
            .detach();
    }
    dispatch_queued_inbox(state, watches, cx);
    if state
        .last_inbox
        .is_none_or(|last| now.duration_since(last) >= INBOX_POLL)
    {
        state.last_inbox = Some(now);
        poll_inbox_async(state, cx);
    }
}

fn refresh_cached_catalog(state: &mut TickState, cx: &mut App) {
    let Some(window) = main_windows(cx).into_iter().next() else {
        return;
    };
    let local_folders = cached_local_folders();
    let worktree_labels = catalog::cached_worktree_labels();
    let Ok(catalog) = window.update(cx, |view, _, cx| {
        catalog::build_catalog(view, &local_folders, &worktree_labels, cx)
    }) else {
        return;
    };
    // Hash everything except `updated_ms` so we only rewrite disk on real changes.
    let mut stable = catalog.clone();
    stable.updated_ms = 0;
    let Ok(encoded) = serde_json::to_vec(&stable) else {
        return;
    };
    let hash = fnv1a(&encoded);
    if state.last_catalog_hash == Some(hash) {
        return;
    }
    state.last_catalog_hash = Some(hash);
    cx.background_executor()
        .spawn(async move {
            catalog::persist_catalog(&catalog);
        })
        .detach();
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn poll_inbox_async(state: &mut TickState, cx: &mut App) {
    if main_windows(cx).is_empty() {
        return;
    }
    let Some(dir) = crate::preferences::state_dir() else {
        return;
    };
    if state
        .inbox_running
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let inbox = dir.join(catalog::INBOX_DIR);
    let recover = !state.inbox_recovered;
    state.inbox_recovered = true;
    let running = state.inbox_running.clone();
    let queue = state.inbox_queue.clone();
    cx.background_executor()
        .spawn(async move {
            if recover {
                inbox::recover_inflight(&inbox);
            }
            let loaded = inbox::claim_inbox_files(&inbox);
            if !loaded.is_empty() {
                queue
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .extend(loaded);
            }
            running.store(false, Ordering::Release);
        })
        .detach();
}

fn dispatch_queued_inbox(state: &mut TickState, watches: &mut Watches, cx: &mut App) {
    if main_windows(cx).is_empty() {
        return;
    }
    let pending: Vec<StagedInbox> = {
        let mut queue = state.inbox_queue.lock().unwrap_or_else(|e| e.into_inner());
        if queue.is_empty() {
            return;
        }
        std::mem::take(&mut *queue)
    };
    for staged in pending {
        let _ = start_dispatch(
            Caller::default(),
            staged.request,
            DispatchSink::Inbox(staged.inflight_path),
            watches,
            cx,
        );
    }
}

pub(super) fn serve(
    call: Call<ShareOp>,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let Call { caller, op } = call;
    match op {
        ShareOp::Catalog => {
            let local_folders = cached_local_folders();
            cx.spawn(async move |cx| {
                let worktree_labels = cx
                    .background_executor()
                    .spawn(async move {
                        let loaded = catalog::load_worktree_labels();
                        catalog::store_worktree_labels(loaded.clone());
                        loaded
                    })
                    .await;
                let response = cx.update(|cx| {
                    in_window(&caller, cx, |view, _, cx| {
                        let catalog =
                            catalog::build_catalog(view, &local_folders, &worktree_labels, cx);
                        let persist = catalog.clone();
                        cx.background_executor()
                            .spawn(async move { catalog::persist_catalog(&persist) })
                            .detach();
                        Response::Share {
                            reply: Reply::Catalog { catalog },
                        }
                    })
                });
                incoming.respond(response);
            })
            .detach();
        }
        ShareOp::Dispatch(request) => {
            let _ = start_dispatch(
                caller,
                *request,
                DispatchSink::Socket(Box::new(incoming)),
                watches,
                cx,
            );
        }
    }
}

fn start_dispatch(
    caller: Caller,
    request: DispatchRequest,
    sink: DispatchSink,
    watches: &mut Watches,
    cx: &mut App,
) -> Result<(), ()> {
    if let Err(response) = validate_request(&request) {
        sink.finish(response, cx);
        return Err(());
    }
    let paths: Vec<PathBuf> = request.attachments.iter().map(PathBuf::from).collect();
    match request.target {
        DispatchTarget::ExistingChat { host_id, pane_id } => {
            dispatch_existing_chat(
                caller,
                host_id,
                pane_id,
                request.prompt,
                paths,
                request.focus,
                sink,
                watches,
                cx,
            );
        }
        DispatchTarget::ExistingWorktree(boxed) => {
            let ExistingWorktreeTarget {
                host_id,
                workspace_id,
                agent,
                model,
                model_option,
                thought_level,
                thought_option,
                mode,
                mode_option,
                auto_accept,
            } = *boxed;
            let Ok(parsed_agent) = agent.trim().parse::<Agent>() else {
                sink.finish(
                    Response::error(ErrorCode::InvalidRequest, format!("Unknown agent: {agent}")),
                    cx,
                );
                return Err(());
            };
            let carry = build_carry_settings(
                parsed_agent,
                model,
                model_option,
                thought_level,
                thought_option,
                mode,
                mode_option,
                auto_accept,
            );
            existing_worktree::dispatch(
                ExistingWorktreeJob {
                    caller,
                    host_id,
                    workspace_id,
                    agent: parsed_agent,
                    carry,
                    prompt: request.prompt,
                    attachments: paths,
                    focus: request.focus,
                },
                sink,
                watches,
                cx,
            );
        }
        DispatchTarget::NewWorktree(boxed) => {
            let NewWorktreeTarget {
                host_id,
                project_path,
                branch,
                title,
                agent,
                model,
                model_option,
                thought_level,
                thought_option,
                mode,
                mode_option,
                auto_accept,
            } = *boxed;
            let Ok(parsed_agent) = agent.trim().parse::<Agent>() else {
                sink.finish(
                    Response::error(ErrorCode::InvalidRequest, format!("Unknown agent: {agent}")),
                    cx,
                );
                return Err(());
            };
            let branch = branch.trim().to_owned();
            let branch = if branch.is_empty() {
                let seed = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(1, |duration| {
                        u64::try_from(duration.as_micros()).unwrap_or(1)
                    });
                crate::worktree::generated_branch_slug(seed)
            } else if let Err(error) = crate::worktree::validate_branch(&branch) {
                sink.finish(
                    Response::error(ErrorCode::InvalidRequest, error.to_string()),
                    cx,
                );
                return Err(());
            } else {
                branch
            };
            let carry = build_carry_settings(
                parsed_agent,
                model,
                model_option,
                thought_level,
                thought_option,
                mode,
                mode_option,
                auto_accept,
            );
            dispatch_new_worktree(
                NewWorktreeJob {
                    caller,
                    host_id,
                    project_path,
                    branch,
                    title,
                    agent: parsed_agent,
                    carry,
                    prompt: request.prompt,
                    attachments: paths,
                    focus: request.focus,
                },
                sink,
                watches,
                cx,
            );
        }
    }
    Ok(())
}

fn validate_request(request: &DispatchRequest) -> Result<(), Response> {
    if request.prompt.len() > MAX_SHARE_PROMPT {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            "The prompt is too long",
        ));
    }
    if request.attachments.len() > MAX_SHARE_ATTACHMENTS {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            format!("At most {MAX_SHARE_ATTACHMENTS} attachments are supported"),
        ));
    }
    if request.prompt.trim().is_empty() && request.attachments.is_empty() {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            "Provide a prompt or at least one screenshot",
        ));
    }
    for raw in &request.attachments {
        validate_image_file(Path::new(raw))?;
    }
    Ok(())
}

fn validate_image_file(path: &Path) -> Result<(), Response> {
    if !path.is_absolute() {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            "Attachment path must be absolute",
        ));
    }
    let meta = std::fs::metadata(path).map_err(|_| {
        Response::error(
            ErrorCode::InvalidRequest,
            format!("Attachment not found: {}", path.display()),
        )
    })?;
    if !meta.is_file() || meta.len() > MAX_IMAGE_BYTES {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            "Attachment must be an image file under 16 MiB",
        ));
    }
    let mut header = [0u8; 12];
    let mut file = std::fs::File::open(path)
        .map_err(|_| Response::error(ErrorCode::InvalidRequest, "Attachment could not be read"))?;
    use std::io::Read as _;
    let read = file.read(&mut header).unwrap_or(0);
    if !is_image_magic(&header[..read]) {
        return Err(Response::error(
            ErrorCode::InvalidRequest,
            "Attachment must be a PNG, JPEG, GIF, or WebP image",
        ));
    }
    Ok(())
}

fn is_image_magic(bytes: &[u8]) -> bool {
    matches!(
        bytes,
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..]
            | [0xff, 0xd8, 0xff, ..]
            | [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..]
            | [
                b'R',
                b'I',
                b'F',
                b'F',
                _,
                _,
                _,
                _,
                b'W',
                b'E',
                b'B',
                b'P',
                ..
            ]
    )
}

#[allow(clippy::too_many_arguments)]
fn build_carry_settings(
    agent: Agent,
    model: Option<String>,
    model_option: Option<String>,
    thought_level: Option<String>,
    thought_option: Option<String>,
    mode: Option<String>,
    mode_option: Option<String>,
    auto_accept: bool,
) -> Settings {
    let mut options = Vec::new();
    if let Some(id) = model.filter(|value| !value.is_empty()) {
        options.push(Setting {
            id: model_option
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "model".to_owned()),
            value: OptionValue::Choice { id },
        });
    }
    if let Some(id) = thought_level.filter(|value| !value.is_empty()) {
        options.push(Setting {
            id: thought_option
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "effort".to_owned()),
            value: OptionValue::Choice { id },
        });
    }
    let legacy_mode = match (
        mode.filter(|value| !value.is_empty()),
        mode_option.filter(|value| !value.is_empty()),
    ) {
        (Some(id), Some(option_id)) => {
            options.push(Setting {
                id: option_id,
                value: OptionValue::Choice { id },
            });
            None
        }
        (Some(id), None) => Some(id),
        (None, _) => None,
    };
    Settings {
        agent: agent.name().to_owned(),
        auto_accept,
        mode: legacy_mode,
        options,
    }
}

fn with_window<T>(
    caller: &Caller,
    cx: &mut App,
    act: impl FnOnce(&mut SheprdWindow, &mut Window, &mut Context<SheprdWindow>) -> Result<T, Response>,
) -> Result<T, Response> {
    let handle = window_for(caller, cx)?;
    handle
        .update(cx, |view, window, cx| act(view, window, cx))
        .unwrap_or_else(|_| Err(Response::error(ErrorCode::NoWindow, "The window closed")))
}

#[allow(clippy::too_many_arguments)]
fn dispatch_existing_chat(
    caller: Caller,
    host_id: String,
    pane_id: String,
    prompt: String,
    attachments: Vec<PathBuf>,
    focus: bool,
    sink: DispatchSink,
    watches: &mut Watches,
    cx: &mut App,
) {
    let target_lookup = with_window(&caller, cx, |view, _, _| {
        let Some(endpoint) = view
            .endpoints
            .iter()
            .find(|endpoint| endpoint.id == host_id)
        else {
            return Err(not_found(format!("Host {host_id} is not configured")));
        };
        if view.chats.pane(&pane_id).is_none() {
            return Err(not_found(format!("Chat {pane_id} is not open")));
        }
        Ok(endpoint.connection.target.clone())
    });
    let target = match target_lookup {
        Ok(target) => target,
        Err(response) => {
            sink.finish(response, cx);
            return;
        }
    };

    if !target.is_remote() || attachments.is_empty() {
        let resolved: Vec<Attachment> = attachments
            .iter()
            .map(|path| Attachment {
                path: path.to_string_lossy().into_owned(),
            })
            .collect();
        let response =
            send_to_existing_chat(&caller, &host_id, &pane_id, prompt, resolved, focus, cx);
        sink.finish(response, cx);
        return;
    }

    let result: UploadResult = Arc::new(Mutex::new(None));
    let done = result.clone();
    cx.background_executor()
        .spawn(async move {
            let uploaded = crate::core_terminals::files::upload(
                &target,
                &attachments,
                &AtomicBool::new(false),
                |_, _| {},
            )
            .map_err(|error| error.to_string());
            *done.lock().unwrap_or_else(|e| e.into_inner()) = Some(uploaded);
        })
        .detach();

    let step = move |cx: &mut App| -> Option<Response> {
        let outcome = result.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        match outcome {
            Ok(remote_paths) => {
                let resolved = remote_paths
                    .into_iter()
                    .map(|path| Attachment { path })
                    .collect();
                Some(send_to_existing_chat(
                    &caller,
                    &host_id,
                    &pane_id,
                    prompt.clone(),
                    resolved,
                    focus,
                    cx,
                ))
            }
            Err(error) => Some(Response::error(ErrorCode::Failed, error)),
        }
    };

    drive_async_dispatch(sink, step, "Timed out uploading screenshots", watches, cx);
}

fn send_to_existing_chat(
    caller: &Caller,
    host_id: &str,
    pane_id: &str,
    prompt: String,
    attachments: Vec<Attachment>,
    focus: bool,
    cx: &mut App,
) -> Response {
    in_window(caller, cx, |view, window, cx| {
        let Some(pane) = view.chats.pane_mut(pane_id) else {
            return not_found(format!("Chat {pane_id} is no longer open"));
        };
        let origin = Some(pane.target.origin(cx));
        if let Err(error) = pane.send(Command::Prompt {
            text: prompt,
            attachments,
            origin,
        }) {
            return Response::error(ErrorCode::Failed, error.to_string());
        }
        if focus {
            view.focus_chat_pane_by_id(pane_id, cx);
            bring_forward(window, cx);
        }
        cx.notify();
        Response::Share {
            reply: Reply::Dispatched {
                host_id: host_id.to_owned(),
                workspace: None,
                pane_id: Some(pane_id.to_owned()),
                message: "Sent to chat".to_owned(),
            },
        }
    })
}

struct NewWorktreeJob {
    caller: Caller,
    host_id: String,
    project_path: String,
    branch: String,
    title: Option<String>,
    agent: Agent,
    carry: Settings,
    prompt: String,
    attachments: Vec<PathBuf>,
    focus: bool,
}

enum WorktreeStage {
    WaitingGit {
        git_result: WorktreeSetupResult,
    },
    WaitingChat {
        workspace_id: String,
        endpoint_id: EndpointId,
        attachments: Vec<Attachment>,
    },
}

fn dispatch_new_worktree(
    job: NewWorktreeJob,
    sink: DispatchSink,
    watches: &mut Watches,
    cx: &mut App,
) {
    let target_lookup = with_window(&job.caller, cx, |view, _, _| {
        let Some(endpoint) = view
            .endpoints
            .iter()
            .find(|endpoint| endpoint.id == job.host_id)
        else {
            return Err(not_found(format!("Host {} is not configured", job.host_id)));
        };
        Ok(endpoint.connection.target.clone())
    });
    let target = match target_lookup {
        Ok(target) => target,
        Err(response) => {
            sink.finish(response, cx);
            return;
        }
    };

    let git_result: WorktreeSetupResult = Arc::new(Mutex::new(None));
    let done = git_result.clone();
    let bg_target = target.clone();
    let project_path = job.project_path.clone();
    let branch = job.branch.clone();
    let title = job.title.clone();
    let attachments = job.attachments.clone();

    cx.background_executor()
        .spawn(async move {
            let outcome = run_worktree_and_uploads(
                &bg_target,
                &project_path,
                &branch,
                title.as_deref(),
                &attachments,
            );
            *done.lock().unwrap_or_else(|e| e.into_inner()) = Some(outcome);
        })
        .detach();

    let mut stage = WorktreeStage::WaitingGit { git_result };
    let step = move |cx: &mut App| -> Option<Response> {
        match &mut stage {
            WorktreeStage::WaitingGit { git_result } => {
                let outcome = git_result
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()?;
                let (worktree_path, resolved_attachments) = match outcome {
                    Ok(pair) => pair,
                    Err(error) => return Some(Response::error(ErrorCode::Failed, error)),
                };
                let label = job
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| job.branch.clone());
                let started = with_window(&job.caller, cx, |view, window, cx| {
                    if job.focus {
                        let _ = view.select_worktree_host(&job.host_id, &target, cx);
                        bring_forward(window, cx);
                    }
                    view.new_kept_chat_workspace_with_settings(
                        &job.host_id,
                        &target,
                        job.agent,
                        Some(&label),
                        PathBuf::from(&worktree_path),
                        Some(&job.carry),
                        job.focus,
                        cx,
                    )
                    .map_err(|error| Response::error(ErrorCode::Failed, error.to_string()))
                });
                match started {
                    Ok(Some((workspace_id, endpoint_id))) => {
                        stage = WorktreeStage::WaitingChat {
                            workspace_id,
                            endpoint_id,
                            attachments: resolved_attachments,
                        };
                        None
                    }
                    Ok(None) => Some(Response::error(
                        ErrorCode::Failed,
                        "Could not keep the new worktree workspace",
                    )),
                    Err(response) => Some(response),
                }
            }
            WorktreeStage::WaitingChat {
                workspace_id,
                endpoint_id,
                attachments,
            } => {
                let agent_name = job.agent.display_name().to_owned();
                match try_deliver_to_new_chat(
                    &job.caller,
                    endpoint_id,
                    &agent_name,
                    job.prompt.clone(),
                    attachments.clone(),
                    job.focus,
                    cx,
                ) {
                    Ok(Some(pane_id)) => Some(Response::Share {
                        reply: Reply::Dispatched {
                            host_id: job.host_id.clone(),
                            workspace: Some(workspace_id.clone()),
                            pane_id: Some(pane_id),
                            message: format!("Started {agent_name} in {}", job.branch),
                        },
                    }),
                    Ok(None) => None,
                    Err(response) => Some(response),
                }
            }
        }
    };

    drive_async_dispatch(
        sink,
        step,
        "The new worktree or agent chat did not come up in time",
        watches,
        cx,
    );
}

fn try_deliver_to_new_chat(
    caller: &Caller,
    endpoint_id: &EndpointId,
    agent_name: &str,
    prompt: String,
    resolved: Vec<Attachment>,
    focus: bool,
    cx: &mut App,
) -> Result<Option<String>, Response> {
    with_window(caller, cx, |view, window, cx| {
        let Some(pane) = view
            .chats
            .panes_mut()
            .find(|pane| pane.target.endpoint == *endpoint_id)
        else {
            return Ok(None);
        };
        if !pane.available() {
            return Ok(None);
        }
        match &pane.session.transcript().status {
            Status::Idle => {}
            Status::Failed { message, .. }
            | Status::Exited {
                message,
                restarts: false,
            } => {
                let detail = if message.trim().is_empty() {
                    format!("{agent_name} stopped before starting")
                } else {
                    message.clone()
                };
                return Err(Response::error(ErrorCode::Failed, detail));
            }
            Status::Starting | Status::Working | Status::Exited { restarts: true, .. } => {
                return Ok(None);
            }
        }
        let pane_id = pane.target.pane_id.clone();
        let origin = Some(pane.target.origin(cx));
        if let Err(error) = pane.send(Command::Prompt {
            text: prompt,
            attachments: resolved,
            origin,
        }) {
            return Err(Response::error(ErrorCode::Failed, error.to_string()));
        }
        if focus {
            bring_forward(window, cx);
        }
        cx.notify();
        Ok(Some(pane_id))
    })
}

fn drive_async_dispatch(
    sink: DispatchSink,
    mut step: impl FnMut(&mut App) -> Option<Response> + 'static,
    timeout_message: &'static str,
    watches: &mut Watches,
    cx: &mut App,
) {
    match sink {
        DispatchSink::Socket(inc) => {
            watches.add(
                *inc,
                Duration::from_secs(DISPATCH_WAIT_SECONDS),
                step,
                inbox::timeout_response(timeout_message),
                cx,
            );
        }
        DispatchSink::Inbox(inflight_path) => {
            let timer = cx.background_executor().clone();
            let deadline = Instant::now() + Duration::from_secs(DISPATCH_WAIT_SECONDS);
            cx.spawn(async move |cx| {
                while Instant::now() < deadline {
                    timer.timer(Duration::from_millis(100)).await;
                    let outcome = cx.update(|cx| step(cx));
                    if let Some(response) = outcome {
                        cx.update(|cx| DispatchSink::Inbox(inflight_path).finish(response, cx));
                        return;
                    }
                }
                cx.update(|cx| {
                    DispatchSink::Inbox(inflight_path)
                        .finish(inbox::timeout_response(timeout_message), cx);
                });
            })
            .detach();
        }
    }
}

fn run_worktree_and_uploads(
    target: &ConnectTarget,
    project_path: &str,
    branch: &str,
    title: Option<&str>,
    local_attachments: &[PathBuf],
) -> Result<(String, Vec<Attachment>), String> {
    let host = work::host_for_kept(target).map_err(|error| error.to_string())?;
    let cancelled = AtomicBool::new(false);
    let repository = work::Repository::Herdr2 {
        checkout: project_path.to_owned(),
    };
    let new = work::NewWorktree {
        branch,
        base: "HEAD",
        label: title,
    };
    let created =
        work::create(&host, &repository, &new, &cancelled).map_err(|error| error.to_string())?;
    let attachments = if target.is_remote() && !local_attachments.is_empty() {
        crate::core_terminals::files::upload(target, local_attachments, &cancelled, |_, _| {})
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|path| Attachment { path })
            .collect()
    } else {
        local_attachments
            .iter()
            .map(|path| Attachment {
                path: path.to_string_lossy().into_owned(),
            })
            .collect()
    };
    Ok((created.path, attachments))
}
