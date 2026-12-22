//! One record: `CarRecording::readFrame` ([`RawRecord`], [`GhostState`]) and `writeFrame` ([`RecordWriter`]), step by
//! step (`docs/formats/ghosts.md` 2-4). Overflow wraps, as on the console.

use super::file::StopReason;
use crate::bytes::{array, slice, u8_at};
use crate::tracks::fx::{self, Mtx43};

/// The bits of a record's first byte.
pub mod flags {
    /// Up row, 3 x s16 differences.
    pub const UP: u8 = 0x01;
    /// Forward row, 3 x s16 differences.
    pub const FORWARD: u8 = 0x02;
    /// Lean, s8.
    pub const LEAN: u8 = 0x04;
    /// Position x and z, 2 x s16 differences.
    pub const POSITION_XZ: u8 = 0x08;
    /// Position, 3 x s16 differences.
    pub const POSITION_XYZ: u8 = 0x10;
    /// Position, 3 x s32, absolute.
    pub const POSITION_ABSOLUTE: u8 = 0x20;
    /// Steering, s8.
    pub const STEERING: u8 = 0x40;
    /// Wheel compressions, 4 x u8.
    pub const COMPRESSIONS: u8 = 0x80;
    /// Any position: the car moved.
    pub const MOVED: u8 = POSITION_XZ | POSITION_XYZ | POSITION_ABSOLUTE;
    /// What a recording without detail never has.
    pub const DETAIL: u8 = LEAN | STEERING | COMPRESSIONS;
}

/// The longest record in bytes.
pub const MAX_RECORD_LEN: usize = 31;
/// How far the length of a packed row may be from 4096 raw in a valid record. Empirical, not a rule of the writer.
pub const ROW_TOLERANCE: i32 = 64;
/// The most |up · forward| of the packed rows may be in a valid record: 256 raw, 3.6 degrees off a right angle. Also
/// empirical: the ROM stays under 27 raw, and packing alone can add about 30. It keeps the shown matrix from collapsing.
pub const MAX_ROW_DOT: i32 = 256;
/// Wheel angle per record that moved the car, and its modulus (fx32 raw radians).
const WHEEL_STEP: i32 = 0x800;
/// A row or position is written when it moved by more than this (`VEC_Mag`, raw).
const MIN_MOVE: i32 = 15;
/// Position differences of this size and more are written absolute.
const SHORT_LIMIT: i32 = 0x7FFF;

/// The position field of a record, raw. The reader takes the first of the three flags that is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionField {
    /// Differences of x and z; y does not change.
    Xz([i16; 2]),
    /// Differences of x, y and z.
    Xyz([i16; 3]),
    /// The position itself.
    Absolute([i32; 3]),
}

/// The fields of one record as stored. `None`: not in the record, the value stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawRecord {
    /// The first byte ([`flags`]).
    pub flags: u8,
    /// Differences of the packed up row (matrix row 1).
    pub up: Option<[i16; 3]>,
    /// Differences of the packed forward row (row 2).
    pub forward: Option<[i16; 3]>,
    pub position: Option<PositionField>,
    /// × 64 = fx32 raw.
    pub steering: Option<i8>,
    /// × 8 = fx32 raw radians.
    pub lean: Option<i8>,
    /// By [`crate::cars::WheelId`]; × 2 = raw u.
    pub compressions: Option<[u8; 4]>,
    /// Bytes the record takes, the flag byte included.
    pub len: usize,
}

struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let v = array::<N>(self.data, self.at)?;
        self.at += N;
        Some(v)
    }
    fn shorts<const N: usize>(&mut self) -> Option<[i16; N]> {
        let b = slice(self.data, self.at, 2 * N)?;
        self.at += 2 * N;
        let mut out = [0; N];
        for (v, c) in out.iter_mut().zip(b.as_chunks().0) {
            *v = i16::from_le_bytes(*c);
        }
        Some(out)
    }
    fn long(&mut self) -> Option<i32> {
        self.take::<4>().map(i32::from_le_bytes)
    }
}

