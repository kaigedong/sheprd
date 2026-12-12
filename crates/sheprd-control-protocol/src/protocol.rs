//! The control socket's messages: one JSON request line, one JSON response
//! line, then the connection closes. Browser requests keep their original
//! flat form; every other family sends `{"method", "caller", "op"}` with a
//! family-specific `op`, and is answered with a family-specific `reply`.
pub mod app;
pub mod chat;
pub mod cloud;
pub mod demo;
pub mod display;
pub mod events;
pub mod fleet;
pub mod hosts;
pub mod lend;
pub mod locks;
pub mod modal;
pub mod mods;
pub mod phone;
pub mod remote;
pub mod settings;
pub mod share;
pub mod suggest;
pub mod tabs;
pub mod work;

use serde::{Deserialize, Serialize};

/// Where `browser open` puts a new page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    /// A tab of the group in use, which takes the window's view.
    #[default]
    Tab,
    /// A group beside the caller's terminal, so both stay in view.
    Beside,
}

/// Raised whenever a request or reply changes shape, so `status` can tell
/// an outdated app from a refused request. 3: `browser.open` placement.
/// 4: `link`. 5: the `tab` family's `zoom`. 6: the `cloud` family. 7: `chat`.
/// 8: `host` `automation_approve`. 9: `remote`. 10: `settings` `language`.
/// 11: `mod`. 12: `window` `alerts`. 13: `chat` `shortcuts`. 14: the `tab`
/// family's `machine` requests, and the `machine` kind in `tab list`.
/// 15: `machine` `agent`, `exec`, `screenshot`, `click`, `type`, and `key`.
/// 16: `via` on the caller and on feedback, for requests `sheprd mcp` relays.
/// 17: `chat` `favorite`.
/// 18: `fleet`. 19: `chat` `new` `prompt`. 20: `phone`. 21: Settings navigation and agent guidance.
/// 22: `machine` `start` and `on` (a virtual Mac on another computer),
/// `via` `lend`, and `lending`.
/// 23: `modal` (persistent window/global modals, secret vault, progress pill,
/// runbooks, drop-zones, mini-diffs, spotlights, and semantic cues).
/// 24: scoped `tab list --workspace` with per-pane lifecycle metadata and
/// `tab close-finished` (local and remote Herdr 2).
/// 25: path-scoped tab file locks (`lock` family, `ErrorCode::Deadlock`,
/// `EventKind::Lock`).
/// 26: `host` `automation_run` (triggering approved automations with
/// `--selection` or explicit typed inputs).
/// 27: `work` `closed_list` and `closed_forget` (closed Spaces rows).
/// 28: `work` `space_create` (create a space on the last-used, most-used, or
/// requested backend).
/// 29: `demo` (`tick`, `set`, `stats`) and `TabKind::DemoJournal`.
/// 30: `share` (`catalog` and `dispatch` for the macOS share sheet and CLI).
/// 31: `share` existing-worktree catalog and dispatch targets.
/// 32: `display` (`list`, `open`, `close`, `screenshot`) for remote host displays and ADB Android devices.
/// 33: `work` `space_list` and `space_close` (list and close other kept spaces).
/// 34: `suggest` (`list`, `add`, `dismiss`, `show`).
/// 35: `chat` `new_space` (a space with a chat as its only tab).
pub const PROTOCOL_VERSION: u32 = 35;

/// Older apps and clients know only tabs, so a tab is left off the wire.
fn is_tab(placement: &Placement) -> bool {
    *placement == Placement::Tab
}

/// Bounds a request and a response alike. A response can carry a batch of
/// notes, each with a bounded snippet of the page.
pub const MAX_MESSAGE: usize = 256 * 1024;
/// The longest `browser feedback --wait`, in seconds.
pub const MAX_WAIT_SECONDS: u64 = 600;

