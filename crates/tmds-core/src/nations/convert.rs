//! A track of theirs as one that can be built on here (`docs/studio/tmnf-import.md` 2 to 4): the blocks that have a partner, in the places where they stood, moved to where they have room,
//! and the places of those that are missing.
//!
//! **One that is too large comes in parts.** The first is what can be driven from the start on, as far as there is room; the next goes on from there.

use std::collections::{BTreeMap, HashSet};

use super::{
    Becomes, Counted, Gap, Here, Kind, MAX_GAPS, MOST_BLOCKS, MULTILAP, START, Ways, becomes,
    count, reach,
};
use crate::build::{Block, Layout, MOST_FOLLOWED, Rules, Standing};
use crate::gbx::{Challenge, Placed};
use crate::pieces::{Environment, Role};
use crate::tracks::GRID_SIZE;

/// So many parts of a track that is too large are offered.
const MOST_PARTS: usize = 12;
/// A part with fewer blocks is only offered if it has the start.
pub const LEAST_DRIVEN: usize = 5;
/// So many are worked out at most, of a file with nothing but single blocks.
const MOST_LOOKED_AT: usize = 200;
/// So many places of missing blocks are looked at.
const MOST_MISSING: usize = 2000;
const GRID: i32 = GRID_SIZE as i32;

/// What becomes of a track.
#[derive(Debug, Clone)]
pub struct Converted {
    pub counted: Counted,
    /// What can be opened: all of it, or one part after the other, the one with the start first. Empty if nothing fits.
    pub parts: Vec<Part>,
    /// Everything that is driven on and has a partner is in the first part.
    pub has_room: bool,
    /// So many blocks that are driven on and have a partner are in none of the parts: too few of them have room together, or they stand too high.
    pub in_no_part: usize,
    /// Names of blocks on it of which nobody can say for certain which way they look here, and how many there are.
    pub unsure_ways: Vec<(String, usize)>,
    /// What stands where, seen from above, each square once.
    pub spots: Vec<Spot>,
}

/// So much of a track as has room here.
#[derive(Debug, Clone)]
pub struct Part {
    pub layout: Layout,
    /// The places of missing blocks that are in the building area with it.
    pub gaps: Vec<Gap>,
    /// So many blocks of the road come before it.
    pub begins_after: usize,
    /// So many of its blocks are one road, from its first one on.
    pub driven: usize,
    pub has_start: bool,
    pub has_finish: bool,
    /// Blocks in whose place another one stands, or its pillars. They are left out.
    pub crowded: Vec<String>,
    /// Which square of the other game has become x 0 and z 0.
    pub corner: [i32; 2],
}

/// One square, as x and z in the other game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    pub at: [i32; 2],
    pub is: SpotKind,
    /// In which of [`Converted::parts`] it is.
    pub part: Option<usize>,
}

/// What counts most in a square is the last of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpotKind {
    Block,
    Missing,
    Finish,
    Start,
}

/// A block that has a partner.
struct Stands<'a> {
    at: Standing,
    reach: [[i32; 2]; 3],
    from: &'a Placed,
}

