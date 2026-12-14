//! The unified composer palette and editable shortcut insertion.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::text_shortcuts::Store;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use sheprd_chat_protocol::{Command, SlashCommand};
use sheprd_client::ConnectTarget;
use sheprd_remote_control::control::shortcuts::{TextShortcut, TextShortcuts};

fn hold_shortcuts(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Store::hold(
            cx,
            TextShortcuts::new(
                [
                    TextShortcut {
                        id: "a".into(),
                        title: "Carry on".into(),
                        text: "Please continue".into(),
                        uses: 0,
                        pinned: false,
                    },
                    TextShortcut {
                        id: "b".into(),
                        title: String::new(),
                        text: "Explain what you changed".into(),
                        uses: 0,
                        pinned: false,
                    },
                ],
                10,
            ),
        );
    });
}

fn with_commands() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Ready.")];
    transcript.commands = vec![SlashCommand {
        description: "Review the changes".into(),
        hint: None,
        name: "review".into(),
    }];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

/// The next command sent, a prompt's origin without the shortcuts it
/// names, which `next_steps` checks.
fn next_command(stream: &mut Peer) -> Command {
    match read(stream) {
        Some(ClientMessage::Command {
            command:
                Command::Prompt {
                    text,
                    attachments,
                    mut origin,
                },
            ..
        }) => {
            if let Some(origin) = &mut origin {
                origin.shortcuts.clear();
            }
            Command::Prompt {
                text,
                attachments,
                origin,
            }
        }
        Some(ClientMessage::Command { command, .. }) => command,
        other => panic!("a command, got {other:?}"),
    }
}

fn prompt(text: &str) -> Command {
    Command::Prompt {
        origin: Some(TYPED_HERE),
        text: text.into(),
        attachments: Vec::new(),
    }
}

fn draft(view: &gpui::Entity<crate::SheprdWindow>, cx: &VisualTestContext) -> String {
    view.read_with(cx, |v, cx| {
        v.chats
            .pane("w1:p1")
            .unwrap()
            .composer
            .as_ref()
            .unwrap()
            .read(cx)
            .text()
            .to_owned()
    })
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    click_with(cx, selector, Modifiers::default());
}

fn click_with(cx: &mut VisualTestContext, selector: &'static str, modifiers: Modifiers) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), modifiers);
}

fn stage_enter_keystroke() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-enter"
    } else {
        "ctrl-enter"
    }
}

#[gpui::test]
fn a_slash_lists_shortcuts_below_the_commands(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, with_commands(), cx);
    cx.simulate_input("/");
    poll(&view, &program, cx);
    let first = cx.debug_bounds("chat-shortcut-completion-0").unwrap();
    let second = cx.debug_bounds("chat-shortcut-completion-1").unwrap();
    let command = cx.debug_bounds("chat-completion-0").unwrap();
    assert!(first.bottom() <= second.top());
    assert!(command.bottom() <= first.top());
    // The query matches a shortcut's text as well as its label.
    cx.simulate_input("changed");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcut-completion-0").is_some());
    assert!(cx.debug_bounds("chat-shortcut-completion-1").is_none());
    assert!(cx.debug_bounds("chat-completion-0").is_none());
}

#[gpui::test]
fn tab_on_a_shortcut_drafts_it_in_place_of_the_slash(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, with_commands(), cx);
    cx.simulate_input("/carry");
    poll(&view, &program, cx);
    cx.simulate_keystrokes("tab");
    assert!(!draft(&view, cx).is_empty());
    cx.simulate_keystrokes("enter");
    assert_eq!(next_command(&mut stream), prompt("Please continue"));
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-completions").is_none());
}

#[gpui::test]
fn clicking_a_slash_shortcut_drafts_it(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, with_commands(), cx);
    cx.simulate_input("/");
    poll(&view, &program, cx);
    click(cx, "chat-shortcut-completion-1");
    assert!(!draft(&view, cx).is_empty());
    cx.simulate_keystrokes("enter");
    assert_eq!(
        next_command(&mut stream),
        prompt("Explain what you changed")
    );
}

