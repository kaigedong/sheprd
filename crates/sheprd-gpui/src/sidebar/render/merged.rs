//! Unified cross-host, cross-backend workspace tree for the classic sidebar
//! when `[sidebar] merge_hosts = true` and more than one host is configured.
//!
//! Groups all visible hosts' workspaces (Herdr 1, Herdr 2, tmux) under unique
//! projects matched by normalized git remote (or repo name fallback).

use super::{
    super::{
        agents::Indicators,
        cell::{Cell, RowContext, RowData, WorkspaceRow},
        layout::SidebarLook,
        line_height,
        merged_hosts::{MergedProjectMeta, WorkspaceEntry, resolve_merged_projects},
        repository,
        row::{RowBadge, RowIcon, RowTree, shared_mark::SharedMark},
        scaled,
        workspaces::{
            workspace_badge_with_saved_pr, workspace_entries, workspace_label, workspace_note,
        },
    },
    *,
};
use crate::{
    config::corners, endpoint::Endpoint, session_model::Sessions,
    window::backend_label::WorkspaceBackend,
};
use std::collections::{HashMap, HashSet};

/// Prepared inputs for rendering the merged project tree.
pub(super) struct MergedRenderArgs<'a> {
    pub(super) indicators: Indicators,
    pub(super) width: f32,
    pub(super) look: SidebarLook,
    pub(super) rows: &'static dyn super::super::cell::RowLayout,
    pub(super) menu_target: Option<&'a str>,
    pub(super) nested_agents: bool,
}

