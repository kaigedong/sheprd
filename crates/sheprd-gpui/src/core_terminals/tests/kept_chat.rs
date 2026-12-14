//! A kept workspace made for a new worktree that opens as a chat: only the
//! chat starts, falling back to a shell only when the chat is refused or
//! fails to start on an empty workspace.

use super::kept_workspaces::{core_tab, window};
use crate::{
    browser::{Store, scope},
    core_terminals::{Host, Purpose},
    worktree_landing::Landing,
};
use gpui::TestAppContext;
use sheprd_backend::{TerminalBackend, WorktreeBackend};
use sheprd_chat_protocol::Agent;
use std::path::Path;

#[gpui::test]
fn a_new_chat_workspace_starts_only_the_chat(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.config.features.acp_chats = true;
            view.chats.program = crate::chat::Program::Found("/opt/herdr-acp".into());
            view.new_kept_chat_workspace(Agent::Claude, Some("api"), "/src/api".into(), cx)
                .unwrap();
            let wanted: Vec<_> = view
                .core_terminals
                .wanted
                .iter()
                .map(|wanted| &wanted.spawn)
                .collect();
            assert_eq!(
                wanted.len(),
                1,
                "no extra shell beside the chat: {wanted:?}"
            );
            assert_eq!(
                wanted[0].argv.first().map(String::as_str),
                Some("/opt/herdr-acp")
            );
            assert_eq!(wanted[0].cwd.as_deref(), Some(Path::new("/src/api")));
        })
    });
}

#[gpui::test]
fn a_refused_chat_leaves_the_shell(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.config.features.acp_chats = false;
            assert!(matches!(
                view.new_kept_chat_workspace(Agent::Claude, Some("api"), "/src/api".into(), cx),
                Err(crate::chat::StartError::Disabled)
            ));
            let wanted: Vec<_> = view
                .core_terminals
                .wanted
                .iter()
                .map(|wanted| &wanted.spawn)
                .collect();
            assert_eq!(wanted.len(), 1);
            assert!(wanted[0].argv.is_empty());
        })
    });
}

#[gpui::test]
fn worktree_backend_herdr_2_chat_starts_only_the_chat(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.features.acp_chats = true;
            view.chats.program = crate::chat::Program::Found("/opt/sheprd-acp".into());
            assert!(view.land_worktree_backend(
                WorktreeBackend::CORE,
                Some(Landing::Chat(Agent::Claude)),
                Some("api".into()),
                "/src/api".into(),
                None,
                window,
                cx
            ));
            assert_eq!(
                view.core_terminals.wanted.len(),
                1,
                "only the ACP chat should start, not an extra shell"
            );
            let wanted = view.core_terminals.wanted.back().unwrap();
            assert_eq!(wanted.backend, TerminalBackend::Core);
            assert_eq!(wanted.spawn.cwd.as_deref(), Some(Path::new("/src/api")));
            assert_eq!(
                wanted.spawn.argv.first().map(String::as_str),
                Some("/opt/sheprd-acp")
            );
            assert_eq!(wanted.spawn.argv.last().map(String::as_str), Some("claude"));
        });
    });
}

#[gpui::test]
fn worktree_backend_herdr_2_refused_chat_falls_back_to_a_shell(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.features.acp_chats = false;
            assert!(!view.land_worktree_backend(
                WorktreeBackend::CORE,
                Some(Landing::Chat(Agent::Claude)),
                Some("api".into()),
                "/src/api".into(),
                None,
                window,
                cx
            ));
            assert!(view.local_error.is_some());
            assert!(view.kept_workspace_at(Path::new("/src/api")).is_some());
            assert_eq!(view.core_terminals.wanted.len(), 1);
            let wanted = view.core_terminals.wanted.back().unwrap();
            assert_eq!(wanted.backend, TerminalBackend::Core);
            assert!(wanted.spawn.argv.is_empty());
            assert_eq!(wanted.spawn.cwd.as_deref(), Some(Path::new("/src/api")));
        });
    });
}

#[gpui::test]
fn a_chat_that_fails_after_queuing_falls_back_to_a_shell(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let scope = scope(&view.endpoints[0]);
            let workspace = view
                .keep_workspace_in(&scope, Some("api"), Some(Path::new("/src/api")), cx)
                .unwrap();
            let purpose = Purpose::Tab {
                focus: true,
                scope,
                workspace,
                group: None,
            };
            view.core_terminals.start_with_fallback_for_test(
                purpose,
                Host::Local,
                Some((TerminalBackend::Core, Some("/src/api".into()))),
                Err(sheprd_core_client::Error::Refused {
                    method: sheprd_core_client::Method::TerminalRun,
                    kind: Some("spawn_failed".into()),
                    message: "not executable".into(),
                }),
            );
            view.place_started_core_terminal(window, cx);
            assert_eq!(view.core_terminals.wanted.len(), 1);
            let wanted = view.core_terminals.wanted.back().unwrap();
            assert_eq!(wanted.backend, TerminalBackend::Core);
            assert!(wanted.spawn.argv.is_empty());
            assert_eq!(wanted.spawn.cwd.as_deref(), Some(Path::new("/src/api")));
        });
    });
}

