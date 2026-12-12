//! `app`, `window`, and `ui`.
use super::{Args, CliError, FontSize, Size, Switch, switch, unknown};
use sheprd_control_protocol::protocol::app::TraceFilter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppCommand {
    Focus,
    Hide,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowCommand {
    List,
    Alerts,
    New {
        session: Option<String>,
    },
    Focus {
        id: u64,
    },
    Fullscreen(Switch),
    /// Report the size, or set it.
    Size(Option<Size>),
    Detach,
    Reconnect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiCommand {
    Settings(Option<String>),
    Guide {
        text: Option<String>,
        highlight: Option<String>,
    },
    Traces,
    TracesFilter(TraceFilter),
    Sidebar(Switch),
    StatusBar(Switch),
    MenuBar(Switch),
    FontSize(FontSize),
    /// The activity bar section to show.
    Panel(crate::sidebar::ActivityPanel),
    /// Lists the agents panel's coordinator groups.
    AgentGroups,
    /// The coordinator group to show; none is every group.
    AgentGroup(Option<String>),
    /// The welcome tour, at its first chapter or the one named.
    Tour(Option<crate::tour::Chapter>),
}

pub(super) fn app(args: &mut Args) -> Result<AppCommand, CliError> {
    let verb = args.verb().ok_or(CliError::MissingArgument {
        command: "app",
        what: "focus|hide|quit",
    })?;
    Ok(match verb.to_str() {
        Some("focus") => AppCommand::Focus,
        Some("hide") => AppCommand::Hide,
        Some("quit") => AppCommand::Quit,
        _ => return Err(unknown("app", verb)),
    })
}

pub(super) fn window(args: &mut Args) -> Result<WindowCommand, CliError> {
    let Some(verb) = args.verb() else {
        return Ok(WindowCommand::List);
    };
    Ok(match verb.to_str() {
        Some("list") => WindowCommand::List,
        Some("alerts") => WindowCommand::Alerts,
        Some("new") => WindowCommand::New {
            session: args.text_option("--session")?,
        },
        Some("focus") => WindowCommand::Focus {
            id: args
                .required_text("ID")?
                .parse()
                .map_err(|_| CliError::InvalidValue("ID"))?,
        },
        Some("fullscreen") => WindowCommand::Fullscreen(switch(args.positional())?),
        Some("size") => WindowCommand::Size(args.positional().map(size).transpose()?),
        Some("detach") => WindowCommand::Detach,
        Some("reconnect") => WindowCommand::Reconnect,
        _ => return Err(unknown("window", verb)),
    })
}

/// `WIDTHxHEIGHT` in points, each within what a screen can hold.
fn size(text: std::ffi::OsString) -> Result<Size, CliError> {
    text.to_str()
        .and_then(|text| text.split_once(['x', 'X']))
        .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
        .filter(|(width, height)| (200..=16_384).contains(width) && (150..=16_384).contains(height))
        .map(|(width, height)| Size { width, height })
        .ok_or(CliError::InvalidValue("WIDTHxHEIGHT"))
}

/// The panel names `ui panel` takes, as its errors and help name them.
const PANELS: &str = "workspaces|overview|pull-requests|issues|tasks|security|automations|bots|ports|usage|traces|memory|library";

/// The chapter names `ui tour` takes, as its errors and help name them.
const CHAPTERS: &str =
    "welcome|workspaces|chats|worktrees|pull-requests|machines|phone|make-it-yours";

pub(super) fn ui(args: &mut Args) -> Result<UiCommand, CliError> {
    let verb = args.verb().ok_or(CliError::MissingArgument {
        command: "ui",
        what: "sidebar|statusbar|menubar|font-size|panel|agent-group|traces|tour",
    })?;
    Ok(match verb.to_str() {
        Some("settings") => UiCommand::Settings(args.optional_text()?),
        Some("highlight") => UiCommand::Guide {
            text: None,
            highlight: Some(args.required_text("ROW_ID")?),
        },
        Some("guide") if args.flag("--clear") => UiCommand::Guide {
            text: None,
            highlight: None,
        },
        Some("guide") => {
            let highlight = args.text_option("--highlight")?;
            let text = args.words()?.ok_or(CliError::MissingArgument {
                command: "ui guide",
                what: "TEXT",
            })?;
            if !sheprd_remote_control::control::phone::valid_text(&text) {
                return Err(CliError::InvalidValue(
                    "TEXT: at most 500 characters, not blank",
                ));
            }
            UiCommand::Guide {
                text: Some(text),
                highlight,
            }
        }
        Some("traces") => {
            let host = args.text_option("--host")?;
            let tag = args.text_option("--tag")?;
            let all = args.flag("--all");
            if (host.is_some() && (tag.is_some() || all)) || (tag.is_some() && all) {
                return Err(CliError::InvalidValue("one of --host, --tag, or --all"));
            }
            match (host, tag, all) {
                (Some(id), _, _) if !id.is_empty() && id.len() <= 512 => {
                    UiCommand::TracesFilter(TraceFilter::Host { id })
                }
                (None, Some(tag), _)
                    if sheprd_client::device_tags::normalized(&tag).as_deref()
                        == Some(tag.as_str()) =>
                {
                    UiCommand::TracesFilter(TraceFilter::Tag { tag })
                }
                (None, None, true) => UiCommand::TracesFilter(TraceFilter::All),
                (None, None, false) => UiCommand::Traces,
                _ => return Err(CliError::InvalidValue("trace host ID or device tag")),
            }
        }
        Some("sidebar") => UiCommand::Sidebar(switch(args.positional())?),
        Some("statusbar" | "status-bar") => UiCommand::StatusBar(switch(args.positional())?),
        Some("menubar" | "menu-bar") => UiCommand::MenuBar(switch(args.positional())?),
        Some("panel") => {
            let name = args.required_text(PANELS)?;
            UiCommand::Panel(
                crate::sidebar::ActivityPanel::parse(&name)
                    .ok_or(CliError::InvalidValue(PANELS))?,
            )
        }
        Some("tour") => UiCommand::Tour(
            args.optional_text()?
                .map(|name| {
                    crate::tour::Chapter::parse(&name).ok_or(CliError::InvalidValue(CHAPTERS))
                })
                .transpose()?,
        ),
        Some("agent-group") => match args.optional_text()? {
            None => UiCommand::AgentGroups,
            Some(name) if name == "all" => UiCommand::AgentGroup(None),
            Some(name) => UiCommand::AgentGroup(Some(name)),
        },
        Some("font-size") => {
            let value = args.required_text("+|-|reset|POINTS")?;
            UiCommand::FontSize(match value.as_str() {
                "+" | "larger" => FontSize::Larger,
                "-" | "smaller" => FontSize::Smaller,
                "reset" => FontSize::Reset,
                points => FontSize::Points {
                    points: points
                        .parse()
                        .ok()
                        .filter(|points| (8..=48).contains(points))
                        .ok_or(CliError::InvalidValue("POINTS (8-48)"))?,
                },
            })
        }
        _ => return Err(unknown("ui", verb)),
    })
}
