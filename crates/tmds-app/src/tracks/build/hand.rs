//! What the builder's hand does, without a window: which block it holds, where that would stand, which open end is next, and what is seen of it under the
//! pointer.

use tmds_core::build::{Block, Cells, End, Layout, Offer, OwnKey, Puzzle};
use tmds_core::pieces::{EnvCatalog, Environment, Role};
use tmds_render::Camera;
use tmds_render::math::{cross, normalize, sub};
use tmds_session::Error;
use tmds_session::build::BlockKit;
use tmds_sim::{Buttons, Place, World};

use super::names::has_direction;

/// Cells in one direction.
const GRID: i32 = 20;
/// So many columns from where a block goes on from the end it still snaps to it.
const SNAPS: i32 = 2;

/// Which block: one of the game, or one of somebody's own that is made from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct What {
    pub id: u8,
    pub own: Option<OwnKey>,
}

/// The game's.
impl From<u8> for What {
    fn from(id: u8) -> Self {
        Self { id, own: None }
    }
}

impl What {
    pub fn of(b: Block) -> Self {
        Self {
            id: b.id,
            own: b.own,
        }
    }
}

/// A block in the hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hand {
    pub id: u8,
    /// The one of somebody's own that it is.
    pub own: Option<OwnKey>,
    /// The one that it was until the track got another one in its place: undo brings that back.
    pub was: Option<OwnKey>,
    /// Quarter turns, where it stands freely.
    pub turn: u8,
    /// Which of the ways to go on from the end.
    pub way: usize,
    /// Somebody has picked it. Else it is only the first that fits, and the next one takes its place.
    pub is_picked: bool,
    /// It is there because somebody has clicked on its picture: another click there puts it back.
    pub is_theirs: bool,
    /// Somebody has chosen the height, or turned it so that it does not go on: it stands freely then, wherever the end is.
    pub is_free: bool,
    /// Shift is held: it does not snap for now, whatever fits.
    pub is_loose: bool,
    /// Somebody has turned it where no road goes on: over another block it is not turned for them.
    pub is_turned: bool,
    /// It was asked for as what the road still needs: it goes to the end of the road, wherever the pointer is.
    pub is_wanted: bool,
    /// It is no new one: it was picked up here. The track has it until it is put somewhere else, so nothing is lost on the way.
    pub from: Option<Block>,
}

impl Hand {
    pub fn new(id: u8, is_picked: bool) -> Self {
        Self {
            id,
            own: None,
            was: None,
            turn: 0,
            way: 0,
            is_picked,
            is_theirs: false,
            is_free: false,
            is_loose: false,
            is_turned: false,
            is_wanted: false,
            from: None,
        }
    }

    /// One that stands there, picked up as it stands.
    pub fn picked_up(b: Block) -> Self {
        Self {
            own: b.own,
            turn: b.turn,
            is_free: true,
            is_turned: true,
            from: Some(b),
            ..Self::new(b.id, true)
        }
    }

    pub fn what(&self) -> What {
        What {
            id: self.id,
            own: self.own,
        }
    }
}

/// The place of a block in the track's list.
pub fn place_of(layout: &Layout, b: Block) -> Option<usize> {
    layout.blocks().find(|(_, x)| *x == b).map(|(p, _)| p)
}

