//! What is seen of a block against what is driven on (`docs/studio/own-blocks.md` 5.2): where a car floats or sinks in, where it drives on nothing that can be seen, where a road that is seen has
//! no ground, and where it bumps into a wall that nobody sees. None of it is forbidden.
//!
//! Both are looked at on a net of points, half a metre apart, seen from above. Whoever has the look hands over its triangles: nothing here opens a model.

use std::collections::{HashMap, HashSet};

use crate::hzc::{Hzc, SurfaceType};

use super::check::{
    CELL, Corners, Finding, Footprint, ONE, Place, STEP, covered, distance, faces_up, triangles_of,
};

/// Less than this between the two is not said. **Measured** with the next one: of the game's 470 forms 363 have nothing to say then, and the others are mostly signs, rocks and gates.
const APART: i32 = ONE / 2;
/// Smaller places are not said: so many points of the net, four to a square metre.
const LEAST: usize = 32;
/// Farther than this above or below what is driven on is something else, and not the road at another height.
const SAME_ROAD: i32 = 4 * ONE;
/// Steeper than this, and it is a wall: less than half of its length seen from above.
const STEEP: f64 = 0.5;
/// So near to what is driven on something has to be seen, whichever way it faces, and the other way round. Else there is nothing.
const NEAR: i32 = ONE;
/// A wall counts from so far above the ground beside it, and up to so far: below, a wheel climbs it, and above, no car hits it.
const HIT: std::ops::RangeInclusive<i32> = ONE / 4..=3 * ONE;
/// A road that goes on is no higher or lower than this at the next point of the net.
const STAIR: i32 = ONE / 2;
/// Heights that are kept at one point.
const HEIGHTS: usize = 12;
/// How much work a look may be: with a file from anywhere every triangle can lie over the whole block.
const MOST_WORK: usize = 60_000_000;

/// A stretch of the block where the two do not agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    /// In how many places.
    pub count: usize,
    /// The largest of them, in square metres.
    pub area: i32,
    /// How far the two are apart at most: raw. 0 where one of them is not there at all.
    pub by: i32,
    /// Where that is, or the middle of the largest one: on what is driven on, or on what is seen where nothing is driven on.
    pub at: Place,
}

/// In what the two do not agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Floats,
    SinksIn,
    UnseenGround,
    NoGround,
    UnseenWall,
}

/// What there is to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Beside {
    /// What is driven on is above what is seen.
    pub floats: Option<Spot>,
    /// Below it.
    pub sinks: Option<Spot>,
    /// Driven on, and nothing can be seen there.
    pub unseen: Option<Spot>,
    /// The road that is seen goes on, and there is nothing to drive on.
    pub no_ground: Option<Spot>,
    /// Driven against, and nothing can be seen there.
    pub unseen_wall: Option<Spot>,
}

impl Beside {
    /// `games`: the game's own block, of which nobody has to be told what is wrong with it. What it has at the same place, and not less of it, is left out.
    pub fn findings(&self, games: Option<&Self>) -> Vec<Finding> {
        let all = |b: &Self| {
            [
                (How::Floats, b.floats),
                (How::SinksIn, b.sinks),
                (How::UnseenGround, b.unseen),
                (How::NoGround, b.no_ground),
                (How::UnseenWall, b.unseen_wall),
            ]
        };
        let theirs = games.map(all);
        let mut out = Vec::new();
        for (i, (how, spot)) in all(self).into_iter().enumerate() {
            let Some(spot) = spot else { continue };
            let there = theirs.and_then(|t| t[i].1);
            if !there.is_some_and(|t| spot.is_no_more_than(&t)) {
                out.push(Finding::NotAsSeen(how, spot));
            }
        }
        out
    }
}

impl Spot {
    /// A look that went through another program is no longer the same to the last bit.
    fn is_no_more_than(&self, other: &Self) -> bool {
        let is_near = (0..3).all(|k| (self.at[k].abs_diff(other.at[k])) <= 2 * ONE as u32);
        is_near
            && self.count <= other.count + 1
            && self.area <= other.area + other.area / 10 + 2
            && self.by <= other.by + ONE / 10
    }
}

/// The points of the net.
struct Net {
    from: [i32; 2],
    n: [usize; 2],
    /// Points outside of the block's cells.
    is_free: Vec<bool>,
}

