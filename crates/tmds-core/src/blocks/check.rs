//! What is worth saying about a shape before somebody drives on it (`docs/studio/own-blocks.md` 5.1). None of it is forbidden.

use std::collections::{HashMap, HashSet};
use std::fmt;

use super::lift::Ground;
use super::seen::{How, Spot};
use super::{BlockFile, BlockName, Shape, Thing};
use crate::hzc::{Hzc, SurfaceType};
use crate::pieces::{Catalog, Environment, Piece, collision_file};
use crate::vfs::Vfs;

pub(super) const ONE: i32 = 4096;
/// A cell of the track: 32 x 8 x 32 m.
pub(super) const CELL: i32 = 32 * ONE;
const LAYER: i32 = 8 * ONE;
/// Holes are looked for at points this far apart: half a metre.
pub(super) const STEP: i32 = ONE / 2;
/// Corners that are closer than 5 cm and still not one: a gap that a wheel can find.
const CRACK: i32 = ONE / 20;
/// From so many triangles on that are exactly those of a block of the game, a shape was made from it. **Measured:** shapes made of random corners on whole
/// metres and flat fields of squares have two of them at most, since the game's corners are on no round numbers.
pub const COPIED_FROM: usize = 4;
/// The same for a block of the game with other heights, as a hill made out of it: from so many corners on that lie at the same places seen from above, if that is half of the block's.
pub const LIFTED_FROM: usize = 8;

/// A place in a shape, for telling somebody where to look: raw, in the shape's own coordinates.
pub type Place = [i32; 3];

/// The cells of a block as its shape sees them: unturned. **0 is the middle of its first cell,** not of the block: the others lie towards less x and more z.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footprint {
    columns: Vec<Column>,
}

/// The cells above each other at one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Column {
    /// The least x and z.
    corner: [i32; 2],
    /// The highest layer that belongs to the block, from 0 on.
    top: i32,
}

impl Column {
    fn holds(&self, x: i32, z: i32, margin: i32) -> bool {
        let inside = |v: i32, from: i32| v >= from - margin && v <= from + CELL + margin;
        inside(x, self.corner[0]) && inside(z, self.corner[1])
    }
}

impl Footprint {
    /// `None`: the game has no such shape.
    pub fn of(catalog: &Catalog, piece: &Piece) -> Option<Self> {
        let grid = catalog.shape(piece)?.rotate(0)?;
        let [ox, _, oz] = catalog.model_offset(piece, 0);
        let mut columns: Vec<Column> = Vec::new();
        for (x, y, z, _) in grid.occupied() {
            let corner = [x * CELL - CELL / 2 - ox, z * CELL - CELL / 2 - oz];
            match columns.iter_mut().find(|c| c.corner == corner) {
                Some(c) => c.top = c.top.max(y),
                None => columns.push(Column { corner, top: y }),
            }
        }
        Some(Self { columns })
    }

    /// The least x and z of each of its cells, seen from above.
    pub(super) fn corners(&self) -> impl Iterator<Item = [i32; 2]> + Clone {
        self.columns.iter().map(|c| c.corner)
    }

    /// Whether every column of the other one is in this one as well, as high.
    pub fn holds_all_of(&self, other: &Self) -> bool {
        let has = |o: &Column| {
            self.columns
                .iter()
                .any(|c| c.corner == o.corner && c.top >= o.top)
        };
        other.columns.iter().all(has)
    }

    /// The same without the game, from the size alone: every cell of it. Of the game's 58 forms some leave cells free.
    pub fn of_size([sx, sy, sz]: [u8; 3]) -> Self {
        let from = |i: u8| i32::from(i) * CELL - CELL / 2;
        // From the first one, whose middle is at 0, towards less x and more z.
        let all = (0..sx).flat_map(|x| (0..sz).map(move |z| [-from(x) - CELL, from(z)]));
        let top = i32::from(sy) - 1;
        Self {
            columns: all.map(|corner| Column { corner, top }).collect(),
        }
    }
}