/// Where a car can be put down on a block, and which way it looks: first at that end of its road from which it drives away from whoever looks at it, then at the others.
/// `ahead`: x and z of where they look. With each the height of the road there, `None` for a block without one.
pub fn from_here(
    kit: &BlockKit,
    env: Environment,
    b: Block,
    ahead: [f32; 2],
) -> Vec<(Place, Option<f32>)> {
    let Some(alone) = Layout::from_blocks(env, &[b]) else {
        return Vec::new();
    };
    let mut ends = kit.ends(&alone).unwrap_or_default();
    // Also those that lead out of the building area.
    ends.extend(kit.dead_ends(&alone));
    let along = |d: [i32; 2]| d[0] as f32 * ahead[0] + d[1] as f32 * ahead[1];
    let into = |e: &End| e.onwards().map(|v| -v);
    ends.sort_by(|a, b| along(into(b)).total_cmp(&along(into(a))));
    // As a start block that is turned so: 0 leads to lower z.
    const WAYS: [[i32; 2]; 4] = [[0, -1], [-1, 0], [0, 1], [1, 0]];
    let turn = |d: [i32; 2]| WAYS.iter().position(|w| *w == d).unwrap_or(0) as u8;
    let mut all = Vec::new();
    for e in &ends {
        // The middle of its cell need not be on the road, and that need not be in the row of the block: the next cells and rows are tried as well.
        let high = e.at()[1];
        let row = (high / 8.0).floor() as i32;
        for step in 0..2 {
            let on = into(e).map(|v| v * step);
            for row in [row, row + 1, row - 1] {
                let cell = [
                    i32::from(e.cell[0]) + on[0],
                    row,
                    i32::from(e.cell[2]) + on[1],
                ];
                if cell.iter().all(|c| (0..GRID).contains(c)) {
                    let cell = cell.map(|c| c as u8);
                    let turn = turn(into(e));
                    all.push((Place { cell, turn }, Some(high)));
                }
            }
        }
    }
    if ends.is_empty() {
        let way = WAYS.into_iter();
        let way = way.max_by(|a, b| along(*a).total_cmp(&along(*b)));
        let turn = turn(way.unwrap_or([0, -1]));
        let cells = kit.rules().footprint(env, b).unwrap_or_default();
        let cell = cells.get(cells.len() / 2).copied().unwrap_or(b.cell);
        all.push((Place { cell, turn }, None));
    }
    all
}

/// The first of these places where the car really stands on the road of this block, tried with the simulation.
pub fn stands_there(world: &World, b: Block, all: &[(Place, Option<f32>)]) -> Option<Place> {
    /// So far the road can rise or fall from its end to the middle of the cell (u): steep ones go up by a row.
    const NEAR: f32 = 9.0;
    let is_on_it = |(place, high): &&(Place, Option<f32>)| {
        let Some(high) = high else { return true };
        let state = world.clone().from_here(*place).start(Buttons::NONE);
        let y = state.race.shown.position[1] as f32 / 4096.0;
        let is_this = |p: u8| world.track.pieces[usize::from(p)].id == b.id;
        let [x, _, z] = place.cell.map(i32::from);
        let row = (y / 8.0 + 0.1).floor() as i32;
        let mut rows = [row, row - 1, row + 1].into_iter();
        let is_its = rows.any(|r| world.track.piece_at(x, r, z).is_some_and(is_this));
        // On a steep slope it is still in the air: it is put down level, and settles after that.
        (y - high).abs() < NEAR && is_its
    };
    all.iter().find(is_on_it).map(|(p, _)| *p)
}

/// Where the block in the hand would stand, and what comes of it.
pub struct Seen {
    pub block: Block,
    /// It goes on from the end.
    pub snaps: bool,
    /// The track with it, and what has to go for it; or why it can't be.
    pub result: Result<(Layout, Vec<Block>), Error>,
}

/// The cell of a block whose middle is to be over a column.
pub fn around(
    kit: &BlockKit,
    layout: &Layout,
    hand: &Hand,
    [x, z]: [i32; 2],
    row: u8,
) -> Option<Block> {
    let catalog = &kit.library().catalog;
    let piece = catalog.env(layout.environment()).pieces.get(&hand.id)?;
    let [w, _, depth] = catalog.shape(piece)?.rotated_size(hand.turn).map(i32::from);
    // It reaches from its cell to lower x and higher z. At the edge it stays inside.
    let x = (x + w / 2).clamp(w - 1, GRID - 1);
    let z = (z - (depth - 1) / 2).clamp(0, GRID - depth);
    let (low, _) = kit.rules().rows(layout.environment(), hand.id).ok()?;
    Some(Block {
        id: hand.id,
        cell: [u8::try_from(x).ok()?, row.max(low), u8::try_from(z).ok()?],
        turn: hand.turn,
        own: None,
    })
}

