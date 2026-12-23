//! Recordings: a wave's header, and its samples as 16-bit PCM (`docs/formats/sound.md` 4.3).

use super::SoundError;
use crate::bytes;

/// The sound hardware's clock: a wave's true rate is this divided by its timer.
pub const BASE_CLOCK_HZ: u32 = 16_756_991;
/// The longest wave decoded. The ROM's longest effect has some 265 000 samples.
pub const MAX_SAMPLES: usize = 1 << 22;

const HEADER: usize = 12;

/// The public IMA-ADPCM step table.
const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const INDEX_STEPS: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WaveFormat {
    Pcm8,
    Pcm16,
    /// The only one in the ROM.
    ImaAdpcm,
}

impl WaveFormat {
    fn samples_per_word(self) -> usize {
        match self {
            Self::Pcm8 => 4,
            Self::Pcm16 => 2,
            Self::ImaAdpcm => 8,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pcm8 => "PCM8",
            Self::Pcm16 => "PCM16",
            Self::ImaAdpcm => "IMA-ADPCM",
        }
    }
}

/// Where a recording is in the archive, and how it is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wave {
    offset: usize,
    format: WaveFormat,
    stored_rate: u16,
    timer: u16,
    samples: usize,
    loop_start: Option<usize>,
    data_bytes: usize,
}

impl Wave {
    /// Reads the header at `offset` of the archive and checks that the data exists.
    pub fn parse(archive: &[u8], offset: usize) -> Result<Self, SoundError> {
        let bad = |reason| SoundError::Wave { offset, reason };
        let past_end = |len| SoundError::OutOfBounds {
            what: "wave",
            offset,
            len,
            size: archive.len(),
        };
        let h: [u8; HEADER] = bytes::array(archive, offset).ok_or_else(|| past_end(HEADER))?;
        let format = match h[0] {
            0 => WaveFormat::Pcm8,
            1 => WaveFormat::Pcm16,
            2 => WaveFormat::ImaAdpcm,
            _ => return Err(bad("unknown sample format")),
        };
        let looped = match h[1] {
            0 => false,
            1 => true,
            _ => return Err(bad("the loop flag is not 0 or 1")),
        };
        let timer = u16::from_le_bytes([h[4], h[5]]);
        if timer == 0 {
            return Err(bad("the timer is 0"));
        }
        let before_loop = usize::from(u16::from_le_bytes([h[6], h[7]]));
        let after = bytes::usize_from(u32::from_le_bytes([h[8], h[9], h[10], h[11]]));
        // In words of 4 bytes. 8 samples per word at most, so this bounds the samples too.
        let words = before_loop
            .checked_add(after)
            .filter(|w| *w <= MAX_SAMPLES / 2)
            .ok_or(SoundError::Limit {
                what: "words of a wave",
                found: before_loop as u64 + after as u64,
                limit: MAX_SAMPLES as u64 / 2,
            })?;
        let data_bytes = 4 * words;
        let data = bytes::slice(archive, offset + HEADER, data_bytes)
            .ok_or_else(|| past_end(HEADER + data_bytes))?;
        // The first word of an ADPCM wave is the decoder's starting state, not sound.
        let header_words = usize::from(format == WaveFormat::ImaAdpcm);
        if header_words == 1 {
            let index = bytes::u16_at(data, 2).ok_or_else(|| bad("no ADPCM header"))?;
            if usize::from(index) >= STEPS.len() {
                return Err(bad("the starting ADPCM index is above 88"));
            }
        }
        let per_word = format.samples_per_word();
        let samples = words.saturating_sub(header_words) * per_word;
        if samples > MAX_SAMPLES {
            return Err(SoundError::Limit {
                what: "samples of a wave",
                found: samples as u64,
                limit: MAX_SAMPLES as u64,
            });
        }
        let loop_start = if looped {
            let words = before_loop
                .checked_sub(header_words)
                .ok_or_else(|| bad("the loop starts before the first sample"))?;
            Some(words * per_word)
                .filter(|s| *s < samples)
                .map(Some)
                .ok_or_else(|| bad("the loop starts past the end"))?
        } else {
            None
        };
        Ok(Self {
            offset,
            format,
            stored_rate: u16::from_le_bytes([h[2], h[3]]),
            timer,
            samples,
            loop_start,
            data_bytes,
        })
    }

    /// Offset of the header in the archive.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Bytes of header and data.
    pub fn len_bytes(&self) -> usize {
        HEADER + self.data_bytes
    }