/// The `via` field of a request, borrowed as `&` or `&mut`: every family
/// is listed once, for both [`Request::via`] and [`Request::set_via`].
macro_rules! relay {
    ($request:expr, $($borrow:tt)+) => {
        match $request {
            Request::Feedback(request) => $($borrow)+ request.via,
            Request::Open(open) => $($borrow)+ open.caller.via,
            Request::Reload(caller) | Request::Status(caller) => $($borrow)+ caller.via,
            Request::Notes(notes) => $($borrow)+ notes.caller.via,
            Request::App(call) => $($borrow)+ call.caller.via,
            Request::Window(call) => $($borrow)+ call.caller.via,
            Request::Ui(call) => $($borrow)+ call.caller.via,
            Request::Command(call) => $($borrow)+ call.caller.via,
            Request::Tab(call) => $($borrow)+ call.caller.via,
            Request::Work(call) => $($borrow)+ call.caller.via,
            Request::Host(call) => $($borrow)+ call.caller.via,
            Request::Settings(call) => $($borrow)+ call.caller.via,
            Request::Events(call) => $($borrow)+ call.caller.via,
            Request::Link(call) => $($borrow)+ call.caller.via,
            Request::Lock(call) => $($borrow)+ call.caller.via,
            Request::Chat(call) => $($borrow)+ call.caller.via,
            Request::Cloud(call) => $($borrow)+ call.caller.via,
            Request::Remote(call) => $($borrow)+ call.caller.via,
            Request::Fleet(call) => $($borrow)+ call.caller.via,
            Request::Phone(call) => $($borrow)+ call.caller.via,
            Request::Mod(call) => $($borrow)+ call.caller.via,
            Request::Modal(call) => $($borrow)+ call.caller.via,
            Request::Demo(call) => $($borrow)+ call.caller.via,
            Request::Share(call) => $($borrow)+ call.caller.via,
            Request::Display(call) => $($borrow)+ call.caller.via,
            Request::Suggest(call) => $($borrow)+ call.caller.via,
        }
    };
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", deny_unknown_fields)]
pub enum Request {
    #[serde(rename = "browser.open")]
    Open(BrowserOpen),
    #[serde(rename = "browser.reload")]
    Reload(Caller),
    #[serde(rename = "browser.feedback")]
    Feedback(FeedbackRequest),
    #[serde(rename = "notes.send")]
    Notes(NotesRequest),
    #[serde(rename = "status")]
    Status(Caller),
    #[serde(rename = "app")]
    App(Call<app::AppOp>),
    #[serde(rename = "window")]
    Window(Call<app::WindowOp>),
    #[serde(rename = "ui")]
    Ui(Call<app::UiOp>),
    #[serde(rename = "command")]
    Command(Call<app::CommandOp>),
    #[serde(rename = "tab")]
    Tab(Call<tabs::TabOp>),
    #[serde(rename = "work")]
    Work(Call<work::WorkOp>),
    #[serde(rename = "host")]
    Host(Call<hosts::HostOp>),
    #[serde(rename = "settings")]
    Settings(Call<settings::SettingsOp>),
    #[serde(rename = "events")]
    Events(Call<events::EventsOp>),
    #[serde(rename = "link")]
    Link(Call<LinkOp>),
    #[serde(rename = "lock")]
    Lock(Call<locks::LockOp>),
    #[serde(rename = "chat")]
    Chat(Call<chat::ChatOp>),
    #[serde(rename = "cloud")]
    Cloud(Call<cloud::CloudOp>),
    #[serde(rename = "remote")]
    Remote(Call<remote::RemoteOp>),
    #[serde(rename = "mod")]
    Mod(Call<mods::ModOp>),
    #[serde(rename = "modal")]
    Modal(Call<modal::ModalOp>),
    #[serde(rename = "fleet")]
    Fleet(Call<fleet::FleetOp>),
    #[serde(rename = "phone")]
    Phone(Call<phone::Ask>),
    #[serde(rename = "demo")]
    Demo(Call<demo::DemoOp>),
    #[serde(rename = "share")]
    Share(Call<share::ShareOp>),
    #[serde(rename = "display")]
    Display(Call<display::DisplayOp>),
    #[serde(rename = "suggest")]
    Suggest(Call<suggest::SuggestOp>),
}

/// A `herdr-gpui://` link the shell started a second copy of the app with.
/// The app parses it again: any local process can send one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkOp {
    pub url: String,
}

/// A request of a family other than the browser's: who asks, and what.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call<T> {
    pub caller: Caller,
    pub op: T,
}

