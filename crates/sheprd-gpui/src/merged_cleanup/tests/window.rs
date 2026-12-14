use super::*;
use crate::sidebar::layout_tests::fixture_window;

/// A connected fixture window whose `w4` is an idle linked worktree with a
/// merged pull request in the cache.
pub(super) fn merged_window(view: &mut SheprdWindow) -> Candidate {
    view.live.status = crate::state::ConnectionStatus::Connected;
    let mut snapshot = (**view.live.snapshot.as_ref().unwrap()).clone();
    for workspace in &mut snapshot.workspaces {
        workspace.agent_status = AgentStatus::Idle;
    }
    let candidate = candidate(&snapshot, 4);
    view.live.snapshot = Some(Arc::new(snapshot));
    view.menu.pr_cache.seed(
        candidate.input.clone(),
        merged(State::Merged),
        Instant::now(),
    );
    candidate
}

/// A finished check of `candidate` that found it clean at the merged head.
pub(super) fn checked(candidate: &Candidate) -> Probe {
    let (sender, receiver) = mpsc::sync_channel(1);
    sender.send((Instant::now(), Ok(clean()))).unwrap();
    Probe {
        candidate: candidate.clone(),
        receiver,
        cancelled: Arc::new(AtomicBool::new(false)),
    }
}

#[gpui::test]
fn pending_navigation_defers_the_decision(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let candidate = merged_window(view);
            let boot = view.live.snapshot.as_ref().unwrap().boot_id.clone();
            // The user just selected `w4`; the snapshot does not show it yet.
            view.live.activation = Some(crate::state::SurfaceActivation {
                request: "focus".into(),
                boot,
                revision: None,
                failed: false,
                focus: Some(crate::NavigationTarget::Workspace("w4".into())),
                active: true,
            });
            view.merged_cleanup.probe = Some(checked(&candidate));
            view.finish_merged_probe(window, cx);
            let now = Instant::now();
            assert!(view.merged_cleanup.removing.is_none());
            assert!(!view.merged_cleanup.ledger.waiting(&candidate, now));
            assert!(view.merged_cleanup.next_scan.is_some_and(|next| next > now));

            // Settled navigation decides. This fixture cannot send, so the
            // candidate waits for a retry rather than being dropped.
            view.live.activation = None;
            view.merged_cleanup.probe = Some(checked(&candidate));
            view.finish_merged_probe(window, cx);
            assert!(view.merged_cleanup.removing.is_none());
            assert!(
                view.merged_cleanup
                    .ledger
                    .waiting(&candidate, Instant::now())
            );
            assert!(
                !view
                    .merged_cleanup
                    .ledger
                    .waiting(&candidate, Instant::now() + RETRY)
            );
        })
    });
}

#[gpui::test]
fn a_refused_removal_is_reported_and_retried_without_force(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let candidate = merged_window(view);
            view.merged_cleanup.removing = Some((candidate.clone(), "auto".into()));
            // Another request's answer is not the cleanup's.
            view.live.cleanup_response = Some(("other".into(), Some(Ok(serde_json::json!({})))));
            view.finish_merged_removal(cx);
            assert!(view.merged_cleanup.removing.is_some());
            view.live.cleanup_response = Some((
                "auto".into(),
                Some(Ok(serde_json::json!({"error": {
                    "code": "dirty_worktree_requires_force",
                    "message": "modified or untracked files"
                }}))),
            ));
            view.finish_merged_removal(cx);
            assert!(view.merged_cleanup.removing.is_none());
            assert!(view.live.cleanup_response.is_none());
            assert!(
                view.local_error
                    .as_deref()
                    .is_some_and(|error| error.contains("dirty_worktree_requires_force"))
            );
            // No force removal is armed for a later dialog, and the
            // candidate is checked again once its retry is due.
            assert!(view.removal.is_none() && view.flash.is_none());
            let now = Instant::now();
            assert!(view.merged_cleanup.ledger.waiting(&candidate, now));
            assert!(!view.merged_cleanup.ledger.waiting(&candidate, now + RETRY));
        })
    });
}

#[gpui::test]
fn a_completed_removal_is_announced_and_settled(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let candidate = merged_window(view);
            view.merged_cleanup.removing = Some((candidate.clone(), "auto".into()));
            view.live.cleanup_response = Some((
                "auto".into(),
                Some(Ok(serde_json::json!({"result": {
                    "type": "worktree_removed", "workspace_id": "w4"
                }}))),
            ));
            view.finish_merged_removal(cx);
            assert!(view.merged_cleanup.removing.is_none() && view.local_error.is_none());
            assert_eq!(
                view.flash.as_ref().map(|(flash, _)| flash),
                Some(&crate::window::Flash::success(
                    "Removed the worktree of merged pull request #8"
                ))
            );
            assert!(
                view.merged_cleanup
                    .ledger
                    .waiting(&candidate, Instant::now() + RETRY * 100)
            );
        })
    });
}