/// Makes the parts. Only for tracks of Stadium.
pub fn convert(track: &Challenge, here: Here<'_>, ways: &Ways) -> Converted {
    let rules = Rules::new(here.catalog);
    let mut counted = count(track, Some((here, &ways.turns)));
    let mut all: Vec<Stands<'_>> = Vec::new();
    let mut missing: Vec<(&Placed, Kind)> = Vec::new();
    let mut taken = HashSet::new();
    let mut unsure: BTreeMap<&str, usize> = BTreeMap::new();
    for b in &track.blocks {
        match becomes(b, Some((rules, &ways.turns))) {
            Becomes::Stands { partner, at, size } if !partner.is_scenery => {
                if ways.unsure.contains(&at.id) {
                    *unsure.entry(&b.name).or_default() += 1;
                }
                let reach = reach(at.cell, size);
                all.push(Stands { at, reach, from: b });
            }
            // Nobody drives there.
            Becomes::Added
            | Becomes::Stands { .. }
            | Becomes::Nothing(Kind::Scenery)
            | Becomes::NotAtThatHeight(Kind::Scenery) => {}
            Becomes::Nothing(kind) | Becomes::NotAtThatHeight(kind) => {
                // Several can be in one place: that is one gap.
                if missing.len() < MOST_MISSING && taken.insert(b.cell) {
                    missing.push((b, kind));
                }
            }
        }
    }
    let env = here.catalog.env(Environment::Stadium);
    let is_start = |s: &Stands<'_>| [START, MULTILAP].contains(&s.at.id);
    // Only so many are followed, and the start has to be among them.
    if let Some(i) = all.iter().position(is_start) {
        let start = all.remove(i);
        all.insert(0, start);
    }
    let driven_on = all.len();
    all.truncate(MOST_FOLLOWED);
    let order = in_order(&all, &missing, here);
    let grown = grow(&all, &order);
    let is_offered = |(n, g): &(usize, Grown)| *n == 0 || g.blocks.len() >= LEAST_DRIVEN;
    let grown = grown.into_iter().enumerate().filter(is_offered);
    let grown: Vec<Grown> = grown.map(|(_, g)| g).take(MOST_PARTS).collect();
    let mut part_of: Vec<Option<usize>> = vec![None; all.len()];
    for (part, g) in grown.iter().enumerate() {
        g.blocks.iter().for_each(|i| part_of[*i] = Some(part));
    }
    let in_no_part = driven_on - part_of.iter().flatten().count();
    let has_room = grown.len() == 1 && in_no_part == 0;
    // A missing block belongs to what stands nearest to it.
    let missing: Vec<(&Placed, Kind, Option<usize>)> = missing
        .into_iter()
        .map(|(b, kind)| {
            let here = [b.cell[0], b.cell[1], b.cell[2]].map(i32::from);
            let far = |s: &Stands<'_>| {
                let by = |i: usize, v: i32| (s.reach[i][0] - v).max(v - s.reach[i][1]).max(0);
                by(0, here[0]) + by(2, here[2]) + (s.at.cell[1] - (here[1] - 1)).abs()
            };
            let nearest = (0..all.len()).min_by_key(|i| far(&all[*i]));
            (b, kind, nearest.and_then(|i| part_of[i]))
        })
        .collect();
    let has = |id: u8, role| env.roles_of(id).contains(&role);
    let part = |(n, g): (usize, &Grown)| {
        let its = || g.blocks.iter().map(|i| &all[*i]);
        let gaps = missing.iter().filter(|(_, _, part)| *part == Some(n));
        let gaps: Vec<(&Placed, Kind)> = gaps.map(|(b, kind, _)| (*b, *kind)).collect();
        let corner = [0, 2].map(|axis| {
            let gaps: Vec<i32> = gaps.iter().map(|(b, _)| b.cell[axis].into()).collect();
            place_for(its().map(|s| s.reach[axis]), &gaps)
        });
        let mut layout = Layout::new(Environment::Stadium);
        let mut crowded = Vec::new();
        for s in its() {
            let [x, y, z] = s.at.cell;
            let cell = [x - corner[0], y, z - corner[1]].map(u8::try_from);
            let [Ok(x), Ok(y), Ok(z)] = cell else {
                continue;
            };
            let block = Block {
                id: s.at.id,
                cell: [x, y, z],
                turn: s.at.turn,
                own: None,
            };
            match rules.place(&layout, block, None) {
                Ok((new, placed)) if placed.replaced.is_empty() => layout = new,
                _ => crowded.push(s.from.name.to_string()),
            }
        }
        let cells = rules.cells(&layout).ok();
        let gap = |(b, kind): &(&Placed, Kind)| {
            let [x, y, z] = b.cell.map(i32::from);
            let cell = [x - corner[0], y - 1, z - corner[1]];
            let is_inside = cell.iter().all(|v| (0..GRID).contains(v));
            let gap = Gap {
                name: b.name.to_string(),
                kind: *kind,
                cell: is_inside.then(|| cell.map(|v| v as u8))?,
                variant: b.variant(),
            };
            // Where another block of theirs stood in the same place, nothing is open.
            let is_open = cells.as_ref().is_some_and(|c| gap.is_open(c));
            is_open.then_some(gap)
        };
        let gaps = gaps.iter().filter_map(gap).take(MAX_GAPS).collect();
        let is_on_it = |role| layout.blocks().any(|(_, b)| has(b.id, role));
        let (has_start, has_finish) = (
            is_on_it(Role::Start) || is_on_it(Role::Multilap),
            is_on_it(Role::Finish) || is_on_it(Role::Multilap),
        );
        Part {
            layout,
            gaps,
            begins_after: g.begins_after,
            driven: g.driven,
            has_start,
            has_finish,
            crowded,
            corner,
        }
    };
    let parts: Vec<Part> = grown.iter().enumerate().map(part).collect();
    counted.has_start = all.first().is_some_and(is_start);
    let mut spots: BTreeMap<[i32; 2], (SpotKind, Option<usize>)> = BTreeMap::new();
    let mut spot = |at: [i32; 2], is: SpotKind, part: Option<usize>| {
        let of = spots.entry(at).or_insert((is, part));
        *of = (of.0.max(is), of.1.or(part));
    };
    for (s, part) in all.iter().zip(&part_of) {
        let is = match s.at.id {
            _ if is_start(s) => SpotKind::Start,
            id if has(id, Role::Finish) => SpotKind::Finish,
            _ => SpotKind::Block,
        };
        for x in s.reach[0][0]..=s.reach[0][1] {
            for z in s.reach[2][0]..=s.reach[2][1] {
                spot([x, z], is, *part);
            }
        }
    }
    for (b, _, part) in &missing {
        spot(
            [b.cell[0], b.cell[2]].map(i32::from),
            SpotKind::Missing,
            *part,
        );
    }
    let mut unsure: Vec<(String, usize)> = unsure.into_iter().map(|(n, k)| (n.into(), k)).collect();
    unsure.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    Converted {
        counted,
        parts,
        has_room,
        in_no_part,
        unsure_ways: unsure,
        spots: spots
            .into_iter()
            .map(|(at, (is, part))| Spot { at, is, part })
            .collect(),
    }
}