/// The block in the hand in place of the one in this column, turned so that the road goes through it. `None` if it doesn't, or if somebody has turned or
/// raised it by hand.
fn instead(kit: &BlockKit, layout: &Layout, hand: &Hand, [x, z]: [i32; 2]) -> Option<Block> {
    if hand.is_free || hand.is_turned {
        return None;
    }
    let cells = kit.rules().cells(layout).ok()?;
    let column = [u8::try_from(x).ok()?, u8::try_from(z).ok()?];
    let mut rows = (0..GRID as u8).rev();
    let place = rows.find_map(|y| cells.get([column[0], y, column[1]]))?;
    let old = layout.get(place)?;
    let mut without = layout.clone();
    without.take(place);
    let has = kit.rules().footprint(layout.environment(), old).ok()?;
    let into_it = |e: &End| {
        let on = e.onwards();
        let to = [i32::from(e.cell[0]) + on[0], i32::from(e.cell[2]) + on[1]];
        has.iter().any(|c| [i32::from(c[0]), i32::from(c[2])] == to)
    };
    let ends = kit.ends(&without)?;
    ends.iter().filter(|e| into_it(e)).find_map(|e| {
        let all = kit.offers(&without, e)?;
        let ways = &all.iter().find(|o| o.id == hand.id)?.ways;
        // Only what fills the same cells: whatever is beside it stays.
        let same = |b: &&Block| {
            let own = kit.rules().footprint(layout.environment(), **b);
            own.is_ok_and(|own| own.len() == has.len() && own.iter().all(|c| has.contains(c)))
        };
        ways.iter().find(same).copied()
    })
}

/// `layout`: has the block of one's own that is in the hand. `puzzle`: the one that the track is to solve, whose rules hold as well. `over`: the column under the pointer; `None` while it is elsewhere, or on a phone
/// before the first tap.
pub fn see(
    (kit, puzzle): (&BlockKit, Option<&Puzzle>),
    layout: &Layout,
    hand: &Hand,
    end: Option<&End>,
    offers: &[Offer],
    over: Option<[i32; 2]>,
    row: u8,
) -> Option<Seen> {
    let ways = offers.iter().find(|o| o.id == hand.id).map(|o| &o.ways);
    let near = |b: Block, [x, z]: [i32; 2]| {
        let cells = kit.rules().footprint(layout.environment(), b);
        let away = |c: &[u8; 3]| (x - i32::from(c[0])).abs().max((z - i32::from(c[2])).abs());
        cells.is_ok_and(|all| all.iter().any(|c| away(c) <= SNAPS))
    };
    let env = layout.environment();
    // A hill can be steeper on one side.
    let is_one_way = hand.own.is_some() || has_direction(kit.library().catalog.env(env), hand.id);
    // Whoever has turned or raised it has it back on the road as soon as it is there as the road goes.
    let is_as_it_goes = |b: &Block| {
        let turned = Block {
            turn: hand.turn,
            ..*b
        };
        let is_turned_so = b.turn == hand.turn || !is_one_way && kit.is_alike(env, *b, turned);
        b.cell[1] == row && is_turned_so
    };
    let near_or_wanted = |b: &Block| hand.is_wanted || over.is_none_or(|o| near(*b, o));
    // What is being moved goes on from no end: least of all from its own.
    let end = end.filter(|_| hand.from.is_none());
    let way = end
        .and(ways)
        .filter(|_| !hand.is_loose)
        .and_then(|ways| match hand.is_free {
            true => ways.iter().find(|b| is_as_it_goes(b) && near_or_wanted(b)),
            false => ways
                .get(hand.way % ways.len().max(1))
                .filter(|b| near_or_wanted(b)),
        });
    let (block, snaps) = match way {
        Some(way) => (*way, true),
        None => {
            let free = around(kit, layout, hand, over?, row)?;
            (instead(kit, layout, hand, over?).unwrap_or(free), false)
        }
    };
    // It fits as the game's block does, from which it is made.
    let block = Block {
        own: hand.own,
        ..block
    };
    // Where it was it can always stay. In two tracks of the game a block stands on the ground that the editor only lets stand above it.
    if let Some(from) = hand.from {
        let is_there =
            (block.cell[0], block.cell[2], block.turn) == (from.cell[0], from.cell[2], from.turn);
        if is_there && row == from.cell[1] {
            return Some(Seen {
                block: from,
                snaps: false,
                result: Ok((layout.clone(), Vec::new())),
            });
        }
    }
    Some(Seen {
        block,
        snaps,
        result: kit
            .put_in(
                puzzle,
                layout,
                block,
                hand.from.and_then(|b| place_of(layout, b)),
                true,
            )
            .and_then(|(new, gone)| kit.has_room_for(&new).map(|()| (new, gone))),
    })
}

