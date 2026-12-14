use crate::menu::worktree_tests::*;
use crate::{embed::NewWorktreeEdit, teleport::AgentKind, worktree_landing::Landing};

#[gpui::test]
fn standalone_worktree_keeps_main_input_free(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Local;
            view.endpoints[0].label = "Development Mac".into();
            view.hosted = true;
            view.luau_new_worktree = true;
        });
    });
    open_dialog(&view, cx, true, Tab::New);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.menu.page.is_none());
            assert!(view.focus.is_focused(window));
            assert!(view.luau_new_worktree_open());
            let form = view.hosted_new_worktree();
            let local = &form["hosts"]["rows"][0];
            assert_eq!(local["label"], crate::i18n::fl!("dispatch-local"));
            assert_eq!(local["picked"], true);
            view.hosted_new_worktree_edit(NewWorktreeEdit::Branch("keep/me".into()), window, cx);
            view.hosted_new_worktree_edit(
                NewWorktreeEdit::Prompt("Keep this draft".into()),
                window,
                cx,
            );
            view.open_workspace_menu("w3", Default::default(), window, cx);
            assert_eq!(view.menu.page, Some(Page::Workspace));
            assert!(view.menu.worktree.is_none());
            assert_eq!(view.hosted_new_worktree()["branch"]["value"], "keep/me");
            view.open_workspace_dialog(WorkspaceAction::NewWorktree, window, cx);
            assert!(view.menu.page.is_none());
            assert_eq!(
                view.menu.worktree_source().unwrap().prompt.read(cx).text(),
                "Keep this draft"
            );
            view.open_new_worktree(window, cx);
            let raised = view.hosted_new_worktree();
            assert_eq!(raised["session"], form["session"]);
            assert_ne!(raised["raise"], form["raise"]);
            view.hosted_new_worktree_edit(NewWorktreeEdit::Tab("PR".into()), window, cx);
            assert_eq!(view.hosted_new_worktree()["listing"], "PR");
            assert!(view.focus.is_focused(window));
            view.open_keybinds(window, cx);
            let focus = window.focused(cx);
            view.hosted_new_worktree_edit(NewWorktreeEdit::Cancel, window, cx);
            assert!(view.hosted_new_worktree().is_null());
            assert_eq!(view.menu.page, Some(Page::Keybinds));
            assert!(window.focused(cx) == focus);
        });
    });
}

/// In Moonframe's window the layout draws the branch form from the state
/// the window publishes, and its edits drive the window's own dialog, so
/// creating runs as from the window's form.
#[gpui::test]
fn a_layout_drawn_form_edits_the_windows_dialog(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(760.)));
    open_dialog(&view, cx, true, Tab::New);
    let state = |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).hosted_new_worktree());
    // Classic draws its own form and publishes none.
    assert!(state(cx).is_null());
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.hosted = true;
            view.luau_new_worktree = true;
            let host = crate::teleport::host_for(&sheprd_client::ConnectTarget::Local).unwrap();
            let mut picker = crate::worktree_landing::Picker::new(host, Landing::Terminal, false);
            picker.offer(Ok(vec![AgentKind::Claude]));
            view.menu.landing = Some(picker);
            view.menu.worktree.as_mut().unwrap().backend =
                Some(crate::menu::worktree_backend::Backend::HERDR);
            view.hosted_new_worktree_edit(NewWorktreeEdit::Name("Login work".into()), window, cx);
        });
    });
    let published = state(cx);
    let backends = published["backends"].as_array().unwrap();
    assert_eq!(backends[0]["label"], "Herdr");
    assert_eq!(backends[0]["key"], "herdr-core");
    assert_eq!(backends[0]["on"], true);
    assert!(!backends.iter().any(|row| row["key"] == "herdr"));
    assert!(published["backend_hint"].is_null());
    assert_eq!(published["branch"]["value"], "worktree/login-work");
    assert_eq!(published["tabs"].as_array().unwrap().len(), 5);
    assert_eq!(
        published["prompt"]["unasked"],
        crate::i18n::fl!("worktree-prompt-shell")
    );

    let edit = |cx: &mut VisualTestContext, edit: NewWorktreeEdit| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.hosted_new_worktree_edit(edit, window, cx)
            });
        });
    };
    edit(cx, NewWorktreeEdit::Prompt("Fix the login".into()));
    edit(cx, NewWorktreeEdit::Landing("claude".into()));
    edit(cx, NewWorktreeEdit::Branch("feat/login page".into()));
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(
            view.menu.landing.as_ref().unwrap().chosen,
            Landing::Agent(AgentKind::Claude)
        );
        assert_eq!(view.worktree_prompt(cx), Some("Fix the login".into()));
        // Formatted as the window's own field formats what is typed.
        assert_eq!(view.menu.input.as_ref().unwrap().text, "feat/login-page");
    });
    assert!(state(cx)["prompt"]["unasked"].is_null());

    for listing in Tab::ALL.into_iter().filter(|tab| *tab != Tab::New) {
        edit(cx, NewWorktreeEdit::Tab(listing.key().into()));
        assert_eq!(tab(&view, cx), listing);
        let shown = state(cx);
        assert_eq!(shown["session"], published["session"]);
        assert_eq!(shown["listing"], listing.key());
        assert_eq!(shown["armed"], false);
        assert!(cx.update(|window, cx| view.read(cx).worktree_search_focused(window, cx)));
        edit(cx, NewWorktreeEdit::Branch("stale".into()));
        edit(cx, NewWorktreeEdit::Submit);
        assert_eq!(state(cx)["branch"]["value"], "feat/login-page");
        assert!(cx.update(|_, cx| view.read(cx).menu.creation.is_none()));
    }
    edit(cx, NewWorktreeEdit::Tab("new".into()));
    assert!(state(cx)["listing"].is_null());
    assert_eq!(state(cx)["session"], published["session"]);
    assert_eq!(
        cx.update(|_, cx| view.read(cx).worktree_prompt(cx)),
        Some("Fix the login".into())
    );
    edit(cx, NewWorktreeEdit::Cancel);
    assert!(state(cx).is_null());
}

