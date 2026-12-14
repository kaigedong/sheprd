//! The pull requests the agent worked on or only read: found in its
//! finished tool calls, or added by `sheprd chat pr add`, and kept in the
//! transcript every client shows. A delegated chat also adds those it opens
//! or pushes to to the chat that started it ([`Parent`]).

mod parent;

pub(super) use parent::Parent;

use std::{collections::VecDeque, path::PathBuf};

use acp::v1 as wire;
use serde_json::Value;
use sheprd_chat_protocol::{
    Change, EntryKind, MAX_PULL_REQUESTS, PullRequest, PullRequestAction, RailAction,
    RailComponent, RailPanel, Rejection,
};

use super::{Session, Update};

/// Calls whose command is kept; the oldest goes first.
const MAX_COMMANDS: usize = 64;
/// The bytes of one command kept.
const MAX_COMMAND: usize = 16 * 1024;
/// Pull requests the list may hold when one only read is added, so reading
/// many never takes the place of one the agent works on later.
const MAX_WITH_VIEWED: usize = MAX_PULL_REQUESTS / 2;

/// What a call runs, from its input.
#[derive(Debug)]
struct Kept {
    call: String,
    command: String,
    /// The folder the call names to run it in, as it was given.
    folder: Option<PathBuf>,
}

/// The whole command of each recent shell call, from the
/// `command` of its input: its title shows only the first line.
#[derive(Debug, Default)]
pub(super) struct Commands(VecDeque<Kept>);

impl Commands {
    /// Keeps the command a tool call or its update carries in its input.
    pub(super) fn keep(&mut self, update: &wire::SessionUpdate) {
        let (id, input) = match update {
            wire::SessionUpdate::ToolCall(call) => (&call.tool_call_id, call.raw_input.as_ref()),
            wire::SessionUpdate::ToolCallUpdate(update) => {
                (&update.tool_call_id, update.fields.raw_input.as_ref())
            }
            _ => return,
        };
        let Some((input, command)) = input.and_then(|input| Some((input, command_of(input)?)))
        else {
            return;
        };
        let id = id.0.to_string();
        self.0.retain(|kept| kept.call != id);
        if self.0.len() == MAX_COMMANDS {
            self.0.pop_front();
        }
        self.0.push_back(Kept {
            call: id,
            command,
            folder: folder_of(input),
        });
    }

    fn get(&self, call_id: &str) -> Option<&Kept> {
        self.0.iter().find(|kept| kept.call == call_id)
    }
}

/// The pull requests the running turn's tool calls created or pushed to,
/// each listed once per call even when the transcript knows it already, so
/// whoever watches the stream (the phone's "finished" push) learns which
/// one the turn touched last: a later call touching the same pull request
/// lists it again, a repeated update of the same call does not. Emptied
/// when the person speaks; the oldest make room.
#[derive(Debug, Default)]
pub(super) struct TurnPulls(VecDeque<(String, PullRequest)>);

impl TurnPulls {
    /// Whether call `call` created or pushed to `pull` and has not listed
    /// it yet; if so, it is now listed.
    fn take(&mut self, call: &str, pull: &PullRequest) -> bool {
        let touched = pull.actions.iter().any(|action| {
            matches!(
                action,
                PullRequestAction::Created | PullRequestAction::Pushed
            )
        });
        if !touched
            || self
                .0
                .iter()
                .any(|(known_call, known)| known_call == call && known.is(pull))
        {
            return false;
        }
        if self.0.len() == MAX_COMMANDS {
            self.0.pop_front();
        }
        self.0.push_back((call.to_owned(), pull.clone()));
        true
    }
}

/// The command an input names: a string, or the words of an argument list
/// such as Codex's `["bash", "-lc", "…"]`, bounded.
fn command_of(input: &Value) -> Option<String> {
    let mut command = match input
        .get("command")
        .or_else(|| input.get("CommandLine"))
        .or_else(|| input.get("cmd"))?
    {
        Value::String(command) => command.clone(),
        Value::Array(words) => words
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        _ => return None,
    };
    if command.len() > MAX_COMMAND {
        let mut end = MAX_COMMAND;
        while !command.is_char_boundary(end) {
            end -= 1;
        }
        command.truncate(end);
    }
    Some(command)
}

