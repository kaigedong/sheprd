//! A live share read once, as the browser worker reads it: enroll with the
//! invitation's bootstrap key, resume with this guest's own key, read the
//! current view, then page back through older entries while the host
//! pages and the caps and deadline allow.

use super::{Error, MAX_ENTRIES, TRANSCRIPT_ROOM, history::History};
use sheprd_chat_protocol::{Transcript, sharing::MAX_RESPONSE_BYTES};
use sheprd_relay::{Endpoint, client_ws};
use sheprd_share_viewer::guest::{self, Guest, MAX_ADMISSION_BYTES};
use sheprd_tunnel::frame;
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::Instant,
};

/// How long one dial may take to open and prove its key.
const DIAL: Duration = Duration::from_secs(10);
/// Reads the host answers without a view or a page before giving up on
/// one, as the view kept changing under the request.
const TRIES: usize = 3;

/// One tunnel through the relay, as a stream of framed records.
struct Connection {
    session: client_ws::Session,
    decoder: frame::Decoder,
}

impl Connection {
    async fn dial(guest: &Guest, net: &Endpoint, enrollment: bool) -> Result<Self, Error> {
        let config = client_ws::Config {
            handshake_timeout: DIAL,
            ..client_ws::Config::default()
        };
        let session = client_ws::dial_with(net, guest.route(), guest.dial_key(enrollment), &config)
            .await
            .map_err(Error::Relay)?;
        Ok(Self {
            session,
            decoder: frame::Decoder::default(),
        })
    }

    async fn send(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.session.write_all(bytes).await.map_err(Error::Io)?;
        self.session.flush().await.map_err(Error::Io)
    }

    /// The next record, without its frame prefix.
    async fn record(&mut self) -> Result<Vec<u8>, Error> {
        loop {
            if let Some(record) = self.decoder.next_frame() {
                if record.is_empty() {
                    return Err(Error::Limit);
                }
                return Ok(record);
            }
            let mut buffer = vec![0; self.decoder.wanted().min(frame::MAX_FRAME)];
            let read = self.session.read(&mut buffer).await.map_err(Error::Io)?;
            if read == 0 {
                return Err(Error::Closed);
            }
            self.decoder.push(&buffer[..read]);
        }
    }

    /// One response: a `u32` length, then the body, both of which may span
    /// records.
    async fn response(&mut self, guest: &mut Guest, limit: usize) -> Result<Vec<u8>, Error> {
        let mut header = Vec::with_capacity(4);
        let mut body: Option<(usize, Vec<u8>)> = None;
        loop {
            let plain = guest.open(&self.record().await?).map_err(Error::session)?;
            let mut part = plain.as_slice();
            if body.is_none() {
                let take = part.len().min(4 - header.len());
                header.extend_from_slice(&part[..take]);
                part = &part[take..];
                let Ok(prefix) = <[u8; 4]>::try_from(header.as_slice()) else {
                    continue;
                };
                let length = u32::from_be_bytes(prefix) as usize;
                if length == 0 || length > limit {
                    return Err(Error::Limit);
                }
                body = Some((length, Vec::with_capacity(length)));
            }
            let Some((length, bytes)) = body.as_mut() else {
                continue;
            };
            if bytes.len() + part.len() > *length {
                return Err(Error::Limit);
            }
            bytes.extend_from_slice(part);
            if bytes.len() == *length {
                return Ok(std::mem::take(bytes));
            }
        }
    }

    /// The Noise handshake and the join or resume. Returns whether the host
    /// pages.
    async fn admit(&mut self, guest: &mut Guest, enrollment: bool) -> Result<bool, Error> {
        self.send(&guest.begin().map_err(Error::session)?).await?;
        let answer = self.record().await?;
        let request = guest.admit(&answer, enrollment).map_err(Error::session)?;
        self.send(&request).await?;
        let reply = self.response(guest, MAX_ADMISSION_BYTES).await?;
        guest::admitted(&reply, enrollment).map_err(Error::session)
    }

    /// Sends `request` and applies the answer. Returns whether the view
    /// changed.
    async fn exchange(&mut self, guest: &mut Guest, request: &[u8]) -> Result<bool, Error> {
        self.send(request).await?;
        let body = self.response(guest, MAX_RESPONSE_BYTES).await?;
        guest.update(&body).map_err(Error::session)
    }
}

/// Reads the share `guest` holds through the relay at `net`, by `deadline`.
/// The current view must arrive by then; older pages are gathered until it.
pub(super) async fn read(
    mut guest: Guest,
    net: &Endpoint,
    deadline: Instant,
) -> Result<Transcript, Error> {
    let (mut connection, pages) = tokio::time::timeout_at(deadline, async {
        let mut enrolling = Connection::dial(&guest, net, true).await?;
        enrolling.admit(&mut guest, true).await?;
        // The host waits for this close before it forgets the dial.
        let _ = enrolling.session.shutdown().await;
        drop(enrolling);
        let mut connection = Connection::dial(&guest, net, false).await?;
        let pages = connection.admit(&mut guest, false).await?;
        for _ in 0..TRIES {
            let request = guest.read().map_err(Error::session)?;
            if connection.exchange(&mut guest, &request).await? {
                return Ok((connection, pages));
            }
            let _ = guest.take_page();
        }
        Err(Error::Timeout)
    })
    .await
    .map_err(|_| Error::Timeout)??;
    let mut history = History::new(MAX_ENTRIES, TRANSCRIPT_ROOM);
    // The last view applied whole: a failed update may leave the guest's
    // own copy part changed.
    let mut view = guest.transcript().clone();
    if let Some(cursor) = guest.cursor() {
        history.shown(cursor.epoch, &view);
    }
    if pages {
        // Older entries are a best effort: whatever arrived by the deadline
        // or before a failure is kept, and the view stays truncated.
        let _ = tokio::time::timeout_at(
            deadline,
            page_back(&mut guest, &mut connection, &mut history, &mut view),
        )
        .await;
    }
    let _ = connection.session.shutdown().await;
    Ok(history.finish(view))
}

async fn page_back(
    guest: &mut Guest,
    connection: &mut Connection,
    history: &mut History,
    view: &mut Transcript,
) -> Result<(), Error> {
    let mut tries = 0;
    while history.wants_more() {
        let Some(request) = guest.older().map_err(Error::session)? else {
            return Ok(());
        };
        let changed = connection.exchange(guest, &request).await?;
        let Some(cursor) = guest.cursor() else {
            return Ok(());
        };
        if changed {
            view.clone_from(guest.transcript());
            history.shown(cursor.epoch, view);
        }
        match guest.take_page() {
            Some(page) => {
                tries = 0;
                history.page(cursor.epoch, page);
            }
            None => {
                tries += 1;
                if tries >= TRIES {
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}
