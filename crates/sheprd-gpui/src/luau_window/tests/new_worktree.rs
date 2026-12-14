#![allow(clippy::unwrap_used)]
//! The new worktree dialog `mods/new_worktree` draws from
//! `app.sheprd_new_worktree`, and the edits it sends back.
use crate::embed::NewWorktreeEdit;
use crate::luau_window::{Action, Data, action};
use moonframe::moonframe_core::{Node, Pressed, Request, Roots, WindowRequest, Workspace};

fn data(value: &serde_json::Value) -> Data {
    match value {
        serde_json::Value::Null => Data::Nil,
        serde_json::Value::Bool(flag) => Data::Bool(*flag),
        serde_json::Value::Number(number) => number.as_i64().map_or_else(
            || Data::Number(number.as_f64().unwrap_or(0.)),
            Data::Integer,
        ),
        serde_json::Value::String(text) => Data::String(text.clone()),
        serde_json::Value::Array(items) => Data::List(items.iter().map(data).collect()),
        serde_json::Value::Object(map) => {
            Data::map(map.iter().map(|(key, value)| (key.clone(), data(value))))
        }
    }
}

fn state() -> serde_json::Value {
    serde_json::json!({
        "session": 7,
        "title": "New worktree",
        "repo": "sheprd",
        "tabs": [
            { "key": "new", "label": "new", "count": null, "enabled": true, "selected": true },
            { "key": "existing", "label": "existing", "count": 8, "enabled": true, "selected": false },
            { "key": "branch", "label": "branch", "count": 500, "enabled": true, "selected": false },
            { "key": "PR", "label": "PR", "enabled": true, "selected": false },
            { "key": "issues", "label": "issues", "enabled": true, "selected": false },
        ],
        "captions": {
            "name": "Name", "prompt": "First prompt", "where": "Where", "branch": "Branch",
            "base": "Base", "backend": "Backend", "cancel": "Cancel", "search": "Search",
            "source": "Worktree source", "back": "Back", "choose": "Choose a result",
        },
        "name": { "placeholder": "Default name" },
        "branch": { "value": "worktree/brave-valley" },
        "prompt": { "placeholder": "What should the agent do first?", "unasked": null },
        "hosts": {
            "rows": [
                { "id": "local", "label": "Local", "cpu": 0.03, "level": "ok", "spare": "31",
                  "tag": "current", "picked": true, "online": true },
                { "id": "ssh:m4", "label": "m4-pro-1", "cpu": 0.8, "level": "warn", "spare": "5",
                  "tag": "clone", "picked": false, "online": true },
            ],
            "more": "7 more hosts", "open": false, "rest": [],
        },
        "base": {
            "label": "HEAD (main)", "commit": "159b3c4", "enabled": true, "note": null,
            "open": false,
            "rows": [{ "index": 0, "label": "HEAD (main)", "commit": "159b3c4", "chosen": true }],
        },
        "backends": [
            { "key": "herdr", "label": "Herdr", "on": true, "enabled": true },
            { "key": "t3code", "label": "T3 Code", "on": false, "enabled": true },
            { "key": "tmux", "label": "tmux", "on": false, "enabled": true },
        ],
        "backend_hint": "Using Herdr 1 because Herdr 2 is unavailable on this computer.",
        "t3_note": null,
        "landing": {
            "terminal": { "label": "Terminal", "tiles": [
                { "key": "terminal", "label": "Shell", "icon": "app-terminal", "on": false },
            ] },
            "chat": { "label": "Chat", "tiles": [
                { "key": "chat-claude", "label": "Claude chat", "icon": null, "on": true },
            ] },
            "looking": false,
        },
        "folder": "~/.herdr/worktrees/sheprd/brave-valley",
        "create": "Create",
        "create_send": "Create and send",
        "armed": true,
        "waiting": null,
        "error": null,
    })
}

fn windows(workspace: &mut Workspace) -> Vec<WindowRequest> {
    workspace
        .take_requests()
        .into_iter()
        .filter_map(|(_, request)| match request {
            Request::Window(window) => Some(window),
            _ => None,
        })
        .collect()
}