/// A block in the order in which somebody drives over them.
struct Next {
    block: usize,
    /// The one before it; behind a gap the one where the road has stopped.
    before: Option<usize>,
    /// Which road it is part of: another one behind each gap.
    road: usize,
}

/// All blocks as somebody drives over them: the road from the first one on, which is the start if there is one, then the one that begins nearest to where that stopped, and so on.
fn in_order(all: &[Stands<'_>], missing: &[(&Placed, Kind)], here: Here<'_>) -> Vec<Next> {
    let standing: Vec<Standing> = all.iter().map(|s| s.at).collect();
    let roads = here.fits.roads(&standing);
    let holes: HashSet<[i32; 2]> = missing
        .iter()
        .map(|(b, _)| [b.cell[0], b.cell[2]].map(i32::from))
        .collect();
    let mut order: Vec<Next> = Vec::with_capacity(all.len());
    let mut seen = HashSet::new();
    let mut next = (!all.is_empty()).then_some((0, None));
    for n in 0.. {
        let Some((first, stopped_at)) = next else {
            break;
        };
        let road = roads.from_unseen(first, |square| holes.contains(&square), &mut seen);
        let from = road.reached_from.iter().map(|b| b.or(stopped_at));
        order.extend(road.blocks.iter().zip(from).map(|(block, before)| Next {
            block: *block,
            before,
            road: n,
        }));
        let last = road.blocks.last().copied().unwrap_or(first);
        let end = road.stops.first();
        let at = end.map_or([all[last].at.cell[0], all[last].at.cell[2]], |s| s.behind);
        let far = |i: &usize| {
            let [x, _, z] = all[*i].at.cell;
            (x - at[0]).abs() + (z - at[1]).abs()
        };
        let left = (0..all.len()).filter(|i| !seen.contains(i));
        next = left
            .min_by_key(far)
            .map(|i| (i, Some(end.map_or(last, |s| s.block))));
    }
    order
}

/// Blocks that have room together.
struct Grown {
    /// As somebody drives over them.
    blocks: Vec<usize>,
    begins_after: usize,
    /// So many of them are one road with the first.
    driven: usize,
}

/// Parts them: each grows along the road, over gaps as well, as long as there is room. What leads out of it, and all behind that, is for a later one.
fn grow(all: &[Stands<'_>], order: &[Next]) -> Vec<Grown> {
    let mut out: Vec<Grown> = Vec::new();
    let mut part_of: Vec<Option<usize>> = vec![None; all.len()];
    let mut from = 0;
    while let Some(begin) = (from..order.len()).find(|n| part_of[order[*n].block].is_none()) {
        from = begin;
        let me = out.len();
        let mut now = all[order[begin].block].reach;
        let mut part = Grown {
            blocks: Vec::new(),
            begins_after: begin,
            driven: 0,
        };
        for (n, next) in order.iter().enumerate().skip(begin) {
            let goes_on = n == begin || next.before.is_some_and(|b| part_of[b] == Some(me));
            if part_of[next.block].is_some() || !goes_on || part.blocks.len() == MOST_BLOCKS {
                continue;
            }
            let its = all[next.block].reach;
            let with = [0, 1, 2].map(|k| [now[k][0].min(its[k][0]), now[k][1].max(its[k][1])]);
            if with.iter().all(|[from, to]| to - from < GRID) {
                now = with;
                part_of[next.block] = Some(me);
                part.blocks.push(next.block);
                part.driven += usize::from(next.road == order[begin].road);
            }
        }
        // One that has no room for itself is too tall for any part.
        if part.blocks.is_empty() {
            from += 1;
            part_of[order[begin].block] = Some(usize::MAX);
            continue;
        }
        out.push(part);
        if out.len() > MOST_LOOKED_AT {
            break;
        }
    }
    out
}

/// Where the building area begins along one axis, so that all blocks are in it, as many of the missing ones as possible, and the rest is the same on both sides.
fn place_for(reach: impl Iterator<Item = [i32; 2]>, gaps: &[i32]) -> i32 {
    let ends = reach.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
    let [low, high] = ends.unwrap_or([0, 0]);
    let middle = (low + high - GRID + 1).div_euclid(2);
    let could = (high - GRID + 1).min(low)..=low;
    let has = |from: i32| {
        let inside = gaps.iter().filter(|v| (from..from + GRID).contains(*v));
        inside.count()
    };
    could
        .max_by_key(|from| (has(*from), std::cmp::Reverse((from - middle).abs())))
        .unwrap_or(low)
}
