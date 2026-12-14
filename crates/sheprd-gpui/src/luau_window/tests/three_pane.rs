use super::{Action, Data, action};
use moonframe::moonframe_core::{Node, Roots, Workspace};

fn texts<'a>(node: &'a Node, found: &mut Vec<&'a str>) {
    match node {
        Node::Text(text) => found.push(&text.text),
        Node::Stack(stack) => {
            for child in &stack.children {
                texts(child, found);
            }
        }
        Node::Split(split) => {
            for pane in &split.panes {
                for child in &pane.children {
                    texts(child, found);
                }
            }
        }
        Node::Popover(popover) => {
            for child in &popover.anchor {
                texts(child, found);
            }
            texts(&popover.content, found);
        }
        Node::List(list) => {
            for row in &list.rows {
                texts(row, found);
            }
        }
        _ => {}
    }
}

fn regions<'a>(node: &'a Node, found: &mut Vec<&'a str>) {
    match node {
        Node::View(view) if view.name == "sheprd" => {
            found.extend(view.props.get("region").and_then(Data::as_str));
        }
        Node::Stack(stack) => {
            for child in &stack.children {
                regions(child, found);
            }
        }
        _ => {}
    }
}

fn find_text_lines(node: &Node, needle: &str) -> Option<Option<u8>> {
    match node {
        Node::Text(text) if text.text == needle => Some(text.lines),
        Node::Stack(stack) => stack
            .children
            .iter()
            .find_map(|child| find_text_lines(child, needle)),
        Node::Split(split) => split
            .panes
            .iter()
            .flat_map(|p| &p.children)
            .find_map(|child| find_text_lines(child, needle)),
        Node::Popover(popover) => popover
            .anchor
            .iter()
            .find_map(|child| find_text_lines(child, needle))
            .or_else(|| find_text_lines(&popover.content, needle)),
        Node::List(list) => list
            .rows
            .iter()
            .find_map(|row| find_text_lines(row, needle)),
        _ => None,
    }
}

fn has_icon(node: &Node, needle: &str) -> bool {
    match node {
        Node::Icon(icon) => icon.name.name() == needle,
        Node::Stack(stack) => stack.children.iter().any(|child| has_icon(child, needle)),
        Node::Split(split) => split
            .panes
            .iter()
            .flat_map(|p| &p.children)
            .any(|child| has_icon(child, needle)),
        Node::Popover(popover) => {
            popover.anchor.iter().any(|child| has_icon(child, needle))
                || has_icon(&popover.content, needle)
        }
        Node::List(list) => list.rows.iter().any(|row| has_icon(row, needle)),
        _ => false,
    }
}