/// The most triangles that a shape of a block has, and how many half of them have at most, by environment (measured).
pub const MOST_TRIANGLES: [usize; 3] = [360, 372, 197];
pub const HALF_HAVE: [usize; 3] = [105, 82, 36];

/// Something about a shape that its maker may not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    /// Ground above the height at which the game still looks for this block under the car.
    TooHigh { count: usize, highest: Place },
    /// Ground that faces down, with none that faces up at the same place.
    OnlyFromBelow { count: usize, at: Place },
    /// Places inside of the block without any ground, `area` in square metres.
    Holes { count: usize, area: i32, at: Place },
    /// Corners that almost meet.
    Cracks { count: usize, at: Place },
    /// Triangles with a corner outside of the block's cells.
    Outside {
        count: usize,
        furthest: Place,
        by: i32,
    },
    /// More triangles than any block of its environment has.
    ManyTriangles {
        count: usize,
        environment: Environment,
    },
    /// Triangles that the grid leaves out: the car falls through.
    NotInGrid { count: usize },
    /// Nobody can say whether the grid leaves something out.
    GridNotCompared,
    /// The grid is not as it is written today. It counts as it is.
    OtherGrid,
    /// What is driven on is not what is seen (5.2).
    NotAsSeen(How, Spot),
    /// One drives on one ground and sees another: it has no look of its own. The surfaces, as the shape has them.
    OtherGround { spot: Spot, is: i16, seen: i16 },
}

/// To be read: `1.5 m`.
fn m(raw: i32) -> String {
    format!("{:.1} m", f64::from(raw) / f64::from(ONE))
}

/// `x 4.2 m, y 1.3 m, z -7.8 m`: x to the left, y up, z ahead.
pub struct At(pub Place);

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [x, y, z] = self.0.map(m);
        write!(f, "x {x}, y {y}, z {z}")
    }
}

/// "a triangle", "3 triangles"
fn triangles(n: usize) -> String {
    if n == 1 {
        "1 triangle".into()
    } else {
        format!("{n} triangles")
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooHigh { count, highest } => write!(
                f,
                "{} to drive on so high above the block's cells that the game may not find the block under the car, which then falls through; highest at {}",
                triangles(*count),
                At(*highest)
            ),
            Self::OnlyFromBelow { count, at } => write!(
                f,
                "{} can only be hit from below, and there is no ground above or under them. If they are meant to be driven on, turn them round. One is at {}",
                triangles(*count),
                At(*at)
            ),
            Self::Holes { count, area, at } => write!(
                f,
                "{} in the ground, the largest about {area} square metres at {}",
                if *count == 1 { "a hole".into() } else { format!("{count} holes") },
                At(*at)
            ),
            Self::Cracks { count, at } => write!(
                f,
                "at {count} place{} corners almost meet, less than 5 cm apart: a wheel can find the gap. One is at {}",
                if *count == 1 { "" } else { "s" },
                At(*at)
            ),
            Self::Outside { count, furthest, by } => write!(
                f,
                "{} reach out of the block's cells, by {} at most, at {}: a car there is not on this block for the game",
                triangles(*count),
                m(*by),
                At(*furthest)
            ),
            Self::ManyTriangles { count, environment } => write!(
                f,
                "{count} triangles are more than any block of {} has ({}); a step takes the longer the more of them are near the car",
                environment.name(),
                MOST_TRIANGLES[environment.index()]
            ),
            Self::NotInGrid { count } => write!(
                f,
                "the grid leaves out {}: the car falls through there",
                triangles(*count)
            ),
            Self::GridNotCompared => {
                f.write_str("whether the grid leaves out a triangle cannot be said for these cells")
            }
            Self::OtherGrid => f.write_str(
                "its grid was made by another version of the toolkit. It counts as it is, and drives on it stay valid",
            ),
            Self::OtherGround { spot, is, seen } => {
                let at = At(spot.at);
                write!(
                    f,
                    "in the real game one drives on {} and sees {}, since it has no look of its own that shows it",
                    ground_name(*is),
                    ground_name(*seen)
                )?;
                match spot.count {
                    1 => write!(f, ", on about {} square metres, at {at}", spot.area),
                    n => write!(f, ", at {n} places, the largest about {} square metres; one is at {at}", spot.area),
                }
            }
            Self::NotAsSeen(how, s) => {
                let by = m(s.by);
                match how {
                    How::Floats => write!(f, "the car floats up to {by} above what is seen")?,
                    How::SinksIn => write!(f, "the car sinks up to {by} into what is seen")?,
                    How::UnseenGround => f.write_str("there is ground where nothing is seen: one drives on air")?,
                    How::NoGround => f.write_str("a road is seen where there is no ground: the car goes through it")?,
                    How::UnseenWall => f.write_str("there is a wall that nobody sees: the car hits it")?,
                }
                let at = At(s.at);
                match (how, s.count) {
                    (How::UnseenWall, _) => write!(f, ", about {} square metres of it, around {at}", s.area),
                    (_, 1) => write!(f, ", on about {} square metres, at {at}", s.area),
                    (_, n) => write!(f, ", at {n} places, the largest about {} square metres; one is at {at}", s.area),
                }
            }
        }
    }
}

