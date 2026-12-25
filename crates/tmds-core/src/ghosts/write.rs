//! Writing a ghost file as the game's recorder makes one in memory (`docs/formats/studio-ghost.md` 1).

use crate::build::Block;
use crate::custom::{CustomError, MIN_PACKED_LEN, PackedPiece, PackedTrack};
use crate::pieces::Environment;
use crate::rom::sha1;
use crate::tracks::{GHOST_VERSION, GRID_SIZE, MAX_PIECES, RALLY_FIRST_ID, TimeOfDay, Track};

/// `recordingBufferSize`: the game's recorder has this many bytes.
pub const GAME_BUFFER: usize = 0x1_E000;
/// It stops, without notice, when this many or fewer are left.
pub const GAME_BUFFER_REST: usize = 0x30;

/// What stands before the records: `CarRecording`'s times, kept by its rules. The records come from [`super::RecordWriter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingHeader {
    /// The race clock at the finish, fx32 raw seconds; 0 for a drive without one.
    pub finish_time: u32,
    laps: u32,
    checkpoint_count: u32,
    times: Vec<u32>,
}

impl RecordingHeader {
    /// `CarRecording::begin`: the race's laps and checkpoints, and no time yet.
    pub fn new(laps: u8, checkpoint_count: u8) -> Self {
        Self {
            finish_time: 0,
            laps: laps.into(),
            checkpoint_count: checkpoint_count.into(),
            times: vec![0; usize::from(laps) * usize::from(checkpoint_count)],
        }
    }

    pub fn times(&self) -> &[u32] {
        &self.times
    }

    /// `setCheckpointTime`. `lap` counts from 0 and is the lap **after** crossing: the last checkpoint number, on a track with laps
    /// the start line, means the lap before. What does not fit into the table is dropped, as in the game.
    pub fn set_checkpoint_time(&mut self, checkpoint: u32, lap: u32, time: u32) {
        let row = if checkpoint == self.checkpoint_count.wrapping_sub(1) && lap != 0 {
            lap - 1
        } else {
            lap
        };
        let i = row
            .wrapping_mul(self.checkpoint_count)
            .wrapping_add(checkpoint);
        if let Some(t) = self.times.get_mut(crate::bytes::usize_from(i)) {
            *t = time;
        }
    }

    /// The whole file: this header, then the records' bytes.
    pub fn to_file(&self, records: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(20 + 4 * self.times.len() + records.len());
        let size = u32::try_from(records.len()).unwrap_or(u32::MAX);
        for word in [
            GHOST_VERSION,
            self.finish_time,
            size,
            self.laps,
            self.checkpoint_count,
        ]
        .iter()
        .chain(&self.times)
        {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out.extend_from_slice(records);
        out
    }
}

/// All of a track that a drive on it depends on: environment, laps, and the pieces **in the order of the race**, which puts every
/// piece 57 of a Rally track first (`docs/formats/studio-ghost.md` 2.4). The editor saves a track in that order too, so opening and saving
/// one changes nothing here. A built-in track and your own one with the same layout have the same.
///
/// No name, author, date or goal is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackLayout(Vec<u8>);

impl TrackLayout {
    const HEAD: &'static [u8] = b"tmds-layout-1\0";
    /// Bytes before the pieces, and of each piece.
    const FIXED: usize = Self::HEAD.len() + 4;
    const PIECE: usize = 5;

    pub fn of(track: &Track) -> Self {
        let pieces = track.placement.pieces.iter().map(|p| Block {
            id: p.id,
            cell: p.cell,
            turn: p.rotation,
        });
        Self::of_blocks(track.placement.environment, track.table.lap_count, pieces)
    }

    /// The same of blocks in the order of a [`crate::build::Layout`], which is not placed for it.
    pub fn of_blocks(
        environment: Environment,
        laps: u8,
        blocks: impl IntoIterator<Item = Block>,
    ) -> Self {
        let mut bytes = Self::HEAD.to_vec();
        let is_first = |b: &Block| environment == Environment::Rally && b.id == RALLY_FIRST_ID;
        let (mut pieces, rest): (Vec<Block>, Vec<Block>) = blocks.into_iter().partition(is_first);
        pieces.extend(rest);
        bytes.push(environment.index() as u8);
        bytes.push(laps);
        // `place` takes at most MAX_PIECES.
        bytes.extend_from_slice(&(pieces.len() as u16).to_le_bytes());
        for p in pieces {
            let [x, y, z] = p.cell;
            bytes.extend_from_slice(&[p.id, x, y, z, p.turn]);
        }
        Self(bytes)
    }

    /// The same of a track out of a save or a file, which is not placed for it. `None` without a known environment.
    pub fn of_packed(track: &PackedTrack) -> Option<Self> {
        let environment = track.header.environment?;
        let mut bytes = Self::HEAD.to_vec();
        bytes.extend_from_slice(&[environment.index() as u8, track.header.lap_count]);
        bytes.extend_from_slice(&(track.pieces.len() as u16).to_le_bytes());
        // The order of the race.
        let is_first =
            |p: &&PackedPiece| environment == Environment::Rally && p.id == RALLY_FIRST_ID;
        let first = track.pieces.iter().filter(is_first);
        for p in first.chain(track.pieces.iter().filter(|p| !is_first(p))) {
            let [x, y, z] = p.cell;
            bytes.extend_from_slice(&[p.id, x, y, z, p.rotation]);
        }
        Some(Self(bytes))
    }