/// The open end to go on from after a block has been put down: one of its own, the straightest; or if it has none, none, unless the track has others,
/// of which the nearest is taken.
pub fn next_end(ends: &[End], layout: &Layout, block: Block, from: Option<&End>) -> Option<End> {
    let place = layout.blocks().find(|(_, b)| *b == block).map(|(p, _)| p);
    let own = ends.iter().filter(|e| Some(e.place) == place);
    let came = from.map(|e| (e.onwards(), e.at()));
    let straight = |e: &&End| {
        let Some((on, _)) = came else { return 0 };
        let to = e.onwards();
        // As it came, to a side, back.
        -(on[0] * to[0] + on[1] * to[1])
    };
    let own = own.min_by_key(straight);
    let middle = block.cell.map(f32::from);
    let away = |e: &&End| {
        let d = [0, 1, 2].map(|i| f32::from(e.cell[i]) - middle[i]);
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
    };
    let nearest = || ends.iter().min_by(|a, b| away(a).total_cmp(&away(b)));
    own.or_else(nearest).copied()
}

/// What is in the hand at another end: what somebody has picked stays as long as it fits, unless a track needs it once; else the first that fits.
///
/// `is_plain`: whether a block is just road. The first in the hand is the most likely of those: a first click then shows what going on means, better than
/// a boost does.
pub fn next_hand(
    now: Option<Hand>,
    offers: &[Offer],
    cat: &EnvCatalog,
    is_plain: impl Fn(u8) -> bool,
) -> Option<Hand> {
    let is_once = |id: u8| {
        let roles = cat.roles_of(id);
        roles.iter().any(|r| *r != Role::Checkpoint)
    };
    let fits = |h: &Hand| offers.iter().any(|o| o.id == h.id);
    let stays = now.filter(|h| h.is_picked && fits(h) && !is_once(h.id));
    let plain = offers.iter().find(|o| is_plain(o.id));
    let first = plain.or(offers.first()).map(|o| Hand::new(o.id, false));
    stays
        .map(|h| Hand {
            way: 0,
            is_free: false,
            is_turned: false,
            is_wanted: false,
            ..h
        })
        .or(first)
}