fn scroll_column_keyed_children(node: &Node) -> Vec<String> {
    match node {
        Node::List(list) => list
            .rows
            .iter()
            .filter_map(|child| match child {
                Node::Stack(s) => s.key.clone(),
                _ => None,
            })
            .collect(),
        Node::Stack(stack) if stack.frame.scroll != moonframe::moonframe_core::Scroll::No => stack
            .children
            .iter()
            .filter_map(|child| match child {
                Node::Stack(s) => s.key.clone(),
                _ => None,
            })
            .collect(),
        Node::Stack(stack) => stack
            .children
            .iter()
            .find_map(|child| {
                let keys = scroll_column_keyed_children(child);
                (!keys.is_empty()).then_some(keys)
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn find_list<'a>(node: &'a Node, id: &str) -> Option<&'a moonframe::moonframe_core::List> {
    match node {
        Node::List(list) if list.id == id => Some(list),
        Node::Stack(stack) => stack.children.iter().find_map(|c| find_list(c, id)),
        Node::Split(split) => split
            .panes
            .iter()
            .flat_map(|p| &p.children)
            .find_map(|c| find_list(c, id)),
        _ => None,
    }
}

fn count_pointer_and_popovers(node: &Node) -> (usize, usize) {
    match node {
        Node::Stack(stack) => {
            let mut ptr = usize::from(stack.pointer.is_some());
            let mut pop = 0;
            for child in &stack.children {
                let (c_ptr, c_pop) = count_pointer_and_popovers(child);
                ptr += c_ptr;
                pop += c_pop;
            }
            (ptr, pop)
        }
        Node::List(list) => list.rows.iter().fold((0, 0), |(p, q), row| {
            let (rp, rq) = count_pointer_and_popovers(row);
            (p + rp, q + rq)
        }),
        Node::Popover(popover) => {
            let (mut p, mut q) = (0, 1);
            for child in &popover.anchor {
                let (cp, cq) = count_pointer_and_popovers(child);
                p += cp;
                q += cq;
            }
            let (cp, cq) = count_pointer_and_popovers(&popover.content);
            (p + cp, q + cq)
        }
        Node::Split(split) => {
            split
                .panes
                .iter()
                .flat_map(|pane| &pane.children)
                .fold((0, 0), |(p, q), child| {
                    let (cp, cq) = count_pointer_and_popovers(child);
                    (p + cp, q + cq)
                })
        }
        _ => (0, 0),
    }
}

pub(super) fn slot_texts(workspace: &Workspace, name: &str) -> Vec<String> {
    let slot = workspace
        .slot(name)
        .unwrap_or_else(|| panic!("missing {name} slot"));
    assert!(slot.error().is_none(), "{name}: {:?}", slot.error());
    let view = slot.view().unwrap_or_else(|| panic!("missing {name} view"));
    let mut out = Vec::new();
    texts(view, &mut out);
    out.into_iter().map(str::to_owned).collect()
}

#[test]
fn three_pane_keeps_native_left_sidebar_and_shows_ios_style_scoped_agents() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    workspace.set_host(
        "sheprd_theme",
        Data::map([
            ("background", "#ffffff".into()),
            ("surface", "#f8f9fa".into()),
            ("sidebar", "#f3f4f6".into()),
            ("foreground", "#111827".into()),
            ("muted", "#6b7280".into()),
            ("active", "#e5e7eb".into()),
            ("accent", "#2563eb".into()),
            ("on_accent", "#ffffff".into()),
        ]),
    );

    let ws_main = Data::map([
        ("id", "w-main".into()),
        ("endpoint", "local".into()),
        ("host", "Local".into()),
        ("project_id", "repo:sheprd".into()),
        ("project_name", "sheprd".into()),
        ("repo", "sheprd".into()),
        ("label", "sheprd".into()),
        ("branch", "main".into()),
        ("linked", false.into()),
        ("focused", true.into()),
    ]);
    let ws_wt = Data::map([
        ("id", "w-wt".into()),
        ("endpoint", "local".into()),
        ("host", "Local".into()),
        ("project_id", "repo:sheprd".into()),
        ("project_name", "sheprd".into()),
        ("repo", "sheprd".into()),
        ("label", "feat-ux".into()),
        ("branch", "feat/ux".into()),
        ("pr", "#1935".into()),
        ("added", "+42".into()),
        ("linked", true.into()),
    ]);
    let ws_studio = Data::map([
        ("id", "w-studio".into()),
        ("endpoint", "ssh:studio".into()),
        ("host", "studio".into()),
        ("project_id", "repo:moltis".into()),
        ("project_name", "moltis".into()),
        ("repo", "moltis".into()),
        ("label", "moltis".into()),
        ("branch", "main".into()),
        ("linked", false.into()),
    ]);

    let dev_local = Data::map([
        ("id", "local".into()),
        ("label", "Local".into()),
        ("connected", true.into()),
        ("selected", true.into()),
        (
            "workspaces",
            Data::List(vec![ws_main.clone(), ws_wt.clone()]),
        ),
    ]);
    let dev_studio = Data::map([
        ("id", "ssh:studio".into()),
        ("label", "studio".into()),
        ("connected", true.into()),
        ("selected", false.into()),
        ("workspaces", Data::List(vec![ws_studio.clone()])),
    ]);

    let agent = |pane: &str,
                 ep: &str,
                 host: &str,
                 ws: &str,
                 proj: &str,
                 title: &str,
                 preview: &str,
                 time_label: &str,
                 status: &str,
                 recency: f64| {
        Data::map([
            ("pane", pane.into()),
            ("endpoint", ep.into()),
            ("host", host.into()),
            ("workspace", ws.into()),
            ("project_id", format!("repo:{proj}").into()),
            ("project_name", proj.into()),
            ("name", "Antigravity".into()),
            ("title", title.into()),
            ("preview", preview.into()),
            ("time_label", time_label.into()),
            ("status", status.into()),
            ("recency", recency.into()),
            ("drafted", (pane == "p1").into()),
        ])
    };
    let agents = vec![
        agent(
            "p1",
            "local",
            "Local",
            "w-main",
            "sheprd",
            "Main agent one",
            "Tests are green.",
            "12m",
            "idle",
            10.0,
        ),
        agent(
            "p2",
            "local",
            "Local",
            "w-main",
            "sheprd",
            "Main agent two",
            "Designing the async server side now",
            "1m",
            "done",
            40.0,
        ),
        agent(
            "p3",
            "local",
            "Local",
            "w-wt",
            "sheprd",
            "Worktree agent",
            "Waiting for permission to run cargo test",
            "2:14",
            "blocked",
            20.0,
        ),
        agent(
            "p4",
            "ssh:studio",
            "studio",
            "w-studio",
            "moltis",
            "Studio agent",
            "Rerunning now compiled",
            "23:57",
            "working",
            30.0,
        ),
    ];

    let set_sheprd = |ws: &mut Workspace, sidebar_pick: Option<Data>| {
        let mut fields = vec![
            ("moonframe_layouts", true.into()),
            ("section", false.into()),
            ("sidebar_visible", true.into()),
            ("sidebar_title_height", 32_f64.into()),
            ("merge_hosts", true.into()),
            ("multi", true.into()),
            (
                "devices",
                Data::List(vec![dev_local.clone(), dev_studio.clone()]),
            ),
            (
                "workspaces",
                Data::List(vec![ws_main.clone(), ws_wt.clone(), ws_studio.clone()]),
            ),
            ("agents", Data::List(agents.clone())),
        ];
        if let Some(pick) = sidebar_pick {
            fields.push(("sidebar_pick", pick));
        }
        ws.set_host("sheprd", Data::map(fields));
    };

    set_sheprd(&mut workspace, None);
    workspace.send(
        "shell",
        "shell",
        Data::map([("set_window_layout", "three_pane".into())]),
    );
    workspace.flush();

    // Left Spaces pane stays 100% native (`region = "worktrees"`).
    let wt_view = workspace
        .slot("worktrees")
        .and_then(|s| s.view())
        .unwrap_or_else(|| panic!("missing worktrees view"));
    let mut wt_regions = Vec::new();
    regions(wt_view, &mut wt_regions);
    assert_eq!(wt_regions, vec!["sidebar_title", "worktrees"]);

    // Middle pane defaults to Recent sort (newest first), shows title + `host · preview` (3 lines) + time,
    // and omits harness names, project names, worktree names, PR/diff counts, and inline Settle buttons.
    let all_agents = slot_texts(&workspace, "settled_agents");
    let pos = |needle: &str| {
        all_agents
            .iter()
            .position(|t| t == needle)
            .unwrap_or_else(|| panic!("expected `{needle}` in {all_agents:?}"))
    };
    assert!(
        pos("Main agent two") < pos("Studio agent")
            && pos("Studio agent") < pos("Worktree agent")
            && pos("Worktree agent") < pos("Main agent one"),
        "expected default Recent sort newest-first, got: {all_agents:?}"
    );
    for expected in [
        "Recent",
        "Priority",
        "Workspace",
        "Local · Designing the async server side now",
        "studio · Rerunning now compiled",
        "1m",
        "23:57",
    ] {
        assert!(
            all_agents.iter().any(|t| t == expected),
            "expected `{expected}` in 3-pane agent list, got: {all_agents:?}"
        );
    }
    for forbidden in [
        "Antigravity",
        "Draft",
        "Settle ✓",
        "#1935",
        "+42",
        "sheprd",
        "moltis",
        "feat-ux",
    ] {
        assert!(
            !all_agents.iter().any(|t| t == forbidden),
            "3-pane agent list should not render `{forbidden}`, got: {all_agents:?}"
        );
    }
    let agents_view = workspace
        .slot("settled_agents")
        .and_then(|s| s.view())
        .unwrap_or_else(|| panic!("missing settled_agents view"));
    let list = find_list(agents_view, "settled-3p")
        .unwrap_or_else(|| panic!("expected 3-pane agent feed to use virtualized ui.list"));
    assert_eq!(
        list.count, 4,
        "expected virtualized list to contain all 4 active agents"
    );
    let (pointer_nodes, popover_nodes) = count_pointer_and_popovers(agents_view);
    assert_eq!(
        pointer_nodes, 0,
        "3-pane agent cards must not attach pointer/hover Luau handlers that fire while scrolling"
    );
    assert_eq!(
        popover_nodes, 0,
        "closed context menus must not allocate ui.popover subtrees on every card"
    );
    assert!(
        has_icon(agents_view, "pencil"),
        "expected drafted agent to show a pencil icon instead of Draft text"
    );
    assert_eq!(
        find_text_lines(agents_view, "Local · Designing the async server side now"),
        Some(Some(3)),
        "expected host · preview text to use 3-line clamp"
    );
    let card_keys = scroll_column_keyed_children(agents_view);
    assert_eq!(
        card_keys,
        vec![
            "ag_local_p2",
            "ag_ssh_studio_p4",
            "ag_local_p3",
            "ag_local_p1",
        ],
        "3-pane agent cards must be keyed direct children of the scroll column so scroll stays anchored"
    );

    // Selecting a completed agent and then another agent must neither auto-remove cards nor reorder ties.
    workspace.send(
        "settled_agents",
        "settled_agents",
        Data::map([(
            "select_agent",
            Data::map([
                ("key", "local/p2".into()),
                ("pane", "p2".into()),
                ("endpoint", "local".into()),
                ("workspace", "w-main".into()),
                ("project_id", "repo:sheprd".into()),
                ("status", "done".into()),
                ("unread", true.into()),
            ]),
        )]),
    );
    workspace.flush();
    workspace.send(
        "settled_agents",
        "settled_agents",
        Data::map([(
            "select_agent",
            Data::map([
                ("key", "local/p1".into()),
                ("pane", "p1".into()),
                ("endpoint", "local".into()),
                ("workspace", "w-main".into()),
                ("project_id", "repo:sheprd".into()),
                ("status", "idle".into()),
                ("unread", false.into()),
            ]),
        )]),
    );
    workspace.flush();
    let after_select = slot_texts(&workspace, "settled_agents");
    assert!(
        !after_select.iter().any(|t| t == "Settled"),
        "selecting agents must not auto-settle and shift the list: {after_select:?}"
    );
    let after_keys = scroll_column_keyed_children(
        workspace
            .slot("settled_agents")
            .and_then(|s| s.view())
            .unwrap_or_else(|| panic!("missing settled_agents view")),
    );
    assert_eq!(
        after_keys, card_keys,
        "selecting an agent must preserve the exact agent list order"
    );

    // Selecting a project on the native left sidebar scopes Pane 2 to that project's agents.
    set_sheprd(
        &mut workspace,
        Some(Data::map([
            ("seq", 1_f64.into()),
            ("kind", "project".into()),
            ("project_id", "repo:sheprd".into()),
            ("label", "sheprd".into()),
        ])),
    );
    workspace.flush();
    let proj_agents = slot_texts(&workspace, "settled_agents");
    assert!(
        proj_agents.iter().any(|t| t == "PROJECT")
            && proj_agents.iter().any(|t| t == "Main agent two")
            && proj_agents.iter().any(|t| t == "Worktree agent")
            && !proj_agents.iter().any(|t| t == "Studio agent"),
        "expected project pick from native sidebar to scope to sheprd agents, got: {proj_agents:?}"
    );

    // Selecting a linked worktree scopes Pane 2 to that worktree's agents.
    set_sheprd(
        &mut workspace,
        Some(Data::map([
            ("seq", 2_f64.into()),
            ("kind", "workspace".into()),
            ("endpoint", "local".into()),
            ("workspace", "w-wt".into()),
            ("project_id", "repo:sheprd".into()),
            ("label", "feat-ux".into()),
        ])),
    );
    workspace.flush();
    let wt_agents = slot_texts(&workspace, "settled_agents");
    assert!(
        wt_agents.iter().any(|t| t == "WORKTREE")
            && wt_agents.iter().any(|t| t == "Worktree agent")
            && !wt_agents.iter().any(|t| t == "Main agent two"),
        "expected worktree pick to scope strictly to w-wt, got: {wt_agents:?}"
    );

    // Clicking `× All` clears the scope back to all agents.
    workspace.send(
        "settled_agents",
        "settled_agents",
        Data::map([("clear_scope", true.into()), ("clear_seq", 2_f64.into())]),
    );
    workspace.flush();
    let cleared = slot_texts(&workspace, "settled_agents");
    assert!(
        cleared.iter().any(|t| t == "Studio agent")
            && cleared.iter().any(|t| t == "Main agent two"),
        "expected clear_scope to restore all agents, got: {cleared:?}"
    );

    // Switching to Priority sort groups by Needs you / Done / Working / Idle.
    workspace.send(
        "settled_agents",
        "settled_agents",
        Data::map([("set_sort", "priority".into())]),
    );
    workspace.flush();
    let prio = slot_texts(&workspace, "settled_agents");
    let p_pos = |needle: &str| {
        prio.iter()
            .position(|t| t == needle)
            .unwrap_or_else(|| panic!("expected `{needle}` in priority view: {prio:?}"))
    };
    assert!(
        p_pos("Needs you") < p_pos("Worktree agent")
            && p_pos("Worktree agent") < p_pos("Done")
            && p_pos("Done") < p_pos("Main agent two"),
        "expected iOS-style priority sections, got: {prio:?}"
    );

    // Right-click menu Settle moves the agent into Settled.
    workspace.send(
        "settled_agents",
        "settled_agents",
        Data::map([(
            "open_menu",
            Data::map([
                ("key", "local/p1".into()),
                ("pane", "p1".into()),
                ("endpoint", "local".into()),
                ("workspace", "w-main".into()),
                ("project_id", "repo:sheprd".into()),
                ("settled", false.into()),
            ]),
        )]),
    );
    workspace.flush();
    let menu_view = workspace
        .slot("settled_agents")
        .and_then(|s| s.view())
        .unwrap_or_else(|| panic!("missing settled_agents view with open menu"));
    assert_eq!(
        count_pointer_and_popovers(menu_view).1,
        1,
        "opening a context menu should construct a popover only for the targeted card"
    );
    workspace.send(
        "settled_agents",
        "settled_agents",
        Data::map([("menu_pick", "settle".into())]),
    );
    workspace.flush();
    let after_settle = slot_texts(&workspace, "settled_agents");
    assert!(
        after_settle.iter().any(|t| t == "Settled"),
        "expected right-click Settle to move agent into Settled section, got: {after_settle:?}"
    );

    // Hovering / leaving an agent card parses into RevealWorkspace actions for the native sidebar.
    assert_eq!(
        action(&Data::map([
            ("reveal_workspace", "w-wt".into()),
            ("endpoint", "local".into()),
        ])),
        Some(Action::RevealWorkspace {
            endpoint: Some("local".into()),
            workspace: Some("w-wt".into()),
        })
    );
    assert_eq!(
        action(&Data::map([("clear_reveal_workspace", true.into())])),
        Some(Action::RevealWorkspace {
            endpoint: None,
            workspace: None,
        })
    );
}

fn collect_mounts<'a>(node: &'a Node, found: &mut Vec<&'a str>) {
    match node {
        Node::Mount(name) => found.push(name.as_str()),
        Node::Stack(stack) => {
            for child in &stack.children {
                collect_mounts(child, found);
            }
        }
        Node::Split(split) => {
            for pane in &split.panes {
                for child in &pane.children {
                    collect_mounts(child, found);
                }
            }
        }
        _ => {}
    }
}

