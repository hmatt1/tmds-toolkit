//! The blocks of a track that is being built, in the places of the editor's list.

use crate::custom::{CustomError, MIN_PACKED_LEN, PackedPiece, PackedTrack};
use crate::pieces::Environment;
use crate::tracks::{RALLY_FIRST_ID, TimeOfDay};

/// As many blocks as the game's editor takes (`editorGridIsFull`, `src/overlay2/ov002_editor_grid.cpp`).
pub const MAX_BLOCKS: usize = 126;

/// One block: which, where, and how often it is turned by a quarter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Block {
    pub id: u8,
    /// Grid cell x, y (height), z.
    pub cell: [u8; 3],
    /// Quarter turns, 0..=3.
    pub turn: u8,
}

/// The blocks of a track. Each keeps its place until it is taken away; a new one gets the first free place, as in the game
/// (`editorGridAddPiece`). Place 0 here is slot 1 there, whose slot 0 means "empty".
///
/// Two layouts are equal if the same blocks are in the same places.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    environment: Environment,
    /// The last one is never empty.
    places: Vec<Option<Block>>,
}

impl Layout {
    pub fn new(environment: Environment) -> Self {
        Self {
            environment,
            places: Vec::new(),
        }
    }

    /// The blocks of a stored track in their order, without gaps, as the editor takes them (`editorGridAddPieces`: in Rally every
    /// block 57 first). `None` for more than [`MAX_BLOCKS`].
    pub fn from_blocks(environment: Environment, blocks: &[Block]) -> Option<Self> {
        if blocks.len() > MAX_BLOCKS {
            return None;
        }
        let first = |b: &&Block| environment == Environment::Rally && b.id == RALLY_FIRST_ID;
        let (mut all, rest): (Vec<&Block>, Vec<&Block>) = blocks.iter().partition(first);
        all.extend(rest);
        Some(Self {
            environment,
            places: all.into_iter().copied().map(Some).collect(),
        })
    }

    pub fn environment(&self) -> Environment {
        self.environment
    }

    pub fn get(&self, place: usize) -> Option<Block> {
        self.places.get(place).copied().flatten()
    }

    /// The blocks with their places, in order.
    pub fn blocks(&self) -> impl Iterator<Item = (usize, Block)> + '_ {
        let all = self.places.iter().enumerate();
        all.filter_map(|(place, b)| Some((place, (*b)?)))
    }

    pub fn len(&self) -> usize {
        self.places.iter().flatten().count()
    }

    /// Whether the other one has the same blocks in the same order, wherever there are gaps: a file has none.
    pub fn has_same_blocks(&self, other: &Self) -> bool {
        let of = |l: &Self| -> Vec<Block> { l.blocks().map(|(_, b)| b).collect() };
        self.environment == other.environment && of(self) == of(other)
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// Puts a block into the first free place and says which. `None` if there is none left. Whether it can stand there is for
    /// [`super::Rules`] to say.
    pub fn put(&mut self, block: Block) -> Option<usize> {
        let place = self.places.iter().position(Option::is_none);
        let place = place.unwrap_or(self.places.len());
        if place >= MAX_BLOCKS {
            return None;
        }
        if place == self.places.len() {
            self.places.push(None);
        }
        self.places[place] = Some(block);
        Some(place)
    }

    /// Takes a block away. Its place is free from then on, and the others keep theirs.
    pub fn take(&mut self, place: usize) -> Option<Block> {
        let block = self.places.get_mut(place)?.take();
        while self.places.last().is_some_and(Option::is_none) {
            self.places.pop();
        }
        block
    }

    /// The track to place and to drive on, shown by day. It has no names, no date and no goals.
    ///
    /// # Errors
    /// None that a layout could cause.
    pub fn to_track(&self, laps: u8, is_platform: bool) -> Result<PackedTrack, CustomError> {
        let mut track = PackedTrack::decode(&[0; MIN_PACKED_LEN])?;
        track.pieces = self
            .blocks()
            .map(|(_, b)| PackedPiece {
                id: b.id,
                rotation: b.turn,
                cell: b.cell,
            })
            .collect();
        let h = &mut track.header;
        h.environment = Some(self.environment);
        h.time_of_day = Some(TimeOfDay::Day);
        h.lap_count = laps;
        h.is_platform = is_platform;
        h.piece_count = track.pieces.len() as u8;
        Ok(track)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(id: u8) -> Block {
        Block {
            id,
            cell: [id % 20, 0, 0],
            turn: 0,
        }
    }

    fn ids(l: &Layout) -> Vec<(usize, u8)> {
        l.blocks().map(|(place, b)| (place, b.id)).collect()
    }

    #[test]
    fn a_new_block_takes_the_first_free_place() {
        let mut l = Layout::new(Environment::Stadium);
        for id in 1..=4 {
            assert_eq!(l.put(block(id)), Some(usize::from(id) - 1));
        }
        assert_eq!(l.take(1), Some(block(2)));
        assert_eq!(l.take(1), None, "it is gone");
        assert_eq!(ids(&l), [(0, 1), (2, 3), (3, 4)], "the others stay");
        assert_eq!(l.put(block(9)), Some(1));
        assert_eq!(ids(&l), [(0, 1), (1, 9), (2, 3), (3, 4)]);
        assert_eq!(l.take(200), None);
    }

    #[test]
    fn what_is_taken_from_the_end_leaves_nothing() {
        let mut l = Layout::new(Environment::Desert);
        let empty = l.clone();
        for id in 1..=3 {
            l.put(block(id));
        }
        l.take(1);
        l.take(2);
        assert_eq!(
            l,
            Layout::from_blocks(Environment::Desert, &[block(1)]).unwrap()
        );
        l.take(0);
        assert_eq!((l.len(), l.is_empty()), (0, true));
        assert_eq!(l, empty);
    }

    #[test]
    fn it_holds_as_many_as_the_editor() {
        let all = vec![block(1); MAX_BLOCKS + 1];
        assert!(Layout::from_blocks(Environment::Stadium, &all).is_none());
        let mut l = Layout::from_blocks(Environment::Stadium, &all[1..]).unwrap();
        assert_eq!(l.len(), 126);
        assert_eq!(l.put(block(2)), None);
        l.take(60);
        assert_eq!(l.put(block(2)), Some(60));
    }

    #[test]
    fn rally_has_every_57_first() {
        let all = [3, 57, 4, 57, 5].map(block);
        let order = |env| -> Vec<u8> {
            let l = Layout::from_blocks(env, &all).unwrap();
            l.blocks().map(|(_, b)| b.id).collect()
        };
        assert_eq!(order(Environment::Rally), [57, 57, 3, 4, 5]);
        assert_eq!(order(Environment::Stadium), [3, 57, 4, 57, 5]);
    }

    #[test]
    fn a_track_has_the_blocks_without_the_gaps() {
        let mut l = Layout::new(Environment::Rally);
        for id in 1..=3 {
            l.put(block(id));
        }
        l.take(0);
        let t = l.to_track(3, true).unwrap();
        assert_eq!(t.pieces.iter().map(|p| p.id).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(t.header.piece_count, 2);
        assert_eq!(t.header.environment, Some(Environment::Rally));
        assert_eq!((t.header.lap_count, t.header.is_platform), (3, true));
        assert_eq!(t.problems(), []);
    }
}
