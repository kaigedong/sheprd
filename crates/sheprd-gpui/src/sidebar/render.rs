//! Laying out the sidebar: the two lists, their headings, and the drag handle
//! that resizes the panel. Render works from prepared state and the bounded
//! caches only.

use super::{
    HOST_ARROW_WIDTH, STATUS_WIDTH,
    agents::Indicators,
    agents::groups::agents_group,
    agents_sort,
    cell::{Cell, Fold, RowContext, RowData, WorkspaceRow, layout_for},
    cull, label_text, layout, line_height,
    reorder::MixedPlan,
    repository,
    row::{RowBadge, RowIcon, RowLift, RowTree, shared_mark::SharedMark},
    scaled, sidebar_width, sticky,
    tokens::{self, SpaceContext},
    workspaces::{
        displayed_workspace_status, visible_workspace_rows, workspace_badge_with_saved_pr,
        workspace_label, workspace_note,
    },
};
use crate::direction::Logical;
use crate::i18n::fl;
use crate::{
    Command, NavigationTarget, SheprdWindow, avatars::Checkout, config::AgentsPlacement,
    fonts::StyledFont,
};
use gpui::{prelude::*, *};

mod actions;
mod agent_rows;
mod device_tree;
mod edges;
mod fold_hosts;
mod header;
mod lines_under;
mod menu_overlay;
mod merged;
mod nested_agents;
mod nesting;
mod older_row;
mod project_header;
mod sections;

pub(super) use header::header;
pub(crate) use nested_agents::NestedReveal;

impl SheprdWindow {
    pub(crate) fn expanded_sidebar_width(&self, window: &Window) -> f32 {
        sidebar_width(self.sidebar_width, f32::from(window.viewport_size().width))
    }

    pub(crate) fn render_sidebar(
        &self,
        indicators: Indicators,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let width = self.expanded_sidebar_width(window);
        let split = self.sidebar_split.unwrap_or(0.5).clamp(0.1, 0.9);
        let font = &self.config.sidebar;
        let theme = &self.theme;
        let agents_panel = self.config.show_agents
            && self.config.agents_placement == AgentsPlacement::Panel
            && self.config.layout.mode.lists_workspaces();
        let antigravity_view = self.antigravity_sidebar.is_active_view();
        let (spaces, drag) = if antigravity_view {
            let drag =
                Self::sidebar_drag_overlay(cx.weak_entity(), Vec::new(), Vec::new(), 0, None);
            (None, drag)
        } else {
            let (mut spaces, drag) = self.sidebar_worktrees(indicators, width, window, cx);
            spaces.style().flex_grow = Some(if agents_panel { split } else { 1. });
            (Some(spaces), drag)
        };
        div()
            .id("sidebar")
            .debug_selector(|| "sidebar".into())
            .role(Role::Navigation)
            .aria_label(fl!("sidebar-label"))
            .relative()
            .w(px(width))
            .flex_none()
            .h_full()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .text_font(font)
            .text_size(px(font.size))
            .line_height(px(line_height(font)))
            .text_color(rgb(theme.foreground))
            .bg(self.fill().panel(theme.sidebar_background()))
            .border_e(px(1.))
            .border_color(rgb(theme.active))
            .when(antigravity_view, |s| {
                s.child(self.render_antigravity_sessions_panel(window, cx))
            })
            .when_some(spaces, |sidebar, spaces| {
                sidebar
                    .child(spaces.child(self.sidebar_actions(cx)))
                    .when(agents_panel, |sidebar| {
                        let mut agents = self.render_agent_section(indicators, width, window, cx);
                        agents.style().flex_grow = Some(1. - split);
                        sidebar
                            .child(self.sidebar_split_edge(theme, cx))
                            .child(agents)
                    })
                    .children(self.render_mod_sidebar_sections(cx))
                    .children(self.render_pinned_droplets_shelf(cx))
            })
            .map(|sidebar| {
                if self.device_footer_shown() {
                    sidebar.child(self.render_device_footer(cx))
                } else {
                    sidebar.child(self.render_sessions_anchor())
                }
            })
            .child(self.sidebar_width_edge(width, cx))
            .child(drag)
    }

