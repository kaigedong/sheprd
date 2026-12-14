//! Clickable project header row drawn in the native Spaces sidebar during
//! 3-Pane mode so clicking a project shows all agents for that project while
//! `main` and linked worktrees stay rendered underneath with the exact native
//! worktree layout.

use super::*;
use crate::sidebar::layout::SidebarLook;

pub(super) fn extracted_main_label(workspace: &sheprd_session::Workspace) -> &'static str {
    if workspace.branch.as_deref() == Some("master") {
        "master"
    } else {
        "main"
    }
}

pub(super) struct ProjectHeaderArgs<'a> {
    pub(super) endpoint_index: usize,
    pub(super) endpoint_id: &'a str,
    pub(super) endpoint_target: &'a sheprd_client::ConnectTarget,
    pub(super) workspace: &'a sheprd_session::Workspace,
    pub(super) project_id: &'a str,
    pub(super) project_name: &'a str,
    pub(super) group_key: &'a str,
    pub(super) collapsed: bool,
    pub(super) gap: f32,
    pub(super) nest: f32,
    pub(super) look: SidebarLook,
}

impl SheprdWindow {
    /// Appends a clickable 3-Pane project header above a multi-worktree repo's
    /// extracted `main` row when applicable. Returns `(extract_main, skip_row)`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn maybe_append_three_pane_project_header(
        &self,
        spaces: &mut Stateful<Div>,
        space_rows: &mut usize,
        previous_indented: &mut Option<bool>,
        endpoint_index: usize,
        endpoint: &crate::endpoint::Endpoint,
        workspace: &sheprd_session::Workspace,
        depth: u8,
        group: Option<&str>,
        collapsed_repos: &std::collections::HashSet<String>,
        repository_gap: f32,
        nest: f32,
        look: SidebarLook,
        cx: &mut Context<Self>,
    ) -> (bool, bool) {
        let Some(group_key) = group.filter(|_| {
            self.config.features.moonframe_layouts && self.sidebar_link.three_pane && depth == 0
        }) else {
            return (false, false);
        };
        let collapsed = collapsed_repos.contains(group_key);
        let gap = if previous_indented.is_some() {
            repository_gap
        } else {
            0.
        };
        let project_name =
            repository::name(workspace).unwrap_or_else(|| workspace_label(workspace, false));
        let header = self.render_three_pane_project_header(
            ProjectHeaderArgs {
                endpoint_index,
                endpoint_id: &endpoint.id,
                endpoint_target: &endpoint.connection.target,
                workspace,
                project_id: project_name,
                project_name,
                group_key,
                collapsed,
                gap,
                nest,
                look,
            },
            cx,
        );
        let taken = std::mem::replace(spaces, div().id("spaces-placeholder"));
        *spaces = taken.child(header);
        *space_rows += 1;
        *previous_indented = Some(true);
        (true, collapsed)
    }

    /// Renders a native-styled clickable project header for 3-Pane mode.
    /// Clicking the header selects the project (showing all agents across
    /// `main` + worktrees); clicking its fold chevron collapses or expands it.
    pub(super) fn render_three_pane_project_header(
        &self,
        args: ProjectHeaderArgs<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let font = &self.config.sidebar;
        let theme = &self.theme;
        let layout = args.look.density;
        let content_x = args.look.content_x();
        let icon_size = scaled(font, 15.);
        let selected = self
            .sidebar_link
            .is_project_picked(Some(args.endpoint_id), args.project_id);
        let avatar_image = self
            .avatars
            .as_ref()
            .zip(Checkout::of(
                args.endpoint_index == 0,
                args.endpoint_target,
                args.workspace,
            ))
            .and_then(|(avatars, checkout)| avatars.image(checkout));
        let tile = repository::Tile::new(args.project_name, theme);
        let pick_id = args.project_id.to_owned();
        let pick_name = args.project_name.to_owned();
        let pick_ep = args.endpoint_id.to_owned();
        let fold_ep = args.endpoint_id.to_owned();
        let fold_key = args.group_key.to_owned();
        let row_id = format!("project-header-{}-{}", args.endpoint_id, args.workspace.id);
        let chevron_id = format!("project-fold-{}-{}", args.endpoint_id, args.workspace.id);

        div()
            .id(SharedString::from(row_id.clone()))
            .debug_selector(move || row_id.clone())
            .flex_none()
            .w_full()
            .when(args.gap > 0., |row| row.mt(px(args.gap)))
            .ps(px(content_x + args.nest))
            .pe(px(content_x))
            .py(px(layout.row_padding.max(2.)))
            .row()
            .items_center()
            .gap(px(layout.gap().max(6.)))
            .cursor_pointer()
            .when(selected, |row| row.bg(rgb(theme.active)))
            .hover(|style| style.bg(rgb(theme.active)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.record_sidebar_project_pick(
                    Some(pick_ep.clone()),
                    pick_id.clone(),
                    pick_name.clone(),
                );
                cx.notify();
            }))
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
                    .truncate()
                    .font_weight(if selected {
                        FontWeight::BOLD
                    } else {
                        FontWeight::SEMIBOLD
                    })
                    .text_color(rgb(theme.foreground))
                    .child(args.project_name.to_owned()),
            )
            .child(
                div()
                    .id(SharedString::from(chevron_id.clone()))
                    .debug_selector(move || chevron_id.clone())
                    .flex_none()
                    .px(px(4.))
                    .text_size(px((font.size * 0.85).max(9.)))
                    .text_color(rgb(theme.muted))
                    .hover(|style| style.text_color(rgb(theme.foreground)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_repository(&fold_ep, &fold_key, cx);
                    }))
                    .child(if args.collapsed { "▸" } else { "▾" }),
            )
    }
}