#[test]
fn one_window_per_session_closes_with_its_form() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    let mut form = state();
    for session in [7, 8] {
        form["session"] = session.into();
        workspace.set_host("sheprd_new_worktree", data(&form));
        workspace.flush();
        assert!(
            matches!(windows(&mut workspace).as_slice(), [WindowRequest::Open {name, ..}] if name == "new_worktree")
        );
        form["listing"] = "issues".into();
        workspace.set_host("sheprd_new_worktree", data(&form));
        workspace.flush();
        assert!(windows(&mut workspace).is_empty());
        form["raise"] = session.into();
        workspace.set_host("sheprd_new_worktree", data(&form));
        workspace.flush();
        assert!(
            matches!(windows(&mut workspace).as_slice(), [WindowRequest::Open {name, ..}] if name == "new_worktree")
        );
        workspace.take_outbox();
        for closed in [session - 1, session] {
            workspace.send(
                "new_worktree",
                "new_worktree",
                Data::map([("closed", Data::Integer(closed))]),
            );
            let edits = workspace
                .take_outbox()
                .into_iter()
                .filter_map(|(_, _, message)| action(&message))
                .collect::<Vec<_>>();
            assert_eq!(
                edits,
                (closed == session)
                    .then_some(Action::NewWorktree(NewWorktreeEdit::Cancel))
                    .into_iter()
                    .collect::<Vec<_>>()
            );
        }
        workspace.set_host("sheprd_new_worktree", Data::Nil);
        workspace.flush();
        assert_eq!(
            windows(&mut workspace),
            [WindowRequest::Close("new_worktree".into())]
        );
    }
}

#[test]
fn footer_actions_are_large_and_a_disabled_submit_cannot_send() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    let mut form = state();
    for armed in [true, false] {
        form["armed"] = armed.into();
        workspace.set_host("sheprd_new_worktree", data(&form));
        workspace.flush();
        let Some(Node::Stack(window)) = workspace.slot("new_worktree").unwrap().view() else {
            panic!("missing window");
        };
        let Some(Node::Stack(footer)) = window.children.last() else {
            panic!("missing footer");
        };
        let [_, Node::Stack(cancel), Node::Stack(submit)] = footer.children.as_slice() else {
            panic!("missing footer actions");
        };
        assert_eq!(cancel.frame.height, Some(40.));
        assert_eq!(submit.frame.height, Some(40.));
        assert!(cancel.action.is_some());
        assert_eq!(submit.action.is_some(), armed);
    }
}

/// The stock layout's dialog draws the form from Sheprd's state, in both
/// columns, with nothing for a closed dialog.
#[test]
fn the_mod_draws_the_form_from_sheprds_state() -> anyhow::Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    workspace.set_host("sheprd_new_worktree", data(&state()));
    workspace.flush();
    let slot = workspace
        .slot("new_worktree")
        .unwrap_or_else(|| panic!("missing the new_worktree mod"));
    assert!(slot.error().is_none(), "{:?}", slot.error());
    let view = slot.view().unwrap_or_else(|| panic!("missing its view"));
    let Node::Stack(dialog) = view else {
        panic!("expected the worktree dialog");
    };

    for (cmd, ctrl, shift) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let key = Pressed {
            key: "enter",
            text: None,
            cmd,
            ctrl,
            shift,
            alt: false,
        };
        let message = dialog.keys.message(None, &key, cmd, true);
        assert_eq!(
            message.and_then(action),
            (!shift).then_some(Action::NewWorktree(NewWorktreeEdit::Submit))
        );
    }
    let debug = format!("{view:?}");
    // A key Moonframe does not know leaves a problem in its element's place.
    assert!(!debug.contains("Problem("), "{debug}");
    for text in [
        "New worktree",
        "First prompt",
        "m4-pro-1",
        "7 more hosts",
        "HEAD (main)",
        "Herdr",
        "T3 Code",
        "tmux",
        "Using Herdr 1 because Herdr 2 is unavailable on this computer.",
        "Create",
        "~/.herdr/worktrees/sheprd/brave-valley",
    ] {
        assert!(debug.contains(text), "{text} is not drawn: {debug}");
    }

    workspace.set_host("sheprd_new_worktree", Data::Nil);
    workspace.flush();
    let slot = workspace.slot("new_worktree").unwrap();
    assert!(slot.error().is_none(), "{:?}", slot.error());
    let debug = format!("{:?}", slot.view());
    assert!(!debug.contains("First prompt"), "{debug}");
    Ok(())
}

