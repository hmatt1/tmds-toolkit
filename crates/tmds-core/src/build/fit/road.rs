//! How far a road goes, for tracks from elsewhere (`docs/studio/tmnf-import.md`): the blocks may stand anywhere, also outside the building area, and there may be more of
//! them than the game takes.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use super::{Border, DIRECTIONS, Fits, ROW, Shape, meets};

/// So many blocks are followed at most.
pub const MOST_FOLLOWED: usize = 4000;
/// So many of those that stand above each other in one square are compared with an end. More are never beside each other on a track that can be driven on.
const IN_ONE_PLACE: usize = 64;
/// A jump: so many squares ahead the road may go on, and so many rows higher at most. With that the finish is found on 25 of the 31
/// Stadium tracks of the DS (`nations_rom_tests.rs`).
const FARTHEST: i32 = 8;
const HIGHER: i32 = 3;
/// So many times at most a better way is looked for once all kinds are settled.
const MOST_TRIALS: usize = 50;
/// By so many ends more, each counted from both sides, the tracks have to speak for one way before it is called certain.
const CLEARLY: u32 = 4;

/// A block somewhere. As in the game it reaches from its cell towards lower x and higher z; row 0 is the ground.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Standing {
    pub id: u8,
    pub cell: [i32; 3],
    /// 0 to 3.
    pub turn: u8,
}

/// An end of the road behind which nothing goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stop {
    /// The block whose end it is, by its place in the list.
    pub block: usize,
    /// How many blocks the road has up to there, that one included.
    pub after: usize,
    /// The square behind that end, as x and z.
    pub behind: [i32; 2],
}

/// Behind an end of a road.
#[derive(Debug, Clone, Copy)]
struct End {
    square: [i32; 2],
    /// The block that goes on there.
    next: Option<usize>,
    /// If there is none: the next one ahead, on which somebody could land.
    ahead: Option<usize>,
    /// The road ends here if nothing goes on. Otherwise it is only a way off, as at the top of a ramp.
    is_end: bool,
}

/// What can be reached from a block, over jumps as well.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Road {
    /// By their places in the list, the nearest first.
    pub blocks: Vec<usize>,
    /// The farthest first. Not those of the block where it begins.
    pub stops: Vec<Stop>,
    /// How many times it goes on only behind a place where nothing stands.
    pub jumps: usize,
    /// For each of `blocks` the one from which it was reached, also over a jump. `None` for the first.
    pub reached_from: Vec<Option<usize>>,
}

/// How well the blocks of a list go together: for each of them, how many of its ends lead into another road, and how many stop at a block beside it whose road is
/// elsewhere. Where a block is turned or named wrongly the second is large.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Meeting {
    pub meets: u32,
    pub misses: u32,
}

/// A kind of block, and by how many quarters it would be turned here if it is not turned there.
type Rest = (u8, u8);

/// Which way blocks look that are not turned: in another game that is another way, and for each kind it can be another one. Nobody has to know it. Where blocks stand beside each other
/// their roads go on, so for each kind the right way is the one in which most of its ends meet. This counts for each two kinds, in each way, how often they do.
#[derive(Debug, Clone, Default)]
pub struct Rests {
    votes: BTreeMap<Rest, BTreeMap<Rest, u32>>,
}

