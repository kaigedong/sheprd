use super::*;

#[gpui::test]
fn focused_merged_worktree_asks_with_the_delete_dialog(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.live.status = crate::state::ConnectionStatus::Connected;
            let snapshot = std::sync::Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.workspaces[4].agent_status = sheprd_client::protocol::AgentStatus::Idle;
            let mut pr = crate::pull_request::fixture().unwrap();
            pr.state = crate::pull_request::State::Merged;
            let candidate = crate::merged_cleanup::candidates(snapshot, |_| Some(&pr))
                .next()
                .unwrap();
            view.ask_merged_removal(&candidate, window, cx);
            assert_eq!(
                view.menu.page,
                Some(super::super::Page::Dialog(WorkspaceAction::DeleteWorktree))
            );
            assert_eq!(view.menu.target.as_ref().unwrap().id, "w4");
            assert_eq!(
                view.menu
                    .deletion
                    .as_ref()
                    .unwrap()
                    .merged
                    .as_ref()
                    .unwrap()
                    .candidate,
                candidate
            );
            // Asking sends nothing; the user confirms in the dialog.
            assert!(view.removal.is_none());
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("dialog-merged-pr").is_some());
}
