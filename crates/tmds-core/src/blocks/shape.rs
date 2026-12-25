//! What is driven on: the shape of a block of one's own, in the game's own form (`docs/studio/own-blocks.md` 1).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::hzc::{Grid, GridError, Hzc, HzcError, Parts, write};
use crate::rom::sha1;

/// The most triangles, as in the simulation. The game's own have 372 at most.
pub const MAX_TRIANGLES: usize = 2048;
/// The largest file.
pub const MAX_BYTES: usize = 256 << 10;
/// No corner is further from 0, the middle of the block's first cell, along any axis: 256 m. The game's own reach as far.
pub const MAX_REACH: i32 = 256 << 12;
/// The least size of a cell of the grid along any axis: 2 mm. [`Shape::build`] makes none below 8.8, and the drop at a start, 10 m long, then goes through 5120 at most.
const LEAST_CELL: i64 = 8;
/// Thinner ones that are not flat are refused: the game makes no margin around them, and would write behind the last cell of its grid.
const LEAST_EXTENT: i32 = 51;
/// The writer that is here: [`Shape::by_writer_1`].
pub const SHAPE_WRITER: u32 = 1;
/// The one material's name. Part of writer 1.
const MATERIAL: &[u8] = b"own";
const ONE: i32 = 4096;

/// Why something is no shape.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShapeError {
    #[error("this shape is damaged: {0}")]
    Damaged(#[from] HzcError),
    #[error("this shape is not written as it should be: {0}")]
    NotOurs(&'static str),
    #[error("a shape has {} KB at most", MAX_BYTES >> 10)]
    TooLong,
    #[error("there are no triangles to drive on")]
    Empty,
    #[error(
        "{0} triangles to drive on are too many: {MAX_TRIANGLES} at most, and the game's own blocks have 372 at most"
    )]
    TooManyTriangles(usize),
    #[error("triangle {0} names a corner that does not exist")]
    NoSuchCorner(usize),
    #[error("triangle {triangle} has the surface {surface}; surfaces are 0 to 11, or -1 for none")]
    NoSuchSurface { triangle: usize, surface: i16 },
    #[error("a corner is {} m away from the middle of the block's first cell; {} m at most", .0 / ONE, MAX_REACH / ONE)]
    TooFar(i32),
    #[error(
        "two triangles lie in exactly the same place with the surfaces {0} and {1}: only one can count"
    )]
    TwoSurfaces(i16, i16),
    #[error("it is thinner than 1.3 cm, but not flat: make it quite flat, or thicker")]
    TooThin,
    #[error(
        "its triangles are so large and so many that the game could not find them any more: use fewer"
    )]
    TooDense,
    #[error(
        "it is too large, {} x {} x {} m: the game finds its triangles by cells, and there would be too many of them. Make it smaller, or two blocks of it",
        .0[0], .0[1], .0[2]
    )]
    TooLarge([i32; 3]),
}

/// A shape that can be driven on: a `.hzc` file that was checked. Two are equal if their bytes are.
#[derive(Clone)]
pub struct Shape(Arc<Inside>);

struct Inside {
    bytes: Vec<u8>,
    mesh: Hzc,
    sum: [u8; 20],
}

impl PartialEq for Shape {
    fn eq(&self, other: &Self) -> bool {
        self.0.sum == other.0.sum && self.0.bytes == other.0.bytes
    }
}

impl Eq for Shape {}

impl std::fmt::Debug for Shape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} triangles", self.0.mesh.triangles.len())
    }
}

/// Triangles in the order in which they are written: the corners, each once and sorted, then the triangles, each beginning with its first
/// corner and sorted by them, and their surfaces.
type Sorted = (Vec<[i32; 3]>, Vec<[u16; 3]>, Vec<i16>);

/// What was left out of the triangles somebody has given, for telling them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LeftOut {
    /// Without any area: nothing can hit them.
    pub without_area: usize,
    /// The same as another one.
    pub twice: usize,
}