impl Rests {
    /// Adds a track: each block in the four ways in which it may stand.
    pub fn see(&mut self, fits: &Fits, blocks: &[[Standing; 4]]) {
        type Place = ([i32; 2], usize);
        let mut there: HashMap<Place, Vec<(usize, Rest, i32, &Border)>> = HashMap::new();
        let blocks = &blocks[..blocks.len().min(MOST_FOLLOWED)];
        for (i, ways) in blocks.iter().enumerate() {
            for (rest, s) in (0..).zip(ways) {
                for b in fits.standing(*s).into_iter().flat_map(|f| &f.borders) {
                    let column = [s.cell[0] + b.column[0], s.cell[2] + b.column[1]];
                    let here = there.entry((column, b.side)).or_default();
                    if here.len() < 4 * IN_ONE_PLACE {
                        here.push((i, (s.id, rest), s.cell[1], b));
                    }
                }
            }
        }
        for (i, ways) in blocks.iter().enumerate() {
            for (rest, s) in (0..).zip(ways) {
                let shape = fits.standing(*s);
                let borders = shape
                    .into_iter()
                    .flat_map(|f| f.borders.iter().map(|b| (f.form, b)));
                for (_, b) in borders.filter(|(f, b)| fits.ends.contains(&(*f, b.number))) {
                    let [dx, dz] = DIRECTIONS[b.side];
                    let behind = [s.cell[0] + b.column[0] + dx, s.cell[2] + b.column[1] + dz];
                    let facing = there.get(&(behind, (b.side + 2) % 4));
                    let facing = facing.map_or(&[][..], Vec::as_slice).iter();
                    let met = facing.filter(|(other, _, row, o)| {
                        let up = (row - s.cell[1]) as f32 * ROW;
                        *other != i && meets(&b.profile, &o.profile, up).is_some()
                    });
                    let met: BTreeSet<Rest> = met.map(|(_, other, ..)| *other).collect();
                    let mine = self.votes.entry((s.id, rest)).or_default();
                    for other in met {
                        *mine.entry(other).or_default() += 1;
                    }
                }
            }
        }
    }

    /// For how many ends a kind goes on in this way, with the others as they are in `known`.
    fn agrees(&self, (id, rest): Rest, known: &BTreeMap<u8, u8>) -> u32 {
        let votes = self.votes.get(&(id, rest)).into_iter().flatten();
        let is_so = |(other, way): &Rest| match *other == id {
            true => *way == rest,
            false => known.get(other) == Some(way),
        };
        votes
            .filter(|(other, _)| is_so(other))
            .map(|(_, n)| n)
            .sum()
    }

    /// The way for each kind that has been seen. `usual`: which one to take as long as nothing speaks for another.
    pub fn settle(&self, usual: impl Fn(u8) -> u8) -> BTreeMap<u8, u8> {
        let kinds: BTreeSet<u8> = self.votes.keys().map(|(id, _)| *id).collect();
        let best = |id: u8, known: &BTreeMap<u8, u8>| {
            let ways = (0..4).map(|rest| (self.agrees((id, rest), known), rest == usual(id), rest));
            // Of equal ones the usual, and then the first.
            ways.max_by_key(|(n, is_usual, rest)| (*n, *is_usual, 3 - rest))
                .unwrap_or((0, true, usual(id)))
        };
        let mut known = BTreeMap::new();
        // One after the other, always the one that those before say most about. The first is the one that goes on from its own kind most often: plain road.
        while known.len() < kinds.len() {
            let open = kinds.iter().filter(|id| !known.contains_key(*id));
            let next = open.map(|id| (best(*id, &known), *id));
            let Some(((_, _, rest), id)) =
                next.max_by_key(|((n, ..), id)| (*n, std::cmp::Reverse(*id)))
            else {
                break;
            };
            known.insert(id, rest);
        }
        self.relax(&mut known, None);
        // Kinds that stand beside each other can agree on a wrong way: all banked road is, turned half round. So each is turned on trial, and the others may follow it.
        for _ in 0..MOST_TRIALS {
            let now = self.agreed(&known);
            let better = self.trials(&known).find(|(_, _, sum, _)| *sum > now);
            let Some((.., other)) = better else { break };
            known = other;
        }
        known
    }

    /// Each kind once more with all others as they are known, until nothing changes. `fixed`: that one stays.
    fn relax(&self, known: &mut BTreeMap<u8, u8>, fixed: Option<u8>) {
        let kinds: Vec<u8> = known
            .keys()
            .copied()
            .filter(|k| Some(*k) != fixed)
            .collect();
        for _ in 0..20 {
            let mut is_settled = true;
            for id in &kinds {
                let now = known.get(id).copied().unwrap_or_default();
                let ways = (0..4).map(|rest| (self.agrees((*id, rest), known), 3 - rest));
                let (n, back) = ways.max().unwrap_or_default();
                if n > self.agrees((*id, now), known) {
                    known.insert(*id, 3 - back);
                    is_settled = false;
                }
            }
            if is_settled {
                break;
            }
        }
    }

    /// For how many ends all kinds go on so, each counted from both sides.
    fn agreed(&self, known: &BTreeMap<u8, u8>) -> u32 {
        known
            .iter()
            .map(|(id, rest)| self.agrees((*id, *rest), known))
            .sum()
    }

