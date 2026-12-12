//! Keeps the model and thinking level each prompt is sent with in the credit
//! ledger (`sheprd_traces::credit`), so Sheprd can later tell what each
//! costs in plan credit. One background thread writes; a prompt only queues
//! its row and never waits on the disk. A full queue or a ledger that cannot
//! be opened drops the row: this is measurement, never in a turn's way.

use sheprd_traces::credit::TurnSetting;
#[cfg(not(test))]
use std::sync::{OnceLock, mpsc};

/// Rows waiting for the writer; prompts are seconds apart, so this only
/// fills when the disk stalls.
#[cfg(not(test))]
const QUEUE: usize = 64;

/// Queues `turn` for the ledger.
pub(crate) fn record(turn: TurnSetting) {
    #[cfg(test)]
    tests::RECORDED.with(|recorded| recorded.borrow_mut().push(turn));
    #[cfg(not(test))]
    if let Some(sender) = writer() {
        let _ = sender.try_send(turn);
    }
}

#[cfg(not(test))]
fn writer() -> Option<&'static mpsc::SyncSender<TurnSetting>> {
    static WRITER: OnceLock<Option<mpsc::SyncSender<TurnSetting>>> = OnceLock::new();
    WRITER
        .get_or_init(|| {
            let path = sheprd_traces::credit::path()?;
            let (sender, receiver) = mpsc::sync_channel::<TurnSetting>(QUEUE);
            std::thread::Builder::new()
                .name("credit-ledger".into())
                .spawn(move || {
                    let mut ledger = None;
                    for turn in receiver {
                        if ledger.is_none() {
                            let now = chrono::Utc::now().timestamp_millis();
                            ledger = sheprd_traces::credit::Ledger::open(&path, now).ok();
                        }
                        if let Some(open) = &ledger
                            && open.record_turn(&turn).is_err()
                        {
                            // Opened again on the next row, in case the
                            // file was replaced.
                            ledger = None;
                        }
                    }
                })
                .ok()?;
            Some(sender)
        })
        .as_ref()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::TurnSetting;
    use std::cell::RefCell;

    thread_local! {
        pub(crate) static RECORDED: RefCell<Vec<TurnSetting>> = const { RefCell::new(Vec::new()) };
    }

    /// The rows this test thread queued, taken.
    pub(crate) fn take() -> Vec<TurnSetting> {
        RECORDED.with(|recorded| std::mem::take(&mut *recorded.borrow_mut()))
    }
}
