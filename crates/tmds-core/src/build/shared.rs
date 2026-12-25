//! What of a track is the game's, and how a track is written down for others without that (`docs/studio/track-builder.md` 4.6).
//!
//! The layout of the game's tracks is the game's. So a track that goes on from one of them says only which one, how it was moved and turned, and which of its
//! blocks are still there: whoever opens it takes those from their own game. **What is the game's is found by comparing,** never by what a track says of itself.
//!
//! **In rounds:** each finds the game track, with its move and its turn, that has the most blocks in common with what is left, and takes those out. A track
//! that was cut in two, with its halves moved apart, is found in two rounds.

use std::collections::HashMap;
use std::sync::Arc;

use super::{Block, Carried, Layout, MAX_BLOCKS, OwnKey, Rules};
use crate::pieces::Environment;
use crate::tracks::{
    GRID_SIZE, TrackError, TrackSource, TrackTable, evaluate_chunk, read, read_track_table,
    resolve_script,
};
use crate::vfs::Vfs;

/// So many blocks in common are never chance: two tracks of the game share 13 at most, but for one pair of which one was made from the other.
const SURELY: usize = 16;
/// So many are the game's as well if they are at least a quarter of its track.
const OF_A_SMALL_ONE: usize = 8;
/// So many of a small one, where the track says that it was begun from that. One block alone lies nowhere in particular.
const PAIR: usize = 2;

/// A track of the game, its blocks in the order of its editor ([`Layout::from_blocks`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameTrack {
    pub source: TrackSource,
    pub layout: Layout,
}

impl GameTrack {
    /// `None`: there is no block on it.
    pub fn new(source: TrackSource, table: &TrackTable) -> Option<Self> {
        let blocks = table.pieces.iter().map(|p| Block {
            id: p.id,
            cell: p.cell,
            turn: p.rotation,
            own: None,
        });
        let blocks: Vec<Block> = blocks.collect();
        let layout = Layout::from_blocks(table.environment, &blocks)?;
        (!layout.is_empty()).then_some(Self { source, layout })
    }

    /// All that have blocks: races, platform tracks, puzzles as they are given, and the editor's small examples.
    ///
    /// # Errors
    /// One that cannot be read.
    pub fn all(vfs: &Vfs<'_>) -> Result<Vec<Self>, TrackError> {
        let mut all = Vec::new();
        for source in TrackSource::with_track_table() {
            let name = source.name();
            let path = resolve_script(vfs, &name).ok_or_else(|| TrackError::NotFound {
                tried: source.script_candidates().join(", "),
                name,
            })?;
            let table = read_track_table(&evaluate_chunk(&path, &read(vfs, &path)?)?, &path)?;
            all.extend(Self::new(source, &table));
        }
        Ok(all)
    }
}
/// How a game track lies in another one: turned by quarters around the corner of the grid, then moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Shift {
    /// Quarter turns, 0..=3, as in [`Block::turn`].
    pub rotation: u8,
    /// Cells x, y, z.
    pub moved: [i8; 3],
}

/// Part of a track that is the game's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub track: TrackSource,
    pub shift: Shift,
}

/// A piece of the list of blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// Blocks of the game: which of the [`Shared::from`], the first one in the game's order, and how many follow each other.
    Run { of: usize, first: usize, len: usize },
    /// Always as the game's block: what stands there of one's own [`Shared::wears`] says.
    Own(Block),
}

/// Blocks that follow each other in the list and wear the same one of one's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Worn {
    /// By its place in the list of all blocks, those of runs included.
    pub first: usize,
    pub len: usize,
    /// Which of the [`Shared::own`].
    pub of: usize,
}

/// A track without what is the game's. One row after the other they are its list of blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shared {
    pub environment: Environment,
    pub from: Vec<Part>,
    pub rows: Vec<Row>,
    /// The blocks of one's own that stand on it, each once.
    pub own: Vec<Arc<Carried>>,
    pub wears: Vec<Worn>,
}

/// Blocks in common: the place in the track, and the number in the game track.
pub type Same = Vec<(usize, usize)>;

/// What of a track is the game's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The largest part first, each with the blocks in common.
    pub parts: Vec<(Part, Same)>,
    /// So many blocks are different from the game track of the largest part, moved and turned as that lies: one's own, somewhere else, or taken away; and those in whose place one of
    /// one's own stands. `None`: nothing is the game's.
    pub changed: Option<usize>,
}

