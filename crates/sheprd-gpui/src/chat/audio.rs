//! One local audio card can play per window. The worker owns the device and
//! decodes a few frames ahead. Dropping the card's playback stops the worker.
// i18n: migrated

use crate::{
    SheprdWindow,
    chat::{Chats, Target},
    i18n::fl,
    voice,
    window::{FileLink, Flash},
};
use gpui::Context;
use std::{
    fs::File,
    io::BufReader,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

pub(crate) fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp3") || ext.eq_ignore_ascii_case("wav"))
}

#[derive(Default)]
struct Controls {
    paused: AtomicBool,
    stopped: AtomicBool,
}

impl Controls {
    /// Both playback and decoding pause together, keeping only the samples
    /// already queued on the device.
    fn ready(&self, player: &rodio::Player, remaining: usize) -> bool {
        if self.paused.load(Ordering::Acquire) {
            player.pause();
            return false;
        }
        player.play();
        player.len() <= remaining
    }
}

/// A pane ID can be reused by a replacement agent or a new conversation.
pub(super) struct Owner {
    target: Target,
    cursor: Option<sheprd_chat_protocol::Cursor>,
}

impl Owner {
    pub(super) fn visible(chats: &Chats, id: &str) -> Option<Self> {
        let pane = chats.pane(id)?;
        (chats.shown(id) && pane.target.is_local()).then(|| Self {
            target: pane.target.clone(),
            cursor: pane.session.since(),
        })
    }

    pub(super) fn current(&self, chats: &Chats) -> bool {
        let id = &self.target.pane_id;
        chats.shown(id)
            && chats
                .pane(id)
                .is_some_and(|pane| pane.is_current(&self.target, self.cursor))
    }
}

pub(crate) struct Playback {
    owner: Owner,
    link: FileLink,
    controls: Arc<Controls>,
    finished: mpsc::Receiver<Result<(), voice::Error>>,
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.controls.stopped.store(true, Ordering::Release);
    }
}

impl Playback {
    pub(super) fn state(&self, pane: &str, path: &str) -> Option<bool> {
        (self.link.pane_id == pane && self.link.path == path)
            .then(|| self.controls.paused.load(Ordering::Acquire))
    }
}

fn play(file: File, controls: &Controls) -> Result<(), voice::Error> {
    let (_device, player) = voice::stream::output()?;
    let wait = |remaining: usize| {
        while !controls.stopped.load(Ordering::Acquire) {
            if controls.ready(&player, remaining) {
                return true;
            }
            thread::sleep(Duration::from_millis(15));
        }
        false
    };
    let mut queued = false;
    voice::stream::decode_file(BufReader::new(file), |samples| {
        if !wait(5) {
            return false;
        }
        player.append(samples);
        queued = true;
        true
    })?;
    if !queued {
        return Err(voice::Error::NoAudio);
    }
    wait(0);
    Ok(())
}

impl SheprdWindow {
    pub(crate) fn toggle_attachment_audio(
        &mut self,
        link: &FileLink,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(audio) = self
            .chats
            .audio
            .as_ref()
            .filter(|audio| audio.link == *link && audio.owner.current(&self.chats))
        else {
            return false;
        };
        audio.controls.paused.fetch_xor(true, Ordering::AcqRel);
        cx.notify();
        true
    }

    pub(crate) fn play_attachment_audio(
        &mut self,
        link: FileLink,
        file: File,
        cx: &mut Context<Self>,
    ) {
        let Some(owner) = Owner::visible(&self.chats, &link.pane_id) else {
            return;
        };
        self.chats.audio = None;
        let controls = Arc::new(Controls::default());
        let worker = controls.clone();
        let (send, finished) = mpsc::sync_channel(1);
        if thread::Builder::new()
            .name("chat-audio".into())
            .spawn(move || {
                let _ = send.send(play(file, &worker));
            })
            .is_err()
        {
            self.show_flash(Flash::warning(fl!("chat-audio-error")), cx);
            return;
        }
        self.chats.audio = Some(Playback {
            owner,
            link,
            controls,
            finished,
        });
        cx.notify();
    }

    pub(super) fn poll_chat_audio(
        &mut self,
        shown: impl Fn(&str) -> bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(audio) = &self.chats.audio else {
            return false;
        };
        if shown(&audio.link.pane_id) && audio.owner.current(&self.chats) {
            match audio.finished.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return false,
                Ok(Ok(())) => {}
                _ => self.show_flash(Flash::warning(fl!("chat-audio-error")), cx),
            }
        }
        self.chats.audio = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::chat::audio::Controls;
    use std::sync::atomic::Ordering;

    #[test]
    fn paused_audio_keeps_the_sample_queue_until_resumed() {
        let controls = Controls::default();
        let (player, mut samples) = rodio::Player::new();
        player.append(rodio::source::SineWave::new(440.0));
        controls.paused.store(true, Ordering::Release);
        assert!(!controls.ready(&player, 5));
        assert!(player.is_paused());
        assert!(samples.by_ref().take(2048).all(|sample| sample == 0.0));
        controls.paused.store(false, Ordering::Release);
        assert!(controls.ready(&player, 5));
        assert!(!player.is_paused());
        assert!(samples.take(4096).any(|sample| sample != 0.0));
        assert!(!controls.ready(&player, 0));
    }
}
