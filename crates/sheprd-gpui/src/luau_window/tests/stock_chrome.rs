use super::Data;
use moonframe::moonframe_core::{Node, Roots, Workspace};

fn regions<'a>(node: &'a Node, names: &mut Vec<&'a str>) {
    match node {
        Node::View(view) if view.name == "sheprd" => {
            names.extend(view.props.get("region").and_then(Data::as_str));
        }
        Node::Stack(stack) => {
            for child in &stack.children {
                regions(child, names);
            }
        }
        _ => {}
    }
}

#[test]
fn the_stock_mods_mount_classic_controls_and_only_opt_in_to_the_editor() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    workspace.set_host("acp", Data::map([("available", true.into())]));
    for tools in [false, true] {
        workspace.set_host(
            "sheprd",
            Data::map([
                ("sidebar_title_height", 32_f64.into()),
                ("moonframe_tools", tools.into()),
                ("build", Data::map([("worktree", true.into())])),
            ]),
        );
        workspace.flush();
        let activity = if tools { "activity_editor" } else { "activity" };
        for (name, expected) in [
            ("header", &["header"][..]),
            ("activity", &[activity]),
            ("worktrees", &["sidebar_title", "worktrees"]),
            ("actions", &["sidebar_actions"]),
            ("agents", &["agents"]),
            ("devices", &["devices"]),
            ("status", &["status"]),
            ("panel", &["panel"]),
            ("build", &["build"]),
        ] {
            let slot = workspace
                .slot(name)
                .unwrap_or_else(|| panic!("missing {name}"));
            assert!(slot.error().is_none(), "{name}: {:?}", slot.error());
            let node = slot
                .view()
                .unwrap_or_else(|| panic!("missing view for {name}"));
            let mut found = Vec::new();
            regions(node, &mut found);
            assert_eq!(found, expected, "{name}");
        }
    }
}

/// Sheprd leaves the toolkit's `background` transparent on macOS so native
/// pages show through the main window. The "Make it yours" window is a mod
/// window of its own, where that showed black: the stylesheet gives it the
/// theme's dialog surface instead.
#[test]
fn the_make_it_yours_window_stands_on_the_theme_surface() {
    use moonframe::moonframe_core::{Look, Paint, Part, Rules, Token};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let workspace = Workspace::open(Roots::new([root]), true);
    assert!(
        workspace.style_error().is_none(),
        "{:?}",
        workspace.style_error()
    );
    let look = Look {
        class: vec!["feedback-window".into()],
        ..Look::default()
    };
    let background = workspace
        .stylesheet()
        .resolve(Part::Column, &look, false, &Rules::default())
        .base
        .background
        .map(|color| color.paint);
    assert_eq!(background, Some(Paint::Token(Token::Card)));
}

#[test]
fn the_shell_places_the_menu_bar_across_the_top_above_the_sidebar() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let workspace = Workspace::open(Roots::new([root]), true);
    assert!(
        workspace.shell().error().is_none(),
        "{:?}",
        workspace.shell().error()
    );
    let Node::Stack(root_column) = workspace
        .shell()
        .view()
        .unwrap_or_else(|| panic!("missing shell view"))
    else {
        panic!("shell root should be a column");
    };
    let mut first_child_regions = Vec::new();
    regions(
        root_column
            .children
            .first()
            .unwrap_or_else(|| panic!("shell root column is empty")),
        &mut first_child_regions,
    );
    assert_eq!(first_child_regions, ["menu_bar"]);
}

/// The grow and height of the stack directly holding the `region` view, or
/// `None` when no stack holds it.
fn holder_frame(node: &Node, region: &str) -> Option<(bool, Option<f32>)> {
    let Node::Stack(stack) = node else {
        return None;
    };
    let holds = stack.children.iter().any(|child| {
        matches!(child, Node::View(view)
            if view.props.get("region").and_then(Data::as_str) == Some(region))
    });
    if holds {
        return Some((stack.frame.grow, stack.frame.height));
    }
    stack
        .children
        .iter()
        .find_map(|child| holder_frame(child, region))
}

/// The Workspaces title row centers its children, so a view in it gets no
/// height of its own: its holder takes the row's height and the room the
/// Groups button leaves, or the title and its sidebar toggle draw nothing.
#[test]
fn the_sidebar_title_fills_its_row() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    for groups in [false, true] {
        let device = Data::map([
            ("selected", true.into()),
            ("project_groups", Data::List(Vec::new())),
        ]);
        let devices = if groups { vec![device] } else { Vec::new() };
        workspace.set_host(
            "sheprd",
            Data::map([
                ("sidebar_title_height", 32_f64.into()),
                ("devices", Data::List(devices)),
            ]),
        );
        workspace.flush();
        let slot = workspace
            .slot("worktrees")
            .unwrap_or_else(|| panic!("missing worktrees"));
        assert!(slot.error().is_none(), "{:?}", slot.error());
        let node = slot
            .view()
            .unwrap_or_else(|| panic!("missing view for worktrees"));
        assert_eq!(
            holder_frame(node, "sidebar_title"),
            Some((true, Some(32.))),
            "groups: {groups}"
        );
    }
}

/// The right-hand panel of mods' sections is mounted beside the body even
/// while it takes no width, so Sheprd sees the layout draw it and leaves it
/// out of the body, as it does the status bar's mod items.
#[test]
fn the_shell_mounts_the_mod_panel_while_it_is_closed() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let workspace = Workspace::open(Roots::new([root]), true);
    let shell = workspace
        .shell()
        .view()
        .unwrap_or_else(|| panic!("missing shell view"));
    assert!(format!("{shell:?}").contains("Mount(\"panel\")"));
}
