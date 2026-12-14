//! The translation between the session's ACP and Codex's app server, free
//! of threads and pipes.

use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

use acp::v1 as wire;
use serde_json::{Value, json};

use crate::codex::{approval, background, background::Background, items, settings::Settings};
use crate::{
    harness::{Out, Translator, out, steer},
    project::{STOP_METHOD, Tag},
    rpc::Inbound,
};

mod commands;
mod slash;

/// What a request to Codex is waiting for.
#[derive(Debug)]
enum Pending {
    Initialize,
    Models,
    Skills,
    /// `thread/start` or `thread/resume`, answering `session/new` or `load`.
    Thread(wire::RequestId),
    /// `turn/start`, answering nothing itself: the turn ends the prompt.
    Turn,
    /// `turn/steer`, answering the session's steered prompt `prompt`.
    Steer {
        acp: wire::RequestId,
        prompt: uuid::Uuid,
    },
    Interrupt,
    /// `turn/interrupt` of a sub-agent's turn, which says when it fails.
    StopActivity,
}

/// The session's request to open a thread, waiting for the handshake.
#[derive(Debug)]
struct Opening {
    acp: wire::RequestId,
    cwd: String,
    resume: Option<String>,
}

#[derive(Debug, Default)]
pub(super) struct Bridge {
    fork: Option<sheprd_chat_protocol::thread::continuation::CodexPoint>,
    asks: HashMap<i64, approval::Ask>,
    background: Background,
    commands: commands::Commands,
    cwd: String,
    skills: HashSet<String>,
    /// Codex's `model/list`, kept until the thread opens.
    models: Option<Value>,
    next_id: i64,
    next_request: i64,
    opening: Option<Opening>,
    patch: Option<String>,
    pending: HashMap<i64, Pending>,
    /// A thread opened before `model/list` answered, finished once it has.
    opened: Option<(wire::RequestId, Value)>,
    /// The running `session/prompt`, answered when its turn completes.
    prompt: Option<wire::RequestId>,
    ready: bool,
    reset_ms: Option<u64>,
    settings: Settings,
    /// Items whose text came in pieces, so their whole text is not shown
    /// again.
    streamed: HashSet<String>,
    thread: Option<String>,
    /// The turn's tokens, from the last usage update.
    tokens: Option<Value>,
    turn: Option<String>,
    /// The session asked to cancel before the turn had an id.
    interrupting: bool,
}

impl Translator for Bridge {
    fn next_tick(&self) -> Option<Instant> {
        self.commands.next_tick()
    }

    fn tick(&mut self) -> Vec<Out> {
        let session = self.session().to_owned();
        self.commands.flush(&session)
    }

    fn start(&mut self) -> Vec<Out> {
        vec![self.call(
            "initialize",
            json!({
                "clientInfo": {"name": "herdr-acp", "title": "Sheprd", "version": env!("CARGO_PKG_VERSION")},
                "capabilities": {"experimentalApi": false, "requestAttestation": false},
            }),
            Pending::Initialize,
        )]
    }

    fn on_session(&mut self, inbound: Inbound) -> Vec<Out> {
        match inbound {
            Inbound::Request { id, method, params } => self.request(id, &method, params),
            Inbound::Notification { method, .. } if method == "session/cancel" => self.cancel(),
            Inbound::Notification { method, params } if method == STOP_METHOD => {
                self.stop_activity(&params)
            }
            Inbound::Response { id, result } => {
                let wire::RequestId::Number(id) = id else {
                    return Vec::new();
                };
                self.asks
                    .remove(&id)
                    .map(|ask| ask.answer(self.session(), &result))
                    .unwrap_or_default()
            }
            Inbound::Notification { .. } | Inbound::Closed(_) => Vec::new(),
        }
    }

