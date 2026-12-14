//! Native chat reads and actions for paired devices.

use crate::web::{Shared, chat_credit, share, show};
use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{get, post},
};

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/v2/chat/{pane}", get(crate::native::get_chat))
        .route(
            "/api/v2/chat/{pane}/history",
            get(crate::native::chat_history),
        )
        .route(
            "/api/v2/chat/{pane}/credit",
            post(chat_credit::post).layer(DefaultBodyLimit::max(chat_credit::MAX_BODY)),
        )
        .route(
            "/api/v2/chat/{pane}/summarize",
            post(crate::native::summarize),
        )
        .route("/api/v2/chat/{pane}/title", post(crate::native::title))
        .route(
            "/api/v2/chat/{pane}/share",
            get(share::overview).post(share::create),
        )
        .route("/api/v2/chat/{pane}/share/preview", post(share::preview))
        .route("/api/v2/chat/{pane}/show", post(show::show))
        .route("/api/v2/chat/{pane}/inbox", post(crate::native::edit_inbox))
}
