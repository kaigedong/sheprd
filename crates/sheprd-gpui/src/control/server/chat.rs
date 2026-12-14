//! `chat status`, `chat shortcuts`, `chat favorite`, `chat show`, `chat hide`,
//! and `chat toggle`.
use super::{MainWindow, Watches, in_window, not_found, socket, window_for, work::spaces};
use crate::chat::brief::Brief;
use crate::control::protocol::{
    Call, Caller, ErrorCode, Response,
    chat::{ChatOp, MAX_BRIEF, Reply, valid_brief},
};
use gpui::App;
use std::time::Duration;

fn target_pane(
    caller: &Caller,
    pane: Option<String>,
    view: &crate::SheprdWindow,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<crate::SheprdWindow>,
) -> Option<String> {
    pane.or_else(|| callers_pane(caller))
        .or_else(|| view.focused_core_chat_key(window, cx))
        .or_else(|| {
            view.live
                .snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.focused_pane_id.clone())
        })
}

pub(super) fn serve(call: Call<ChatOp>, cx: &mut App) -> Response {
    let Call { caller, op } = call;
    match op {
        ChatOp::Inbox {
            pane, action: None, ..
        } => inbox::read(&caller, pane, cx),
        ChatOp::Inbox { .. } => Response::error(
            ErrorCode::InvalidRequest,
            "Inbox edits must wait for acknowledgement",
        ),
        ChatOp::Status => in_window(&caller, cx, |view, _, _| Response::Chat {
            reply: Reply::Chats {
                chats: info::infos(view),
            },
        }),
        ChatOp::New {
            agent,
            pane,
            prompt: None,
        } => start_new(&caller, agent, Destination::Tab(pane), None, cx).answer(cx),
        ChatOp::NewSpace { .. } => Response::error(
            ErrorCode::Failed,
            "A new space is answered once its chat tab opens",
        ),
        // Parked by `serve_parked` until its file is written.
        ChatOp::New {
            prompt: Some(_), ..
        } => Response::error(
            ErrorCode::Failed,
            "A brief is answered once its file is written",
        ),
        // Parked by `serve_parked` while Git lists the project.
        ChatOp::Resume { .. } => Response::error(
            ErrorCode::Failed,
            "A resume is answered by the parked server",
        ),
        ChatOp::Convert { pane } => {
            let pane = pane.or_else(|| callers_pane(&caller));
            in_window(&caller, cx, move |view, _, cx| {
                match view.convert_to_chat(pane.as_deref()) {
                    Ok((pane_id, agent)) => {
                        cx.notify();
                        Response::Chat {
                            reply: Reply::Converting {
                                agent: agent.name().into(),
                                pane_id,
                            },
                        }
                    }
                    Err(error) => Response::error(convert_code(&error), error.to_string()),
                }
            })
        }
        ChatOp::Commands { pane } => in_window(&caller, cx, |view, window, cx| {
            let Some(pane_id) = target_pane(&caller, pane, view, window, cx) else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            let Some(chat) = view.chats.pane(&pane_id).filter(|chat| chat.available()) else {
                return not_found(format!("Pane {pane_id} has no available chat"));
            };
            let (commands, complete) = crate::control::protocol::chat::bounded_choices(
                chat.session.transcript().commands.iter().cloned(),
            );
            Response::Chat {
                reply: Reply::Commands {
                    pane_id,
                    commands,
                    complete,
                },
            }
        }),
        ChatOp::Suggestions { pane } => in_window(&caller, cx, |view, window, cx| {
            let Some(pane_id) = target_pane(&caller, pane, view, window, cx) else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            let Some(chat) = view.chats.pane(&pane_id).filter(|chat| chat.available()) else {
                return not_found(format!("Pane {pane_id} has no available chat"));
            };
            let shortcuts = crate::text_shortcuts::Store::current(cx);
            let suggestions =
                crate::chat::next_steps::history(chat.session.transcript(), &shortcuts)
                    .into_iter()
                    .map(|row| crate::control::protocol::chat::SuggestionInfo {
                        label: row.chip.label,
                        shortcut: row.chip.shortcut,
                        sent: row.sent,
                    })
                    .collect();
            Response::Chat {
                reply: Reply::Suggestions {
                    pane_id,
                    suggestions,
                },
            }
        }),
        ChatOp::Shortcuts => in_window(&caller, cx, |_, _, cx| {
            let list = crate::text_shortcuts::Store::current(cx);
            let (shortcuts, complete) =
                crate::control::protocol::chat::bounded_shortcuts(list.visible().map(|shortcut| {
                    crate::control::protocol::chat::ShortcutInfo {
                        id: shortcut.id.clone(),
                        label: shortcut.label(),
                        title: shortcut.title.clone(),
                        text: shortcut.text.clone(),
                        uses: shortcut.uses,
                        pinned: shortcut.pinned,
                    }
                }));
            Response::Chat {
                reply: Reply::Shortcuts {
                    shortcuts,
                    sort: list.sort,
                    updated_ms: list.updated_ms,
                    complete,
                },
            }
        }),
        ChatOp::Favorite { switch, pane } => in_window(&caller, cx, |view, window, cx| {
            // A focused herdr-core terminal counts without a chat view: it
            // is nobody's Herdr pane.
            let pane = pane
                .or_else(|| callers_pane(&caller))
                .or_else(|| view.focused_core_key(window, cx))
                .or_else(|| {
                    view.live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_pane_id.clone())
                });
            let Some(pane) = pane else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            let Some(starred) = view.starred_pane(&pane) else {
                return not_found(format!("Pane {pane} runs no agent this window can star"));
            };
            let favorite = switch.apply(starred.favorite);
            if favorite != starred.favorite {
                crate::agent_favorites::AgentFavorites::set(
                    cx,
                    &starred.endpoint,
                    starred.key,
                    favorite,
                );
            }
            Response::Chat {
                reply: Reply::Favorite {
                    pane_id: pane,
                    favorite,
                },
            }
        }),
        ChatOp::Unread { switch, pane } => in_window(&caller, cx, |view, window, cx| {
            let pane = pane
                .or_else(|| callers_pane(&caller))
                .or_else(|| view.focused_core_key(window, cx))
                .or_else(|| {
                    view.live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_pane_id.clone())
                });
            let Some(pane) = pane else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            // The same agents favorites name, by the same keys.
            let Some(starred) = view.starred_pane(&pane) else {
                return not_found(format!("Pane {pane} runs no agent this window can mark"));
            };
            let agent = crate::agent_read::Agent {
                endpoint: starred.endpoint,
                key: starred.key,
            };
            let was = view.agent_read.contains(&agent.endpoint, &agent.key);
            let unread = switch.apply(was);
            if unread != was {
                crate::agent_read::AgentRead::set(cx, &agent, !unread);
            }
            Response::Chat {
                reply: Reply::Unread {
                    pane_id: pane,
                    unread,
                },
            }
        }),
        ChatOp::View { switch, pane } => in_window(&caller, cx, |view, window, cx| {
            // A herdr-core pane is nobody's Herdr pane: the one holding the
            // keyboard comes before Herdr's focused pane.
            let pane = pane
                .or_else(|| callers_pane(&caller))
                .or_else(|| view.focused_core_chat_key(window, cx))
                .or_else(|| {
                    view.live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_pane_id.clone())
                });
            let Some(pane) = pane else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            if !view.chats.pane(&pane).is_some_and(|chat| chat.available()) {
                return not_found(format!("Pane {pane} has no chat this window can show"));
            }
            let shown = switch.apply(view.chats.shown(&pane));
            view.set_chat_raw(&pane, !shown, window, cx);
            Response::Chat {
                reply: Reply::View {
                    pane_id: pane,
                    shown,
                },
            }
        }),
        ChatOp::Switch {
            agent: None,
            model: None,
            pane,
        } => switch::list(&caller, pane, cx),
        // Parked by `serve_parked` until the chat acknowledges the command.
        ChatOp::Switch { .. } => Response::error(
            ErrorCode::Failed,
            "A switch is answered once the chat acknowledges it",
        ),
        ChatOp::Voice { switch, pane } => in_window(&caller, cx, |view, window, cx| {
            let pane = pane
                .or_else(|| callers_pane(&caller))
                .or_else(|| view.focused_core_chat_key(window, cx))
                .or_else(|| {
                    view.live
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.focused_pane_id.clone())
                });
            let Some(pane) = pane else {
                return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
            };
            if !view.chats.shown(&pane) {
                return not_found(format!(
                    "Pane {pane} shows no chat voice mode can open over"
                ));
            }
            let on = switch.apply(view.chat_voice_open(&pane));
            if on && !view.open_chat_voice(&pane, window, cx) {
                return not_found(format!("The chat in {pane} takes no prompts from here"));
            }
            if !on {
                view.close_chat_voice(&pane, window, cx);
            }
            Response::Chat {
                reply: Reply::Voice { pane_id: pane, on },
            }
        }),
    }
}

