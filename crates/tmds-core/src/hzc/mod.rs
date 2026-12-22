//! Collision meshes (`.hzc`) as `CollisionMesh::load` reads them. Spec: `docs/formats/hzc.md`.
//!
//! - [`Hzc::parse`]: header, vertices, triangles, the grid (cells, dims, bounds, links) and, when the file has
//!   materials, the per-triangle surfaces and the materials, with every count bounded by the bytes left before
//!   anything is allocated and every index checked (spec §2.1). L1: the fields must end exactly at the end of the
//!   file; [`Hzc::layout`] lists them.
//! - [`material`]: the material value-string grammar (`parseMaterialValues`).
//! - [`SurfaceType`]: what the per-triangle value means (the car's surface, not a material index).
//!
//! Coordinates stay fx32 (`1.0 = 4096`).
//!
//! ```no_run
//! # fn demo(bytes: &[u8]) -> Result<(), tmds_core::hzc::HzcError> {
//! let mesh = tmds_core::hzc::Hzc::parse(bytes)?;
//! for (t, tri) in mesh.triangles.iter().enumerate() {
//!     println!("{t}: {tri:?} surface {:?}", mesh.surface(t));
//! }
//! # Ok(()) }
//! ```

pub mod material;

pub use material::{
    BoolProperty, FloatProperty, Malformed, MaterialProperties, StringProperty, StrtodValue,
    atof_fx32, c_strtod, normalize_name, parse_material_values,
};

use crate::bytes;

/// `hdr[0]` must be this (`CollisionMesh::load`).
pub const MAGIC: u16 = 0x010C;
/// "No link" in `cells` and in a link's `next`.
pub const NONE: u16 = 0xFFFF;
/// Header bytes.
pub const HEADER_SIZE: usize = 8;

/// Errors from parsing a `.hzc` file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HzcError {
    #[error("{what}: {len} bytes at {offset:#x} are past the end of the data ({size} bytes)")]
    OutOfBounds {
        what: &'static str,
        offset: usize,
        len: usize,
        size: usize,
    },
    #[error("magic is {found:#06x}, expected {MAGIC:#06x}")]
    BadMagic { found: u16 },
    #[error("{what} is 0 (the game fails to load the mesh)")]
    ZeroCount { what: &'static str },
    #[error("nCells is {n_cells}, but the grid dimensions {dims:?} give {product} cells")]
    CellCount {
        n_cells: i32,
        dims: [u32; 3],
        product: u64,
    },
    #[error("{what} {index}: {value} is out of range ({count} entries)")]
    IndexOutOfRange {
        what: &'static str,
        index: usize,
        value: usize,
        count: usize,
    },
    #[error("grid link {link} is on a cycle of `next` links")]
    LinkCycle { link: usize },
    #[error("{trailing} trailing bytes after the last field at {offset:#x}")]
    TrailingBytes { offset: usize, trailing: usize },
}

/// One field of the file, for L1 accounting ([`Hzc::layout`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// What it is (`"header"`, `"vertices"`, `"material 0 name"`, ...).
    pub what: String,
    /// Offset in the file.
    pub offset: usize,
    /// Length in bytes.
    pub len: usize,
}

/// A grid link (`GridCellLink`): one triangle of a cell's chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    /// Triangle index.
    pub triangle: u16,
    /// Next link of the chain, [`NONE`] at its end.
    pub next: u16,
}

/// The acceleration grid (spec §4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grid {
    /// First link of each cell, [`NONE`] = empty; index `x + y·dims[0] + z·dims[0]·dims[1]`.
    pub cells: Vec<u16>,
    /// Cell counts along x, y, z.
    pub dims: [u32; 3],
    /// Grid origin (fx32).
    pub min: [i32; 3],
    /// Grid extent (fx32).
    pub size: [i32; 3],
    /// Links.
    pub links: Vec<Link>,
}

impl Grid {
    /// The cell index of (x, y, z), or `None` outside the grid.
    #[must_use]
    pub fn cell_index(&self, x: u32, y: u32, z: u32) -> Option<usize> {
        let [dx, dy, dz] = self.dims;
        if x >= dx || y >= dy || z >= dz {
            return None;
        }
        // Below dx·dy·dz < 2^96, so `u128` cannot overflow even for a hand-built grid ([`Hzc::parse`] rejects such
        // dims).
        let i = u128::from(x)
            + u128::from(y) * u128::from(dx)
            + u128::from(z) * u128::from(dx) * u128::from(dy);
        usize::try_from(i).ok().filter(|&i| i < self.cells.len())
    }