impl RawRecord {
    /// The record at the start of `data`, `None` when it does not fit. Nothing else is checked.
    pub fn parse(data: &[u8]) -> Option<Self> {
        let f = u8_at(data, 0)?;
        let mut c = Cursor { data, at: 1 };
        let has = |bit: u8| f & bit != 0;
        let up = if has(flags::UP) {
            Some(c.shorts()?)
        } else {
            None
        };
        let forward = if has(flags::FORWARD) {
            Some(c.shorts()?)
        } else {
            None
        };
        let position = if has(flags::POSITION_XZ) {
            Some(PositionField::Xz(c.shorts()?))
        } else if has(flags::POSITION_XYZ) {
            Some(PositionField::Xyz(c.shorts()?))
        } else if has(flags::POSITION_ABSOLUTE) {
            Some(PositionField::Absolute([c.long()?, c.long()?, c.long()?]))
        } else {
            None
        };
        let steering = if has(flags::STEERING) {
            Some(i8::from_le_bytes(c.take()?))
        } else {
            None
        };
        let lean = if has(flags::LEAN) {
            Some(i8::from_le_bytes(c.take()?))
        } else {
            None
        };
        let compressions = if has(flags::COMPRESSIONS) {
            Some(c.take()?)
        } else {
            None
        };
        Some(Self {
            flags: f,
            up,
            forward,
            position,
            steering,
            lean,
            compressions,
            len: c.at,
        })
    }
}

/// What the reader carries from record to record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GhostState {
    /// `packedMatrix`: the differences are added here; it is never normalised. Row 0 stays (4096, 0, 0).
    pub packed: Mtx43,
    /// × 64 = fx32 raw.
    pub steering: i8,
    /// × 8 = fx32 raw radians.
    pub lean: i8,
    /// By [`crate::cars::WheelId`]; × 2 = raw u.
    pub compressions: [u8; 4],
    /// `wheelAngle` (fx32 raw radians): not recorded, 0x800 less with every record that has a position.
    pub wheel_angle: i32,
}

impl Default for GhostState {
    /// Before record 0 (`rewind`).
    fn default() -> Self {
        Self {
            packed: Mtx43::IDENTITY,
            steering: 0,
            lean: 0,
            compressions: [0; 4],
            wheel_angle: 0,
        }
    }
}

/// The matrix the game shows for packed rows and a position: rows 1 and 2 normalised one by one, row 0 their normalised
/// cross product. `None` for rows so long that the console's arithmetic wraps to a division by zero.
pub(super) fn shown_matrix(up: [i32; 3], forward: [i32; 3], position: [i32; 3]) -> Option<Mtx43> {
    let up = fx::normalize(up)?;
    let forward = fx::normalize(forward)?;
    Some(Mtx43 {
        m: [
            fx::normalize(fx::cross(up, forward))?,
            up,
            forward,
            position,
        ],
    })
}

impl GhostState {
    /// Adds a record's fields (`readFrame` up to the copy of the matrix).
    pub fn apply(&mut self, r: &RawRecord) {
        let wide = |d: [i16; 3]| d.map(i32::from);
        let m = &mut self.packed.m;
        if let Some(d) = r.up {
            m[1] = fx::add3(m[1], wide(d));
        }
        if let Some(d) = r.forward {
            m[2] = fx::add3(m[2], wide(d));
        }
        match r.position {
            Some(PositionField::Xz([x, z])) => m[3] = fx::add3(m[3], wide([x, 0, z])),
            Some(PositionField::Xyz(d)) => m[3] = fx::add3(m[3], wide(d)),
            Some(PositionField::Absolute(p)) => m[3] = p,
            None => {}
        }
        if r.position.is_some() {
            self.wheel_angle = self.wheel_angle.wrapping_sub(WHEEL_STEP);
            if self.wheel_angle < 0 {
                self.wheel_angle = self.wheel_angle.wrapping_add(fx::TWO_PI);
            }
        }
        self.steering = r.steering.unwrap_or(self.steering);
        self.lean = r.lean.unwrap_or(self.lean);
        self.compressions = r.compressions.unwrap_or(self.compressions);
    }