impl Net {
    fn new(on: &Footprint) -> Option<Self> {
        let along = |k: usize| on.corners().map(move |c| c[k]);
        let from = [along(0).min()?, along(1).min()?];
        let n = [0, 1].map(|k| {
            let most = along(k).max().unwrap_or(from[k]);
            ((most - from[k] + CELL) / STEP) as usize
        });
        let mut is_free = vec![true; n[0] * n[1]];
        let wide = (CELL / STEP) as usize;
        for c in on.corners() {
            let [x0, z0] = [0, 1].map(|k| ((c[k] - from[k]) / STEP) as usize);
            for x in x0..x0 + wide {
                is_free[x * n[1] + z0..][..wide].fill(false);
            }
        }
        Some(Self { from, n, is_free })
    }

    /// In the middle of its square, so that none is on the border of a cell.
    fn at(&self, i: usize) -> [i32; 2] {
        let [x, z] = [i / self.n[1], i % self.n[1]];
        [
            self.from[0] + x as i32 * STEP + STEP / 2,
            self.from[1] + z as i32 * STEP + STEP / 2,
        ]
    }

    /// The one whose square this is in.
    fn point(&self, p: [i32; 2]) -> Option<usize> {
        let of = |k: usize| {
            let i = usize::try_from((p[k] - self.from[k]).div_euclid(STEP)).ok()?;
            (i < self.n[k]).then_some(i)
        };
        Some(of(0)? * self.n[1] + of(1)?)
    }

    fn beside(&self, i: usize) -> impl Iterator<Item = usize> + use<> {
        let [nx, nz] = self.n;
        let (x, z) = (i / nz, i % nz);
        [
            (x > 0).then(|| i.wrapping_sub(nz)),
            (x + 1 < nx).then(|| i + nz),
            (z > 0).then(|| i.wrapping_sub(1)),
            (z + 1 < nz).then(|| i + 1),
        ]
        .into_iter()
        .flatten()
    }

    /// Goes through all points under a triangle that faces up, with its height there. `None`: too much work.
    fn under(&self, t: &Corners, work: &mut usize, mut see: impl FnMut(usize, i32)) -> Option<()> {
        let [nx, nz] = self.n;
        let row = |x: i32| (i64::from(x) - i64::from(self.from[0])).div_euclid(STEP.into());
        let low = row(t.iter().map(|c| c[0]).min()?).clamp(0, nx as i64) as usize;
        let high = (row(t.iter().map(|c| c[0]).max()?) + 1).clamp(0, nx as i64) as usize;
        // The plane: y = a.y + (x - a.x) * by[0] + (z - a.z) * by[1].
        let way = |p: &Place, k: usize| f64::from(p[k]) - f64::from(t[0][k]);
        let (b, c) = (&t[1], &t[2]);
        let whole = way(b, 0) * way(c, 2) - way(b, 2) * way(c, 0);
        let by = [
            (way(b, 1) * way(c, 2) - way(b, 2) * way(c, 1)) / whole,
            (way(b, 0) * way(c, 1) - way(b, 1) * way(c, 0)) / whole,
        ];
        *work = work.checked_sub(high.saturating_sub(low))?;
        for x in low..high {
            let first = self.at(x * nz);
            let Some(r) = covered(t, first[0], first[1], nz) else {
                continue;
            };
            *work = work.checked_sub(r.len())?;
            for z in r {
                let i = x * nz + z;
                let [px, pz] = self.at(i);
                let y = f64::from(t[0][1])
                    + (f64::from(px) - f64::from(t[0][0])) * by[0]
                    + (f64::from(pz) - f64::from(t[0][2])) * by[1];
                see(i, y.round() as i32);
            }
        }
        Some(())
    }