    /// The triangles of cell `cell`, following its chain. Chains are checked acyclic and in range by
    /// [`Hzc::parse`], so this ends; it is also capped at the number of links.
    pub fn cell_triangles(&self, cell: usize) -> impl Iterator<Item = u16> + '_ {
        let mut at = self.cells.get(cell).copied().unwrap_or(NONE);
        let mut left = self.links.len();
        std::iter::from_fn(move || {
            if at == NONE || left == 0 {
                return None;
            }
            left -= 1;
            let link = self.links.get(usize::from(at))?;
            at = link.next;
            Some(link.triangle)
        })
    }

    /// Bounds of cell (x, y, z) in fx32 as `(min, max)`, computed in `i64` (`min + size · i / dims`).
    #[must_use]
    pub fn cell_bounds(&self, x: u32, y: u32, z: u32) -> ([i64; 3], [i64; 3]) {
        // Widened: the `+ 1` of the upper bound cannot wrap for x, y or z = u32::MAX, and min + size · i fits i128
        // (it is clamped to i64 only for cells far outside the grid).
        let c = [x, y, z].map(i128::from);
        let at = |axis: usize, i: i128| {
            let d = i128::from(self.dims[axis].max(1));
            let v = i128::from(self.min[axis]) + i128::from(self.size[axis]) * i / d;
            i64::try_from(v).unwrap_or(if v < 0 { i64::MIN } else { i64::MAX })
        };
        (
            std::array::from_fn(|a| at(a, c[a])),
            std::array::from_fn(|a| at(a, c[a] + 1)),
        )
    }
}

/// A material: name and value string as stored, and the parsed properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Material {
    /// The name bytes as stored (no NUL in the file; the game uses them up to the first NUL, normalized).
    pub name: Vec<u8>,
    /// The value-string bytes as stored.
    pub values: Vec<u8>,
    /// What `parseMaterialValues` makes of [`Material::values`].
    pub properties: MaterialProperties,
}

impl Material {
    /// The name as the game's `NameId` holds it: up to the first NUL, normalized.
    #[must_use]
    pub fn game_name(&self) -> Vec<u8> {
        normalize_name(material::c_str(&self.name))
    }
}

/// The car's surface type (`SurfaceType`, spec §5); the per-triangle value of a mesh with materials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceType {
    Tarmac,
    Grass,
    Gravel,
    Sand,
    Rumble,
    Dirt,
    Wood,
    SpeedBoost,
    SpeedTrap,
    LoopDeLoop,
    HalfLoop,
    Stone,
}

impl SurfaceType {
    /// All, by value 0..=11.
    pub const ALL: [Self; 12] = [
        Self::Tarmac,
        Self::Grass,
        Self::Gravel,
        Self::Sand,
        Self::Rumble,
        Self::Dirt,
        Self::Wood,
        Self::SpeedBoost,
        Self::SpeedTrap,
        Self::LoopDeLoop,
        Self::HalfLoop,
        Self::Stone,
    ];

    /// The type of a stored value: `None` for −1 (no surface) and for values the game has no entry for (< −1
    /// or ≥ 12, which would index past `surfaceParams`).
    #[must_use]
    pub fn from_value(v: i16) -> Option<Self> {
        usize::try_from(v)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
    }

    /// The stored value.
    #[must_use]
    pub fn value(self) -> i16 {
        self as i16
    }

    /// Display name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Tarmac => "Tarmac",
            Self::Grass => "Grass",
            Self::Gravel => "Gravel",
            Self::Sand => "Sand",
            Self::Rumble => "Rumble",
            Self::Dirt => "Dirt",
            Self::Wood => "Wood",
            Self::SpeedBoost => "SpeedBoost",
            Self::SpeedTrap => "SpeedTrap",
            Self::LoopDeLoop => "LoopDeLoop",
            Self::HalfLoop => "HalfLoop",
            Self::Stone => "Stone",
        }
    }
}

/// A parsed `.hzc` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hzc {
    /// Vertices, fx32 (x, y, z).
    pub vertices: Vec<[i32; 3]>,
    /// Triangles: three vertex indices each (all checked < `vertices.len()`).
    pub triangles: Vec<[u16; 3]>,
    /// The raw `nCells`.
    pub n_cells: i32,
    /// The grid, when `nCells ≠ 0`.
    pub grid: Option<Grid>,
    /// `nMats` from the header.
    pub n_mats: u16,
    /// One value per triangle when `nMats ≠ 0`, else empty (every triangle reports −1).
    pub surfaces: Vec<i16>,
    /// The materials (`nMats` of them).
    pub materials: Vec<Material>,
    layout: Vec<Field>,
    size: usize,
}

struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
    layout: Vec<Field>,
}

impl<'a> Cursor<'a> {
    fn left(&self) -> usize {
        self.data.len().saturating_sub(self.at)
    }

    /// Takes `count · each` bytes, checked against the bytes left before anything is allocated.
    fn take(&mut self, what: &str, count: usize, each: usize) -> Result<&'a [u8], HzcError> {
        let oob = |len| HzcError::OutOfBounds {
            what: "field",
            offset: self.at,
            len,
            size: self.data.len(),
        };
        let len = count.checked_mul(each).ok_or_else(|| oob(usize::MAX))?;
        let s = bytes::slice(self.data, self.at, len).ok_or_else(|| oob(len))?;
        self.layout.push(Field {
            what: what.to_owned(),
            offset: self.at,
            len,
        });
        self.at += len;
        Ok(s)
    }

    fn u16(&mut self, what: &str) -> Result<u16, HzcError> {
        let s = self.take(what, 1, 2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }

    fn u32(&mut self, what: &str) -> Result<u32, HzcError> {
        let s = self.take(what, 1, 4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn vec3(&mut self, what: &str) -> Result<[i32; 3], HzcError> {
        let s = self.take(what, 3, 4)?;
        Ok(read_vec3(s))
    }
}

fn read_vec3(s: &[u8]) -> [i32; 3] {
    std::array::from_fn(|i| {
        let b = s.get(i * 4..i * 4 + 4).unwrap_or(&[0; 4]);
        i32::from_le_bytes([b[0], b[1], b[2], b[3]])
    })
}

fn u16s(s: &[u8]) -> impl Iterator<Item = u16> + '_ {
    s.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c))
}

impl Hzc {
    /// Parses a whole file and checks the decoder rules of spec §2.1: magic, nonzero vertex and triangle counts,
    /// vertex indices, `nCells` = 0 or the product of `dims`, cells and links in range, link chains acyclic,
    /// material lengths within the file, and no trailing bytes (L1).
    ///
    /// # Errors
    /// [`HzcError`] for the first rule broken.
    pub fn parse(data: &[u8]) -> Result<Self, HzcError> {
        let mut c = Cursor {
            data,
            at: 0,
            layout: Vec::new(),
        };
        let hdr = c.take("header", 1, HEADER_SIZE)?;
        let field = |i: usize| bytes::u16_at(hdr, 2 * i).unwrap_or(0);
        let (magic, n_verts, n_tris, n_mats) = (field(0), field(1), field(2), field(3));
        if magic != MAGIC {
            return Err(HzcError::BadMagic { found: magic });
        }
        if n_verts == 0 {
            return Err(HzcError::ZeroCount { what: "nVerts" });
        }
        if n_tris == 0 {
            return Err(HzcError::ZeroCount { what: "nTris" });
        }
        let vs = c.take("vertices", usize::from(n_verts), 12)?;
        let vertices: Vec<[i32; 3]> = vs
            .as_chunks::<12>()
            .0
            .iter()
            .map(|c| read_vec3(c))
            .collect();
        let ts = c.take("triangles", usize::from(n_tris), 6)?;
        let mut triangles = Vec::with_capacity(usize::from(n_tris));
        for (i, t) in ts.as_chunks::<6>().0.iter().enumerate() {
            let tri = [
                u16::from_le_bytes([t[0], t[1]]),
                u16::from_le_bytes([t[2], t[3]]),
                u16::from_le_bytes([t[4], t[5]]),
            ];
            if let Some(&v) = tri.iter().find(|&&v| v >= n_verts) {
                return Err(HzcError::IndexOutOfRange {
                    what: "triangle",
                    index: i,
                    value: usize::from(v),
                    count: usize::from(n_verts),
                });
            }
            triangles.push(tri);
        }
        let n_cells = c.u32("nCells")? as i32;
        let grid = if n_cells == 0 {
            None
        } else {
            Some(Self::parse_grid(&mut c, n_cells, n_tris)?)
        };
        let mut surfaces = Vec::new();
        let mut materials = Vec::new();
        if n_mats != 0 {
            let ss = c.take("triangle surfaces", usize::from(n_tris), 2)?;
            surfaces = u16s(ss).map(|v| v as i16).collect();
            // Each material takes at least its two length fields.
            if c.left() / 4 < usize::from(n_mats) {
                return Err(HzcError::OutOfBounds {
                    what: "materials",
                    offset: c.at,
                    len: usize::from(n_mats) * 4,
                    size: data.len(),
                });
            }
            materials.reserve_exact(usize::from(n_mats));
            for i in 0..usize::from(n_mats) {
                let nlen = c.u16(&format!("material {i} name length"))?;
                let name = c.take(&format!("material {i} name"), usize::from(nlen), 1)?;
                let vlen = c.u16(&format!("material {i} values length"))?;
                let values = c.take(&format!("material {i} values"), usize::from(vlen), 1)?;
                materials.push(Material {
                    name: name.to_vec(),
                    values: values.to_vec(),
                    properties: parse_material_values(values),
                });
            }
        }
        if c.at != data.len() {
            return Err(HzcError::TrailingBytes {
                offset: c.at,
                trailing: data.len() - c.at,
            });
        }
        Ok(Self {
            vertices,
            triangles,
            n_cells,
            grid,
            n_mats,
            surfaces,
            materials,
            layout: c.layout,
            size: data.len(),
        })
    }