#[derive(Clone)]
enum Destination {
    Tab(Option<String>),
    Space(String),
}

struct Opening {
    handle: MainWindow,
    wait: spaces::KeptWait,
}

impl Opening {
    fn poll(&self, cx: &mut App) -> Option<Response> {
        let response = self
            .handle
            .update(cx, |view, window, cx| {
                spaces::poll_kept(view, &self.wait, window, cx)
            })
            .unwrap_or_else(|_| Some(Response::error(ErrorCode::NoWindow, "The window closed")))?;
        Some(match response {
            Response::Work {
                reply: crate::control::protocol::work::Reply::Space { space },
            } => Response::Chat {
                reply: Reply::Space { space },
            },
            other => other,
        })
    }
}

/// What `chat new` made of a request.
enum Started {
    Opening(Box<Opening>),
    Answered(Response),
    /// The chat runs on another host, which must first get a copy of the
    /// brief; it starts once it has one.
    Copy(Box<(Brief, sheprd_client::ConnectTarget)>),
}

impl Started {
    fn failed(error: crate::chat::StartError, brief: Option<&Brief>) -> Self {
        if let crate::chat::StartError::BriefHost(target) = &error
            && target.is_remote()
            && let Some(brief) = brief.filter(|brief| brief.copy.is_none())
        {
            return Self::Copy(Box::new((brief.clone(), target.clone())));
        }
        Self::Answered(Response::error(start_code(&error), error.to_string()))
    }

