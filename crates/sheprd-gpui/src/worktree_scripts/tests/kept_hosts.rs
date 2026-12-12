use super::*;

#[gpui::test]
fn setup_expires_even_when_its_workspace_exists_on_an_unselected_host(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, cx| {
        let scope = crate::browser::scope(&view.endpoints[0]);
        crate::browser::Store::update(cx, |store| {
            store.keep_workspace(&scope, "lane", "/same/path", false)
        })
        .unwrap();
        assert!(
            view.kept_workspace_in(&scope, std::path::Path::new("/same/path"), cx)
                .is_some()
        );
        let mut queued = launch(
            view,
            ScriptKind::Setup,
            Some(std::path::Path::new("/same/path")),
        );
        queued.workspace.clear();
        view.queue_kept_setup(queued);
        view.endpoints.push(crate::endpoint::Endpoint::new(
            "ssh:box".into(),
            "Box".into(),
            sheprd_client::ConnectTarget::Ssh {
                target: "box".into(),
                session: "work".into(),
            },
            true,
        ));
        view.selected_endpoint = 1;
        view.poll_kept_scripts(cx);
        assert_eq!(view.queued_kept_setups().len(), 1);
        view.age_kept_setups();
        view.poll_kept_scripts(cx);
        assert!(view.queued_kept_setups().is_empty());
        assert!(view.worktree_script.is_none());
        assert_eq!(
            view.local_error.as_deref(),
            Some(
                crate::i18n::Localize::localize(&crate::worktree_scripts::Error::SetupExpired)
                    .as_str()
            )
        );
    });
}

#[gpui::test]
fn queued_setup_is_cancelled_when_its_saved_route_is_replaced(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, cx| {
        let mut queued = launch(
            view,
            ScriptKind::Setup,
            Some(std::path::Path::new("/same/path")),
        );
        queued.workspace.clear();
        view.queue_kept_setup(queued);
        assert_eq!(view.queued_kept_setups().len(), 1);
        view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Ssh {
            target: "replacement".into(),
            session: "work".into(),
        };
        view.poll_kept_scripts(cx);
        assert!(view.queued_kept_setups().is_empty());
        assert!(view.worktree_script.is_none());
    });
}

#[gpui::test]
fn chat_setup_runs_on_its_captured_host_and_waits_for_the_program(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let file = "[scripts]\nsetup = 'make setup'\n";
    write_scripts(dir.path(), file);
    let config = config::Config::parse(file.as_bytes()).unwrap();
    let (view, cx) = cx.add_window_view(fixture_window);
    let (mut setup, scope, target, workspace) = view.update(cx, |view, cx| {
        view.core_terminals.pause_spawns_for_test();
        let scope = crate::browser::scope(&view.endpoints[0]);
        let target = view.endpoints[0].connection.target.clone();
        let workspace = crate::browser::Store::update(cx, |store| {
            store.keep_workspace(&scope, "lane", dir.path().to_str().unwrap(), false)
        })
        .unwrap();
        let launch = launch(view, ScriptKind::Setup, Some(dir.path()));
        cx.default_global::<Trust>().grant(launch.grant(&config));
        let mut setup = crate::worktree_scripts::ChatSetup::new(launch, &workspace);
        view.endpoints.push(crate::endpoint::Endpoint::new(
            "ssh:box".into(),
            "Box".into(),
            sheprd_client::ConnectTarget::Ssh {
                target: "box".into(),
                session: "work".into(),
            },
            true,
        ));
        view.selected_endpoint = 1;
        assert!(!setup.ready(view, &scope, &target, cx).unwrap());
        (setup, scope, target, workspace)
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        assert_eq!(view.selected_endpoint, 1);
        assert_eq!(
            view.pending_workspace_backend(&scope, &workspace),
            Some(crate::config::TerminalBackend::Herdr)
        );
        assert!(!setup.ready(view, &scope, &target, cx).unwrap());
        assert!(!setup.ready(view, &scope, &target, cx).unwrap());
        // A dropped start cannot release the prompt.
        view.pop_wanted_tab_for_test().unwrap();
        assert!(setup.ready(view, &scope, &target, cx).is_err());
    });
}

#[gpui::test]
fn a_chat_setup_cannot_approve_a_replaced_destination(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    write_scripts(dir.path(), "[scripts]\nsetup = 'make setup'\n");
    let (view, cx) = cx.add_window_view(fixture_window);
    let (mut setup, scope, target) = view.update(cx, |view, cx| {
        let scope = crate::browser::scope(&view.endpoints[0]);
        let target = view.endpoints[0].connection.target.clone();
        let workspace = crate::browser::Store::update(cx, |store| {
            store.keep_workspace(&scope, "lane", dir.path().to_str().unwrap(), false)
        })
        .unwrap();
        let launch = launch(view, ScriptKind::Setup, Some(dir.path()));
        let mut setup = crate::worktree_scripts::ChatSetup::new(launch, &workspace);
        assert!(!setup.ready(view, &scope, &target, cx).unwrap());
        (setup, scope, target)
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert_eq!(step(view), "asking");
            assert!(!setup.ready(view, &scope, &target, cx).unwrap());
            view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Ssh {
                target: "replacement".into(),
                session: "work".into(),
            };
            view.poll_worktree_script(window, cx);
            assert!(setup.ready(view, &scope, &target, cx).is_err());
            assert!(view.worktree_script.is_none());
        })
    });
}
