//! Work commands from a remote terminal, with separate authority from browser
//! requests. Claim on the core before acting; an ambiguous result never retries.
mod claim;

use crate::{
    SheprdWindow,
    browser::{Scope, Store, TabId},
    control::server::{RemoteCreation, RemoteServed},
    core_terminals::Host,
    window::main_window::MainWindow,
};
use gpui::{Context, Global, Window};
use sheprd_backend::TerminalId;
use sheprd_control_protocol::protocol::{
    ErrorCode, Response,
    work::{
        self,
        remote::{self, Request},
    },
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const LIMIT: usize = 8;
const TIMEOUT: Duration = Duration::from_secs(30);
/// How long a worktree creation without the dialog may take to answer, as
/// the remote shim waits for it.
const CREATE_TIMEOUT: Duration = Duration::from_secs(work::CREATE_WAIT_SECONDS);
type Key = (Scope, TerminalId, String);

#[derive(Default)]
struct Claims(HashMap<Key, Instant>);
impl Global for Claims {}

#[derive(Default)]
pub(crate) struct State {
    pending: Vec<Pending>,
}

struct Pending {
    workspace: String,
    scope: Scope,
    terminal: TerminalId,
    tab: TabId,
    key: String,
    claim: String,
    reply: String,
    request: Option<Result<Request, Response>>,
    backend: sheprd_core_client::CoreBackend,
    started: Instant,
    endpoint: sheprd_client::ConnectTarget,
    /// How long it may take to answer: longer once a creation is under way.
    timeout: Duration,
    step: Step,
}

/// Caller identity captured before the asynchronous claim starts.
#[derive(Clone, Copy)]
pub(crate) struct Target<'a> {
    pub(crate) scope: &'a Scope,
    pub(crate) terminal: &'a TerminalId,
    pub(crate) tab: TabId,
    pub(crate) workspace: &'a str,
}

impl Pending {
    fn target(&self) -> Target<'_> {
        Target {
            scope: &self.scope,
            terminal: &self.terminal,
            tab: self.tab,
            workspace: &self.workspace,
        }
    }
}

enum Step {
    Claim(std::sync::mpsc::Receiver<sheprd_core_client::Result<claim::Outcome>>),
    /// A worktree creation under way, answered once Git is done.
    Creating(RemoteCreation),
    Reply(std::sync::mpsc::Receiver<sheprd_core_client::Result<()>>),
    Waiting,
}

/// `response` as the reply label holds it, bounded.
pub(crate) fn encode(response: &Response) -> String {
    remote::encode_reply(response).unwrap_or_else(|_| {
        // Fixed, bounded fallback; no user text or checkout data.
        r#"{"status":"error","code":"failed","message":"Remote work reply is too large"}"#.into()
    })
}

/// Whether a pending request is dropped this tick, unanswered: its host or
/// core changed, its caller withdrew it, or it ran out of time. A creation
/// whose caller withdrew while Git runs therefore never replies.
fn abandoned(current: bool, requested: bool, elapsed: Duration, timeout: Duration) -> bool {
    !current || !requested || elapsed >= timeout
}

impl SheprdWindow {
    /// Writes `response` beside the pending request for its caller to read.
    fn send_remote_reply(
        &mut self,
        pending: &Pending,
        response: String,
    ) -> Option<std::sync::mpsc::Receiver<sheprd_core_client::Result<()>>> {
        self.core_terminals.browser_reply(
            &pending.scope,
            &pending.terminal,
            pending.reply.clone(),
            response,
        )
    }