#[gpui::test]
fn a_failed_chat_with_an_existing_tab_does_not_open_a_fallback_shell(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let scope = scope(&view.endpoints[0]);
            let workspace = view
                .keep_workspace_in(&scope, Some("api"), Some(Path::new("/src/api")), cx)
                .unwrap();
            Store::update(cx, |store| {
                store.open(scope.clone(), &workspace, Some(core_tab("t1")), None)
            })
            .unwrap();
            let purpose = Purpose::Tab {
                focus: true,
                scope,
                workspace,
                group: None,
            };
            view.core_terminals.start_with_fallback_for_test(
                purpose,
                Host::Local,
                Some((TerminalBackend::Core, Some("/src/api".into()))),
                Err(sheprd_core_client::Error::Refused {
                    method: sheprd_core_client::Method::TerminalRun,
                    kind: Some("spawn_failed".into()),
                    message: "not executable".into(),
                }),
            );
            view.place_started_core_terminal(window, cx);
            assert!(view.core_terminals.wanted.is_empty());
        });
    });
}

#[gpui::test]
fn worktree_backend_tmux_chat_starts_only_the_chat(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals.pause_spawns_for_test();
            view.config.features.acp_chats = true;
            view.chats.program = crate::chat::Program::Found("/opt/sheprd-acp".into());
            assert!(view.land_worktree_backend(
                WorktreeBackend::TMUX,
                Some(Landing::Chat(Agent::Claude)),
                Some("api".into()),
                "/src/api".into(),
                None,
                window,
                cx
            ));
            assert_eq!(
                view.core_terminals.wanted.len(),
                1,
                "only the tmux ACP chat should start, not an extra shell"
            );
            let wanted = view.core_terminals.wanted.back().unwrap();
            assert_eq!(wanted.backend, TerminalBackend::Tmux);
            assert_eq!(wanted.spawn.cwd.as_deref(), Some(Path::new("/src/api")));
            assert_eq!(
                wanted.spawn.argv.first().map(String::as_str),
                Some("/opt/sheprd-acp")
            );
            assert_eq!(wanted.spawn.argv.last().map(String::as_str), Some("claude"));
        });
    });
}

#[gpui::test]
fn worktree_backend_tmux_refused_chat_falls_back_to_a_shell(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals.pause_spawns_for_test();
            view.config.features.acp_chats = false;
            assert!(!view.land_worktree_backend(
                WorktreeBackend::TMUX,
                Some(Landing::Chat(Agent::Claude)),
                Some("api".into()),
                "/src/api".into(),
                None,
                window,
                cx
            ));
            assert!(view.local_error.is_some());
            assert!(view.kept_workspace_at(Path::new("/src/api")).is_some());
            assert_eq!(view.core_terminals.wanted.len(), 1);
            let wanted = view.core_terminals.wanted.back().unwrap();
            assert_eq!(wanted.backend, TerminalBackend::Tmux);
            assert!(wanted.spawn.argv.is_empty());
            assert_eq!(wanted.spawn.cwd.as_deref(), Some(Path::new("/src/api")));
        });
    });
}

#[gpui::test]
fn a_tmux_chat_that_fails_after_queuing_falls_back_to_a_tmux_shell(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals.pause_spawns_for_test();
            let scope = scope(&view.endpoints[0]);
            let workspace = view
                .keep_workspace_in(&scope, Some("api"), Some(Path::new("/src/api")), cx)
                .unwrap();
            let purpose = Purpose::Tab {
                focus: true,
                scope,
                workspace,
                group: None,
            };
            view.core_terminals.start_with_fallback_for_test(
                purpose,
                Host::Local,
                Some((TerminalBackend::Tmux, Some("/src/api".into()))),
                Err(sheprd_core_client::Error::Refused {
                    method: sheprd_core_client::Method::TerminalRun,
                    kind: Some("spawn_failed".into()),
                    message: "not executable".into(),
                }),
            );
            view.place_started_core_terminal(window, cx);
            assert_eq!(view.core_terminals.wanted.len(), 1);
            let wanted = view.core_terminals.wanted.back().unwrap();
            assert_eq!(wanted.backend, TerminalBackend::Tmux);
            assert!(wanted.spawn.argv.is_empty());
            assert_eq!(wanted.spawn.cwd.as_deref(), Some(Path::new("/src/api")));
        });
    });
}