impl Shape {
    /// Reads a file from anywhere.
    ///
    /// # Errors
    /// [`ShapeError`], if it is damaged, or anything in it is not as [`Shape::build`] writes it, but for its order and its grid: those a later
    /// version may write in another way. **Nothing may be refused later that was read before:** drives would lose their ground.
    pub fn read(bytes: &[u8]) -> Result<Self, ShapeError> {
        if bytes.len() > MAX_BYTES {
            return Err(ShapeError::TooLong);
        }
        let mesh = Hzc::parse(bytes)?;
        let no = |why| Err(ShapeError::NotOurs(why));
        if mesh.triangles.len() > MAX_TRIANGLES {
            return Err(ShapeError::TooManyTriangles(mesh.triangles.len()));
        }
        let [material] = &mesh.materials[..] else {
            return no("it has not just one material");
        };
        if material.name != MATERIAL || !material.values.is_empty() {
            return no("the name or the values of its material");
        }
        check_surfaces(&mesh.surfaces)?;
        check_reach(&mesh.vertices)?;
        let mut used = vec![false; mesh.vertices.len()];
        for &c in mesh.triangles.iter().flatten() {
            used[usize::from(c)] = true;
        }
        if used.contains(&false) {
            return no("a corner that no triangle has");
        }
        let (sorted, left_out) = sorted(&mesh)?;
        if left_out.without_area > 0 {
            return no("a triangle without any area");
        }
        if left_out.twice > 0 || sorted.0.len() != mesh.vertices.len() {
            return no("a triangle or a corner that is there twice");
        }
        let Some(grid) = &mesh.grid else {
            return no("it has no grid");
        };
        let (low, high) = mesh.bounds();
        check_grid(grid, low, high)?;
        Ok(Self::of(bytes.to_vec(), mesh))
    }

    fn of(bytes: Vec<u8>, mesh: Hzc) -> Self {
        let sum = sha1(&bytes);
        Self(Arc::new(Inside { bytes, mesh, sum }))
    }

    /// Makes one of corners in 1/4096 m, in the block's own coordinates as in the game's files, and triangles with the surface of each. **A
    /// triangle is hit from the side on which its corners run anticlockwise.** The order of both lists changes nothing.
    ///
    /// `last`: the version from before. If it has the same triangles and surfaces it is given back as it is, whoever has written it: then
    /// every drive on it still counts.
    ///
    /// # Errors
    /// [`ShapeError`] with a sentence for the person.
    pub fn build(
        corners: &[[i32; 3]],
        triangles: &[([u32; 3], i16)],
        last: Option<&Self>,
    ) -> Result<(Self, LeftOut), ShapeError> {
        if let Some(last) = last {
            let (sorted, left_out) = sort(corners, triangles)?;
            if last.sorted()? == sorted {
                return Ok((last.clone(), left_out));
            }
        }
        Self::by_writer_1(corners, triangles)
    }

    /// The same without a version from before: **the same corners, triangles and surfaces give the same file, to the byte, for good.** A block that somebody passes on as
    /// heights alone is made anew with it (`blocks::lift`), and its drives hang on that file.
    ///
    /// So these stay as they are, and a better way to write is writer 2, beside this one: the order (`sort`), how many cells the grid has (`cells`), the grid itself
    /// ([`Grid::build`], which is the game's own), the name of the material, [`write`], and what is refused.
    ///
    /// # Errors
    /// As [`Shape::build`].
    pub fn by_writer_1(
        corners: &[[i32; 3]],
        triangles: &[([u32; 3], i16)],
    ) -> Result<(Self, LeftOut), ShapeError> {
        let ((vertices, triangles, surfaces), left_out) = sort(corners, triangles)?;
        let grid = Grid::build(&vertices, &triangles, cells(&vertices));
        let grid = grid.map_err(|e| match e {
            GridError::TooThin => ShapeError::TooThin,
            GridError::TooManyCells | GridError::TooLarge => {
                ShapeError::TooLarge(extent(&vertices).map(|e| (e + ONE / 2) / ONE))
            }
            GridError::TooManyLinks | GridError::Empty | GridError::NoSuchCorner { .. } => {
                ShapeError::TooDense
            }
        })?;
        let bytes = write(&Parts {
            vertices: &vertices,
            triangles: &triangles,
            grid: Some(&grid),
            surfaces: &surfaces,
            materials: &[(MATERIAL, b"")],
        });
        // Every list is short enough, but the grid of a wide mesh may be long.
        let bytes = bytes.filter(|b| b.len() <= MAX_BYTES);
        let made = Self::read(&bytes.ok_or(ShapeError::TooDense)?)?;
        Ok((made, left_out))
    }

    fn sorted(&self) -> Result<Sorted, ShapeError> {
        Ok(sorted(&self.0.mesh)?.0)
    }

    /// Whether another one has the same triangles and surfaces, in whatever order and with whatever grid.
    pub fn is_same_ground(&self, other: &Self) -> bool {
        self == other || matches!((self.sorted(), other.sorted()), (Ok(a), Ok(b)) if a == b)
    }