    /// Each kind in each other way, with what the others make of it: which, by how many quarters, how many ends go on then, and all ways.
    fn trials<'a>(
        &'a self,
        known: &'a BTreeMap<u8, u8>,
    ) -> impl Iterator<Item = (u8, u8, u32, BTreeMap<u8, u8>)> + 'a {
        let all = known
            .iter()
            .flat_map(|(id, now)| (1..4).map(move |by| (*id, *now, by)));
        all.map(|(id, now, by)| {
            let mut other = known.clone();
            other.insert(id, (now + by) % 4);
            self.relax(&mut other, Some(id));
            (id, by, self.agreed(&other), other)
        })
    }

    /// Those kinds of which the tracks don't tell which way they look: with another one nearly as many ends go on, or none does at all. `is_same`: whether the road of a kind is the same
    /// after so many more quarters, as that of a straight is after two. Then there is nothing to tell apart; whether it matters for what the block does is another question.
    pub fn unsure(
        &self,
        known: &BTreeMap<u8, u8>,
        is_same: impl Fn(u8, u8) -> bool,
    ) -> BTreeSet<u8> {
        let now = self.agreed(known);
        let is_near = |sum: u32| sum + CLEARLY > now;
        let trials = self.trials(known);
        let near = trials.filter(|(id, by, sum, _)| is_near(*sum) && !is_same(*id, *by));
        let mut out: BTreeSet<u8> = near.map(|(id, ..)| id).collect();
        let none = known
            .iter()
            .filter(|(id, rest)| self.agrees((**id, **rest), known) == 0);
        out.extend(none.map(|(id, _)| *id));
        out
    }
}

/// The blocks of a list, and which of them go on from each other.
#[derive(Debug, Clone)]
pub struct Roads {
    ends: Vec<Vec<End>>,
    meeting: Vec<Meeting>,
}

impl Fits {
    fn standing(&self, s: Standing) -> Option<&Shape> {
        let raised = s.cell[1] > 0;
        let find = |raised| self.by_block.get(&((s.id, raised), s.turn));
        // Some blocks have only one of the two forms: the road is the same.
        let at = find(raised).or_else(|| find(!raised))?;
        self.shapes.get(*at)
    }

    /// Which of these blocks go on from each other. Of more than [`MOST_FOLLOWED`] the others are left out.
    pub fn roads(&self, blocks: &[Standing]) -> Roads {
        type Place = ([i32; 2], usize);
        let mut there: HashMap<Place, Vec<(usize, i32, &Border)>> = HashMap::new();
        let blocks = &blocks[..blocks.len().min(MOST_FOLLOWED)];
        for (i, s) in blocks.iter().enumerate() {
            for b in self.standing(*s).into_iter().flat_map(|f| &f.borders) {
                let column = [s.cell[0] + b.column[0], s.cell[2] + b.column[1]];
                let here = there.entry((column, b.side)).or_default();
                if here.len() < IN_ONE_PLACE {
                    here.push((i, s.cell[1], b));
                }
            }
        }
        let mut out = Roads {
            ends: Vec::new(),
            meeting: Vec::new(),
        };
        for (i, s) in blocks.iter().enumerate() {
            let (mut ends, mut meeting) = (Vec::new(), Meeting::default());
            let shape = self.standing(*s);
            let is_open =
                |b: &&Border| shape.is_some_and(|f| self.ends.contains(&(f.form, b.number)));
            let open: Vec<&Border> = shape
                .into_iter()
                .flat_map(|f| &f.borders)
                .filter(is_open)
                .collect();
            // The top of a ramp is no end, as nothing ever goes on there. So a block with only one is left straight ahead as well.
            let off = match open[..] {
                [only] => Some((only.column, (only.side + 2) % 4, None)),
                _ => None,
            };
            let ways = open.iter().map(|b| (b.column, b.side, Some(*b)));
            for (column, side, border) in ways.chain(off) {
                let [dx, dz] = DIRECTIONS[side];
                let behind = [s.cell[0] + column[0] + dx, s.cell[2] + column[1] + dz];
                let facing = |square: [i32; 2]| {
                    let all = there.get(&(square, (side + 2) % 4));
                    let all = all.map_or(&[][..], Vec::as_slice);
                    all.iter().filter(|(other, ..)| *other != i)
                };
                let next = border.and_then(|b| {
                    let mut all = facing(behind);
                    all.find(|(_, row, o)| {
                        let up = (row - s.cell[1]) as f32 * ROW;
                        meets(&b.profile, &o.profile, up).is_some()
                    })
                });
                let next = next.map(|(other, ..)| *other);
                if border.is_some() {
                    // Whichever way the road there leads.
                    let is_near = || {
                        let beside = (0..4).filter_map(|side| there.get(&(behind, side)));
                        beside
                            .flatten()
                            .any(|(other, row, _)| *other != i && (row - s.cell[1]).abs() <= 1)
                    };
                    meeting.meets += u32::from(next.is_some());
                    meeting.misses += u32::from(next.is_none() && is_near());
                }
                // Straight ahead, the nearest square with a road that leads this way, and there the one that is nearest in height.
                let ahead = || {
                    (0..FARTHEST).find_map(|far| {
                        let square = [behind[0] + far * dx, behind[1] + far * dz];
                        let up = facing(square).map(|(other, row, _)| (row - s.cell[1], *other));
                        let up = up.filter(|(up, _)| *up <= HIGHER);
                        up.min_by_key(|(up, _)| up.abs()).map(|(_, other)| other)
                    })
                };
                ends.push(End {
                    square: behind,
                    next,
                    ahead: next.is_none().then(ahead).flatten(),
                    is_end: border.is_some(),
                });
            }
            out.ends.push(ends);
            out.meeting.push(meeting);
        }
        out
    }
}

