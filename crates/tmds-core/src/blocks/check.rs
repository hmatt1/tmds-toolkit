//! What is worth saying about a shape before somebody drives on it (`docs/studio/own-blocks.md` 5.1). None of it is forbidden.

use std::collections::{HashMap, HashSet};
use std::fmt;

use super::{BlockFile, BlockName, Shape};
use crate::hzc::{Hzc, SurfaceType};
use crate::pieces::{Catalog, Environment, Piece, collision_file};
use crate::vfs::Vfs;

const ONE: i32 = 4096;
/// A cell of the track: 32 x 8 x 32 m.
const CELL: i32 = 32 * ONE;
const LAYER: i32 = 8 * ONE;
/// Holes are looked for at points this far apart: half a metre.
const STEP: i32 = ONE / 2;
/// Corners that are closer than 5 cm and still not one: a gap that a wheel can find.
const CRACK: i32 = ONE / 20;
/// From so many triangles on that are exactly those of a block of the game, a shape was made from it. **Measured:** shapes made of random corners on whole
/// metres and flat fields of squares have two of them at most, since the game's corners are on no round numbers.
pub const COPIED_FROM: usize = 4;

/// A place in a shape, for telling somebody where to look: raw, in the shape's own coordinates.
pub type Place = [i32; 3];

/// The cells of a block as its shape sees them: unturned, with the middle of the block at 0.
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
}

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
    /// More triangles than any block of the game has.
    ManyTriangles { count: usize, most: usize },
    /// Triangles that the grid leaves out: the car falls through.
    NotInGrid { count: usize },
    /// Nobody can say whether the grid leaves something out.
    GridNotCompared,
    /// The grid is not as it is written today. It counts as it is.
    OtherGrid,
}

/// Metres, to be read.
fn m(raw: i32) -> String {
    format!("{:.1}", f64::from(raw) / f64::from(ONE))
}

struct At(Place);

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
                "{} reach out of the block's cells, by {} m at most, at {}: a car there is not on this block for the game",
                triangles(*count),
                m(*by),
                At(*furthest)
            ),
            Self::ManyTriangles { count, most } => write!(
                f,
                "{count} triangles are more than any block of the game has ({most}); a step takes the longer the more of them are near the car"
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
                "the grid is not as this version writes it. It counts as it is, and drives on it stay valid",
            ),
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
        }
    }

    /// Where to look.
    pub fn place(&self) -> Option<Place> {
        match self {
            Self::TooHigh { highest: at, .. }
            | Self::OnlyFromBelow { at, .. }
            | Self::Holes { at, .. }
            | Self::Cracks { at, .. }
            | Self::Outside { furthest: at, .. } => Some(*at),
            _ => None,
        }
    }
}

type Corners = [Place; 3];

fn corners(mesh: &Hzc) -> Vec<Corners> {
    let at = |c: u16| mesh.vertices[usize::from(c)];
    mesh.triangles.iter().map(|t| t.map(at)).collect()
}

