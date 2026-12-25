//! The blocks of a track that is being built, in the places of the editor's list.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::own::{Carried, NotGiven, OwnKey};
use crate::blocks::{BlockName, OwnBlock};
use crate::custom::{CustomError, MIN_PACKED_LEN, PackedPiece, PackedTrack};
use crate::pieces::Environment;
use crate::tracks::{KindSums, RALLY_FIRST_ID, TimeOfDay, Wears};

/// As many blocks as the game's editor takes (`editorGridIsFull`, `src/overlay2/ov002_editor_grid.cpp`).
pub const MAX_BLOCKS: usize = 126;

/// Makes what is driven on of a block that a track carries ([`Carried::make`]).
pub type MakesShapes<'a, E> = dyn Fn(&Arc<Carried>) -> Result<Arc<OwnBlock>, E> + 'a;

/// A block that a track carries, with the checksums of its shapes.
type WithSums<'a> = (KindSums, &'a Arc<Carried>);

/// One block: which, where, and how often it is turned by a quarter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Block {
    pub id: u8,
    /// Grid cell x, y (height), z.
    pub cell: [u8; 3],
    /// Quarter turns, 0..=3.
    pub turn: u8,
    /// The block of one's own that stands there in place of the game's, out of [`Layout::own`]. `None`: the game's.
    pub own: Option<OwnKey>,
}

impl Block {
    /// The game's block there.
    pub fn plain(self) -> Self {
        Self { own: None, ..self }
    }
}

/// The blocks of a track. Each keeps its place until it is taken away; a new one gets the first free place, as in the game
/// (`editorGridAddPiece`). Place 0 here is slot 1 there, whose slot 0 means "empty".
///
/// Two layouts are equal if the same blocks are in the same places.
#[derive(Debug, Clone)]
pub struct Layout {
    environment: Environment,
    /// The last one is never empty.
    places: Vec<Option<Block>>,
    /// Every one that a block names, and perhaps others ([`Layout::tidy`]).
    own: BTreeMap<OwnKey, Arc<Carried>>,
}

/// A key says all of what it is for, so whoever compares the blocks has compared those of one's own as well.
impl PartialEq for Layout {
    fn eq(&self, other: &Self) -> bool {
        (self.environment, &self.places) == (other.environment, &other.places)
    }
}

impl Eq for Layout {}

impl Layout {
    pub fn new(environment: Environment) -> Self {
        Self {
            environment,
            places: Vec::new(),
            own: BTreeMap::new(),
        }
    }

    /// The blocks of a stored track in their order, without gaps, as the editor takes them (`editorGridAddPieces`: in Rally every
    /// block 57 first). `None` for more than [`MAX_BLOCKS`].
    pub fn from_blocks(environment: Environment, blocks: &[Block]) -> Option<Self> {
        Self::with_own(environment, blocks, [])
    }

    /// The same with blocks of one's own among them. `None` as well if one of the blocks names another one than these, or one that can't stand there.
    pub fn with_own(
        environment: Environment,
        blocks: &[Block],
        own: impl IntoIterator<Item = Arc<Carried>>,
    ) -> Option<Self> {
        let mut layout = Self::new(environment);
        layout.own = own.into_iter().map(|o| (o.key(), o)).collect();
        if blocks.len() > MAX_BLOCKS || !blocks.iter().all(|b| layout.has_own_of(*b)) {
            return None;
        }
        let first = |b: &&Block| environment == Environment::Rally && b.id == RALLY_FIRST_ID;
        let (mut all, rest): (Vec<&Block>, Vec<&Block>) = blocks.iter().partition(first);
        all.extend(rest);
        layout.places = all.into_iter().copied().map(Some).collect();
        layout.tidy();
        Some(layout)
    }

    /// Whether nothing is missing for a block: it is the game's, or one of the track's own that stands for it.
    pub fn has_own_of(&self, block: Block) -> bool {
        let name = BlockName {
            environment: self.environment,
            id: block.id,
        };
        let own = |key| self.own.get(&key).is_some_and(|o| o.stands_for() == name);
        block.own.is_none_or(own)
    }

    /// The track gets a block of one's own that its blocks can name. It is there until [`Layout::tidy`].
    pub fn carry(&mut self, own: Arc<Carried>) -> OwnKey {
        let key = own.key();
        self.own.insert(key, own);
        key
    }

    /// What the track carries under this name.
    pub fn carried(&self, key: OwnKey) -> Option<&Arc<Carried>> {
        self.own.get(&key)
    }