impl Roads {
    /// How well each block goes together with those beside it.
    pub fn meeting(&self) -> &[Meeting] {
        &self.meeting
    }

    /// The squares right behind those ends of a block at which another one goes on, each with that one.
    pub fn beside(&self, block: usize) -> impl Iterator<Item = ([i32; 2], usize)> {
        let ends = self.ends.get(block).into_iter().flatten();
        ends.filter_map(|e| Some((e.square, e.next?)))
    }

    /// Whether a road that leaves this block by one end leads back to it by another: a lap.
    pub fn comes_back(&self, start: usize, is_missing: impl Fn([i32; 2]) -> bool) -> bool {
        let ends = self.ends.get(start).map_or(&[][..], Vec::as_slice);
        ends.iter().filter_map(|e| e.next).any(|first| {
            let mut seen = HashSet::from([first]);
            let mut next = vec![first];
            while let Some(block) = next.pop() {
                for end in &self.ends[block] {
                    let ahead = end.ahead.filter(|_| !is_missing(end.square));
                    match end.next.or(ahead) {
                        // The way back from the first one is no lap.
                        Some(other) if other == start && block != first => return true,
                        Some(other) if other != start && seen.insert(other) => next.push(other),
                        _ => {}
                    }
                }
            }
            false
        })
    }

    /// The road from a block on, in all directions, and over jumps. `is_missing`: whether something stands in a square that is not on the list. There it is no jump: the road stops.
    pub fn from(&self, start: usize, is_missing: impl Fn([i32; 2]) -> bool) -> Road {
        self.from_unseen(start, is_missing, &mut HashSet::new())
    }

    /// The same without the blocks that were `seen` before. Those of this road are among them afterwards.
    pub fn from_unseen(
        &self,
        start: usize,
        is_missing: impl Fn([i32; 2]) -> bool,
        seen: &mut HashSet<usize>,
    ) -> Road {
        let mut out = Road::default();
        if start >= self.ends.len() || !seen.insert(start) {
            return out;
        }
        let mut next = VecDeque::from([(start, 1, None)]);
        while let Some((block, after, before)) = next.pop_front() {
            out.blocks.push(block);
            out.reached_from.push(before);
            for end in &self.ends[block] {
                let ahead = end.ahead.filter(|_| !is_missing(end.square));
                match (end.next, ahead) {
                    (Some(other), _) => {
                        if seen.insert(other) {
                            next.push_back((other, after + 1, Some(block)));
                        }
                    }
                    // Behind the start nobody jumps.
                    (None, _) if block == start => {}
                    (None, Some(other)) => {
                        if seen.insert(other) {
                            out.jumps += 1;
                            next.push_back((other, after + 1, Some(block)));
                        }
                    }
                    (None, None) if !end.is_end => {}
                    (None, None) => out.stops.push(Stop {
                        block,
                        after,
                        behind: end.square,
                    }),
                }
            }
        }
        out.stops.sort_by_key(|s| std::cmp::Reverse(s.after));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Form, Ground, SAMPLES};
    use super::*;
    use crate::pieces::Environment;

