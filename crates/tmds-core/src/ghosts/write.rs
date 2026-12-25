//! Writing a ghost file as the game's recorder makes one in memory (`docs/formats/studio-ghost.md` 1).

use std::sync::Arc;

use crate::blocks::OwnBlock;
use crate::build::{Block, Layout};
use crate::custom::{CustomError, MIN_PACKED_LEN, PackedPiece, PackedTrack};
use crate::pieces::{Catalog, Environment};
use crate::rom::sha1;
use crate::tracks::{
    GHOST_VERSION, GRID_SIZE, Kind, KindSums, MAX_PIECES, RALLY_FIRST_ID, TimeOfDay, Track, Wears,
    Worn, kinds_by_sums,
};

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
/// piece 57 of a Rally track first (`docs/formats/studio-ghost.md` 2.5). The editor saves a track in that order too, so opening and saving
/// one changes nothing here. A built-in track and your own one with the same layout have the same.
///
/// If a car drives on blocks of one's own there, it is of the second form, which has the checksums of their shapes as well. Without them every layout is of the
/// first, byte for byte as before there were such blocks.
///
/// No name, author, date or goal is in it, and nothing of how a block looks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackLayout(Vec<u8>);

impl TrackLayout {
    const HEAD: &'static [u8] = b"tmds-layout-1\0";
    /// With own kinds. As long as the first one.
    const HEAD_2: &'static [u8] = b"tmds-layout-2\0";
    /// Bytes before the pieces, and of each piece.
    const FIXED: usize = Self::HEAD.len() + 4;
    const PIECE: usize = 5;

    pub fn of(track: &Track) -> Self {
        let pieces = track.placement.pieces.iter().map(|p| Block {
            id: p.id,
            cell: p.cell,
            turn: p.rotation,
            own: None,
        });
        let mut layout =
            Self::of_blocks(track.placement.environment, track.table.lap_count, pieces);
        let own = track.placement.own.kinds().iter().map(Kind::sums);
        // A placed track has its pieces in the order of the race already.
        layout.add_own(own, track.placement.pieces.iter().map(|p| p.kind));
        layout
    }

    /// The second form, if there are any own kinds. `of`: the kind of each piece, in the order of the race.
    fn add_own(
        &mut self,
        kinds: impl ExactSizeIterator<Item = KindSums>,
        of: impl Iterator<Item = u8>,
    ) {
        if kinds.len() == 0 {
            return;
        }
        let bytes = &mut self.0;
        bytes[..Self::HEAD_2.len()].copy_from_slice(Self::HEAD_2);
        // At most one for each piece.
        bytes.push(kinds.len() as u8);
        for kind in kinds {
            bytes.extend_from_slice(&kind.to_bytes());
        }
        bytes.extend(of);
    }

    /// The same of a track that is being built, which is not placed for it. Its own blocks need not be made: their checksums say what is driven on.
    pub fn of_layout(layout: &Layout, laps: u8, catalog: &Catalog) -> Self {
        let environment = layout.environment();
        let is_first = |b: &Block| environment == Environment::Rally && b.id == RALLY_FIRST_ID;
        let (mut blocks, rest): (Vec<Block>, Vec<Block>) =
            layout.blocks().map(|(_, b)| b).partition(is_first);
        blocks.extend(rest);
        let mut out = Self::of_blocks(environment, laps, blocks.iter().copied());
        if !layout.has_own() {
            return out;
        }
        let (shapes, of) = layout.shapes_of(blocks.iter().copied());
        let sums: Vec<KindSums> = shapes.into_iter().map(|(s, _)| s).collect();
        // As `place` has it.
        let is_raised = |b: &Block| {
            let piece = catalog.env(environment).pieces.get(&b.id);
            b.cell[1] > 0 && piece.is_some_and(|p| p.name2.is_some() && !p.has_one_shape())
        };
        let pieces = blocks.iter().zip(of);
        let pieces = pieces.map(|(b, block)| Worn {
            block,
            raised: is_raised(b),
        });
        let (kinds, of) = kinds_by_sums(&sums, &pieces.collect::<Vec<_>>());
        out.add_own(kinds.into_iter(), of.into_iter());
        out
    }

    /// The same of blocks in the order of a [`crate::build::Layout`], which is not placed for it, all as the game's ([`TrackLayout::of_layout`]).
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

