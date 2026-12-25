//! How far it is to drive to the finish, over the track's own surfaces and without anybody's drive (`docs/studio/training-environment.md` 4).
//!
//! Points a metre apart lie on every surface. Neighbours are joined where a car could go from one to the other, also up a loop; from edges
//! flights lead to where a car would land. Then the distances are flooded from every checkpoint and the finish backwards. Nobody has
//! proven that a car can make each flight: [`Report`] says how much of the way rests on them.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use rayon::prelude::*;
use tmds_core::pieces::Environment;
use tmds_sim::{Buttons, World};

use crate::tree::{GROUND, Tree, V3, add, dot, length, minus, plain, times, unit};

/// The ways of working out the distances that there are, the newest last. Whoever has learned with one can go on with it: when another one
/// comes, this one stays (`Course::way`).
pub const VERSIONS: [u32; 1] = [1];

/// A car is at a point from this near on.
const NEAR_M: f32 = 2.2;
/// The side of a cell, in which points are looked for.
const CELL_M: f32 = 4.0;
/// A flight weighs like a detour of so many metres: where a road leads on, nobody jumps.
const FLIGHT_COSTS_M: f32 = 500.0;
/// Take-off speeds, up to the fastest that cars get.
const SPEEDS: [f32; 7] = [15.0, 25.0, 35.0, 50.0, 70.0, 90.0, 115.0];
/// The list's own order of the checkpoints is taken if it is not longer than the best one by this.
const LIST_MAY_BE_LONGER: f32 = 1.15;
/// Up to so many checkpoints all orders are looked at.
const ALL_ORDERS: usize = 16;

/// How the way was found, for a person to judge it.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// From the start to the finish of the first lap.
    pub metres: f32,
    /// How often that way flies, and how far in all.
    pub flights: u32,
    pub flown_m: f32,
    /// The longest flight.
    pub longest_m: f32,
    /// The checkpoints in the order of the way, as their places in the track's list.
    pub order: Vec<u32>,
    /// Whether that is the list's own order.
    pub listed: bool,
}

/// Distances from everywhere on a track.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    low: V3,
    cells: [i32; 3],
    /// Where each cell's points begin; one more than cells.
    first: Vec<u32>,
    points: Vec<V3>,
    /// Which are on the ground plane, beside all pieces.
    ground: Vec<bool>,
    /// For every trigger of the track, then for every point: metres to it, or infinity.
    far: Vec<f32>,
    /// The middle of each trigger.
    pub centres: Vec<V3>,
    /// The checkpoints in the order in which they are driven, and the finish at the end, as places in the track's list of triggers.
    pub order: Vec<u32>,
    /// What is left in the lap behind each of them.
    pub rest: Vec<f32>,
    /// A whole lap from the line on.
    pub lap_m: f32,
    pub report: Report,
}

impl Way {
    /// Metres to a trigger from a place: from the nearest points, each with its own distance. `None` where nobody knows.
    pub fn to(&self, trigger: u32, place: V3) -> Option<f32> {
        let far = trigger as usize * self.points.len();
        let mut best = f32::INFINITY;
        self.near(place, |k, d| {
            let all = self.far[far + k] + d;
            if all < best {
                best = all;
            }
        });
        if best < f32::INFINITY {
            Some(best)
        } else {
            None
        }
    }

    /// Whether a place is on a piece of the track, not on the ground beside it and not in the air.
    pub fn is_on_track(&self, place: V3) -> bool {
        let (mut best, mut on) = (NEAR_M, false);
        self.near(place, |k, d| {
            if d < best {
                (best, on) = (d, !self.ground[k]);
            }
        });
        on
    }

    /// Calls `each` with the points near a place, and how far each is.
    fn near(&self, place: V3, mut each: impl FnMut(usize, f32)) {
        let p = minus(place, self.low);
        let mut from = [0i32; 3];
        let mut to = [0i32; 3];
        let mut i = 0;
        while i < 3 {
            from[i] = (((p[i] - NEAR_M) / CELL_M).floor() as i32).max(0);
            to[i] = (((p[i] + NEAR_M) / CELL_M).floor() as i32).min(self.cells[i] - 1);
            i += 1;
        }
        let mut x = from[0];
        while x <= to[0] {
            let mut y = from[1];
            while y <= to[1] {
                let mut z = from[2];
                while z <= to[2] {
                    let cell = ((x * self.cells[1] + y) * self.cells[2] + z) as usize;
                    let mut k = self.first[cell] as usize;
                    while k < self.first[cell + 1] as usize {
                        let d = length(minus(self.points[k], place));
                        if d <= NEAR_M {
                            each(k, d);
                        }
                        k += 1;
                    }
                    z += 1;
                }
                y += 1;
            }
            x += 1;
        }
    }
}