#[gpui::test]
fn worktree_backend_routes_the_t3_thread_into_the_created_checkout(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.features.acp_chats = true;
            view.config.terminal_backend = TerminalBackend::Herdr;
            view.chats.program = crate::chat::Program::Found("/opt/sheprd-acp".into());
            assert!(view.land_worktree_backend(
                WorktreeBackend::T3,
                None,
                None,
                "/src/test".into(),
                None,
                window,
                cx
            ));
            let wanted = view.core_terminals.wanted.back().unwrap();
            assert_eq!(wanted.backend, TerminalBackend::Core);
            assert_eq!(wanted.spawn.cwd.as_deref(), Some(Path::new("/src/test")));
            assert_eq!(
                &wanted.spawn.argv[..4],
                ["/opt/sheprd-acp", "t3", "--new", "--token-file"]
            );
            assert_eq!(wanted.spawn.argv[5], "--endpoint");
            assert_eq!(
                wanted.spawn.labels.get(sheprd_chat_protocol::TOKEN),
                wanted.spawn.argv.get(6)
            );
            assert_eq!(view.config.terminal_backend, TerminalBackend::Herdr);
        });
    });
}

#[gpui::test]
fn a_background_chat_in_an_unfocused_workspace_is_discovered_without_changing_focus(
    cx: &mut TestAppContext,
) {
    let (view, cx) = window(cx, false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let scope = scope(&view.endpoints[0]);
            let shown = view
                .keep_workspace_in(&scope, Some("shown"), Some(Path::new("/src/shown")), cx)
                .unwrap();
            let other = view
                .keep_workspace_in(&scope, Some("other"), Some(Path::new("/src/other")), cx)
                .unwrap();
            assert!(view.focus_kept_workspace(&shown, cx));
            assert_eq!(view.kept_in_front(), Some(shown.as_str()));

            let endpoint = sheprd_chat_protocol::EndpointId::random();
            let info = sheprd_backend::TerminalInfo {
                agent: sheprd_backend::AgentStatus::Unknown,
                cwd: Some("/src/other".into()),
                foreground: Some(sheprd_backend::Process {
                    name: "sheprd-acp".into(),
                    pid: 42,
                    argv: vec!["sheprd-acp".into()],
                }),
                id: sheprd_backend::TerminalId::new("t-bg-chat").unwrap(),
                labels: std::collections::BTreeMap::from([(
                    sheprd_chat_protocol::TOKEN.to_owned(),
                    endpoint.to_string(),
                )]),
                name: None,
                reporter: None,
                state: sheprd_backend::RunState::Running,
                title: None,
            };
            let purpose = Purpose::Tab {
                focus: false,
                scope: scope.clone(),
                workspace: other.clone(),
                group: None,
            };
            view.core_terminals
                .start_with_fallback_for_test(purpose, Host::Local, None, Ok(info));
            view.place_started_core_terminal(window, cx);

            // Focus must remain on the originally shown workspace.
            assert_eq!(view.kept_in_front(), Some(shown.as_str()));
            // Chat discovery must still find the unfocused background chat.
            let found = view
                .core_terminals
                .routed_chat_terminals()
                .any(|(_, info)| {
                    info.labels
                        .get(sheprd_chat_protocol::TOKEN)
                        .is_some_and(|token| token == &endpoint.to_string())
                });
            assert!(
                found,
                "expected background chat endpoint {endpoint} to be routed"
            );
        });
    });
}

#[gpui::test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn dispatched_worktree_chat_opens_only_acp_with_the_first_prompt(cx: &mut TestAppContext) {
    use crate::{
        dispatch::{Dispatched, Job},
        worktree_landing::{Launch, Picker},
    };
    let (view, cx) = window(cx, false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.features.acp_chats = true;
            view.chats.program = crate::chat::Program::Found("/opt/sheprd-acp".into());
            view.chats.program_briefs = true;
            let endpoint = &mut view.endpoints[0];
            endpoint.connection.target = sheprd_client::ConnectTarget::Local;
            let host = crate::teleport::host_for(&endpoint.connection.target).unwrap();
            let mut job = Job::finished(
                "Here",
                "api",
                Ok(Dispatched::Kept {
                    endpoint_id: endpoint.id.clone(),
                    host_identity: host.identity(),
                    path: "/src/api-lane".into(),
                    label: Some("Lane".into()),
                    checkout: None,
                }),
            );
            let mut picker = Picker::new(host, Landing::Chat(Agent::Codex), true);
            picker.prompt = Some("Fix login\nTest it".into());
            job.launch = Some(Launch::new(&picker));
            job.worktree_backend = Some(WorktreeBackend::CORE);
            view.dispatch_job = Some(job);
            view.poll_dispatch(window, cx);
        });
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let wanted = &view.core_terminals.wanted;
        assert_eq!(wanted.len(), 1, "{:?}", view.local_error);
        let spawn = &wanted[0].spawn;
        assert_eq!(spawn.cwd.as_deref(), Some(Path::new("/src/api-lane")));
        assert_eq!(spawn.argv.first().unwrap(), "/opt/sheprd-acp");
        assert_eq!(spawn.argv.last().unwrap(), "codex");
        let file = &spawn
            .argv
            .windows(2)
            .find(|pair| pair[0] == "--brief-file")
            .unwrap()[1];
        let text = std::fs::read_to_string(file).unwrap();
        std::fs::remove_file(file).unwrap();
        assert_eq!(text, "Fix login\nTest it");
    });
}