    /// The answer, for a start that cannot copy its brief anywhere: one
    /// that would need a copy is refused, and its brief deleted.
    fn answer(self, cx: &App) -> Response {
        match self {
            Self::Answered(response) => response,
            Self::Opening(_) => unreachable!("space creation always waits for the first tab"),
            Self::Copy(copy) => {
                let (brief, target) = *copy;
                discard(Some(brief), cx);
                let error = crate::chat::StartError::BriefHost(target);
                Response::error(start_code(&error), error.to_string())
            }
        }
    }
}

/// `chat new`: a tab running a chat, started with `brief` when it has one.
/// A brief that does not reach a program is deleted, except one that must
/// first be copied to the chat's host, which is handed back for that.
fn start_new(
    caller: &Caller,
    agent: Option<String>,
    destination: Destination,
    mut brief: Option<Brief>,
    cx: &mut App,
) -> Started {
    let named = match agent.map(|agent| agent.parse::<sheprd_chat_protocol::Agent>()) {
        None => None,
        Some(Ok(agent)) => Some(agent),
        Some(Err(_)) => {
            discard(brief, cx);
            return Started::Answered(Response::error(
                ErrorCode::InvalidRequest,
                format!(
                    "Unknown agent; known agents are {}",
                    sheprd_chat_protocol::Agent::names()
                ),
            ));
        }
    };
    let own = callers_pane(caller);
    let handle = match window_for(caller, cx) {
        Ok(handle) => handle,
        Err(response) => {
            discard(brief, cx);
            return Started::Answered(response);
        }
    };
    let kept = brief.clone();
    let result = handle.update(cx, |view, window, cx| {
        // A chat's agent asking for another chat gets one like its
        // own: the same agent, unless it names another, and then
        // the same settings too.
        let like = own.as_deref().and_then(|own| view.like_chat(own));
        let Some(agent) = named.or(like.as_ref().map(|(agent, _)| *agent)) else {
            return Started::Answered(Response::error(
                ErrorCode::InvalidRequest,
                format!(
                    "Name an agent ({}); only a chat's own agent may leave it out",
                    sheprd_chat_protocol::Agent::names()
                ),
            ));
        };
        // The brief is the asking chat's agent's, whatever agent it starts.
        if let Some(brief) = &mut brief {
            brief.from = like.as_ref().map(|(agent, _)| *agent);
        }
        let carry = like
            .as_ref()
            .filter(|(own, _)| *own == agent)
            .map(|(_, settings)| settings);
        let beside = match destination {
            Destination::Tab(pane) => pane.or(own),
            Destination::Space(label) => {
                let space = match spaces::ChatSpace::plan(view, caller, label, cx) {
                    Ok(space) => space,
                    Err(response) => return Started::Answered(response),
                };
                view.chats.brief = brief;
                // Prepare before saving a space. A remote brief may need a copy
                // and a retry, and neither attempt should leave a placeholder.
                let result = view
                    .prepare_core_chat(agent, &space.host, carry)
                    .map_err(|error| Started::failed(error, kept.as_ref()))
                    .and_then(|spawn| {
                        space
                            .start(view, spawn, window, cx)
                            .map_err(Started::Answered)
                    });
                view.chats.brief = None;
                let wait = match result {
                    Ok(wait) => wait,
                    Err(answer) => return answer,
                };
                view.chats.last_started = Some(agent);
                cx.notify();
                return Started::Opening(Box::new(Opening {
                    handle: handle.clone(),
                    wait,
                }));
            }
        };
        // A command outside a pane may use the core tab in the active group.
        let core = beside
            .is_none()
            .then(|| view.core_chat_group_tab(None, cx))
            .flatten();
        view.chats.brief = brief;
        let started = if let Some(key) = beside
            .as_deref()
            .filter(|key| key.starts_with("core:") || key.starts_with("core@"))
        {
            view.start_core_chat_beside(agent, key, carry, cx)
        } else {
            match core {
                Some(tab) => view.start_core_chat(agent, tab, carry, cx),
                None if beside.is_none() && view.kept_in_front().is_some() => {
                    view.start_kept_core_chat(agent, carry, None, false, cx)
                }
                None => view.start_chat_with_focus(agent, beside.as_deref(), carry, false),
            }
        };
        view.chats.brief = None;
        match started {
            Ok(()) => {
                cx.notify();
                Started::Answered(Response::Chat {
                    reply: Reply::Started {
                        agent: agent.name().into(),
                    },
                })
            }
            Err(error) => Started::failed(error, kept.as_ref()),
        }
    });
    let started = result.unwrap_or_else(|_| {
        Started::Answered(Response::error(ErrorCode::NoWindow, "The window closed"))
    });
    if matches!(started, Started::Answered(Response::Error { .. })) {
        discard(kept, cx);
    }
    started
}

