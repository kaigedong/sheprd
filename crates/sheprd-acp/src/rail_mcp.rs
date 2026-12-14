//! `sheprd-acp rail-mcp --endpoint ID`: stdio MCP server a chat gives its
//! agent to add, update, list, and remove structured panels in that chat's
//! right sidebar. Talks directly to the chat's attach endpoint and nothing
//! else; ends when its client closes stdin.

use std::{
    ffi::OsString,
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use sheprd_chat_protocol::{
    ClientKind, ClientMessage, Command, CommandId, EndpointId, MAX_RAIL_PANELS,
    MAX_WORKTREE_RAIL_PANELS, REVISION, RailPanel, RailScope, RailSource, ServerMessage, VERSION,
    WorktreeRailPanel, endpoint_address, read_frame, write_frame,
};
use sheprd_client::private_endpoint::Connection;
use sheprd_mcp::{Annotations, Call, Handler, ServerInfo, Tool, ToolResult, UnknownTool};

mod merge;
mod schema;
mod show;
#[cfg(test)]
mod tests;

/// The name agents know the server by.
pub(crate) const NAME: &str = "sheprd-rail";
/// The subcommand that serves it.
pub(crate) const COMMAND: &str = "rail-mcp";

const UPSERT: &str = "rail_upsert";
const REMOVE: &str = "rail_remove";
const LIST: &str = "rail_list";

const WAIT: Duration = Duration::from_secs(5);
const MAX_MESSAGES: usize = 4096;

/// Arguments that start the server for chat endpoint `id`.
pub(crate) fn args(id: &EndpointId) -> Vec<String> {
    vec![COMMAND.to_owned(), "--endpoint".to_owned(), id.to_string()]
}

/// Serves right-sidebar panel tools for chat endpoint `id` on stdio.
pub(crate) fn run(id: EndpointId) -> anyhow::Result<()> {
    let address = endpoint_address(&id).ok_or_else(|| anyhow::anyhow!("no chat endpoint dir"))?;
    let handler = RailHandler { address };
    let info = ServerInfo {
        name: NAME.to_owned(),
        title: Some("Sheprd chat views and right sidebar".to_owned()),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    };
    sheprd_mcp::serve(info, BufReader::new(io::stdin()), io::stdout(), handler)?;
    Ok(())
}

pub(crate) struct RailHandler {
    pub(crate) address: PathBuf,
}

impl Handler for RailHandler {
    fn instructions(&mut self) -> Option<String> {
        Some(
            "Use `show` to show the person an interactive view in the chat itself: a table to \
             pick from, a chart, a comparison, a diagram, or a form, drawn natively. For a requested GitHub PR merge, use \
             `request_pull_request_merge` for confirmation in Sheprd. The other \
             tools manage structured panels in the chat right sidebar, which the user \
             may call the context pane or right pane (beside Pull requests, TODO, Shells, and \
             Changed files). Use `rail_upsert` with a stable `id` to create or update a live \
             progress tracker, interactive checklist, metric grid, findings list, key-value \
             metadata, score bar, table, or log tail in place without spamming the transcript. \
             Pass `\"scope\": \"worktree\"` to share panels (such as security findings or review \
             checklists) across every chat tab in the same worktree; omit `scope` (or pass \
             `\"tab\"`) for this chat tab only. Use `rail_remove` when finished. \
             To show tests live while they run, which a tool call between commands \
             cannot, run them with `sheprd chat rail run --name NAME -- COMMAND` instead."
                .to_owned(),
        )
    }

    fn tools(&mut self) -> Vec<Tool> {
        let write = Some(Annotations {
            read_only_hint: false,
            destructive_hint: false,
            idempotent_hint: true,
            open_world_hint: false,
        });
        let read_only = Some(Annotations {
            read_only_hint: true,
            destructive_hint: false,
            idempotent_hint: true,
            open_world_hint: false,
        });
        vec![
            show::tool(),
            merge::tool(),
            Tool {
                name: UPSERT.to_owned(),
                title: Some("Add or update a right-sidebar panel".to_owned()),
                description: format!(
                    "Create or replace a panel in the right sidebar by stable `id` \
                     (up to {MAX_RAIL_PANELS} tab panels and {MAX_WORKTREE_RAIL_PANELS} worktree \
                     panels). Pass `\"scope\": \"worktree\"` to share the panel across every chat \
                     tab in this worktree (ideal for findings or status from a background agent); \
                     default `\"tab\"` updates only this chat. Each item in `body` is tagged with \
                     `type` (see `$defs.component` in the input schema). Example: \
                     `{{\"scope\":\"worktree\",\"id\":\"security\",\"title\":\"Security Findings\",\"body\":[\
                     {{\"type\":\"list\",\"items\":[{{\"title\":\"SQL injection in auth.rs:42\",\"dot\":\"danger\",\"action\":{{\"kind\":\"draft\",\"prompt\":\"Fix SQL injection in auth.rs:42\"}}}}]}}]}}`. \
                     A button's `send` action shows its whole prompt and sends it to you once \
                     the user confirms; `merge_pull_request` merges a pull request after the \
                     user confirms and the app re-reads it as ready. Give a \
                     button `when` conditions (`pr_ready`, `pr_conflicts`, `checks_failed`, \
                     `greptile_below`) and the app shows it only while one holds, so a Merge \
                     button can wait for green checks and a Fix button for a conflict."
                ),
                input_schema: schema::upsert_input_schema(),
                annotations: write,
            },
            Tool {
                name: REMOVE.to_owned(),
                title: Some("Remove a right-sidebar panel".to_owned()),
                description:
                    "Remove a previously added panel from the right sidebar by `id`. Pass \
                     `\"scope\": \"worktree\"` to remove a worktree-shared panel."
                        .to_owned(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "minLength": 1, "maxLength": 64 },
                        "scope": { "type": "string", "enum": ["tab", "worktree"], "default": "tab" }
                    },
                    "required": ["id"]
                }),
                annotations: write,
            },
            Tool {
                name: LIST.to_owned(),
                title: Some("List right-sidebar panels".to_owned()),
                description: "List the panels currently shown in the right sidebar. Pass \
                              `\"scope\": \"tab\"`, `\"worktree\"`, or `\"all\"` (default)."
                    .to_owned(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "scope": { "type": "string", "enum": ["all", "tab", "worktree"], "default": "all" }
                    }
                }),
                annotations: read_only,
            },
        ]
    }

    fn call(&mut self, call: Call) -> Result<ToolResult, UnknownTool> {
        match call.name.as_str() {
            merge::NAME => Ok(self.request_merge(&call.arguments)),
            show::NAME => Ok(self.show(&call.arguments)),
            UPSERT => Ok(self.upsert(&call.arguments)),
            REMOVE => Ok(self.remove(&call.arguments)),
            LIST => Ok(self.list(&call.arguments)),
            _ => Err(UnknownTool),
        }
    }
}