/// Why a shared track can't be put together.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotWhole {
    #[error("this game has no track {0}")]
    NoTrack(String),
    #[error("{0} is no track of this environment")]
    Elsewhere(String),
    #[error("it speaks of a part that it does not name")]
    NoPart,
    #[error("it wants blocks that {0} does not have")]
    NoSuchBlocks(String),
    #[error("a track is turned 0 to 3 times, not {0}")]
    Turn(u8),
    #[error("it would have more than {MAX_BLOCKS} blocks")]
    TooMany,
    #[error("a block of {0} would be outside the building area")]
    Outside(String),
    #[error("a block of somebody's own stands where it can't")]
    Worn,
}

/// Twice the middle of what a block fills, on the ground, in cells; its height; and how it is turned. A block's cell lies in another corner after a turn, and its
/// middle does not.
fn middle(rules: &Rules<'_>, env: Environment, b: Block) -> Option<[i32; 3]> {
    let [w, _, depth] = rules.size(env, b).ok()?.map(i32::from);
    let [x, y, z] = b.cell.map(i32::from);
    Some([2 * x - w + 1, y, 2 * z + depth - 1])
}

/// Quarter turns around the corner of the grid. As a start block turns: from lower z to lower x.
fn turned([x, y, z]: [i32; 3], rotation: u8) -> [i32; 3] {
    (0..rotation % 4).fold([x, y, z], |[x, y, z], _| [z, y, -x])
}

/// Where a block of a game track is with this shift. `None`: outside the grid.
fn shifted(rules: &Rules<'_>, env: Environment, b: Block, s: Shift) -> Option<Block> {
    let [mx, y, mz] = turned(middle(rules, env, b)?, s.rotation);
    let turn = (b.turn + s.rotation) % 4;
    let there = Block { turn, ..b };
    let [w, _, depth] = rules.size(env, there).ok()?.map(i32::from);
    let [dx, dy, dz] = s.moved.map(i32::from);
    let cell = [
        (mx + 2 * dx + w - 1) / 2,
        y + dy,
        (mz + 2 * dz - depth + 1) / 2,
    ];
    let in_grid = |v: i32| u8::try_from(v).ok().filter(|v| *v < GRID_SIZE);
    let [x, y, z] = cell.map(in_grid);
    let cell = [x?, y?, z?];
    let reaches = i32::from(cell[0]) + 1 >= w && i32::from(cell[2]) + depth <= GRID_SIZE.into();
    reaches.then_some(Block { cell, ..there })
}

/// The blocks that a game track and what is left of a track have in common, with the shift that has the most.
fn in_common(
    rules: &Rules<'_>,
    env: Environment,
    left: &[(usize, Block)],
    game: &[Block],
) -> Option<(Shift, Same)> {
    let mut of_kind: HashMap<u8, Vec<[i32; 4]>> = HashMap::new();
    for (_, b) in left {
        if let Some([x, y, z]) = middle(rules, env, *b) {
            let all = of_kind.entry(b.id).or_default();
            all.push([x, y, z, b.turn.into()]);
        }
    }
    let mut votes: HashMap<Shift, usize> = HashMap::new();
    for b in game {
        let (Some(at), Some(same)) = (middle(rules, env, *b), of_kind.get(&b.id)) else {
            continue;
        };
        for rotation in 0..4 {
            let [x, y, z] = turned(at, rotation);
            let turn = i32::from((b.turn + rotation) % 4);
            for [mx, my, mz, _] in same.iter().filter(|s| s[3] == turn) {
                // Both are the middle of the same shape turned in the same way, so the difference is even.
                let moved = [(mx - x) / 2, my - y, (mz - z) / 2];
                let moved = moved.map(|v| i8::try_from(v).unwrap_or(i8::MAX));
                *votes.entry(Shift { rotation, moved }).or_default() += 1;
            }
        }
    }
    // Of as many votes the same one each time.
    let key = |(s, n): &(Shift, usize)| (*n, std::cmp::Reverse((s.rotation, s.moved)));
    let (shift, _) = votes.into_iter().max_by_key(key)?;
    let mut free: Vec<(usize, Block)> = left.to_vec();
    let mut same = Vec::new();
    for (n, b) in game.iter().enumerate() {
        let there = shifted(rules, env, *b, shift);
        let found = free.iter().position(|(_, l)| Some(*l) == there);
        if let Some(at) = found {
            same.push((free.swap_remove(at).0, n));
        }
    }
    same.sort_unstable();
    Some((shift, same))
}