    /// The places of these points that hang together: how many are large enough, and the largest.
    fn spot(&self, points: &HashMap<usize, (i32, i32)>) -> Option<Spot> {
        let mut left: Vec<usize> = points.keys().copied().collect();
        left.sort_unstable();
        let mut seen: HashSet<usize> = HashSet::new();
        let (mut count, mut largest, mut worst) = (0, 0, None);
        for start in left {
            if !seen.insert(start) {
                continue;
            }
            let (mut open, mut all) = (vec![start], Vec::new());
            while let Some(i) = open.pop() {
                all.push(i);
                for j in self.beside(i) {
                    if points.contains_key(&j) && seen.insert(j) {
                        open.push(j);
                    }
                }
            }
            if all.len() < LEAST {
                continue;
            }
            count += 1;
            // The farthest apart, and of several the one in the middle of the place.
            let middle = [0, 1].map(|k| {
                let sum: i64 = all.iter().map(|i| i64::from(self.at(*i)[k])).sum();
                sum / all.len() as i64
            });
            let off = |i: usize| -> i64 {
                let at = self.at(i);
                (0..2).map(|k| (i64::from(at[k]) - middle[k]).abs()).sum()
            };
            let here = all.iter().map(|i| (points[i].0, -off(*i), *i)).max()?;
            let here = (here.0, all.len(), here.2);
            if worst.is_none_or(|w| here > w) {
                worst = Some(here);
            }
            largest = largest.max(all.len());
        }
        let (by, _, i) = worst?;
        let [x, z] = self.at(i);
        Some(Spot {
            count,
            area: (largest as i32 + 3) / 4,
            by,
            at: [x, points[&i].1, z],
        })
    }
}

/// How much of its length is seen from above: 1 for what is level, 0 for what stands upright.
fn level(t: &Corners) -> f64 {
    let way = |p: &Place, k: usize| f64::from(p[k]) - f64::from(t[0][k]);
    let (b, c) = (&t[1], &t[2]);
    let n = [
        way(b, 1) * way(c, 2) - way(b, 2) * way(c, 1),
        way(b, 2) * way(c, 0) - way(b, 0) * way(c, 2),
        way(b, 0) * way(c, 1) - way(b, 1) * way(c, 0),
    ];
    let long = n.iter().map(|v| v * v).sum::<f64>().sqrt();
    if long > 0.0 { n[1].abs() / long } else { 0.0 }
}

/// Heights at each point of the net.
fn heights(net: &Net, all: &[Corners], work: &mut usize) -> Option<Vec<Vec<i32>>> {
    let mut out = vec![Vec::new(); net.is_free.len()];
    for t in all.iter().filter(|t| faces_up(t) > 0 && level(t) >= STEEP) {
        net.under(t, work, |i, y| {
            let there: &mut Vec<i32> = &mut out[i];
            // Two triangles meet here, or a second face lies on the first.
            let is_new = there.iter().all(|h| (h - y).abs() > ONE / 100);
            if is_new && there.len() < HEIGHTS && !net.is_free[i] {
                there.push(y);
            }
        })?;
    }
    Some(out)
}

/// Triangles by where they are, to find those near to a place.
struct Lots<'a> {
    all: &'a [Corners],
    by: HashMap<[i32; 3], Vec<usize>>,
}

impl<'a> Lots<'a> {
    /// The side of a lot.
    const SIDE: i32 = 4 * ONE;

    fn lot(p: Place) -> [i32; 3] {
        p.map(|v| v.div_euclid(Self::SIDE))
    }

    /// Of `all` those that can be near to a corner of `around`, or between two of them.
    fn new(all: &'a [Corners], around: &[Corners], work: &mut usize) -> Option<Self> {
        let mut by: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
        let reach = |of: &[Corners], k: usize| {
            let all = of.iter().flatten().map(|c| c[k]);
            Some((all.clone().min()?, all.max()?))
        };
        let Some(ends) = (0..3).map(|k| reach(around, k)).collect::<Option<Vec<_>>>() else {
            return Some(Self { all, by });
        };
        for (n, t) in all.iter().enumerate() {
            let side = |k: usize| {
                let (least, most) = reach(&[*t], k).unwrap_or((0, 0));
                let from = least.max(ends[k].0).saturating_sub(NEAR);
                let to = most.min(ends[k].1).saturating_add(NEAR);
                from.div_euclid(Self::SIDE)..=to.div_euclid(Self::SIDE)
            };
            for x in side(0) {
                for y in side(1) {
                    for z in side(2) {
                        // Each of them takes room, too.
                        *work = work.checked_sub(10)?;
                        by.entry([x, y, z]).or_default().push(n);
                    }
                }
            }
        }
        Some(Self { all, by })
    }