#[gpui::test]
fn hosted_pr_search_uses_the_native_list_and_herdr_fallback(cx: &mut gpui::TestAppContext) {
    struct Listing(Entity<SheprdWindow>);
    impl gpui::Render for Listing {
        fn render(
            &mut self,
            window: &mut gpui::Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            self.0.update(cx, |view, cx| {
                view.render_region(crate::embed::Region::WorktreeListing, window, cx)
            })
        }
    }
    let (region, cx) = cx.add_window_view(|window, cx| {
        use gpui::AppContext as _;
        Listing(cx.new(|cx| {
            let mut view = sidebar::layout_tests::fixture_window(window, cx);
            view.hosted = true;
            view.luau_new_worktree = true;
            view.core_terminals.hub = crate::core_terminals::Hub::without_core_for_test();
            view
        }))
    });
    cx.simulate_resize(gpui::size(gpui::px(688.), gpui::px(330.)));
    let view = cx.update(|_, cx| region.read(cx).0.clone());
    open_dialog(&view, cx, true, Tab::Items(Kind::PullRequest));
    let state = cx.update(|_, cx| view.read(cx).hosted_new_worktree());
    assert_eq!(state["backends"][0]["label"], "Herdr");
    assert_eq!(state["backends"][0]["key"], "herdr");
    assert_eq!(
        state["backend_hint"],
        crate::i18n::fl!("workspace-dialog-herdr-fallback")
    );
    assert!(cx.debug_bounds("worktree-search").is_some());
    assert!(cx.debug_bounds("worktree-row-1").is_some());
    assert!(cx.debug_bounds("worktree-tabs").is_none());
    cx.simulate_keystrokes("down");
    assert_eq!(
        cx.update(|_, cx| view.read(cx).menu.worktree_source().unwrap().selected),
        1
    );
    cx.simulate_input("fork");
    draw(cx);
    assert!(cx.debug_bounds("worktree-row-0").is_some());
    assert!(cx.debug_bounds("worktree-row-1").is_none());
    cx.simulate_keystrokes("enter");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let state = view.hosted_new_worktree();
            assert_eq!(state["review"]["key"], "PR");
            assert_eq!(state["name"]["value"], "#51 Fork contribution");
            assert_eq!(state["branch"]["value"], "pr/51");
            assert!(state["listing"].is_null());
            let source = view.menu.worktree_source().unwrap();
            assert!(!source.busy() && !source.lookup.loading);
            view.hosted_new_worktree_edit(NewWorktreeEdit::Tab("PR".into()), window, cx);
        });
    });
    draw(cx);
    assert!(cx.debug_bounds("worktree-row-0").is_some());
    assert!(cx.debug_bounds("worktree-row-1").is_none());
    cx.simulate_keystrokes("ctrl-tab");
    assert_eq!(tab(&view, cx), Tab::Items(Kind::Issue));
}