impl Finding {
    /// A word that never changes.
    pub fn code(&self) -> &'static str {
        match self {
            Self::TooHigh { .. } => "too_high",
            Self::OnlyFromBelow { .. } => "only_from_below",
            Self::Holes { .. } => "holes",
            Self::Cracks { .. } => "cracks",
            Self::Outside { .. } => "outside",
            Self::ManyTriangles { .. } => "many_triangles",
            Self::NotInGrid { .. } => "not_in_grid",
            Self::GridNotCompared => "grid_not_compared",
            Self::OtherGrid => "other_grid",
            Self::OtherGround { .. } => "other_ground_than_seen",
            Self::NotAsSeen(How::Floats, _) => "floats",
            Self::NotAsSeen(How::SinksIn, _) => "sinks_in",
            Self::NotAsSeen(How::UnseenGround, _) => "unseen_ground",
            Self::NotAsSeen(How::NoGround, _) => "no_ground",
            Self::NotAsSeen(How::UnseenWall, _) => "unseen_wall",
        }
    }

    /// How large it is, for what was compared with what is seen.
    pub fn spot(&self) -> Option<&Spot> {
        match self {
            Self::NotAsSeen(_, spot) | Self::OtherGround { spot, .. } => Some(spot),
            _ => None,
        }
    }

    /// Where to look.
    pub fn place(&self) -> Option<Place> {
        match self {
            Self::TooHigh { highest: at, .. }
            | Self::OnlyFromBelow { at, .. }
            | Self::Holes { at, .. }
            | Self::Cracks { at, .. }
            | Self::Outside { furthest: at, .. }
            | Self::OtherGround {
                spot: Spot { at, .. },
                ..
            }
            | Self::NotAsSeen(_, Spot { at, .. }) => Some(*at),
            _ => None,
        }
    }
}

/// `grass`, as the block editor calls it, or what the game has besides.
fn ground_name(surface: i16) -> String {
    let own = Ground::ALL.into_iter().find(|g| g.surface() == surface);
    let other = || SurfaceType::from_value(surface).map(|s| s.name().to_ascii_lowercase());
    let own = own.map(|g| g.name().to_owned());
    own.or_else(other).unwrap_or_else(|| "no ground".into())
}

/// A triangle.
pub type Corners = [Place; 3];

fn corners(mesh: &Hzc) -> Vec<Corners> {
    let at = |c: u16| mesh.vertices[usize::from(c)];
    mesh.triangles.iter().map(|t| t.map(at)).collect()
}

/// Twice the area seen from above: positive if it faces up.
pub(super) fn faces_up([a, b, c]: &Corners) -> i64 {
    let way = |p: &Place, k: usize| i64::from(p[k]) - i64::from(a[k]);
    way(b, 2) * way(c, 0) - way(b, 0) * way(c, 2)
}

/// Whether a point lies in a triangle that faces up, seen from above; its border belongs to it.
fn is_under([a, b, c]: &Corners, x: i32, z: i32) -> bool {
    let side = |p: &Place, q: &Place| {
        let (px, pz) = (i64::from(p[0]), i64::from(p[2]));
        (i64::from(q[2]) - pz) * (i64::from(x) - px) - (i64::from(q[0]) - px) * (i64::from(z) - pz)
    };
    side(a, b) >= 0 && side(b, c) >= 0 && side(c, a) >= 0
}