    fn on_harness(&mut self, message: &Value) -> Vec<Out> {
        let method = message.get("method").and_then(Value::as_str);
        let id = message.get("id").filter(|id| !id.is_null());
        let params = message.get("params").unwrap_or(&Value::Null);
        match (method, id) {
            (Some(method), Some(id)) => self.server_request(method, id.clone(), params),
            (Some(method), None) => self.notification(method, params),
            (None, Some(id)) => self.response(id, message),
            (None, None) => Vec::new(),
        }
    }
}

impl Bridge {
    pub(super) fn for_fork(point: sheprd_chat_protocol::thread::continuation::CodexPoint) -> Self {
        Self {
            fork: Some(point),
            ..Self::default()
        }
    }

    fn call(&mut self, method: &str, params: Value, pending: Pending) -> Out {
        self.next_id += 1;
        self.pending.insert(self.next_id, pending);
        Out::Harness(json!({"id": self.next_id, "method": method, "params": params}))
    }

    fn session(&self) -> &str {
        self.thread.as_deref().unwrap_or_default()
    }

    fn request(&mut self, id: wire::RequestId, method: &str, params: Value) -> Vec<Out> {
        let field = |key: &str| params.get(key).and_then(Value::as_str).map(str::to_owned);
        match method {
            "initialize" => vec![out::reply(id, out::initialized())],
            "session/new" | "session/load" => {
                self.opening = Some(Opening {
                    acp: id,
                    cwd: field("cwd").unwrap_or_default(),
                    resume: (method == "session/load")
                        .then(|| field("sessionId"))
                        .flatten(),
                });
                self.open()
            }
            "session/prompt" => self.prompt(id, &params),
            steer::METHOD => self.steer(id, params),
            "session/set_mode" => {
                let mode = field("modeId").unwrap_or_default();
                let result = if self.settings.set_mode(&mode) {
                    Ok(json!({}))
                } else {
                    Err(wire::Error::invalid_params())
                };
                vec![out::reply(id, result)]
            }
            "session/set_config_option" => {
                let result = match out::chosen(params) {
                    Some((setting, value)) if self.settings.set(&setting, &value) => {
                        Ok(json!({"configOptions": self.settings.options()}))
                    }
                    _ => Err(wire::Error::invalid_params()),
                };
                vec![out::reply(id, result)]
            }
            _ => vec![out::reply(id, Err(wire::Error::method_not_found()))],
        }
    }

    /// Opens the thread once the handshake is done and a session asked.
    fn open(&mut self) -> Vec<Out> {
        if !self.ready {
            return Vec::new();
        }
        let Some(opening) = self.opening.take() else {
            return Vec::new();
        };
        let mut outs = Vec::new();
        if self.models.is_none() {
            outs.push(self.call("model/list", json!({}), Pending::Models));
        }
        self.cwd.clone_from(&opening.cwd);
        let (method, params) = match &opening.resume {
            Some(thread) => (
                "thread/resume",
                json!({"threadId": thread, "cwd": opening.cwd}),
            ),
            None => match self.fork {
                Some(point) => (
                    "thread/fork",
                    json!({
                        "threadId":point.session, "lastTurnId":point.turn,
                        "cwd":opening.cwd, "excludeTurns":false,
                    }),
                ),
                None => ("thread/start", json!({"cwd": opening.cwd})),
            },
        };
        outs.push(self.call(method, params, Pending::Thread(opening.acp)));
        outs
    }

    fn prompt(&mut self, id: wire::RequestId, params: &Value) -> Vec<Out> {
        let Some(thread) = self.thread.clone() else {
            return vec![out::reply(id, Err(wire::Error::invalid_params()))];
        };
        if self.prompt.is_some() {
            return vec![out::reply(
                id,
                Err(out::failure("A turn is already running.")),
            )];
        }
        let Ok(mut request) = serde_json::from_value::<wire::PromptRequest>(params.clone()) else {
            return vec![out::reply(id, Err(wire::Error::invalid_params()))];
        };
        self.prompt = Some(id);
        self.reset_ms = None;
        self.interrupting = false;
        self.tokens = None;
        self.patch = None;
        if let Some(out) = self.slash(&mut request.prompt) {
            return vec![out];
        }
        let input: Vec<Value> = request.prompt.iter().filter_map(input).collect();
        let mut turn = self.settings.turn();
        turn.insert("threadId".to_owned(), json!(thread));
        turn.insert("input".to_owned(), Value::Array(input));
        vec![self.call("turn/start", Value::Object(turn), Pending::Turn)]
    }