    /// Two made-up blocks of one square: 1 is a straight, open towards higher and lower z, and 2 a corner from lower z towards higher x. The second only stands on the
    /// ground.
    fn made_up() -> Fits {
        let level = vec![vec![Ground { y: 0.0, rise: 0.0 }]; SAMPLES];
        let mut fits = Fits {
            environment: Environment::Stadium,
            shapes: Vec::new(),
            by_block: HashMap::new(),
            ends: Default::default(),
            follows: Default::default(),
            follows_alike: Default::default(),
        };
        let forms: [(Form, [usize; 2]); 3] = [
            ((1, false), [0, 2]),
            ((1, true), [0, 2]),
            ((2, false), [2, 1]),
        ];
        for (form, open) in forms {
            for turn in 0..4u8 {
                let border = |(number, side): (usize, usize)| Border {
                    column: [0, 0],
                    side: (side + usize::from(turn)) % 4,
                    profile: level.clone(),
                    number,
                };
                fits.by_block.insert((form, turn), fits.shapes.len());
                fits.shapes.push(Shape {
                    form,
                    turn,
                    borders: open.into_iter().enumerate().map(border).collect(),
                });
            }
            fits.ends.extend([(form, 0), (form, 1)]);
        }
        fits
    }

    fn at(id: u8, cell: [i32; 3], turn: u8) -> Standing {
        Standing { id, cell, turn }
    }

    #[test]
    fn a_road_goes_until_something_is_missing() {
        let fits = made_up();
        // Far outside the building area: three straights, a corner towards higher x, a straight, a gap, and one more.
        let all = [
            at(1, [100, 0, 50], 0),
            at(1, [100, 0, 51], 2),
            at(1, [100, 0, 52], 0),
            at(2, [100, 0, 53], 0),
            at(1, [101, 0, 53], 1),
            at(1, [103, 0, 53], 1),
        ];
        let roads = fits.roads(&all);
        // What is missing in the gap stops it.
        let is_missing = |square| square == [102, 53];
        let road = roads.from(0, is_missing);
        assert_eq!((&road.blocks[..], road.jumps), (&[0, 1, 2, 3, 4][..], 0));
        let before = [None, Some(0), Some(1), Some(2), Some(3)];
        assert_eq!(road.reached_from, before);
        assert_eq!(roads.beside(0).collect::<Vec<_>>(), [([100, 51], 1)]);
        // What was seen is not gone over again.
        let mut seen = HashSet::from([3]);
        let road_again = roads.from_unseen(0, is_missing, &mut seen);
        assert_eq!((&road_again.blocks[..], seen.len()), (&[0, 1, 2][..], 4));
        let stop = Stop {
            block: 4,
            after: 5,
            behind: [102, 53],
        };
        assert_eq!(road.stops, [stop], "and not the open end behind the start");
        assert_eq!(roads.from(6, is_missing), Road::default());
        // Where nothing stands it is a jump, and the road goes on until nothing is ahead.
        let nothing = |_| false;
        let road = roads.from(0, nothing);
        assert_eq!((road.blocks.len(), road.jumps), (6, 1));
        assert_eq!((road.stops[0].block, road.stops[0].behind), (5, [104, 53]));
        // Nobody jumps up a wall, but far down.
        for (row, blocks) in [(3, 2), (4, 1), (-30, 2)] {
            let two = [at(1, [0, 40, 0], 0), at(1, [0, 40 + row, 3], 0)];
            let two = [at(1, [0, 40, -1], 0), two[0], two[1]];
            let road = fits.roads(&two).from(0, nothing);
            assert_eq!(road.blocks.len(), blocks + 1, "{row}");
        }
        // One row up it is another road. That is a miss for whoever is beside it.
        let up = [at(1, [0, 0, 0], 0), at(1, [0, 1, 1], 0)];
        let roads = fits.roads(&up);
        assert_eq!(roads.from(0, nothing).blocks, [0]);
        assert_eq!(
            roads.meeting()[0],
            Meeting {
                meets: 0,
                misses: 1
            }
        );
        // A corner that is turned the wrong way is noticed.
        let wrong = [
            at(1, [0, 0, 0], 0),
            at(2, [0, 0, 1], 2),
            at(1, [-1, 0, 1], 1),
        ];
        let roads = fits.roads(&wrong);
        assert_eq!(roads.from(0, nothing).blocks, [0]);
        assert_eq!(
            roads.meeting()[1],
            Meeting {
                meets: 1,
                misses: 0
            }
        );
    }