// ---- how it is made, on the processor only ----

struct Spot {
    p: V3,
    n: V3,
    /// How much a metre here counts: off the road more.
    hard: f32,
    ground: bool,
}

type Cells = HashMap<[i32; 3], Vec<u32>>;

fn cell(p: V3) -> [i32; 3] {
    p.map(|c| (c / 3.0).floor() as i32)
}

fn around(spots: &[Spot], cells: &Cells, p: V3, within: f32, mut each: impl FnMut(u32, f32)) {
    let c = cell(p);
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                for &k in cells
                    .get(&[c[0] + x, c[1] + y, c[2] + z])
                    .into_iter()
                    .flatten()
                {
                    let d = length(minus(spots[k as usize].p, p));
                    if d <= within {
                        each(k, d);
                    }
                }
            }
        }
    }
}

/// The numbers of surfaces that slow a car down: grass, gravel, sand, mud, snow and the like (`docs/formats/hzc.md`).
fn hard(surface: i32) -> f32 {
    if matches!(surface, -1 | 0 | 4..=10) {
        1.0
    } else {
        1.5
    }
}

/// Points on every triangle, on a lattice of a metre in the plane it lies in most.
fn spots(tree: &Tree) -> Vec<Spot> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in &tree.triangles {
        let axis = (0..3)
            .max_by(|&i: &usize, &j| t.normal[i].abs().total_cmp(&t.normal[j].abs()))
            .unwrap_or(1);
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let c = [
            t.corner,
            add(t.corner, t.edges[0]),
            add(t.corner, t.edges[1]),
        ];
        let range = |k: usize| {
            let low = c.iter().map(|p| p[k]).fold(f32::MAX, f32::min);
            let high = c.iter().map(|p| p[k]).fold(f32::MIN, f32::max);
            (low - 0.5).ceil() as i32..=(high - 0.5).floor() as i32
        };
        for i in range(u) {
            for j in range(v) {
                let (pu, pv) = (i as f32 + 0.5, j as f32 + 0.5);
                let side = |a: V3, b: V3| (b[u] - a[u]) * (pv - a[v]) - (b[v] - a[v]) * (pu - a[u]);
                let s = [side(c[0], c[1]), side(c[1], c[2]), side(c[2], c[0])];
                if !(s.iter().all(|x| *x >= -1e-3) || s.iter().all(|x| *x <= 1e-3)) {
                    continue;
                }
                let mut p = [0.0; 3];
                (p[u], p[v]) = (pu, pv);
                p[axis] = t.corner[axis]
                    - (t.normal[u] * (pu - t.corner[u]) + t.normal[v] * (pv - t.corner[v]))
                        / t.normal[axis];
                let same = (
                    axis,
                    t.normal[axis] > 0.0,
                    i,
                    j,
                    (p[axis] / 0.4).round() as i32,
                );
                if seen.insert(same) {
                    out.push(Spot {
                        p,
                        n: t.normal,
                        hard: hard(t.surface),
                        ground: false,
                    });
                }
            }
        }
    }
    // The ground below everything, every two metres, where no piece stands on it.
    for i in 0..320 {
        for j in 0..320 {
            let p = [i as f32 * 2.0 + 1.0, 0.0, j as f32 * 2.0 + 1.0];
            let above = tree.hit(add(p, [0.0, 0.3, 0.0]), [0.0, 1.0, 0.0], 1.0);
            let on = tree.hit(add(p, [0.0, 1.0, 0.0]), [0.0, -1.0, 0.0], 1.5);
            if above.is_none() && on.is_none_or(|h| h.triangle == GROUND) {
                out.push(Spot {
                    p,
                    n: [0.0, 1.0, 0.0],
                    hard: 1.5,
                    ground: true,
                });
            }
        }
    }
    out
}

/// A way from one point to another.
#[derive(Clone, Copy)]
struct Step {
    from: u32,
    metres: f32,
    flies: bool,
}

