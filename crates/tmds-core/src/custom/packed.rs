//! The packed track (`docs/formats/custom-tracks.md` §1): a bit stream of a header and the pieces.

use super::CustomError;
use super::header::{Note, TrackHeader};
use crate::pieces::Environment;
use crate::tracks::{GRID_SIZE, MAX_PIECES, PieceRow, RowType, TimeOfDay, TrackTable};

/// Bits of the header.
pub const HEADER_BITS: usize = 409;
/// Bits of a piece.
pub const PIECE_BITS: usize = 28;
/// Bytes of a packed track without pieces.
pub const MIN_PACKED_LEN: usize = packed_len(0);
/// Bytes of a packed track with 127 pieces.
pub const MAX_PACKED_LEN: usize = packed_len(127);

/// The size in bytes of a packed track with this many pieces (§1.3). Every count gives another one.
pub const fn packed_len(pieces: u8) -> usize {
    (HEADER_BITS + PIECE_BITS * pieces as usize).div_ceil(8)
}

/// The stream, lowest bit first (`TrackLoader::readBits`). Bits past the end read as 0; the callers check the size first.
pub(super) struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Bits<'a> {
    pub(super) fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    /// A field of at most 8 bits.
    pub(super) fn small(&mut self, count: u32) -> u8 {
        let mut value = 0u8;
        for i in 0..count.min(8) {
            let byte = self.data.get(self.at / 8).copied().unwrap_or(0);
            value |= (byte >> (self.at % 8) & 1) << i;
            self.at += 1;
        }
        value
    }

    pub(super) fn byte(&mut self) -> u8 {
        self.small(8)
    }

    /// `trackLoaderReadU32`: four bytes, the highest first.
    pub(super) fn time(&mut self) -> i32 {
        i32::from_be_bytes(std::array::from_fn(|_| self.byte()))
    }
}

/// A piece as stored: nothing is checked but the width of its fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackedPiece {
    pub id: u8,
    /// Quarter turns, 0..3.
    pub rotation: u8,
    /// Grid cell x, y, z, each 0..63 as stored. Valid are 0..19.
    pub cell: [u8; 3],
}

/// Why a track cannot be drawn (§1.4). `Display` says it in plain words. Pieces are counted from 0, as in the errors of
/// [`crate::tracks::place`], which finds what is wrong with a piece by the ROM's catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("its environment has the value 3, which is none of Stadium, Desert and Rally")]
    Environment,
    /// Not a problem once the viewer has picked a time of day ([`super::CustomTrack::load`]).
    #[error(
        "its time of day has the value 3, which is none of rise (sunrise), day and set (sunset)"
    )]
    TimeOfDay,
    #[error("piece {piece} has the id 0, which is no block")]
    PieceId { piece: usize },
    #[error(
        "piece {piece} (id {id}) is at cell ({}, {}, {}), outside the 20 × 20 × 20 grid",
        cell[0], cell[1], cell[2]
    )]
    PieceCell { piece: usize, id: u8, cell: [u8; 3] },
}

/// A decoded track, exactly as stored but for the names' ends (§4). The fields may be changed: whatever uses them checks
/// them again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackedTrack {
    pub header: TrackHeader,
    /// In stored order, which decides checkpoint numbers and the first start piece.
    pub pieces: Vec<PackedPiece>,
    /// Whether the 3 or 7 bits behind the last piece are not all 0.
    pub unused_bits_set: bool,
}