/// What there is to say. `on`: the cells of the block it stands for.
pub fn findings(shape: &Shape, on: &Footprint, environment: Environment) -> Vec<Finding> {
    let mut out = findings_of(shape.mesh(), on, environment);
    match shape.missing_in_grid() {
        Some(0) => {}
        Some(count) => out.push(Finding::NotInGrid { count }),
        None => out.push(Finding::GridNotCompared),
    }
    if !shape.has_todays_grid() {
        out.push(Finding::OtherGrid);
    }
    out
}

/// The same of any mesh, without its grid.
pub fn findings_of(mesh: &Hzc, on: &Footprint, environment: Environment) -> Vec<Finding> {
    let all = corners(mesh);
    let up: Vec<Corners> = all.iter().filter(|t| faces_up(t) > 0).copied().collect();
    let mut out = Vec::new();
    out.extend(outside(&all, on));
    out.extend(too_high(&up, on));
    out.extend(only_from_below(mesh, &all, &up));
    out.extend(holes(&up, on));
    out.extend(cracks(mesh));
    let count = all.len();
    if count > MOST_TRIANGLES[environment.index()] {
        out.push(Finding::ManyTriangles { count, environment });
    }
    out
}

/// The game takes the layer the car is nearest to, then the one above it, then the one below (`docs/formats/collision.md` 3.1). So it finds a block up to one and a half
/// layers above the middle of its highest one; the car's own height is left out of that.
fn too_high(up: &[Corners], on: &Footprint) -> Option<Finding> {
    let highest = |t: &Corners| t.iter().copied().max_by_key(|c| c[1]).unwrap_or(t[0]);
    let is_high = |c: &Place| {
        let mut here = on.columns.iter().filter(|q| q.holds(c[0], c[2], 0));
        let top = here.by_ref().map(|q| q.top).max();
        top.is_some_and(|top| c[1] > top * LAYER + LAYER + LAYER / 2 - ONE)
    };
    let all: Vec<Place> = up.iter().map(highest).filter(is_high).collect();
    let highest = all.iter().copied().max_by_key(|c| c[1])?;
    let count = all.len();
    Some(Finding::TooHigh { count, highest })
}

/// The game's own reach out by up to 2.6 m, and the neighbours are there then.
const MARGIN: i32 = 3 * ONE;

fn outside(all: &[Corners], on: &Footprint) -> Option<Finding> {
    let by = |c: &Place| {
        let far = |q: &Column| {
            let over = |v: i32, from: i32| (from - v).max(v - from - CELL).max(0);
            over(c[0], q.corner[0]).max(over(c[2], q.corner[1]))
        };
        on.columns.iter().map(far).min().unwrap_or(0)
    };
    let worst = |t: &Corners| t.iter().map(|c| (by(c), *c)).max().unwrap_or((0, t[0]));
    let far: Vec<(i32, Place)> = all.iter().map(worst).filter(|w| w.0 > MARGIN).collect();
    let (by, furthest) = far.iter().copied().max()?;
    let count = far.len();
    Some(Finding::Outside {
        count,
        furthest,
        by,
    })
}

/// A loop is meant to be driven on upside down.
const LOOPS: [i16; 2] = [SurfaceType::LoopDeLoop as i16, SurfaceType::HalfLoop as i16];

fn only_from_below(mesh: &Hzc, all: &[Corners], up: &[Corners]) -> Option<Finding> {
    let middle = |t: &Corners| -> Place {
        std::array::from_fn(|k| (t.iter().map(|c| i64::from(c[k])).sum::<i64>() / 3) as i32)
    };
    let all = all.iter().enumerate();
    let down = all.filter(|(i, t)| faces_up(t) < 0 && !LOOPS.contains(&mesh.surface(*i)));
    let down = down.map(|(_, t)| middle(t));
    let alone: Vec<Place> = down
        .filter(|c| !up.iter().any(|t| is_under(t, c[0], c[2])))
        .collect();
    let (count, at) = (alone.len(), *alone.first()?);
    Some(Finding::OnlyFromBelow { count, at })
}

