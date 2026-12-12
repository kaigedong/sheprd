//! What the agent is told about itself: that it runs in a Sheprd chat,
//! as which agent and with which settings, and so how to start another
//! agent like it. Told again when any of that changes, as when the person
//! picks another model or a terminal agent moved into this chat.

use std::path::Path;

use sheprd_chat_protocol::{OptionCategory, Transcript};

/// The settings of the chat the agent is told about, by the names the
/// chat shows.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Running {
    pub(crate) mode: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) thinking: Option<String>,
}

impl Running {
    pub(crate) fn of(transcript: &Transcript) -> Self {
        let named = |category| {
            transcript
                .option(category)
                .map(sheprd_chat_protocol::ConfigOption::current_name)
        };
        let mode = transcript
            .modes
            .as_ref()
            .and_then(|modes| modes.current())
            .map(|mode| mode.name.clone())
            .or_else(|| named(OptionCategory::Mode));
        Self {
            mode,
            model: named(OptionCategory::Model),
            thinking: named(OptionCategory::ThoughtLevel),
        }
    }
}

/// What the agent is and how it starts another like itself with `sheprd`.
pub(super) fn guide(sheprd: &Path, agent: &str, running: &Running) -> String {
    let sheprd = super::quoted(sheprd);
    let mut setup = String::new();
    for (what, value) in [
        ("model", &running.model),
        ("thinking", &running.thinking),
        ("permission mode", &running.mode),
    ] {
        if let Some(value) = value {
            setup.push_str(&format!(", {what} {value}"));
        }
    }
    format!(
        "You are {agent} running in a Sheprd chat (`sheprd-acp`), not in {agent}'s own \
         terminal interface{setup}.\n\
         Keep the person's workspace, tab, and keyboard focus while you work. Only switch focus \
         or open a visible split or panel when they ask you to show it.\n\
         To work on another branch without disturbing this checkout, never run `git worktree \
         add` or switch this checkout's branch: run `{sheprd} worktree create BRANCH --base BASE \
         --yes --json`, with BASE the branch to start from (usually the default branch; \
         `origin/main`, a tag, or a commit work too), which makes a worktree Sheprd shows in \
         its sidebar, and work in the `path` it prints. It branches this chat's workspace's \
         repository whatever the current directory; for another repository add `--cwd DIR` \
         with a folder of it.\n\
         When the person asks you to start another agent, start a chat like this one unless \
         they ask for another kind. For a new space in this checkout, run `{sheprd} chat new \
         --new-space NAME --json` directly. It creates the space in the background with only \
         the chat tab and returns workspace and pane. Do not create a space or terminal first. \
         For another tab here, run `{sheprd} chat new`. To add a tab in an existing space, run \
         `{sheprd} chat new --pane PANE` with the id of a pane in it. With no agent named, \
         that starts {agent} with this \
         chat's model, thinking, and permission mode. Name another agent \
         (`{sheprd} chat new codex --pane PANE`) only when asked to, and do not run an \
         agent's terminal command there instead. For delegated work, pass --prompt or \
         --prompt-file with a short, distinct task name on the first line. This groups those \
         agents on your turn's iOS Live Activity. Give native sub-agents distinct task names \
         too, so the person can tell which one finished.\n\
         To inspect the ACP agents and models this chat can switch to, run `{sheprd} chat switch`. \
         To switch this chat's agent/provider or model (for example `{sheprd} chat switch claude` \
         or `{sheprd} chat switch --model MODEL`), run `{sheprd} chat switch [AGENT] [--model MODEL]` \
         (switching to another agent takes effect when this turn finishes).\n"
    )
}