#[gpui::test]
fn plus_offers_files_and_drafts_an_editable_shortcut(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, with_commands(), cx);
    assert!(cx.debug_bounds("chat-shortcuts").is_none());
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    let popover = cx.debug_bounds("chat-shortcuts-popover").unwrap();
    let composer = cx.debug_bounds("chat-composer").unwrap();
    assert!(popover.bottom() <= composer.top(), "over the composer");
    for selector in [
        "chat-attach-files",
        "chat-all-commands",
        "chat-all-shortcuts",
        "chat-shortcuts-search",
        "chat-shortcut-0",
        "chat-shortcut-1",
        "chat-shortcuts-edit",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
    click(cx, "chat-shortcut-0");
    assert!(!draft(&view, cx).is_empty());
    cx.simulate_keystrokes("enter");
    assert_eq!(next_command(&mut stream), prompt("Please continue"));
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_none());
}

#[gpui::test]
fn a_shortcut_joins_a_draft_without_sending(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, with_commands(), cx);
    cx.simulate_input("Look at main.rs.");
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    click(cx, "chat-shortcut-1");
    poll(&view, &program, cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(
        next_command(&mut stream),
        prompt("Look at main.rs. Explain what you changed")
    );
}

#[gpui::test]
fn the_popover_search_finds_and_enter_takes_the_first(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, with_commands(), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    // The search field holds the keyboard once the popover opens.
    cx.simulate_input("explain");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcut-0").is_some());
    assert!(cx.debug_bounds("chat-shortcut-1").is_none());
    cx.simulate_keystrokes("enter");
    assert!(!draft(&view, cx).is_empty());
    cx.simulate_keystrokes("enter");
    assert_eq!(
        next_command(&mut stream),
        prompt("Explain what you changed")
    );
}

#[gpui::test]
fn the_button_and_escape_close_the_popover(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, with_commands(), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_some());
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_none());
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    cx.simulate_keystrokes("escape");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_none());
}

#[gpui::test]
fn an_empty_list_says_so_in_the_popover(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, with_commands(), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-none").is_some());
    assert!(cx.debug_bounds("chat-shortcuts-edit").is_some());
}

#[gpui::test]
fn using_a_shortcut_moves_the_most_used_to_the_top(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, with_commands(), cx);

    // Click the second shortcut in the slash list: it rises to the top.
    cx.simulate_input("/");
    poll(&view, &program, cx);
    click(cx, "chat-shortcut-completion-1");
    assert!(!draft(&view, cx).is_empty());
    cx.simulate_keystrokes("enter");
    assert_eq!(
        next_command(&mut stream),
        prompt("Explain what you changed")
    );
    let ids = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            Store::current(cx)
                .shortcuts
                .iter()
                .map(|shortcut| (shortcut.id.clone(), shortcut.uses))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(ids(cx), [("b".into(), 1), ("a".into(), 0)]);

    // Use `a` twice from the popover: it overtakes `b`.
    for _ in 0..2 {
        click(cx, "chat-attach");
        poll(&view, &program, cx);
        cx.simulate_input("carry");
        poll(&view, &program, cx);
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes("enter");
        assert_eq!(next_command(&mut stream), prompt("Please continue"));
    }
    assert_eq!(ids(cx), [("a".into(), 2), ("b".into(), 1)]);
}

