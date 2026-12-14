//! A Herdr 1 workspace the daemon reports no worktree for, such as one made
//! with `herdr workspace create` in a repository, takes the checkout Git
//! finds for its folder, and keeps it across the daemon's next update.

#[cfg(unix)]
use {crate::core_terminals::tests::kept_workspaces::window, gpui::TestAppContext, std::sync::Arc};

// The fixture's folders are POSIX paths, which a Windows host never reports.
#[cfg(unix)]
#[gpui::test]
fn a_herdr_1_folder_without_a_worktree_takes_gits_checkout(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let snapshot = Arc::new(crate::sidebar::layout_tests::snapshot(4));
            view.live.snapshot = Some(snapshot.clone());
            view.endpoints[0].live.snapshot = Some(snapshot);
            view.core_terminals.seed_checkout(
                "/tmp",
                Some(sheprd_vcs::git::Identity {
                    branch: Some("main".into()),
                    key: "/tmp/.git".into(),
                    label: "tmp".into(),
                    linked: false,
                    root: "/tmp".into(),
                }),
            );
            assert!(
                view.refresh_core_session(cx),
                "the answer changes the session"
            );
            let sessions = view.sessions(0);
            let found = sessions.workspace("w0").unwrap().worktree.as_ref().unwrap();
            assert_eq!((found.key.as_str(), found.linked), ("/tmp/.git", false));
            let reported = sessions.workspace("w3").unwrap().worktree.as_ref().unwrap();
            assert_eq!(reported.label, "agent-launcher", "the daemon's own stays");
            assert!(
                !view.refresh_core_session(cx),
                "an unchanged answer is no change"
            );
            assert!(Arc::ptr_eq(
                &view.live.folder_checkouts,
                &view.endpoints[0].live.folder_checkouts
            ));
        })
    });
}

#[cfg(unix)]
#[gpui::test]
fn a_remote_herdr_only_host_groups_unreported_folders_without_using_local_git(
    cx: &mut TestAppContext,
) {
    let (view, cx) = window(cx, false);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let target = sheprd_client::ConnectTarget::Ssh {
                target: "unused".into(),
                session: "default".into(),
            };
            let mut endpoint = crate::endpoint::Endpoint::new(
                "ssh:test".into(),
                "Framework".into(),
                target.clone(),
                true,
            );
            let mut snapshot = crate::sidebar::layout_tests::snapshot(4);
            snapshot.workspaces.truncate(2);
            snapshot.workspaces[0].new_workspace_cwd = "/code/sheprd".into();
            snapshot.workspaces[0].worktree = Some(sheprd_client::protocol::ClientShellWorktree {
                key: "/code/sheprd/.git".into(),
                label: "sheprd".into(),
                is_linked_worktree: false,
            });
            snapshot.workspaces[1].new_workspace_cwd = "/trees/feature".into();
            endpoint.live.snapshot = Some(Arc::new(snapshot));
            let scope = crate::browser::scope(&endpoint);
            view.endpoints.push(endpoint);
            view.core_terminals.set_remote_hub_for_test(
                scope.clone(),
                target,
                crate::core_terminals::Hub::without_core_for_test(),
            );
            view.core_terminals.seed_remote_checkout_for_test(
                &scope,
                "/trees/feature",
                Some(sheprd_vcs::git::Identity {
                    branch: None,
                    key: "/code/sheprd/.git".into(),
                    label: "sheprd".into(),
                    linked: true,
                    root: "/trees/feature".into(),
                }),
            );
            view.refresh_core_session(cx);
            let sessions = view.sessions(1);
            let session = sessions.merged();
            assert_eq!(
                crate::sidebar::workspace_entries(&session.workspaces),
                [(0, false), (1, true)]
            );
            assert!(view.live.folder_checkouts.is_empty());
        })
    });
}
