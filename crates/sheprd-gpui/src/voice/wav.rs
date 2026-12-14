//! Streamed 16-bit PCM WAV, which the providers that send raw samples
//! arrive as. Rodio is built with MP3 alone, so these are read here and
//! played as samples, starting with the first ones to arrive.
use super::Error;
use std::io::{self, Read};

/// A WAV stream's layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Format {
    pub channels: u16,
    pub rate: u32,
}

/// Header chunks larger than this are not speech.
const HEADER_LIMIT: u64 = 64 * 1024;

pub(super) fn is_wav(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE"
}

/// The header for 16-bit samples still to come, whose length is unknown.
pub(super) fn header(rate: u32, channels: u16) -> Vec<u8> {
    let block = channels * 2;
    let mut file = Vec::with_capacity(44);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&u32::MAX.to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&channels.to_le_bytes());
    file.extend_from_slice(&rate.to_le_bytes());
    file.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
    file.extend_from_slice(&block.to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&u32::MAX.to_le_bytes());
    file
}

/// Reads up to the samples and returns the data chunk's declared byte count.
/// Only a finished file can be relied upon to know that count.
pub(super) fn read_header(reader: &mut impl Read) -> Result<(Format, u64), Error> {
    let mut format = None;
    let mut seen = 0u64;
    loop {
        let mut chunk = [0; 8];
        reader.read_exact(&mut chunk).map_err(Error::Stream)?;
        let size = u64::from(u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]));
        if &chunk[..4] == b"data" {
            return Ok((format.ok_or(Error::NoAudio)?, size));
        }
        seen += 8 + size;
        if seen > HEADER_LIMIT {
            return Err(Error::NoAudio);
        }
        // Chunks are padded to an even size.
        let mut body = Vec::new();
        reader
            .take(size + size % 2)
            .read_to_end(&mut body)
            .map_err(Error::Stream)?;
        if &chunk[..4] == b"fmt " {
            format = Some(fmt(&body).ok_or(Error::NoAudio)?);
        }
    }
}

fn fmt(body: &[u8]) -> Option<Format> {
    let word = |i: usize| Some(u16::from_le_bytes([*body.get(i)?, *body.get(i + 1)?]));
    let rate = u32::from(word(4)?) | u32::from(word(6)?) << 16;
    let channels = word(2)?;
    // PCM, or the extensible format holding it.
    (matches!(word(0)?, 1 | 0xFFFE)
        && word(14)? == 16
        && (1..=8).contains(&channels)
        && (8_000..=192_000).contains(&rate))
    .then_some(Format { channels, rate })
}

/// Fills `buffer` as far as the stream allows, returning how much it
/// read: less only at the end.
pub(super) fn fill(reader: &mut impl Read, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
    Ok(filled)
}

/// `samples` as Rodio plays them.
pub(super) fn floats(samples: &[u8]) -> Vec<f32> {
    samples
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.0)
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_the_header_it_writes() {
        let file = header(24_000, 1);
        assert_eq!(file.len(), 44);
        assert!(is_wav(&file));
        let (format, bytes) = read_header(&mut &file[12..]).unwrap();
        assert_eq!(bytes, u64::from(u32::MAX));
        assert_eq!(
            format,
            Format {
                channels: 1,
                rate: 24_000
            }
        );
        assert_eq!(
            floats(&[1, 0, 0xFF, 0x7F]),
            [1.0 / 32768.0, 32767.0 / 32768.0]
        );
    }

    #[test]
    fn skips_other_chunks_before_the_samples() {
        let mut file = header(16_000, 1);
        // A LIST chunk of odd size, with its pad byte, before "data".
        let list = [b"LIST".as_slice(), &3u32.to_le_bytes(), b"abc\0"].concat();
        file.splice(36..36, list);
        file.extend([1, 0]);
        let mut rest = &file[12..];
        let (format, _) = read_header(&mut rest).unwrap();
        assert_eq!(format.rate, 16_000);
        assert_eq!(rest, [1, 0]);
    }

    #[test]
    fn refuses_what_it_cannot_play() {
        let mut float = header(24_000, 1);
        float[20] = 3;
        assert!(matches!(
            read_header(&mut &float[12..]),
            Err(Error::NoAudio)
        ));
        let headless = &header(24_000, 1)[12..36];
        assert!(matches!(
            read_header(&mut &headless[..]),
            Err(Error::Stream(_))
        ));
        let mut huge = header(24_000, 1);
        huge.splice(
            36..36,
            [b"junk".as_slice(), &u32::MAX.to_le_bytes()].concat(),
        );
        assert!(matches!(read_header(&mut &huge[12..]), Err(Error::NoAudio)));
    }
}