/// The folder an input names: OpenCode's `workdir`, Codex's `cwd`, or
/// Antigravity's `Cwd`.
fn folder_of(input: &Value) -> Option<PathBuf> {
    ["workdir", "cwd", "Cwd"]
        .iter()
        .find_map(|key| input.get(key)?.as_str())
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
}

impl<R: FnMut(Update)> Session<R> {
    /// Adds the pull request `url` names, as the agent asked. One the chat
    /// only saw it read is one it changed another way.
    pub(super) fn add_pull_request(&mut self, url: &str) -> Result<(), Rejection> {
        let mut pull = PullRequest::parse(url.trim()).ok_or(Rejection::InvalidPullRequest)?;
        if let Some(known) = self.transcript.pull_request(&pull) {
            if known.only_viewed() {
                pull.record(&[PullRequestAction::Edited]);
                self.emit(Change::PullRequest { pull_request: pull });
            }
            return Ok(());
        }
        if self.transcript.pull_requests.len() >= MAX_PULL_REQUESTS {
            return Err(Rejection::TooManyPullRequests);
        }
        self.emit(Change::PullRequest { pull_request: pull });
        Ok(())
    }

    /// Phone clients open the native PR view from the transcript's list.
    /// Offering a merge there does not mean the agent edited or merged it.
    pub(super) fn list_merge_targets(&mut self, panel: &RailPanel) -> Result<(), Rejection> {
        let mut targets = Vec::new();
        for component in &panel.body {
            let RailComponent::Actions { buttons } = component else {
                continue;
            };
            for button in buttons {
                if let RailAction::MergePullRequest { url } = &button.action
                    && let Some(pull) = PullRequest::parse(url)
                    && self.transcript.pull_request(&pull).is_none()
                    && !targets.iter().any(|known| pull.is(known))
                {
                    targets.push(pull);
                }
            }
        }
        if self.transcript.pull_requests.len() + targets.len() > MAX_PULL_REQUESTS {
            return Err(Rejection::TooManyPullRequests);
        }
        for pull_request in targets {
            self.emit(Change::PullRequest { pull_request });
        }
        Ok(())
    }

    /// Records the pull requests a tool call `change` finished worked on,
    /// unless the transcript already has each with all it did and this
    /// turn already listed it ([`TurnPulls`]). A full list takes no more.
    /// One only read is listed when the chat does not have it at all.
    pub(super) fn find_pull_requests(&mut self, change: &Change) {
        let (Change::Push { entry } | Change::Replace { entry }) = change else {
            return;
        };
        if matches!(entry.kind, EntryKind::User { .. }) {
            self.turn_pulls.0.clear();
            self.repositories.clear();
            return;
        }
        let EntryKind::Tool(tool) = &entry.kind else {
            return;
        };
        // A call's command stays kept after it ends, as a later update of
        // the same call reads it again; the oldest make room.
        let kept = self.commands.get(&tool.call_id);
        let folder = kept
            .and_then(|kept| kept.folder.as_ref())
            .map_or_else(|| self.config.cwd.clone(), |own| self.config.cwd.join(own));
        let repositories = &mut self.repositories;
        let found = crate::pull_requests::found(
            tool,
            kept.map(|kept| kept.command.as_str()),
            &mut |within| repositories.of(&folder.join(within)),
        );
        for pull in found {
            if pull.only_viewed()
                && (self.transcript.pull_request(&pull).is_some()
                    || self.transcript.pull_requests.len() >= MAX_WITH_VIEWED)
            {
                continue;
            }
            let known = self.transcript.pull_request(&pull);
            let new = known.is_none_or(|known| {
                pull.actions
                    .iter()
                    .any(|action| !known.actions.contains(action))
            });
            let room = known.is_some() || self.transcript.pull_requests.len() < MAX_PULL_REQUESTS;
            let turn = room && self.turn_pulls.take(&tool.call_id, &pull);
            if let Some(parent) = self.briefs.parent.as_mut() {
                parent.forward(&pull);
            }
            if (new || turn) && room {
                self.emit(Change::PullRequest { pull_request: pull });
            }
        }
    }
}
