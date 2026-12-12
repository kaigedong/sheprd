use super::*;
use crate::{
    browser::{Location, Store, scope},
    core_terminals::{Purpose, panes::Panes},
};
use sheprd_backend::{RunState, TerminalBackend, TerminalId, TerminalInfo};
use std::path::Path;

#[gpui::test]
fn new_space_opens_only_the_briefed_chat_and_preserves_focus(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    let shown = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.snapshot = None;
            view.live.missing_installation = true;
            view.core_terminals.pause_spawns_for_test();
            view.config.features.acp_chats = true;
            view.chats.program = crate::chat::Program::Found("/opt/sheprd-acp".into());
            view.chats.program_briefs = true;
            let terminal = TerminalId::new("t1").unwrap();
            let location = Location::core_terminal(Panes::single(terminal.clone()), false);
            let id = view
                .open_kept_workspace(Some("Original"), folder, location, window, cx)
                .unwrap();
            let tab = view.core_terminals.tab_of(&terminal).unwrap();
            view.core_terminals
                .place_for_test(tab, scope(&view.endpoints[0]), &id);
            id
        })
    });
    let caller = Caller {
        terminal_id: Some("t1".into()),
        ..Caller::default()
    };
    let brief = Brief::write("Review mobile changes", None).unwrap();
    let token = brief.endpoint.to_string();
    let file = brief.program_file();
    let started = cx.cx.update(|cx| {
        start_new(
            &caller,
            Some("codex".into()),
            Destination::Space("Mobile review".into()),
            Some(brief),
            cx,
        )
    });
    let Started::Opening(opening) = started else {
        panic!("expected a pending chat space");
    };
    cx.cx.update(|cx| assert!(opening.poll(cx).is_none()));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert_eq!(view.kept_in_front(), Some(shown.as_str()));
            assert!(view.chats.brief.is_none());
            let (purpose, spawn) = view.core_terminals.last_wanted_for_test().unwrap();
            assert!(matches!(purpose, Purpose::Tab { focus: false, workspace, .. } if workspace != &shown));
            assert_eq!(spawn.cwd.as_deref(), Some(folder));
            assert_eq!(spawn.argv.first().map(String::as_str), Some("/opt/sheprd-acp"));
            assert_eq!(spawn.argv.last().map(String::as_str), Some("codex"));
            assert!(spawn.argv.contains(&file));
            assert_eq!(spawn.labels.get(sheprd_chat_protocol::TOKEN), Some(&token));
            let info = TerminalInfo {
                id: TerminalId::new("t2").unwrap(),
                name: None,
                title: None,
                cwd: spawn.cwd.clone(),
                foreground: None,
                reporter: None,
                state: RunState::Running,
                agent: sheprd_client::protocol::AgentStatus::Unknown,
                labels: spawn.labels.clone(),
            };
            view.finish_wanted_for_test(Ok(info), window, cx);
            assert!(view.core_terminals.last_wanted_for_test().is_none());
        })
    });
    let response = cx.cx.update(|cx| opening.poll(cx).unwrap());
    let Response::Chat {
        reply: Reply::Space { space },
    } = response
    else {
        panic!("expected the chat space, got {response:?}");
    };
    assert_eq!(space.pane.as_deref(), Some("core:t2"));
    assert_eq!(space.backend, TerminalBackend::Core);
    assert_eq!(space.label, "Mobile review");
    assert_ne!(space.workspace, shown);
    view.update(cx, |view, cx| {
        assert_eq!(view.kept_in_front(), Some(shown.as_str()));
        let scope = scope(&view.endpoints[0]);
        let store = cx.global::<Store>();
        assert_eq!(store.in_workspace(&scope, &space.workspace).count(), 1);
        assert_eq!(store.in_workspace(&scope, &shown).count(), 1);
    });

    // A provider refusal after queueing must not leave a fallback terminal.
    let failed = cx.cx.update(|cx| {
        start_new(
            &caller,
            Some("codex".into()),
            Destination::Space("Failed".into()),
            None,
            cx,
        )
    });
    let Started::Opening(opening) = failed else {
        panic!("expected another pending space");
    };
    let doomed = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let (Purpose::Tab { workspace, .. }, _) =
                view.core_terminals.last_wanted_for_test().unwrap()
            else {
                panic!("expected tab");
            };
            let id = workspace.clone();
            view.finish_wanted_for_test(Err(sheprd_core_client::Error::Busy), window, cx);
            assert!(view.core_terminals.last_wanted_for_test().is_none());
            id
        })
    });
    let response = cx.cx.update(|cx| opening.poll(cx).unwrap());
    assert_eq!(code(&response), Some(ErrorCode::Failed));
    view.update(cx, |view, _| {
        assert!(!view.is_kept_workspace(&doomed));
        assert_eq!(view.kept_in_front(), Some(shown.as_str()));
    });
}

#[gpui::test]
fn failed_launch_forgets_its_space_after_the_caller_stops_waiting(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let shown = view.update(cx, |view, cx| {
        view.live.snapshot = None;
        view.live.missing_installation = true;
        view.core_terminals.pause_spawns_for_test();
        view.config.features.acp_chats = true;
        view.chats.program = crate::chat::Program::Found("/opt/sheprd-acp".into());
        let scope = scope(&view.endpoints[0]);
        let id = view
            .keep_workspace_in(&scope, Some("Original"), Some(Path::new("/src")), cx)
            .unwrap();
        view.focus_kept_workspace(&id, cx);
        id
    });
    let started = cx.cx.update(|cx| {
        start_new(
            &Caller::default(),
            Some("codex".into()),
            Destination::Space("Abandoned".into()),
            None,
            cx,
        )
    });
    let Started::Opening(opening) = started else {
        panic!("expected a pending chat space");
    };
    // The caller hangs up or times out: its watch, and so its wait, is dropped.
    drop(opening);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let (Purpose::Tab { workspace, .. }, _) =
                view.core_terminals.last_wanted_for_test().unwrap()
            else {
                panic!("expected tab");
            };
            let doomed = workspace.clone();
            assert!(view.is_kept_workspace(&doomed));
            view.finish_wanted_for_test(Err(sheprd_core_client::Error::Busy), window, cx);
            assert!(view.core_terminals.last_wanted_for_test().is_none());
            assert!(!view.is_kept_workspace(&doomed));
            assert_eq!(view.kept_in_front(), Some(shown.as_str()));
        })
    });
}

#[gpui::test]
fn refused_new_space_never_leaves_a_shell_or_empty_space(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let count = view.update(cx, |view, cx| {
        view.config.features.acp_chats = false;
        view.core_terminals.pause_spawns_for_test();
        let scope = scope(&view.endpoints[0]);
        let id = view
            .keep_workspace_in(&scope, Some("Original"), Some(Path::new("/src")), cx)
            .unwrap();
        view.focus_kept_workspace(&id, cx);
        cx.global::<Store>().kept_workspaces(&scope).count()
    });
    for (label, expected) in [
        ("  ", ErrorCode::InvalidRequest),
        ("Review", ErrorCode::Unsupported),
    ] {
        let response = cx.cx.update(|cx| {
            start_new(
                &Caller::default(),
                Some("codex".into()),
                Destination::Space(label.into()),
                None,
                cx,
            )
            .answer(cx)
        });
        assert_eq!(code(&response), Some(expected));
    }
    view.update(cx, |view, cx| {
        assert!(view.core_terminals.last_wanted_for_test().is_none());
        let scope = scope(&view.endpoints[0]);
        assert_eq!(cx.global::<Store>().kept_workspaces(&scope).count(), count);
    });
}
