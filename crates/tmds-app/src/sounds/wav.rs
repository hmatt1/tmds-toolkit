//! A recording as a WAV file, the same file `tmds sounds export` writes.

use std::sync::Arc;

use tmds_core::sound::{MIXER_HZ, Pcm, Song, listening_copy};

/// 16-bit, one channel, at the recording's rate rounded to whole Hz, with the loop in a `smpl` chunk, which samplers read
/// and players ignore. `None` if it does not fit such a file.
pub fn wav(pcm: &Pcm) -> Option<Vec<u8>> {
    riff(pcm.samples(), 1, pcm.rate_hz(), pcm.loop_start())
}

/// A piece of music, 16-bit, two channels, at the rate at which the DS mixes: all of it, then it goes back once and fades out.
pub fn music_wav(song: &Arc<Song>) -> Option<Vec<u8>> {
    riff(&listening_copy(song), 2, MIXER_HZ, None)
}

fn riff(
    samples: &[i16],
    channels: u16,
    rate_hz: f64,
    loop_start: Option<usize>,
) -> Option<Vec<u8>> {
    let rate = rate_hz.round() as u32;
    let frame = 2 * u32::from(channels);
    let data_bytes = u32::try_from(samples.len().checked_mul(2)?).ok()?;
    let mut chunks = Vec::with_capacity(samples.len() * 2 + 128);
    let mut chunk = |name: &[u8; 4], words: &[u32]| {
        chunks.extend(name);
        chunks.extend((4 * words.len() as u32).to_le_bytes());
        chunks.extend(words.iter().flat_map(|w| w.to_le_bytes()));
    };
    // PCM; bytes per second; bytes for all channels, and 16 bits for each.
    let format = [
        1 | u32::from(channels) << 16,
        rate,
        rate.checked_mul(frame)?,
        frame | 16 << 16,
    ];
    chunk(b"fmt ", &format);
    if let (Some(start), Some(last)) = (loop_start, samples.len().checked_sub(1)) {
        let period_ns = (1e9 / rate_hz).round() as u32;
        let (start, last) = (u32::try_from(start).ok()?, u32::try_from(last).ok()?);
        // Maker, product, period, note 60, fine tuning, two of time code, one loop, no extra data; then the loop: number,
        // forward, first and last sample, fraction, for ever.
        chunk(
            b"smpl",
            &[0, 0, period_ns, 60, 0, 0, 0, 1, 0, 0, 0, start, last, 0, 0],
        );
    }
    chunks.extend(b"data");
    chunks.extend(data_bytes.to_le_bytes());
    chunks.extend(samples.iter().flat_map(|s| s.to_le_bytes()));

    let mut out = b"RIFF".to_vec();
    out.extend(u32::try_from(chunks.len() + 4).ok()?.to_le_bytes());
    out.extend(b"WAVE");
    out.extend(chunks);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tmds_core::sound::Wave;

    #[test]
    fn music_has_two_channels() {
        let song = Arc::new(Song::made_up());
        let file = music_wav(&song).expect("a file");
        assert_eq!(file[20..24], [1, 0, 2, 0], "PCM, two channels");
        assert_eq!(file[32..36], [4, 0, 16, 0]);
        let seconds = (file.len() - 44) as f64 / 4.0 / 32_728.0;
        assert!((seconds - song.duration_s() - 10.0).abs() < 0.01);
    }

    #[test]
    fn the_file_says_what_is_in_it() {
        for looped in [false, true] {
            // 16-bit samples, timer 1676 (9998.2 Hz), the loop from the third.
            let mut w = vec![1, u8::from(looped), 0, 0];
            w.extend(1676u16.to_le_bytes());
            w.extend([1, 0, 1, 0, 0, 0]);
            w.extend([1i16, -2, 300, -400].iter().flat_map(|s| s.to_le_bytes()));
            let pcm = Wave::parse(&w, 0).and_then(|p| p.decode(&w)).expect("pcm");
            let file = wav(&pcm).expect("a file");
            let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().expect("4"));
            assert_eq!(word(4) as usize, file.len() - 8);
            assert_eq!((&file[..4], &file[8..16]), (&b"RIFF"[..], &b"WAVEfmt "[..]));
            assert_eq!((word(16), word(24), word(28)), (16, 9998, 19_996));
            assert_eq!(file[20..24], [1, 0, 1, 0], "PCM, one channel");
            assert_eq!(file[32..36], [2, 0, 16, 0]);
            let data = if looped {
                assert_eq!((&file[36..40], word(40)), (&b"smpl"[..], 60));
                assert_eq!((word(44 + 44), word(44 + 48)), (2, 3), "the loop");
                104
            } else {
                36
            };
            assert_eq!((&file[data..data + 4], word(data + 4)), (&b"data"[..], 8));
            assert_eq!(file[data + 8..], w[12..]);
        }
    }
}