#[gpui::test]
fn popover_shortcuts_stay_one_line_and_truncate_within_width(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Store::hold(
            cx,
            TextShortcuts::new(
                [
                    TextShortcut {
                        id: "short".into(),
                        title: "Go".into(),
                        text: "Continue".into(),
                        uses: 0,
                        pinned: false,
                    },
                    TextShortcut {
                        id: "long-titled".into(),
                        title: "Very long shortcut title that must truncate cleanly".into(),
                        text: "Pull main; merge main to this branch, commit, push, fix CI, and keep looping until green".into(),
                        uses: 0,
                        pinned: true,
                    },
                    TextShortcut {
                        id: "long-untitled".into(),
                        title: String::new(),
                        text: "Explain every single change you made across the repository in clear bullet points".into(),
                        uses: 0,
                        pinned: false,
                    },
                ],
                10,
            ),
        );
    });
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, with_commands(), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);

    let popover = cx.debug_bounds("chat-shortcuts-popover").unwrap();
    click(cx, "chat-all-shortcuts");
    poll(&view, &program, cx);
    // Pinned shortcuts sort first, followed by unpinned shortcuts in order.
    let long_titled = cx.debug_bounds("chat-shortcut-0").unwrap();
    let short = cx.debug_bounds("chat-shortcut-1").unwrap();
    let long_untitled = cx.debug_bounds("chat-shortcut-2").unwrap();

    for (name, row) in [
        ("long-titled", long_titled),
        ("short", short),
        ("long-untitled", long_untitled),
    ] {
        assert!(
            row.size.height <= gpui::px(32.),
            "{name} should fit on one line, got height {:?}",
            row.size.height
        );
        assert!(
            (row.size.height - short.size.height).abs() <= gpui::px(1.),
            "{name} height {:?} should match single-line row {:?}",
            row.size.height,
            short.size.height
        );
        assert!(
            row.right() <= popover.right(),
            "{name} right {:?} overflowed popover {:?}",
            row.right(),
            popover.right()
        );
    }
}

#[gpui::test]
fn cmd_clicking_popover_shortcuts_stages_lines_without_sending_or_closing(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, with_commands(), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-stage-hint").is_some());

    // Cmd/Ctrl-clicking the second shortcut stages it with a trailing newline,
    // keeps the popover open, marks the row, and leaves list order stable so
    // further clicks do not hit shifted rows.
    click_with(cx, "chat-shortcut-1", crate::keymap::secondary_key());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_some());
    assert!(cx.debug_bounds("chat-shortcut-staged-1").is_some());
    let ids_and_uses = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            Store::current(cx)
                .shortcuts
                .iter()
                .map(|shortcut| (shortcut.id.clone(), shortcut.uses))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        ids_and_uses(cx),
        [("a".into(), 0), ("b".into(), 0)],
        "use counts stay deferred while the popover remains open"
    );

    // Stage the first shortcut as well, then close with Escape and send.
    click_with(cx, "chat-shortcut-0", crate::keymap::secondary_key());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_some());
    assert!(cx.debug_bounds("chat-shortcut-staged-0").is_some());
    assert!(cx.debug_bounds("chat-shortcut-staged-1").is_some());

    cx.simulate_keystrokes("escape");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_none());
    assert_eq!(
        ids_and_uses(cx),
        [("a".into(), 1), ("b".into(), 1)],
        "closing the popover flushes deferred uses"
    );

    cx.simulate_keystrokes("enter");
    assert_eq!(
        next_command(&mut stream),
        prompt("Explain what you changed\nPlease continue\n")
    );
}

#[gpui::test]
fn cmd_click_then_plain_click_joins_last_shortcut_and_closes(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, with_commands(), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);

    click_with(cx, "chat-shortcut-0", crate::keymap::secondary_key());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_some());

    click(cx, "chat-shortcut-1");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_none());

    cx.simulate_keystrokes("enter");
    assert_eq!(
        next_command(&mut stream),
        prompt("Please continue\nExplain what you changed")
    );
}

#[gpui::test]
fn cmd_click_then_send_button_sends_and_closes_popover(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, with_commands(), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);

    click_with(cx, "chat-shortcut-0", crate::keymap::secondary_key());
    click_with(cx, "chat-shortcut-1", crate::keymap::secondary_key());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_some());

    click(cx, "chat-send");
    assert_eq!(
        next_command(&mut stream),
        prompt("Please continue\nExplain what you changed\n")
    );
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_none());
    let uses: Vec<_> = cx.update(|_, cx| {
        Store::current(cx)
            .shortcuts
            .iter()
            .map(|shortcut| (shortcut.id.clone(), shortcut.uses))
            .collect()
    });
    assert_eq!(uses, [("b".into(), 1), ("a".into(), 1)]);
}

