//! A ghost file: header, the checked record stream and its true end (`docs/formats/ghosts.md` 1, 3).

use super::record::{GhostState, RawRecord, as_written, flags, shown_matrix};
use super::{GhostError, TICK};
use crate::bytes::{u32_at, usize_from};
use crate::tracks::fx::Mtx43;
use crate::tracks::{GHOST_VERSION, HUD_MAX_TIME};

/// The most records a ghost may have: as many as the race clock can show (99:59.98), 35 times the longest of the ROM.
pub const MAX_RECORDS: usize = (HUD_MAX_TIME / TICK) as usize;
/// Bytes before the checkpoint table.
const FIXED_HEADER: usize = 20;

/// The header's words, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GhostHeader {
    /// fx32 raw seconds. The game compares it as an s32.
    pub finish_time: u32,
    /// `dataSize`: how long the record stream claims to be, in bytes.
    pub declared_size: u32,
    pub lap_count: u32,
    /// Checkpoints per lap; on a multilap track the start line is the last one.
    pub checkpoint_count: u32,
}

/// Why a record is not valid (3.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopReason {
    /// It does not fit into the declared size or the file; also: the file ends where a record should begin.
    CutOff,
    /// The game's writer would have stored the same values in other bytes.
    NotAsWritten,
    /// A direction row is no longer about 1 long.
    RowLength,
    /// Up and forward are far from perpendicular.
    RowAngle,
}

impl StopReason {
    pub fn text(self) -> &'static str {
        match self {
            StopReason::CutOff => "the record is cut off",
            StopReason::NotAsWritten => "the game would not have written this record",
            StopReason::RowLength => "the car's axes lose their length",
            StopReason::RowAngle => "the car's axes are not at right angles",
        }
    }
}

/// The first record that is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stop {
    /// Its number, which is also the number of valid records.
    pub record: usize,
    /// Bytes from the first record.
    pub offset: usize,
    pub reason: StopReason,
}

/// Where the recording really ends.
///
/// The check verifies a stream, it does not find its end: a 0x00 byte is a valid, empty record, so zeros after the
/// recording but inside the declared size are taken for a car that stands still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamEnd {
    /// Every record up to the declared size is valid. That alone does not make the drive complete: the game stops
    /// recording without notice when its buffer is full. See [`Ghost::reaches_finish_time`].
    Declared,
    /// The check stopped **after** the finish time: the declared size is too large, and nothing of the race is missing as
    /// far as anyone can tell.
    CheckStopped(Stop),
    /// The check stopped before the finish time (or there is none): the rest of the drive is lost.
    Damaged(Stop),
}

impl StreamEnd {
    pub fn stop(&self) -> Option<&Stop> {
        match self {
            StreamEnd::Declared => None,
            StreamEnd::CheckStopped(s) | StreamEnd::Damaged(s) => Some(s),
        }
    }

    pub fn is_damaged(&self) -> bool {
        matches!(self, StreamEnd::Damaged(_))
    }
}

/// The state after one record, packed into 36 bytes: the **carried** values, not the differences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GhostRecord {
    position: [i32; 3],
    // Valid rows are 4096 ± 64 long, so their components fit.
    up: [i16; 3],
    forward: [i16; 3],
    wheel_angle: u16,
    flags: u8,
    steering: i8,
    lean: i8,
    compressions: [u8; 4],
}

impl GhostRecord {
    /// `None` when a value does not fit, which the row test rules out.
    fn pack(flags: u8, s: &GhostState) -> Option<Self> {
        let short = |r: [i32; 3]| -> Option<[i16; 3]> {
            Some([
                i16::try_from(r[0]).ok()?,
                i16::try_from(r[1]).ok()?,
                i16::try_from(r[2]).ok()?,
            ])
        };
        let [_, up, forward, position] = s.packed.m;
        Some(Self {
            position,
            up: short(up)?,
            forward: short(forward)?,
            wheel_angle: u16::try_from(s.wheel_angle).ok()?,
            flags,
            steering: s.steering,
            lean: s.lean,
            compressions: s.compressions,
        })
    }