    /// The same of a track out of a save or a file, which is not placed for it. `None` without a known environment. Such a track has blocks of the game only.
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
    /// game's catalog can tell, and which own shapes are driven on only placing it: [`crate::custom::CustomTrack::load_layout`].
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let is_second = bytes.starts_with(Self::HEAD_2);
        let head = if is_second { Self::HEAD_2 } else { Self::HEAD };
        let rest = bytes.strip_prefix(head)?;
        let (&[environment, _laps, low, high], rest) = rest.split_first_chunk::<4>()?;
        let count = usize::from(u16::from_le_bytes([low, high]));
        let environment = *Environment::ALL.get(usize::from(environment))?;
        if !(1..=MAX_PIECES).contains(&count) {
            return None;
        }
        let (pieces, own) = rest.split_at_checked(Self::PIECE * count)?;
        let pieces = pieces.as_chunks::<5>().0;
        let good = |p: &[u8; 5]| p[0] != 0 && p[1..4].iter().all(|&c| c < GRID_SIZE) && p[4] < 4;
        // Rally: no 57 behind another piece.
        let first = |p: &[u8; 5]| environment == Environment::Rally && p[0] == RALLY_FIRST_ID;
        let in_order = pieces.windows(2).all(|w| first(&w[0]) || !first(&w[1]));
        let own_is_good = if is_second {
            Self::own_is_good(pieces, own)
        } else {
            own.is_empty()
        };
        (pieces.iter().all(good) && in_order && own_is_good).then(|| Self(bytes.to_vec()))
    }

    /// The own kinds behind the pieces: their number, one entry for each, and the kind of each piece.
    fn own_is_good(pieces: &[[u8; 5]], own: &[u8]) -> bool {
        let Some((&count, rest)) = own.split_first() else {
            return false;
        };
        let count = usize::from(count);
        if count == 0 || rest.len() != KindSums::LEN * count + pieces.len() {
            return false;
        }
        let (entries, of) = rest.split_at(KindSums::LEN * count);
        let Some(entries) = KindSums::read_all(entries) else {
            return false;
        };
        // Numbered by their first use, so each one is used, and only by pieces with its number.
        let mut met = 0;
        let is_next = |(piece, &kind): (&[u8; 5], &u8)| {
            let Some(i) = usize::from(kind).checked_sub(1) else {
                return true;
            };
            let is_new = i == met;
            met += usize::from(is_new);
            let entry = entries.get(i).filter(|_| i < met);
            entry.is_some_and(|e| e.stands_for == piece[0])
        };
        pieces.iter().zip(of).all(is_next) && met == count
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// SHA-1 of the bytes: which track it is.
    pub fn fingerprint(&self) -> [u8; 20] {
        sha1(&self.0)
    }

    pub fn piece_count(&self) -> usize {
        // Two bytes, and the pieces are there: that is checked before there is one.
        let at = Self::HEAD.len() + 2;
        usize::from(u16::from_le_bytes([self.0[at], self.0[at + 1]]))
    }

    fn pieces(&self) -> &[[u8; 5]] {
        let end = Self::FIXED + Self::PIECE * self.piece_count();
        self.0[Self::FIXED..end].as_chunks::<5>().0
    }

    fn has_own_kinds(&self) -> bool {
        self.0.starts_with(Self::HEAD_2)
    }

    /// The own kinds, the first one being number 1. Empty for a track of the game's blocks.
    pub fn own_kinds(&self) -> Vec<KindSums> {
        if !self.has_own_kinds() {
            return Vec::new();
        }
        let at = Self::FIXED + Self::PIECE * self.piece_count();
        let end = self.0.len() - self.piece_count();
        KindSums::read_all(&self.0[at + 1..end]).unwrap_or_default()
    }

    /// The kind of each piece, 0 for the game's block.
    fn kinds_of_pieces(&self) -> &[u8] {
        if !self.has_own_kinds() {
            return &[];
        }
        &self.0[self.0.len() - self.piece_count()..]
    }

    /// The same track with the game's blocks. **Whether a layout is one of the game's own is asked of this one:** a track of the game with a block of one's own on it
    /// is still the game's to give away.
    pub fn plain(&self) -> Self {
        let end = Self::FIXED + Self::PIECE * self.piece_count();
        Self([Self::HEAD, &self.0[Self::HEAD.len()..end]].concat())
    }

    /// The track to place and to drive on ([`crate::custom::CustomTrack::load`]). What a layout does not hold is empty: names, date, goals.
    /// It is shown by day.
    ///
    /// # Errors
    /// [`CustomError::OwnBlocks`] if it has own kinds: a packed track cannot hold them. [`crate::custom::CustomTrack::load_layout`] takes both.
    pub fn to_track(&self, is_platform: bool) -> Result<PackedTrack, CustomError> {
        if self.has_own_kinds() {
            return Err(CustomError::OwnBlocks);
        }
        self.pieces_as_track(is_platform)
    }

    /// Its pieces with the numbers of the game's blocks, and which of them wears what. `find`: a block with the shapes of a kind, or an error for the person.
    pub(crate) fn to_track_with(
        &self,
        is_platform: bool,
        find: &mut dyn FnMut(&KindSums) -> Result<Arc<OwnBlock>, CustomError>,
    ) -> Result<(PackedTrack, Wears), CustomError> {
        let blocks = self.own_kinds();
        let blocks = blocks.iter().map(find).collect::<Result<Vec<_>, _>>()?;
        let of = self.kinds_of_pieces().iter();
        let of = of.map(|k| usize::from(*k).checked_sub(1)).collect();
        Ok((self.pieces_as_track(is_platform)?, Wears::new(blocks, of)))
    }

    fn pieces_as_track(&self, is_platform: bool) -> Result<PackedTrack, CustomError> {
        let mut track = PackedTrack::decode(&[0; MIN_PACKED_LEN])?;
        let h = &mut track.header;
        h.environment = self.environment();
        h.lap_count = self.0[Self::HEAD.len() + 1];
        h.is_platform = is_platform;
        h.time_of_day = Some(TimeOfDay::Day);
        h.piece_count = self.piece_count() as u8;
        let pieces = self.pieces().iter();
        track.pieces = pieces
            .map(|&[id, x, y, z, rotation]| PackedPiece {
                id,
                rotation,
                cell: [x, y, z],
            })
            .collect();
        Ok(track)
    }

    pub fn environment(&self) -> Option<Environment> {
        let i = usize::from(self.0[Self::HEAD.len()]);
        Environment::ALL.get(i).copied()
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
        assert_eq!(
            (layout.plain(), layout.own_kinds()),
            (layout.clone(), vec![])
        );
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

    /// The second form: byte for byte as in `docs/formats/studio-ghost.md` 2.5, and one way to write it.
    #[test]
    fn a_layout_with_own_kinds_from_a_file_is_checked() {
        let entry =
            |id: u8, ground: u8, raised: u8| [&[id][..], &[ground; 20], &[raised; 20]].concat();
        let pieces: &[[u8; 5]] = &[
            [2, 1, 0, 3, 0],
            [7, 5, 0, 5, 1],
            [2, 1, 1, 4, 2],
            [2, 9, 0, 9, 3],
        ];
        let make = |entries: &[Vec<u8>], of: &[u8]| {
            let mut b = b"tmds-layout-2\0".to_vec();
            b.extend_from_slice(&[0, 3, pieces.len() as u8, 0]);
            b.extend(pieces.iter().flatten());
            b.push(entries.len() as u8);
            b.extend(entries.iter().flatten());
            b.extend(of);
            b
        };
        let two = [entry(2, 0xAA, 0), entry(7, 0, 0xBB)];
        let good = make(&two, &[1, 2, 0, 1]);
        let layout = TrackLayout::parse(&good).unwrap();
        assert_eq!((layout.bytes(), layout.piece_count()), (&good[..], 4));
        let kinds = layout.own_kinds();
        assert_eq!((kinds[0].stands_for, kinds[0].ground), (2, [0xAA; 20]));
        assert_eq!((kinds[1].stands_for, kinds[1].raised), (7, [0xBB; 20]));
        // The first form of it has just the same bytes up to the pieces.
        let plain = layout.plain();
        assert_eq!(plain.bytes()[14..], good[14..18 + 20]);
        assert_eq!(TrackLayout::parse(plain.bytes()), Some(plain.clone()));
        assert_ne!(plain.fingerprint(), layout.fingerprint());
        // No packed track can hold it, and it must not become the game's track in silence.
        assert_eq!(layout.to_track(false).unwrap_err(), CustomError::OwnBlocks);
        assert_eq!(plain.to_track(false).unwrap().pieces.len(), 4);

        let mut longer = good.clone();
        longer.push(0);
        let mut first_head = good.clone();
        first_head[12] = b'1';
        let mut second_head = plain.bytes().to_vec();
        second_head[12] = b'2';
        for (what, bad) in [
            ("no own kind", make(&[], &[0; 4])),
            ("one that no piece has", make(&two, &[1, 0, 0, 1])),
            (
                "numbered otherwise",
                make(&[two[1].clone(), two[0].clone()], &[2, 1, 0, 2]),
            ),
            ("a number that is not there", make(&two, &[1, 2, 0, 3])),
            ("a piece of another block", make(&two, &[1, 1, 2, 1])),
            (
                "twice the same",
                make(&[two[0].clone(), two[0].clone()], &[1, 0, 2, 1]),
            ),
            ("two zeros", make(&[entry(2, 0, 0)], &[1, 0, 0, 0])),
            ("longer", longer),
            ("shorter", good[..good.len() - 1].to_vec()),
            ("the first head", first_head),
            ("the second head and nothing behind", second_head),
        ] {
            assert_eq!(TrackLayout::parse(&bad), None, "{what}");
        }
    }
}