    /// `matrix`: the car's world matrix M, made from a copy of [`GhostState::packed`]. `None` only for rows no valid
    /// recording has (a squared length that wraps to 0).
    pub fn matrix(&self) -> Option<Mtx43> {
        let [_, up, forward, position] = self.packed.m;
        shown_matrix(up, forward, position)
    }

    /// `steering`, fx32 raw.
    pub fn steering_raw(&self) -> i32 {
        i32::from(self.steering) * 64
    }

    /// `bodyRoll`, fx32 raw radians.
    pub fn lean_raw(&self) -> i32 {
        i32::from(self.lean) * 8
    }

    /// `packedWheelCompressions`.
    pub fn compressions_word(&self) -> u32 {
        u32::from_le_bytes(self.compressions)
    }

    /// The row test: both packed rows within [`ROW_TOLERANCE`] of unit length, and perpendicular within [`MAX_ROW_DOT`].
    pub(super) fn row_fault(&self) -> Option<StopReason> {
        let limit = |d: i32| i64::from(fx::ONE + d).pow(2);
        let range = limit(-ROW_TOLERANCE)..=limit(ROW_TOLERANCE);
        // Rows change by at most 0x8000 per record and are checked after each, so this cannot overflow.
        let dot = |a: [i32; 3], b: [i32; 3]| -> i64 {
            a.iter()
                .zip(b)
                .map(|(&a, b)| i64::from(a) * i64::from(b))
                .sum()
        };
        let [_, up, forward, _] = self.packed.m;
        if ![up, forward].iter().all(|&r| range.contains(&dot(r, r))) {
            Some(StopReason::RowLength)
        } else if dot(up, forward).abs() > i64::from(MAX_ROW_DOT) << 12 {
            Some(StopReason::RowAngle)
        } else {
            None
        }
    }
}

/// What the writer reads from the car, full scale (fx32 raw).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarSample {
    pub matrix: Mtx43,
    pub steering: i32,
    /// Radians.
    pub body_roll: i32,
    /// The **drawn** compressions (u), by [`crate::cars::WheelId`].
    pub compression: [i32; 4],
}

/// A record's bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodedRecord {
    bytes: [u8; MAX_RECORD_LEN],
    len: usize,
}

impl EncodedRecord {
    fn push(&mut self, b: &[u8]) {
        for &b in b {
            // The fields add up to MAX_RECORD_LEN at most.
            if let Some(slot) = self.bytes.get_mut(self.len) {
                *slot = b;
                self.len += 1;
            }
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len.min(MAX_RECORD_LEN)]
    }
}

/// `writeFrame`: the state the writer compares with, and its rules. It does not know the end of the game's buffer: there
/// the game stops recording when 0x30 bytes or fewer are left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordWriter {
    pub packed: Mtx43,
    /// `steering`: the car's value >> 6, **not** cut to a byte.
    pub steering: i32,
    /// `bodyRoll`: the car's value >> 3, clamped to ±127.
    pub body_roll: i32,
    /// `packedWheelCompressions`.
    pub compressions: u32,
}

impl Default for RecordWriter {
    fn default() -> Self {
        Self::resuming(&GhostState::default())
    }
}

/// `VEC_Mag(d) > 15`, i.e. a sum of squares of 241 or more.
fn moved(d: [i32; 3]) -> bool {
    if d.iter().all(|c| (-0x8000..=0x8000).contains(c)) {
        // The same without a square root: VEC_Mag rounds sqrt(240.25) and up to 16.
        d.iter().map(|c| i64::from(*c).pow(2)).sum::<i64>() >= 241
    } else {
        fx::mag(d) > MIN_MOVE
    }
}