/// For which points of a row a triangle that faces up lies over them, as seen from above: `from` is the first point, [`STEP`] apart, `n` of them. The row is at `x`.
pub(super) fn covered(t: &Corners, x: i32, from: i32, n: usize) -> Option<std::ops::Range<usize>> {
    let (mut low, mut high) = (i64::MIN, i64::MAX);
    for i in 0..3 {
        // Of `is_under`: what an edge says about z.
        let (p, q) = (t[i], t[(i + 1) % 3]);
        let across = i64::from(q[0]) - i64::from(p[0]);
        let part = (i64::from(q[2]) - i64::from(p[2])) * (i64::from(x) - i64::from(p[0]));
        match across.signum() {
            // z - p.z <= part / across
            1 => high = high.min(i64::from(p[2]) + part.div_euclid(across)),
            // z - p.z >= part / across, rounded up
            -1 => low = low.max(i64::from(p[2]) - part.div_euclid(-across)),
            _ if part < 0 => return None,
            _ => {}
        }
    }
    let (from, step) = (i64::from(from), i64::from(STEP));
    let first = (low.saturating_sub(from).saturating_add(step - 1))
        .div_euclid(step)
        .max(0);
    let last = high.saturating_sub(from).div_euclid(step).min(n as i64 - 1);
    (first <= last).then(|| first as usize..last as usize + 1)
}

/// Places inside of the block with ground all around them and none in them, on a net of points.
fn holes(up: &[Corners], on: &Footprint) -> Option<Finding> {
    let along = |k: usize| on.columns.iter().map(move |c| c.corner[k]);
    let (from_x, from_z) = (along(0).min()?, along(1).min()?);
    let points =
        |k: usize, from: i32| ((along(k).max().unwrap_or(from) - from + CELL) / STEP) as usize;
    let (nx, nz) = (points(0, from_x), points(1, from_z));
    // The points lie in the middle of their squares, so none is on the border of a cell.
    let at = |from: i32, i: usize| from + i as i32 * STEP + STEP / 2;
    // Row by row: where a triangle begins and ends. So the work grows with the rows, and not with every point under every triangle.
    let mut covers = vec![0i32; nx * (nz + 1)];
    for t in up {
        let row = |x: i32| {
            ((i64::from(x) - i64::from(from_x)).div_euclid(STEP.into())).clamp(0, nx as i64)
                as usize
        };
        let (low, high) = (t.iter().map(|c| c[0]).min()?, t.iter().map(|c| c[0]).max()?);
        for x in row(low)..(row(high) + 1).min(nx) {
            if let Some(r) = covered(t, at(from_x, x), at(from_z, 0), nz) {
                covers[x * (nz + 1) + r.start] += 1;
                covers[x * (nz + 1) + r.end] -= 1;
            }
        }
    }
    let mut covered = vec![false; nx * nz];
    // Cells that do not belong to the block count as outside.
    let mut is_free = vec![true; nx * nz];
    for c in &on.columns {
        let [x0, z0] =
            [(c.corner[0] - from_x) / STEP, (c.corner[1] - from_z) / STEP].map(|v| v as usize);
        for x in x0..x0 + (CELL / STEP) as usize {
            is_free[x * nz + z0..x * nz + z0 + (CELL / STEP) as usize].fill(false);
        }
    }
    for x in 0..nx {
        let mut n = 0;
        for z in 0..nz {
            n += covers[x * (nz + 1) + z];
            covered[x * nz + z] = n > 0;
        }
    }
    // Whatever can be reached from the border without ground is outside.
    let mut seen = covered;
    let mut fill = |start: usize| -> (usize, bool) {
        if std::mem::replace(&mut seen[start], true) {
            return (0, false);
        }
        let (mut open, mut size, mut is_outside) = (vec![start], 0, false);
        while let Some(i) = open.pop() {
            let (x, z) = (i / nz, i % nz);
            size += 1;
            is_outside |= x == 0 || z == 0 || x + 1 == nx || z + 1 == nz || is_free[i];
            let beside = [
                (x > 0).then(|| i - nz),
                (x + 1 < nx).then(|| i + nz),
                (z > 0).then(|| i - 1),
                (z + 1 < nz).then(|| i + 1),
            ];
            for j in beside.into_iter().flatten() {
                if !std::mem::replace(&mut seen[j], true) {
                    open.push(j);
                }
            }
        }
        (size, is_outside)
    };
    let mut found: Vec<(usize, usize)> = Vec::new();
    for i in 0..nx * nz {
        let (size, is_outside) = fill(i);
        if size > 0 && !is_outside {
            found.push((size, i));
        }
    }
    let (size, i) = found.iter().copied().max()?;
    let at = [at(from_x, i / nz), 0, at(from_z, i % nz)];
    // As high as the ground is nearest to it.
    let near = |c: &&Place| {
        let way = |k: usize| i64::from(c[k]) - i64::from(at[k]);
        way(0).pow(2) + way(2).pow(2)
    };
    let height = up.iter().flatten().min_by_key(near).map_or(0, |c| c[1]);
    Some(Finding::Holes {
        count: found.len(),
        // Four points to a square metre.
        area: (size as i32 + 3) / 4,
        at: [at[0], height, at[2]],
    })
}