    /// Those of one's own that stand on the track, each with how often.
    pub fn own(&self) -> Vec<(&Arc<Carried>, usize)> {
        let count = |key: &OwnKey| {
            let all = self.blocks();
            all.filter(|(_, b)| b.own.as_ref() == Some(key)).count()
        };
        let all = self.own.iter().map(|(key, o)| (o, count(key)));
        all.filter(|(_, n)| *n > 0).collect()
    }

    /// So many bytes those that stand on the track take in its file.
    pub fn own_len(&self) -> usize {
        self.own().iter().map(|(o, _)| o.len_in_file()).sum()
    }

    pub fn has_own(&self) -> bool {
        self.blocks().any(|(_, b)| b.own.is_some())
    }

    /// Lets go of those of one's own that stand nowhere any more.
    pub fn tidy(&mut self) {
        let used: Vec<OwnKey> = self.blocks().filter_map(|(_, b)| b.own).collect();
        self.own.retain(|key, _| used.contains(key));
    }

    /// Puts one of the track's own in place of a block, or the game's again. Whether it can be there.
    pub fn wear(&mut self, place: usize, own: Option<OwnKey>) -> bool {
        let new = self.get(place).map(|b| Block { own, ..b });
        let new = new.filter(|b| self.has_own_of(*b));
        if let (Some(_), Some(to)) = (new, self.places.get_mut(place)) {
            *to = new;
        }
        new.is_some()
    }

    /// The same track with each of its own changed by `f`, which leaves the game's block that it stands for.
    pub fn with_each_own(&self, f: impl Fn(&Carried) -> Carried) -> Self {
        let same = self.try_with_each_own(|o| Ok::<_, std::convert::Infallible>(f(o)));
        same.unwrap_or_else(|never| match never {})
    }

    /// The same track for others: with each of its own blocks as [`Carried::to_give`] has it.
    ///
    /// # Errors
    /// The first of them that can't be given, and why.
    pub fn to_give(&self, with_names: bool) -> Result<Self, (OwnKey, NotGiven)> {
        self.try_with_each_own(|o| o.to_give(with_names).map_err(|why| (o.key(), why)))
    }

    fn try_with_each_own<E>(&self, f: impl Fn(&Carried) -> Result<Carried, E>) -> Result<Self, E> {
        let new = self.own.iter().map(|(key, o)| Ok((*key, Arc::new(f(o)?))));
        let new: BTreeMap<OwnKey, Arc<Carried>> = new.collect::<Result<_, E>>()?;
        let places = self.places.iter().map(|b| {
            b.map(|b| Block {
                own: b.own.and_then(|k| new.get(&k)).map(|o| o.key()),
                ..b
            })
        });
        Ok(Self {
            environment: self.environment,
            places: places.collect(),
            own: new.values().map(|o| (o.key(), Arc::clone(o))).collect(),
        })
    }

    /// Which piece of [`Layout::to_track`] wears what. Two with the same shapes are one here, whatever they are called: so a name never makes another track.
    ///
    /// # Errors
    /// Those of `shapes`, which makes what is driven on ([`Carried::make`]).
    pub fn wears<E>(&self, shapes: &MakesShapes<'_, E>) -> Result<Wears, E> {
        let (sums, of) = self.shapes_of(self.blocks().map(|(_, b)| b));
        let blocks = sums.iter().map(|(_, own)| shapes(own));
        Ok(Wears::new(blocks.collect::<Result<_, E>>()?, of))
    }

    /// The different shapes of these blocks, and for each block which one it has.
    pub(crate) fn shapes_of(
        &self,
        blocks: impl Iterator<Item = Block>,
    ) -> (Vec<WithSums<'_>>, Vec<Option<usize>>) {
        let mut all: Vec<WithSums<'_>> = Vec::new();
        let of = blocks.map(|b| {
            let own = self.own.get(&b.own?)?;
            let sums = own.sums();
            let at = all.iter().position(|(s, _)| *s == sums);
            Some(at.unwrap_or_else(|| {
                all.push((sums, own));
                all.len() - 1
            }))
        });
        let of = of.collect();
        (all, of)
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

    /// Puts a block into the first free place and says which. `None` if there is none left, or the track doesn't have that block of one's own. Whether it can stand there is for
    /// [`super::Rules`] to say.
    pub fn put(&mut self, block: Block) -> Option<usize> {
        if !self.has_own_of(block) {
            return None;
        }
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

    /// The track to place and to drive on, shown by day. It has no names, no date and no goals. **With the game's blocks everywhere:** what stands there of one's own
    /// [`Layout::wears`] says.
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
            own: None,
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