impl Request {
    /// How long the app may take to answer, beyond the usual bound: some
    /// requests wait for the user, a page, or an event on purpose.
    pub fn wait_seconds(&self) -> u64 {
        let wait = match self {
            Self::Feedback(request) => request.wait_seconds,
            Self::Chat(call) => call.op.wait_seconds(),
            Self::Events(call) => call.op.wait_seconds(),
            Self::Lock(call) => call.op.wait_seconds(),
            Self::Tab(call) => call.op.wait_seconds(),
            Self::Host(call) => call.op.wait_seconds(),
            Self::Settings(call) => call.op.wait_seconds(),
            Self::Cloud(call) => call.op.wait_seconds(),
            Self::Remote(call) => call.op.wait_seconds(),
            Self::Fleet(call) => call.op.wait_seconds(),
            Self::Phone(_) => phone::WAIT_SECONDS,
            Self::Share(call) => call.op.wait_seconds(),
            Self::Work(call) => call.op.wait_seconds(),
            Self::Display(call) => call.op.wait_seconds(),
            _ => 0,
        };
        wait.min(MAX_WAIT_SECONDS)
    }

    /// What relayed the request, from its caller or, for feedback, itself.
    pub fn via(&self) -> Option<&Via> {
        relay!(self, &).as_ref()
    }

    /// Marks the request as relayed by `via`, or as direct.
    pub fn set_via(&mut self, via: Option<Via>) {
        *relay!(self, &mut) = via;
    }
}

/// What a tab shows: a web address, or a local file by absolute path, which
/// the caller resolved on its side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Page {
    Url(String),
    File(String),
}

/// Who is asking: the Herdr pane, workspace, and daemon the caller runs in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Caller {
    /// The caller's `HERDR_PANE_ID`, which notes on its pages go back to.
    #[serde(default)]
    pub pane_id: Option<String>,
    /// The Herdr workspace to open the tab in, normally the caller's own
    /// `HERDR_WORKSPACE_ID`. Absent, the tab opens in the workspace the
    /// frontmost window shows.
    #[serde(default)]
    pub workspace_id: Option<String>,
    /// The client socket of the caller's daemon, which tells two local
    /// sessions' identical workspace IDs apart.
    #[serde(default)]
    pub daemon_socket: Option<String>,
    /// The window to act in, by the ID `window list` reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<u64>,
    /// The herdr-core terminal the caller runs in (`HC_TERMINAL_ID`), such
    /// as `t7`. It stands for the caller's pane: the window showing it acts,
    /// in the workspace of the tab that holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_id: Option<String>,
    /// What relayed the request, absent when a person or script ran
    /// `sheprd` directly. Any local process can claim or omit it, so it
    /// decides what the app shows and which switch applies, never who may
    /// ask.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Via>,
}

/// A relay between whoever asks and the app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Via {
    /// `sheprd mcp`, on behalf of an MCP client. The app refuses it while
    /// `[features] mcp` is off.
    Mcp {
        /// The name the client gave, printable and at most
        /// [`MAX_CLIENT_NAME`] bytes, for dialogs to say who asks.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client: Option<String>,
    },
    /// `sheprd machine lend`, run over SSH by another computer's Sheprd
    /// that borrows a virtual Mac here. `borrower` names that computer and
    /// `owner` the pane or terminal there that asked; together they hold a
    /// reservation, which never equals a local pane's. The app refuses
    /// everything but virtual Mac requests from it, and those too while it
    /// does not lend.
    Lend { borrower: String, owner: String },
}

/// The longest MCP client name a request carries.
pub const MAX_CLIENT_NAME: usize = 64;
/// The longest borrower or owner name a lent request carries.
pub const MAX_LEND_NAME: usize = 128;

impl Via {
    /// The borrowing computer and its owner, for a lent request.
    pub fn lend(&self) -> Option<(&str, &str)> {
        match self {
            Self::Lend { borrower, owner } => Some((borrower, owner)),
            Self::Mcp { .. } => None,
        }
    }