/// Where one gets to over the surface.
fn neighbours(tree: &Tree, spots: &[Spot], cells: &Cells, i: usize) -> Vec<(u32, f32)> {
    let a = &spots[i];
    let mut out = Vec::new();
    around(
        spots,
        cells,
        a.p,
        if a.ground { 2.95 } else { 1.8 },
        |k, d| {
            let b = &spots[k as usize];
            let way = minus(b.p, a.p);
            let step = dot(way, a.n).abs().min(dot(way, b.n).abs());
            if k as usize == i || dot(a.n, b.n) < 0.75 || step > 0.35 {
                return;
            }
            let from = add(a.p, times(a.n, 0.7));
            let w = minus(add(b.p, times(b.n, 0.7)), from);
            let long = length(w).max(1e-3);
            let wall = tree.hit(from, times(w, 1.0 / long), long);
            if wall.is_none_or(|h| h.triangle == GROUND) {
                out.push((k, d * 0.5 * (a.hard + b.hard)));
            }
        },
    );
    out
}

/// The sixteen headings, without the computer's own sine: that is not the same everywhere.
fn heading(k: usize) -> V3 {
    const PART: [f32; 5] = [
        0.0,
        0.382_683_43,
        std::f32::consts::FRAC_1_SQRT_2,
        0.923_879_5,
        1.0,
    ];
    let (s, c) = (PART[k % 4], PART[4 - k % 4]);
    match k / 4 {
        0 => [c, 0.0, s],
        1 => [-s, 0.0, c],
        2 => [-c, 0.0, -s],
        _ => [s, 0.0, -c],
    }
}

/// Where one lands from an edge: a place with road behind it and none ahead.
fn flights(
    tree: &Tree,
    spots: &[Spot],
    cells: &Cells,
    over: &[(u32, f32)],
    i: usize,
    gravity: f32,
) -> Vec<(u32, f32)> {
    const TICK_S: f32 = 0.03;
    let a = &spots[i];
    let mut out = Vec::new();
    if a.ground || a.n[1] < 0.3 || over.is_empty() {
        return out;
    }
    for flat in (0..16).map(heading) {
        let d = unit(minus(flat, times(a.n, dot(flat, a.n))));
        let along = |k: u32| dot(unit(minus(spots[k as usize].p, a.p)), d);
        if over.iter().any(|o| along(o.0) > 0.8) || !over.iter().any(|o| along(o.0) < -0.8) {
            continue;
        }
        for speed in SPEEDS {
            let (mut p, mut v, mut flown) = (add(a.p, times(a.n, 0.7)), times(d, speed), 0.0);
            for _ in 0..140 {
                let w = times(v, TICK_S);
                let long = length(w);
                if let Some(hit) = tree.hit(p, times(w, 1.0 / long), long + 0.7) {
                    let n = tree.normal(hit.triangle);
                    if n[1] > 0.5 && flown > 1.0 {
                        let mut best = (f32::MAX, 0);
                        around(
                            spots,
                            cells,
                            add(p, times(w, hit.far_m / long)),
                            2.0,
                            |k, d| {
                                if d < best.0 && dot(spots[k as usize].n, n) > 0.7 {
                                    best = (d, k);
                                }
                            },
                        );
                        if best.0 < f32::MAX {
                            out.push((best.1, flown + hit.far_m));
                        }
                    }
                    break;
                }
                flown += long;
                p = add(p, w);
                v[1] -= gravity * TICK_S;
            }
        }
    }
    out
}

/// What is left from a point: the metres, and what of them is flown.
#[derive(Clone, Copy, PartialEq)]
struct ToGo {
    metres: f32,
    flights: u32,
    flown_m: f32,
    longest_m: f32,
}

const NEVER: ToGo = ToGo {
    metres: f32::INFINITY,
    flights: 0,
    flown_m: 0.0,
    longest_m: 0.0,
};

/// From every point to the nearest of `goals`: as few flights as possible, then as few metres.
fn flood(into: &[Vec<Step>], goals: &[u32]) -> Vec<ToGo> {
    let mut cost = vec![f32::INFINITY; into.len()];
    let mut left = vec![NEVER; into.len()];
    let mut next = BinaryHeap::new();
    for &g in goals {
        cost[g as usize] = 0.0;
        left[g as usize] = ToGo {
            metres: 0.0,
            ..NEVER
        };
        next.push(Reverse((0u32, g)));
    }
    while let Some(Reverse((c, i))) = next.pop() {
        let c = f32::from_bits(c);
        if c > cost[i as usize] {
            continue;
        }
        let here = left[i as usize];
        for s in &into[i as usize] {
            let all = c + s.metres + if s.flies { FLIGHT_COSTS_M } else { 0.0 };
            if all < cost[s.from as usize] {
                cost[s.from as usize] = all;
                let flown = if s.flies { s.metres } else { 0.0 };
                left[s.from as usize] = ToGo {
                    metres: here.metres + s.metres,
                    flights: here.flights + u32::from(s.flies),
                    flown_m: here.flown_m + flown,
                    longest_m: here.longest_m.max(flown),
                };
                next.push(Reverse((all.to_bits(), s.from)));
            }
        }
    }
    left
}