impl PackedTrack {
    /// Decodes a packed track of exactly these bytes.
    ///
    /// A track with bad values decodes too, so that a list can show its header: [`PackedTrack::problems`] says what is
    /// wrong with it.
    ///
    /// # Errors
    /// [`CustomError::TooShort`] and [`CustomError::Size`] when the size is not the one its piece count needs (§1.3),
    /// the format's only check of its own.
    pub fn decode(bytes: &[u8]) -> Result<Self, CustomError> {
        if bytes.len() < MIN_PACKED_LEN {
            return Err(CustomError::TooShort { len: bytes.len() });
        }
        let mut bits = Bits::new(bytes);
        let header = TrackHeader::read(&mut bits);
        let needed = packed_len(header.piece_count);
        if bytes.len() != needed {
            return Err(CustomError::Size {
                len: bytes.len(),
                pieces: header.piece_count,
                needed,
            });
        }
        let pieces = (0..header.piece_count)
            .map(|_| PackedPiece {
                id: bits.byte(),
                rotation: bits.small(2),
                cell: std::array::from_fn(|_| bits.small(6)),
            })
            .collect();
        // 3 or 7 bits are left, whatever the count.
        let unused_bits_set = bits.byte() != 0;
        Ok(Self {
            header,
            pieces,
            unused_bits_set,
        })
    }

    /// What keeps the track from being drawn, as far as it can be told without the ROM: empty for a good one.
    pub fn problems(&self) -> Vec<Problem> {
        let mut out = Vec::new();
        if self.header.environment.is_none() {
            out.push(Problem::Environment);
        }
        if self.header.time_of_day.is_none() {
            out.push(Problem::TimeOfDay);
        }
        for (piece, p) in self.pieces.iter().enumerate() {
            if p.id == 0 {
                out.push(Problem::PieceId { piece });
            }
            if p.cell.iter().any(|&c| c >= GRID_SIZE) {
                out.push(Problem::PieceCell {
                    piece,
                    id: p.id,
                    cell: p.cell,
                });
            }
        }
        out
    }

    /// Oddities that need no ROM to see (§1.4). [`super::CustomTrack::notes`] has these and more.
    pub fn notes(&self) -> Vec<Note> {
        let mut out = Vec::new();
        self.header.notes(&mut out);
        if self.unused_bits_set {
            out.push(Note::UnusedBits);
        }
        out
    }

    /// The table [`crate::tracks::place`] takes (§2.5). It holds no name. `time_of_day` replaces the track's own;
    /// `path` names the track in errors.
    ///
    /// # Errors
    /// [`CustomError::Refused`] with every one of [`PackedTrack::problems`] that `time_of_day` does not solve.
    pub fn table(
        &self,
        path: &str,
        time_of_day: Option<TimeOfDay>,
    ) -> Result<TrackTable, CustomError> {
        let mut problems = self.problems();
        if time_of_day.is_some() {
            problems.retain(|p| *p != Problem::TimeOfDay);
        }
        let h = &self.header;
        let (Some(environment), Some(time_of_day), []) = (
            h.environment,
            time_of_day.or(h.time_of_day),
            problems.as_slice(),
        ) else {
            return Err(CustomError::Refused {
                path: path.to_owned(),
                problems,
            });
        };
        // One more than `place` takes, so that it refuses a longer list, which only a hand-made track can have.
        let pieces = self.pieces.iter().take(MAX_PIECES + 1);
        let pieces: Vec<PieceRow> = pieces
            .enumerate()
            .map(|(row, p)| piece_row(row, p, environment))
            .collect();
        Ok(TrackTable {
            rows: vec![RowType::TrackPiece; pieces.len()],
            environment,
            has_environment_row: true,
            time_of_day,
            has_time_of_day_row: true,
            author_time: Some(h.times.author),
            // Never the stored name: a table's `Debug` prints this field.
            author_name: None,
            lap_count: h.lap_count,
            has_lap_count_row: true,
            pieces,
        })
    }
}

fn piece_row(row: usize, p: &PackedPiece, environment: Environment) -> PieceRow {
    let [x, y, z] = p.cell;
    PieceRow {
        row,
        id: p.id,
        rotation: p.rotation,
        raw: [p.id, p.rotation, x, y, z].map(|v| i32::from(v) << 12),
        cell: p.cell,
        environment_at_row: environment,
    }
}