/// Whether so many blocks in common with a track of the game are the game's.
fn is_the_games(in_common: usize, of: usize) -> bool {
    in_common >= SURELY || in_common >= OF_A_SMALL_ONE && 4 * in_common >= of
}

/// The blocks in common that lie just where the game has them.
fn as_the_game_has_it(left: &[(usize, Block)], game: &[Block]) -> Same {
    let mut free: Vec<(usize, Block)> = left.to_vec();
    let mut same = Vec::new();
    for (n, b) in game.iter().enumerate() {
        if let Some(at) = free.iter().position(|(_, l)| l == b) {
            same.push((free.swap_remove(at).0, n));
        }
    }
    same.sort_unstable();
    same
}

/// What of this track is the game's. **One's own blocks are compared as the game's block that they stand for:** a track of the game with hills on it is still laid out as the
/// game has it. `solves`: the puzzle that it is a solution of. Its blocks are the game's then, however few they are.
///
/// A track of the game with fewer than [`OF_A_SMALL_ONE`] blocks is found if all of it is there: there are three, and each is a puzzle. `begun_from`: what the track says
/// that it was begun from. **That is only a hint, and only makes it stricter:** of such a small one a pair of its blocks is enough then, and of all others it changes nothing.
pub fn find(
    rules: &Rules<'_>,
    layout: &Layout,
    games: &[GameTrack],
    solves: Option<TrackSource>,
    begun_from: Option<TrackSource>,
) -> Found {
    let env = layout.environment();
    let of_env = games.iter().filter(|g| g.layout.environment() == env);
    let games: Vec<(&GameTrack, Vec<Block>)> = of_env
        .map(|g| (g, g.layout.blocks().map(|(_, b)| b).collect()))
        .collect();
    let plain = layout.blocks().map(|(place, b)| (place, b.plain()));
    let mut left: Vec<(usize, Block)> = plain.collect();
    let mut parts: Vec<(Part, Same)> = Vec::new();
    // Each place with one of one's own is another one to drive on.
    let differs = |same: &Same, of: usize| {
        let wears =
            |(place, _): &&(usize, usize)| layout.get(*place).is_some_and(|b| b.own.is_some());
        layout.len() - same.len() + of - same.len() + same.iter().filter(wears).count()
    };
    let mut changed = None;
    if let Some((g, blocks)) = games.iter().find(|(g, _)| Some(g.source) == solves) {
        let same = as_the_game_has_it(&left, blocks);
        left.retain(|(place, _)| !same.iter().any(|(p, _)| p == place));
        changed = Some(differs(&same, blocks.len()));
        let shift = Shift {
            rotation: 0,
            moved: [0; 3],
        };
        let track = g.source;
        parts.extend((!same.is_empty()).then_some((Part { track, shift }, same)));
    }
    let mut are_small = false;
    loop {
        let mut best: Option<(&GameTrack, usize, Shift, Same)> = None;
        let is_it = |g: &GameTrack, common: usize, of: usize| match are_small {
            false => is_the_games(common, of),
            true if of >= OF_A_SMALL_ONE => false,
            true => common == of || common >= PAIR && Some(g.source) == begun_from,
        };
        for (g, blocks) in &games {
            let Some((shift, same)) = in_common(rules, env, &left, blocks) else {
                continue;
            };
            let is_better = best.as_ref().is_none_or(|b| same.len() > b.3.len());
            if is_better && is_it(g, same.len(), blocks.len()) {
                best = Some((g, blocks.len(), shift, same));
            }
        }
        if let Some((g, of, shift, same)) = best {
            left.retain(|(place, _)| !same.iter().any(|(p, _)| p == place));
            changed.get_or_insert_with(|| differs(&same, of));
            let track = g.source;
            parts.push((Part { track, shift }, same));
        } else if !are_small {
            are_small = true;
            continue;
        }
        // Of the small ones one is enough: a track has one start.
        if are_small || left.is_empty() {
            return Found { parts, changed };
        }
    }
}