fn parse_scope(args: &serde_json::Map<String, Value>) -> Result<RailScope, &'static str> {
    match args.get("scope") {
        None => Ok(RailScope::Tab),
        Some(value) => match value.as_str() {
            Some("tab") => Ok(RailScope::Tab),
            Some("worktree") => Ok(RailScope::Worktree),
            _ => Err("Invalid `scope`: expected `tab` or `worktree`."),
        },
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

impl RailHandler {
    fn upsert(&self, args: &serde_json::Map<String, Value>) -> ToolResult {
        let scope = match parse_scope(args) {
            Ok(scope) => scope,
            Err(error) => return ToolResult::error(error),
        };
        let mut panel_args = args.clone();
        panel_args.remove("scope");
        let panel: RailPanel = match serde_json::from_value(Value::Object(panel_args)) {
            Ok(panel) => panel,
            Err(error) => return ToolResult::error(format!("Invalid rail panel JSON: {error}")),
        };
        if let Err(error) = panel.validate() {
            return ToolResult::error(format!("Invalid rail panel: {error}"));
        }
        let id = panel.id.clone();
        let title = panel.title.clone();
        let command = match scope {
            RailScope::Tab => Command::UpsertRailPanel {
                panel: Box::new(panel),
            },
            RailScope::Worktree => Command::UpsertWorktreeRailPanel {
                panel: Box::new(WorktreeRailPanel {
                    panel,
                    source: RailSource::Agent,
                    owner: None,
                    run_id: None,
                    updated_at: Some(unix_now()),
                }),
            },
        };
        match send_command(&self.address, command) {
            Ok(()) => match scope {
                RailScope::Tab => {
                    ToolResult::text(format!("Updated right-sidebar panel `{id}` ({title})."))
                }
                RailScope::Worktree => ToolResult::text(format!(
                    "Updated worktree right-sidebar panel `{id}` ({title})."
                )),
            },
            Err(error) => ToolResult::error(error),
        }
    }

    fn remove(&self, args: &serde_json::Map<String, Value>) -> ToolResult {
        let scope = match parse_scope(args) {
            Ok(scope) => scope,
            Err(error) => return ToolResult::error(error),
        };
        let Some(id) = args
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| sheprd_chat_protocol::rail::valid_id(id))
        else {
            return ToolResult::error("Give a valid panel `id`.");
        };
        let command = match scope {
            RailScope::Tab => Command::RemoveRailPanel { id: id.to_owned() },
            RailScope::Worktree => Command::RemoveWorktreeRailPanel { id: id.to_owned() },
        };
        match send_command(&self.address, command) {
            Ok(()) => match scope {
                RailScope::Tab => ToolResult::text(format!("Removed right-sidebar panel `{id}`.")),
                RailScope::Worktree => {
                    ToolResult::text(format!("Removed worktree right-sidebar panel `{id}`."))
                }
            },
            Err(error) => ToolResult::error(error),
        }
    }

    fn list(&self, args: &serde_json::Map<String, Value>) -> ToolResult {
        let filter = match args.get("scope") {
            None => "all",
            Some(value) => match value.as_str() {
                Some(scope @ ("all" | "tab" | "worktree")) => scope,
                _ => {
                    return ToolResult::error(
                        "Invalid `scope`: expected `all`, `tab`, or `worktree`.",
                    );
                }
            },
        };
        match fetch_panels(&self.address) {
            Ok((tab, worktree)) => {
                let value = match filter {
                    "tab" => json!(tab),
                    "worktree" => json!(worktree),
                    _ => json!({ "tab": tab, "worktree": worktree }),
                };
                match serde_json::to_string_pretty(&value) {
                    Ok(text) => ToolResult::text(text),
                    Err(error) => ToolResult::error(format!("Could not format panels: {error}")),
                }
            }
            Err(error) => ToolResult::error(error),
        }
    }
}