    /// Whether there is one at most so far away, up to [`NEAR`].
    fn has_near(&self, p: Place, far: i32, work: &mut usize) -> Option<bool> {
        let float = |p: Place| p.map(f64::from);
        for n in self.by.get(&Self::lot(p)).into_iter().flatten() {
            *work = work.checked_sub(4)?;
            if distance(float(p), &self.all[*n].map(float)) <= f64::from(far) {
                return Some(true);
            }
        }
        Some(false)
    }
}

/// Compares the two. `seen`: every triangle that is drawn, by the way it is seen from; one that is seen from both sides is there twice, once each way. Raw, in the block's own place, as the
/// shape, and no farther than 2^28 from there. `has_floor`: it stands on the ground, where the game has a floor at 0 that is always there.
///
/// `None`: it would take too long, or the block has no cells.
pub fn beside(
    driven: &[Corners],
    seen: &[Corners],
    on: &Footprint,
    has_floor: bool,
) -> Option<Beside> {
    let net = Net::new(on)?;
    let mut work = MOST_WORK;
    let work = &mut work;
    let ground = heights(&net, driven, work)?;
    let look = heights(&net, seen, work)?;
    let near_seen = Lots::new(seen, driven, work)?;
    let near_driven = Lots::new(driven, seen, work)?;
    let far = |a: i32, b: i32| a.saturating_sub(b).saturating_abs();
    let place = |i: usize, y: i32| {
        let [x, z] = net.at(i);
        [x, y, z]
    };
    // For each point how far, and at which height.
    type Points = HashMap<usize, (i32, i32)>;
    let put = |to: &mut Points, i: usize, by: i32, y: i32| {
        let there = to.entry(i).or_insert((by, y));
        *there = (*there).max((by, y));
    };
    let [mut floats, mut sinks, mut unseen, mut no_ground]: [Points; 4] = Default::default();
    // Where the road is both seen and driven on.
    let mut open: Vec<(usize, i32)> = Vec::new();
    for (i, all) in ground.iter().enumerate() {
        for &y in all {
            let near = look[i].iter().copied().min_by_key(|h| far(*h, y));
            let near = near.filter(|h| far(*h, y) <= SAME_ROAD);
            open.extend(near.map(|h| (i, h)));
            let by = near.map_or(i32::MAX, |h| far(h, y));
            // On a slope the two can be close, and still far above each other.
            if by <= APART || near_seen.has_near(place(i, y), APART, work)? {
                continue;
            }
            match near {
                Some(h) if y > h => put(&mut floats, i, by, y),
                Some(_) => put(&mut sinks, i, by, y),
                None if !near_seen.has_near(place(i, y), NEAR, work)? => {
                    put(&mut unseen, i, 0, y);
                }
                None => {}
            }
        }
    }
    // From there on over what is only seen.
    let mut known: HashSet<(usize, i32)> = open.iter().copied().collect();
    while let Some((i, h)) = open.pop() {
        for j in net.beside(i) {
            for &g in &look[j] {
                let has_ground = has_floor && far(g, 0) <= STAIR
                    || ground[j].iter().any(|y| far(*y, g) <= SAME_ROAD);
                if has_ground || far(g, h) > STAIR || !known.insert((j, g)) {
                    continue;
                }
                open.push((j, g));
                if !near_driven.has_near(place(j, g), NEAR, work)? {
                    no_ground.insert(j, (0, g));
                }
            }
        }
    }
    // Whether a car can stand beside this place of a wall and hit it.
    let is_hit = |p: Place| {
        let stands = |y: i32| HIT.contains(&(p[1].saturating_sub(y)));
        has_floor && stands(0)
            || [[0, 0], [NEAR, 0], [-NEAR, 0], [0, NEAR], [0, -NEAR]]
                .iter()
                .filter_map(|by| net.point([p[0] + by[0], p[2] + by[1]]))
                .any(|i| ground[i].iter().any(|y| stands(*y)))
    };
    let walls = driven.iter().filter(|t| level(t) < STEEP);
    let mut bare: Vec<Place> = Vec::new();
    let mut size = 0.0;
    for t in walls {
        for (p, each) in points_of(t) {
            *work = work.checked_sub(8)?;
            if is_hit(p) && !near_seen.has_near(p, NEAR, work)? {
                bare.push(p);
                size += each;
            }
        }
    }
    let unseen_wall = middle_of(&bare).map(|at| Spot {
        count: 1,
        area: size.round() as i32,
        by: 0,
        at,
    });
    Some(Beside {
        floats: net.spot(&floats),
        sinks: net.spot(&sinks),
        unseen: net.spot(&unseen),
        no_ground: net.spot(&no_ground),
        unseen_wall: unseen_wall.filter(|s| s.area >= LEAST as i32 / 4),
    })
}