/// Corners at an open edge that lie beside another one of that kind, but not on it.
fn cracks(mesh: &Hzc) -> Option<Finding> {
    let mut edges: HashMap<[u16; 2], usize> = HashMap::new();
    for [a, b, c] in &mesh.triangles {
        for (p, q) in [(a, b), (b, c), (c, a)] {
            *edges.entry([*p.min(q), *p.max(q)]).or_default() += 1;
        }
    }
    let open = edges.iter().filter(|e| *e.1 == 1).flat_map(|e| *e.0);
    let open: HashSet<u16> = open.collect();
    let mut open: Vec<Place> = open
        .into_iter()
        .map(|c| mesh.vertices[usize::from(c)])
        .collect();
    open.sort_unstable();
    let mut places = Vec::new();
    for (i, a) in open.iter().enumerate() {
        let near = open[i + 1..].iter().take_while(|b| b[0] - a[0] <= CRACK);
        let mut near = near.filter(|b| (0..3).all(|k| (a[k] - b[k]).abs() <= CRACK));
        if near.next().is_some() {
            places.push(*a);
        }
    }
    let (count, at) = (places.len(), *places.first()?);
    Some(Finding::Cracks { count, at })
}

// ---- beside the game's own ----

/// The shapes of a block of the game: on the ground, raised, and each with whether it is the raised one.
pub fn games_shapes(vfs: &Vfs<'_>, piece: &Piece, environment: Environment) -> Vec<(bool, Hzc)> {
    let ground = piece.ground_model(environment);
    let raised = piece.raised_models(environment).into_iter();
    let raised = raised.filter(|m| Some(m) != ground.as_ref());
    let all = ground.iter().map(|m| (false, m.clone()));
    all.chain(raised.map(|m| (true, m)))
        .filter_map(|(is_raised, model)| {
            let bytes = vfs.read_path(&collision_file(&model)).ok()?;
            Some((is_raised, Hzc::parse(&bytes).ok()?))
        })
        .collect()
}

/// A block of the game whose triangles are in a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Copied {
    pub block: BlockName,
    /// So many triangles are exactly the same, whichever way they face.
    pub same: usize,
    /// Of so many in the shape.
    pub of: usize,
    /// At so many places where the block has a corner this shape has one, too, seen from above: at whatever height, and however the triangles between them are cut.
    pub corners: usize,
    /// Of so many places where the block has one.
    pub of_corners: usize,
}

/// Whether something of the game is in a block. **Only what gives [`FromTheGame::NothingFound`] may be shared without asking further.**
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FromTheGame {
    Yes,
    /// Everything in it was compared.
    NothingFound,
    /// Nothing was found, but there is something in it that nobody can compare here.
    NobodyCanSay,
}

