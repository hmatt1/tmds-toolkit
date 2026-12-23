//! Animations: the `.NANR` files (`docs/formats/graphics-2d.md` 2.7). **All of the ROM's are the drawing tool's empty
//! default and the game never plays one**: a viewer should say "no animation".

use super::Graphics2dError;
use super::container::{Reader, blocks, expect, wrong_blocks};
use crate::bytes;

/// How a sequence runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayMode {
    Forward,
    ForwardLoop,
    Reverse,
    ReverseLoop,
}

impl PlayMode {
    fn from_code(code: u32) -> Result<Self, Graphics2dError> {
        Ok(match code {
            1 => Self::Forward,
            2 => Self::ForwardLoop,
            3 => Self::Reverse,
            4 => Self::ReverseLoop,
            _ => {
                return Err(Graphics2dError::Unexpected {
                    what: "play mode",
                    found: code.into(),
                    expected: 2,
                });
            }
        })
    }

    pub fn code(self) -> u32 {
        self as u32 + 1
    }
}

/// One step of a sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub cell: u16,
    /// In 1/60 s.
    pub duration_ticks: u16,
    /// Unused bytes of the file.
    pub filler: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sequence {
    pub loop_start: u16,
    pub mode: PlayMode,
    pub frames: Vec<Frame>,
}

/// The sequences of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Animations {
    sequences: Vec<Sequence>,
    label: Vec<u8>,
}

/// A sequence that animates cells (the high half) by their number only (the low half).
const CELL_INDEX_TYPE: u32 = 0x0001_0000;

impl Animations {
    /// Parses an `.NANR` file whose frames are plain cell numbers.
    pub fn parse(file: &[u8]) -> Result<Self, Graphics2dError> {
        let what = ".NANR";
        let found = blocks(file, what, *b"RNAN", 0x0100)?;
        let (data, label) = match found.as_slice() {
            [(b"KNBA", d), (b"LBAL", l), (b"TXEU", u)] => {
                expect("UEXT size", u.len() as u64, 4)?;
                expect("UEXT", bytes::u32_at(u, 0).unwrap_or(0), 0)?;
                (*d, *l)
            }
            _ => return Err(wrong_blocks(what, &found, "KNBA LBAL TXEU")),
        };
        let r = Reader { what: "ABNK", data };
        let (count, frame_count) = (usize::from(r.u16(0)?), usize::from(r.u16(2)?));
        let frames_at = 24 + 16 * count;
        let results_at = frames_at + 8 * frame_count;
        expect("sequence offset", r.u32(4)?, 24)?;
        expect("frame offset", u64::from(r.u32(8)?), frames_at as u64)?;
        expect("result offset", u64::from(r.u32(12)?), results_at as u64)?;
        expect("ABNK strings", r.u32(16)?, 0)?;
        expect("ABNK user data", r.u32(20)?, 0)?;
        // Everything up to the results exists, so the counts are safe to allocate for.
        r.slice(0, results_at)?;

        let mut sequences = Vec::with_capacity(count);
        let mut next = 0usize;
        // Results are shared or in order: each new one directly follows the last.
        let mut results_end = 0usize;
        for i in 0..count {
            let at = 24 + 16 * i;
            let n = usize::from(r.u16(at)?);
            expect("animation type", r.u32(at + 4)?, CELL_INDEX_TYPE)?;
            expect(
                "offset of a sequence's frames",
                u64::from(r.u32(at + 12)?),
                8 * next as u64,
            )?;
            if next + n > frame_count {
                return Err(super::container::limit(
                    "frames",
                    (next + n) as u64,
                    frame_count as u64,
                ));
            }
            let mut frames = Vec::with_capacity(n);
            for j in next..next + n {
                let f = frames_at + 8 * j;
                let result = bytes::usize_from(r.u32(f)?);
                if result > results_end || !result.is_multiple_of(2) {
                    return Err(Graphics2dError::Unexpected {
                        what: "result of a frame",
                        found: result as u64,
                        expected: results_end as u64,
                    });
                }
                results_end = results_end.max(result + 2);
                frames.push(Frame {
                    cell: r.u16(results_at + result)?,
                    duration_ticks: r.u16(f + 4)?,
                    filler: r.u16(f + 6)?,
                });
            }
            next += n;
            sequences.push(Sequence {
                loop_start: r.u16(at + 2)?,
                mode: PlayMode::from_code(r.u32(at + 8)?)?,
                frames,
            });
        }
        expect("frames of all sequences", next as u64, frame_count as u64)?;
        let end = results_at + results_end;
        expect(
            "ABNK size",
            data.len() as u64,
            end.next_multiple_of(4) as u64,
        )?;
        r.padding(end, data.len(), 0xCC)?;
        Ok(Self {
            sequences,
            label: label.to_vec(),
        })
    }

    pub fn sequences(&self) -> &[Sequence] {
        &self.sequences
    }

    /// The `LABL` block: the sequences' names. Unused.
    pub fn label(&self) -> &[u8] {
        &self.label
    }

    /// Whether anything would move: more than one frame in some sequence. False for every file of the ROM.
    pub fn moves(&self) -> bool {
        self.sequences.iter().any(|s| s.frames.len() > 1)
    }

    /// The highest cell number used, to check against the cells.
    pub fn max_cell(&self) -> Option<u16> {
        let frames = self.sequences.iter().flat_map(|s| &s.frames);
        frames.map(|f| f.cell).max()
    }
}