#[test]
fn moonframe_layouts_defaults_off_to_classic_shell_and_enables_live() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    workspace.set_host(
        "sheprd",
        Data::map([
            ("moonframe_layouts", false.into()),
            ("sidebar_visible", true.into()),
            ("agents_list", true.into()),
            ("workspaces", Data::List(Vec::new())),
            ("agents", Data::List(Vec::new())),
        ]),
    );
    workspace.send(
        "shell",
        "shell",
        Data::map([("set_window_layout", "three_pane".into())]),
    );
    workspace.flush();

    let off_view = workspace
        .shell()
        .view()
        .unwrap_or_else(|| panic!("missing shell view when moonframe_layouts is off"));
    let mut off_mounts = Vec::new();
    collect_mounts(off_view, &mut off_mounts);
    for forbidden in ["settled_agents", "move_cue", "war_room"] {
        assert!(
            !off_mounts.contains(&forbidden),
            "expected `{forbidden}` to stay unmounted while moonframe_layouts is off, got: {off_mounts:?}"
        );
    }
    let mut off_texts = Vec::new();
    texts(off_view, &mut off_texts);
    assert!(
        !off_texts.contains(&"Three-Pane") && !off_texts.contains(&"Settled Stream"),
        "expected layout switcher to stay hidden while moonframe_layouts is off, got: {off_texts:?}"
    );
    let mut off_regions = Vec::new();
    regions(off_view, &mut off_regions);
    assert!(
        !off_regions.contains(&"host"),
        "expected zero-size host anchor to stay omitted while moonframe_layouts is off, got: {off_regions:?}"
    );

    // Flipping `moonframe_layouts = true` enables the layout switcher and selected layout live.
    workspace.set_host(
        "sheprd",
        Data::map([
            ("moonframe_layouts", true.into()),
            ("sidebar_visible", true.into()),
            ("agents_list", true.into()),
            ("workspaces", Data::List(Vec::new())),
            ("agents", Data::List(Vec::new())),
        ]),
    );
    workspace.flush();
    let on_view = workspace
        .shell()
        .view()
        .unwrap_or_else(|| panic!("missing shell view when moonframe_layouts is on"));
    let mut on_mounts = Vec::new();
    collect_mounts(on_view, &mut on_mounts);
    assert!(
        on_mounts.contains(&"settled_agents") && on_mounts.contains(&"move_cue"),
        "expected experimental layouts to mount once moonframe_layouts is enabled, got: {on_mounts:?}"
    );
    let mut on_texts = Vec::new();
    texts(on_view, &mut on_texts);
    assert!(
        on_texts.contains(&"Three-Pane"),
        "expected layout switcher to show active layout once enabled, got: {on_texts:?}"
    );
}