    /// The file.
    pub fn bytes(&self) -> &[u8] {
        &self.0.bytes
    }

    pub fn mesh(&self) -> &Hzc {
        &self.0.mesh
    }

    /// The SHA-1 of the file. A drive belongs to it.
    pub fn sum(&self) -> [u8; 20] {
        self.0.sum
    }

    /// Whether its grid is the one that is written today.
    pub fn has_todays_grid(&self) -> bool {
        let m = &self.0.mesh;
        let made = Grid::build(&m.vertices, &m.triangles, cells(&m.vertices));
        made.ok().as_ref() == m.grid.as_ref()
    }

    /// How many triangles its grid leaves out of a cell in which they lie. There the car falls through them. `None`: nobody can say, since the game's own way to make a grid
    /// does not work with these cells.
    pub fn missing_in_grid(&self) -> Option<usize> {
        let m = &self.0.mesh;
        let stored = m.grid.as_ref()?;
        // In the place that this grid has, which need not be the one of today.
        let (dims, min, size) = (stored.dims, stored.min, stored.size);
        let made = Grid::build_in(&m.vertices, &m.triangles, dims, min, size).ok()?;
        let mut missing = vec![false; m.triangles.len()];
        for cell in 0..made.cells.len() {
            let has: Vec<u16> = stored.cell_triangles(cell).collect();
            for t in made.cell_triangles(cell).filter(|t| !has.contains(t)) {
                missing[usize::from(t)] = true;
            }
        }
        Some(missing.iter().filter(|t| **t).count())
    }
}

fn extent(vertices: &[[i32; 3]]) -> [i32; 3] {
    std::array::from_fn(|k| {
        let along = || vertices.iter().map(|v| v[k]);
        along().max().unwrap_or(0) - along().min().unwrap_or(0)
    })
}

/// Part of writer 1. As the game's own files have them: 6 for every 32 m along x and z, 2 for every 16 m of height, rounded.
fn cells(vertices: &[[i32; 3]]) -> [u32; 3] {
    let extent = extent(vertices);
    std::array::from_fn(|k| {
        let (size, each) = if k == 1 { (16 * ONE, 2) } else { (32 * ONE, 6) };
        each * u32::try_from((extent[k] + size / 2) / size)
            .unwrap_or(1)
            .max(1)
    })
}

fn check_surfaces(surfaces: &[i16]) -> Result<(), ShapeError> {
    let wrong = surfaces.iter().position(|s| !(-1..=11).contains(s));
    wrong.map_or(Ok(()), |triangle| {
        Err(ShapeError::NoSuchSurface {
            triangle,
            surface: surfaces[triangle],
        })
    })
}

/// `low` and `high`: the corners' bounds, checked already.
fn check_grid(grid: &Grid, low: [i32; 3], high: [i32; 3]) -> Result<(), ShapeError> {
    let no = |why| Err(ShapeError::NotOurs(why));
    let furthest = 2 * i64::from(MAX_REACH);
    for k in 0..3 {
        if (1..LEAST_EXTENT).contains(&(high[k] - low[k])) {
            return Err(ShapeError::TooThin);
        }
        let (from, size) = (i64::from(grid.min[k]), i64::from(grid.size[k]));
        // Level along an axis: all corners have the same number there, to the last bit. Then the game's own grid has the size 0.
        let is_level = low[k] == high[k] && size == 0;
        if size <= 0 && !is_level {
            return no("the size of its grid");
        }
        if from > low[k].into() || from + size < high[k].into() {
            return no("a corner outside of its grid");
        }
        if from < -furthest || from + size > furthest {
            return no("its grid reaches too far");
        }
        if size < LEAST_CELL * i64::from(grid.dims[k]) && !is_level {
            return no("the cells of its grid are too small");
        }
    }
    Ok(())
}

fn check_reach(vertices: &[[i32; 3]]) -> Result<(), ShapeError> {
    let far = vertices.iter().flatten().map(|c| c.saturating_abs()).max();
    match far {
        Some(c) if c > MAX_REACH => Err(ShapeError::TooFar(c)),
        _ => Ok(()),
    }
}

/// Whether three points lie on one line.
fn is_line([a, b, c]: [[i32; 3]; 3]) -> bool {
    let way =
        |p: [i32; 3]| -> [i128; 3] { std::array::from_fn(|k| i128::from(p[k]) - i128::from(a[k])) };
    let (u, v) = (way(b), way(c));
    (0..3).all(|k| {
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        u[i] * v[j] == u[j] * v[i]
    })
}