impl FromTheGame {
    /// A word that never changes.
    pub fn code(self) -> &'static str {
        match self {
            Self::Yes => "yes",
            Self::NothingFound => "nothing_found",
            Self::NobodyCanSay => "nobody_can_say",
        }
    }
}

/// What of the game is in a block: what was found by comparing, and what is said.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Origin {
    pub shape: Option<Copied>,
    /// The game's blocks and cars that the notes in its looks name. Those notes can be lost on the way through another program.
    pub looks: Vec<Thing>,
    /// There is such a note that nobody understands.
    pub looks_unknown: bool,
    /// Its file says so.
    pub is_said: bool,
    /// A picture or a shape in one of its looks is the game's. Whoever has compared them puts that here (`tmds_models::open::GamesLooks`): nothing in this crate opens a look.
    pub is_in_a_look: bool,
    /// Something in it was not compared: a shape, without the game; a look, also where it was compared and nothing was found, since changed pictures can be the game's all the same; what only a
    /// newer version knows.
    pub is_open: bool,
}

impl Origin {
    pub fn answer(&self) -> FromTheGame {
        let is_so = self.shape.is_some()
            || !self.looks.is_empty()
            || self.looks_unknown
            || self.is_said
            || self.is_in_a_look;
        match (is_so, self.is_open) {
            (true, _) => FromTheGame::Yes,
            (false, true) => FromTheGame::NobodyCanSay,
            (false, false) => FromTheGame::NothingFound,
        }
    }
}

impl BlockFile {
    /// What of the game is in it. Without `games` its shapes are not compared.
    pub fn origin(&self, games: Option<&GamesShapes>) -> Origin {
        let parts = [&self.block.ground, &self.block.raised];
        let shapes: Vec<&Shape> = parts.iter().filter_map(|p| p.shape.as_ref()).collect();
        let copied = shapes
            .iter()
            .filter_map(|s| games?.copied_from(s, self.stands_for()));
        let mut out = Origin {
            shape: copied.max_by_key(|c| c.same),
            is_said: !self.made_from.is_empty(),
            is_open: self.has_unknown() || (games.is_none() && !shapes.is_empty()),
            ..Origin::default()
        };
        for (_, look) in self.looks() {
            out.is_open = true;
            let words = look.words().unwrap_or_default();
            out.looks.extend(words.from_game);
            out.looks_unknown |= words.from_unknown;
        }
        out.looks.sort_unstable();
        out.looks.dedup();
        out
    }
}

/// Every shape of the game by its triangles, for [`GamesShapes::copied_from`].
pub struct GamesShapes(Vec<(BlockName, HashSet<Corners>, HashSet<[i32; 2]>)>);

impl Copied {
    /// With enough triangles that are exactly the game's.
    pub fn is_exact(&self) -> bool {
        self.same >= COPIED_FROM
    }

    /// With corners at the places where the block has them. **Measured:** among 1120 made-up shapes dense fields met 10 places by chance, but never more than a sixth of a block's, and small
    /// ones up to 5 of 12.
    pub fn is_lifted(&self) -> bool {
        self.corners >= LIFTED_FROM && 2 * self.corners >= self.of_corners
    }
}

fn any_way(mut t: Corners) -> Corners {
    t.sort_unstable();
    t
}

/// Where a shape has corners, seen from above.
fn places(mesh: &Hzc) -> HashSet<[i32; 2]> {
    mesh.vertices.iter().map(|v| [v[0], v[2]]).collect()
}

impl GamesShapes {
    /// Of no game at all.
    pub fn none() -> Self {
        Self(Vec::new())
    }

    pub fn read(vfs: &Vfs<'_>, catalog: &Catalog) -> Self {
        let mut out = Self::none();
        for environment in Environment::ALL {
            out.add(vfs, catalog, environment);
        }
        out
    }

    /// Those of one environment, for whoever can't wait for all of them at once: each once.
    pub fn add(&mut self, vfs: &Vfs<'_>, catalog: &Catalog, environment: Environment) {
        for piece in catalog.env(environment).pieces.values() {
            let id = piece.id;
            let block = BlockName { environment, id };
            for (_, mesh) in games_shapes(vfs, piece, environment) {
                let all = corners(&mesh).into_iter().map(any_way).collect();
                self.0.push((block, all, places(&mesh)));
            }
        }
    }