    /// Adds a prompt to the running turn, which Codex reads at its next
    /// step; one that comes after the turn ended is refused.
    fn steer(&mut self, id: wire::RequestId, params: Value) -> Vec<Out> {
        let Ok(request) = serde_json::from_value::<steer::Steer>(params) else {
            return vec![out::reply(id, Err(wire::Error::invalid_params()))];
        };
        let (Some(thread), Some(turn), Some(_), false) = (
            self.thread.clone(),
            self.turn.clone(),
            self.prompt.as_ref(),
            self.interrupting,
        ) else {
            return vec![out::reply(id, Err(out::failure("No turn is running.")))];
        };
        let input: Vec<Value> = request.prompt.iter().filter_map(input).collect();
        let params = json!({
            "threadId": thread,
            "expectedTurnId": turn,
            "input": input,
            "clientUserMessageId": request.id.to_string(),
        });
        vec![self.call(
            "turn/steer",
            params,
            Pending::Steer {
                acp: id,
                prompt: request.id,
            },
        )]
    }

    fn cancel(&mut self) -> Vec<Out> {
        if self.prompt.is_none() {
            return Vec::new();
        }
        match (self.thread.clone(), self.turn.clone()) {
            (Some(thread), Some(turn)) => vec![self.call(
                "turn/interrupt",
                json!({"threadId": thread, "turnId": turn}),
                Pending::Interrupt,
            )],
            // The turn's id comes with its start; it is interrupted then.
            _ => {
                self.interrupting = true;
                Vec::new()
            }
        }
    }

    /// Interrupts a sub-agent's turn; its thread reports how it ended.
    fn stop_activity(&mut self, params: &Value) -> Vec<Out> {
        let target = params
            .get("callId")
            .and_then(Value::as_str)
            .and_then(|call| self.background.child_of(call))
            .map(|(thread, turn)| json!({"threadId": thread, "turnId": turn}));
        target
            .map(|target| self.call("turn/interrupt", target, Pending::StopActivity))
            .into_iter()
            .collect()
    }

    fn response(&mut self, id: &Value, message: &Value) -> Vec<Out> {
        let Some(pending) = id.as_i64().and_then(|id| self.pending.remove(&id)) else {
            return Vec::new();
        };
        let result = match message.get("error") {
            Some(error) => Err(error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Codex refused the request.")
                .to_owned()),
            None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
        };
        match pending {
            Pending::Initialize => match result {
                Ok(_) => {
                    self.ready = true;
                    let mut outs = vec![Out::Harness(json!({"method": "initialized"}))];
                    outs.extend(self.open());
                    outs
                }
                Err(message) => self
                    .opening
                    .take()
                    .map(|opening| {
                        out::reply(
                            opening.acp,
                            Err(out::failure(format!("Codex's handshake failed: {message}"))),
                        )
                    })
                    .into_iter()
                    .collect(),
            },
            Pending::Models => {
                // Without a list the session still opens, with no model setting.
                self.models = Some(result.unwrap_or(Value::Null));
                self.opened
                    .take()
                    .into_iter()
                    .flat_map(|(acp, thread)| self.thread_opened(acp, &thread))
                    .collect()
            }
            Pending::Thread(acp) => match result {
                Ok(thread) if self.models.is_none() => {
                    self.opened = Some((acp, thread));
                    Vec::new()
                }
                Ok(thread) => self.thread_opened(acp, &thread),
                Err(message) => vec![out::reply(acp, Err(out::failure(message)))],
            },
            Pending::Skills => vec![self.palette(&result.unwrap_or(Value::Null))],
            Pending::Turn => match result {
                Ok(started) => self.turn_started(started.pointer("/turn/id")),
                Err(message) => {
                    self.commands.clear();
                    self.prompt
                        .take()
                        .map(|id| out::reply(id, Err(out::failure(message))))
                        .into_iter()
                        .collect()
                }
            },
            // Codex took the prompt into the turn's input, read at its next
            // step.
            Pending::Steer { acp, prompt } => match result {
                Ok(_) => vec![
                    steer::steered(self.session(), prompt),
                    out::reply(acp, Ok(json!({}))),
                ],
                Err(message) => vec![out::reply(acp, Err(out::failure(message)))],
            },
            Pending::Interrupt => Vec::new(),
            Pending::StopActivity => result
                .err()
                .map(|message| {
                    out::notice(
                        self.session(),
                        wire::NoticeSeverity::Warning,
                        format!("Codex could not stop that sub-agent: {message}"),
                    )
                })
                .into_iter()
                .collect(),
        }
    }

