//! `chat`: the native views of `herdr-acp` chats over their panes.
use super::{Args, ChatRailCommand, CliError, Switch, unknown};
use std::ffi::OsString;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatCommand {
    Inbox {
        pane: Option<String>,
        action: Option<sheprd_chat_protocol::inbox::Action>,
        until_ms: Option<u64>,
    },
    /// The window's chat panes and how each shows.
    Status,
    /// Open a tab running a chat with `agent`, else the caller's own
    /// chat's agent with that chat's settings.
    New {
        agent: Option<sheprd_chat_protocol::Agent>,
        /// The pane whose workspace and folder it starts in, else the caller's.
        pane: Option<String>,
        /// A brief it starts with, as another agent's first prompt.
        brief: Option<BriefSource>,
    },
    NewSpace {
        agent: Option<sheprd_chat_protocol::Agent>,
        label: String,
        brief: Option<BriefSource>,
    },
    /// List the earlier sessions of a project a chat can continue, or
    /// continue one, by its session id, in a new chat tab.
    Resume {
        /// The pane whose folder names the project and whose workspace the
        /// chat opens in, else the caller's.
        pane: Option<String>,
        /// The project's folder, else the pane's, else the caller's own.
        cwd: Option<String>,
        /// The session to continue; none lists them.
        session: Option<String>,
        /// List every project's sessions.
        all: bool,
    },
    /// Move a pane's terminal agent into a chat there.
    Convert {
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// The person's text shortcuts, which every chat's composer offers.
    Shortcuts,
    Commands {
        pane: Option<String>,
    },
    /// The agent's previous prompt suggestions in this chat.
    Suggestions {
        pane: Option<String>,
    },
    /// Star or unstar a pane's agent.
    Favorite {
        switch: Switch,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// Mark a pane's agent unread (`On`) or read (`Off`).
    Unread {
        switch: Switch,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// The pull requests the caller's chat lists in its rail, as the agent
    /// of that chat.
    PullRequests(ChatPrCommand),
    /// Agent-authored panels in the caller's chat right sidebar.
    Rail(ChatRailCommand),
    /// Open voice mode over a pane's chat (`On`), or end it (`Off`).
    Voice {
        switch: Switch,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// Show the chat view over a pane (`On`), or its terminal (`Off`).
    View {
        switch: Switch,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
    /// List a chat's available ACP agents and models, or switch its agent
    /// and/or model.
    Switch {
        agent: Option<sheprd_chat_protocol::Agent>,
        model: Option<String>,
        /// The pane, else the caller's own.
        pane: Option<String>,
    },
}

/// Where `chat new` reads its brief from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BriefSource {
    /// `--prompt TEXT`.
    Text(String),
    /// `--prompt-file PATH`; `-` is standard input.
    File(OsString),
}

/// `--prompt` or `--prompt-file`, at most one of them.
fn brief(args: &mut Args) -> Result<Option<BriefSource>, CliError> {
    let text = args.text_option("--prompt")?;
    let file = args.option("--prompt-file")?;
    match (text, file) {
        (Some(_), Some(_)) => Err(CliError::Conflicting("--prompt", "--prompt-file")),
        (Some(text), None) => Ok(Some(BriefSource::Text(text))),
        (None, Some(file)) => Ok(Some(BriefSource::File(file))),
        (None, None) => Ok(None),
    }
}

/// `chat pr`: read or add to the pull requests the caller's chat lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatPrCommand {
    List,
    /// Add the pull request at `url`, one the chat did not see `gh` change.
    Add {
        url: String,
    },
}

pub(super) fn chat(args: &mut Args) -> Result<ChatCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(ChatCommand::Status);
    };
    let switch = match verb.to_str() {
        Some("status" | "list") => return Ok(ChatCommand::Status),
        Some("inbox") => {
            use sheprd_chat_protocol::inbox::Action;
            let pane = args.text_option("--pane")?;
            let until_ms = args
                .text_option("--until-ms")?
                .map(|v| {
                    v.parse::<u64>()
                        .map_err(|_| CliError::InvalidValue("--until-ms"))
                })
                .transpose()?;
            let action = match args.optional_text()?.as_deref() {
                None => None,
                Some("settle") => Some(Action::Settle),
                Some("snooze") => Some(Action::Snooze),
                Some("wake" | "reopen") => Some(Action::Wake),
                Some("undo") => Some(Action::Undo),
                Some("cancel") => Some(Action::Cancel),
                _ => return Err(CliError::InvalidValue("chat inbox")),
            };
            if (action == Some(Action::Snooze)) != until_ms.is_some() {
                return Err(CliError::InvalidValue("--until-ms"));
            }
            return Ok(ChatCommand::Inbox {
                pane,
                action,
                until_ms,
            });
        }
        Some("shortcuts") => return Ok(ChatCommand::Shortcuts),
        Some("commands") => {
            return Ok(ChatCommand::Commands {
                pane: args.text_option("--pane")?,
            });
        }
        Some("suggestions") => {
            return Ok(ChatCommand::Suggestions {
                pane: args.text_option("--pane")?,
            });
        }
        Some("pr") => return pull_requests(args).map(ChatCommand::PullRequests),
        Some("rail") => return super::rail::rail(args).map(ChatCommand::Rail),
        Some("new") => {
            let pane = args.text_option("--pane")?;
            let space = args.text_option("--new-space")?;
            let brief = brief(args)?;
            let agent = args
                .optional_text()?
                .map(|agent| agent.parse())
                .transpose()
                .map_err(|_| CliError::InvalidValue("AGENT"))?;
            if let Some(label) = space {
                if pane.is_some() {
                    return Err(CliError::Conflicting("--pane", "--new-space"));
                }
                return Ok(ChatCommand::NewSpace {
                    agent,
                    label,
                    brief,
                });
            }
            return Ok(ChatCommand::New { agent, pane, brief });
        }
        Some("resume") => {
            let pane = args.text_option("--pane")?;
            let cwd = args.text_option("--cwd")?;
            let all = args.flag("--all");
            let session = args.optional_text()?;
            if all && (cwd.is_some() || session.is_some()) {
                return Err(CliError::Conflicting(
                    "--all",
                    if cwd.is_some() { "--cwd" } else { "SESSION" },
                ));
            }
            return Ok(ChatCommand::Resume {
                pane,
                cwd,
                session,
                all,
            });
        }
        Some("favorite") => {
            let (switch, pane) = pane_switch(args, "chat favorite")?;
            return Ok(ChatCommand::Favorite { switch, pane });
        }
        Some("unread") => {
            let (switch, pane) = pane_switch(args, "chat unread")?;
            return Ok(ChatCommand::Unread { switch, pane });
        }
        Some("voice") => {
            let (switch, pane) = pane_switch(args, "chat voice")?;
            return Ok(ChatCommand::Voice { switch, pane });
        }
        Some("convert") => {
            return Ok(ChatCommand::Convert {
                pane: args.text_option("--pane")?,
            });
        }
        Some("switch") => {
            let pane = args.text_option("--pane")?;
            let model = args.text_option("--model")?;
            if let Some(model) = &model
                && !crate::control::protocol::chat::valid_model(model)
            {
                return Err(CliError::InvalidValue("MODEL"));
            }
            let agent = args
                .optional_text()?
                .map(|agent| agent.to_ascii_lowercase().parse())
                .transpose()
                .map_err(|_| CliError::InvalidValue("AGENT"))?;
            return Ok(ChatCommand::Switch { agent, model, pane });
        }
        Some("show") => Switch::On,
        Some("hide") => Switch::Off,
        Some("toggle") => Switch::Toggle,
        _ => return Err(unknown("chat", verb)),
    };
    Ok(ChatCommand::View {
        switch,
        pane: args.text_option("--pane")?,
    })
}

/// `[on|off|toggle] [--pane ID]`, in either order, toggling unless told.
fn pane_switch(
    args: &mut Args,
    command: &'static str,
) -> Result<(Switch, Option<String>), CliError> {
    // The pane first, as it may come before the switch.
    let pane = args.text_option("--pane")?;
    let switch = match args.verb() {
        None => Switch::Toggle,
        Some(word) => match word.to_str() {
            Some("on") => Switch::On,
            Some("off") => Switch::Off,
            Some("toggle") => Switch::Toggle,
            _ => return Err(unknown(command, word)),
        },
    };
    Ok((switch, pane))
}

fn pull_requests(args: &mut Args) -> Result<ChatPrCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(ChatPrCommand::List);
    };
    match verb.to_str() {
        Some("list") => Ok(ChatPrCommand::List),
        Some("add") => {
            let url = args.required_text("a pull request URL")?;
            // Refused here, before anything reaches the chat.
            sheprd_chat_protocol::PullRequest::parse(url.trim())
                .ok_or(CliError::InvalidValue("URL"))?;
            Ok(ChatPrCommand::Add { url })
        }
        _ => Err(unknown("chat pr", verb)),
    }
}