#[gpui::test]
fn a_clean_probe_cannot_override_a_working_agent_or_new_changes(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let candidate = merged_window(view);
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.focused_workspace_id = Some(candidate.workspace.clone());
            snapshot.agents[0].workspace_id = candidate.workspace.clone();
            // The summary is still idle when the individual report arrives.
            for status in [
                AgentStatus::Working,
                AgentStatus::Blocked,
                AgentStatus::Unknown,
            ] {
                Arc::make_mut(view.live.snapshot.as_mut().unwrap()).agents[0].agent_status = status;
                view.merged_cleanup.probe = Some(checked(&candidate));
                view.finish_merged_probe(window, cx);
                assert!(view.menu.page.is_none());
                assert!(view.merged_cleanup.removing.is_none());
            }
            Arc::make_mut(view.live.snapshot.as_mut().unwrap()).agents[0].agent_status =
                AgentStatus::Idle;
            // A chat is advertised, but its live status has not arrived.
            Arc::make_mut(view.live.snapshot.as_mut().unwrap()).agents[0]
                .tokens
                .push((
                    sheprd_chat_protocol::TOKEN.into(),
                    "0123456789abcdef0123456789abcdef".into(),
                ));
            view.merged_cleanup.probe = Some(checked(&candidate));
            view.finish_merged_probe(window, cx);
            assert!(view.menu.page.is_none());
            Arc::make_mut(view.live.snapshot.as_mut().unwrap()).agents[0]
                .tokens
                .clear();
            view.git = crate::git::Git::fixture(candidate.input.clone(), Default::default());
            view.git.seed_uncommitted(true);
            view.merged_cleanup.probe = Some(checked(&candidate));
            view.finish_merged_probe(window, cx);
            assert!(view.menu.page.is_none());

            view.git.seed_uncommitted(false);
            view.merged_cleanup.probe = Some(checked(&candidate));
            view.finish_merged_probe(window, cx);
            assert_eq!(
                view.menu.page,
                Some(menu::Page::Dialog(menu::WorkspaceAction::DeleteWorktree))
            );
            view.git.seed_uncommitted(true);
            view.update_workspace_dialog(window, cx);
            assert!(view.menu.page.is_none());
            assert!(view.removal.is_none());

            view.open_workspace_dialog_for(
                &candidate.workspace,
                menu::WorkspaceAction::DeleteWorktree,
                gpui::Point::default(),
                window,
                cx,
            );
            view.update_workspace_dialog(window, cx);
            assert_eq!(
                view.menu.page,
                Some(menu::Page::Dialog(menu::WorkspaceAction::DeleteWorktree))
            );
        });
    });
}

#[gpui::test]
fn another_space_on_the_same_checkout_protects_both_backends(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let candidate = merged_window(view);
            let mut other = kept::kept("another", true, sheprd_session::Keeper::App);
            other.worktree.as_mut().unwrap().key = candidate.input.repo_key.clone().unwrap();
            other.status = AgentStatus::Working;
            let set_other = |view: &mut SheprdWindow, workspace| {
                view.set_core_session_for_test(sheprd_session::Session {
                    workspaces: vec![workspace],
                    ..Default::default()
                });
            };
            set_other(view, other.clone());
            // An unrelated branch of the same repository is safe.
            assert_eq!(view.check_merged_activity(&candidate, cx), Ok(()));
            other.branch = Some(candidate.input.branch.clone());
            set_other(view, other.clone());
            assert_eq!(
                view.check_merged_activity(&candidate, cx),
                Err(Skip::AgentBusy)
            );

            other.status = AgentStatus::Idle;
            set_other(view, other.clone());
            let pr = merged(State::Merged);
            let kept = crate::merged_cleanup::kept::kept_candidates(&[other], |_| Some(&pr))
                .next()
                .unwrap();
            view.ask_merged_removal(&kept, window, cx);
            assert!(view.menu.page.is_some());
            Arc::make_mut(view.live.snapshot.as_mut().unwrap()).tabs[0].workspace_id =
                candidate.workspace;
            view.submit_workspace_dialog(window, cx);
            assert!(view.menu.page.is_none());
            assert!(view.removal.is_none());
        });
    });
}

#[test]
fn a_clean_result_that_sat_in_the_mailbox_is_stale() {
    let (sender, receiver) = mpsc::sync_channel(1);
    sender.send((Instant::now() - SCAN, Ok(clean()))).unwrap();
    let probe = Probe {
        candidate: candidate(&snapshot(), 4),
        receiver,
        cancelled: Arc::new(AtomicBool::new(false)),
    };
    assert!(matches!(
        probe.poll(),
        Some(Err(crate::Error::StaleWorkspace))
    ));
}