    /// The record's first byte: which fields it changed ([`flags`]).
    pub fn flags(&self) -> u8 {
        self.flags
    }

    /// fx32 raw u.
    pub fn position(&self) -> [i32; 3] {
        self.position
    }

    /// The reader's whole state after this record.
    pub fn state(&self) -> GhostState {
        let mut packed = Mtx43::IDENTITY;
        packed.m[1] = self.up.map(i32::from);
        packed.m[2] = self.forward.map(i32::from);
        packed.m[3] = self.position;
        GhostState {
            packed,
            steering: self.steering,
            lean: self.lean,
            compressions: self.compressions,
            wheel_angle: i32::from(self.wheel_angle),
        }
    }

    /// The car's world matrix M as the game places it (fx32 raw).
    pub fn matrix(&self) -> Mtx43 {
        let s = self.state();
        let [_, up, forward, position] = s.packed.m;
        // Rows this short never make the arithmetic wrap.
        shown_matrix(up, forward, position).unwrap_or(s.packed)
    }
}

/// A decoded ghost. It can only be made by [`Ghost::decode`], so its records are valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ghost {
    header: GhostHeader,
    checkpoint_times: Vec<u32>,
    records: Vec<GhostRecord>,
    end: StreamEnd,
    stream_offset: usize,
    stream_len: usize,
    file_len: usize,
    all_flags: u8,
    /// Whether the last checkpoint of a lap is the start line: guessed from the table until a track says so.
    pub(super) multilap: bool,
}

impl Ghost {
    /// Reads a file. Records are decoded up to the declared size or the first one that is not valid ([`Ghost::end`]).
    ///
    /// # Errors
    /// A version other than 4, a file shorter than its header and checkpoint table, more than [`MAX_RECORDS`] records.
    pub fn decode(file: &[u8]) -> Result<Self, GhostError> {
        let word = |i: usize| {
            u32_at(file, 4 * i).ok_or(GhostError::Truncated {
                what: "header",
                len: file.len(),
                needed: FIXED_HEADER,
            })
        };
        let version = word(0)?;
        if version != GHOST_VERSION {
            return Err(GhostError::Version(version));
        }
        let header = GhostHeader {
            finish_time: word(1)?,
            declared_size: word(2)?,
            lap_count: word(3)?,
            checkpoint_count: word(4)?,
        };
        let rest = &file[FIXED_HEADER..];
        let entries = u64::from(header.lap_count) * u64::from(header.checkpoint_count);
        let table = usize::try_from(entries)
            .ok()
            .and_then(|n| n.checked_mul(4))
            .and_then(|n| rest.get(..n))
            .ok_or(GhostError::TableSize {
                laps: header.lap_count,
                checkpoints: header.checkpoint_count,
                len: file.len(),
            })?;
        let checkpoint_times = table
            .as_chunks()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect::<Vec<_>>();

        let stream_offset = FIXED_HEADER + table.len();
        let stream = &file[stream_offset..];
        let declared = usize_from(header.declared_size);
        let (records, stop) = decode_stream(stream, declared)?;
        let end = match stop {
            None => StreamEnd::Declared,
            Some(s) if finish_record(&header).is_some_and(|f| s.record > f) => {
                StreamEnd::CheckStopped(s)
            }
            Some(s) => StreamEnd::Damaged(s),
        };
        Ok(Self {
            header,
            multilap: checkpoint_times.last() == Some(&0),
            checkpoint_times,
            all_flags: records.iter().fold(0, |a, r| a | r.flags),
            records,
            end,
            stream_offset,
            stream_len: stop.map_or(declared, |s| s.offset),
            file_len: file.len(),
        })
    }

    pub fn header(&self) -> &GhostHeader {
        &self.header
    }