impl SheprdWindow {
    /// Quick header toggle switching between merged-by-project and grouped-by-host.
    pub(in crate::sidebar) fn merge_hosts_button(
        &self,
        look: SidebarLook,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.config.features.moonframe_layouts
            || self.endpoints.len() <= 1
            || !self.config.layout.mode.lists_workspaces()
        {
            return None;
        }
        let merged = self.config.sidebar_style.merge_hosts;
        let font = &self.config.sidebar;
        let theme = &self.theme;
        let height = line_height(font) + 2. * look.density.header_padding();
        let pill_h = scaled(font, 18.).min(height - 4.);
        let label = if merged {
            fl!("sidebar-merge-hosts-merged")
        } else {
            fl!("sidebar-merge-hosts-by-host")
        };
        let hint: SharedString = if merged {
            fl!("sidebar-merge-hosts-merged-hint")
        } else {
            fl!("sidebar-merge-hosts-by-host-hint")
        }
        .into();
        let (foreground, surface) = (theme.foreground, theme.surface);
        let button = div()
            .id("sidebar-merge-hosts")
            .debug_selector(|| "sidebar-merge-hosts".into());
        Some(
            self.sidebar_button(button, &label)
                .flex_none()
                .h(px(pill_h))
                .px(px(6.))
                .me(px(if merged { look.content_x().max(4.) } else { 4. }))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(corners::SMALL))
                .text_size(px((font.size * 0.82).max(10.)))
                .text_color(rgb(if merged { theme.primary() } else { theme.muted }))
                .bg(rgb(if merged {
                    crate::config::mix(theme.sidebar_background(), theme.primary(), 16)
                } else {
                    theme.sidebar_background()
                }))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme.active)))
                .tooltip(move |_, cx| {
                    cx.new(|_| crate::usage::Hint {
                        text: hint.clone(),
                        foreground,
                        surface,
                    })
                    .into()
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_merge_hosts(cx);
                }))
                .child(label),
        )
    }

    /// Renders all visible endpoints' workspaces merged under unique project headers.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_merged_spaces(
        &self,
        mut spaces: Stateful<Div>,
        args: MergedRenderArgs<'_>,
        highlighted: &mut Option<usize>,
        nested_focus: &mut Option<SharedString>,
        sliding: &mut bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let font = &self.config.sidebar;
        let theme = &self.theme;
        let layout = args.look.density;
        let content_x = args.look.content_x();
        let repository_gap = repository::gap(&self.config);
        let worktree_glyph = self.config.worktrees.glyph(theme);
        let host_mark = self.sidebar_host_marks();
        let kept_front = self.kept_in_front();

        struct PreparedHost<'a> {
            index: usize,
            endpoint: &'a Endpoint,
            selected: bool,
            session: sheprd_session::Session,
            marks: HashMap<String, crate::sidebar::ChatMark>,
            monitored: HashMap<String, usize>,
            silenced: HashSet<String>,
            entries: Vec<(usize, bool)>,
            backends: Vec<WorkspaceBackend>,
            pr_urls: Vec<Option<String>>,
        }

        let mut hosts = Vec::new();
        for (index, endpoint) in self.displayed_devices() {
            if !self.device_visible(&endpoint.id) {
                continue;
            }
            let sessions = self.sidebar_sessions(index, cx);
            if sessions.is_empty() {
                continue;
            }
            let monitored: HashMap<String, usize> = self
                .monitored_workspaces(index, &sessions)
                .into_iter()
                .map(|(workspace_id, count)| (workspace_id.to_owned(), count))
                .collect();
            let session = sessions.merged().into_owned();
            let entries = workspace_entries(&session.workspaces);
            let live = if index == self.selected_endpoint {
                &self.live
            } else {
                &endpoint.live
            };
            let silenced = live
                .snapshot
                .as_deref()
                .map(|snap| {
                    let mutes = crate::notification_mutes::Mutes::silenced_in(cx, endpoint, snap);
                    snap.workspaces
                        .iter()
                        .filter(|ws| mutes.workspace(&ws.workspace_id))
                        .map(|ws| ws.workspace_id.clone())
                        .collect()
                })
                .unwrap_or_default();
            let backends: Vec<WorkspaceBackend> = entries
                .iter()
                .map(|(row, _)| self.merged_workspace_backend(index, &session.workspaces[*row], cx))
                .collect();
            let pr_urls: Vec<Option<String>> = entries
                .iter()
                .map(|(row, _)| {
                    self.cached_pr_url(index, &endpoint.id, &session.workspaces[*row], cx)
                })
                .collect();
            hosts.push(PreparedHost {
                index,
                endpoint,
                selected: index == self.selected_endpoint,
                session,
                marks: sessions.marks.clone(),
                monitored,
                silenced,
                entries,
                backends,
                pr_urls,
            });
        }

        struct FlatRef {
            host_pos: usize,
            ws_index: usize,
            child: bool,
        }
        let mut flat_refs = Vec::new();
        let mut flat_entries = Vec::new();
        for (host_pos, host) in hosts.iter().enumerate() {
            for (pos, &(ws_index, child)) in host.entries.iter().enumerate() {
                flat_refs.push(FlatRef {
                    host_pos,
                    ws_index,
                    child,
                });
                flat_entries.push(WorkspaceEntry {
                    endpoint_index: host.index,
                    endpoint_id: &host.endpoint.id,
                    workspace: &host.session.workspaces[ws_index],
                    backend: host.backends[pos],
                    pr_url: host.pr_urls[pos].as_deref(),
                });
            }
        }
        let resolved = resolve_merged_projects(&flat_entries);

        // Preserve first-seen project order while grouping all worktrees under each project.
        let mut project_order: Vec<String> = Vec::new();
        let mut by_project: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, meta) in resolved.iter().enumerate() {
            let group = by_project
                .entry(meta.project_id.clone())
                .or_insert_with(|| {
                    project_order.push(meta.project_id.clone());
                    Vec::new()
                });
            group.push(idx);
        }

        let mut space_rows = 0usize;
        for (proj_pos, project_id) in project_order.iter().enumerate() {
            let Some(indices) = by_project.get(project_id) else {
                continue;
            };
            let Some(&first_idx) = indices.first() else {
                continue;
            };
            let first_meta = &resolved[first_idx];
            let show_header = first_meta.grouped && indices.len() > 1;
            let fold_key = format!("merged:{project_id}");
            let is_folded = show_header && self.collapsed_repos.contains(&fold_key);

            if show_header {
                let first_ref = &flat_refs[first_idx];
                let first_host = &hosts[first_ref.host_pos];
                let first_ws = &first_host.session.workspaces[first_ref.ws_index];
                let avatar_image = self
                    .avatars
                    .as_ref()
                    .zip(Checkout::of(
                        first_host.index == 0,
                        &first_host.endpoint.connection.target,
                        first_ws,
                    ))
                    .and_then(|(avatars, checkout)| avatars.image(checkout));
                let tile = repository::Tile::new(&first_meta.project_name, theme);
                let icon_size = scaled(font, 15.);
                let header_key = fold_key.clone();
                let chevron_key = fold_key.clone();
                let pick_proj_id = project_id.clone();
                let pick_proj_name = first_meta.project_name.clone();
                let proj_selected = self.sidebar_link.is_project_picked(None, project_id);
                let count_label = if first_meta.host_count > 1 {
                    format!("{} · {}h", indices.len(), first_meta.host_count)
                } else {
                    format!("{}", indices.len())
                };
                let proj_header = div()
                    .id(SharedString::from(format!("merged-project-{project_id}")))
                    .debug_selector(|| format!("merged-project-{project_id}"))
                    .flex_none()
                    .w_full()
                    .when(proj_pos > 0 && repository_gap > 0., |row| {
                        row.mt(px(repository_gap))
                    })
                    .px(px(content_x))
                    .py(px(layout.row_padding.max(2.)))
                    .row()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .when(proj_selected, |row| row.bg(rgb(theme.active)))
                    .hover(|style| style.bg(rgb(theme.active)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.sidebar_link.three_pane {
                            this.record_sidebar_project_pick(
                                None,
                                pick_proj_id.clone(),
                                pick_proj_name.clone(),
                            );
                            cx.notify();
                        } else {
                            this.toggle_repository(crate::endpoint::LOCAL, &header_key, cx);
                        }
                    }))
                    .child(
                        div()
                            .id(SharedString::from(format!("merged-fold-{project_id}")))
                            .flex_none()
                            .w(px(scaled(font, 12.)))
                            .text_size(px((font.size * 0.8).max(9.)))
                            .text_color(rgb(theme.muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_repository(crate::endpoint::LOCAL, &chevron_key, cx);
                            }))
                            .child(if is_folded { "▸" } else { "▾" }),
                    )
                    .when(self.config.show_repository_icons, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .size(px(icon_size))
                                .rounded(px(icon_size / 4.))
                                .overflow_hidden()
                                .child(
                                    RowIcon::Repository {
                                        image: avatar_image,
                                        tile,
                                    }
                                    .element(icon_size),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme.foreground))
                            .child(first_meta.project_name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px((font.size * 0.82).max(10.)))
                            .text_color(rgb(theme.muted))
                            .child(count_label),
                    );
                spaces = spaces.child(proj_header);
                space_rows += 1;
                if is_folded {
                    continue;
                }
            }

            let count = indices.len();
            for (pos_in_group, &flat_idx) in indices.iter().enumerate() {
                let item = &flat_refs[flat_idx];
                let host = &hosts[item.host_pos];
                let meta: &MergedProjectMeta = &resolved[flat_idx];
                let endpoint = host.endpoint;
                let endpoint_id = endpoint.id.clone();
                let workspace = &host.session.workspaces[item.ws_index];
                let selected = host.selected;
                let focused = selected
                    && Sessions::front_of(workspace.keeper, &host.session, kept_front)
                        == Some(workspace.id.as_str());
                let revealed = self
                    .sidebar_link
                    .hovered
                    .as_ref()
                    .is_some_and(|(ep, ws)| ep == &endpoint_id && ws == &workspace.id);
                if revealed || (focused && self.sidebar_link.hovered.is_none()) {
                    *highlighted = Some(space_rows);
                }
                space_rows += 1;

                let mark = host_mark(endpoint, selected);
                let sharing = crate::shared_checkout::HostSharing::of_sessions([&host.session]);
                let activity = self.device_activity(
                    host.index,
                    endpoint,
                    selected,
                    &host.session,
                    kept_front,
                    cx,
                );
                let pr_view = self.endpoint_pr_view(host.index);
                let closed_record = self.closed_project(&endpoint_id, &workspace.id, cx);
                let closed_project = closed_record.is_some();
                let saved_pr = closed_record.as_ref().and_then(|p| p.pr.as_ref());
                let muted = host.silenced.contains(&workspace.id);
                let picked = self.space_selection.contains(&endpoint_id, &workspace.id);
                let note = workspace_note(
                    workspace,
                    crate::worktree_notes::Notes::of(cx),
                    &endpoint_id,
                );
                let indented = show_header;
                let tree = if !show_header {
                    RowTree::None
                } else if pos_in_group + 1 == count {
                    RowTree::LastChild
                } else {
                    RowTree::Child
                };
                let linked = crate::worktree_identity::is_linked(workspace);
                let label = workspace_label(workspace, show_header || item.child);
                let row_cx = RowContext {
                    indicators: args.indicators,
                    font,
                    theme,
                    look: args.look,
                    width: args.width,
                    nest: 0.,
                    mark,
                    host: meta.show_host.then_some(endpoint.label.as_str()),
                };

                let id = workspace.id.clone();
                let navigate_endpoint = endpoint_id.clone();
                let context_endpoint = endpoint_id.clone();
                let context_id = id.clone();

                let pick_project = meta.project_id.clone();
                let pick_label = label.to_owned();
                let pick_is_project = !show_header && !linked;
                let mut element = Cell::new(
                    args.rows,
                    RowData::Workspace(Box::new(WorkspaceRow {
                        workspace,
                        label,
                        tree,
                        repository: (!show_header && self.config.show_repository_icons)
                            .then(|| repository::name(workspace))
                            .flatten(),
                        icon: if show_header {
                            RowIcon::None
                        } else if let Some(glyph) = worktree_glyph.filter(|_| linked) {
                            RowIcon::Worktree(glyph)
                        } else if !self.config.show_repository_icons {
                            RowIcon::None
                        } else if workspace.branch.is_none() {
                            RowIcon::Blank
                        } else {
                            let image = self
                                .avatars
                                .as_ref()
                                .zip(Checkout::of(
                                    host.index == 0,
                                    &endpoint.connection.target,
                                    workspace,
                                ))
                                .and_then(|(avatars, checkout)| avatars.image(checkout));
                            let name = repository::name(workspace).unwrap_or(label);
                            RowIcon::repository(name, image, theme)
                        },
                        fold: None,
                        grouped: show_header,
                        badge: RowBadge::with_shared(
                            workspace_badge_with_saved_pr(
                                workspace,
                                pr_view.as_ref().map(|view| (&self.menu.pr_cache, view)),
                                saved_pr,
                                (
                                    (host.index == 0).then_some(&self.git),
                                    self.config.sidebar_style.change_counts,
                                ),
                                (&self.teleport_marks, &endpoint.id),
                                (note, muted),
                                theme,
                            ),
                            SharedMark::of(&sharing, 0, item.ws_index),
                        ),
                        removing: false,
                        closed: closed_project,
                        dormant: activity.dormant(
                            workspace,
                            closed_project,
                            focused,
                            workspace.status,
                        ),
                        status: workspace.status,
                        progress: super::super::progress::of(cx, &endpoint_id, &id),
                        monitors: super::super::monitors::shown(
                            host.monitored.get(id.as_str()).copied().unwrap_or(0),
                            workspace.status,
                            false,
                            closed_project,
                        ),
                        lines: Vec::new(),
                    })),
                    &row_cx.marked(host.marks.get(&id).copied(), false),
                )
                .selected(focused)
                .highlighted(
                    revealed || picked || (selected && args.menu_target == Some(id.as_str())),
                )
                .row()
                .id(SharedString::from(format!("merged-ws-{endpoint_id}-{id}")))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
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
                .on_click(cx.listener(
                    move |this, event: &ClickEvent, window, cx| {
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
                        if selected && !closed_project && event.click_count() == 2 {
                            this.open_workspace_dialog_for(
                                &id,
                                crate::menu::WorkspaceAction::Rename,
                                event.position(),
                                window,
                                cx,
                            );
                        }
                    },
                ));

                // Progressive disclosure: show muted host/backend pills only when needed.
                let chip_text = match (meta.show_host, meta.show_backend) {
                    (true, true) => Some(format!(
                        "{} · {}",
                        endpoint.label,
                        meta.backend.short_label()
                    )),
                    (true, false) => Some(endpoint.label.clone()),
                    (false, true) => Some(meta.backend.short_label().to_owned()),
                    (false, false) => None,
                };
                if let Some(chip) = chip_text {
                    let sub_left = content_x + if indented { layout.child_indent() } else { 0. };
                    let chip_row = div()
                        .debug_selector(|| format!("merged-chip-{endpoint_id}-{}", workspace.id))
                        .flex_none()
                        .ps(px(sub_left + 16.))
                        .pe(px(content_x))
                        .pb(px(2.))
                        .text_size(px((font.size * 0.8).max(9.5)))
                        .line_height(px((line_height(font) * 0.82).max(12.)))
                        .text_color(rgb(theme.muted))
                        .child(chip);
                    let wrapped = div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w_full()
                        .when(!show_header && proj_pos > 0 && repository_gap > 0., |row| {
                            row.mt(px(repository_gap))
                        })
                        .child(element)
                        .child(chip_row);
                    spaces = spaces.child(wrapped);
                } else {
                    if !show_header && proj_pos > 0 && repository_gap > 0. {
                        element = element.mt(px(repository_gap));
                    }
                    spaces = spaces.child(element);
                }

                if args.nested_agents {
                    let indent = layout.child_indent() * if indented { 2. } else { 1. };
                    let (agent_rows, ag_focused, tab_sliding) =
                        self.nested_agent_rows(host.index, &workspace.id, (&row_cx, indent), cx);
                    *sliding |= tab_sliding;
                    *nested_focus = nested_focus.take().or(ag_focused);
                    for ag_row in agent_rows {
                        spaces = spaces.child(ag_row);
                    }
                }
            }
        }
        let _ = window;
        spaces
    }
}
