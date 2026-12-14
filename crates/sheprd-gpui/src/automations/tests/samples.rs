//! The Samples tab drawn headless from fixture reads.
use super::*;
use crate::sidebar::layout_tests::SidebarFixture;
use gpui::{AppContext as _, Entity, Modifiers, VisualTestContext, px, size};

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("no {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    section::draw(cx);
}

#[gpui::test]
fn samples_tab_lists_built_in_samples_and_toggles_script_preview(cx: &mut gpui::TestAppContext) {
    let (view, cx) = section::window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.automations.install_for_test(
                wanted(Machine::Local, "This computer"),
                Read::Ready(Arc::new(status())),
            );
            view.show_activity_panel(ActivityPanel::Automations, window, cx);
        });
    });
    section::draw(cx);

    click(cx, "automations-mode-samples");
    assert!(cx.debug_bounds("automations-samples").is_some());
    assert!(cx.debug_bounds("automations-samples-no-repo").is_none());

    // The header names the repositories automations run on and lists them.
    click(cx, "automations-repos");
    let button = cx.debug_bounds("automations-repos").unwrap();
    let list = cx.debug_bounds("automations-repos-list").unwrap();
    assert!(
        list.top() >= button.bottom(),
        "{list:?} overlaps {button:?}"
    );
    assert!(cx.debug_bounds("automations-repo-0").is_some());
    assert!(cx.debug_bounds("automations-repo-1").is_none());
    click(cx, "automations-repos");
    assert!(cx.debug_bounds("automations-repos-list").is_none());
    for sample in sheprd_automation::samples::ALL {
        assert!(
            cx.debug_bounds(sample.id).is_some(),
            "missing sample card {}",
            sample.id
        );
    }
    assert!(cx.debug_bounds("automations-sample-add-0").is_some());
    assert!(cx.debug_bounds("automations-sample-source").is_none());

    click(cx, "automations-sample-toggle-0");
    assert!(cx.debug_bounds("automations-sample-source").is_some());
    click(cx, "automations-sample-toggle-0");
    assert!(cx.debug_bounds("automations-sample-source").is_none());
}

#[gpui::test]
fn already_installed_sample_shows_added_chip(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
            view.config.sidebar_style.activity_bar = true;
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    cx.simulate_resize(size(px(1100.), px(800.)));
    let view: Entity<SheprdWindow> = cx.update(|_, cx| fixture.read(cx).0.clone());

    let personal = |name: &str, state| ScriptStatus {
        path: format!("/home/me/.config/herdr-automate/automations/{name}.luau"),
        repo: None,
        ..script(name, state)
    };
    let mut installed = status();
    installed
        .scripts
        .push(personal("pr-greptile-five", ScriptState::AwaitingApproval));
    installed
        .scripts
        .push(personal("pr-fix-ci", ScriptState::Active));
    // An older copy inside one repository runs only there, so Add still
    // offers the personal copy that runs on every chosen repository.
    installed
        .scripts
        .push(script("triage-issues", ScriptState::Active));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.automations.install_for_test(
                wanted(Machine::Local, "This computer"),
                Read::Ready(Arc::new(installed)),
            );
            view.show_activity_panel(ActivityPanel::Automations, window, cx);
            view.automations.mode = super::super::Mode::Samples;
        });
    });
    section::draw(cx);

    // Unapproved installed sample offers direct Review & approve; active one
    // shows Added. The PR gate, the approval and the space review come first
    // and are not installed.
    assert!(cx.debug_bounds("automations-sample-add-0").is_some());
    assert!(cx.debug_bounds("automations-sample-add-1").is_some());
    assert!(cx.debug_bounds("automations-sample-add-2").is_some());
    assert!(cx.debug_bounds("automations-sample-review-3").is_some());
    assert!(cx.debug_bounds("automations-sample-add-3").is_none());
    assert!(cx.debug_bounds("automations-sample-added-4").is_some());
    assert!(cx.debug_bounds("automations-sample-add-4").is_none());
    assert!(cx.debug_bounds("automations-sample-add-5").is_some());
}

#[gpui::test]
fn samples_install_as_personal_scripts_and_wait_for_chosen_repositories(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = section::window(cx);
    let mut none_chosen = status();
    none_chosen.repos.clear();
    none_chosen.scripts.clear();
    let mut personal = script("pr-gate", ScriptState::Active);
    personal.path = "/home/me/.config/herdr-automate/automations/pr-gate.luau".to_owned();
    personal.repo = None;
    none_chosen.scripts.push(personal);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.automations.install_for_test(
                wanted(Machine::Local, "This computer"),
                Read::Ready(Arc::new(none_chosen)),
            );
            view.show_activity_panel(ActivityPanel::Automations, window, cx);
            view.automations.mode = super::super::Mode::Samples;
        });
    });
    section::draw(cx);

    assert!(cx.debug_bounds("automations-samples-no-repo").is_some());
    assert!(cx.debug_bounds("automations-sample-added-0").is_some());
    assert!(cx.debug_bounds("automations-sample-add-1").is_some());
    view.read_with(cx, |view, _| {
        assert_eq!(view.automation_repo_count(), 0);
        // Only the personal script names no repository, so none is listed.
        assert!(view.automation_repo_rows().is_empty());
    });
}

