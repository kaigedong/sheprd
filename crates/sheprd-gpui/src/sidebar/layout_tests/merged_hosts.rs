use super::*;

#[gpui::test]
fn merged_hosts_groups_multiple_hosts_under_one_project_and_toggles_cleanly(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.sidebar_style.merge_hosts = true;
        // Local checkout of `sheprd`.
        let local_snap = Arc::make_mut(
            view.live
                .snapshot
                .as_mut()
                .unwrap_or_else(|| panic!("missing local snapshot")),
        );
        local_snap.workspaces[0].label = "main".into();
        local_snap.workspaces[0].branch = Some("main".into());
        local_snap.workspaces[0].worktree = serde_json::from_value(serde_json::json!({
            "key": "/Users/me/sheprd/.git",
            "label": "sheprd",
            "is_linked_worktree": false,
        }))
        .unwrap_or_else(|e| panic!("worktree json failed: {e}"));
        local_snap.workspaces.truncate(1);

        // Remote checkout of the same `sheprd` repo on another machine.
        let mut remote = crate::endpoint::Endpoint::new(
            "ssh:studio".into(),
            "studio".into(),
            ConnectTarget::Ssh {
                target: "studio.invalid".into(),
                session: "default".into(),
            },
            true,
        );
        let mut remote_snap = local_snap.clone();
        remote_snap.workspaces[0].workspace_id = "w-remote".into();
        remote_snap.workspaces[0].label = "feat-remote".into();
        remote_snap.workspaces[0].branch = Some("feat/remote".into());
        remote_snap.workspaces[0].worktree = serde_json::from_value(serde_json::json!({
            "key": "/home/me/sheprd/.git",
            "label": "sheprd",
            "is_linked_worktree": true,
        }))
        .unwrap_or_else(|e| panic!("remote worktree json failed: {e}"));
        remote.live.snapshot = Some(Arc::new(remote_snap));
        view.endpoints.push(remote);
        view
    });

    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    // With `features.moonframe_layouts` off (the default), hosts stay separate
    // and the quick Merged toggle is hidden even if `sidebar_style.merge_hosts` is true.
    assert!(
        cx.debug_bounds("host-ssh:studio").is_some(),
        "per-host header must remain visible while moonframe_layouts is disabled"
    );
    assert!(
        cx.debug_bounds("merged-project-name:sheprd").is_none(),
        "projects must not merge while moonframe_layouts is disabled"
    );
    assert!(
        cx.debug_bounds("sidebar-merge-hosts").is_none(),
        "Merged toggle button must stay hidden while moonframe_layouts is disabled"
    );

    // Enabling `features.moonframe_layouts` activates merged hosts immediately.
    view.update(cx, |view, cx| {
        view.config.features.moonframe_layouts = true;
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    // One unified project header replaces separate per-host headers, with both hosts' chips.
    assert!(
        cx.debug_bounds("merged-project-name:sheprd").is_some(),
        "expected unified project header for `sheprd`"
    );
    assert!(
        cx.debug_bounds("merged-chip-local-w0").is_some(),
        "expected Local host chip when project spans >1 host"
    );
    assert!(
        cx.debug_bounds("merged-chip-ssh:studio-w-remote").is_some(),
        "expected studio host chip for remote worktree"
    );
    assert!(
        cx.debug_bounds("host-ssh:studio").is_none(),
        "per-host header should be hidden while merge_hosts is enabled"
    );
    assert!(
        cx.debug_bounds("sidebar-merge-hosts").is_some(),
        "expected quick Merged toggle button in the Spaces heading"
    );

    // Turning merge_hosts off restores per-host headers immediately.
    view.update(cx, |view, cx| {
        view.config.sidebar_style.merge_hosts = false;
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(
        cx.debug_bounds("host-ssh:studio").is_some(),
        "expected per-host header after disabling merge_hosts"
    );
}

#[gpui::test]
fn three_pane_native_sidebar_adds_clickable_project_header_and_extracts_main(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        let snap = Arc::make_mut(
            view.live
                .snapshot
                .as_mut()
                .unwrap_or_else(|| panic!("missing local snapshot")),
        );
        snap.workspaces.truncate(2);
        snap.workspaces[0].label = "sheprd".into();
        snap.workspaces[0].branch = Some("main".into());
        snap.workspaces[0].worktree = serde_json::from_value(serde_json::json!({
            "key": "/Users/me/sheprd/.git",
            "label": "sheprd",
            "is_linked_worktree": false,
        }))
        .unwrap_or_else(|e| panic!("worktree json failed: {e}"));
        snap.workspaces[1].label = "feat-ux".into();
        snap.workspaces[1].branch = Some("feat/ux".into());
        snap.workspaces[1].worktree = serde_json::from_value(serde_json::json!({
            "key": "/Users/me/sheprd/.git",
            "label": "sheprd",
            "is_linked_worktree": true,
        }))
        .unwrap_or_else(|e| panic!("worktree json failed: {e}"));
        view
    });

    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    // In Classic mode (three_pane = false), no separate project header is inserted.
    assert!(
        cx.debug_bounds("project-header-local-w0").is_none(),
        "Classic mode should not insert a separate 3-pane project header"
    );

    // With moonframe_layouts off (default), even three_pane = true stays in Classic mode.
    view.update(cx, |view, cx| {
        view.sidebar_link.three_pane = true;
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(
        cx.debug_bounds("project-header-local-w0").is_none(),
        "three_pane must not insert a project header while moonframe_layouts is disabled"
    );

    // Enabling moonframe_layouts activates the clickable 3-Pane project header.
    view.update(cx, |view, cx| {
        view.config.features.moonframe_layouts = true;
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));

    let header_bounds = cx
        .debug_bounds("project-header-local-w0")
        .unwrap_or_else(|| panic!("expected 3-pane clickable project header"));
    assert!(
        cx.debug_bounds("project-fold-local-w0").is_some(),
        "expected independent fold chevron on project header"
    );

    // Clicking the project header selects the project without collapsing its worktrees.
    cx.simulate_click(header_bounds.center(), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            view.sidebar_link.is_project_picked(Some("local"), "sheprd"),
            "clicking project header should pick `sheprd`, got: {:?}",
            view.sidebar_link.pick
        );
        assert!(
            view.collapsed_repos.is_empty(),
            "clicking project header should not collapse the repo"
        );
    });
}
