#![allow(clippy::unwrap_used)]

//! The sheet's states, driven by canned reads: loading, ready, each
//! failure, and Start chat holding the new chat's draft.

use super::*;
use crate::sidebar::layout_tests::{fixture_window, full_draw};
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::{Entry, EntryId};

mod context_file;
mod helper;

const PAGE: &str = "https://x.sheprd-relay.dev/share/#c2VjcmV0LXNoYXJl";
const ENDPOINT: &str = "fedcba9876543210fedcba9876543210";

fn link() -> ShareLink {
    ShareLink::parse(PAGE).unwrap()
}

pub(super) fn transcript() -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                text: "Fix the flaky test".into(),
                files: 0,
                note: None,
                guest: None,
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::Thought {
                text: "private reasoning".into(),
            },
        },
        Entry {
            id: EntryId(3),
            kind: EntryKind::Agent {
                text: "\nIt races on the socket.\nMore detail.".into(),
            },
        },
    ];
    transcript
}

fn ready(_: &ShareLink) -> Result<fetch::Fetched, fetch::Error> {
    Ok(fetch::Fetched {
        relay: "x.sheprd-relay.dev".into(),
        transcript: transcript(),
    })
}

fn written(_: &str) -> Result<PathBuf, context::Error> {
    Ok(PathBuf::from("/state/shared-sessions/abc.md"))
}

fn started(
    _: &mut SheprdWindow,
    _: Agent,
    _: &Path,
    _: &mut Context<SheprdWindow>,
) -> Result<EndpointId, StartError> {
    Ok(ENDPOINT.parse().unwrap())
}

fn refused(
    _: &mut SheprdWindow,
    _: Agent,
    _: &Path,
    _: &mut Context<SheprdWindow>,
) -> Result<EndpointId, StartError> {
    Err(StartError::NoWorkspace)
}

fn seams(fetch: fetch::Fetch, start: Start) -> Seams {
    Seams {
        fetch,
        write: written,
        start,
    }
}

/// A window whose computer has Claude and Codex, with the sheet open.
fn open(cx: &mut TestAppContext, seams: Seams) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.features.acp_chats = true;
        view.chats.program = crate::chat::Program::Found(PathBuf::from("/bin/sheprd-acp"));
        view.chats
            .agents
            .record(LOCAL, vec![Agent::Codex, Agent::Claude]);
        view
    });
    let opened = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_continue_share_with(link(), seams, window, cx)
        })
    });
    assert!(opened);
    (view, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

#[gpui::test]
fn the_sheet_shows_loading_at_once_then_the_session(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, seams(ready, started));
    // Shown before the read finishes, in the same frame as the link.
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::ContinueShare));
        let sheet = view.menu.continue_share.as_ref().unwrap();
        assert!(matches!(sheet.phase(), Phase::Loading));
        assert!(view.menu.opened_without_user_gesture);
        assert!(!view.can_start_continue_share());
    });
    draw(cx);
    assert!(cx.debug_bounds("continue-share-loading").is_some());

    cx.run_until_parked();
    draw(cx);
    view.read_with(cx, |view, _| {
        let sheet = view.menu.continue_share.as_ref().unwrap();
        let Phase::Ready(shared) = sheet.phase() else {
            panic!("{:?}", sheet.phase());
        };
        assert_eq!(shared.messages, 2);
        assert_eq!(shared.agent, Some(Agent::Claude));
        assert_eq!(
            shared.preview,
            vec![
                (Role::User, "Fix the flaky test".to_owned()),
                (Role::Agent, "It races on the socket.".to_owned()),
            ]
        );
        // The shared session's agent, though Codex is listed first.
        assert_eq!(
            sheet.agent_in(&view.share_agents().unwrap()),
            Some(Agent::Claude)
        );
        assert!(view.can_start_continue_share());
    });
    for selector in [
        "continue-share-folder",
        "continue-share-agent-claude",
        "continue-share-agent-codex",
        "continue-share-preview",
        "continue-share-warning",
        "continue-share-start",
        "continue-share-cancel",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
    assert!(cx.debug_bounds("continue-share-loading").is_none());
}