/// Deletes, off the UI thread, a brief no chat will read.
fn discard(brief: Option<Brief>, cx: &App) {
    if let Some(brief) = brief {
        cx.background_executor()
            .spawn(async move { brief.discard() })
            .detach();
    }
}

/// Park a launch while its brief is written or copied, then wait for
/// the first tab when the chat has a space of its own.
pub(super) fn serve_parked(
    call: Call<ChatOp>,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let Call { caller, op } = call;
    if let ChatOp::Inbox {
        pane,
        action: Some(action),
        until_ms,
    } = op
    {
        return inbox::edit(&caller, pane, action, until_ms, incoming, watches, cx);
    }
    if let ChatOp::Resume {
        cwd,
        pane,
        session,
        all,
    } = op
    {
        let asked = resume::Asked {
            cwd,
            pane,
            session,
            all,
        };
        return resume::serve(caller, asked, incoming, watches, cx);
    }
    if let ChatOp::Switch { agent, model, pane } = op {
        return switch::serve_parked(caller, agent, model, pane, incoming, watches, cx);
    }
    let timeout = Duration::from_secs(op.wait_seconds());
    let (agent, destination, prompt) = match op {
        ChatOp::New {
            agent,
            pane,
            prompt: Some(prompt),
        } => (agent, Destination::Tab(pane), Some(prompt)),
        ChatOp::NewSpace {
            agent,
            label,
            prompt,
        } => (agent, Destination::Space(label), prompt),
        op => {
            incoming.respond(serve(Call { caller, op }, cx));
            return;
        }
    };
    if prompt.as_deref().is_some_and(|text| !valid_brief(text)) {
        incoming.respond(Response::error(
            ErrorCode::InvalidRequest,
            format!("A brief is text of at most {MAX_BRIEF} bytes"),
        ));
        return;
    }
    let written = prompt.map(|prompt| write_brief(&caller, prompt, cx));
    let mut opening: Option<Box<Opening>> = None;
    let mut copied: Option<brief_copy::Slot> = None;
    let abandon = brief_copy::Abandon::default();
    watches.add(
        incoming,
        timeout,
        move |cx| {
            if let Some(opening) = &opening {
                return opening.poll(cx);
            }
            let brief = match copied.as_ref().or(written.as_ref()) {
                None => None,
                Some(slot) => match slot.take()? {
                    Ok(brief) => Some(brief),
                    Err(error) => return Some(brief_copy::refusal(&error)),
                },
            };
            match start_new(&caller, agent.clone(), destination.clone(), brief, cx) {
                Started::Copy(copy) if copied.is_none() => {
                    let (brief, target) = *copy;
                    copied = Some(brief_copy::copy(brief, target, abandon.flag(), cx));
                    None
                }
                Started::Opening(wait) => {
                    opening = Some(wait);
                    None
                }
                started => Some(started.answer(cx)),
            }
        },
        Response::error(ErrorCode::Timeout, "Timed out starting the chat"),
        cx,
    );
}