/// Twice the area seen from above: positive if it faces up.
fn faces_up([a, b, c]: &Corners) -> i64 {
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

/// What there is to say. `on`: the cells of the block it stands for, if the game is open; `most`: the most triangles a block of the game has.
pub fn findings(shape: &Shape, on: Option<&Footprint>, most: usize) -> Vec<Finding> {
    let mut out = findings_of(shape.mesh(), on, most);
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
pub fn findings_of(mesh: &Hzc, on: Option<&Footprint>, most: usize) -> Vec<Finding> {
    let all = corners(mesh);
    let up: Vec<Corners> = all.iter().filter(|t| faces_up(t) > 0).copied().collect();
    let mut out = Vec::new();
    if let Some(on) = on {
        out.extend(outside(&all, on));
        out.extend(too_high(&up, on));
    }
    out.extend(only_from_below(mesh, &all, &up));
    out.extend(holes(&up));
    out.extend(cracks(mesh));
    if all.len() > most {
        let count = all.len();
        out.push(Finding::ManyTriangles { count, most });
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

/// Places with ground all around them and none in them, on a net of points.
fn holes(up: &[Corners]) -> Option<Finding> {
    let along = |k: usize| up.iter().flatten().map(move |c| c[k]);
    let (from_x, from_z) = (along(0).min()?, along(2).min()?);
    let steps = |k: usize, from: i32| ((along(k).max().unwrap_or(from) - from) / STEP + 1) as usize;
    let (nx, nz) = (steps(0, from_x), steps(2, from_z));
    // The points lie in the middle of their squares, so none is on the border.
    let at = |from: i32, i: usize| from + i as i32 * STEP + STEP / 2;
    let mut covered = vec![false; nx * nz];
    for t in up {
        let range = |k: usize, from: i32, n: usize| {
            let low = t.iter().map(|c| c[k]).min().unwrap_or(from);
            let high = t.iter().map(|c| c[k]).max().unwrap_or(from);
            let first = ((low - from) / STEP) as usize;
            first..(((high - from) / STEP) as usize + 1).min(n)
        };
        for x in range(0, from_x, nx) {
            for z in range(2, from_z, nz) {
                covered[x * nz + z] |= is_under(t, at(from_x, x), at(from_z, z));
            }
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
            is_outside |= x == 0 || z == 0 || x + 1 == nx || z + 1 == nz;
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
}

/// What of the game is in a block: found by comparing, not by what its file says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Origin {
    /// `None` as well if nobody has compared it: that needs the game.
    pub shape: Option<Copied>,
    /// The game's blocks and cars that the notes in its looks name. Those notes can be lost on the way through another program.
    pub looks: Vec<String>,
    /// Its file says so.
    pub is_said: bool,
}

impl Origin {
    /// Then it is for one's own computer, and is not shared.
    pub fn is_the_games(&self) -> bool {
        self.shape.is_some() || !self.looks.is_empty() || self.is_said
    }
}

impl BlockFile {
    /// What of the game is in it. Without `games` its shapes are not compared.
    pub fn origin(&self, games: Option<&GamesShapes>) -> Origin {
        let parts = [&self.block.ground, &self.block.raised];
        let shapes = parts.iter().filter_map(|p| p.shape.as_ref());
        let copied = shapes.filter_map(|s| games?.copied_from(s, self.stands_for()));
        let words = self.looks().filter_map(|(_, l)| l.words());
        let mut looks: Vec<String> = words.flat_map(|w| w.from_game).collect();
        looks.sort_unstable();
        looks.dedup();
        Origin {
            shape: copied.max_by_key(|c| c.same),
            looks,
            is_said: self.made_from.is_some(),
        }
    }
}

/// Every shape of the game by its triangles, for [`GamesShapes::copied_from`], and the numbers to compare with.
pub struct GamesShapes {
    all: Vec<(BlockName, HashSet<Corners>)>,
    most: [usize; 3],
    half: [usize; 3],
}

fn any_way(mut t: Corners) -> Corners {
    t.sort_unstable();
    t
}

impl GamesShapes {
    pub fn read(vfs: &Vfs<'_>, catalog: &Catalog) -> Self {
        let mut out = Self {
            all: Vec::new(),
            most: [0; 3],
            half: [0; 3],
        };
        for environment in Environment::ALL {
            let mut counts = Vec::new();
            for piece in catalog.env(environment).pieces.values() {
                let block = BlockName {
                    environment,
                    id: piece.id,
                };
                for (_, mesh) in games_shapes(vfs, piece, environment) {
                    counts.push(mesh.triangles.len());
                    let all = corners(&mesh).into_iter().map(any_way).collect();
                    out.all.push((block, all));
                }
            }
            counts.sort_unstable();
            let i = environment.index();
            out.most[i] = counts.last().copied().unwrap_or(0);
            out.half[i] = counts.get(counts.len() / 2).copied().unwrap_or(0);
        }
        out
    }

    /// The most triangles a block of this environment has, and how many half of them have at most.
    pub fn triangles(&self, environment: Environment) -> (usize, usize) {
        (
            self.most[environment.index()],
            self.half[environment.index()],
        )
    }

    /// The block with the most triangles in common, if there are at least [`COPIED_FROM`]. `first`: if two have as many, rather this one.
    pub fn copied_from(&self, shape: &Shape, first: BlockName) -> Option<Copied> {
        let own: Vec<Corners> = corners(shape.mesh()).into_iter().map(any_way).collect();
        let same = |all: &HashSet<Corners>| own.iter().filter(|t| all.contains(*t)).count();
        let all = self.all.iter().map(|(block, all)| (*block, same(all)));
        let (block, same) = all.max_by_key(|(b, n)| (*n, *b == first))?;
        let of = own.len();
        (same >= COPIED_FROM).then_some(Copied { block, same, of })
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
    // A point for every 2 m, and never so many that it takes long.
    let fine = |t: &[[f64; 3]; 3]| {
        let long = (0..3).map(|i| length(sub(t[i], t[(i + 1) % 3])));
        (long.fold(0.0, f64::max) / 2.0).ceil().clamp(1.0, 16.0) as usize
    };
    for t in driven {
        let t = t.map(float);
        let n = fine(&t);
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
fn distance(p: [f64; 3], &[a, b, c]: &[[f64; 3]; 3]) -> f64 {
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