#[gpui::test]
fn picking_a_source_prefills_the_form_and_only_submit_starts_work(cx: &mut gpui::TestAppContext) {
    use crate::{
        menu::workspace::Ask,
        repo_items::{Bases, Commit, Tip},
    };
    use NewWorktreeEdit as Edit;
    let (view, cx) = cx.add_window_view(sidebar::layout_tests::fixture_window);
    open_dialog(&view, cx, true, Tab::New);
    local_listings::install_local_listings(&view, cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.hosted = true;
            view.luau_new_worktree = true;
            let host = crate::teleport::host_for(&sheprd_client::ConnectTarget::Local).unwrap();
            let mut picker = crate::worktree_landing::Picker::new(host, Landing::Terminal, true);
            picker.offer(Ok(vec![AgentKind::Claude]));
            view.menu.landing = Some(picker);
            let hash = "1234567890123456789012345678901234567890";
            view.menu.worktree.as_mut().unwrap().base.listed(Ok(Bases {
                branches: vec![Tip {
                    name: "dev".into(),
                    commit: Commit::parse(hash).unwrap(),
                }],
                ..Default::default()
            }));
            view.hosted_new_worktree_edit(Edit::Branch("my/draft".into()), window, cx);
            for (key, name, branch) in [
                ("existing", "fix-login", "fix/login"),
                ("branch", "feature/login", "feature/login"),
                (
                    "issues",
                    "#1255 bug: agent end message is empty",
                    "1255-bug-agent-end-message-is-empty",
                ),
                (
                    "PR",
                    "#48 Centre the worktree dialog",
                    "worktree/rapid-forest",
                ),
            ] {
                view.hosted_new_worktree_edit(Edit::Tab(key.into()), window, cx);
                view.pick_worktree_row(0, cx);
                view.pick_worktree_row(1, cx);
                let state = view.hosted_new_worktree();
                assert_eq!(state["review"]["key"], key);
                assert_eq!(state["name"]["value"], name);
                assert_eq!(state["branch"]["value"], branch);
                assert_eq!(state["armed"], true);
                assert!(state["hosts"].is_null() && state["listing"].is_null());
                assert!(view.menu.creation.is_none());
                assert!(!view.menu.worktree.as_ref().unwrap().busy());
                view.hosted_new_worktree_edit(Edit::Name("  My task  ".into()), window, cx);
                view.hosted_new_worktree_edit(Edit::Prompt("Review this".into()), window, cx);
                view.hosted_new_worktree_edit(Edit::Landing("claude".into()), window, cx);
                view.hosted_new_worktree_edit(Edit::Branch("fix/the bug".into()), window, cx);
                view.hosted_new_worktree_edit(Edit::Base(1), window, cx);
                assert_eq!(view.worktree_name(cx).as_deref(), Some("My task"));
                assert_eq!(view.worktree_prompt(cx).as_deref(), Some("Review this"));
                let source = view.menu.worktree.as_ref().unwrap();
                let pick = &source.review.as_ref().unwrap().pick;
                let ask = view.worktree_pick_ask(pick, "HEAD".into()).unwrap();
                if key == "existing" {
                    assert_eq!(state["create"], crate::i18n::fl!("workspace-dialog-open"));
                    assert_eq!(
                        ask,
                        Ask::Open {
                            path: "/worktrees/agent-launcher/fix-login".into()
                        }
                    );
                } else {
                    assert_eq!(
                        ask,
                        Ask::Create {
                            label: Some("My task".into()),
                            branch: if key == "issues" {
                                "fix/the-bug"
                            } else {
                                branch
                            }
                            .into(),
                            base: match key {
                                "issues" => hash,
                                "PR" => "refs/remotes/origin/worktree/rapid-forest",
                                _ => "HEAD",
                            }
                            .into(),
                        }
                    );
                }
                if key != "PR" {
                    view.hosted_new_worktree_edit(Edit::Tab("new".into()), window, cx);
                    assert_eq!(view.draft_branch(), Some("my/draft"));
                }
            }
            view.hosted_new_worktree_edit(Edit::Submit, window, cx);
            view.hosted_new_worktree_edit(Edit::Tab("new".into()), window, cx);
            let source = view.menu.worktree.as_ref().unwrap();
            assert!(matches!(&source.pending, Some(Pending::Item(item)) if item.number == 48));
            assert!(source.lookup.loading);
            assert_eq!(
                view.menu.landing.as_ref().unwrap().prompt.as_deref(),
                Some("Review this")
            );
        });
    });
}
