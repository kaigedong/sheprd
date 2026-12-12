//! `GET /api/v2/usage/you`: the person's own use over a range, for the
//! phones' You pages, only one machine's with `host`, and `/card`, the same
//! span as a share card in the `design` asked for (`classic` by default):
//! prompts, estimated hours, streaks and devices from
//! this computer's traces index, with the clicks, keys, and commands the
//! desktop app counted on this computer. The index holds this computer's
//! sessions and those replicated from the machines it connects to. Without
//! an index or counts yet the summary is empty, never an error.

use super::{ApiError, Device, Shared};
use axum::{
    Json,
    extract::{Query as Params, State},
    http::StatusCode,
    response::IntoResponse,
};
use serde::Deserialize;
use sheprd_traces::{
    Store,
    habits::{Query, Range, Summary, card::Design, counts::Counts},
};

/// The widest offset from UTC any time zone has, in minutes.
const MAX_OFFSET_MINUTES: i64 = 14 * 60;
/// The longest host id a phone may filter by.
const MAX_HOST: usize = 256;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("range must be 7d, 30d, 90d, or 365d")]
    Range,
    #[error("tz must be an offset from UTC in minutes")]
    Offset,
    #[error("design must be classic, receipt, story, or grid")]
    Design,
    #[error("host is too long")]
    Host,
    #[error("no state directory for the traces index")]
    NoIndex,
    #[error("could not read your history: {0}")]
    Read(#[from] sheprd_traces::Error),
    #[error("reading your history stopped")]
    Stopped,
    #[error(transparent)]
    Card(#[from] sheprd_traces::habits::card::Error),
}

impl Error {
    pub(super) fn status(&self) -> StatusCode {
        match self {
            Self::Range | Self::Offset | Self::Design | Self::Host => StatusCode::BAD_REQUEST,
            Self::NoIndex | Self::Read(_) | Self::Stopped | Self::Card(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct Request {
    range: Option<String>,
    /// The phone's offset from UTC in minutes, east positive.
    tz: Option<i64>,
    /// The card's look, for `/card`.
    design: Option<String>,
    /// Only this machine's sessions, by host id; the summary echoes it.
    host: Option<String>,
}

impl Request {
    fn design(&self) -> Result<Design, Error> {
        match self.design.as_deref() {
            Some(name) => Design::parse(name).ok_or(Error::Design),
            None => Ok(Design::default()),
        }
    }

    fn query(self, now: i64) -> Result<Query, Error> {
        let range = match self.range.as_deref() {
            Some(name) => Range::parse(name).ok_or(Error::Range)?,
            None => Range::default(),
        };
        let minutes = self.tz.unwrap_or_default();
        if !(-MAX_OFFSET_MINUTES..=MAX_OFFSET_MINUTES).contains(&minutes) {
            return Err(Error::Offset);
        }
        let host = self.host.filter(|host| !host.is_empty());
        if host.as_ref().is_some_and(|host| host.len() > MAX_HOST) {
            return Err(Error::Host);
        }
        Ok(Query::ending(range, now, minutes * 60_000, host))
    }
}

pub(super) async fn get(
    State(_state): State<Shared>,
    _device: Device,
    Params(request): Params<Request>,
) -> Result<Json<Summary>, ApiError> {
    let query = request.query(super::now_ms() as i64)?;
    let summary = tokio::task::spawn_blocking(move || read(&query))
        .await
        .map_err(|_| Error::Stopped)??;
    Ok(Json(summary))
}

/// `GET /api/v2/usage/you/card`: the same span drawn as the share card,
/// a PNG the phones attach to a post, so every platform shares one card.
pub(super) async fn card(
    State(_state): State<Shared>,
    _device: Device,
    Params(request): Params<Request>,
) -> Result<impl IntoResponse, ApiError> {
    let design = request.design()?;
    let query = request.query(super::now_ms() as i64)?;
    let png = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, Error> {
        Ok(sheprd_traces::habits::card::png(&read(&query)?, design)?)
    })
    .await
    .map_err(|_| Error::Stopped)??;
    Ok((super::usage_card::headers(design.as_str()), png))
}

fn read(query: &Query) -> Result<Summary, Error> {
    let path = sheprd_traces::path().ok_or(Error::NoIndex)?;
    let mut summary = match Store::open_read_only(&path)? {
        Some(store) => store.habits(query)?,
        None => Summary::empty(query),
    };
    // Counts that do not read leave the app's numbers empty rather than
    // failing the history.
    if let Some(counts) = Counts::path().and_then(|path| Counts::load(&path).ok()) {
        summary.app = counts.totals(&query.date(query.since), &query.date(query.until));
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn request(range: Option<&str>, tz: Option<i64>) -> Request {
        Request {
            range: range.map(Into::into),
            tz,
            design: None,
            host: None,
        }
    }

    #[test]
    fn requests_name_a_range_and_an_offset() {
        let now = 1_794_916_800_000;
        let query = request(Some("365d"), Some(60)).query(now).unwrap();
        assert_eq!(query, Query::ending(Range::Year, now, 3_600_000, None));
        let query = request(None, None).query(now).unwrap();
        assert_eq!(query, Query::ending(Range::Month, now, 0, None));
        assert!(matches!(
            request(Some("24h"), None).query(now),
            Err(Error::Range)
        ));
        assert!(matches!(
            request(None, Some(15 * 60)).query(now),
            Err(Error::Offset)
        ));
    }

    #[test]
    fn requests_may_name_one_machine() {
        let now = 1_794_916_800_000;
        let named = |host: &str| Request {
            host: Some(host.into()),
            ..request(None, None)
        };
        assert_eq!(
            named("box").query(now).unwrap(),
            Query::ending(Range::Month, now, 0, Some("box".into()))
        );
        assert_eq!(
            named("").query(now).unwrap(),
            Query::ending(Range::Month, now, 0, None)
        );
        assert!(matches!(
            named(&"h".repeat(MAX_HOST + 1)).query(now),
            Err(Error::Host)
        ));
    }

    #[test]
    fn cards_name_a_design() {
        assert_eq!(request(None, None).design().unwrap(), Design::Classic);
        let named = |name: &str| Request {
            design: Some(name.into()),
            ..request(None, None)
        };
        assert_eq!(named("receipt").design().unwrap(), Design::Receipt);
        assert!(matches!(named("poster").design(), Err(Error::Design)));
    }

    #[test]
    fn an_empty_summary_has_every_day_and_hour() {
        let query = Query::ending(Range::Week, 1_794_916_800_000, 0, None);
        let summary = Summary::empty(&query);
        assert_eq!(summary.totals.prompts, 0);
        assert_eq!(summary.days.len(), 7);
        assert_eq!(summary.hours.len(), 24);
    }
}