    /// Bytes from a file. `None` when they are not just what [`TrackLayout::of`] writes for some track. Whether the pieces exist only the
    /// game's catalog can tell.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let rest = bytes.strip_prefix(Self::HEAD)?;
        let (&[environment, _laps, low, high], pieces) = rest.split_first_chunk::<4>()?;
        let count = usize::from(u16::from_le_bytes([low, high]));
        let environment = *Environment::ALL.get(usize::from(environment))?;
        if !(1..=MAX_PIECES).contains(&count) || pieces.len() != Self::PIECE * count {
            return None;
        }
        let pieces = pieces.as_chunks::<5>().0;
        let good = |p: &[u8; 5]| p[0] != 0 && p[1..4].iter().all(|&c| c < GRID_SIZE) && p[4] < 4;
        // Rally: no 57 behind another piece.
        let first = |p: &[u8; 5]| environment == Environment::Rally && p[0] == RALLY_FIRST_ID;
        let in_order = pieces.windows(2).all(|w| first(&w[0]) || !first(&w[1]));
        (pieces.iter().all(good) && in_order).then(|| Self(bytes.to_vec()))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// SHA-1 of the bytes: which track it is.
    pub fn fingerprint(&self) -> [u8; 20] {
        sha1(&self.0)
    }

    pub fn piece_count(&self) -> usize {
        (self.0.len() - Self::FIXED) / Self::PIECE
    }

    /// The track to place and to drive on ([`crate::custom::CustomTrack::load`]). What a layout does not hold is empty: names, date, goals.
    /// It is shown by day.
    pub fn to_track(&self, is_platform: bool) -> Result<PackedTrack, CustomError> {
        let mut track = PackedTrack::decode(&[0; MIN_PACKED_LEN])?;
        let h = &mut track.header;
        h.environment = Environment::ALL
            .get(usize::from(self.0[Self::HEAD.len()]))
            .copied();
        h.lap_count = self.0[Self::HEAD.len() + 1];
        h.is_platform = is_platform;
        h.time_of_day = Some(TimeOfDay::Day);
        h.piece_count = self.piece_count() as u8;
        track.pieces = self.0[Self::FIXED..]
            .as_chunks::<5>()
            .0
            .iter()
            .map(|&[id, x, y, z, rotation]| PackedPiece {
                id,
                rotation,
                cell: [x, y, z],
            })
            .collect();
        Ok(track)
    }
}

/// [`TrackLayout::fingerprint`] of a track.
pub fn track_layout(track: &Track) -> [u8; 20] {
    TrackLayout::of(track).fingerprint()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ghosts::{Ghost, StreamEnd};

    #[test]
    fn times_go_where_the_reader_looks() {
        let mut h = RecordingHeader::new(3, 2);
        h.finish_time = 900;
        h.set_checkpoint_time(0, 0, 100);
        // The line at the end of a lap: the lap has already moved on.
        h.set_checkpoint_time(1, 1, 200);
        h.set_checkpoint_time(0, 1, 300);
        h.set_checkpoint_time(1, 2, 400);
        h.set_checkpoint_time(0, 2, 500);
        h.set_checkpoint_time(0xFF, 0, 1);
        h.set_checkpoint_time(1, 9, 1);
        assert_eq!(h.times(), [100, 200, 300, 400, 500, 0]);
        let g = Ghost::decode(&h.to_file(&[0, 0])).unwrap();
        assert_eq!(g.checkpoint_time(1, 2), 400);
        assert_eq!((g.records().len(), g.end()), (2, &StreamEnd::Declared));
        assert!(g.is_multilap() && g.lap_times() == [200, 200, 500]);
        assert_eq!(RecordingHeader::new(0, 5).to_file(&[]).len(), 20);
    }

    #[test]
    fn a_layout_from_a_file_is_checked() {
        let make = |environment: u8, pieces: &[[u8; 5]]| {
            let mut b = b"tmds-layout-1\0".to_vec();
            b.extend_from_slice(&[environment, 3, pieces.len() as u8, 0]);
            b.extend(pieces.iter().flatten());
            b
        };
        let good = make(2, &[[57, 1, 2, 3, 0], [57, 0, 0, 19, 3], [4, 5, 0, 5, 1]]);
        let layout = TrackLayout::parse(&good).unwrap();
        assert_eq!((layout.bytes(), layout.piece_count()), (&good[..], 3));
        let track = layout.to_track(true).unwrap();
        let h = &track.header;
        assert_eq!((h.lap_count, h.is_platform), (3, true));
        assert_eq!(h.environment, Some(Environment::Rally));
        assert_eq!((track.pieces[2].id, track.pieces[2].cell), (4, [5, 0, 5]));
        assert!(track.problems().is_empty() && track.header.track_name.text().is_empty());
        // In the other environments 57 is a piece like any other.
        assert!(TrackLayout::parse(&make(0, &[[4, 1, 1, 1, 0], [57, 1, 1, 1, 0]])).is_some());
        for bad in [
            make(2, &[[4, 1, 1, 1, 0], [57, 1, 1, 1, 0]]),
            make(3, &[[4, 1, 1, 1, 0]]),
            make(0, &[]),
            make(0, &[[0, 1, 1, 1, 0]]),
            make(0, &[[4, 20, 1, 1, 0]]),
            make(0, &[[4, 1, 1, 1, 4]]),
            make(0, &[[4, 1, 1, 1, 0]; 128]),
            good[..good.len() - 1].to_vec(),
            b"tmds-layout-2".to_vec(),
        ] {
            assert_eq!(TrackLayout::parse(&bad), None, "{bad:?}");
        }
    }
}