    /// Whether the relay respects the bounds above.
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Mcp { client } => client.as_deref().is_none_or(|name| {
                name.len() <= MAX_CLIENT_NAME && !name.chars().any(char::is_control)
            }),
            Self::Lend { borrower, owner } => [borrower, owner].iter().all(|name| {
                !name.is_empty()
                    && name.len() <= MAX_LEND_NAME
                    && !name.chars().any(char::is_control)
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserOpen {
    pub page: Page,
    pub caller: Caller,
    /// Whether the window switches to the tab.
    pub focus: bool,
    #[serde(default, skip_serializing_if = "is_tab")]
    pub placement: Placement,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedbackRequest {
    pub pane_id: String,
    /// Absent in older clients; never treated as a wildcard for a daemon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daemon_socket: Option<String>,
    /// How long to wait for notes when none are waiting, at most
    /// `MAX_WAIT_SECONDS`.
    pub wait_seconds: u64,
    /// As [`Caller::via`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Via>,
}

/// Notes the user wrote outside a window, such as in a UI mockup, for the
/// agent in the caller's pane. They go the way page notes do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotesRequest {
    pub caller: Caller,
    pub text: String,
}

/// Where sent notes went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotesTo {
    /// To the agent: a window showing its pane types them in once it is
    /// idle, or a waiting `browser feedback --wait` takes them.
    Agent,
    /// Kept for `browser feedback`, since no window can type into an agent there.
    Kept,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenedIn {
    /// A browser tab inside the window.
    Tab,
    /// The system browser, on a platform whose build cannot show pages.
    SystemBrowser,
    /// Asked of the windows on other computers that show the caller's
    /// terminal, where the person was last; whether one opened it is not
    /// known.
    Elsewhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidRequest,
    InvalidUrl,
    NoWindow,
    WorkspaceNotFound,
    TabLimit,
    Busy,
    Timeout,
    Unsupported,
    /// The window, tab, host, checkpoint, or other thing named is not there.
    NotFound,
    /// The app tried and the operation failed, for example a Git error.
    Failed,
    /// A dialog or menu holds the window, so it takes no commands now.
    WindowBusy,
    /// Waiting for a file lock would form a cycle in the Wait-For Graph.
    Deadlock,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Opened {
        opened_in: OpenedIn,
        workspace_id: Option<String>,
        /// Where the page went: beside the terminal only when asked and
        /// the window could split.
        #[serde(default, skip_serializing_if = "is_tab")]
        placement: Placement,
    },
    Reloaded {
        tabs: usize,
        /// Also asked of the windows on other computers that show the
        /// caller's terminal.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        forwarded: bool,
    },
    /// Notes the user sent to the caller, or `None` when there are none.
    Feedback {
        text: Option<String>,
    },
    NotesSent {
        to: NotesTo,
    },
    Status(app::Status),
    /// Done; the message says what happened, for a person.
    Done {
        message: String,
    },
    App {
        reply: app::Reply,
    },
    Tab {
        reply: tabs::Reply,
    },
    Work {
        reply: work::Reply,
    },
    Host {
        reply: hosts::Reply,
    },
    Settings {
        reply: settings::Reply,
    },
    Events {
        reply: events::Reply,
    },
    Lock {
        reply: locks::Reply,
    },
    Chat {
        reply: chat::Reply,
    },
    Cloud {
        reply: cloud::Reply,
    },
    Remote {
        reply: remote::Reply,
    },
    Mod {
        reply: mods::Reply,
    },
    Modal {
        reply: modal::Reply,
    },
    Fleet {
        reply: fleet::Reply,
    },
    Phone {
        answer: phone::Answer,
    },
    Demo {
        reply: demo::Reply,
    },
    Share {
        reply: share::Reply,
    },
    Display {
        reply: display::Reply,
    },
    Suggest {
        reply: suggest::Reply,
    },
    Error {
        code: ErrorCode,
        message: String,
    },
}

impl Response {
    pub fn error(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::Error {
            code,
            message: message.into(),
        }
    }

    pub fn done(message: impl Into<String>) -> Self {
        Self::Done {
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    mod via;

    #[test]
    fn requests_have_a_stable_wire_form() {
        let request = Request::Open(BrowserOpen {
            page: Page::Url("http://localhost:3000/".into()),
            caller: Caller {
                pane_id: Some("w_1:p1".into()),
                workspace_id: Some("w_1".into()),
                daemon_socket: None,
                window: None,
                terminal_id: None,
                via: None,
            },
            focus: true,
            placement: Placement::Tab,
        });
        let text = serde_json::to_string(&request).unwrap();
        assert_eq!(
            text,
            r#"{"method":"browser.open","page":{"url":"http://localhost:3000/"},"caller":{"pane_id":"w_1:p1","workspace_id":"w_1","daemon_socket":null},"focus":true}"#
        );
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
        let beside: Request = serde_json::from_str(
            r#"{"method":"browser.open","page":{"file":"/srv/a.html"},"caller":{},"focus":true,"placement":"beside"}"#,
        )
        .unwrap();
        assert!(matches!(
            beside,
            Request::Open(BrowserOpen {
                placement: Placement::Beside,
                ..
            })
        ));
        let minimal: Request = serde_json::from_str(
            r#"{"method":"browser.open","page":{"file":"/srv/a.html"},"caller":{},"focus":false}"#,
        )
        .unwrap();
        assert!(matches!(
            minimal,
            Request::Open(BrowserOpen {
                page: Page::File(_),
                caller: Caller { pane_id: None, .. },
                ..
            })
        ));
        let feedback: Request = serde_json::from_str(
            r#"{"method":"browser.feedback","pane_id":"w_1:p1","wait_seconds":30}"#,
        )
        .unwrap();
        assert_eq!(
            feedback,
            Request::Feedback(FeedbackRequest {
                daemon_socket: None,
                pane_id: "w_1:p1".into(),
                wait_seconds: 30,
                via: None,
            })
        );
        let notes: Request = serde_json::from_str(
            r#"{"method":"notes.send","caller":{"pane_id":"w_1:p1"},"text":"Picked: B"}"#,
        )
        .unwrap();
        assert_eq!(
            notes,
            Request::Notes(NotesRequest {
                caller: Caller {
                    pane_id: Some("w_1:p1".into()),
                    ..Caller::default()
                },
                text: "Picked: B".into(),
            })
        );
        let reload: Request =
            serde_json::from_str(r#"{"method":"browser.reload","pane_id":"w_1:p1"}"#).unwrap();
        assert!(matches!(
            reload,
            Request::Reload(Caller {
                pane_id: Some(_),
                ..
            })
        ));
    }

    #[test]
    fn unknown_methods_and_fields_are_rejected() {
        for invalid in [
            r#"{"method":"browser.eval","page":{"url":"https://a.test"},"caller":{},"focus":true}"#,
            r#"{"method":"browser.open","page":{"url":"https://a.test"},"caller":{},"focus":true,"extra":1}"#,
            r#"{"method":"browser.open","page":{"script":"x"},"caller":{},"focus":true}"#,
            r#"{"method":"browser.open","page":{"url":"https://a.test"},"caller":{},"focus":true,"placement":"popup"}"#,
            r#"{"method":"browser.open","page":{"url":"https://a.test"},"caller":{"shell":"x"},"focus":true}"#,
            r#"{"method":"browser.open","focus":true}"#,
            r#"{"method":"browser.feedback","wait_seconds":1}"#,
            r#"{"method":"notes.send","caller":{}}"#,
            r#"{"method":"notes.send","caller":{},"text":"x","paste":true}"#,
            r#"["browser.open"]"#,
        ] {
            assert!(
                serde_json::from_str::<Request>(invalid).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn responses_round_trip() {
        for response in [
            Response::Opened {
                opened_in: OpenedIn::Tab,
                workspace_id: Some("w_1".into()),
                placement: Placement::Tab,
            },
            Response::Opened {
                opened_in: OpenedIn::Tab,
                workspace_id: Some("w_1".into()),
                placement: Placement::Beside,
            },
            Response::error(ErrorCode::WorkspaceNotFound, "No window shows w_9"),
            Response::Reloaded {
                tabs: 2,
                forwarded: false,
            },
            Response::Reloaded {
                tabs: 0,
                forwarded: true,
            },
            Response::Opened {
                opened_in: OpenedIn::Elsewhere,
                workspace_id: None,
                placement: Placement::Tab,
            },
            Response::Feedback {
                text: Some("1. Note".into()),
            },
            Response::Feedback { text: None },
            Response::NotesSent { to: NotesTo::Agent },
            Response::NotesSent { to: NotesTo::Kept },
        ] {
            let text = serde_json::to_string(&response).unwrap();
            assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), response);
        }
        assert_eq!(
            serde_json::to_string(&Response::error(ErrorCode::Busy, "x")).unwrap(),
            r#"{"status":"error","code":"busy","message":"x"}"#
        );
    }
}
