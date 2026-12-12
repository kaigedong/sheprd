//! Feeds the credit ledger (`sheprd_traces::credit`): every plan usage
//! answer the app gets, and a read asked for whenever a chat's turn ends or
//! its model or thinking level changes, so each span of work has a reading
//! on both sides. Writing happens on the background executor.
// i18n: data

use super::{Fresh, Host, model::Window};
use sheprd_chat_protocol::{OptionCategory, Status, Transcript};
use sheprd_traces::credit::PlanRead;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};

/// Set when any chat reaches a boundary; the window's usage poll takes it.
static BOUNDARY: AtomicBool = AtomicBool::new(false);

/// Whether a chat reached a boundary since the last call.
pub(crate) fn take_boundary() -> bool {
    BOUNDARY.swap(false, Ordering::AcqRel)
}

/// What one chat last ran with, to notice a turn ending or a setting
/// changing as its transcript updates.
#[derive(Debug, Default)]
pub(crate) struct Boundary {
    seen: Option<(bool, Option<String>, Option<String>)>,
}

impl Boundary {
    /// Looks at `transcript` after an update and flags a boundary when a
    /// turn just ended or the model or thinking level changed. The first
    /// look only remembers. Returns whether it flagged one.
    pub(crate) fn observe(&mut self, transcript: &Transcript) -> bool {
        let working = transcript.status == Status::Working;
        let model = transcript.current_choice(OptionCategory::Model);
        let effort = transcript.current_choice(OptionCategory::ThoughtLevel);
        let crossed = match &self.seen {
            Some((was_working, was_model, was_effort)) => {
                let ended = *was_working && !working;
                let switched = was_model.as_deref() != model || was_effort.as_deref() != effort;
                if switched {
                    self.seen = None;
                }
                ended || switched
            }
            None => false,
        };
        match &mut self.seen {
            Some(seen) => seen.0 = working,
            None => self.seen = Some((working, model.map(Into::into), effort.map(Into::into))),
        }
        if crossed {
            BOUNDARY.store(true, Ordering::Release);
        }
        crossed
    }
}

/// The ledger rows for `fresh` answers: each headline window and each
/// further limit a service reports.
pub(crate) fn rows(fresh: &[Fresh]) -> Vec<PlanRead> {
    let mut rows = Vec::new();
    for answer in fresh {
        let Some(host) = host_label(&answer.host) else {
            continue;
        };
        let at = millis(answer.at);
        let account = answer
            .report
            .account
            .email
            .as_ref()
            .map(ToString::to_string);
        let limits = answer
            .report
            .sections
            .iter()
            .filter_map(|section| match section {
                super::model::Section::Limit(window) => Some(window),
                _ => None,
            });
        for window in answer.report.windows.iter().chain(limits) {
            rows.push(row(&host, answer, account.clone(), at, window));
        }
    }
    rows
}

fn row(host: &str, answer: &Fresh, account: Option<String>, at: i64, window: &Window) -> PlanRead {
    PlanRead {
        at,
        host: host.to_owned(),
        provider: answer.report.provider.id().to_owned(),
        account,
        window: window_id(&window.kind),
        used: f64::from(window.used),
        resets_at: window.resets_at.map(millis),
        length_s: window
            .length
            .or_else(|| window.kind.length())
            .map(|length| i64::try_from(length.as_secs()).unwrap_or(i64::MAX)),
    }
}

/// A stable name for a window, never translated.
fn window_id(kind: &super::model::Kind) -> String {
    use super::model::Kind;
    match kind {
        Kind::Session => "session".into(),
        Kind::Daily => "daily".into(),
        Kind::Weekly => "weekly".into(),
        Kind::Monthly => "monthly".into(),
        Kind::Named(name) => name.key(),
    }
}

/// The ledger's name for `host`, or `None` for one whose numbers are not
/// real readings.
fn host_label(host: &Host) -> Option<String> {
    match host {
        Host::Local => Some("local".into()),
        Host::Ssh(target) => Some(format!("ssh:{target}")),
        Host::Wsl(distro) => Some(format!("wsl:{distro}")),
        Host::Demo => None,
        #[cfg(feature = "azure")]
        Host::Azure { .. } => None,
    }
}

fn millis(at: SystemTime) -> i64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// Keeps `rows` in the ledger on the background executor. A ledger that
/// cannot be opened or written loses these rows: the app never waits on it.
pub(crate) fn write(rows: Vec<PlanRead>, cx: &gpui::App) {
    if rows.is_empty() || cfg!(test) {
        return;
    }
    cx.background_executor()
        .spawn(async move {
            let Some(path) = sheprd_traces::credit::path() else {
                return;
            };
            let now = millis(SystemTime::now());
            if let Err(error) = sheprd_traces::credit::Ledger::open(&path, now)
                .and_then(|mut ledger| ledger.record_reads(&rows))
            {
                tracing::debug!("credit ledger: {error}");
            }
        })
        .detach();
}

#[cfg(test)]
mod tests;