fn connect(address: &Path) -> Result<(impl Read, impl Write), String> {
    let connection = Connection::connect(address, WAIT)
        .map_err(|error| format!("Cannot reach chat: {error}"))?;
    let (mut reader, writer, _closer) = connection
        .split()
        .map_err(|error| format!("Cannot split chat connection: {error}"))?;
    reader
        .set_timeout(Some(WAIT))
        .map_err(|error| format!("Cannot set timeout: {error}"))?;
    let mut writer = BufWriter::new(writer);
    let hello = ClientMessage::Hello {
        auth: false,
        viewed: false,
        client: ClientKind::Cli,
        drafts: false,
        initial_tail: 0,
        lazy_media: false,
        revision: REVISION,
        since: None,
        version: VERSION,
    };
    write_frame(&mut writer, &hello).map_err(|error| format!("Handshake failed: {error}"))?;
    writer
        .flush()
        .map_err(|error| format!("Handshake flush failed: {error}"))?;
    Ok((BufReader::new(reader), writer))
}

fn next_message(reader: &mut impl Read, deadline: Instant) -> Result<ServerMessage, String> {
    if Instant::now() >= deadline {
        return Err("Timed out waiting for chat response.".to_owned());
    }
    match read_frame(reader) {
        Ok(Some(message)) => Ok(message),
        Ok(None) => Err("Chat closed the connection.".to_owned()),
        Err(error) => Err(format!("Chat protocol error: {error}")),
    }
}

fn send_command(address: &Path, command: Command) -> Result<(), String> {
    let (mut reader, mut writer) = connect(address)?;
    let id = CommandId::random();
    write_frame(&mut writer, &ClientMessage::Command { command, id })
        .map_err(|error| format!("Could not send command: {error}"))?;
    writer
        .flush()
        .map_err(|error| format!("Could not flush command: {error}"))?;
    let deadline = Instant::now() + WAIT;
    for _ in 0..MAX_MESSAGES {
        match next_message(&mut reader, deadline)? {
            ServerMessage::Ack {
                id: acked,
                rejected,
            } if acked == id => {
                return match rejected {
                    Some(reason) => Err(reason.to_string()),
                    None => Ok(()),
                };
            }
            ServerMessage::Bye { .. } => return Err("Chat refused the connection.".to_owned()),
            _ => {}
        }
    }
    Err("Timed out waiting for acknowledgement.".to_owned())
}

fn fetch_panels(address: &Path) -> Result<(Vec<RailPanel>, Vec<WorktreeRailPanel>), String> {
    let (mut reader, _writer) = connect(address)?;
    let deadline = Instant::now() + WAIT;
    for _ in 0..MAX_MESSAGES {
        match next_message(&mut reader, deadline)? {
            ServerMessage::Snapshot { transcript, .. } => {
                return Ok((transcript.rail_panels, transcript.worktree_rail_panels));
            }
            ServerMessage::Bye { .. } => return Err("Chat refused the connection.".to_owned()),
            _ => {}
        }
    }
    Err("Timed out waiting for snapshot.".to_owned())
}

/// `rail-mcp`'s arguments: `--endpoint ID`.
pub(crate) fn parse(
    mut args: impl Iterator<Item = OsString>,
) -> Result<EndpointId, crate::cli::Error> {
    let mut endpoint = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--endpoint") => {
                let id = args
                    .next()
                    .ok_or(crate::cli::Error::MissingValue("--endpoint"))?;
                let id = id
                    .into_string()
                    .map_err(|_| crate::cli::Error::NotUtf8("--endpoint"))?;
                endpoint = Some(
                    id.parse()
                        .map_err(|_| crate::cli::Error::InvalidEndpoint(id))?,
                );
            }
            _ => return Err(crate::cli::Error::UnknownOption(arg)),
        }
    }
    endpoint.ok_or(crate::cli::Error::MissingValue("--endpoint"))
}
