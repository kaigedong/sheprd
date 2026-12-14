//! Decode incoming MP3 bytes, or a WAV file, on the network worker. The
//! audio device only consumes decoded samples, so a stalled socket cannot
//! block its callback.
use super::{Error, http_agent_lenient, wav};
use rodio::{Player, Source, buffer::SamplesBuffer};
use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Clone, PartialEq)]
pub(crate) enum Kind {
    Message {
        window: gpui::EntityId,
        pane: gpui::SharedString,
        entry: u64,
    },
    Preview,
    /// Voice mode reading an agent's answer aloud.
    Conversation,
}

struct Playback {
    kind: Kind,
    agent: ureq::Agent,
    cancelled: AtomicBool,
}

static ACTIVE: Mutex<Option<Arc<Playback>>> = Mutex::new(None);

pub(crate) struct Session(Arc<Playback>);

impl Session {
    pub(crate) fn begin(kind: Kind) -> Option<Self> {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(previous) = active.take() {
            previous.stop();
            if matches!(&kind, Kind::Message { .. }) && previous.kind == kind {
                return None;
            }
        }
        let next = Arc::new(Playback {
            kind,
            agent: http_agent_lenient(300),
            cancelled: AtomicBool::new(false),
        });
        *active = Some(next.clone());
        Some(Self(next))
    }

    pub(crate) fn playing(kind: &Kind) -> bool {
        ACTIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|p| &p.kind == kind && !p.cancelled.load(Ordering::Acquire))
    }

    pub(crate) fn stop_preview() {
        let active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(playing) = active.as_ref().filter(|p| p.kind == Kind::Preview) {
            playing.stop();
        }
    }

    /// Stops this playback and its downloads at once.
    pub(crate) fn stop(&self) {
        self.0.stop();
    }

    pub(super) fn agent(&self) -> &ureq::Agent {
        &self.0.agent
    }
    pub(crate) fn cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Acquire)
    }
}

impl Playback {
    fn stop(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.agent.clone().shutdown();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if active.as_ref().is_some_and(|p| Arc::ptr_eq(p, &self.0)) {
            active.take();
        }
    }
}

/// Rodio accepts a seek interface even when decoding a forward-only stream.
/// Preserve transport errors: the decoder iterator would turn them into EOF.
struct Forward<R> {
    reader: R,
    failed: Arc<Mutex<Option<io::Error>>>,
}

impl<R: Read> Read for Forward<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buffer).inspect_err(|err| {
            *self.failed.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(io::Error::new(err.kind(), err.to_string()));
        })
    }
}
impl<R> Seek for Forward<R> {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[derive(Clone, Copy)]
enum Input {
    File,
    Stream,
}

pub(crate) fn decode_file(
    reader: impl Read + Send + Sync + 'static,
    enqueue: impl FnMut(SamplesBuffer) -> bool,
) -> Result<(), Error> {
    decode_from(reader, Input::File, enqueue)
}

pub(super) fn decode(
    reader: impl Read + Send + Sync + 'static,
    enqueue: impl FnMut(SamplesBuffer) -> bool,
) -> Result<(), Error> {
    decode_from(reader, Input::Stream, enqueue)
}

fn decode_from(
    mut reader: impl Read + Send + Sync + 'static,
    input: Input,
    mut enqueue: impl FnMut(SamplesBuffer) -> bool,
) -> Result<(), Error> {
    let mut head = Vec::with_capacity(12);
    (&mut reader)
        .take(12)
        .read_to_end(&mut head)
        .map_err(Error::Stream)?;
    if head.is_empty() {
        return Err(Error::NoAudio);
    }
    if wav::is_wav(&head) {
        return decode_wav(reader, input, enqueue);
    }
    let reader = io::Cursor::new(head).chain(reader);
    let failed = Arc::new(Mutex::new(None));
    let mut decoder = rodio::Decoder::builder()
        .with_data(Forward {
            reader,
            failed: failed.clone(),
        })
        .with_hint("mp3")
        .with_seekable(false)
        .build()?;
    let channels = decoder.channels();
    let rate = decoder.sample_rate();
    let block = (rate.get() as usize / 25).max(1) * usize::from(channels.get());
    loop {
        let samples: Vec<_> = decoder.by_ref().take(block).collect();
        if let Some(err) = failed.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return Err(Error::Stream(err));
        }
        if samples.is_empty() || !enqueue(SamplesBuffer::new(channels, rate, samples)) {
            return Ok(());
        }
    }
}