    fn thread_opened(&mut self, acp: wire::RequestId, thread: &Value) -> Vec<Out> {
        let id = thread
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if let Some(point) = self.fork {
            let last = thread
                .pointer("/thread/turns")
                .and_then(Value::as_array)
                .and_then(|turns| turns.last());
            if id
                .parse::<uuid::Uuid>()
                .is_ok_and(|child| child != point.session)
                && thread.pointer("/thread/forkedFromId") == Some(&json!(point.session))
                && last.is_some_and(|turn| {
                    turn["id"] == json!(point.turn) && turn["status"] == "completed"
                })
            {
                self.fork = None;
            } else {
                return vec![out::reply(
                    acp,
                    Err(out::failure(
                        "Codex did not confirm the selected response. The fork cannot be used.",
                    )),
                )];
            }
        }
        self.thread = Some(id.to_owned());
        self.commands.clear();
        self.settings = Settings::new(self.models.as_ref().unwrap_or(&Value::Null), thread);
        vec![
            out::reply(
                acp,
                out::opened(id, Some(self.settings.modes()), &self.settings.options()),
            ),
            self.palette(&Value::Null),
            self.list_skills(),
        ]
    }

    fn turn_started(&mut self, turn: Option<&Value>) -> Vec<Out> {
        let Some(turn) = turn.and_then(Value::as_str) else {
            return Vec::new();
        };
        if self.turn.as_deref() != Some(turn) {
            self.commands.clear();
            self.patch = None;
            self.turn = Some(turn.to_owned());
        }
        if std::mem::take(&mut self.interrupting) {
            return self.cancel();
        }
        Vec::new()
    }

    fn server_request(&mut self, method: &str, id: Value, params: &Value) -> Vec<Out> {
        let Some((call, options, ask)) = approval::ask(method, id.clone(), params) else {
            return vec![Out::Harness(json!({
                "id": id,
                "error": {"code": -32601, "message": "Sheprd does not support this request."},
            }))];
        };
        self.next_request += 1;
        self.asks.insert(self.next_request, ask);
        let request = wire::RequestPermissionRequest::new(self.session().to_owned(), call, options);
        vec![out::ask(
            self.next_request,
            "session/request_permission",
            &request,
        )]
    }