#[gpui::test]
fn ticking_a_repository_registers_it_and_unticking_removes_it(cx: &mut gpui::TestAppContext) {
    let (view, cx) = section::window(cx);
    let mut known = status();
    // Registered twice, as earlier installs could leave it: unticking the
    // row removes both, or it would tick itself again.
    known.repos = vec!["/repo".to_owned(), "/repo/".to_owned()];
    known.scripts.push(ScriptStatus {
        repo: Some("/other".to_owned()),
        ..script("lint", ScriptState::Active)
    });
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.automations.install_for_test(
                wanted(Machine::Local, "This computer"),
                Read::Ready(Arc::new(known)),
            );
        });
    });
    view.read_with(cx, |view, _| {
        let rows = view.automation_repo_rows();
        let actions: Vec<(&str, Action)> =
            rows.iter().map(|row| (row.name(), row.action())).collect();
        assert_eq!(
            actions,
            [
                (
                    "other",
                    Action::RepoAdd {
                        path: "/other".to_owned()
                    }
                ),
                (
                    "repo",
                    Action::RepoRemove {
                        paths: vec!["/repo".to_owned(), "/repo/".to_owned()]
                    }
                ),
            ]
        );
    });
    assert_eq!(
        Action::RepoAdd {
            path: "/other".to_owned()
        }
        .args(),
        ["repo", "add", "/other"]
    );
    assert_eq!(
        Action::RepoRemove {
            paths: vec!["/a".to_owned(), "/b".to_owned()]
        }
        .args(),
        ["repo", "remove", "/a", "/b"]
    );
    assert_eq!(
        Action::InstallSample {
            id: "pr-gate".to_owned(),
            repo: None
        }
        .args(),
        ["install-sample", "pr-gate"]
    );
}

#[gpui::test]
fn a_sample_goes_to_every_host_with_chosen_repositories(cx: &mut gpui::TestAppContext) {
    let (view, cx) = section::window(cx);
    let mut here = status();
    here.scripts.clear();
    let mut personal = script("pr-gate", ScriptState::Active);
    personal.path = "/home/me/.config/herdr-automate/automations/pr-gate.luau".to_owned();
    personal.repo = None;
    here.scripts.push(personal);
    let mut pi = status();
    pi.scripts.clear();
    pi.repos = vec!["/srv/app".to_owned()];
    let mut idle = status();
    idle.scripts.clear();
    idle.repos.clear();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.automations.install_for_test(
                wanted(Machine::Local, "This computer"),
                Read::Ready(Arc::new(here)),
            );
            view.automations.install_for_test(
                wanted(Machine::Ssh("pi".into()), "pi"),
                Read::Ready(Arc::new(pi)),
            );
            view.automations.install_for_test(
                wanted(Machine::Ssh("idle".into()), "idle"),
                Read::Ready(Arc::new(idle)),
            );
            view.show_activity_panel(ActivityPanel::Automations, window, cx);
            view.automations.mode = super::super::Mode::Samples;
        });
    });
    section::draw(cx);

    view.read_with(cx, |view, _| {
        let hosts: Vec<&Machine> = view
            .sample_hosts()
            .into_iter()
            .map(|host| &host.machine)
            .collect();
        // The host with no chosen repository gets no copy.
        assert_eq!(hosts, [&Machine::Local, &Machine::Ssh("pi".into())]);
    });
    // Installed here but not on pi, so the PR gate still offers Add.
    assert!(cx.debug_bounds("automations-sample-add-0").is_some());
    assert!(cx.debug_bounds("automations-sample-added-0").is_none());

    // Synced, a sample goes here only: sync copies it to the others.
    view.update(cx, |view, cx| {
        view.config.automations.sync_personal = true;
        cx.notify();
    });
    section::draw(cx);
    view.read_with(cx, |view, _| {
        let hosts: Vec<&Machine> = view
            .sample_hosts()
            .into_iter()
            .map(|host| &host.machine)
            .collect();
        assert_eq!(hosts, [&Machine::Local]);
    });
    assert!(cx.debug_bounds("automations-sample-added-0").is_some());
}