    fn parse_grid(c: &mut Cursor<'_>, n_cells: i32, n_tris: u16) -> Result<Grid, HzcError> {
        // A negative count can never be the product of three u32: report it against the dims below, but bound the
        // read first (the cells come before the dims in the file).
        let count = usize::try_from(n_cells).map_err(|_| HzcError::CellCount {
            n_cells,
            dims: [0; 3],
            product: 0,
        })?;
        let cs = c.take("cells", count, 2)?;
        let cells: Vec<u16> = u16s(cs).collect();
        let d = c.take("dims", 3, 4)?;
        let dims = read_vec3(d).map(|v| v as u32);
        let product = dims
            .iter()
            .try_fold(1u64, |p, &v| p.checked_mul(u64::from(v)))
            .unwrap_or(u64::MAX);
        if product != count as u64 {
            return Err(HzcError::CellCount {
                n_cells,
                dims,
                product,
            });
        }
        let min = c.vec3("gridMin")?;
        let size = c.vec3("gridSize")?;
        let n_links = bytes::usize_from(c.u32("nLinks")?);
        let ls = c.take("links", n_links, 4)?;
        let links: Vec<Link> = ls
            .as_chunks::<4>()
            .0
            .iter()
            .map(|l| Link {
                triangle: u16::from_le_bytes([l[0], l[1]]),
                next: u16::from_le_bytes([l[2], l[3]]),
            })
            .collect();
        for (i, &cell) in cells.iter().enumerate() {
            if cell != NONE && usize::from(cell) >= links.len() {
                return Err(HzcError::IndexOutOfRange {
                    what: "cell",
                    index: i,
                    value: usize::from(cell),
                    count: links.len(),
                });
            }
        }
        for (i, l) in links.iter().enumerate() {
            if l.triangle >= n_tris {
                return Err(HzcError::IndexOutOfRange {
                    what: "link triangle",
                    index: i,
                    value: usize::from(l.triangle),
                    count: usize::from(n_tris),
                });
            }
            if l.next != NONE && usize::from(l.next) >= links.len() {
                return Err(HzcError::IndexOutOfRange {
                    what: "link next",
                    index: i,
                    value: usize::from(l.next),
                    count: links.len(),
                });
            }
        }
        check_acyclic(&links)?;
        Ok(Grid {
            cells,
            dims,
            min,
            size,
            links,
        })
    }

    /// The file's fields in order, each with offset and length. They tile the file exactly (L1).
    #[must_use]
    pub fn layout(&self) -> &[Field] {
        &self.layout
    }

    /// File size in bytes.
    #[must_use]
    pub fn size(&self) -> usize {
        self.size
    }

    /// The surface value the game reports for triangle `t`: `triangleSurfaces[t]`, or −1 when the mesh has no
    /// materials (and for `t` out of range).
    #[must_use]
    pub fn surface(&self, t: usize) -> i16 {
        if self.n_mats == 0 {
            return -1;
        }
        self.surfaces.get(t).copied().unwrap_or(-1)
    }