fn gravity(environment: Environment) -> f32 {
    // `docs/formats/cars.md` 2.4.
    match environment {
        Environment::Stadium => 42.0,
        Environment::Desert => 37.5,
        Environment::Rally => 45.0,
    }
}

impl Way {
    pub fn new(world: &World, tree: &Tree) -> Result<Self, String> {
        let track = &*world.track;
        let mut spots = spots(tree);
        let mut cells = Cells::new();
        for (k, s) in spots.iter().enumerate() {
            cells.entry(cell(s.p)).or_default().push(k as u32);
        }
        let n = spots.len();
        let over: Vec<Vec<(u32, f32)>> = (0..n)
            .into_par_iter()
            .map(|i| neighbours(tree, &spots, &cells, i))
            .collect();
        let g = gravity(track.environment);
        let flown: Vec<Vec<(u32, f32)>> = (0..n)
            .into_par_iter()
            .map(|i| flights(tree, &spots, &cells, &over[i], i, g))
            .collect();
        let mut into = vec![Vec::new(); n];
        for (lists, flies) in [(&over, false), (&flown, true)] {
            for (i, list) in lists.iter().enumerate() {
                for &(k, metres) in list {
                    into[k as usize].push(Step {
                        from: i as u32,
                        metres,
                        flies,
                    });
                }
            }
        }
        // The points in each trigger's rectangle.
        let gates: Vec<Vec<u32>> = track
            .triggers
            .iter()
            .map(|t| {
                let (centre, normal) = (plain(t.centre), plain(t.normal));
                let within = |s: &Spot| {
                    let p = add(s.p, times(s.n, 0.5));
                    dot(minus(p, centre), normal).abs() < 1.3
                        && t.contains(p.map(|c| (c * 4096.0) as i32))
                };
                (0..n as u32)
                    .filter(|&k| within(&spots[k as usize]))
                    .collect()
            })
            .collect();
        let left: Vec<Vec<ToGo>> = gates.par_iter().map(|g| flood(&into, g)).collect();

        let finish = track.triggers.iter().position(|t| !t.is_checkpoint());
        let finish = finish.ok_or("the track has no finish")?;
        let start = world.start(Buttons::NONE).car.body;
        let (place, facing) = (plain(start.position), plain(start.forward));
        let from_place = |goal: usize, p: V3| {
            let mut best = (f32::MAX, NEVER);
            around(&spots, &cells, p, NEAR_M, |k, d| {
                let l = left[goal][k as usize];
                if d < best.0 && l.metres.is_finite() {
                    best = (d, l);
                }
            });
            best.1
        };
        let from_gate = |from: usize, goal: usize| {
            let all = gates[from].iter().map(|&k| left[goal][k as usize]);
            all.fold(NEVER, |a, b| if b.metres < a.metres { b } else { a })
        };
        // Whoever would have to turn round first does not begin there.
        let from_start = |goal: usize| {
            let ahead = from_place(goal, add(place, times(facing, 12.0))).metres;
            let behind = from_place(goal, add(place, times(facing, -12.0))).metres;
            let turn = if ahead > behind { 1000.0 } else { 0.0 };
            from_place(goal, place).metres + turn
        };
        let listed: Vec<usize> = (0..gates.len()).filter(|&k| k != finish).collect();
        let whole = |order: &[usize]| {
            let mut sum = order
                .first()
                .map_or_else(|| from_start(finish), |&k| from_start(k));
            for pair in order.windows(2) {
                sum += from_gate(pair[0], pair[1]).metres;
            }
            sum + order.last().map_or(0.0, |&k| from_gate(k, finish).metres)
        };
        let mut order = listed.clone();
        if let Some((best, metres)) =
            shortest(&listed, &from_start, &|a, b| from_gate(a, b).metres, finish)
            && whole(&listed) > metres * LIST_MAY_BE_LONGER
        {
            order = best;
        }
        if !whole(&order).is_finite() {
            return Err(
                "no way leads over this track's surfaces from the start to the finish".into(),
            );
        }
        // The legs of the first lap, for the report, and what is left behind each checkpoint.
        order.push(finish);
        let mut legs = vec![from_place(order[0], place)];
        legs.extend(order.windows(2).map(|p| from_gate(p[0], p[1])));
        let sum = |f: &dyn Fn(&ToGo) -> f32| legs.iter().map(f).sum::<f32>();
        let report = Report {
            metres: sum(&|l| l.metres),
            flights: legs.iter().map(|l| l.flights).sum(),
            flown_m: sum(&|l| l.flown_m),
            longest_m: legs.iter().map(|l| l.longest_m).fold(0.0, f32::max),
            listed: order[..order.len() - 1] == listed[..],
            order: order[..order.len() - 1].iter().map(|&k| k as u32).collect(),
        };
        let mut rest = vec![0.0; order.len()];
        for i in (0..order.len() - 1).rev() {
            rest[i] = rest[i + 1] + legs[i + 1].metres;
        }
        let lap_m = if world.laps() > 1 {
            from_gate(finish, order[0]).metres + rest[0]
        } else {
            0.0
        };
        if !lap_m.is_finite() {
            return Err("no way leads from the line round to it again".into());
        }

        // Kept are the points from which one gets anywhere, sorted into cells.
        let useful = |k: &usize| left.iter().any(|l| l[*k].metres.is_finite());
        let kept: Vec<usize> = (0..n).filter(useful).collect();
        let (low, high) = kept
            .iter()
            .fold(([f32::MAX; 3], [f32::MIN; 3]), |(l, h), &k| {
                let p = spots[k].p;
                (
                    std::array::from_fn(|i| l[i].min(p[i])),
                    std::array::from_fn(|i| h[i].max(p[i])),
                )
            });
        let at = |p: V3| minus(p, low).map(|c| (c / CELL_M).floor() as i32);
        let cells = at(high).map(|c| c + 1);
        let number = |k: usize| {
            let c = at(spots[k].p);
            ((c[0] * cells[1] + c[1]) * cells[2] + c[2]) as usize
        };
        let mut sorted = kept;
        sorted.sort_by_key(|&k| (number(k), k));
        let mut first = vec![0u32; (cells[0] * cells[1] * cells[2]) as usize + 1];
        for &k in &sorted {
            first[number(k) + 1] += 1;
        }
        for i in 1..first.len() {
            first[i] += first[i - 1];
        }
        let far = left
            .iter()
            .flat_map(|l| sorted.iter().map(|&k| l[k].metres))
            .collect();
        let points = sorted.iter().map(|&k| spots[k].p).collect();
        let ground = sorted.iter().map(|&k| spots[k].ground).collect();
        spots.clear();
        Ok(Self {
            low,
            cells,
            first,
            points,
            ground,
            far,
            centres: track.triggers.iter().map(|t| plain(t.centre)).collect(),
            order: order.iter().map(|&k| k as u32).collect(),
            rest,
            lap_m,
            report,
        })
    }

