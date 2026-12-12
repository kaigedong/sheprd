mod accessibility;
mod adopt;
mod adopt_title;
mod agent_row_rescroll;
mod chats;
mod clear;
mod close;
pub(crate) mod commands;
mod context;
mod control_holder;
mod copy_mode;
mod copy_mode_relink;
mod cross_workspace;
mod effects;
mod ended;
mod fall_through;
mod fallback_bells;
mod fallback_reuse;
mod favorite_keys;
mod file_images;
mod focus;
mod folders;
mod herdr_1_folders;
mod herdr_app;
mod history;
mod hosted_agents;
mod images;
mod kept_chat;
mod kept_checkouts;
mod kept_nesting;
mod kept_ports;
mod kept_workspaces;
mod keys;
mod link_handlers;
mod links;
mod live_workspace_folder;
mod menus;
mod moves;
mod mutes;
mod note_targets;
mod open_terminal;
mod pane_keys;
mod paste;
mod phone;
mod processes;
mod programs;
mod quote;
mod recent;
mod refresh;
mod remote_workspaces;
mod reported_names;
mod requests;
mod resize;
mod restore;
mod saved_tabs;
mod screen;
mod selection;
mod settings;
mod shared_names;
mod shortcuts;
mod shown_checkout;
mod slide;
mod split_shown;
mod stale;
mod tab_status;
mod unended;
mod upload_chips;
mod wanted;
mod window_asks;
mod worker;
mod zoom_drawn;

impl crate::SheprdWindow {
    /// Stands in for the herdr-core session the window builds each tick.
    pub(crate) fn set_core_session(
        &mut self,
        scope: crate::browser::Scope,
        session: sheprd_session::Session,
    ) {
        let sessions = &mut self.core_terminals.sessions;
        sessions.retain(|(known, _)| *known != scope);
        sessions.push((scope, std::sync::Arc::new(session)));
    }
}

/// A view of terminal `name` fed by a scripted herdr-core terminal, for
/// tests outside this module that need a pane to draw.
pub(crate) fn scripted_view(
    name: &str,
    cx: &mut gpui::App,
) -> gpui::Entity<super::CoreTerminalView> {
    use gpui::AppContext as _;
    let id = sheprd_backend::TerminalId::new(name).unwrap();
    let link = super::worker::spawn(
        worker::Scripted::default(),
        id.clone(),
        worker::size(80, 24),
        sheprd_backend::Role::Active,
    )
    .unwrap();
    let painter = std::rc::Rc::new(std::cell::RefCell::new(
        crate::terminal_painter::TerminalPainter::default(),
    ));
    cx.new(|cx| super::CoreTerminalView::new(id, link, accessibility::look(), painter, false, cx))
}