    fn notification(&mut self, method: &str, params: &Value) -> Vec<Out> {
        if method == "skills/changed"
            && self.thread.is_some()
            && !self.pending.values().any(|p| matches!(p, Pending::Skills))
        {
            return vec![self.list_skills()];
        }
        if method == "account/updated" {
            // A new login cannot inherit consent for the previous account.
            self.reset_ms = None;
            return vec![limit_update(None)];
        }
        if method == "account/rateLimits/updated" {
            self.reset_ms = quota_reset(&params["rateLimits"]);
            return if self.prompt.is_none() {
                vec![limit_update(self.reset_ms)]
            } else {
                Vec::new()
            };
        }
        let thread = params.get("threadId").and_then(Value::as_str);
        if let Some(thread) = thread.filter(|thread| Some(*thread) != self.thread.as_deref()) {
            return self.child(method, params, thread);
        }
        let session = self.session().to_owned();
        let text = |key: &str| params.get(key).and_then(Value::as_str);
        match method {
            "item/agentMessage/delta"
            | "item/reasoning/summaryTextDelta"
            | "item/reasoning/textDelta" => {
                let (Some(item), Some(delta)) = (
                    text("itemId"),
                    text("delta").filter(|delta| !delta.is_empty()),
                ) else {
                    return Vec::new();
                };
                self.streamed.insert(item.to_owned());
                let thought = method != "item/agentMessage/delta";
                vec![out::chunk(&session, thought, delta, Some(item))]
            }
            "item/commandExecution/outputDelta" => self.command_output(params),
            "item/started" => self.item_started(params),
            "item/completed" => self.item_completed(params),
            "turn/started" => self.turn_started(params.pointer("/turn/id")),
            "turn/completed" if self.ends_turn(params) => self.turn_completed(params.get("turn")),
            "turn/diff/updated" => {
                // Each update replaces the entire patch. An oversized replacement
                // must invalidate the previous one instead of showing a stale diff.
                if self.prompt.is_some()
                    && self.turn.is_some()
                    && text("turnId") == self.turn.as_deref()
                {
                    self.patch = text("diff")
                        .filter(|patch| patch.len() <= crate::project::MAX_ENTRY_TEXT)
                        .map(str::to_owned);
                }
                Vec::new()
            }
            "turn/plan/updated" => vec![out::update(
                &session,
                wire::SessionUpdate::Plan(items::plan(params)),
            )],
            "thread/tokenUsage/updated" => self.usage(params.get("tokenUsage")),
            "thread/compacted" => vec![out::notice(
                &session,
                wire::NoticeSeverity::Info,
                "Codex compacted the conversation.",
            )],
            // Refused for want of a login, the turn's failure says how to
            // sign in; Codex's own reports of the refusal would only repeat it.
            "warning" if text("message").is_some_and(|message| message.contains(UNAUTHORIZED)) => {
                Vec::new()
            }
            "warning" => text("message")
                .map(|message| out::notice(&session, wire::NoticeSeverity::Warning, message))
                .into_iter()
                .collect(),
            "error" if unauthorized(params.get("error")) => Vec::new(),
            "error" if params.get("willRetry") != Some(&Value::Bool(true)) => params
                .pointer("/error/message")
                .and_then(Value::as_str)
                .map(|message| out::notice(&session, wire::NoticeSeverity::Error, message))
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Whether a `turn/completed` is not a late one of an earlier turn.
    fn ends_turn(&self, params: &Value) -> bool {
        let ended = params.pointer("/turn/id").and_then(Value::as_str);
        ended.is_none() || self.turn.is_none() || ended == self.turn.as_deref()
    }

    fn item_completed(&mut self, params: &Value) -> Vec<Out> {
        let Some(item) = params.get("item") else {
            return Vec::new();
        };
        let session = self.session().to_owned();
        let id = item.get("id").and_then(Value::as_str).unwrap_or_default();
        if item.get("type").and_then(Value::as_str) == Some("commandExecution") {
            if self.stale_command(params) && !self.background.is_shell(id) {
                return Vec::new();
            }
            // The final output replaces what streamed, even when empty.
            self.command_ended(params, id);
        }
        let streamed = self.streamed.remove(id);
        match item.get("type").and_then(Value::as_str) {
            Some("agentMessage") if !streamed => item
                .get("text")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(|text| out::chunk(&session, false, text, Some(id)))
                .into_iter()
                .collect(),
            Some("reasoning") if !streamed => {
                let summary: Vec<&str> = item
                    .get("summary")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                (!summary.is_empty())
                    .then(|| out::chunk(&session, true, &summary.join("\n\n"), Some(id)))
                    .into_iter()
                    .collect()
            }
            _ => {
                let (own, others) = self.background.completed(item);
                let mut outs: Vec<Out> = items::completed(item)
                    .map(|update| {
                        let update = match own {
                            Some(report) => update.meta(Tag::activity(report).meta()),
                            None => update,
                        };
                        out::update(&session, wire::SessionUpdate::ToolCallUpdate(update))
                    })
                    .into_iter()
                    .collect();
                outs.extend(others.into_iter().map(|other| self.reported(other)));
                outs
            }
        }
    }

    /// An event of another thread: a sub-agent's calls show under the call
    /// that spawned it, and its turn's end ends it. Other threads are not
    /// this session's.
    fn child(&mut self, method: &str, params: &Value, thread: &str) -> Vec<Out> {
        let Some(parent) = self.background.parent(thread).map(str::to_owned) else {
            return Vec::new();
        };
        let session = self.session().to_owned();
        let item = params.get("item");
        let stoppable = params
            .get("turnId")
            .or_else(|| params.pointer("/turn/id"))
            .and_then(Value::as_str)
            .filter(|_| method != "turn/completed")
            .and_then(|turn| self.background.child_turn(thread, turn))
            .map(|known| self.reported(known));
        let mut outs: Vec<Out> = stoppable.into_iter().collect();
        outs.extend(match method {
            "item/started" => item
                .and_then(items::started)
                .map(|call| {
                    let tag = Tag {
                        parent: Some(parent),
                        ..Tag::default()
                    };
                    out::update(
                        &session,
                        wire::SessionUpdate::ToolCall(call.meta(tag.meta())),
                    )
                })
                .into_iter()
                .collect(),
            "item/completed" => item
                .and_then(items::completed)
                .map(|update| out::update(&session, wire::SessionUpdate::ToolCallUpdate(update)))
                .into_iter()
                .collect(),
            "turn/completed" => {
                let status = params.pointer("/turn/status").and_then(Value::as_str);
                self.background
                    .child_turn_completed(thread, status)
                    .map(|ended| self.reported(ended))
                    .into_iter()
                    .collect()
            }
            _ => Vec::new(),
        });
        outs
    }

    /// The update that says how another call's activity stands.
    fn reported(&self, (call, report): background::Elsewhere) -> Out {
        let update = wire::ToolCallUpdate::new(call, wire::ToolCallUpdateFields::new())
            .meta(Tag::activity(report).meta());
        out::update(self.session(), wire::SessionUpdate::ToolCallUpdate(update))
    }

    fn usage(&mut self, usage: Option<&Value>) -> Vec<Out> {
        let Some(usage) = usage else {
            return Vec::new();
        };
        let count = |path: &str| usage.pointer(path).and_then(Value::as_u64).unwrap_or(0);
        self.tokens = Some(json!({
            "inputTokens": count("/last/inputTokens").saturating_sub(count("/last/cachedInputTokens")),
            "cachedReadTokens": count("/last/cachedInputTokens"),
            "outputTokens": count("/last/outputTokens"),
            "thoughtTokens": count("/last/reasoningOutputTokens"),
            "totalTokens": count("/last/totalTokens"),
        }));
        let Some(size) = usage.get("modelContextWindow").and_then(Value::as_u64) else {
            return Vec::new();
        };
        let used = count("/last/inputTokens") + count("/last/outputTokens");
        vec![out::update(
            self.session(),
            wire::SessionUpdate::UsageUpdate(wire::UsageUpdate::new(used, size)),
        )]
    }

    fn turn_completed(&mut self, turn: Option<&Value>) -> Vec<Out> {
        let mut outs = self.tick();
        let backgrounded = self.background.turn_ended();
        outs.extend(
            backgrounded
                .into_iter()
                .map(|started| self.reported(started)),
        );
        let Some(id) = self.prompt.take() else {
            return outs;
        };
        self.turn = None;
        self.interrupting = false;
        self.streamed.clear();
        self.commands.clear();
        let status = turn
            .and_then(|turn| turn.get("status"))
            .and_then(Value::as_str);
        let error = turn.and_then(|turn| turn.get("error"));
        let result = match status {
            Some("interrupted") => Ok(wire::StopReason::Cancelled),
            Some("failed") if unauthorized(error) => Err(out::sign_in(UNAUTHORIZED)),
            Some("failed") => Err(out::failure(
                error
                    .and_then(|error| error.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("Codex's turn failed."),
            )),
            _ => Ok(wire::StopReason::EndTurn),
        };
        let result = match result {
            Ok(stop) => out::to_value(&wire::PromptResponse::new(stop)).map(|mut response| {
                if status == Some("completed")
                    && let Some(turn_id) =
                        turn.and_then(|turn| turn.get("id")).and_then(Value::as_str)
                    && turn_id.parse::<uuid::Uuid>().is_ok()
                {
                    response["sheprdCodexTurn"] = json!(turn_id);
                }
                if let Some(patch) = self.patch.take() {
                    response["sheprdTurnPatch"] = Value::String(patch);
                }
                if let Some(tokens) = self.tokens.take() {
                    response["usage"] = tokens;
                }
                response
            }),
            Err(error) => Err(error),
        };
        let result = result.map_err(|mut failure| {
            if error.is_some_and(|e| e["codexErrorInfo"] == "usageLimitExceeded") {
                failure.data =
                    Some(json!({"sheprd_codex_limit":true,"reset_ms":self.reset_ms.take()}));
            }
            failure
        });
        outs.push(out::reply(id, result));
        outs
    }
}

fn limit_update(reset_ms: Option<u64>) -> Out {
    Out::Session(Inbound::Notification {
        method: "sheprd/codexLimit".into(),
        params: json!({"reset_ms":reset_ms}),
    })
}

// Only an exhausted window from this turn's app-server account can supply
// the deadline. All exhausted windows must have reset before we can try.
fn quota_reset(limits: &Value) -> Option<u64> {
    if limits
        .get("limitId")
        .and_then(Value::as_str)
        .is_some_and(|id| id != "codex")
    {
        return None;
    }
    let mut latest = None;
    for key in ["primary", "secondary"] {
        let window = &limits[key];
        if window.is_null() {
            continue;
        }
        if window["usedPercent"].as_f64()? >= 100.0 {
            let ms = window["resetsAt"].as_u64()?.checked_mul(1000)?;
            latest = Some(latest.unwrap_or(0u64).max(ms));
        }
    }
    latest
}

/// What the model's server answers a request without a valid login.
const UNAUTHORIZED: &str = "401 Unauthorized";

/// Whether Codex's `error` is the model's server refusing its credentials:
/// none signed in, or a login that expired or was revoked.
fn unauthorized(error: Option<&Value>) -> bool {
    match error.and_then(|error| error.get("codexErrorInfo")) {
        Some(Value::String(kind)) => kind == "unauthorized",
        Some(Value::Object(kinds)) => kinds
            .values()
            .any(|kind| kind.get("httpStatusCode").and_then(Value::as_u64) == Some(401)),
        _ => false,
    }
}

/// One block of an ACP prompt as Codex's input. Resource links must be text:
/// Codex mentions select apps/plugins and do not put file paths in model input.
fn input(block: &wire::ContentBlock) -> Option<Value> {
    let text = |text: String| Some(json!({"type": "text", "text": text, "text_elements": []}));
    match block {
        wire::ContentBlock::Text(content) => text(content.text.clone()),
        wire::ContentBlock::Image(image) => Some(json!({
            "type": "image",
            "url": format!("data:{};base64,{}", image.mime_type, image.data),
        })),
        wire::ContentBlock::Resource(resource) => match &resource.resource {
            wire::EmbeddedResourceResource::TextResourceContents(file) => {
                text(out::embedded_file(&file.uri, &file.text))
            }
            _ => None,
        },
        wire::ContentBlock::ResourceLink(link) => text(format!(
            "Attached file: {}\nLocation: {}\nThe file contents were not embedded. Use available tools to inspect this attachment.",
            json!(link.name),
            json!(out::file_path(&link.uri)),
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