    /// The block with the most triangles in common, if there are at least [`COPIED_FROM`]. `first`: if two have as many, rather this one.
    pub fn copied_from(&self, shape: &Shape, first: BlockName) -> Option<Copied> {
        let own: Vec<Corners> = corners(shape.mesh()).into_iter().map(any_way).collect();
        let above = places(shape.mesh());
        let all = self.0.iter().map(|(block, triangles, places)| Copied {
            block: *block,
            same: own.iter().filter(|t| triangles.contains(*t)).count(),
            of: own.len(),
            corners: places.intersection(&above).count(),
            of_corners: places.len(),
        });
        let all = all.filter(|c| c.is_exact() || c.is_lifted());
        all.max_by_key(|c| (c.is_exact(), c.same, c.corners, c.block == first))
    }
}

// ---- what is seen, and what is driven on ----

/// How far what is driven on is from what is seen, at most: raw, and where. `None` if one of them is empty.
///
/// Every triangle of `driven` is looked at on a net of points, and for each the nearest place of `seen` is taken. The other way round would only say that something is
/// seen that one can drive through.
pub fn apart(driven: &[Corners], seen: &[Corners]) -> Option<(i32, Place)> {
    let float = |p: Place| p.map(|c| f64::from(c) / f64::from(ONE));
    let seen: Vec<[[f64; 3]; 3]> = seen.iter().map(|t| t.map(float)).collect();
    let mut worst: Option<(f64, [f64; 3])> = None;
    // A point for every 2 m, and fewer if that would take long.
    let fine = |t: &[[f64; 3]; 3], most: usize| {
        let long = (0..3).map(|i| length(sub(t[i], t[(i + 1) % 3])));
        ((long.fold(0.0, f64::max) / 2.0).ceil() as usize).clamp(1, most)
    };
    const POINTS: usize = 20_000;
    let points = |most: usize| -> usize {
        let all = driven.iter().map(|t| fine(&t.map(float), most));
        all.map(|n| (n + 1) * (n + 2) / 2).sum()
    };
    let most = (1..=16).rev().find(|n| points(*n) <= POINTS).unwrap_or(1);
    for t in driven {
        let t = t.map(float);
        let n = fine(&t, most);
        for i in 0..=n {
            for j in 0..=n - i {
                let (u, v) = (i as f64 / n as f64, j as f64 / n as f64);
                let p = std::array::from_fn(|k| {
                    t[0][k] + u * (t[1][k] - t[0][k]) + v * (t[2][k] - t[0][k])
                });
                let near = seen.iter().map(|s| distance(p, s));
                let near = near.reduce(f64::min)?;
                if worst.is_none_or(|w| near > w.0) {
                    worst = Some((near, p));
                }
            }
        }
    }
    let raw = |v: f64| (v * f64::from(ONE)).round() as i32;
    worst.map(|(far, at)| (raw(far), at.map(raw)))
}

/// The triangles of a shape, for [`apart`].
pub fn triangles_of(mesh: &Hzc) -> Vec<Corners> {
    corners(mesh)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// From a point to the nearest place of a triangle (Ericson, *Real-Time Collision Detection*, 5.1.5).
pub(super) fn distance(p: [f64; 3], &[a, b, c]: &[[f64; 3]; 3]) -> f64 {
    let (ab, ac) = (sub(b, a), sub(c, a));
    let to = |u: f64, v: f64| {
        length(sub(
            p,
            std::array::from_fn(|k| a[k] + u * ab[k] + v * ac[k]),
        ))
    };
    let ap = sub(p, a);
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return to(0.0, 0.0);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return to(1.0, 0.0);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return to(d1 / (d1 - d3), 0.0);
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return to(0.0, 1.0);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return to(0.0, d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return to(1.0 - w, w);
    }
    let whole = va + vb + vc;
    to(vb / whole, vc / whole)
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