    pub(crate) fn poll_remote_work(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let pending = std::mem::take(&mut self.remote_work.pending);
        for mut pending in pending {
            let current = self.endpoints.iter().any(|endpoint| {
                crate::browser::scope(endpoint) == pending.scope
                    && endpoint.saved_target() == &pending.endpoint
            }) && self
                .core_terminals
                .hub_of(&Host::Remote(pending.scope.clone()))
                .and_then(|hub| hub.backend())
                .is_some_and(|backend| {
                    !backend.core().is_lost()
                        && std::ptr::eq(backend.core(), pending.backend.core())
                });
            let value = self.core_terminals.browser_request_value(
                &pending.scope,
                &pending.terminal,
                &pending.key,
            );
            if abandoned(
                current,
                value.is_some(),
                now.duration_since(pending.started),
                pending.timeout,
            ) {
                if current {
                    self.core_terminals.clear_labels(
                        &pending.scope,
                        &pending.terminal,
                        vec![pending.key, pending.claim, pending.reply],
                    );
                }
                continue;
            }
            match std::mem::replace(&mut pending.step, Step::Waiting) {
                Step::Claim(receiver) => match receiver.try_recv() {
                    Ok(Ok(Some(fresh))) => {
                        let Some(request) = pending.request.take() else {
                            continue;
                        };
                        self.core_terminals.apply_core_list(
                            &Host::Remote(pending.scope.clone()),
                            fresh.clone(),
                            now,
                        );
                        let fresh_map: HashMap<TerminalId, sheprd_backend::TerminalInfo> = fresh
                            .into_iter()
                            .map(|info| (info.id.clone(), info))
                            .collect();
                        let wait = request.as_ref().map_or(CREATE_TIMEOUT, |asked| {
                            Duration::from_secs(asked.operation.wait_seconds())
                        });
                        let served = match request {
                            Ok(request) => self.serve_remote_work_deferred(
                                pending.target(),
                                request,
                                Some(&fresh_map),
                                window,
                                cx,
                            ),
                            Err(response) => RemoteServed::Now(response),
                        };
                        match served {
                            RemoteServed::Now(response) => {
                                let Some(reply) =
                                    self.send_remote_reply(&pending, encode(&response))
                                else {
                                    continue;
                                };
                                pending.step = Step::Reply(reply);
                            }
                            RemoteServed::Creating(creating) => {
                                pending.timeout = wait;
                                pending.step = Step::Creating(creating);
                            }
                        }
                    }
                    Ok(Ok(None) | Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        continue;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        pending.step = Step::Claim(receiver);
                    }
                },
                Step::Creating(mut creating) => {
                    if let Some(response) = creating.poll_reply(self, cx) {
                        let Some(reply) = self.send_remote_reply(&pending, response) else {
                            continue;
                        };
                        pending.step = Step::Reply(reply);
                    } else {
                        pending.step = Step::Creating(creating);
                    }
                }
                Step::Reply(receiver) => match receiver.try_recv() {
                    Ok(Ok(())) => {}
                    Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => continue,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        pending.step = Step::Reply(receiver);
                    }
                },
                Step::Waiting => {}
            }
            self.remote_work.pending.push(pending);
        }
        for found in self.core_terminals.work_label_requests() {
            let Some(workspace) = cx
                .try_global::<Store>()
                .and_then(|store| store.get(found.tab))
                .filter(|tab| tab.scope == found.scope)
                .map(|tab| tab.workspace_id.clone())
            else {
                continue;
            };
            for (key, value) in found.tokens {
                let Some(id) = remote::request_id(&key) else {
                    continue;
                };
                if value == "claimed" {
                    continue;
                }
                let mut request = Request::decode(&value)
                    .map_err(|error| Response::error(ErrorCode::InvalidRequest, error.to_string()));
                // Let another authoritative holder answer its explicitly
                // named request. Never substitute this window for a wrong one.
                if let Ok(asked) = &request
                    && let Some(id) = asked
                        .window
                        .filter(|id| *id != window.window_handle().window_id().as_u64())
                {
                    let holds = MainWindow::all(cx)
                        .into_iter()
                        .find(|handle| handle.window_id().as_u64() == id)
                        .is_some_and(|handle| {
                            handle
                                .read_with(cx, |view, _| {
                                    view.core_terminals
                                        .drives_work_terminal(&found.scope, &found.terminal)
                                })
                                .unwrap_or(false)
                        });
                    if holds {
                        continue;
                    }
                    request = Err(Response::error(
                        ErrorCode::WorkspaceNotFound,
                        "The requested window does not drive this terminal on its host",
                    ));
                }
                if self.remote_work.pending.len() >= LIMIT {
                    continue;
                }
                let Some(endpoint) = self
                    .endpoints
                    .iter()
                    .find(|endpoint| crate::browser::scope(endpoint) == found.scope)
                else {
                    continue;
                };
                let endpoint = endpoint.saved_target().clone();
                let claimed = cx.default_global::<Claims>();
                claimed.0.retain(|_, until| now < *until);
                let identity = (found.scope.clone(), found.terminal.clone(), key.clone());
                if claimed.0.len() >= LIMIT * 8 || claimed.0.contains_key(&identity) {
                    continue;
                }
                // Keep the claim past the answer, including long chat setup,
                // without extending every ordinary request's retention.
                let wait = request.as_ref().map_or(CREATE_TIMEOUT, |asked| {
                    Duration::from_secs(asked.operation.wait_seconds()).max(CREATE_TIMEOUT)
                });
                claimed.0.insert(identity, now + TIMEOUT * 4 + wait);
                let Some(backend) = self
                    .core_terminals
                    .hub_of(&Host::Remote(found.scope.clone()))
                    .and_then(|hub| hub.backend())
                    .cloned()
                else {
                    continue;
                };
                let claim = format!("{}{id}", remote::CLAIM_PREFIX);
                let Some(receiver) = claim::start(
                    backend.clone(),
                    found.terminal.clone(),
                    key.clone(),
                    claim.clone(),
                    value,
                ) else {
                    continue;
                };
                self.remote_work.pending.push(Pending {
                    workspace: workspace.clone(),
                    scope: found.scope.clone(),
                    terminal: found.terminal.clone(),
                    tab: found.tab,
                    reply: format!("{}{id}", remote::REPLY_PREFIX),
                    key,
                    claim,
                    request: Some(request),
                    backend,
                    started: now,
                    endpoint,
                    timeout: TIMEOUT,
                    step: Step::Claim(receiver),
                });
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
