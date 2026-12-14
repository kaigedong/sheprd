//! The phones' Library: what was sent in this computer's chats and in those
//! of the computers it reads (`sheprd_library`).
//!
//! - `GET /api/v2/library` lists a page, newest first, filtered.
//! - `GET /api/v2/library/{id}/thumb` is an item's JPEG preview.
//! - `GET /api/v2/library/{id}/file` is the copy kept here.
//! - `POST /api/v2/library/purge` removes the copies kept here of what was
//!   sent before a time, or says what it would remove.

use axum::{
    Json,
    body::Body,
    extract::{Path, Query as Params, State},
    http::{StatusCode, header},
    response::{IntoResponse as _, Response},
};
use serde::{Deserialize, Serialize};
use sheprd_library::{Author, Filter, Item, Kind, Library, Listing, Purged};
use std::path::PathBuf;
use tokio::io::AsyncReadExt as _;
use uuid::Uuid;

use super::{ApiError, Device, Shared};

/// Items in a page unless the phone asks for fewer or more.
const PAGE: usize = 60;
/// The longest text a filter takes.
const MAX_QUERY: usize = 512;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("{0} is not a value the library can be filtered by")]
    Filter(&'static str),
    #[error(transparent)]
    Library(#[from] sheprd_library::Error),
    #[error("no state directory for the library")]
    NoLibrary,
    #[error("reading the library stopped")]
    Stopped,
}

impl Error {
    pub(super) fn status(&self) -> StatusCode {
        use sheprd_library::Error as Failure;
        match self {
            Self::Filter(_) => StatusCode::BAD_REQUEST,
            Self::Library(Failure::NotFound) => StatusCode::NOT_FOUND,
            Self::Library(Failure::Gone) => StatusCode::GONE,
            // The copy is on another computer, which may serve it itself.
            Self::Library(Failure::OnHost { .. }) => StatusCode::CONFLICT,
            Self::Library(_) | Self::NoLibrary | Self::Stopped => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

/// Where the library is, after starting to take in the chats kept before it:
/// on a computer without the desktop app, nothing else might before a phone
/// looks. A demo has none.
pub(crate) fn start(demo: bool) -> Option<PathBuf> {
    let path = sheprd_library::path()?;
    if !demo {
        let path = path.clone();
        let started = std::thread::Builder::new()
            .name("library-import".into())
            .spawn(move || {
                if let Err(error) = sheprd_library::local::import_kept(&path) {
                    tracing::warn!(%error, "earlier chats were not imported into the library");
                }
            });
        if let Err(error) = started {
            tracing::warn!(%error, "library import did not start");
        }
    }
    Some(path)
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct Request {
    kind: Option<String>,
    author: Option<String>,
    host: Option<String>,
    repository: Option<String>,
    session: Option<String>,
    q: Option<String>,
    /// The time and id of the last item of the page before.
    before: Option<i64>,
    before_id: Option<Uuid>,
    limit: Option<usize>,
}

impl Request {
    fn filter(self) -> Result<(Filter, usize), Error> {
        let given = |text: Option<String>| text.filter(|text| !text.is_empty());
        let (host, repository) = (given(self.host), given(self.repository));
        let (session, query) = (given(self.session), self.q.unwrap_or_default());
        for (name, text) in [
            ("host", host.as_deref()),
            ("repository", repository.as_deref()),
            ("session", session.as_deref()),
            ("q", Some(query.as_str())),
        ] {
            if text.is_some_and(|text| text.len() > MAX_QUERY) {
                return Err(Error::Filter(name));
            }
        }
        let filter = Filter {
            kind: given(self.kind)
                .map(|kind| Kind::parse(&kind).ok_or(Error::Filter("kind")))
                .transpose()?,
            author: given(self.author)
                .map(|author| Author::parse(&author).ok_or(Error::Filter("author")))
                .transpose()?,
            host,
            repository,
            session,
            query,
            before: self.before.zip(self.before_id),
        };
        Ok((filter, self.limit.unwrap_or(PAGE)))
    }
}

pub(super) async fn list(
    _: Device,
    State(state): State<Shared>,
    Params(request): Params<Request>,
) -> Result<Json<Listing>, ApiError> {
    let (filter, count) = request.filter()?;
    Ok(Json(
        blocking(state, move |path| match Library::open_read_only(&path)? {
            Some(library) => library.listing(&filter, count),
            None => Ok(Listing::default()),
        })
        .await?,
    ))
}

#[derive(Deserialize)]
pub(super) struct Video {
    pane: String,
    epoch: Uuid,
    entry: u64,
    path: String,
}

/// Resolve the conversation on the host. Phones never receive private thread IDs.
pub(super) async fn video(
    _: Device,
    State(state): State<Shared>,
    Json(card): Json<Video>,
) -> Result<Json<Item>, ApiError> {
    let session = state
        .hub
        .chat(&card.pane)
        .and_then(|chat| chat.library_session(card.epoch, card.entry))
        .ok_or(ApiError::NotFound)?;
    Ok(Json(
        blocking(state, move |path| {
            Library::open_read_only(&path)?
                .ok_or(sheprd_library::Error::NotFound)?
                .chat_video(&session, card.entry, &card.path)
        })
        .await?,
    ))
}

pub(super) async fn thumb(
    _: Device,
    State(state): State<Shared>,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let jpeg = blocking(state, move |path| {
        Library::open_read_only(&path)?
            .ok_or(sheprd_library::Error::NotFound)?
            .thumb(id)?
            .ok_or(sheprd_library::Error::NotFound)
    })
    .await?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            // An id names one content for good.
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable",
            ),
        ],
        jpeg,
    )
        .into_response())
}

pub(super) async fn file(
    _: Device,
    State(state): State<Shared>,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let (item, path): (Item, PathBuf) = blocking(state, move |path| {
        Library::open_read_only(&path)?
            .ok_or(sheprd_library::Error::NotFound)?
            .file(id)
    })
    .await?;
    let gone = |_| Error::Library(sheprd_library::Error::Gone);
    let file = tokio::fs::File::open(path).await.map_err(gone)?;
    let size = file.metadata().await.map_err(gone)?.len();
    let chunks = futures_lite::stream::try_unfold(file.take(size), |mut file| async move {
        let mut bytes = vec![0; 64 * 1024];
        let read = file.read(&mut bytes).await?;
        bytes.truncate(read);
        Ok::<_, std::io::Error>((read != 0).then_some((bytes, file)))
    });
    // Always a download: a page an agent wrote must not run as this server's.
    Ok((
        [
            (header::CONTENT_LENGTH, size.to_string()),
            (header::CONTENT_TYPE, "application/octet-stream".into()),
            (header::CONTENT_DISPOSITION, "attachment".into()),
            (header::CACHE_CONTROL, "no-store".into()),
            (
                header::HeaderName::from_static("x-library-mime"),
                item.mime
                    .filter(|mime| mime.bytes().all(|byte| byte.is_ascii_graphic()))
                    .unwrap_or_default(),
            ),
        ],
        Body::from_stream(chunks),
    )
        .into_response())
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Purge {
    /// Unix milliseconds.
    before: i64,
    /// Only count.
    #[serde(default)]
    dry_run: bool,
}

pub(super) async fn purge(
    _: Device,
    State(state): State<Shared>,
    Json(purge): Json<Purge>,
) -> Result<Json<Purged>, ApiError> {
    Ok(Json(
        blocking(state, move |path| {
            if purge.dry_run {
                return match Library::open_read_only(&path)? {
                    Some(library) => library.purgeable(purge.before),
                    None => Ok(Purged::default()),
                };
            }
            Library::open(&path)?.purge(purge.before)
        })
        .await?,
    ))
}

async fn blocking<T: Send + 'static>(
    state: Shared,
    work: impl FnOnce(PathBuf) -> sheprd_library::Result<T> + Send + 'static,
) -> Result<T, Error> {
    let path = state.library.clone().ok_or(Error::NoLibrary)?;
    Ok(tokio::task::spawn_blocking(move || work(path))
        .await
        .map_err(|_| Error::Stopped)??)
}