    pub fn format(&self) -> WaveFormat {
        self.format
    }

    /// The rate field: the true rate **modulo 65536**. Use [`Self::rate_hz`].
    pub fn stored_rate(&self) -> u16 {
        self.stored_rate
    }

    /// What the hardware divides its clock by.
    pub fn timer(&self) -> u16 {
        self.timer
    }

    /// The true sample rate.
    pub fn rate_hz(&self) -> f64 {
        f64::from(BASE_CLOCK_HZ) / f64::from(self.timer)
    }

    pub fn sample_count(&self) -> usize {
        self.samples
    }

    /// The sample a loop goes back to from the end; `None` for a sound that plays once.
    pub fn loop_start(&self) -> Option<usize> {
        self.loop_start
    }

    /// Length of one pass.
    pub fn duration_s(&self) -> f64 {
        self.samples as f64 / self.rate_hz()
    }

    /// The samples, from the archive's bytes the wave was read from. Other bytes give an error or other sound.
    pub fn decode(&self, archive: &[u8]) -> Result<Pcm, SoundError> {
        let data = bytes::slice(archive, self.offset + HEADER, self.data_bytes).ok_or(
            SoundError::OutOfBounds {
                what: "wave",
                offset: self.offset,
                len: self.len_bytes(),
                size: archive.len(),
            },
        )?;
        let samples = match self.format {
            WaveFormat::Pcm8 => data
                .iter()
                .map(|b| i16::from(b.cast_signed()) << 8)
                .collect(),
            WaveFormat::Pcm16 => data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b))
                .collect(),
            WaveFormat::ImaAdpcm => decode_adpcm(data),
        };
        Ok(Pcm {
            samples,
            loop_start: self.loop_start,
            timer: self.timer,
        })
    }
}

/// IMA-ADPCM as the DS does it: a 4-byte header, then two samples per byte, the low nibble first. The limits are
/// -0x7FFF and 0x7FFF, but a header can start at -0x8000.
fn decode_adpcm(data: &[u8]) -> Vec<i16> {
    let Some((header, data)) = data.split_first_chunk::<4>() else {
        return Vec::new();
    };
    let mut sample = i32::from(i16::from_le_bytes([header[0], header[1]]));
    let mut index = i32::from(u16::from_le_bytes([header[2], header[3]])).min(88);
    let mut out = Vec::with_capacity(2 * data.len());
    for byte in data {
        for nibble in [byte & 0xF, byte >> 4] {
            let step = STEPS[index as usize];
            let mut change = step >> 3;
            for (bit, shift) in [(1, 2), (2, 1), (4, 0)] {
                if nibble & bit != 0 {
                    change += step >> shift;
                }
            }
            sample = if nibble & 8 != 0 {
                (sample - change).max(-0x7FFF)
            } else {
                (sample + change).min(0x7FFF)
            };
            index = (index + INDEX_STEPS[usize::from(nibble & 7)]).clamp(0, 88);
            // Within the limits: a step only moves away from -0x8000.
            out.push(sample as i16);
        }
    }
    out
}

/// Decoded sound: one channel of 16-bit samples.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pcm {
    samples: Vec<i16>,
    loop_start: Option<usize>,
    timer: u16,
}

impl Pcm {
    pub fn samples(&self) -> &[i16] {
        &self.samples
    }

    pub fn into_samples(self) -> Vec<i16> {
        self.samples
    }

    /// The sample a loop goes back to from the end; `None` for a sound that plays once.
    pub fn loop_start(&self) -> Option<usize> {
        self.loop_start
    }

    /// The true sample rate, not a whole number.
    pub fn rate_hz(&self) -> f64 {
        f64::from(BASE_CLOCK_HZ) / f64::from(self.timer)
    }

    /// Length of one pass.
    pub fn duration_s(&self) -> f64 {
        self.samples.len() as f64 / self.rate_hz()
    }

    /// For a waveform: the lowest and highest sample of each of `columns` equal parts.
    pub fn peaks(&self, columns: usize) -> Vec<(i16, i16)> {
        let n = self.samples.len();
        // More columns than samples would only repeat them.
        let columns = columns.min(n);
        (0..columns)
            .map(|i| {
                let part = |i: usize| (i as u64 * n as u64 / columns as u64) as usize;
                let part = self.samples.get(part(i)..part(i + 1)).unwrap_or(&[]);
                let lowest = part.iter().copied().min().unwrap_or(0);
                (lowest, part.iter().copied().max().unwrap_or(0))
            })
            .collect()
    }
}