/// The view's camera, for points under the pointer and on the screen.
pub struct Eye {
    at: [f32; 3],
    ahead: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    /// Half the height and half the width of what is seen one unit ahead.
    half: [f32; 2],
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Eye {
    pub fn new(c: &Camera, aspect: f32) -> Self {
        let ahead = normalize(sub(c.target, c.eye));
        let right = normalize(cross(ahead, c.up));
        let tall = (c.fov_y * 0.5).tan();
        Self {
            at: c.eye,
            ahead,
            right,
            up: cross(right, ahead),
            half: [tall, tall * aspect],
        }
    }

    /// Where a point is in the view: -1 to 1 from left to right and from top to bottom. `None`: behind the eye.
    pub fn see(&self, p: [f32; 3]) -> Option<[f32; 2]> {
        let d = sub(p, self.at);
        let far = dot(d, self.ahead);
        (far > 0.5).then(|| {
            let x = dot(d, self.right) / (far * self.half[1]);
            let y = -dot(d, self.up) / (far * self.half[0]);
            [x, y]
        })
    }

    /// The direction of a point of the view, measured as [`Eye::see`] tells it.
    fn ray(&self, [x, y]: [f32; 2]) -> [f32; 3] {
        let (x, y) = (x * self.half[1], -y * self.half[0]);
        std::array::from_fn(|i| self.ahead[i] + self.right[i] * x + self.up[i] * y)
    }

    /// The x and z under a point of the view, at a height.
    pub fn ground(&self, at: [f32; 2], height: f32) -> Option<[f32; 2]> {
        let d = self.ray(at);
        let t = (height - self.at[1]) / d[1];
        let is_ahead = t.is_finite() && t > 0.0;
        is_ahead.then(|| [0, 2].map(|i| self.at[i] + d[i] * t))
    }

    /// The column under a point of the view, at the height of a row. `None`: it is in the sky, or too far beside the grid.
    pub fn column(&self, at: [f32; 2], row: u8) -> Option<[i32; 2]> {
        let [x, z] = self.ground(at, f32::from(row) * 8.0)?;
        let (x, z) = ((x / 32.0).round(), (z / 32.0).round());
        let near = |v: f32| (-4.0..GRID as f32 + 4.0).contains(&v);
        (near(x) && near(z)).then_some([x as i32, z as i32])
    }

    /// The block under a point of the view: the first whose cells the line from the eye enters.
    pub fn block(&self, at: [f32; 2], cells: &Cells) -> Option<usize> {
        self.passes(at, cells).next().map(|(_, place)| place)
    }

    /// The same for a finger. A cell is higher than the road in it, so from a low angle the line enters the one in front of a flat block first: of those in
    /// the same row it is the one whose middle is nearest.
    pub fn block_for_a_finger(&self, at: [f32; 2], cells: &Cells) -> Option<usize> {
        let mut all = self.passes(at, cells).peekable();
        let row = all.peek()?.0[1];
        let away = |c: [u8; 3]| {
            let [x, y, z] = c.map(f32::from);
            let middle = self.see([x * 32.0, y * 8.0 + 0.4, z * 32.0]);
            middle.map_or(f32::MAX, |[x, y]| {
                ((x - at[0]) * self.half[1]).hypot((y - at[1]) * self.half[0])
            })
        };
        let in_row = all.filter(|(c, _)| c[1] == row);
        let near = in_row.min_by(|a, b| away(a.0).total_cmp(&away(b.0)));
        near.map(|(_, place)| place)
    }

    /// The cells with a block that the line from the eye goes through, from near to far, and which block it is.
    fn passes<'a>(
        &self,
        at: [f32; 2],
        cells: &'a Cells,
    ) -> impl Iterator<Item = ([u8; 3], usize)> + use<'a> {
        let from = self.at;
        let d = self.ray(at);
        // Small steps are quick enough for one click, and miss nothing that a person would aim at.
        const STEP: f32 = 1.0;
        let long = dot(d, d).sqrt().max(1e-6);
        (0..3000).filter_map(move |i| {
            let t = i as f32 * STEP / long;
            let p: [f32; 3] = std::array::from_fn(|k| from[k] + d[k] * t);
            let cell = [
                (p[0] / 32.0).round(),
                (p[1] / 8.0).floor(),
                (p[2] / 32.0).round(),
            ];
            let inside = cell.iter().all(|v| (0.0..GRID as f32).contains(v));
            let cell = cell.map(|v| v as u8);
            let place = inside.then(|| cells.get(cell)).flatten()?;
            Some((cell, place))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tmds_core::pieces::Environment;
    use tmds_session::build::made_up;

    fn start() -> (BlockKit, Layout) {
        let kit = made_up::kit();
        let mut l = Layout::new(Environment::Stadium);
        l.put(Block {
            id: 4,
            cell: [8, 0, 12],
            turn: 0,
            own: None,
        });
        (kit, l)
    }

    /// The end towards lower z, where the game's own new track goes on.
    fn on(kit: &BlockKit, l: &Layout, side: u8) -> End {
        let ends = kit.ends(l).expect("known");
        *ends.iter().find(|e| e.side == side).expect("an end")
    }

    #[test]
    fn a_block_snaps_to_the_end_and_lets_go() {
        let (kit, l) = start();
        let end = on(&kit, &l, 2);
        let offers = kit.offers(&l, &end).expect("known");
        let hand = Hand::new(1, false);
        let see = |h: &Hand, over, row| {
            let seen = see((&kit, None), &l, h, Some(&end), &offers, over, row);
            seen.map(|s| (s.block, s.snaps))
        };
        let next = Block {
            id: 1,
            cell: [8, 0, 11],
            turn: 0,
            own: None,
        };
        // Also while the pointer is over the list.
        assert_eq!(see(&hand, None, 0), Some((next, true)));
        assert_eq!(see(&hand, Some([9, 10]), 3), Some((next, true)));
        let far = see(&hand, Some([15, 3]), 3).expect("somewhere");
        assert_eq!((far.0.cell, far.1), ([15, 3, 3], false));
        // Who chooses the height wants it there.
        let free = Hand {
            is_free: true,
            ..hand
        };
        let there = see(&free, Some([8, 11]), 2).expect("somewhere");
        assert_eq!((there.0.cell, there.1), ([8, 2, 11], false));
        assert_eq!(see(&free, None, 2), None, "nobody knows where");
        // Another way round, and back to the first.
        let turned = see(&Hand { way: 1, ..hand }, None, 0).expect("a way");
        assert_eq!((turned.0.cell, turned.0.turn), ([8, 0, 11], 2));
        assert_eq!(see(&Hand { way: 2, ..hand }, None, 0), Some((next, true)));
        // At the edge it stays inside.
        let edge = see(&free, Some([25, -3]), 0).expect("somewhere");
        assert_eq!(edge.0.cell, [19, 0, 0]);
    }

    #[test]
    fn the_road_goes_on_where_it_goes_straight() {
        let (kit, mut l) = start();
        let from = on(&kit, &l, 2);
        let put = |l: &mut Layout, id, z| {
            let b = Block {
                id,
                cell: [8, 0, z],
                turn: 0,
                own: None,
            };
            l.put(b);
            b
        };
        let b = put(&mut l, 1, 11);
        let ends = kit.ends(&l).expect("known");
        let next = next_end(&ends, &l, b, Some(&from)).expect("an end");
        assert_eq!((next.cell, next.side), ([8, 0, 11], 2));
        // One that closes the last gap leaves the nearest of the others.
        let far = put(&mut l, 1, 9);
        let gap = put(&mut l, 1, 10);
        let ends = kit.ends(&l).expect("known");
        let next = next_end(&ends, &l, gap, Some(&next)).expect("an end");
        assert_eq!((next.cell, next.side), (far.cell, 2));
        assert_eq!(next_end(&[], &l, gap, None), None);
    }

    #[test]
    fn what_was_picked_stays_in_the_hand() {
        let (kit, l) = start();
        let offers = kit.offers(&l, &on(&kit, &l, 2)).expect("known");
        let cat = kit.library().catalog.env(Environment::Stadium);
        let first = offers[0].id;
        let next =
            |h: Option<Hand>| next_hand(h, &offers, cat, |_| false).map(|h| (h.id, h.is_picked));
        assert_eq!(next(None), Some((first, false)));
        assert_eq!(next(Some(Hand::new(2, false))), Some((first, false)));
        assert_eq!(next(Some(Hand::new(2, true))), Some((2, true)));
        // Nobody wants a second finish, but another checkpoint perhaps.
        assert_eq!(next(Some(Hand::new(7, true))), Some((first, false)));
        assert_eq!(next(Some(Hand::new(0x18, true))), Some((0x18, true)));
        assert_eq!(next_hand(None, &[], cat, |_| true), None);
        let second = offers[1].id;
        let plain = next_hand(None, &offers, cat, |id| id == second);
        assert_eq!(plain.map(|h| h.id), Some(second));
    }

    #[test]
    fn a_point_of_the_view_is_a_place_on_the_ground() {
        let c = Camera {
            eye: [256.0, 200.0, 600.0],
            target: [256.0, 0.0, 384.0],
            up: [0.0, 1.0, 0.0],
            fov_y: 0.8,
            near: 1.0,
            far: 5000.0,
        };
        let eye = Eye::new(&c, 1.5);
        assert_eq!(eye.column([0.0, 0.0], 0), Some([8, 12]));
        // There and back, for places all over the view.
        for x in [-0.9, -0.3, 0.4, 0.8] {
            for y in [-0.5, 0.0, 0.7] {
                let d = eye.ray([x, y]);
                let p = std::array::from_fn(|i| eye.at[i] + d[i] * 150.0);
                let [a, b] = eye.see(p).expect("ahead");
                assert!((a - x).abs() < 1e-3 && (b - y).abs() < 1e-3, "{a} {b}");
            }
        }
        assert_eq!(eye.see([256.0, 200.0, 900.0]), None, "behind");
        let (kit, l) = start();
        let cells = kit.rules().cells(&l).expect("whole");
        assert_eq!(eye.block([0.0, 0.0], &cells), Some(0));
        assert_eq!(eye.block([0.9, 0.0], &cells), None);
    }

    /// From a low angle, as the builder looks along a road.
    #[test]
    fn a_finger_gets_the_block_that_it_is_on() {
        let (kit, mut l) = start();
        for z in (2..12).rev() {
            l.put(Block {
                id: 1,
                cell: [8, 0, z],
                turn: 0,
                own: None,
            });
        }
        let cells = kit.rules().cells(&l).expect("whole");
        let c = Camera {
            eye: [256.0, 110.0, 500.0],
            target: [256.0, 0.0, 320.0],
            up: [0.0, 1.0, 0.0],
            fov_y: 0.8,
            near: 1.0,
            far: 5000.0,
        };
        let eye = Eye::new(&c, 1.0);
        for (place, b) in l.blocks() {
            let [x, _, z] = b.cell.map(f32::from);
            let at = eye.see([x * 32.0, 0.4, z * 32.0]).expect("ahead");
            assert_eq!(eye.block_for_a_finger(at, &cells), Some(place), "{b:?}");
        }
        assert_eq!(eye.block_for_a_finger([0.9, 0.0], &cells), None);
    }
}
