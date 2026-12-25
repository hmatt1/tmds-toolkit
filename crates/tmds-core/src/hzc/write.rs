//! Writing a `.hzc` file: the grid as the game's own `CollisionMesh::buildGrid` makes it (`docs/formats/hzc.md` 4), and the bytes in the order in
//! which `CollisionMesh::load` reads them (2).

use super::{Grid, Hzc, Link, MAGIC, NONE};
use crate::tracks::fx::hw_div64;

/// Why there is no grid for these corners and triangles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GridError {
    #[error("a mesh needs a corner, a triangle and a cell")]
    Empty,
    #[error("triangle {triangle} names a corner that does not exist")]
    NoSuchCorner { triangle: usize },
    #[error("the corners are more than {} apart", MAX_EXTENT / 4096)]
    TooLarge,
    #[error("a grid has {MAX_CELLS} cells at most")]
    TooManyCells,
    /// The margin around it is then rounded to nothing, and the game would write behind the last cell.
    #[error("it is less than 0.013 thick, but not flat")]
    TooThin,
    #[error("its grid has more than 65 535 entries")]
    TooManyLinks,
}

/// Larger ones are not made: far beyond a track, and far from where the game's numbers overflow.
const MAX_EXTENT: i64 = 4096 << 12;

/// The most cells of a grid that is made here. The largest of the game has 10 080.
pub const MAX_CELLS: u64 = 1 << 16;

/// As `clipPolygonToPlane`'s: a triangle cut by six planes has nine corners at most.
type Polygon = ([[i32; 3]; 16], usize);

/// The part of a polygon at `sign * v[axis] + 0.5 >= 0` (`clipPolygonToPlane`, with one of the cube's planes).
fn clip((corners, count): &Polygon, axis: usize, sign: i32) -> Polygon {
    let mut out: Polygon = ([[0; 3]; 16], 0);
    let mut put = |v: [i32; 3]| {
        if let Some(place) = out.0.get_mut(out.1) {
            *place = v;
            out.1 += 1;
        }
    };
    let distance = |v: &[i32; 3]| v[axis].wrapping_mul(sign).wrapping_add(0x800);
    let mut before = count.wrapping_sub(1);
    for (i, now) in corners.iter().enumerate().take(*count) {
        let Some(last) = corners.get(before) else {
            break;
        };
        let (a, b) = (distance(last), distance(now));
        if a >= 0 {
            put(*last);
        }
        if (a < 0) != (b < 0) {
            let (a, b) = (a.wrapping_abs(), b.wrapping_abs());
            // One of the two is not 0.
            let t = (i64::from(a) << 24) / i64::from(a.wrapping_add(b)).max(1);
            put(std::array::from_fn(|k| {
                let way = i64::from(now[k].wrapping_sub(last[k]));
                last[k].wrapping_add((t.wrapping_mul(way) >> 24) as i32)
            }));
        }
        before = i;
    }
    out
}

/// `triangleOverlapsUnitCube`.
fn overlaps(centre: [i32; 3], triangle: &[[i32; 3]; 3]) -> bool {
    let mut polygon: Polygon = ([[0; 3]; 16], 3);
    for (to, from) in polygon.0.iter_mut().zip(triangle) {
        *to = std::array::from_fn(|k| from[k].wrapping_sub(centre[k]));
    }
    for axis in 0..3 {
        for sign in [1, -1] {
            polygon = clip(&polygon, axis, sign);
            if polygon.1 == 0 {
                return false;
            }
        }
    }
    true
}

/// A number times one with 32 more fraction bits, rounded.
fn wide(v: i32, by: i64) -> i64 {
    by.wrapping_mul(i64::from(v)).wrapping_add(1 << 31) >> 32
}

impl Grid {
    /// The grid that the game makes of a mesh, with so many cells along x, y and z. **Part of `Shape::by_writer_1`:** what it makes never changes.
    ///
    /// # Errors
    /// [`GridError`], also where the game would write outside its own memory.
    pub fn build(
        vertices: &[[i32; 3]],
        triangles: &[[u16; 3]],
        dims: [u32; 3],
    ) -> Result<Self, GridError> {
        if vertices.is_empty() || triangles.is_empty() {
            return Err(GridError::Empty);
        }
        let (mut low, mut high) = ([i32::MAX; 3], [i32::MIN; 3]);
        for v in vertices {
            for k in 0..3 {
                low[k] = low[k].min(v[k]);
                high[k] = high[k].max(v[k]);
            }
        }
        let is_far = |k: usize| i64::from(high[k]) - i64::from(low[k]) > MAX_EXTENT;
        let is_away = |v: i32| i64::from(v).abs() > MAX_EXTENT;
        if (0..3).any(|k| is_far(k) || is_away(low[k]) || is_away(high[k])) {
            return Err(GridError::TooLarge);
        }
        // A hundredth of its size around it, on each side.
        let hundredth = hw_div64(1 << 44, 0x64000);
        let extent: [i32; 3] = std::array::from_fn(|k| high[k] - low[k]);
        let margin = extent.map(|e| wide(e, hundredth) as i32);
        if (0..3).any(|k| extent[k] > 0 && margin[k] == 0) {
            return Err(GridError::TooThin);
        }
        let min: [i32; 3] = std::array::from_fn(|k| low[k] - margin[k]);
        let size: [i32; 3] = std::array::from_fn(|k| extent[k] + 2 * margin[k]);
        Self::build_in(vertices, triangles, dims, min, size)
    }