    /// `(min, max)` over all vertices (fx32).
    #[must_use]
    pub fn bounds(&self) -> ([i32; 3], [i32; 3]) {
        let mut lo = [i32::MAX; 3];
        let mut hi = [i32::MIN; 3];
        for v in &self.vertices {
            for a in 0..3 {
                lo[a] = lo[a].min(v[a]);
                hi[a] = hi[a].max(v[a]);
            }
        }
        (lo, hi)
    }

    /// Distinct undirected edges `(a, b)` with `a < b` (vertex indices), each with the surface of the first
    /// triangle (in file order) that has it. For drawing the mesh as lines.
    #[must_use]
    pub fn edges(&self) -> Vec<(u16, u16, i16)> {
        let mut seen = std::collections::HashSet::with_capacity(self.triangles.len() * 3);
        let mut out = Vec::with_capacity(self.triangles.len() * 3);
        for (t, tri) in self.triangles.iter().enumerate() {
            let s = self.surface(t);
            for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                let e = (a.min(b), a.max(b));
                if seen.insert(e) {
                    out.push((e.0, e.1, s));
                }
            }
        }
        out
    }
}

/// Every `next` chain ends at [`NONE`]: the links form a functional graph; colour it in O(links).
fn check_acyclic(links: &[Link]) -> Result<(), HzcError> {
    const NEW: u8 = 0;
    const ON_PATH: u8 = 1;
    const DONE: u8 = 2;
    let mut state = vec![NEW; links.len()];
    let mut path = Vec::new();
    for start in 0..links.len() {
        if state[start] != NEW {
            continue;
        }
        let mut at = start;
        loop {
            match state.get(at).copied() {
                Some(NEW) => {
                    state[at] = ON_PATH;
                    path.push(at);
                    let next = links[at].next;
                    if next == NONE {
                        break;
                    }
                    at = usize::from(next);
                }
                Some(ON_PATH) => return Err(HzcError::LinkCycle { link: at }),
                _ => break,
            }
        }
        for p in path.drain(..) {
            state[p] = DONE;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(triangle: u16, next: u16) -> Link {
        Link { triangle, next }
    }

    #[test]
    fn cycles_are_found_in_linear_time() {
        assert!(check_acyclic(&[link(0, 1), link(0, NONE), link(0, 0)]).is_ok());
        assert_eq!(
            check_acyclic(&[link(0, 1), link(0, 2), link(0, 1)]),
            Err(HzcError::LinkCycle { link: 1 })
        );
        assert_eq!(
            check_acyclic(&[link(0, 0)]),
            Err(HzcError::LinkCycle { link: 0 })
        );
    }

    #[test]
    fn cell_bounds_do_not_wrap() {
        // D5: the upper bound of cell u32::MAX is computed in i64 (it used to add 1 in u32).
        let g = Grid {
            cells: Vec::new(),
            dims: [1, 1, 1],
            min: [i32::MIN, 0, i32::MAX],
            size: [i32::MAX, i32::MIN, i32::MAX],
            links: Vec::new(),
        };
        let (lo, hi) = g.cell_bounds(u32::MAX, u32::MAX, u32::MAX);
        let m = i64::from(u32::MAX);
        assert_eq!(lo[0], i64::from(i32::MIN) + i64::from(i32::MAX) * m);
        assert_eq!(hi[0], i64::from(i32::MIN) + i64::from(i32::MAX) * (m + 1));
        assert_eq!(hi[1], i64::from(i32::MIN) * (m + 1));
        assert_eq!(hi[2], i64::from(i32::MAX) + i64::from(i32::MAX) * (m + 1));
        // min + size · (u32::MAX + 1) below i64::MIN saturates instead of wrapping.
        let g = Grid {
            min: [i32::MIN; 3],
            size: [i32::MIN; 3],
            ..g
        };
        assert_eq!(g.cell_bounds(u32::MAX, 0, 0).1[0], i64::MIN);
        // Inside the grid the bounds are exact.
        assert_eq!(
            g.cell_bounds(0, 0, 0),
            ([i64::from(i32::MIN); 3], [2 * i64::from(i32::MIN); 3])
        );
    }

    #[test]
    fn surface_types() {
        assert_eq!(SurfaceType::from_value(-1), None);
        assert_eq!(SurfaceType::from_value(0), Some(SurfaceType::Tarmac));
        assert_eq!(SurfaceType::from_value(11), Some(SurfaceType::Stone));
        assert_eq!(SurfaceType::from_value(12), None);
        for (i, s) in SurfaceType::ALL.iter().enumerate() {
            assert_eq!(usize::try_from(s.value()).ok(), Some(i));
        }
    }
}