#[test]
fn all_tabs_keep_one_window_and_only_listings_mount_the_native_picker() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    let mut dialog = state();
    for key in ["new", "existing", "branch", "PR", "issues", "new"] {
        let listing = key != "new";
        dialog["listing"] = serde_json::json!(listing.then_some(key));
        for tab in dialog["tabs"].as_array_mut().unwrap() {
            tab["selected"] = (tab["key"] == key).into();
        }
        workspace.set_host("sheprd_new_worktree", data(&dialog));
        workspace.flush();
        let slot = workspace.slot("new_worktree").unwrap();
        assert!(slot.error().is_none(), "{:?}", slot.error());
        let Some(Node::Stack(sheet)) = slot.view() else {
            panic!("missing window on {key}")
        };
        let [_, header, body, footer] = sheet.children.as_slice() else {
            panic!("unexpected content on {key}: {sheet:?}")
        };
        let header = format!("{header:?}");
        for label in ["New worktree", "existing  8", "branch  500", "PR", "issues"] {
            assert!(header.contains(label), "{header}");
        }
        assert_eq!(
            matches!(body, Node::View(view) if view.name == "sheprd" && view.id == "worktree_listing"),
            listing
        );
        let footer = format!("{footer:?}");
        assert!(footer.contains("Cancel"));
        assert_eq!(footer.contains("Create"), !listing);
        assert_eq!(footer.contains("Choose a result"), listing);
        assert!(!format!("{sheet:?}").contains("Problem("));
        if listing {
            let mut review = dialog.clone();
            review["listing"] = serde_json::Value::Null;
            review["review"] =
                serde_json::json!({"key": key, "label": "Login fix", "editable": key == "issues"});
            review["name"]["value"] = "Login fix".into();
            review["create"] = if key == "existing" { "Open" } else { "Create" }.into();
            workspace.set_host("sheprd_new_worktree", data(&review));
            workspace.flush();
            let slot = workspace.slot("new_worktree").unwrap();
            assert!(slot.error().is_none(), "{:?}", slot.error());
            let Some(Node::Stack(sheet)) = slot.view() else {
                panic!("missing review on {key}")
            };

            let debug = format!("{sheet:?}");
            for text in [
                "First prompt",
                "Login fix",
                "Back",
                "Terminal",
                "Chat",
                "Herdr",
                review["create"].as_str().unwrap(),
            ] {
                assert!(debug.contains(text), "{key} missing {text}");
            }
            assert_eq!(debug.contains("nw-branch-"), key == "issues");
            assert!(!debug.contains("worktree_listing") && !debug.contains("Problem("));
        }
    }
}

#[test]
fn each_dialog_message_becomes_its_edit() {
    let of = |entries: Vec<(&str, Data)>| action(&Data::map(entries));
    let edit = |edit| Some(Action::NewWorktree(edit));
    assert_eq!(
        of(vec![
            ("new_worktree", "prompt".into()),
            ("value", "Fix it".into())
        ]),
        edit(NewWorktreeEdit::Prompt("Fix it".into()))
    );
    assert_eq!(
        of(vec![
            ("new_worktree", "host".into()),
            ("id", "ssh:m4".into())
        ]),
        edit(NewWorktreeEdit::Host("ssh:m4".into()))
    );
    assert_eq!(
        of(vec![
            ("new_worktree", "base".into()),
            ("index", Data::Integer(2))
        ]),
        edit(NewWorktreeEdit::Base(2))
    );
    assert_eq!(
        of(vec![
            ("new_worktree", "sandbox".into()),
            ("index", Data::Integer(0))
        ]),
        edit(NewWorktreeEdit::Sandbox(0))
    );
    assert_eq!(
        of(vec![("new_worktree", "submit".into())]),
        edit(NewWorktreeEdit::Submit)
    );
    // A row index must be a whole, non-negative number; a name needs text.
    assert_eq!(
        of(vec![
            ("new_worktree", "base".into()),
            ("index", Data::Number(-1.))
        ]),
        None
    );
    assert_eq!(of(vec![("new_worktree", "name".into())]), None);
    assert_eq!(of(vec![("new_worktree", "other".into())]), None);
}

/// Moonframe starts a native provider only when the app ships its manifest:
/// without one its feed silently never reaches the mods, and a dialog the
/// layout draws from it never shows while the window holds it open.
#[test]
fn every_state_feed_has_its_provider_manifest() {
    let providers =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app/providers");
    for name in [
        "sheprd",
        "sheprd_device_load",
        "sheprd_load",
        "sheprd_new_worktree",
        "sheprd_theme",
    ] {
        let manifest = providers.join(name).join("provider.toml");
        assert!(manifest.is_file(), "{} is missing", manifest.display());
    }
}