    /// The same with the grid in a place that is known already.
    pub(crate) fn build_in(
        vertices: &[[i32; 3]],
        triangles: &[[u16; 3]],
        dims: [u32; 3],
        min: [i32; 3],
        size: [i32; 3],
    ) -> Result<Self, GridError> {
        let product = dims.iter().try_fold(1u64, |n, &d| n.checked_mul(d.into()));
        let product = match product {
            Some(0) => return Err(GridError::Empty),
            Some(n) if n <= MAX_CELLS => n,
            _ => return Err(GridError::TooManyCells),
        };
        let per_unit: [i64; 3] =
            std::array::from_fn(|k| hw_div64(i64::from(dims[k]) << 44, size[k]));

        let mut cells = vec![NONE; product as usize];
        let mut links: Vec<Link> = Vec::new();
        for (t, corners) in triangles.iter().enumerate() {
            let mut placed = [[0; 3]; 3];
            for (to, &corner) in placed.iter_mut().zip(corners) {
                let v = vertices
                    .get(usize::from(corner))
                    .ok_or(GridError::NoSuchCorner { triangle: t })?;
                *to = std::array::from_fn(|k| wide(v[k].wrapping_sub(min[k]), per_unit[k]) as i32);
            }
            let cell = |k: usize, v: Option<i32>| {
                let cell = u32::try_from(v.unwrap_or(-1) >> 12).ok();
                cell.filter(|c| *c < dims[k]).ok_or(GridError::TooThin)
            };
            let (mut from, mut to) = ([0; 3], [0; 3]);
            for k in 0..3 {
                from[k] = cell(k, placed.iter().map(|v| v[k]).min())?;
                to[k] = cell(k, placed.iter().map(|v| v[k]).max())?;
            }
            let triangle = u16::try_from(t).map_err(|_| GridError::TooManyLinks)?;
            for x in from[0]..=to[0] {
                for y in from[1]..=to[1] {
                    for z in from[2]..=to[2] {
                        // Below 2^16, since the cells are.
                        let centre = [x, y, z].map(|c| ((c << 12) + 0x800) as i32);
                        if !overlaps(centre, &placed) {
                            continue;
                        }
                        let new = u16::try_from(links.len())
                            .ok()
                            .filter(|n| *n != NONE)
                            .ok_or(GridError::TooManyLinks)?;
                        let at = x + y * dims[0] + z * dims[0] * dims[1];
                        let head = &mut cells[at as usize];
                        links.push(Link {
                            triangle,
                            next: std::mem::replace(head, new),
                        });
                    }
                }
            }
        }
        Ok(Self {
            cells,
            dims,
            min,
            size,
            links,
        })
    }
}

/// What a file is made of. Every list has to be as long as the format can say; [`write`] cuts nothing.
#[derive(Debug, Clone, Copy)]
pub struct Parts<'a> {
    pub vertices: &'a [[i32; 3]],
    pub triangles: &'a [[u16; 3]],
    pub grid: Option<&'a Grid>,
    /// One for each triangle; empty without materials.
    pub surfaces: &'a [i16],
    /// Name and value string of each material.
    pub materials: &'a [(&'a [u8], &'a [u8])],
}

/// The bytes. `None` if a list is longer than its count can say, or the surfaces do not fit the triangles.
pub fn write(p: &Parts<'_>) -> Option<Vec<u8>> {
    let short = |n: usize| u16::try_from(n).ok().map(u16::to_le_bytes);
    let mut out = MAGIC.to_le_bytes().to_vec();
    out.extend(short(p.vertices.len())?);
    out.extend(short(p.triangles.len())?);
    out.extend(short(p.materials.len())?);
    let words = |out: &mut Vec<u8>, v: &[i32]| out.extend(v.iter().flat_map(|w| w.to_le_bytes()));
    for v in p.vertices {
        words(&mut out, v);
    }
    out.extend(p.triangles.iter().flatten().flat_map(|c| c.to_le_bytes()));
    match p.grid {
        None => words(&mut out, &[0]),
        Some(g) => {
            words(&mut out, &[i32::try_from(g.cells.len()).ok()?]);
            out.extend(g.cells.iter().flat_map(|c| c.to_le_bytes()));
            out.extend(g.dims.iter().flat_map(|d| d.to_le_bytes()));
            words(&mut out, &g.min);
            words(&mut out, &g.size);
            out.extend(u32::try_from(g.links.len()).ok()?.to_le_bytes());
            let links = g.links.iter().flat_map(|l| [l.triangle, l.next]);
            out.extend(links.flat_map(u16::to_le_bytes));
        }
    }
    let wanted = if p.materials.is_empty() {
        0
    } else {
        p.triangles.len()
    };
    if p.surfaces.len() != wanted {
        return None;
    }
    out.extend(p.surfaces.iter().flat_map(|s| s.to_le_bytes()));
    for text in p.materials.iter().flat_map(|(name, values)| [name, values]) {
        out.extend(short(text.len())?);
        out.extend(*text);
    }
    Some(out)
}

