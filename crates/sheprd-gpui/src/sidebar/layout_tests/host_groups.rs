use super::*;

#[gpui::test]
fn multi_host_rows_scope_duplicate_ids_and_keep_agents_when_host_collapses(
    cx: &mut gpui::TestAppContext,
) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.live.snapshot = Some(Arc::new(snapshot(1)));
            let mut remote = crate::endpoint::Endpoint::new(
                "ssh:test".into(),
                "Remote".into(),
                ConnectTarget::Ssh {
                    target: "unused".into(),
                    session: "default".into(),
                },
                true,
            );
            remote.live.snapshot = view.live.snapshot.clone();
            let remote_snapshot = Arc::make_mut(remote.live.snapshot.as_mut().unwrap());
            remote_snapshot.workspaces[0].label = "remote workspace".into();
            remote_snapshot.workspaces[0].branch = Some("remote branch".into());
            view.endpoints.push(remote);
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        let _ = full_draw(window, cx);
    });
    for selector in [
        "host-local",
        "host-ssh:test",
        "workspace-local-w0",
        "workspace-ssh:test-w0",
        "agent-local-p0",
        "agent-ssh:test-p0",
        "github-herdr",
        "github-remote workspace",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "missing {selector}");
    }
    // Each host header ends in a status dot, never a status word.
    for (header, dot) in [
        ("host-local", "host-status-local"),
        ("host-ssh:test", "host-status-ssh:test"),
    ] {
        let header = cx.debug_bounds(header).unwrap();
        let dot = cx.debug_bounds(dot).unwrap();
        assert_eq!(
            dot.size,
            size(
                px(super::super::STATUS_WIDTH),
                px(super::super::STATUS_WIDTH)
            )
        );
        assert!(header.contains(&dot.center()));
    }
    cx.update(|_, cx| {
        for word in ["online", "connecting", "reconnecting"] {
            assert!(!cx.global::<TextProbes>().0.contains_key(word), "{word}");
        }
    });
    for (icon, title) in [
        ("github-herdr", "name-herdr"),
        ("github-remote workspace", "name-remote workspace"),
    ] {
        let icon = cx.debug_bounds(icon).unwrap();
        let title = cx.debug_bounds(title).unwrap();
        assert_eq!(icon.size, size(px(16.), px(16.)));
        assert_eq!(title.left(), icon.right() + px(6.));
        // Rows under a host header step in by the nest indent, narrowed for
        // the sidebar's width, which the label gives up.
        let nest = super::super::layout::for_mode(crate::config::LayoutMode::from(
            crate::config::Density::Comfortable,
        ))
        .fit(super::super::SIDEBAR_WIDTH)
        .nest_indent();
        assert_eq!(
            title.size.width,
            px(super::super::LABEL_WIDTH - super::super::ICON_RESERVE - nest)
        );
    }
    fixture.update(cx, |fixture, cx| {
        fixture.0.update(cx, |view, cx| {
            view.endpoints[1].collapsed = true;
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        cx.default_global::<TextProbes>().0.clear();
        window.refresh();
        let _ = full_draw(window, cx);
        // The remote workspace row folds away -- its branch goes with it -- while
        // its agent keeps naming the host it runs on.
        assert!(!cx.global::<TextProbes>().0.contains_key("remote branch"));
        for part in ["Remote", "remote workspace", "tab 1"] {
            assert!(
                cx.global::<TextProbes>().0.contains_key(part),
                "{part}: {:?}",
                cx.global::<TextProbes>().0.keys()
            );
        }
    });
    assert!(cx.debug_bounds("workspace-local-w0").is_some());
    assert!(cx.debug_bounds("agent-ssh:test-p0").is_some());
}

/// A second workspace on the fixture repository's main checkout nests under
/// the first in every row layout and on every host, ahead of the linked
/// worktrees, with no fold arrow of its own; classic rows mark it.
#[gpui::test]
fn a_second_workspace_on_the_main_checkout_nests_in_every_layout_and_host(
    cx: &mut gpui::TestAppContext,
) {
    for mode in crate::config::LayoutMode::ALL
        .into_iter()
        .filter(|mode| mode.lists_workspaces())
    {
        let (_view, cx) = cx.add_window_view(|window, cx| {
            let mut view = fixture_window(window, cx);
            view.config.layout.mode = mode;
            let mut local = snapshot(7);
            let mut duplicate = local.workspaces[3].clone();
            duplicate.workspace_id = "w7".into();
            duplicate.label = "agent-launcher-copy".into();
            duplicate.focused = false;
            local.workspaces.push(duplicate);
            let mut remote = crate::endpoint::Endpoint::new(
                "ssh:test".into(),
                "Remote".into(),
                ConnectTarget::Ssh {
                    target: "unused".into(),
                    session: "default".into(),
                },
                true,
            );
            remote.live.snapshot = Some(Arc::new(local.clone()));
            view.live.snapshot = Some(Arc::new(local));
            view.endpoints.push(remote);
            view
        });
        cx.simulate_resize(size(px(800.), px(1600.)));
        cx.run_until_parked();
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        // Debug selectors must be static, so each host's rows are spelled out.
        for (host, rows) in [
            (
                "local",
                [
                    "workspace-local-w3",
                    "workspace-local-w7",
                    "workspace-local-w4",
                    "workspace-local-w5",
                    "workspace-local-w6",
                ],
            ),
            (
                "ssh:test",
                [
                    "workspace-ssh:test-w3",
                    "workspace-ssh:test-w7",
                    "workspace-ssh:test-w4",
                    "workspace-ssh:test-w5",
                    "workspace-ssh:test-w6",
                ],
            ),
        ] {
            let order = rows.map(|row| {
                cx.debug_bounds(row)
                    .unwrap_or_else(|| panic!("{mode:?} {host}: missing {row}"))
                    .top()
            });
            assert!(
                order.windows(2).all(|pair| pair[0] < pair[1]),
                "{mode:?} {host}: {order:?}"
            );
        }
        assert!(cx.debug_bounds("collapse-3").is_some(), "{mode:?}");
        assert!(cx.debug_bounds("collapse-7").is_none(), "{mode:?}");
        if matches!(mode, crate::config::LayoutMode::Classic { .. }) {
            let name = cx.debug_bounds("name-agent-launcher-copy").unwrap();
            let row = cx.debug_bounds("workspace-local-w7").unwrap();
            let mark = cx
                .debug_bounds("shared-checkout-agent-launcher-copy")
                .unwrap_or_else(|| panic!("{mode:?}: missing the mark"));
            // A mark on the name's line, no taller than the name, after it.
            assert!(
                mark.top() >= row.top() && mark.bottom() <= name.bottom() + px(1.),
                "{mode:?}"
            );
            assert!(mark.size.height <= name.size.height, "{mode:?}");
            assert!(mark.left() >= name.right(), "{mode:?}");
        }
    }
}