fn write_brief(caller: &Caller, prompt: String, cx: &mut App) -> brief_copy::Slot {
    let parent = callers_pane(caller).and_then(|key| {
        let handle = window_for(caller, cx).ok()?;
        handle
            .read_with(cx, |view, _| {
                let pane = view.chats.pane(&key)?;
                let transcript = pane.session.transcript();
                let turn = transcript.turn?;
                Some(transcript.delegated_brief().map_or_else(
                    || sheprd_chat_protocol::brief::Delegation {
                        endpoint: pane.target.endpoint.clone(),
                        started_ms: turn.started_ms,
                    },
                    |(root, _)| root.clone(),
                ))
            })
            .ok()
            .flatten()
    });
    let written = brief_copy::Slot::default();
    written.fill(
        async move {
            // Whether the program takes briefs is asked of the one the chat
            // runs: this computer's when it starts here (`BriefUnsupported`),
            // the host's before a copy goes there.
            let mut brief = Brief::write(&prompt, None)?;
            brief.parent = parent;
            if let Some(owner) = &brief.parent {
                let task = sheprd_chat_protocol::brief::DelegatedTask::new(owner.clone(), &prompt);
                brief.report_launch(Some(task.label));
            }
            Ok(brief)
        },
        cx,
    );
    written
}

/// The caller's own pane, as chats key it: its Herdr pane, or its
/// herdr-core terminal as `core:t7`, so a caller in one moves its own
/// terminal's agent rather than Herdr 1's focused pane.
fn callers_pane(caller: &Caller) -> Option<String> {
    crate::control::origin(caller.pane_id.as_deref(), caller.terminal_id.as_deref())
        .map(std::borrow::Cow::into_owned)
}

/// How a chat that did not start is reported to the caller.
fn start_code(error: &crate::chat::StartError) -> ErrorCode {
    use crate::chat::StartError;
    match error {
        StartError::AgentMissing(_)
        | StartError::BriefHost(_)
        | StartError::BriefUnsupported
        | StartError::FindUnsupported
        | StartError::ResumeRemote
        | StartError::Disabled
        | StartError::Line
        | StartError::NotLocal
        | StartError::ProgramMissing => ErrorCode::Unsupported,
        StartError::NoWorkspace => ErrorCode::NotFound,
        StartError::SlotBusy | StartError::ProgramUnknown | StartError::ResumeStarting => {
            ErrorCode::Busy
        }
        StartError::NotConnected
        | StartError::Request(_)
        | StartError::Response
        | StartError::Timeout => ErrorCode::Failed,
    }
}

