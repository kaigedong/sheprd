//! A standalone title from the selected pane's own agent and recent context.

use crate::{
    hub::{chat_title, row_summary},
    web::{ApiError, Device, Shared},
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub(crate) struct Answer {
    title: String,
}

pub(crate) async fn title(
    State(state): State<Shared>,
    _device: Device,
    Path(pane): Path<String>,
) -> Result<Json<Answer>, ApiError> {
    state.hub.layout().chat(&pane).ok_or(ApiError::NotFound)?;
    let link = state.hub.chat(&pane).ok_or(ApiError::NotFound)?;
    let (transcript, _) = link.base();
    let agent = sheprd_client::one_shot::naming_agent(&transcript.agent)
        .ok_or(ApiError::Invalid("unknown naming agent for this chat"))?;
    let input = row_summary::excerpt_of(&transcript);
    if input.is_empty() {
        return Err(ApiError::Invalid("nothing has been said in this chat yet"));
    }
    // Shares the summaries' cap, as each runs an agent program.
    let slot = row_summary::Slot::take()?;
    let title = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        chat_title::run(agent, &input)
    })
    .await
    .map_err(|_| row_summary::Error::Naming {
        agent: agent.display_name(),
        source: sheprd_client::one_shot::Error::Failed,
    })??;
    Ok(Json(Answer { title }))
}