    pub(crate) fn sidebar_worktrees(
        &self,
        indicators: Indicators,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Div, AnyElement) {
        self.sidebar_worktrees_with_header(indicators, width, false, window, cx)
    }

    pub(crate) fn sidebar_worktrees_with_header(
        &self,
        indicators: Indicators,
        width: f32,
        hosted_header: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Div, AnyElement) {
        let look = layout::for_config(&self.config, self.fill()).fit(width);
        let rows = layout_for(self.config.layout.mode);
        // The row a workspace menu was opened for keeps looking hovered while
        // the pointer is over the menu.
        let menu_target = self.workspace_menu_target();
        let layout = look.density;
        let content_x = look.content_x();
        let view = cx.entity().downgrade();
        let font = &self.config.sidebar;
        let spaces_custom = self.config.usage.inline
            && self.config.sidebar_layout.spaces != crate::config::SpaceLayout::default();
        let repository_gap = repository::gap(&self.config);
        let theme = &self.theme;
        // The Devices layout heads every device, even a lone one, and lists
        // its agents under it in place of its workspaces. Its own field
        // narrows that tree in place, so the sidebar's search, whose results
        // replace the list, gives way to it; one setting hides either.
        let devices = !self.config.layout.mode.lists_workspaces();
        // A hidden field keeps whatever it held, but never filters the list.
        let searchable = self.config.show_sidebar_search && !devices;
        let tree_search = self.config.show_sidebar_search && devices;
        let search = (searchable && self.sidebar_search.query().is_some()).then(|| {
            self.sidebar_search_results(self.sidebar_search_hits(cx), indicators, look, cx)
        });
        let mut spaces = div()
            .id("spaces-scroll")
            .debug_selector(|| "spaces-scroll".into())
            .role(Role::List)
            .aria_label(if devices {
                fl!("sidebar-devices-label")
            } else {
                fl!("sidebar-workspaces-label")
            })
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        sticky::settle(&self.sidebar_scroll[0]);
        spaces = spaces.track_scroll(&self.sidebar_scroll[0]);
        let multi = self.endpoints.len() > 1;
        let merge_hosts = multi && !devices && self.merge_hosts_active();
        let headed = (multi && !merge_hosts) || devices;
        let placement = self
            .config
            .show_agents
            .then_some(self.config.agents_placement);
        let nested_agents = placement == Some(AgentsPlacement::Nested) && !devices;
        self.sidebar_nested_tab_reorder.clear_painted();
        let query = if tree_search {
            self.device_tree_query(cx)
        } else {
            String::new()
        };
        // The focused agent's row when agents nest under their workspaces.
        let mut nested_focus = None;
        let mut space_rows = 0usize;
        let mut highlighted = None;
        // Each host header's endpoint index and child position in the spaces
        // list, for the header pinned over it.
        let mut host_rows = Vec::new();
        // A lifted workspace row: each drop unit's rows in the spaces list, and
        // the move every gap makes, for the pointer handler below.
        let mut drop_rows = Vec::new();
        let mut drop_requests = Vec::new();
        let mut drop_dragged = 0;
        let now = crate::motion::now();
        // A lifted device folds the list to its headers.
        let device_plan = headed.then(|| self.device_plan(devices, &query)).flatten();
        let mut sliding = device_plan.as_ref().is_some_and(|plan| plan.sliding);
        let worktree_glyph = self.config.worktrees.glyph(theme);
        // A lifted device folds the list to headers alone, and search results
        // are not arranged by group.
        let grouped = headed && device_plan.is_none() && query.is_empty() && self.device_tags.any();
        let tag_filter = self.device_tag_filter.as_deref();
        let mut section = None;
        // Sections are headings, so what lists under them steps in, with
        // each host's arrow below its section's dot.
        let heading_look = look;
        let look = layout::SidebarLook {
            group_indent: if grouped {
                look.group_step(scaled(font, HOST_ARROW_WIDTH), look.density.host_gap())
            } else {
                0.
            },
            ..look
        };
        let host_mark = self.sidebar_host_marks();
        let culling = self.spaces_culling(width);
        if merge_hosts {
            let args = merged::MergedRenderArgs {
                indicators,
                width,
                look,
                rows,
                menu_target,
                nested_agents,
            };
            spaces = self.render_merged_spaces(
                spaces,
                args,
                &mut highlighted,
                &mut nested_focus,
                &mut sliding,
                window,
                cx,
            );
        }
        let displayed = if merge_hosts {
            Vec::new()
        } else {
            self.displayed_devices()
        };
        for (endpoint_index, endpoint) in displayed {
            if !self.device_visible(&endpoint.id)
                || (devices && !self.device_listed(endpoint_index, &query))
            {
                continue;
            }
            if grouped {
                let own = self.device_tags.section(&endpoint.id, tag_filter);
                if !section.is_some_and(|last| super::tag_groups::same_section(last, own)) {
                    section = Some(own);
                    let count = self.tag_section_count(own);
                    spaces = spaces.child(self.tag_section(own, count, heading_look, cx));
                    space_rows += 1;
                }
                if self.device_tag_folded(&endpoint.id) {
                    continue;
                }
            }
            let selected = endpoint_index == self.selected_endpoint;
            let endpoint_id = endpoint.id.clone();
            let mark = host_mark(endpoint, selected);
            if headed {
                host_rows.push((endpoint_index, space_rows));
                let header = self.host_row(endpoint, (selected, mark), look, width, false, cx);
                spaces = self.place_host_row(
                    spaces,
                    header,
                    (endpoint_index, space_rows),
                    device_plan.as_ref(),
                    cx,
                );
                space_rows += 1;
            }
            if device_plan.is_some() {
                continue;
            }
            let row_cx = RowContext {
                indicators,
                font,
                theme,
                look,
                width,
                nest: if multi { look.nest_indent() } else { 0. },
                mark,
                host: (multi && endpoint_id != crate::endpoint::LOCAL)
                    .then_some(endpoint.label.as_str()),
            };
            if devices {
                let (list, rows, focused) =
                    self.append_device_agents(spaces, endpoint_index, row_cx, cx);
                spaces = list;
                if let Some(row) = focused {
                    highlighted = Some(space_rows + row);
                }
                space_rows += rows;
                continue;
            }
            let live = if selected { &self.live } else { &endpoint.live };
            // Herdr 1's workspaces, then those the app keeps for Herdr 2.
            let sessions = self.sidebar_sessions(endpoint_index, cx);
            if sessions.is_empty() {
                continue;
            }
            let snapshot = live.snapshot.as_deref();
            let silenced = snapshot
                .map(|snapshot| {
                    crate::notification_mutes::Mutes::silenced_in(cx, endpoint, snapshot)
                })
                .unwrap_or_default();
            let pr_view = self.endpoint_pr_view(endpoint_index);
            let collapsed_repos = if endpoint_index == 0 {
                &self.collapsed_repos
            } else {
                &endpoint.collapsed_repos
            };
            let kept_front = self.kept_in_front();
            // One list over both keepers, so a checkout's worktrees nest
            // under it whichever backend keeps each.
            let merged = sessions.merged();
            let sharing = crate::shared_checkout::HostSharing::of_sessions([&*merged]);
            let monitored = self.monitored_workspaces(endpoint_index, &sessions);
            let activity = (!multi || !endpoint.collapsed).then(|| {
                self.device_activity(endpoint_index, endpoint, selected, &merged, kept_front, cx)
            });
            let workspaces = &merged.workspaces;
            let folder_statuses = crate::sidebar::workspaces::FolderStatuses::of(
                workspaces,
                collapsed_repos,
                &self.config.sidebar_style.workspace_groups,
            );
            let entries = visible_workspace_rows(
                workspaces,
                collapsed_repos,
                &self.config.sidebar_style.workspace_groups,
            );
            let super::older::Folded {
                entries,
                folds: older,
            } = self.fold_older_rows(
                &endpoint_id,
                workspaces,
                entries,
                activity.as_ref(),
                collapsed_repos,
                cx,
            );
            // A drag reorders both keepers' rows as one list. Retained rows
            // follow all live rows and have no reorder target.
            let live = |row: &sheprd_session::Workspace| {
                !self.is_closed_project_row(&endpoint_id, &row.id, cx)
            };
            let drag = self.workspace_drag.as_ref().filter(|drag| {
                selected
                    && drag.previewing(
                        workspaces
                            .iter()
                            .filter(|row| live(row))
                            .map(|row| row.id.as_str()),
                    )
            });
            let floating = drag.is_some_and(|drag| drag.floating());
            let plan = drag.and_then(|drag| {
                MixedPlan::new(
                    workspaces,
                    live,
                    &self.config.sidebar_style.workspace_groups,
                    &drag.workspace,
                )
            });
            let units = plan
                .as_ref()
                .map_or_else(Vec::new, |plan| plan.units(&entries));
            // Each unit's shift for the drop in preview, from the heights the
            // last frame laid out: shifting moves rows, never resizes them.
            let base = space_rows;
            let shifts = plan.as_ref().map_or_else(Vec::new, |plan| {
                drop_requests = plan.requests();
                drop_dragged = plan.dragged();
                let mut heights = vec![0.; plan.len()];
                for (position, (entry, unit)) in entries.iter().zip(&units).enumerate() {
                    if let (Some(unit), Some(bounds)) = (
                        *unit,
                        self.sidebar_scroll[0].bounds_for_item(base + position),
                    ) {
                        heights[unit] += f32::from(bounds.size.height);
                        if entry.1 == 0 {
                            heights[unit] += repository_gap;
                        }
                    }
                }
                let slot = drag
                    .and_then(|drag| drag.target.as_ref())
                    .map_or(plan.dragged(), |target| target.slot);
                crate::reorder::preview(&heights, plan.dragged(), slot)
            });
            let (places, older_trees) = older_row::places(&entries, &older);
            let mut older = older.into_iter().zip(older_trees).peekable();
            // Gap separates one repository from the next, not a parent from
            // the linked worktrees under it. Reset per host.
            let mut previous_indented = None;
            let listed = entries.len();
            for (position, (index, depth, group)) in entries.into_iter().enumerate() {
                if multi && endpoint.collapsed {
                    break;
                }
                while let Some((fold, place)) = older.next_if(|(fold, _)| fold.before == position) {
                    let row = self.older_row(&endpoint_id, &fold, place, rows, &row_cx, cx);
                    spaces = spaces.child(row);
                    space_rows += 1;
                }
                let workspace = &workspaces[index];
                let (extract_main, skip_collapsed) = self.maybe_append_three_pane_project_header(
                    &mut spaces,
                    &mut space_rows,
                    &mut previous_indented,
                    endpoint_index,
                    endpoint,
                    workspace,
                    depth,
                    group.as_deref(),
                    collapsed_repos,
                    repository_gap,
                    row_cx.nest,
                    look,
                    cx,
                );
                if skip_collapsed {
                    continue;
                }
                let indented = depth > 0 || extract_main;
                let place = places[position];
                let tree = if extract_main {
                    RowTree::Child
                } else {
                    place.tree
                };
                let parent_cx = &row_cx;
                let row_cx = RowContext {
                    nest: parent_cx.nest
                        + f32::from(depth.saturating_sub(1)) * rows.child_step(parent_cx),
                    ..*parent_cx
                };
                let pass =
                    |suffix| place.trunks(rows, parent_cx, &endpoint_id, &workspace.id, suffix);
                let (pass_row, inner_row) = pass("");
                let (pass_below, inner_below) = pass("-below");
                let linked = crate::worktree_identity::is_linked(workspace);
                let focused = selected
                    && crate::session_model::Sessions::front_of(
                        workspace.keeper,
                        &merged,
                        kept_front,
                    ) == Some(workspace.id.as_str());
                let revealed = self
                    .sidebar_link
                    .hovered
                    .as_ref()
                    .is_some_and(|(ep, ws)| ep == &endpoint_id && ws == &workspace.id);
                if revealed || (focused && self.sidebar_link.hovered.is_none()) {
                    highlighted = Some(space_rows);
                }
                let unit = units.get(position).copied().flatten();
                // The lifted row and the rows it carries, such as its group's
                // children, follow the pointer together while it floats.
                let carried = unit.is_some_and(|unit| unit == drop_dragged) && floating;
                let shift = match (drag, unit) {
                    (Some(drag), Some(_)) if carried => {
                        drag.pin(&workspace.id, f32::from(drag.offset()), now);
                        drag.offset()
                    }
                    (Some(drag), Some(unit)) => {
                        let (at, moving) = drag.slide(&workspace.id, shifts[unit], now);
                        sliding |= moving;
                        px(at)
                    }
                    _ => px(0.),
                };
                if let Some(unit) = unit {
                    drop_rows.push((unit, space_rows, shift));
                }
                space_rows += 1;
                let id = workspace.id.clone();
                let closed_record = self.closed_project(&endpoint_id, &id, cx);
                let closed_project = closed_record.is_some();
                let saved_pr = closed_record
                    .as_ref()
                    .and_then(|project| project.pr.as_ref());
                let press_id = id.clone();
                let context_id = id.clone();
                let hover_id = id.clone();
                let context_endpoint = endpoint_id.clone();
                let navigate_endpoint = endpoint_id.clone();
                let collapse_endpoint = endpoint_id.clone();
                let grouped = group.is_some() || indented;
                let fold_toggle = (!extract_main)
                    .then(|| group.clone().map(|key| (endpoint_id.clone(), key)))
                    .flatten();
                let fold = if extract_main {
                    None
                } else {
                    group.map(|key| Fold {
                        id: SharedString::from(format!("collapse-{endpoint_id}-{id}")).into(),
                        index,
                        collapsed: collapsed_repos.contains(&key),
                        toggle: Box::new(cx.listener(move |this, _, _, cx| {
                            this.toggle_repository(&collapse_endpoint, &key, cx);
                        })),
                    })
                };
                let folds = fold.as_ref().map(|fold| fold.collapsed).zip(fold_toggle);
                let label = if extract_main {
                    project_header::extracted_main_label(workspace)
                } else {
                    workspace_label(workspace, indented)
                };
                let pick_project = repository::name(workspace).unwrap_or(label).to_owned();
                let pick_label = label.to_owned();
                let pick_is_project = !linked && !indented;
                let shown_status = if self.config.usage.inline {
                    displayed_workspace_status(
                        workspaces,
                        workspace,
                        collapsed_repos,
                        &folder_statuses,
                    )
                } else {
                    workspace.status
                };
                let folded = shown_status != workspace.status
                    || self.config.usage.inline && fold.as_ref().is_some_and(|fold| fold.collapsed);
                let drawn = sessions.mark(workspace, folded);
                let muted = silenced.workspace(&workspace.id);
                let picked = self.space_selection.contains(&endpoint_id, &workspace.id);
                let lines = if spaces_custom {
                    tokens::space_rows(
                        &self.config.sidebar_layout.spaces,
                        SpaceContext {
                            label,
                            branch: workspace.branch.as_deref(),
                            status: shown_status,
                            closed: closed_project,
                            ahead_behind: workspace.ahead_behind,
                            tokens: &workspace.tokens,
                            indented,
                        },
                    )
                } else {
                    Vec::new()
                };
                let gap = match previous_indented.replace(indented) {
                    Some(_) if !indented => repository_gap,
                    _ => 0.,
                };
                let removing_row = self.workspace_removing(endpoint_index, workspace, snapshot);
                // Lines under the row start under its label column, clear of
                // the status dot.
                let under_left = content_x
                    + row_cx.nest
                    + if indented {
                        layout.child_indent() + indicators.width(font) - STATUS_WIDTH
                    } else {
                        0.
                    }
                    + indicators.width(font)
                    + layout.gap();
                let origin_line = self.origin_line(
                    endpoint_index,
                    workspace,
                    &format!("{endpoint_id}-{id}"),
                    (under_left, content_x),
                    cx,
                );
                let note = workspace_note(
                    workspace,
                    crate::worktree_notes::Notes::of(cx),
                    &endpoint.id,
                )
                .map(SharedString::from);
                let note_line = note.clone().map(|note| {
                    let endpoint = endpoint_id.clone();
                    let workspace = id.clone();
                    super::note_line::element(
                        &format!("{endpoint_id}-{id}"),
                        note,
                        (under_left, content_x),
                        font,
                        theme,
                    )
                    .on_click(cx.listener(
                        move |this, event: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.edit_worktree_note(
                                &endpoint,
                                &workspace,
                                event.position(),
                                window,
                                cx,
                            );
                        },
                    ))
                });
                // A child's trunk runs on past its note and ports to the next
                // sibling, as it runs through the row itself.
                let trunk = rows.trunk_below(&format!("{endpoint_id}-{id}"), tree, &row_cx);
                let ports = (!removing_row)
                    .then(|| {
                        self.ports_line(
                            endpoint_index,
                            (&endpoint_id, &id),
                            (under_left, content_x),
                            cx,
                        )
                    })
                    .flatten();
                let drop_key = super::DropRowKey::Workspace {
                    endpoint_id: endpoint_id.clone(),
                    workspace_id: workspace.id.clone(),
                };
                let shape = cull::Shape::of(
                    gap,
                    [
                        origin_line.is_some(),
                        note_line.is_some(),
                        ports.is_some(),
                        self.host_drops.job(&drop_key).is_some(),
                        closed_project,
                        removing_row,
                    ],
                    lines.len(),
                );
                let held = focused || picked || drag.is_some() || nested_agents;
                let held = held || menu_target == Some(id.as_str());
                let key = cull::RowKey::new(&endpoint_id, &id);
                if let Some(placeholder) = culling.placeholder(space_rows - 1, key, shape, held) {
                    spaces = spaces.child(placeholder);
                    continue;
                }
                let element = Cell::new(
                    rows,
                    RowData::Workspace(Box::new(WorkspaceRow {
                        workspace,
                        label,
                        inline_host: None,
                        tree,
                        repository: self
                            .config
                            .show_repository_icons
                            .then(|| repository::name(workspace))
                            .flatten(),
                        // A child hangs from the main checkout on the guide
                        // lines; one standing alone has no line to hang from,
                        // so it takes the branch glyph where the owner's
                        // avatar sat.
                        icon: if let Some(glyph) = worktree_glyph.filter(|_| linked && !indented) {
                            RowIcon::Worktree(glyph)
                        } else if indented || !self.config.show_repository_icons {
                            RowIcon::None
                        } else if workspace.branch.is_none() {
                            // Not a Git checkout, so no mark that reads as one.
                            RowIcon::Blank
                        } else {
                            let target = &endpoint.connection.target;
                            let image = self
                                .avatars
                                .as_ref()
                                .zip(Checkout::of(endpoint_index == 0, target, workspace))
                                .and_then(|(avatars, checkout)| avatars.image(checkout));
                            let name = repository::name(workspace).unwrap_or(label);
                            RowIcon::repository(name, image, theme)
                        },
                        fold,
                        grouped,
                        badge: RowBadge::with_shared(
                            workspace_badge_with_saved_pr(
                                workspace,
                                pr_view.as_ref().map(|view| (&self.menu.pr_cache, view)),
                                saved_pr,
                                (
                                    (endpoint_index == 0).then_some(&self.git),
                                    self.config.sidebar_style.change_counts,
                                ),
                                (&self.teleport_marks, &endpoint.id),
                                (note.as_deref(), muted),
                                theme,
                            ),
                            SharedMark::of(&sharing, 0, index),
                        ),
                        removing: removing_row,
                        closed: closed_project,
                        dormant: activity.as_ref().is_some_and(|activity| {
                            activity.dormant(workspace, closed_project, focused, shown_status)
                        }),
                        status: shown_status,
                        lines,
                        progress: super::progress::of(cx, &endpoint_id, &id),
                        monitors: super::monitors::shown(
                            monitored.get(id.as_str()).copied().unwrap_or(0),
                            shown_status,
                            removing_row,
                            closed_project,
                        ),
                    })),
                    &row_cx.marked(drawn, false),
                )
                .selected(focused)
                .highlighted(revealed || picked || (selected && menu_target == Some(id.as_str())))
                .lift(match (carried, floating) {
                    (true, _) => RowLift::Lifted,
                    (false, true) => RowLift::Passed,
                    (false, false) => RowLift::Resting,
                })
                .row()
                .when_some(pass_row, |row, pass| row.relative().child(pass))
                .when_some(inner_row, |row, pass| row.relative().child(pass))
                .when(picked, |row| {
                    let mark =
                        super::space_selection::picked_mark(&endpoint_id, &id, theme.primary());
                    row.relative().child(mark)
                })
                .when_some(mark.gap(gap, &look), |row, wash| row.child(wash))
                .when(
                    self.config.layout.mode == crate::config::LayoutMode::Minimal && gap > 0.,
                    |row| row.child(repository::separator(label, gap, content_x, theme)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        if this.open_space_automations(
                            &context_endpoint,
                            &context_id,
                            event.position,
                            window,
                            cx,
                        ) {
                            return;
                        }
                        if closed_project {
                            this.open_closed_project_menu(
                                &context_endpoint,
                                &context_id,
                                event.position,
                                window,
                                cx,
                            );
                            return;
                        }
                        if this.navigate_endpoint(
                            &context_endpoint,
                            NavigationTarget::Workspace(&context_id),
                            cx,
                        ) {
                            this.open_workspace_menu(&context_id, event.position, window, cx);
                            this.menu.opening_right_click =
                                this.menu.page == Some(crate::menu::Page::Workspace);
                        }
                    }),
                )
                .when(
                    self.menu.page == Some(crate::menu::Page::Workspace),
                    |row| {
                        row.child(self.workspace_menu_overlay(endpoint_id.clone(), id.clone(), cx))
                    },
                )
                .id(SharedString::from(format!("workspace-{endpoint_id}-{id}")))
                .map(|row| {
                    let name = super::accessibility::workspace_name(
                        label,
                        linked,
                        closed_project,
                        sharing.mark(0, index).map(|mark| mark.sharing),
                        shown_status,
                        muted,
                        row_cx.host,
                    );
                    self.workspace_item(row, name, focused, folds, cx)
                })
                .when(multi, |row| {
                    row.debug_selector(|| format!("workspace-{endpoint_id}-{id}"))
                })
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if this.pick_space(&navigate_endpoint, &id, &event.modifiers(), cx) {
                        return;
                    }
                    let selected =
                        this.activate_sidebar_workspace(&navigate_endpoint, &id, window, cx);
                    this.record_sidebar_workspace_pick(
                        &navigate_endpoint,
                        &id,
                        pick_is_project,
                        pick_project.clone(),
                        pick_label.clone(),
                    );
                    cx.notify();
                    window.focus(&this.focus, cx);
                    // The first click of a double-click has already selected
                    // the row, so the second only opens the rename dialog its
                    // menu's Rename opens, which takes focus. The fold chevron
                    // stops its clicks, so folding fast never renames.
                    if selected && !closed_project && event.click_count() == 2 {
                        this.open_workspace_dialog_for(
                            &id,
                            crate::menu::WorkspaceAction::Rename,
                            event.position(),
                            window,
                            cx,
                        );
                    }
                }))
                // Only the selected endpoint's rows arm the hover menu:
                // another endpoint's menu would have to select it first, and
                // resting the pointer must not switch which daemon is shown.
                // The feature is opt-in, so rows stay unarmed without it.
                .when(
                    selected && !closed_project && self.config.features.sidebar_hover_menu,
                    |row| {
                        row.on_hover(cx.listener(move |this, hovered: &bool, window, _| {
                            this.hover_workspace(&hover_id, *hovered, window);
                        }))
                    },
                )
                // Holding a press lifts the row for reordering. Another
                // endpoint's rows would have to select it first.
                .when(selected && !closed_project, |row| {
                    row.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            if this.config.features.sidebar_hover_menu {
                                this.press_hovered_workspace(&press_id, event.position);
                            }
                            if event.click_count == 1 {
                                this.press_workspace(&press_id, event.position, cx);
                            }
                        }),
                    )
                })
                .when(carried, |row| row.cursor_grabbing());
                let indent = layout.child_indent() * if indented { 2. } else { 1. };
                let agent_rows = if nested_agents {
                    let (rows, focused, tab_sliding) = self.nested_agent_rows(
                        endpoint_index,
                        &workspace.id,
                        (&row_cx, indent),
                        cx,
                    );
                    sliding |= tab_sliding;
                    nested_focus = nested_focus.or(focused);
                    rows
                } else {
                    Vec::new()
                };
                let drop_bg = self.inline_drop_bg(&drop_key);
                let drop_line = self.inline_drop_line(&drop_key, (under_left, content_x), cx);
                let creating = self.creation_lines(
                    &endpoint_id,
                    &workspace.id,
                    (under_left, content_x),
                    font,
                    cx,
                );
                // The origin, note, ports and nested agents ride under their
                // row as one list item, so the drop preview still measures
                // one height per workspace.
                let element = element.children(drop_bg);
                let details = (origin_line.is_some()
                    || note_line.is_some()
                    || ports.is_some()
                    || drop_line.is_some()
                    || creating.is_some())
                .then(|| {
                    let column = div().relative().w_full().flex_none().flex().flex_col();
                    mark.apply(
                        column,
                        &format!("details-{endpoint_id}-{}", workspace.id),
                        &look,
                    )
                    .children(origin_line)
                    .children(note_line)
                    .children(ports)
                    .children(drop_line)
                    .children(creating)
                });
                let element = if details.is_none() && agent_rows.is_empty() {
                    element
                        .when(gap > 0., |row| row.mt(px(gap)))
                        .when(shift != px(0.), |row| row.top(shift))
                        .into_any_element()
                } else {
                    let workspace_bounds = (nested_agents && selected).then(|| {
                        self.sidebar_nested_tab_reorder
                            .workspace_bounds(workspace.id.clone(), endpoint_index)
                    });
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w_full()
                        .relative()
                        .when(gap > 0., |unit| unit.mt(px(gap)))
                        .when(shift != px(0.), |unit| unit.top(shift))
                        .child(element)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .w_full()
                                .relative()
                                .children(details)
                                .children(agent_rows)
                                // Last, so a selected nested agent's fill does
                                // not hide it, as a row draws its guide over
                                // its own fill.
                                .children(trunk)
                                .children(pass_below)
                                .children(inner_below),
                        )
                        .children(workspace_bounds)
                        .into_any_element()
                };
                spaces = if carried {
                    // Painted last so it floats over the rows it passes, while
                    // its layout slot keeps the others' positions stable.
                    spaces.child(deferred(element).with_priority(1))
                } else {
                    spaces.child(element)
                };
            }
            for (fold, place) in older.filter(|(fold, _)| fold.before == listed) {
                let row = self.older_row(&endpoint_id, &fold, place, rows, &row_cx, cx);
                spaces = spaces.child(row);
                space_rows += 1;
            }
        }
        if sliding {
            window.request_animation_frame();
        }
        let mut headers = if headed {
            self.host_headers(&host_rows)
        } else {
            Vec::new()
        };
        if let Some(row) = self.sidebar_pin_reveal.take()
            && self.uncover_revealed(row, &headers)
        {
            headers = self.host_headers(&host_rows);
        }
        // Rows under the pinned header are hidden, so a reveal must clear it.
        let cover = px(sticky::cover(&headers));
        // Search results stand in for the spaces list, so no nested row paints.
        self.reveal_nested_agent(nested_focus.filter(|_| search.is_none()), cover, window);
        // Folded headers slide under a pinned one, so none is pinned then,
        // nor in the frame that unfolds, whose header places are the folded
        // list's; the frame after pins from the unfolded one.
        let unfolding = self.sidebar_folded.replace(device_plan.is_some()) && device_plan.is_none();
        if unfolding {
            window.request_animation_frame();
        }
        let pinned_host = sticky::pinned(&headers)
            .filter(|_| device_plan.is_none() && !unfolding)
            .and_then(|pinned| self.pinned_host_row(pinned, look, width, cx));
        self.reveal_sidebar_row(0, highlighted, cover, headed, window);
        let spaces = self.spaces_section(
            header::SpacesFrame {
                devices,
                headed,
                searchable,
                tree_search,
                hosted_header,
                look,
            },
            spaces,
            search,
            pinned_host,
            window,
            cx,
        );
        let drag = Self::sidebar_drag_overlay(
            view,
            drop_rows,
            drop_requests,
            drop_dragged,
            device_plan.map(|plan| plan.drop),
        );
        (spaces, drag)
    }
}
