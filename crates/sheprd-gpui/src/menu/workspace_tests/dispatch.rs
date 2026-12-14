use super::*;

/// A window on a scriptable local daemon showing `snapshot(7)`, with a
/// second connected host, "Box", that has the same repository open.
fn two_hosts(view: &mut SheprdWindow) {
    let snapshot = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
    snapshot.workspaces = sidebar::layout_tests::snapshot(7).workspaces;
    view.live.status = crate::state::ConnectionStatus::Connected;
    // A verified local peer: only its snapshot speaks for this computer's
    // checkouts and load.
    view.live.local_daemon_peer = true;
    view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Local;
    add_host(view, "box", "Box");
}

/// A connected SSH host showing the window's own snapshot.
fn add_host(view: &mut SheprdWindow, name: &str, label: &str) {
    let mut remote = crate::endpoint::Endpoint::new(
        format!("ssh:{name}"),
        label.into(),
        sheprd_client::ConnectTarget::Ssh {
            target: format!("nobody@{name}.invalid"),
            session: "default".into(),
        },
        true,
    );
    remote.live = view.live.clone();
    view.endpoints.push(remote);
}

// Only POSIX clients can script another host, so only they dispatch.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn dispatched(view: &SheprdWindow) -> Option<String> {
    view.menu
        .dispatch
        .as_ref()?
        .dispatched()
        .map(|host| host.endpoint_id.clone())
}

#[gpui::test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn the_herdr_choice_tracks_the_destination(cx: &mut gpui::TestAppContext) {
    use crate::menu::worktree_backend::{Backend, installed::Probe};
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            two_hosts(view);
            view.config.features.acp_chats = true;
            view.open_workspace_menu("w3", Default::default(), window, cx);
            view.open_workspace_dialog(WorkspaceAction::NewWorktree, window, cx);
            let form = view.menu.worktree.as_mut().unwrap();
            form.backend = Some(Backend::HERDR);
            form.backend_probe = Some(Probe::fixture(sheprd_client::ConnectTarget::Local, false));
            assert!(view.dialog_backends().eq([Backend::HERDR]));
            assert_eq!(view.worktree_backend(), Backend::HERDR);
            view.live.missing_installation = true;
            assert!(!view.worktree_backend_available());
            view.menu.dispatch.as_mut().unwrap().choose("ssh:box");
            // The previous host's result must not apply during the next check.
            assert!(!view.worktree_backend_available());
            let target = view.endpoints.last().unwrap().connection.target.clone();
            view.menu.worktree.as_mut().unwrap().backend_probe = Some(Probe::fixture(target, true));
            assert!(view.dialog_backends().eq([Backend::CORE]));
            assert_eq!(view.worktree_backend(), Backend::CORE);
            assert!(view.worktree_backend_hint().is_none());
        });
    });
}

#[gpui::test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn the_new_worktree_dialog_offers_other_hosts_and_keeps_this_one(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            two_hosts(view);
            view.open_workspace_menu("w3", Default::default(), window, cx);
            view.open_workspace_dialog(WorkspaceAction::NewWorktree, window, cx);
            let picker = view.menu.dispatch.as_ref().unwrap();
            assert_eq!(picker.best().count(), 2);
            assert_eq!(dispatched(view), None, "this host stays chosen");
            assert_eq!(view.dispatch_choice(WorkspaceAction::NewWorktree), None);
        })
    });
    cx.run_until_parked();
    let local = cx.debug_bounds("dispatch-tile-local").unwrap();
    let remote = cx.debug_bounds("dispatch-tile-ssh:box").unwrap();
    let panel = cx.debug_bounds("menu-panel").unwrap();
    assert!(panel.contains(&local.origin) && panel.contains(&remote.origin));
    // The form's narrow right column lists one host per line.
    assert_eq!(local.left(), remote.left(), "hosts share a column");
    assert!(local.bottom() <= remote.top(), "one host per line");
    assert!(
        cx.debug_bounds("dispatch-other").is_none(),
        "no field without hosts beyond the tiles"
    );
    cx.simulate_click(remote.center(), gpui::Modifiers::none());
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(dispatched(view).as_deref(), Some("ssh:box"));
        assert_eq!(
            view.dispatch_choice(WorkspaceAction::NewWorktree),
            Some(crate::dispatch::Target::Host("ssh:box".into()))
        );
    });
    cx.simulate_click(local.center(), gpui::Modifiers::none());
    cx.update(|_, cx| assert_eq!(dispatched(view.read(cx)), None));
}