/// The track without what is the game's. **Its own blocks are as the layout has them:** whoever gives it away has made them ready for that ([`Carried::to_give`]).
pub fn pack(layout: &Layout, found: &Found) -> Shared {
    let mut of: HashMap<usize, (usize, usize)> = HashMap::new();
    for (part, (_, same)) in found.parts.iter().enumerate() {
        of.extend(same.iter().map(|(place, n)| (*place, (part, *n))));
    }
    let mut rows: Vec<Row> = Vec::new();
    let own: Vec<Arc<Carried>> = layout
        .own()
        .into_iter()
        .map(|(o, _)| Arc::clone(o))
        .collect();
    let mut wears: Vec<Worn> = Vec::new();
    for (i, (place, b)) in layout.blocks().enumerate() {
        if let Some(of) = b
            .own
            .and_then(|key| own.iter().position(|o| o.key() == key))
        {
            match wears.last_mut() {
                Some(w) if w.of == of && w.first + w.len == i => w.len += 1,
                _ => wears.push(Worn {
                    first: i,
                    len: 1,
                    of,
                }),
            }
        }
        let Some(&(part, n)) = of.get(&place) else {
            rows.push(Row::Own(b.plain()));
            continue;
        };
        match rows.last_mut() {
            Some(Row::Run { of, first, len }) if *of == part && *first + *len == n => *len += 1,
            _ => rows.push(Row::Run {
                of: part,
                first: n,
                len: 1,
            }),
        }
    }
    Shared {
        environment: layout.environment(),
        from: found.parts.iter().map(|(p, _)| p.clone()).collect(),
        rows,
        own,
        wears,
    }
}

/// Puts a shared track together again with the tracks of this game. Nothing in it is trusted, and nothing is put right.
///
/// # Errors
/// Why it can't be. All that can be told without unpacking is told before that.
pub fn unpack(rules: &Rules<'_>, s: &Shared, games: &[GameTrack]) -> Result<Layout, NotWhole> {
    let env = s.environment;
    let mut from = Vec::with_capacity(s.from.len().min(MAX_BLOCKS));
    for p in &s.from {
        let name = p.track.name();
        let game = games.iter().find(|g| g.source == p.track);
        let game = game.ok_or_else(|| NotWhole::NoTrack(name.clone()))?;
        if game.layout.environment() != env {
            return Err(NotWhole::Elsewhere(name));
        }
        if p.shift.rotation > 3 {
            return Err(NotWhole::Turn(p.shift.rotation));
        }
        let blocks: Vec<Block> = game.layout.blocks().map(|(_, b)| b).collect();
        from.push((name, p.shift, blocks));
    }
    let mut count = 0usize;
    for r in &s.rows {
        let more = match r {
            Row::Own(_) => 1,
            Row::Run { of, first, len } => {
                let (name, _, blocks) = from.get(*of).ok_or(NotWhole::NoPart)?;
                let end = first.checked_add(*len);
                if *len == 0 || end.is_none_or(|end| end > blocks.len()) {
                    return Err(NotWhole::NoSuchBlocks(name.clone()));
                }
                *len
            }
        };
        count = count.saturating_add(more);
        if count > MAX_BLOCKS {
            return Err(NotWhole::TooMany);
        }
    }
    let worn = who_wears(s, count)?;
    let mut all = Vec::with_capacity(count);
    for r in &s.rows {
        match r {
            Row::Own(b) => all.push(b.plain()),
            Row::Run { of, first, len } => {
                let (name, shift, blocks) = &from[*of];
                for b in &blocks[*first..*first + *len] {
                    let there = shifted(rules, env, *b, *shift);
                    all.push(there.ok_or_else(|| NotWhole::Outside(name.clone()))?);
                }
            }
        }
    }
    // Before the layout puts them in the game's order.
    for (b, own) in all.iter_mut().zip(worn) {
        b.own = own;
    }
    // Not too many any more: one of them stands for another block than the one that it is worn by.
    Layout::with_own(env, &all, s.own.iter().cloned()).ok_or(NotWhole::Worn)
}

/// For each of so many blocks the one of one's own that stands there. Nobody writes a place twice, nor a block that stands nowhere.
fn who_wears(s: &Shared, count: usize) -> Result<Vec<Option<OwnKey>>, NotWhole> {
    let mut worn = vec![None; count];
    let mut is_used = vec![false; s.own.len()];
    for w in &s.wears {
        let own = s.own.get(w.of).ok_or(NotWhole::Worn)?;
        is_used[w.of] = true;
        let end = w.first.checked_add(w.len).filter(|_| w.len > 0);
        let places = end.and_then(|end| worn.get_mut(w.first..end));
        for place in places.ok_or(NotWhole::Worn)? {
            if place.replace(own.key()).is_some() {
                return Err(NotWhole::Worn);
            }
        }
    }
    is_used
        .iter()
        .all(|is| *is)
        .then_some(worn)
        .ok_or(NotWhole::Worn)
}

#[cfg(test)]
#[path = "shared_tests.rs"]
mod tests;