fn sorted(m: &Hzc) -> Result<(Sorted, LeftOut), ShapeError> {
    let triangles = m.triangles.iter().zip(&m.surfaces);
    let triangles: Vec<([u32; 3], i16)> = triangles.map(|(t, s)| (t.map(u32::from), *s)).collect();
    sort(&m.vertices, &triangles)
}

/// How many of these triangles [`sort`] keeps, if there are more than a shape can have. More of them never make that fewer.
pub(super) fn too_many(triangles: impl Iterator<Item = [[i32; 3]; 3]>) -> Option<usize> {
    let mut all = BTreeSet::new();
    for mut at in triangles.filter(|at| !is_line(*at)) {
        let first = (0..3).min_by_key(|k| at[*k]).unwrap_or(0);
        at.rotate_left(first);
        all.insert(at);
    }
    (all.len() > MAX_TRIANGLES).then_some(all.len())
}

/// Part of writer 1: each corner and each triangle once, in one order.
fn sort(
    corners: &[[i32; 3]],
    triangles: &[([u32; 3], i16)],
) -> Result<(Sorted, LeftOut), ShapeError> {
    // Before anything grows with it.
    if triangles.len() > 4 * MAX_TRIANGLES {
        return Err(ShapeError::TooManyTriangles(triangles.len()));
    }
    let mut left_out = LeftOut::default();
    let mut all: BTreeMap<[[i32; 3]; 3], i16> = BTreeMap::new();
    for (t, (names, surface)) in triangles.iter().enumerate() {
        check_surfaces(&[*surface]).map_err(|_| ShapeError::NoSuchSurface {
            triangle: t,
            surface: *surface,
        })?;
        let mut at = [[0; 3]; 3];
        for (to, name) in at.iter_mut().zip(names) {
            let corner = usize::try_from(*name).ok().and_then(|n| corners.get(n));
            *to = *corner.ok_or(ShapeError::NoSuchCorner(t))?;
        }
        check_reach(&at)?;
        if is_line(at) {
            left_out.without_area += 1;
            continue;
        }
        // The first corner comes first; the direction stays.
        let first = (0..3).min_by_key(|k| at[*k]).unwrap_or(0);
        at.rotate_left(first);
        match all.insert(at, *surface) {
            Some(before) if before != *surface => {
                let two = [before, *surface];
                return Err(ShapeError::TwoSurfaces(two[0], two[1]));
            }
            Some(_) => left_out.twice += 1,
            None => {}
        }
    }
    match all.len() {
        0 => return Err(ShapeError::Empty),
        n if n > MAX_TRIANGLES => return Err(ShapeError::TooManyTriangles(n)),
        _ => {}
    }
    let mut vertices: Vec<[i32; 3]> = all.keys().flatten().copied().collect();
    vertices.sort_unstable();
    vertices.dedup();
    // At most three for each triangle, so they fit, and each is there.
    let name = |v: &[i32; 3]| vertices.binary_search(v).unwrap_or(0) as u16;
    let names = all.keys().map(|t| [name(&t[0]), name(&t[1]), name(&t[2])]);
    let names = names.collect();
    let surfaces = all.values().copied().collect();
    Ok(((vertices, names, surfaces), left_out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    type Given = (Vec<[i32; 3]>, Vec<([u32; 3], i16)>);

    /// A ramp of 32 x 32 m, 2 m high, with a wall of stone at its end: made up, nothing of the game.
    fn ramp() -> Given {
        let at = |x: i32, y: i32, z: i32| [x * ONE, y * ONE, z * ONE];
        let corners = vec![
            at(-16, 0, -16),
            at(16, 0, -16),
            at(16, 2, 16),
            at(-16, 2, 16),
            at(16, 5, 16),
            at(-16, 5, 16),
        ];
        let triangles = vec![
            ([0, 2, 1], 0),
            ([0, 3, 2], 0),
            ([3, 5, 4], 11),
            ([3, 4, 2], 11),
        ];
        (corners, triangles)
    }

    /// Only those that would be written are counted: each once, and none without area. So nothing is refused that has been a shape until now.
    #[test]
    fn too_many_are_those_that_would_be_written() {
        let one = |n: usize| [[n as i32 * 100, 0, 0], [n as i32 * 100, 0, 50], [50, 90, 0]];
        let line = [[0, 0, 0], [1, 1, 1], [2, 2, 2]];
        let turned = |n: usize| {
            let [a, b, c] = one(n);
            [b, c, a]
        };
        let most = || (0..MAX_TRIANGLES).map(one);
        let twice = most().chain((0..MAX_TRIANGLES).map(turned));
        assert_eq!(too_many(twice.chain([line; 9])), None);
        let more = most().chain([one(MAX_TRIANGLES)]);
        let found = too_many(more.clone());
        assert_eq!(found, Some(MAX_TRIANGLES + 1));
        // As the writer says it.
        let corners: Vec<[i32; 3]> = more.flatten().collect();
        let names = (0..corners.len() as u32 / 3).map(|t| ([3 * t, 3 * t + 1, 3 * t + 2], 0));
        let names: Vec<([u32; 3], i16)> = names.collect();
        let e = Shape::by_writer_1(&corners, &names).unwrap_err();
        assert_eq!(e, ShapeError::TooManyTriangles(MAX_TRIANGLES + 1));
    }

    fn built(c: &[[i32; 3]], t: &[([u32; 3], i16)]) -> Shape {
        Shape::build(c, t, None).unwrap().0
    }

    /// **These bytes must never change:** every stored drive on an own shape hangs on them. If this fails, the writer has changed, and with it
    /// what a new file of the same block is worth to its drives. Then the writer is wrong, not the test.
    #[test]
    fn the_bytes_of_a_shape_never_change() {
        let (c, t) = ramp();
        let shape = built(&c, &t);
        assert!(shape.bytes() == include_bytes!("../../tests/data/ramp.hzc"));
        assert_eq!(
            hex(&shape.sum()),
            "6190cb323b03b6544886d84ba4c35ec20fc9ab1a"
        );
        assert_eq!(Shape::read(shape.bytes()), Ok(shape.clone()));
        // A field of 12 x 12 quarters with other heights and surfaces everywhere.
        let mut seed = 1u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) % n
        };
        let at = |i: u32| (i as i32 * 32 / 12 - 16) * ONE + (i as i32 * 32 % 12) * ONE / 12;
        let field = (0..169).map(|n| [at(n / 13), next(3 * 4096) as i32, at(n % 13)]);
        let field: Vec<[i32; 3]> = field.collect();
        let mut quarters = Vec::new();
        for n in (0..168).filter(|n| n % 13 != 12 && n / 13 != 12) {
            quarters.push(([n, n + 1, n + 14], next(12) as i16));
            quarters.push(([n, n + 14, n + 13], next(13) as i16 - 1));
        }
        let field = built(&field, &quarters);
        assert_eq!(field.mesh().triangles.len(), 288);
        assert_eq!(
            hex(&field.sum()),
            "28b9f05e8b03ab80bbf6f9e1c1e5349c13a38c78"
        );
        assert!(shape.has_todays_grid());
        assert_eq!(shape.missing_in_grid(), Some(0));
        let dims = |s: &Shape| s.mesh().grid.as_ref().unwrap().dims;
        assert_eq!(dims(&shape), [6, 2, 6]);
        // Quite level, as a plain road: the grid has the size 0 there.
        let level = built(
            &c[..2]
                .iter()
                .chain(&[[16 * ONE, 0, 16 * ONE]])
                .copied()
                .collect::<Vec<_>>(),
            &[([0, 2, 1], 5)],
        );
        assert_eq!(level.mesh().grid.as_ref().unwrap().size[1], 0);
        // 80 x 80 x 30 m, for how the number of cells is rounded: two and a half lots are three, and 30 m are two.
        let at = |i: u32| i as i32 * 10 * ONE - 40 * ONE;
        let height = |n: u32| (n * 7919 % 31) as i32 * ONE;
        let wide: Vec<[i32; 3]> = (0..81).map(|n| [at(n / 9), height(n), at(n % 9)]).collect();
        let all = (0..80).filter(|n| n % 9 != 8 && n / 9 != 8);
        let two = |n: u32| {
            [
                ([n, n + 1, n + 10], (n % 12) as i16),
                ([n, n + 10, n + 9], 0),
            ]
        };
        let wide = built(&wide, &all.flat_map(two).collect::<Vec<_>>());
        assert_eq!(extent(&wide.mesh().vertices), [80, 30, 80].map(|m| m * ONE));
        assert_eq!(dims(&wide), [18, 4, 18]);
        assert_eq!(
            [hex(&level.sum()), hex(&wide.sum())],
            [
                "d1bc5511ee969374034b43be40b04d12e189b575",
                "1f5542e3f97a630fc249916c17c067f0f1249d7f"
            ]
        );
    }

    /// Whatever [`Shape::build`] makes is read again: it is not only the shapes of the tests that keep the limits for strangers.
    #[test]
    fn what_is_built_is_read() {
        for e in 1..3000 {
            // Three corners, `e` apart along every axis, and along one.
            for c in [
                [[0, 0, 0], [e, 0, e], [0, e, e]],
                [[0, 0, 0], [0, 0, 90_000], [70_000, e, 0]],
            ] {
                match Shape::build(&c, &[([0, 1, 2], 0)], None) {
                    Ok((s, _)) => {
                        assert!(e >= LEAST_EXTENT && s.missing_in_grid() == Some(0), "{e}")
                    }
                    Err(why) => {
                        assert!(e < LEAST_EXTENT && why == ShapeError::TooThin, "{e}: {why}")
                    }
                }
            }
        }
    }

    #[test]
    fn the_order_of_the_lists_changes_nothing() {
        let (mut c, mut t) = ramp();
        let first = built(&c, &t);
        // Other numbers for the corners, one of them there twice, another nobody has; other triangles first, each beginning elsewhere.
        c.reverse();
        let last = c.len() as u32 - 1;
        for (names, _) in &mut t {
            *names = names.map(|n| last - n);
            names.rotate_left(1);
        }
        c.push(c[usize::try_from(t[0].0[0]).unwrap()]);
        t[0].0[0] = last + 1;
        c.push([7, 7, 7]);
        t.rotate_left(2);
        t.push(t[1]);
        t.push(([0, 0, 1], 3));
        let (again, left_out) = Shape::build(&c, &t, None).unwrap();
        assert_eq!(again, first);
        assert_eq!((left_out.without_area, left_out.twice), (1, 1));
        // The other way round it is another shape: it is hit from below.
        t[0].0.swap(0, 1);
        assert!(!Shape::build(&c, &t, None).unwrap().0.is_same_ground(&first));
    }

    #[test]
    fn the_same_triangles_keep_the_file_of_the_last_version() {
        let (c, t) = ramp();
        let new = built(&c, &t);
        // As another writer may have made it: other cells, and the triangles the other way round.
        let m = new.mesh();
        let (mut triangles, mut surfaces) = (m.triangles.clone(), m.surfaces.clone());
        triangles.reverse();
        surfaces.reverse();
        let bytes = write(&Parts {
            vertices: &m.vertices,
            triangles: &triangles,
            grid: Some(&Grid::build(&m.vertices, &triangles, [3, 1, 4]).unwrap()),
            surfaces: &surfaces,
            materials: &[(b"own", b"")],
        });
        let old = Shape::read(&bytes.unwrap()).unwrap();
        assert_ne!(old.sum(), new.sum());
        assert!(old.is_same_ground(&new) && !old.has_todays_grid());
        assert_eq!(Shape::build(&c, &t, Some(&old)).unwrap().0, old);
        // Another surface is another ground.
        let mut other = t.clone();
        other[0].1 = 7;
        let changed = Shape::build(&c, &other, Some(&old)).unwrap().0;
        assert_ne!(changed, old);
        assert!(changed.has_todays_grid());
    }

    #[test]
    fn what_cannot_be_driven_on_says_why() {
        let (c, t) = ramp();
        let why = |c: &[[i32; 3]], t: &[([u32; 3], i16)]| Shape::build(c, t, None).unwrap_err();
        assert_eq!(why(&c, &[]), ShapeError::Empty);
        assert_eq!(why(&c, &[([0, 0, 1], 0)]), ShapeError::Empty);
        assert_eq!(why(&c, &[([0, 1, 6], 0)]), ShapeError::NoSuchCorner(0));
        let surface = |s| ShapeError::NoSuchSurface {
            triangle: 1,
            surface: s,
        };
        assert_eq!(why(&c, &[t[0], ([0, 1, 2], 12)]), surface(12));
        assert_eq!(why(&c, &[t[0], ([0, 1, 2], -2)]), surface(-2));
        let twice = [t[0], ([2, 1, 0], 6)];
        assert_eq!(why(&c, &twice), ShapeError::TwoSurfaces(0, 6));
        let mut far = c.clone();
        far[0][2] = i32::MIN;
        assert_eq!(why(&far, &t), ShapeError::TooFar(i32::MAX));
        let mut thin = c[..3].to_vec();
        thin[2][1] = 50;
        assert_eq!(why(&thin, &t[..1]), ShapeError::TooThin);
        // Quite flat is a road like any other.
        thin[2][1] = 0;
        let flat = built(&thin, &t[..1]);
        assert_eq!(flat.mesh().grid.as_ref().unwrap().size[1], 0);
        assert_eq!(
            why(&c, &vec![t[0]; 9000]),
            ShapeError::TooManyTriangles(9000)
        );
        assert!(why(&c, &twice).to_string().contains("only one can count"));
        // 2049 different ones.
        let many: Vec<[i32; 3]> = (0..2051)
            .map(|i| [i * 64, (i % 7) * 900, (i % 2) * 9000])
            .collect();
        let strip: Vec<([u32; 3], i16)> = (0..2049).map(|i| ([i, i + 1, i + 2], 0)).collect();
        assert_eq!(why(&many, &strip), ShapeError::TooManyTriangles(2049));
        assert_eq!(built(&many, &strip[..2048]).mesh().triangles.len(), 2048);
    }

    #[test]
    fn what_is_too_large_is_said_so() {
        let far = |m: i32, high: i32| {
            let c = [[-m, 0, -m], [m, high, -m], [m, 0, m]].map(|v| v.map(|x| x * ONE));
            Shape::build(&c, &[([0, 1, 2], 0)], None)
        };
        assert!(far(256, 30).is_ok());
        let e = far(256, 250).unwrap_err();
        assert_eq!(e, ShapeError::TooLarge([512, 250, 512]));
        assert!(e.to_string().contains("512 x 250 x 512 m"), "{e}");
    }

    /// Files that [`Shape::build`] never makes, and that could not be refused any more once there is a drive on one.
    #[test]
    fn odd_grids_and_triangles_are_refused() {
        let (c, t) = ramp();
        let m = built(&c, &t).mesh().clone();
        let read = |v: &[[i32; 3]], t: &[[u16; 3]], s: &[i16], g: &Grid| {
            let parts = Parts {
                vertices: v,
                triangles: t,
                grid: Some(g),
                surfaces: s,
                materials: &[(b"own", b"")],
            };
            Shape::read(&write(&parts).unwrap())
        };
        let grid = m.grid.clone().unwrap();
        let with = |change: &dyn Fn(&mut Grid)| {
            let mut g = grid.clone();
            change(&mut g);
            read(&m.vertices, &m.triangles, &m.surfaces, &g)
        };
        assert!(with(&|_| {}).is_ok());
        // As it is, but in a larger room.
        assert!(with(&|g| (g.min[0], g.size[0]) = (-20 * ONE, 40 * ONE)).is_ok());
        let odd: [&dyn Fn(&mut Grid); 7] = [
            &|g| g.size[1] = 1,
            &|g| (g.min[1], g.size[1]) = (0, 2 * ONE),
            &|g| g.min[0] += ONE,
            &|g| g.min[2] = i32::MIN,
            &|g| g.size[2] = i32::MAX,
            &|g| (g.min[0], g.size[0]) = (-600 * ONE, 700 * ONE),
            // It holds all corners, with cells of 7.
            &|g| {
                g.dims = [1, 3000, 1];
                g.cells = vec![crate::hzc::NONE; 3000];
                g.cells[0] = 0;
                let one = |t: u16| crate::hzc::Link {
                    triangle: t,
                    next: if t == 3 { crate::hzc::NONE } else { t + 1 },
                };
                g.links = (0..4).map(one).collect();
            },
        ];
        for (i, change) in odd.iter().enumerate() {
            assert!(
                matches!(with(*change), Err(ShapeError::NotOurs(_))),
                "{i}: {:?}",
                with(*change)
            );
        }
        // Without an area; the same one twice, begun elsewhere, with its surface and with another; a corner twice.
        let more = |t: [u16; 3], s: i16| {
            let (mut all, mut surfaces) = (m.triangles.clone(), m.surfaces.clone());
            all.push(t);
            surfaces.push(s);
            read(&m.vertices, &all, &surfaces, &grid)
        };
        let ([a, b, c], s) = (m.triangles[0], m.surfaces[0]);
        assert!(matches!(more([a, b, b], 0), Err(ShapeError::NotOurs(_))));
        assert!(matches!(more([b, c, a], s), Err(ShapeError::NotOurs(_))));
        assert!(matches!(
            more([b, c, a], s + 1),
            Err(ShapeError::TwoSurfaces(..))
        ));
        assert!(
            more([b, a, c], s).is_ok(),
            "from the other side it is another one"
        );
        let (mut corners, mut all) = (m.vertices.clone(), m.triangles.clone());
        corners.push(corners[usize::from(a)]);
        all[0][0] = corners.len() as u16 - 1;
        assert!(matches!(
            read(&corners, &all, &m.surfaces, &grid),
            Err(ShapeError::NotOurs(_))
        ));
        // Thin, but not flat, with a grid that is good otherwise.
        let mut thin = m.vertices.clone();
        thin.iter_mut().for_each(|v| v[1] = (v[1] / 300).min(50));
        assert_eq!(
            read(&thin, &m.triangles, &m.surfaces, &grid),
            Err(ShapeError::TooThin)
        );
    }

    #[test]
    fn a_file_from_a_stranger_has_to_be_like_ours() {
        let (c, t) = ramp();
        let shape = built(&c, &t);
        let m = shape.mesh();
        let grid = m.grid.clone().unwrap();
        type Changed<'a> = (
            &'a [[i32; 3]],
            Option<&'a Grid>,
            &'a [i16],
            &'a [(&'a [u8], &'a [u8])],
        );
        let read = |(vertices, grid, surfaces, materials): Changed<'_>| {
            let parts = Parts {
                vertices,
                triangles: &m.triangles,
                grid,
                surfaces,
                materials,
            };
            Shape::read(&write(&parts).unwrap())
        };
        let own: &[(&[u8], &[u8])] = &[(b"own", b"")];
        assert!(read((&m.vertices, Some(&grid), &m.surfaces, own)).is_ok());
        let is_refused = |r: Result<Shape, ShapeError>| matches!(r, Err(ShapeError::NotOurs(_)));
        assert!(is_refused(read((&m.vertices, None, &m.surfaces, own))));
        for materials in [
            &[][..],
            &[(&b"Tarmac"[..], &b""[..])],
            &[(b"own", b"float(a)=1")],
            &[(b"own", b""), (b"own", b"")],
        ] {
            let surfaces = if materials.is_empty() {
                &[][..]
            } else {
                &m.surfaces
            };
            assert!(is_refused(read((
                &m.vertices,
                Some(&grid),
                surfaces,
                materials
            ))));
        }
        let mut more = m.vertices.clone();
        more.push([0; 3]);
        assert!(is_refused(read((&more, Some(&grid), &m.surfaces, own))));
        for (k, size) in [(0, 0), (1, -1), (2, i32::MIN)] {
            let mut g = grid.clone();
            g.size[k] = size;
            assert!(is_refused(read((&m.vertices, Some(&g), &m.surfaces, own))));
        }
        let wrong = read((&m.vertices, Some(&grid), &[0, 0, 12, 0], own));
        assert!(matches!(wrong, Err(ShapeError::NoSuchSurface { .. })));
        let mut long = shape.bytes().to_vec();
        long.push(0);
        assert!(matches!(Shape::read(&long), Err(ShapeError::Damaged(_))));
        long.resize(MAX_BYTES + 1, 0);
        assert_eq!(Shape::read(&long), Err(ShapeError::TooLong));
        // A grid that hides a triangle is read, and told.
        let mut hides = grid.clone();
        let of = |g: &Grid, t: u16| g.links.iter().filter(|l| l.triangle == t).count();
        let before = of(&hides, 0);
        assert!(before > 0);
        for l in &mut hides.links {
            l.triangle = l.triangle.max(1);
        }
        let hides = read((&m.vertices, Some(&hides), &m.surfaces, own)).unwrap();
        assert_eq!(hides.missing_in_grid(), Some(1));
    }

    /// Whatever is changed in a file: it is refused, or is a shape that can be written and compared.
    #[test]
    fn hostile_files_never_panic() {
        let (c, t) = ramp();
        let good = built(&c, &t);
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % n
        };
        let mut read = 0;
        for i in 0..20_000 {
            let mut b = good.bytes().to_vec();
            for _ in 0..1 + next(3) {
                let at = next(b.len());
                b[at] = next(256) as u8;
            }
            b.truncate(if i % 9 == 0 { next(b.len()) } else { b.len() });
            if let Ok(shape) = Shape::read(&b) {
                read += 1;
                assert_eq!(shape.bytes(), b);
                assert!(shape.missing_in_grid().is_none_or(|n| n <= 4));
                let _ = (shape.has_todays_grid(), shape.is_same_ground(&good));
            }
        }
        assert!(read > 300, "{read}");
    }
}