#[gpui::test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn hosts_beyond_the_tiles_open_from_the_other_field(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            two_hosts(view);
            for name in ["c", "d", "e"] {
                add_host(view, name, name);
            }
            view.open_workspace_menu("w3", Default::default(), window, cx);
            view.open_workspace_dialog(WorkspaceAction::NewWorktree, window, cx);
            let picker = view.menu.dispatch.as_ref().unwrap();
            assert_eq!(picker.best().count(), 3);
            assert_eq!(picker.rest().count(), 2);
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("dispatch-list").is_none());
    let other = cx.debug_bounds("dispatch-other").unwrap();
    cx.simulate_click(other.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let list = cx.debug_bounds("dispatch-list").unwrap();
    let panel = cx.debug_bounds("menu-panel").unwrap();
    assert!(panel.contains(&list.origin));
    // Unsampled, hosts rank by name after this one: d and e are listed.
    let last = cx.update(|_, cx| {
        let picker = view.read(cx).menu.dispatch.as_ref().unwrap();
        picker.rest().last().unwrap().endpoint_id.clone()
    });
    assert_eq!(last, "ssh:e");
    let row = cx.debug_bounds("dispatch-row-ssh:e").unwrap();
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(dispatched(view), Some(last.clone()));
        assert_eq!(view.menu.dispatch.as_ref().unwrap().open(), None);
    });
    assert!(
        cx.debug_bounds("dispatch-list").is_none(),
        "choosing closes the list"
    );
}

#[gpui::test]
fn one_host_or_an_unscriptable_one_offers_no_picker(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            two_hosts(view);
            view.endpoints.truncate(1);
            view.open_workspace_menu("w3", Default::default(), window, cx);
            view.open_workspace_dialog(WorkspaceAction::NewWorktree, window, cx);
            assert!(view.menu.dispatch.is_none());
            view.dismiss_menu(window, cx);
            two_hosts(view);
            view.endpoints.truncate(2);
            // A custom socket's commit could not be shipped anywhere.
            view.endpoints[0].connection.target =
                sheprd_client::ConnectTarget::Socket("/tmp/herdr.sock".into());
            view.open_workspace_menu("w3", Default::default(), window, cx);
            view.open_workspace_dialog(WorkspaceAction::NewWorktree, window, cx);
            assert!(view.menu.dispatch.is_none());
        })
    });
}

#[gpui::test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn a_second_dispatch_waits_for_the_first(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            two_hosts(view);
            view.open_workspace_menu("w3", Default::default(), window, cx);
            view.open_workspace_dialog(WorkspaceAction::NewWorktree, window, cx);
            view.menu.dispatch.as_mut().unwrap().choose("ssh:box");
            view.menu.input = Some(DialogInput::new("bad branch name".into()));
            assert!(matches!(
                view.submit_dispatch(
                    WorkspaceAction::NewWorktree,
                    &crate::dispatch::Target::Host("ssh:box".into()),
                    None
                ),
                Err(crate::Error::InvalidBranchName)
            ));
            assert!(view.dispatch_job.is_none(), "nothing starts on a bad name");
            assert!(matches!(
                view.submit_dispatch(
                    WorkspaceAction::NewWorktree,
                    &crate::dispatch::Target::Host("ssh:gone".into()),
                    None
                ),
                Err(crate::Error::Dispatch(crate::dispatch::Error::HostUnavailable(host))) if host == "ssh:gone"
            ));
        })
    });
}