    /// Whichever way each kind looks elsewhere when it is not turned: the blocks beside each other tell.
    #[test]
    fn the_ways_are_found_again() {
        let fits = made_up();
        // Two straights, a corner towards higher x, and two more, as they stand here.
        let is = [
            at(1, [0, 0, 0], 0),
            at(1, [0, 0, 1], 0),
            at(2, [0, 0, 2], 0),
            at(1, [1, 0, 2], 1),
            at(1, [2, 0, 2], 1),
        ];
        for straight in 0..4u8 {
            for corner in 0..4u8 {
                let ways = |s: &Standing| {
                    let rest = if s.id == 1 { straight } else { corner };
                    [0, 1, 2, 3].map(|way| at(s.id, s.cell, (s.turn + 4 - rest + way) % 4))
                };
                let mut rests = Rests::default();
                rests.see(&fits, &is.each_ref().map(ways));
                let found = rests.settle(|_| 0);
                // Half round a straight is the same.
                assert_eq!((found[&1], found[&2]), (straight % 2, corner));
                let same = |id: u8, by: u8| id == 1 && by == 2;
                // Two ends tell of the corner, with nothing else beside it: that is not much.
                assert!(rests.unsure(&found, same).is_subset(&[2].into()));
                assert!(rests.unsure(&found, |_, _| false).contains(&1));
            }
        }
        // Where nothing tells, it is what is usual.
        let mut rests = Rests::default();
        rests.see(&fits, &[[0, 1, 2, 3].map(|way| at(2, [0, 0, 0], way))]);
        let guessed = rests.settle(|_| 3);
        assert_eq!(
            (guessed[&2], rests.unsure(&guessed, |_, _| false)),
            (3, [2].into())
        );
        // With one straight at one end of it a corner can still look two ways.
        let two = [
            at(1, [0, 0, 1], 0),
            at(1, [0, 0, 0], 0),
            at(2, [0, 0, 2], 0),
        ];
        let mut rests = Rests::default();
        let ways = |s: &Standing| [0, 1, 2, 3].map(|way| at(s.id, s.cell, way));
        rests.see(&fits, &two.each_ref().map(ways));
        let found = rests.settle(|_| 0);
        assert!(
            rests
                .unsure(&found, |id, by| id == 1 && by == 2)
                .contains(&2)
        );
        assert!(Rests::default().settle(|_| 3).is_empty());
    }

    /// However many stand in one place: those beyond the limit are left out. Without it this would take hours; how long it takes exactly depends on what else the computer does.
    #[test]
    fn a_heap_of_blocks_takes_no_time() {
        let fits = made_up();
        let heap: Vec<Standing> = (0..200_000)
            .map(|i| at(1, [0, i % 200, i % 2], (i % 4) as u8))
            .collect();
        let begun = std::time::Instant::now();
        let roads = fits.roads(&heap);
        let road = roads.from(0, |_| false);
        let ways = heap
            .iter()
            .map(|s| [0, 1, 2, 3].map(|way| at(s.id, s.cell, way)));
        let mut rests = Rests::default();
        rests.see(&fits, &ways.collect::<Vec<_>>());
        assert_eq!(rests.settle(|_| 0).len(), 1);
        assert!(road.blocks.len() <= MOST_FOLLOWED && roads.meeting().len() == MOST_FOLLOWED);
        assert!(begun.elapsed().as_secs() < 120, "{:?}", begun.elapsed());
    }
}