#[gpui::test]
fn cmd_enter_in_popover_search_stages_and_clears_search(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, with_commands(), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);

    cx.simulate_input("explain");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcut-1").is_none());

    cx.simulate_keystrokes(stage_enter_keystroke());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_some());
    // Search cleared so every shortcut is visible again for the next pick.
    assert!(cx.debug_bounds("chat-shortcut-0").is_some());
    assert!(cx.debug_bounds("chat-shortcut-1").is_some());

    cx.simulate_input("carry");
    poll(&view, &program, cx);
    cx.simulate_keystrokes("enter");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_none());

    cx.simulate_keystrokes("enter");
    assert_eq!(
        next_command(&mut stream),
        prompt("Explain what you changed\nPlease continue")
    );
}

#[gpui::test]
fn cmd_clicking_a_slash_shortcut_stages_it_with_newline_without_sending(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, with_commands(), cx);
    cx.simulate_input("/");
    poll(&view, &program, cx);

    click_with(
        cx,
        "chat-shortcut-completion-0",
        crate::keymap::secondary_key(),
    );
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-completions").is_none());

    cx.simulate_input("Also check tests");
    cx.simulate_keystrokes("enter");
    assert_eq!(
        next_command(&mut stream),
        prompt("Please continue\nAlso check tests")
    );
}

#[gpui::test]
fn connection_drop_flushes_staged_shortcut_uses_and_clears_checks(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let stream = attach_with(&view, &program, with_commands(), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);

    click_with(cx, "chat-shortcut-1", crate::keymap::secondary_key());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_some());
    assert!(cx.debug_bounds("chat-shortcut-staged-1").is_some());

    // Dropping the link runs ChatPane::fail, which closes the popover and
    // flushes deferred uses on the next poll so checks do not stick around.
    drop(stream);
    wait_until(|| {
        poll(&view, &program, cx);
        cx.debug_bounds("chat-shortcuts-popover").is_none()
    });
    let uses: Vec<_> = cx.update(|_, cx| {
        Store::current(cx)
            .shortcuts
            .iter()
            .map(|shortcut| (shortcut.id.clone(), shortcut.uses))
            .collect()
    });
    assert_eq!(uses, [("b".into(), 1), ("a".into(), 0)]);

    // Reopening the popover starts with clean checkmarks while keeping the draft.
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-shortcuts-popover").is_some());
    assert!(cx.debug_bounds("chat-shortcut-staged-0").is_none());
    assert!(cx.debug_bounds("chat-shortcut-staged-1").is_none());
}

fn with_skills() -> ServerMessage {
    let mut snapshot = with_commands();
    if let ServerMessage::Snapshot { transcript, .. } = &mut snapshot {
        transcript.commands.push(SlashCommand {
            name: "compact".into(),
            description: "Summarize history".into(),
            hint: None,
        });
        for (name, description) in [
            ("feature-screencast", "Record a walkthrough"),
            ("code-audit", "Find regressions"),
            ("release-notes", "Draft a changelog"),
        ] {
            transcript.commands.push(SlashCommand {
                name: format!("skill:{name}"),
                description: description.into(),
                hint: Some("[task]".into()),
            });
        }
    }
    snapshot
}

#[gpui::test]
fn narrow_palette_browses_skills_and_preserves_files_and_draft(cx: &mut TestAppContext) {
    hold_shortcuts(cx);
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| view.config.chat.max_width = 320);
    let program = Program::new();
    let _stream = attach_with(&view, &program, with_skills(), cx);
    cx.simulate_resize(gpui::size(gpui::px(660.), gpui::px(860.)));
    cx.run_until_parked();
    selection::acknowledge_size(&view, cx);
    poll(&view, &program, cx);
    cx.simulate_input("résumé");
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    click(cx, "chat-attach-files");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.multiple && options.files);
        Some(vec!["notes.md".into()])
    });
    cx.run_until_parked();
    poll(&view, &program, cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    let panel = cx.debug_bounds("chat-shortcuts-popover").unwrap();
    assert!(panel.size.width <= gpui::px(320.), "{panel:?}");
    assert!(panel.contains(&cx.debug_bounds("chat-all-skills").unwrap().center()));
    assert!(cx.debug_bounds("chat-skill-2").is_none());
    click(cx, "chat-all-skills");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-skill-2").is_some());
    click(cx, "chat-shortcuts-palette-back");
    poll(&view, &program, cx);
    click(cx, "chat-all-skills");
    poll(&view, &program, cx);
    cx.simulate_keystrokes("down down up tab");
    poll(&view, &program, cx);
    assert_eq!(draft(&view, cx), "/skill:code-audit résumé");
    assert!(cx.debug_bounds("chat-attachment-0").is_some());
    cx.simulate_input("!");
    assert_eq!(draft(&view, cx), "/skill:code-audit résumé!");
}