fn setup_for(endpoint: &str, workspace: &str, now: std::time::Instant) -> crate::dispatch::Setup {
    crate::dispatch::Setup::new(
        endpoint.into(),
        workspace.into(),
        "agent-launcher".into(),
        crate::teleport::NewCheckout {
            repo_key: "/repo/.git".into(),
            path: "/nonexistent/herdr-dispatch-test".into(),
            root: None,
        },
        now,
    )
}

/// A worktree made elsewhere runs its setup once the window shows its host
/// and workspace, as one made here does, and gives up rather than wait.
#[gpui::test]
fn a_dispatched_worktree_sets_up_once_its_host_is_shown(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            two_hosts(view);
            let now = std::time::Instant::now();
            // Box is not the host shown, and w-new is not listed: both wait.
            view.queue_dispatch_setup(setup_for("ssh:box", "w3", now), cx);
            view.queue_dispatch_setup(setup_for(crate::endpoint::LOCAL, "w-new", now), cx);
            view.poll_dispatch_setup(now, cx);
            assert_eq!(view.dispatch_setups.len(), 2);
            assert!(view.worktree_script.is_none());
            // A later one that is ready starts without dropping those waiting.
            view.queue_dispatch_setup(setup_for(crate::endpoint::LOCAL, "w3", now), cx);
            view.poll_dispatch_setup(now, cx);
            assert!(view.worktree_script.is_some());
            assert_eq!(view.dispatch_setups.len(), 2, "earlier setups keep waiting");
            assert!(view.flash.is_none());
            // Hosts never shown are given up on, with a word.
            view.worktree_script = None;
            view.poll_dispatch_setup(now + std::time::Duration::from_secs(121), cx);
            assert!(view.dispatch_setups.is_empty());
            assert!(view.worktree_script.is_none());
            assert!(view.flash.is_some());
        })
    });
}

#[gpui::test]
fn waiting_setups_are_bounded(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let now = std::time::Instant::now();
            for _ in 0..8 {
                view.queue_dispatch_setup(setup_for("ssh:box", "w3", now), cx);
            }
            assert!(view.flash.is_none());
            view.queue_dispatch_setup(setup_for("ssh:box", "w4", now), cx);
            assert_eq!(view.dispatch_setups.len(), 8);
            assert_eq!(view.dispatch_setups.back().unwrap().workspace_id, "w4");
            assert!(
                view.flash.is_some(),
                "the oldest is given up on, with a word"
            );
        })
    });
}