/// What a surface is to a car: dirt, wood, stone and kerbs drive like a road, and only look and sound otherwise.
fn drives_like(surface: i16) -> i16 {
    use SurfaceType::{Dirt, Rumble, Stone, Tarmac, Wood};
    match SurfaceType::from_value(surface) {
        Some(Tarmac | Dirt | Wood | Stone | Rumble) => Tarmac as i16,
        _ => surface,
    }
}

/// Where one drives on another ground than the game's block has, for a block without a look of its own: in the real game one sees that block, road where the car is on grass. The highest ground at
/// each point counts. `None`: nowhere, or on hardly anything.
pub fn other_ground(own: &Hzc, games: &Hzc, on: &Footprint) -> Option<Finding> {
    let net = Net::new(on)?;
    let mut work = MOST_WORK;
    let mut highest = |mesh: &Hzc| -> Option<HashMap<usize, (i32, i16)>> {
        let mut out: HashMap<usize, (i32, i16)> = HashMap::new();
        let all = triangles_of(mesh);
        for (n, t) in all.iter().enumerate().filter(|(_, t)| faces_up(t) > 0) {
            let surface = drives_like(mesh.surface(n));
            net.under(t, &mut work, |i, y| {
                if !net.is_free[i] && out.get(&i).is_none_or(|h| y > h.0) {
                    out.insert(i, (y, surface));
                }
            })?;
        }
        Some(out)
    };
    let (own, games) = (highest(own)?, highest(games)?);
    let other = own.iter().filter_map(|(i, (y, is))| {
        let (_, seen) = games.get(i)?;
        (is != seen).then_some((*i, (0, *y)))
    });
    let spot = net.spot(&other.collect())?;
    let i = net.point([spot.at[0], spot.at[2]])?;
    Some(Finding::OtherGround {
        spot,
        is: own.get(&i)?.1,
        seen: games.get(&i)?.1,
    })
}

/// Points of a wall, half a metre apart, each with how many square metres it stands for.
fn points_of(t: &Corners) -> impl Iterator<Item = (Place, f64)> + use<> {
    let float = t.map(|c| c.map(f64::from));
    let way = |a: usize, b: usize| float[b].iter().zip(float[a]).map(move |(b, a)| b - a);
    let long = |a: usize, b: usize| way(a, b).map(|v| v * v).sum::<f64>().sqrt();
    let sides = [long(0, 1), long(1, 2), long(2, 0)];
    let n = sides.into_iter().fold(0.0, f64::max) / f64::from(STEP);
    let n = (n.ceil() as usize).clamp(1, 128);
    // Heron's formula.
    let half = sides.iter().sum::<f64>() / 2.0;
    let area = (half * sides.iter().map(|s| (half - s).max(0.0)).product::<f64>()).sqrt();
    let each = area / f64::from(ONE).powi(2) / (n * n) as f64;
    let thirds = (0..n).flat_map(move |i| (0..n - i).flat_map(move |j| [(i, j, 1.0), (i, j, 2.0)]));
    let inside = thirds.filter(move |(i, j, part)| *part < 2.0 || i + j + 1 < n);
    inside.map(move |(i, j, part)| {
        let [u, v] = [i, j].map(|i| (i as f64 + part / 3.0) / n as f64);
        let p = std::array::from_fn(|k| {
            let [a, b, c] = float.map(|c| c[k]);
            (a + u * (b - a) + v * (c - a)).round() as i32
        });
        (p, each)
    })
}

/// The one of them that is nearest to their middle.
fn middle_of(all: &[Place]) -> Option<Place> {
    let n = i64::try_from(all.len()).ok().filter(|n| *n > 0)?;
    let middle: [i64; 3] =
        std::array::from_fn(|k| all.iter().map(|p| i64::from(p[k])).sum::<i64>() / n);
    let off = |p: &&Place| -> i64 { (0..3).map(|k| (i64::from(p[k]) - middle[k]).abs()).sum() };
    all.iter().min_by_key(off).copied()
}

#[cfg(test)]
#[path = "seen_tests.rs"]
mod tests;