/// Queues WAV samples a block at a time as they arrive, as MP3 is.
fn decode_wav(
    mut reader: impl Read,
    input: Input,
    mut enqueue: impl FnMut(SamplesBuffer) -> bool,
) -> Result<(), Error> {
    let (format, bytes) = wav::read_header(&mut reader)?;
    let mut reader = reader.take(match input {
        Input::File => bytes,
        Input::Stream => u64::MAX,
    });
    let (Some(channels), Some(rate)) = (
        std::num::NonZero::new(format.channels),
        std::num::NonZero::new(format.rate),
    ) else {
        return Err(Error::NoAudio);
    };
    let frame = usize::from(format.channels) * 2;
    let mut block = vec![0; (format.rate as usize / 25).max(1) * frame];
    // The start of a frame the next read completes.
    let mut carried = 0;
    // A header with no samples is no speech: say so rather than finish
    // silently, as the header OpenAI's and Deepgram's samples get is ours.
    let mut queued = false;
    loop {
        let read = wav::fill(&mut reader, &mut block[carried..]).map_err(Error::Stream)?;
        let filled = carried + read;
        let whole = filled - filled % frame;
        if whole > 0
            && !enqueue(SamplesBuffer::new(
                channels,
                rate,
                wav::floats(&block[..whole]),
            ))
        {
            return Ok(());
        }
        queued |= whole > 0;
        if filled < block.len() {
            return if queued { Ok(()) } else { Err(Error::NoAudio) };
        }
        block.copy_within(whole..filled, 0);
        carried = filled - whole;
    }
}

pub(super) fn play(
    audio: impl Read + Send + Sync + 'static,
    session: &Session,
) -> Result<(), Error> {
    let (_output, player) = output()?;
    play_to(audio, session, &player)
}

/// The default output and a player on it; the output plays only while kept.
pub(crate) fn output() -> Result<(rodio::MixerDeviceSink, Player), Error> {
    let output = rodio::DeviceSinkBuilder::open_default_sink()?;
    let player = Player::connect_new(output.mixer());
    Ok((output, player))
}

/// The most a speech response may hold.
pub(super) const LIMIT: u64 = 8 * 1024 * 1024;
/// The same for bare samples: 24 kHz needs four times MP3's room for the
/// longest message read, about 11 minutes.
pub(super) const PCM_LIMIT: u64 = 32 * 1024 * 1024;
/// The same for the WAV a service of the user's own answers with: at 48 kHz,
/// the longest message read needs twice the room bare 24 kHz samples do.
pub(super) const WAV_LIMIT: u64 = 64 * 1024 * 1024;