/// How an agent that did not move is reported to the caller.
fn convert_code(error: &crate::chat::ConvertError) -> ErrorCode {
    use crate::chat::ConvertError;
    use sheprd_client::herdr::convert;
    match error {
        ConvertError::Program(error) => start_code(error),
        ConvertError::Convert(
            convert::Error::Line
            | convert::Error::NoCoreSession(_)
            | convert::Error::NoSession(_)
            | convert::Error::NoShell(_)
            | convert::Error::Unknown(_)
            | convert::Error::Unsupported(_),
        )
        | ConvertError::Disabled
        | ConvertError::HostProgram(_)
        | ConvertError::NoHome
        | ConvertError::NotReachable => ErrorCode::Unsupported,
        ConvertError::Convert(
            convert::Error::AlreadyChat
            | convert::Error::FolderGone(_)
            | convert::Error::NoAgent
            | convert::Error::NotRunning(_),
        ) => ErrorCode::NotFound,
        ConvertError::AlreadyConverting
        | ConvertError::Claimed
        | ConvertError::Convert(convert::Error::Busy(_)) => ErrorCode::Busy,
        ConvertError::Convert(
            convert::Error::Moved | convert::Error::StillRunning(_) | convert::Error::Stopped,
        )
        | ConvertError::Answer(_)
        | ConvertError::Core(_)
        | ConvertError::Existing(_)
        | ConvertError::NotConnected
        | ConvertError::Remote(_)
        | ConvertError::Stale
        | ConvertError::Type(_)
        | ConvertError::Worker(_) => ErrorCode::Failed,
        #[cfg(feature = "tmux")]
        ConvertError::Tmux(_) => ErrorCode::Failed,
    }
}

mod brief_copy;
mod inbox;
mod resume;
mod switch;

mod info {
    use crate::{
        SheprdWindow,
        control::protocol::chat::{ChatInfo, InputMode},
    };
    use sheprd_chat_protocol::Status;

    pub(super) fn infos(view: &SheprdWindow) -> Vec<ChatInfo> {
        view.chats
            .panes()
            .map(|chat| {
                let transcript = chat.session.transcript();
                let mut status = match transcript.status {
                    Status::Starting => "starting",
                    Status::Idle => "idle",
                    Status::Working => "working",
                    Status::Failed { .. } => "failed",
                    Status::Exited { .. } => "exited",
                };
                if chat.target.existing.is_some()
                    && view.live.snapshot.as_ref().is_some_and(|snapshot| {
                        snapshot.agents.iter().any(|agent| {
                            agent.pane_id == chat.target.pane_id
                                && agent.agent_status
                                    == sheprd_client::protocol::AgentStatus::Blocked
                        })
                    })
                {
                    status = "blocked";
                }
                let backend = match &chat.target.surface {
                    crate::chat::Surface::Herdr => sheprd_backend::TerminalBackend::Herdr,
                    crate::chat::Surface::Core(id)
                    | crate::chat::Surface::RemoteCore { terminal: id, .. } => {
                        sheprd_backend::TerminalBackend::owner(id)
                    }
                };
                ChatInfo {
                    backend: Some(backend.name().into()),
                    service: match transcript.service {
                        Some(sheprd_chat_protocol::ChatService::T3Code) => Some("t3_code".into()),
                        _ => None,
                    },
                    pane_id: chat.target.pane_id.clone(),
                    agent: chat.session.agent().to_owned(),
                    input_mode: if chat.target.existing.is_some() {
                        InputMode::Terminal
                    } else if transcript.read_only {
                        InputMode::ReadOnly
                    } else {
                        InputMode::Chat
                    },
                    session_id: transcript
                        .session
                        .as_ref()
                        .map(|session| session.id.clone()),
                    status: status.into(),
                    attached: chat.attached(),
                    shown: view.chats.shown(&chat.target.pane_id),
                    permissions: transcript.permissions.len(),
                    queued: transcript.queued.len(),
                    model: transcript
                        .option(sheprd_chat_protocol::OptionCategory::Model)
                        .map(sheprd_chat_protocol::ConfigOption::current_name),
                    context: transcript
                        .usage
                        .as_ref()
                        .filter(|usage| usage.size > 0)
                        .map(sheprd_chat_protocol::Usage::percent),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