#[gpui::test]
fn slash_navigation_dismisses_then_replaces_only_the_query(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, with_skills(), cx);
    cx.simulate_input("/");
    poll(&view, &program, cx);
    cx.simulate_keystrokes("down escape");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-completions").is_none());
    assert_eq!(draft(&view, cx), "/");
    cx.simulate_input("skill:");
    poll(&view, &program, cx);
    cx.simulate_keystrokes("down enter");
    assert_eq!(draft(&view, cx), "/skill:code-audit ");
}

#[gpui::test]
fn standalone_codex_commands_keep_drafts_and_attachments(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut snapshot = with_skills();
    if let ServerMessage::Snapshot { transcript, .. } = &mut snapshot {
        transcript.agent = "Codex".into();
    }
    let _stream = attach_with(&view, &program, snapshot, cx);
    cx.simulate_input("Explain this");
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    click(cx, "chat-completion-0");
    cx.simulate_keystrokes("enter escape");
    poll(&view, &program, cx);
    assert_eq!(draft(&view, cx), "Explain this");

    let field = view.read_with(cx, |v, _| {
        v.chats.pane("w1:p1").unwrap().composer.clone().unwrap()
    });
    field.update(cx, |field, cx| field.clear(cx));
    cx.simulate_input("/co");
    poll(&view, &program, cx);
    cx.simulate_keystrokes("tab");
    assert_eq!(draft(&view, cx), "/compact ");
    field.update(cx, |field, cx| field.clear(cx));
    view.update(cx, |v, _| {
        v.chats
            .pane_mut("w1:p1")
            .unwrap()
            .attachments
            .push("notes.md".into());
    });
    cx.simulate_input("/rev");
    poll(&view, &program, cx);
    cx.simulate_keystrokes("tab");
    assert_eq!(draft(&view, cx), "/rev");
    assert!(cx.debug_bounds("chat-attachment-0").is_some());
}

#[gpui::test]
fn busy_commands_wait_and_escape_keeps_the_turn_and_draft(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut snapshot = with_skills();
    if let ServerMessage::Snapshot { transcript, .. } = &mut snapshot {
        transcript.status = Status::Working;
    }
    let _stream = attach_with(&view, &program, snapshot, cx);
    cx.simulate_input("/rev");
    poll(&view, &program, cx);
    click(cx, "chat-completion-0");
    cx.simulate_keystrokes("enter escape");
    poll(&view, &program, cx);
    assert_eq!(draft(&view, cx), "/rev");
    assert!(cx.debug_bounds("chat-completions").is_none());
}

#[gpui::test]
fn keyboard_scrolls_to_offscreen_choices_and_search_resets_selection(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut snapshot = with_commands();
    if let ServerMessage::Snapshot { transcript, .. } = &mut snapshot {
        transcript
            .commands
            .extend((0..30).map(|index| SlashCommand {
                name: format!("task-{index}"),
                hint: None,
                description: format!("Action {index}"),
            }));
    }
    let _stream = attach_with(&view, &program, snapshot, cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    click(cx, "chat-all-commands");
    poll(&view, &program, cx);
    for _ in 0..20 {
        cx.simulate_keystrokes("down");
    }
    poll(&view, &program, cx);
    let panel = cx.debug_bounds("chat-shortcuts-popover").unwrap();
    assert!(panel.contains(&cx.debug_bounds("chat-completion-20").unwrap().center()));
    cx.simulate_input("Action 2");
    poll(&view, &program, cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(draft(&view, cx), "/task-2 ");
}