    /// The header's table, `lap × checkpoint_count + checkpoint`, fx32 raw seconds; 0 = not set.
    /// [`Ghost::checkpoint_time`] reads it as the game does.
    pub fn checkpoint_times(&self) -> &[u32] {
        &self.checkpoint_times
    }

    /// The valid records.
    pub fn records(&self) -> &[GhostRecord] {
        &self.records
    }

    pub fn end(&self) -> &StreamEnd {
        &self.end
    }

    /// Where the records start in the file.
    pub fn stream_offset(&self) -> usize {
        self.stream_offset
    }

    /// Bytes of the valid records.
    pub fn stream_len(&self) -> usize {
        self.stream_len
    }

    /// Bytes after the valid records, up to the file's end. They are not decoded.
    pub fn leftover_bytes(&self) -> usize {
        self.file_len - self.stream_offset - self.stream_len
    }

    /// By how many bytes the file is shorter than its declared size.
    pub fn missing_bytes(&self) -> usize {
        usize_from(self.header.declared_size).saturating_sub(self.file_len - self.stream_offset)
    }

    /// The record at the finish time, whether the recording has it or not. `None` without a finish time. In a ghost
    /// whose clock runs ahead ([`super::TrackRun::clock_ahead_ticks`]) the car crosses the line earlier.
    pub fn finish_record(&self) -> Option<usize> {
        finish_record(&self.header)
    }

    /// Whether the recording lasts until its finish time. False for one that ran out of buffer, is damaged, or has no
    /// finish time.
    ///
    /// This goes by the clock alone. Two medal ghosts whose clock runs ahead have 1 and 16 records too few for it although
    /// their car does cross the line: with the track at hand, ask [`super::TrackRun::finish`] instead.
    pub fn reaches_finish_time(&self) -> bool {
        self.finish_record().is_some_and(|f| f < self.records.len())
    }

    /// Whether steering, lean and compressions were recorded. Hot-seat recordings have none: draw them with
    /// [`crate::cars::RestPose::pose`] and [`GhostRecord::matrix`], because their compressions of 0 put the wheels into
    /// the ground. Every medal ghost has them.
    pub fn has_detail(&self) -> bool {
        self.all_flags & flags::DETAIL != 0
    }
}

fn finish_record(h: &GhostHeader) -> Option<usize> {
    (h.finish_time != 0).then(|| usize_from(h.finish_time / TICK as u32))
}

fn decode_stream(
    stream: &[u8],
    declared: usize,
) -> Result<(Vec<GhostRecord>, Option<Stop>), GhostError> {
    let data = &stream[..declared.min(stream.len())];
    // The ROM's records are 16.9 bytes on average. This reserves at most about twice the stream's size.
    let mut records = Vec::with_capacity((data.len() / 16).min(MAX_RECORDS));
    let mut state = GhostState::default();
    let mut at = 0;
    let stop = loop {
        let stop = |reason| {
            Some(Stop {
                record: records.len(),
                offset: at,
                reason,
            })
        };
        if at == declared {
            break None;
        }
        let rest = &data[at..];
        let Some(raw) = RawRecord::parse(rest) else {
            break stop(StopReason::CutOff);
        };
        let mut next = state;
        next.apply(&raw);
        if !as_written(&state, &next, &rest[..raw.len]) {
            break stop(StopReason::NotAsWritten);
        }
        if let Some(fault) = next.row_fault() {
            break stop(fault);
        }
        let Some(packed) = GhostRecord::pack(raw.flags, &next) else {
            break stop(StopReason::RowLength);
        };
        if records.len() == MAX_RECORDS {
            return Err(GhostError::Limit {
                what: "records",
                limit: MAX_RECORDS,
            });
        }
        records.push(packed);
        state = next;
        at += raw.len;
    };
    records.shrink_to_fit();
    Ok((records, stop))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_are_compact() {
        assert_eq!(std::mem::size_of::<GhostRecord>(), 36);
        assert_eq!(MAX_RECORDS / 10_000, 36);
    }
}