impl Hzc {
    /// The file again, from what was read of it. `None` as for [`write`], which a mesh that was read never is.
    pub fn to_bytes(&self) -> Option<Vec<u8>> {
        let materials = self.materials.iter();
        let materials: Vec<(&[u8], &[u8])> =
            materials.map(|m| (&m.name[..], &m.values[..])).collect();
        write(&Parts {
            vertices: &self.vertices,
            triangles: &self.triangles,
            grid: self.grid.as_ref(),
            surfaces: &self.surfaces,
            materials: &materials,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: i32 = 4096;

    /// A flat square of 32 x 32 with a roof above one half.
    fn mesh() -> (Vec<[i32; 3]>, Vec<[u16; 3]>) {
        let at = |x: i32, y: i32, z: i32| [x * ONE, y * ONE, z * ONE];
        let vertices = vec![
            at(-16, 0, -16),
            at(16, 0, -16),
            at(16, 0, 16),
            at(-16, 0, 16),
            at(-1, 5, -16),
            at(-1, 5, 16),
        ];
        (vertices, vec![[0, 2, 1], [0, 3, 2], [0, 4, 5], [0, 5, 3]])
    }

    #[test]
    fn each_triangle_is_in_the_cells_it_touches_the_last_one_first() {
        let (v, t) = mesh();
        let g = Grid::build(&v, &t, [2, 2, 2]).unwrap();
        // A hundredth on each side.
        assert_eq!(g.min, [-16 * ONE - 1311, -205, -16 * ONE - 1311]);
        assert_eq!(g.size, [32 * ONE + 2622, 5 * ONE + 410, 32 * ONE + 2622]);
        let at =
            |x, y, z| -> Vec<u16> { g.cell_triangles(g.cell_index(x, y, z).unwrap()).collect() };
        assert_eq!(at(0, 0, 0), [3, 2, 1, 0]);
        assert_eq!(at(1, 0, 0), [1, 0], "the roof ends in the middle");
        assert_eq!(at(1, 1, 1), [] as [u16; 0]);
        assert_eq!(at(0, 1, 1), [3, 2]);
    }

    #[test]
    fn what_is_written_is_read_again() {
        let (v, t) = mesh();
        let grid = Grid::build(&v, &t, [6, 2, 6]).unwrap();
        let mut parts = Parts {
            vertices: &v,
            triangles: &t,
            grid: Some(&grid),
            surfaces: &[0, -1, 7, 11],
            materials: &[(b"own", b"")],
        };
        let bytes = write(&parts).unwrap();
        let read = Hzc::parse(&bytes).unwrap();
        assert_eq!((&read.vertices, &read.triangles), (&v, &t));
        assert_eq!(read.grid.as_ref(), Some(&grid));
        assert_eq!((read.surface(1), read.surface(3)), (-1, 11));
        assert_eq!(read.to_bytes().as_ref(), Some(&bytes));
        parts.surfaces = &[0];
        assert_eq!(write(&parts), None);
        parts.materials = &[];
        assert_eq!(write(&parts), None);
        parts.surfaces = &[];
        parts.grid = None;
        let bytes = write(&parts).unwrap();
        assert_eq!(Hzc::parse(&bytes).unwrap().to_bytes(), Some(bytes));
    }

    #[test]
    fn no_grid_where_the_game_would_write_outside_its_cells() {
        let (mut v, t) = mesh();
        assert_eq!(Grid::build(&[], &t, [1; 3]), Err(GridError::Empty));
        assert_eq!(Grid::build(&v, &t, [6, 0, 6]), Err(GridError::Empty));
        assert_eq!(
            Grid::build(&v, &t, [256, 256, 2]),
            Err(GridError::TooManyCells)
        );
        let wrong = GridError::NoSuchCorner { triangle: 0 };
        assert_eq!(Grid::build(&v[..2], &t, [2; 3]), Err(wrong));
        // Quite flat is allowed: the divider gives -1 for a division by 0, and everything falls into the first row.
        v.truncate(4);
        let flat = Grid::build(&v, &t[..2], [2; 3]).unwrap();
        assert!(flat.cells[2..4].iter().all(|c| *c == NONE));
        v[0][1] = 50;
        assert_eq!(Grid::build(&v, &t[..2], [2; 3]), Err(GridError::TooThin));
        v[0][1] = 51;
        assert!(Grid::build(&v, &t[..2], [2; 3]).is_ok());
        v[0][1] = i32::MIN;
        assert_eq!(Grid::build(&v, &t[..2], [2; 3]), Err(GridError::TooLarge));
        let many = vec![[0, 1, 2]; 40_000];
        let (v, _) = mesh();
        assert_eq!(
            Grid::build(&v, &many, [2, 1, 1]),
            Err(GridError::TooManyLinks)
        );
    }
}