fn play_to(
    audio: impl Read + Send + Sync + 'static,
    session: &Session,
    player: &Player,
) -> Result<(), Error> {
    enqueue(audio, session, player)?;
    while !player.empty() && !session.cancelled() {
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Decodes MP3 or WAV from `reader` into `player` as it arrives, a little ahead of
/// what plays, and returns once all of it is queued: what follows can be
/// queued behind it without a gap.
pub(super) fn enqueue<R: Read + Send + Sync + 'static>(
    reader: R,
    session: &Session,
    player: &Player,
) -> Result<(), Error> {
    decode(reader, |samples| {
        while player.len() >= 6 && !session.cancelled() {
            std::thread::sleep(Duration::from_millis(5));
        }
        if session.cancelled() {
            return false;
        }
        player.append(samples);
        true
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        net::{TcpListener, TcpStream},
        time::Instant,
    };

    #[test]
    fn local_wav_stops_before_tags_but_speech_accepts_unknown_lengths() {
        let mut file = wav::header(24_000, 1);
        file[40..44].copy_from_slice(&4u32.to_le_bytes());
        file.extend([1, 0, 2, 0]);
        file.extend(b"LIST\x04\0\0\0INFO");
        let mut samples = Vec::new();
        decode_file(io::Cursor::new(file.clone()), |block| {
            samples.extend(block);
            true
        })
        .unwrap();
        assert_eq!(samples, wav::floats(&[1, 0, 2, 0]));

        file.truncate(48);
        file[40..44].fill(0);
        let mut streamed = Vec::new();
        decode(io::Cursor::new(file), |block| {
            streamed.extend(block);
            true
        })
        .unwrap();
        assert_eq!(streamed, samples);
    }

    #[test]
    fn decodes_before_eof_and_closes_a_stalled_download() {
        let mp3 = include_bytes!("../../../../assets/sounds/request.mp3");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            // Consume the request headers before waiting for the client to close.
            let mut line = Vec::new();
            while !line.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                line.push(byte[0]);
            }
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\nContent-Length: {}\r\n\r\n",
                mp3.len()
            )
            .unwrap();
            socket.write_all(&mp3[..mp3.len() / 2]).unwrap();
            let mut end = [0];
            matches!(TcpStream::read(&mut socket, &mut end), Ok(0))
        });
        let session = Session::begin(Kind::Preview).unwrap();
        let (player, mut output) = Player::new();
        let start = Instant::now();
        let worker = std::thread::spawn(move || {
            let response = session
                .agent()
                .get(format!("http://{address}/speech"))
                .call()
                .unwrap();
            let audio = response
                .into_body()
                .into_with_config()
                .limit(LIMIT)
                .reader();
            let _ = play_to(audio, &session, &player);
            session.cancelled()
        });
        // Consume the same Rodio queue the device consumes, in real time.
        // The server will never send EOF until Stop closes the socket.
        loop {
            assert!(
                start.elapsed() < Duration::from_secs(4),
                "no output before EOF"
            );
            if output.by_ref().take(480).any(|s| s.abs() > 0.0001) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        eprintln!("First non-silent output after {:?}", start.elapsed());
        let stop = Instant::now();
        Session::stop_preview();
        assert!(worker.join().unwrap());
        assert!(stop.elapsed() < Duration::from_secs(1));
        assert!(
            server.join().unwrap(),
            "Stop must close the unfinished response"
        );
    }

    /// Reads what the test sends, waiting for more until it hangs up.
    struct Pipe(Mutex<std::sync::mpsc::Receiver<Vec<u8>>>, Vec<u8>);

    impl Read for Pipe {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.1.is_empty() {
                match self.0.get_mut().unwrap().recv() {
                    Ok(bytes) => self.1 = bytes,
                    Err(_) => return Ok(0),
                }
            }
            let read = buffer.len().min(self.1.len());
            buffer[..read].copy_from_slice(&self.1[..read]);
            self.1.drain(..read);
            Ok(read)
        }
    }

    #[test]
    fn wav_plays_its_first_samples_before_the_rest_arrive() {
        let samples: Vec<u8> = (0..2400i16).flat_map(|i| (i * 8).to_le_bytes()).collect();
        let (send, receive) = std::sync::mpsc::channel();
        let (played, blocks) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            decode(Pipe(Mutex::new(receive), Vec::new()), |block| {
                played.send(block).is_ok()
            })
        });
        // The header, then 40 ms and an odd byte: the first block plays
        // while the rest has still to come.
        let mut first = wav::header(24_000, 1);
        first.extend(&samples[..1921]);
        send.send(first).unwrap();
        let block = blocks.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(block.sample_rate().get(), 24_000);
        let mut all: Vec<f32> = block.collect();
        assert_eq!(all.len(), 960);
        send.send(samples[1921..].to_vec()).unwrap();
        drop(send);
        worker.join().unwrap().unwrap();
        all.extend(blocks.iter().flatten());
        assert_eq!(all.len(), 2400);
        assert_eq!(all[1], 8.0 / 32768.0);
        assert_eq!(all[2399], 2399.0 * 8.0 / 32768.0);
    }

    #[test]
    fn a_header_without_samples_is_no_audio() {
        let mut file = wav::header(24_000, 1);
        // Half a sample is not a sample either.
        file.push(1);
        let result = decode(io::Cursor::new(file), |_| true);
        assert!(matches!(result, Err(Error::NoAudio)));
    }

    #[test]
    fn mp3_still_decodes_after_the_format_check() {
        let mp3 = include_bytes!("../../../../assets/sounds/request.mp3");
        let mut samples = 0;
        decode(io::Cursor::new(mp3.to_vec()), |block| {
            samples += block.count();
            true
        })
        .unwrap();
        assert!(samples > 0);
    }
}
