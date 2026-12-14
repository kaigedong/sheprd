use crate::{
    browser::Store,
    core_terminals::spaces::{Answer, CoreSync, Host, Job, Shared, tests::id},
};
use gpui::{TestAppContext, prelude::*};
use sheprd_backend::{AgentStatus, RunState, TerminalInfo};
use sheprd_session::spaces::{Adopted, Edit, Spaces};
use std::time::{Duration, Instant};

#[gpui::test]
fn a_closed_phone_workspace_cannot_be_readopted_from_stale_terminal_labels(
    cx: &mut TestAppContext,
) {
    use crate::sidebar::layout_tests::{SidebarFixture, fixture_window};
    let (fixture, cx) =
        cx.add_window_view(|window, cx| SidebarFixture(cx.new(|cx| fixture_window(window, cx))));
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    let scope = view.read_with(cx, |view, _| {
        crate::browser::scope(&view.endpoints[view.core_host().unwrap()])
    });
    let folder = if cfg!(windows) { r"C:\work" } else { "/work" };
    let mut sync = CoreSync::new(scope.clone());
    let mut store = Store::default();
    let now = Instant::now();
    assert!(matches!(sync.next(&store, now), Some(Job::Migrate(_))));
    let mut spaces = Spaces::from_value(serde_json::json!({
        "format": 1,
        "workspaces": [{"id":"space-phone","label":"work","cwd":folder}],
        "tabs": [{"id":"tab-phone","workspace_id":"space-phone","panes":"t1"}]
    }))
    .unwrap();
    let answer = |spaces, version, adopted| {
        Ok(Answer {
            spaces,
            version,
            adopted,
            reset: false,
        })
    };
    sync.finish(
        &mut store,
        answer(spaces.clone(), 1, Some(Adopted::default())),
        now,
    );
    assert!(store.kept_workspace(&scope, "space-phone").is_some());
    assert!(sync.blocks_adoption(&id("t1")));

    // The shared document sees the close before the terminal listing does.
    spaces
        .apply(Edit::ForgetWorkspace {
            id: "space-phone".into(),
        })
        .unwrap();
    let later = now + Duration::from_secs(3);
    assert_eq!(sync.next(&store, later), Some(Job::Read));
    sync.finish(&mut store, answer(spaces, 2, None), later);
    assert!(store.kept_workspace(&scope, "space-phone").is_none());
    let labelled = |name| TerminalInfo {
        agent: AgentStatus::Unknown,
        cwd: None,
        foreground: None,
        id: id(name),
        labels: [(
            sheprd_session::NEW_WORKSPACE_LABEL.to_owned(),
            folder.to_owned(),
        )]
        .into(),
        name: None,
        reporter: None,
        state: RunState::Running,
        title: None,
    };
    cx.update(|_, cx| {
        let mut shared = Shared::default();
        shared.hosts.insert(Host::Local, (sync, None));
        cx.set_global(shared);
        cx.set_global(store);
        view.update(cx, |view, cx| {
            view.core_terminals.infos.insert(labelled("t1"));
            view.adopt_labelled_terminals(true, cx);
            assert!(cx.global::<Store>().tabs().next().is_none());

            // A new terminal for the same path is a separate request.
            view.core_terminals.infos.insert(labelled("t2"));
            view.adopt_labelled_terminals(true, cx);
            let store = cx.global::<Store>();
            let tab = store.tabs().next().unwrap();
            assert_eq!(
                store.kept_workspace(&scope, &tab.workspace_id).unwrap().cwd,
                folder
            );
            assert_eq!(store.tabs().count(), 1);
        });
    });
}