#[gpui::test]
fn each_failure_shows_in_place_with_what_to_do(cx: &mut TestAppContext) {
    fn invalid(_: &ShareLink) -> Result<fetch::Fetched, fetch::Error> {
        Err(fetch::Error::InvalidLink)
    }
    fn gone(_: &ShareLink) -> Result<fetch::Fetched, fetch::Error> {
        Err(fetch::Error::Gone)
    }
    fn expired(_: &ShareLink) -> Result<fetch::Fetched, fetch::Error> {
        Err(fetch::Error::Expired)
    }
    fn offline(_: &ShareLink) -> Result<fetch::Fetched, fetch::Error> {
        Err(fetch::Error::Offline)
    }
    fn version(_: &ShareLink) -> Result<fetch::Fetched, fetch::Error> {
        Err(fetch::Error::Version)
    }
    fn missing(_: &ShareLink) -> Result<fetch::Fetched, fetch::Error> {
        Err(fetch::Error::Missing)
    }
    fn outdated(_: &ShareLink) -> Result<fetch::Fetched, fetch::Error> {
        Err(fetch::Error::Outdated)
    }
    let (view, cx) = open(cx, seams(invalid, started));
    for (fetch, retry) in [
        (invalid as fetch::Fetch, false),
        (gone, false),
        (expired, false),
        (offline, true),
        (version, false),
        (missing, false),
        (outdated, false),
    ] {
        view.update(cx, |view, cx| {
            view.menu.continue_share.as_mut().unwrap().seams.fetch = fetch;
            view.read_continue_share(cx);
        });
        cx.run_until_parked();
        draw(cx);
        let error = view.read_with(cx, |view, _| {
            let sheet = view.menu.continue_share.as_ref().unwrap();
            assert!(!view.can_start_continue_share());
            match sheet.phase() {
                Phase::Failed(error) => render::failure_text(error),
                other => panic!("{other:?}"),
            }
        });
        assert!(!error.0.is_empty() && !error.1.is_empty());
        assert_eq!(error.2, retry);
        assert!(cx.debug_bounds("continue-share-failed").is_some());
        assert_eq!(cx.debug_bounds("continue-share-retry").is_some(), retry);
        assert!(cx.debug_bounds("continue-share-start").is_none());
    }
    // Each failure reads differently.
    let titles: std::collections::BTreeSet<_> = [
        fetch::Error::InvalidLink,
        fetch::Error::Gone,
        fetch::Error::Expired,
        fetch::Error::Offline,
        fetch::Error::Version,
        fetch::Error::Missing,
    ]
    .iter()
    .map(|error| render::failure_text(error).0)
    .collect();
    assert_eq!(titles.len(), 6);
}

#[gpui::test]
fn start_chat_holds_a_draft_for_the_new_chat_and_closes(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, seams(ready, started));
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.menu.continue_share.as_mut().unwrap().folder = Some(PathBuf::from("/src/app"));
        view.pick_share_agent(Agent::Codex, cx);
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.start_continue_share(window, cx));
    });
    // Pressed: the button shows it at once and cannot be pressed again.
    view.read_with(cx, |view, _| {
        let sheet = view.menu.continue_share.as_ref().unwrap();
        assert!(sheet.starting());
        assert!(!view.can_start_continue_share());
    });
    cx.run_until_parked();
    let endpoint: EndpointId = ENDPOINT.parse().unwrap();
    view.read_with(cx, |view, cx| {
        assert_eq!(view.menu.page, None);
        assert!(view.menu.continue_share.is_none());
        assert!(crate::chat::pending_draft::waiting(&endpoint, cx));
    });
}

#[gpui::test]
fn a_refused_start_keeps_the_sheet_with_why(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, seams(ready, refused));
    cx.run_until_parked();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.start_continue_share(window, cx));
    });
    cx.run_until_parked();
    draw(cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::ContinueShare));
        let sheet = view.menu.continue_share.as_ref().unwrap();
        assert!(!sheet.starting());
        assert!(sheet.error().is_some());
        assert!(view.can_start_continue_share());
    });
    assert!(cx.debug_bounds("continue-share-error").is_some());
}

#[gpui::test]
fn the_sheet_waits_for_no_other_dialog(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, seams(ready, started));
    let again = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_continue_share_with(link(), seams(ready, started), window, cx)
        })
    });
    assert!(!again);
}

/// Switching to this computer closes dialogs, as starting from a window
/// showing another computer does, then the start fails.
fn switched_then_refused(
    view: &mut SheprdWindow,
    _: Agent,
    _: &Path,
    _: &mut Context<SheprdWindow>,
) -> Result<EndpointId, StartError> {
    view.menu.reset();
    Err(StartError::NotConnected)
}

#[gpui::test]
fn a_start_that_fails_after_switching_computers_keeps_the_sheet(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, seams(ready, switched_then_refused));
    cx.run_until_parked();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.start_continue_share(window, cx));
    });
    cx.run_until_parked();
    draw(cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::ContinueShare));
        assert!(view.menu.opened_without_user_gesture);
        let sheet = view.menu.continue_share.as_ref().unwrap();
        assert!(!sheet.starting());
        assert!(sheet.error().is_some());
    });
    assert!(cx.debug_bounds("continue-share-error").is_some());
}

#[gpui::test]
fn the_keyboard_reaches_the_folder_and_the_agents(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, seams(ready, started));
    cx.run_until_parked();
    let keyed = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            let sheet = view.menu.continue_share.as_ref().unwrap();
            (sheet.keyed(), sheet.agent_in(&view.share_agents().unwrap()))
        })
    };
    assert_eq!(keyed(cx), (None, Some(Agent::Claude)));
    // Arrows do nothing until Tab reaches the agents.
    cx.simulate_keystrokes("right");
    assert_eq!(keyed(cx), (None, Some(Agent::Claude)));
    cx.simulate_keystrokes("tab");
    assert_eq!(keyed(cx), (Some(Control::Folder), Some(Agent::Claude)));
    cx.simulate_keystrokes("tab right");
    assert_eq!(keyed(cx), (Some(Control::Agent), Some(Agent::Codex)));
    cx.simulate_keystrokes("left");
    assert_eq!(keyed(cx), (Some(Control::Agent), Some(Agent::Claude)));
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(keyed(cx).0, Some(Control::Folder));
    // Start still needs its own confirmation: Enter alone starts nothing.
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::ContinueShare));
        assert!(!view.menu.continue_share.as_ref().unwrap().starting());
    });
}