    /// How many points there are.
    pub fn points(&self) -> usize {
        self.points.len()
    }
}

/// The shortest order of all checkpoints, and its length. `None` when there are too many of them, or none.
fn shortest(
    points: &[usize],
    start: &dyn Fn(usize) -> f32,
    leg: &dyn Fn(usize, usize) -> f32,
    finish: usize,
) -> Option<(Vec<usize>, f32)> {
    let m = points.len();
    if m == 0 || m > ALL_ORDERS {
        return None;
    }
    let legs: Vec<Vec<f32>> = points
        .iter()
        .map(|&a| points.iter().map(|&b| leg(a, b)).collect())
        .collect();
    // What is left from checkpoint `i` with those of the bits `left` to do.
    let mut t = vec![f32::INFINITY; (1 << m) * m];
    let best = |t: &[f32], left: usize, to: &dyn Fn(usize) -> f32| {
        (0..m)
            .filter(|&b| left >> b & 1 == 1)
            .map(|b| (to(b) + t[(left & !(1 << b)) * m + b], b))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    };
    for left in 0..1usize << m {
        for i in (0..m).filter(|&i| left >> i & 1 == 0) {
            t[left * m + i] = if left == 0 {
                leg(points[i], finish)
            } else {
                best(&t, left, &|b| legs[i][b]).map_or(f32::INFINITY, |b| b.0)
            };
        }
    }
    let mut left = (1usize << m) - 1;
    let mut now = best(&t, left, &|b| start(points[b]))?;
    let metres = now.0;
    let mut order = Vec::new();
    loop {
        order.push(points[now.1]);
        left &= !(1 << now.1);
        let here = now.1;
        match best(&t, left, &|b| legs[here][b]) {
            Some(b) => now = b,
            None => return metres.is_finite().then_some((order, metres)),
        }
    }
}