#[gpui::test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn dispatched_worktree_chat_follows_the_destination_and_keeps_the_prompt(
    cx: &mut gpui::TestAppContext,
) {
    use crate::{
        embed::NewWorktreeEdit,
        menu::worktree_backend::{Backend, installed::Probe},
        worktree_landing::{Landing, Remembered},
    };
    use sheprd_chat_protocol::Agent;
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            two_hosts(view);
            view.hosted = true;
            view.luau_new_worktree = true;
            view.config.features.acp_chats = true;
            view.chats.program = crate::chat::Program::Found("/opt/sheprd-acp".into());
            view.chats
                .agents
                .record(&view.endpoints[0].id, vec![Agent::Claude, Agent::Codex]);
            view.chats.agents.record("ssh:box", vec![Agent::Codex]);
            let chosen = Landing::Chat(Agent::Codex);
            Remembered::record(chosen, cx);
            view.open_workspace_menu("w3", Default::default(), window, cx);
            view.open_workspace_dialog(WorkspaceAction::NewWorktree, window, cx);
            view.hosted_new_worktree_edit(
                NewWorktreeEdit::Prompt(" Fix login\nTest it ".into()),
                window,
                cx,
            );
            view.hosted_new_worktree_edit(NewWorktreeEdit::Host("ssh:box".into()), window, cx);
            let target = view.endpoints.last().unwrap().connection.target.clone();
            let host = crate::teleport::host_for(&target).unwrap();
            view.with_worktree(|view| {
                view.menu.worktree.as_mut().unwrap().backend_probe =
                    Some(Probe::fixture(target, true))
            });
            view.refresh_landing_chats();
            let state = view.hosted_new_worktree();
            let tiles = state["landing"]["chat"]["tiles"].as_array().unwrap();
            assert_eq!(tiles.len(), 1);
            assert_eq!(tiles[0]["key"], "chat-codex");
            assert_eq!(tiles[0]["on"], true);
            assert!(state["prompt"]["unasked"].is_null());
            assert_eq!(view.selected_endpoint, 0);
            // Submit through the real form. Stop at branch validation so
            // this test never starts an SSH worker.
            view.open_keybinds(window, cx);
            assert_eq!(view.menu.page, Some(crate::menu::Page::Keybinds));
            assert_eq!(view.hosted_new_worktree(), state);
            assert_eq!(
                view.worktree_prompt(cx).as_deref(),
                Some("Fix login\nTest it")
            );
            view.with_worktree(|view| {
                view.menu.input = Some(DialogInput::new("invalid branch".into()))
            });
            view.hosted_new_worktree_edit(NewWorktreeEdit::Submit, window, cx);
            assert!(view.menu.error.is_none());
            assert!(view.menu.worktree_error().is_some());
            assert_eq!(view.menu.page, Some(crate::menu::Page::Keybinds));
            assert!(view.dispatch_job.is_none());
            for backend in [Backend::HERDR, Backend::CORE] {
                let launch = view.dispatch_launch(Some(backend), &host).unwrap().unwrap();
                assert_eq!(launch.landing, chosen);
                assert_eq!(launch.prompt.as_deref(), Some("Fix login\nTest it"));
            }
            let local = crate::teleport::host_for(&sheprd_client::ConnectTarget::Local).unwrap();
            assert!(matches!(
                view.dispatch_launch(Some(Backend::CORE), &local),
                Err(crate::Error::StaleWorkspace)
            ));
            assert!(view.dispatch_launch(None, &host).unwrap().is_none());
            assert!(
                view.dispatch_launch(Some(Backend::T3), &host)
                    .unwrap()
                    .is_none()
            );
        })
    });
}

#[gpui::test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn dispatched_worktree_chat_waits_for_its_herdr_1_pane_and_rejects_a_changed_route(
    cx: &mut gpui::TestAppContext,
) {
    use crate::{
        dispatch::{Dispatched, Job},
        teleport::Created,
        worktree_landing::{Landing, Launch, Picker},
    };
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            two_hosts(view);
            let target = &view.endpoints.last().unwrap().connection.target;
            let host = crate::teleport::host_for(target).unwrap();
            let mut picker = Picker::new(
                host,
                Landing::Chat(sheprd_chat_protocol::Agent::Codex),
                true,
            );
            picker.prompt = Some("Test login".into());
            let created = Created {
                endpoint_id: "ssh:box".into(),
                workspace_id: "w3".into(),
                root_pane: Some(crate::teleport::snapshot::CreatedPane {
                    pane_id: "w3-1".into(),
                    terminal_id: Some("terminal-3".into()),
                }),
                checkout: Some(setup_for("ssh:box", "w3", std::time::Instant::now()).checkout),
            };
            let mut job = Job::finished("Box", "app", Ok(Dispatched::Herdr1(created)));
            job.launch = Some(Launch::new(&picker));
            view.dispatch_job = Some(job);
            view.poll_dispatch(window, cx);
            let now = std::time::Instant::now();
            view.poll_dispatch_setup(now, cx);
            let (launch, pane) = view
                .dispatch_setups
                .front()
                .unwrap()
                .agent
                .as_ref()
                .unwrap();
            assert_eq!(launch.landing, picker.chosen);
            assert_eq!(launch.prompt, picker.prompt);
            assert_eq!(pane.pane_id, "w3-1");
            assert_eq!(pane.terminal_id.as_deref(), Some("terminal-3"));
            // Even the same workspace id on a replacement device cannot
            // receive this prompt or start its setup.
            view.selected_endpoint = view.endpoints.len() - 1;
            view.endpoints.last_mut().unwrap().connection.target =
                sheprd_client::ConnectTarget::Local;
            view.poll_dispatch_setup(now, cx);
            assert!(view.dispatch_setups.is_empty());
            assert!(view.worktree_script.is_none());
            assert!(view.local_error.is_some());
        });
    });
}
