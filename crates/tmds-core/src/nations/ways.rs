//! Which way the blocks of a track look here, and of which nobody can say it for certain (`docs/studio/tmnf-import.md` 2.1).
//!
//! That roads meet tells which way a curve looks, but not which way a start does: half round its road is the same. For those that work one way, whoever drives tells it: the
//! start looks to where the road goes on, and a checkpoint, on which a car is put down again, away from where one comes from.

use std::collections::{BTreeMap, BTreeSet};

use super::{Becomes, Here, MULTILAP, START, Turns, becomes, partner, seen, usual_turn};
use crate::build::{Rules, Standing};
use crate::gbx::Challenge;
use crate::pieces::{EnvCatalog, Environment, Role};

/// Boost, engine off, and the boost on a platform. They have an arrow, and work whichever way somebody drives over them here (`docs/formats/physics.md`): so it is only turned as it looks
/// right, and nobody has to be told. In the game's own tracks it points against the arrow of the catalog (38 of 41 times).
const ARROWS: &[u8] = &[0x08, 0x09, 0x82];

/// How the blocks are turned here, and which of them could be turned otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ways {
    pub turns: Turns,
    /// By their numbers here: nothing in the tracks tells which way they look, so it is a guess.
    pub unsure: BTreeSet<u8>,
}

/// Works them out for `track`, with whatever `others` tell besides.
pub fn ways<'a>(
    track: &'a Challenge,
    others: impl IntoIterator<Item = &'a Challenge>,
    here: Here<'_>,
) -> Ways {
    let all: Vec<&Challenge> = std::iter::once(track).chain(others).collect();
    let rests = seen(all.iter().copied(), here);
    let mut turns = rests.settle(usual_turn);
    let mut unsure = rests.unsure(&turns, |id, by| here.fits.has_same_ends(id, by));
    // Some have no road at all, like a ring in the air: of those nothing tells anything.
    for b in all.iter().flat_map(|t| &t.blocks) {
        if let Ok(p) = partner(&b.name, b.variant()) {
            turns.entry(p.id).or_insert_with(|| {
                unsure.insert(p.id);
                usual_turn(p.id)
            });
        }
    }
    // For each kind that works one way: how often somebody drives over it as it is turned now, and how often against it.
    let mut votes: BTreeMap<u8, [u32; 2]> = BTreeMap::new();
    for track in all {
        count_ways(track, here, &turns, &mut votes);
    }
    let cat = here.catalog.env(Environment::Stadium);
    for (id, turn) in &mut turns {
        let has_arrow = ARROWS.contains(id);
        // On a slope or a bank the road has told it already.
        if !(works_one_way(cat, *id) || has_arrow) || !here.fits.has_same_ends(*id, 2) {
            continue;
        }
        let [mut with, mut against] = votes.get(id).copied().unwrap_or_default();
        if has_arrow {
            (with, against) = (against, with);
        }
        if against > with {
            *turn = (*turn + 2) % 4;
        }
        if !has_arrow && (with == 0) == (against == 0) {
            unsure.insert(*id);
        }
    }
    Ways { turns, unsure }
}

pub(super) fn works_one_way(cat: &EnvCatalog, id: u8) -> bool {
    let roles = cat.roles_of(id);
    let is = |r| roles.contains(&r);
    is(Role::Start) || is(Role::Multilap) || is(Role::Checkpoint)
}

/// Where the arrow of a block points that is turned so, as x and z.
fn arrow(cat: &EnvCatalog, s: Standing) -> Option<[i32; 2]> {
    let [x, _, z] = cat.pieces.get(&s.id)?.direction.map(i32::signum);
    // One quarter takes +X to -Z.
    Some((0..s.turn % 4).fold([x, z], |[x, z], _| [z, -x]))
}

pub(super) fn count_ways(
    track: &Challenge,
    here: Here<'_>,
    turns: &Turns,
    votes: &mut BTreeMap<u8, [u32; 2]>,
) {
    let cat = here.catalog.env(Environment::Stadium);
    let rules = Some((Rules::new(here.catalog), turns));
    let all = track.blocks.iter().filter_map(|b| match becomes(b, rules) {
        Becomes::Stands { partner, at, .. } if !partner.is_scenery => Some(at),
        _ => None,
    });
    let all: Vec<Standing> = all.collect();
    let Some(start) = all.iter().position(|s| [START, MULTILAP].contains(&s.id)) else {
        return;
    };
    let roads = here.fits.roads(&all);
    let square = |i: usize| [all[i].cell[0], all[i].cell[2]];
    let mut vote = |i: usize, to: [i32; 2]| {
        let Some(arrow) = arrow(cat, all[i]) else {
            return;
        };
        let along = arrow[0] * to[0] + arrow[1] * to[1];
        let of = votes.entry(all[i].id).or_default();
        of[0] += u32::from(along > 0);
        of[1] += u32::from(along < 0);
    };
    let mut beside = roads.beside(start);
    if let (Some((next, _)), None) = (beside.next(), beside.next()) {
        let [x, z] = square(start);
        vote(start, [next[0] - x, next[1] - z]);
    }
    let road = roads.from(start, |_| false);
    for (i, before) in road.blocks.iter().zip(&road.reached_from) {
        let Some(before) = before else { continue };
        let mut ends = roads.beside(*i);
        if let Some((from, _)) = ends.find(|(_, other)| other == before) {
            let [x, z] = square(*i);
            vote(*i, [x - from[0], z - from[1]]);
        }
    }
}