impl RecordWriter {
    /// The writer after the records that led to `state`.
    pub fn resuming(state: &GhostState) -> Self {
        Self {
            packed: state.packed,
            steering: i32::from(state.steering),
            body_roll: i32::from(state.lean),
            compressions: state.compressions_word(),
        }
    }

    /// Writes one record. `detail` is `recordDetail`: without it steering, lean and compressions are left out.
    pub fn write(&mut self, car: &CarSample, detail: bool) -> EncodedRecord {
        let mut out = EncodedRecord {
            bytes: [0; MAX_RECORD_LEN],
            len: 1,
        };
        let mut f = 0;
        for (row, flag) in [(1, flags::UP), (2, flags::FORWARD)] {
            let d = fx::sub3(car.matrix.m[row], self.packed.m[row]);
            if moved(d) {
                f |= flag;
                // The bytes hold the low 16 bits; the writer's own matrix takes the whole difference.
                for c in d {
                    out.push(&(c as i16).to_le_bytes());
                }
                self.packed.m[row] = fx::add3(self.packed.m[row], d);
            }
        }
        let d = fx::sub3(car.matrix.m[3], self.packed.m[3]);
        if moved(d) {
            // absS32 of i32::MIN stays negative and so counts as short, as in the game.
            let short = |c: i32| c.wrapping_abs() < SHORT_LIMIT;
            if short(d[0]) && d[1] == 0 && short(d[2]) {
                f |= flags::POSITION_XZ;
                for c in [d[0], d[2]] {
                    out.push(&(c as i16).to_le_bytes());
                }
            } else if d.into_iter().all(short) {
                f |= flags::POSITION_XYZ;
                for c in d {
                    out.push(&(c as i16).to_le_bytes());
                }
            } else {
                f |= flags::POSITION_ABSOLUTE;
                for c in car.matrix.m[3] {
                    out.push(&c.to_le_bytes());
                }
            }
            self.packed.m[3] = car.matrix.m[3];
        }
        if detail {
            let steering = car.steering >> 6;
            if steering != self.steering {
                f |= flags::STEERING;
                out.push(&[steering as u8]);
                self.steering = steering;
            }
            let roll = (car.body_roll >> 3).clamp(-0x7F, 0x7F);
            if roll != self.body_roll {
                f |= flags::LEAN;
                out.push(&[roll as u8]);
                self.body_roll = roll;
            }
            let mut word = 0u32;
            for (i, c) in car.compression.iter().enumerate() {
                // No lower limit: a negative value's sign bits spill into the bytes of all higher wheels.
                word |= ((c >> 1).min(0xFF) as u32) << (8 * i);
            }
            if word != self.compressions {
                f |= flags::COMPRESSIONS;
                out.push(&word.to_le_bytes());
                self.compressions = word;
            }
        }
        out.bytes[0] = f;
        out
    }
}

/// Whether the writer, coming from `before`, would have written exactly `bytes` for `after`.
pub(super) fn as_written(before: &GhostState, after: &GhostState, bytes: &[u8]) -> bool {
    let car = CarSample {
        matrix: after.packed,
        steering: after.steering_raw(),
        body_roll: after.lean_raw(),
        compression: after.compressions.map(|b| i32::from(b) * 2),
    };
    RecordWriter::resuming(before).write(&car, true).as_bytes() == bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortcut_agrees_with_vec_mag() {
        for x in 0..20 {
            for y in 0..20 {
                for z in [0, 1, -3, 15, 16] {
                    let d = [x, -y, z];
                    assert_eq!(moved(d), fx::mag(d) > MIN_MOVE, "{d:?}");
                }
            }
        }
        assert!(!moved([15, 3, 2]) && 15 * 15 + 3 * 3 + 2 * 2 == 238);
        assert!(moved([15, 4, 0]) && 15 * 15 + 4 * 4 == 241);
        // Far outside the shortcut the console's arithmetic wraps.
        assert_eq!(moved([i32::MIN; 3]), fx::mag([i32::MIN; 3]) > MIN_MOVE);
    }
}
