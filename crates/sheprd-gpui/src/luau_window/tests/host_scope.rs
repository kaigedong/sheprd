//! Agent lists narrowed to one host: the Settled Stream's host filter, and a
//! 3-Pane project picked under one host in the native sidebar, which shows
//! that host's agents and not the same project's on another host.

use super::three_pane::slot_texts;
use moonframe::moonframe_core::{Roots, Workspace};

use super::Data;

fn workspace_on(endpoint: &str, host: &str, id: &str) -> Data {
    Data::map([
        ("id", id.into()),
        ("endpoint", endpoint.into()),
        ("host", host.into()),
        ("project_id", "repo:sheprd".into()),
        ("project_name", "sheprd".into()),
        ("repo", "sheprd".into()),
        ("label", "sheprd".into()),
        ("branch", "main".into()),
        ("linked", false.into()),
    ])
}

fn agent_on(endpoint: &str, host: &str, workspace: &str, pane: &str, title: &str) -> Data {
    Data::map([
        ("pane", pane.into()),
        ("endpoint", endpoint.into()),
        ("host", host.into()),
        ("workspace", workspace.into()),
        ("project_id", "repo:sheprd".into()),
        ("project_name", "sheprd".into()),
        ("name", "claude".into()),
        ("title", title.into()),
        ("status", "working".into()),
        ("recency", 10.0.into()),
    ])
}

/// The `sheprd` project on Local and on m4max, one agent on each, with the
/// window in `layout` and the native sidebar's last pick `pick`.
fn open(layout: &str, pick: Option<Data>) -> Workspace {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    let local = workspace_on("local", "Local", "w-local");
    let m4max = workspace_on("ssh:m4max", "m4max", "w-m4max");
    let device = |id: &str, label: &str, ws: &Data| {
        Data::map([
            ("id", id.into()),
            ("label", label.into()),
            ("connected", true.into()),
            ("workspaces", Data::List(vec![ws.clone()])),
        ])
    };
    let mut fields = vec![
        ("moonframe_layouts", true.into()),
        ("section", false.into()),
        ("sidebar_visible", true.into()),
        ("sidebar_title_height", 32_f64.into()),
        ("merge_hosts", false.into()),
        ("multi", true.into()),
        (
            "devices",
            Data::List(vec![
                device("local", "Local", &local),
                device("ssh:m4max", "m4max", &m4max),
            ]),
        ),
        ("workspaces", Data::List(vec![local, m4max])),
        (
            "agents",
            Data::List(vec![
                agent_on("local", "Local", "w-local", "p1", "Local agent"),
                agent_on("ssh:m4max", "m4max", "w-m4max", "p2", "M4max agent"),
            ]),
        ),
    ];
    if let Some(pick) = pick {
        fields.push(("sidebar_pick", pick));
    }
    workspace.set_host("sheprd", Data::map(fields));
    workspace.send(
        "shell",
        "shell",
        Data::map([("set_window_layout", layout.into())]),
    );
    workspace.flush();
    workspace
}

fn shows(texts: &[String], text: &str) -> bool {
    texts.iter().any(|shown| shown == text)
}

#[test]
fn three_pane_project_picked_under_a_host_shows_only_that_hosts_agents() {
    let pick = |endpoint: Option<&str>, seq: f64| {
        let mut fields = vec![
            ("seq", seq.into()),
            ("kind", "project".into()),
            ("project_id", "repo:sheprd".into()),
            ("label", "sheprd".into()),
        ];
        if let Some(endpoint) = endpoint {
            fields.push(("endpoint", endpoint.into()));
        }
        Data::map(fields)
    };

    let local = slot_texts(
        &open("three_pane", Some(pick(Some("local"), 1.))),
        "settled_agents",
    );
    assert!(
        shows(&local, "Local agent") && !shows(&local, "M4max agent"),
        "sheprd picked under Local: {local:?}"
    );

    // The merged project list picks the project on every host.
    let merged = slot_texts(&open("three_pane", Some(pick(None, 1.))), "settled_agents");
    assert!(
        shows(&merged, "Local agent") && shows(&merged, "M4max agent"),
        "sheprd picked across hosts: {merged:?}"
    );
}

#[test]
fn settled_stream_filters_agents_by_host() {
    let mut workspace = open("settled_stream", None);
    let all = slot_texts(&workspace, "settled_agents");
    assert!(
        shows(&all, "All hosts") && shows(&all, "Local agent") && shows(&all, "M4max agent"),
        "every host by default: {all:?}"
    );

    let pick = |workspace: &mut Workspace, host: &str| {
        workspace.send(
            "settled_agents",
            "settled_agents",
            Data::map([("set_host", host.into())]),
        );
        workspace.flush();
        slot_texts(workspace, "settled_agents")
    };
    let m4max = pick(&mut workspace, "ssh:m4max");
    assert!(
        shows(&m4max, "M4max agent") && !shows(&m4max, "Local agent"),
        "only m4max's agents: {m4max:?}"
    );
    let again = pick(&mut workspace, "all");
    assert!(
        shows(&again, "Local agent") && shows(&again, "M4max agent"),
        "All hosts shows every agent again: {again:?}"
    );
}

#[test]
fn three_pane_has_no_host_filter() {
    let texts = slot_texts(&open("three_pane", None), "settled_agents");
    assert!(
        !shows(&texts, "All hosts"),
        "3-Pane narrows by host from its sidebar: {texts:?}"
    );
}
