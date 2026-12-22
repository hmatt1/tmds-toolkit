//! The game's collision-mesh loader on the host (see [`crate::m3`]): `CollisionMesh::load` on registered files,
//! and `parseMaterialValues` on its own.
//!
//! # The input gate
//!
//! The game's loader trusts its file. Before any file reaches it, [`check_file`] walks the file in the loader's
//! read order and refuses (`OracleError::HzcRejected`) what would make the game's code misbehave on the host
//! rather than merely fail: a short header (read into an uninitialised array), zero vertex or triangle counts
//! (`&v[0]` of an empty vector), a count whose bytes are not all in the file (a partial read of `nCells` or
//! `nLinks` leaves garbage that is then allocated), `nCells` other than the product of `dims` (the Rust side reads
//! that many cells back; a product that overflows is refused), a grid without links (`&cellLinks[0]`), a material
//! value string with one of the three malformed forms of `docs/formats/hzc.md` 6.1 ([`check_values`]; the game
//! reads out of bounds), and a `float` value whose `(fx32)(atof(v) · 4096.0 + 0.5)` is not finite or outside `s32`
//! (undefined in C; decided with the host's `atof`, [`FLOAT_OUT_OF_RANGE`]). [`check_name`]
//! refuses names the loader's `_dup` test would read before or cut before. The gate decides nothing about the
//! result: a file it lets through is loaded unchanged.

use crate::error::OracleError;

pub use super::Read;

/// One parsed material value list, as the game's `MaterialProperties` holds it after `parseMaterialValues`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameProperties {
    /// `float` entries: (the name its `NameId` holds, fx32 value), in the vector's order.
    pub floats: Vec<(Option<Vec<u8>>, i32)>,
    /// `bool` entries: (name, value).
    pub bools: Vec<(Option<Vec<u8>>, bool)>,
    /// `string` entries: (name, value bytes).
    pub strings: Vec<(Option<Vec<u8>>, Vec<u8>)>,
}

/// One material of a loaded mesh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameMaterial {
    /// The name its `NameId` holds (normalized by the game's `NameTable::normalize`); `None` for no name.
    pub name: Option<Vec<u8>>,
    /// The parsed values (`None` if the material has no properties object).
    pub properties: Option<GameProperties>,
}

/// The grid as the loaded mesh holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameGrid {
    /// `cells`, as many as the product of `dims`.
    pub cells: Vec<u16>,
    /// `grid.cellCount`.
    pub dims: [u32; 3],
    /// `grid.origin`.
    pub min: [i32; 3],
    /// `grid.size`.
    pub size: [i32; 3],
    /// `cellLinks` as (triangle, next).
    pub links: Vec<[u16; 2]>,
}

/// What `CollisionMesh::load` produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameMesh {
    /// `load`'s result.
    pub loaded: bool,
    /// The paths `load` asked the file system for, with the registered file each found (−1 none).
    pub opens: Vec<(Vec<u8>, i32)>,
    /// Every read `load` made.
    pub reads: Vec<Read>,
    /// Calls of the `computeNormals` stand-in.
    pub normals_calls: i32,
    /// Calls of the `initCollisionGrid` stand-in.
    pub grid_calls: i32,
    /// `vertices`.
    pub vertices: Vec<[i32; 3]>,
    /// `triangles`.
    pub triangles: Vec<[u16; 3]>,
    /// The grid, when `cells` is set.
    pub grid: Option<GameGrid>,
    /// `triangleSurfaces`.
    pub surfaces: Vec<i16>,
    /// `materials`.
    pub materials: Vec<GameMaterial>,
}

fn reject(why: String) -> OracleError {
    OracleError::HzcRejected(why)
}

/// The three malformed forms of `parseMaterialValues` (`docs/formats/hzc.md` 6.1) on the bytes before the first NUL:
/// no `(` after the cursor, no `)` after the `(`, a `)` as the last byte. `Err` says which, at which offset.
pub fn check_values(values: &[u8]) -> Result<(), String> {
    check_values_with(values, &|_| Ok(()))
}

/// [`check_values`], and `float` gets the value text of every item whose type is exactly `float` (what the game
/// passes to `atof`): its error refuses the string.
pub fn check_values_with(
    values: &[u8],
    float: &dyn Fn(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let s = values.split(|&b| b == 0).next().unwrap_or(&[]);
    let find = |from: usize, c: u8| {
        s.get(from..)
            .and_then(|r| r.iter().position(|&b| b == c))
            .map(|p| from + p)
    };
    let mut cursor = 0;
    while cursor < s.len() {
        let open = find(cursor, b'(').ok_or_else(|| format!("no '(' after offset {cursor}"))?;
        let close =
            find(open + 1, b')').ok_or_else(|| format!("no ')' after the '(' at {open}"))?;
        if close + 2 > s.len() {
            return Err(format!("the ')' at {close} is the last byte"));
        }
        let end = find(close + 2, b',').unwrap_or(s.len());
        if s.get(cursor..open) == Some(&b"float"[..]) {
            float(s.get(close + 2..end).unwrap_or(&[]))
                .map_err(|why| format!("float item at {cursor}: {why}"))?;
        }
        cursor = if end < s.len() { end + 1 } else { end };
    }
    Ok(())
}

/// The float check the game's code needs before it runs: `parseMaterialValues` converts `atof(value) · 4096.0 + 0.5`
/// to `fx32`, undefined in C when that is not finite or outside `s32`. Decided by the host's own `atof` (the one the
/// compiled game code calls), with the same bounds as tmds-core's `atof_fx32`.
/// Without the game code built nothing runs, so nothing needs refusing.
fn float_gate(value: &[u8]) -> Result<(), String> {
    #[cfg(tmds_oracle_game)]
    {
        let c = std::ffi::CString::new(value).map_err(|_| "NUL in a float value".to_owned())?;
        if crate::ffi::hzc_float_in_range(&c) {
            Ok(())
        } else {
            Err(format!(
                "{FLOAT_OUT_OF_RANGE}: atof({:?}) · 4096 + 0.5",
                String::from_utf8_lossy(value)
            ))
        }
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = value;
        Ok(())
    }
}

/// The text the float gate's refusals carry.
pub const FLOAT_OUT_OF_RANGE: &str =
    "float value not finite or outside s32 (undefined in the game's fx32 conversion)";

/// The loader's `_dup` handling reads `name + len - 4` and, for a `_dup` name, copies `len - 5` bytes: names
/// shorter than 4 bytes, or `_dup` names shorter than 5, are refused; so is a NUL byte.
pub fn check_name(name: &[u8]) -> Result<(), String> {
    if name.contains(&0) {
        return Err("the name has a NUL byte".into());
    }
    if name.len() < 4 || (name.ends_with(b"_dup") && name.len() < 5) {
        return Err(format!(
            "name {:?} is too short for the loader's _dup test",
            String::from_utf8_lossy(name)
        ));
    }
    Ok(())
}

/// Walks `bytes` in `CollisionMesh::load`'s read order and refuses what the game's code cannot take safely (see the
/// module documentation). Files with another magic are accepted: the loader stops at the header.
pub fn check_file(bytes: &[u8]) -> Result<(), String> {
    check_file_with(bytes, &|_| Ok(()))
}

/// [`check_file`] with a check of every `float` value of the material strings (see [`check_values_with`]).
pub fn check_file_with(
    bytes: &[u8],
    float: &dyn Fn(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    check_layout(bytes, &|values| check_values_with(values, float))
}

/// The counts and sizes alone, with `values` checking each material value string (the track reference passes a check that
/// accepts everything: its glue never parses the strings).
pub(crate) fn check_layout(
    bytes: &[u8],
    values: &dyn Fn(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    struct Cursor<'a> {
        bytes: &'a [u8],
        at: usize,
    }
    impl<'a> Cursor<'a> {
        fn take(&mut self, what: &str, n: u64) -> Result<&'a [u8], String> {
            let n = usize::try_from(n).map_err(|_| format!("{what}: {n} bytes"))?;
            let s = self
                .at
                .checked_add(n)
                .and_then(|end| self.bytes.get(self.at..end))
                .ok_or_else(|| {
                    format!(
                        "{what}: {n} bytes at {:#x} are not all in the {}-byte file",
                        self.at,
                        self.bytes.len()
                    )
                })?;
            self.at += n;
            Ok(s)
        }
    }
    let mut c = Cursor { bytes, at: 0 };
    let mut take = |what: &str, n: u64| c.take(what, n);
    let u16_of = |s: &[u8], i: usize| u16::from_le_bytes([s[2 * i], s[2 * i + 1]]);
    let u32_of = |s: &[u8], i: usize| {
        u32::from_le_bytes([s[4 * i], s[4 * i + 1], s[4 * i + 2], s[4 * i + 3]])
    };
    let hdr = take("header", 8)?;
    let (magic, n_verts, n_tris, n_mats) = (
        u16_of(hdr, 0),
        u16_of(hdr, 1),
        u16_of(hdr, 2),
        u16_of(hdr, 3),
    );
    if magic != 0x010C {
        return Ok(());
    }
    if n_verts == 0 || n_tris == 0 {
        return Err(format!(
            "nVerts {n_verts}, nTris {n_tris}: the loader takes &v[0] of an empty vector"
        ));
    }
    take("vertices", 12 * u64::from(n_verts))?;
    take("triangles", 6 * u64::from(n_tris))?;
    let n_cells = u32_of(take("nCells", 4)?, 0) as i32;
    if n_cells != 0 {
        let count = u64::try_from(n_cells).map_err(|_| format!("nCells {n_cells} is negative"))?;
        take("cells", 2 * count)?;
        let d = take("dims", 12)?;
        let dims = [u32_of(d, 0), u32_of(d, 1), u32_of(d, 2)];
        let product = dims
            .iter()
            .try_fold(1u64, |p, &v| p.checked_mul(u64::from(v)))
            .ok_or_else(|| format!("the product of dims {dims:?} overflows"))?;
        if product != count {
            return Err(format!(
                "nCells {n_cells} is not the product of dims {dims:?}"
            ));
        }
        take("gridMin", 12)?;
        take("gridSize", 12)?;
        let n_links = u32_of(take("nLinks", 4)?, 0);
        if n_links == 0 {
            return Err("a grid with nLinks 0: the loader takes &cellLinks[0]".into());
        }
        take("links", 4 * u64::from(n_links))?;
    }
    if n_mats != 0 {
        take("triangle surfaces", 2 * u64::from(n_tris))?;
        for i in 0..n_mats {
            let nlen = u16_of(take("material name length", 2)?, 0);
            take("material name", u64::from(nlen))?;
            let vlen = u16_of(take("material values length", 2)?, 0);
            let text = take("material values", u64::from(vlen))?;
            values(text).map_err(|why| format!("material {i} value string: {why}"))?;
        }
    }
    Ok(())
}

#[cfg(tmds_oracle_game)]
fn properties(raw: crate::ffi::RawPropsOut) -> GameProperties {
    GameProperties {
        floats: raw.0,
        bools: raw.1.into_iter().map(|(n, v)| (n, v != 0)).collect(),
        strings: raw.2,
    }
}

/// `CollisionMesh::load(name)` on a fresh mesh (the game's constructor), with `files` as the only files the game's
/// file system has. Every file is gated with [`check_file_with`] (float values by the host's `atof`, see
/// [`FLOAT_OUT_OF_RANGE`]) and the name with [`check_name`].
pub fn game_load(name: &str, files: &[(&str, &[u8])]) -> Result<GameMesh, OracleError> {
    check_name(name.as_bytes()).map_err(reject)?;
    for (path, bytes) in files {
        check_file_with(bytes, &float_gate).map_err(|why| reject(format!("{path}: {why}")))?;
    }
    #[cfg(tmds_oracle_game)]
    {
        let c = std::ffi::CString::new(name).map_err(|_| reject("NUL in the name".into()))?;
        let _g = super::lock();
        let _files = super::Files::register(files)?;
        let mesh = crate::ffi::Mesh::new().ok_or_else(|| OracleError::M3Input("no mesh".into()))?;
        let ret = mesh.load(&c);
        let info = mesh.info(ret);
        let v = mesh.vertices(&info);
        let t = mesh.triangles(&info);
        let grid = (info.has_cells != 0).then(|| GameGrid {
            cells: mesh.cells(&info),
            dims: info.dims,
            min: info.origin,
            size: info.size,
            links: mesh.links(&info).as_chunks::<2>().0.to_vec(),
        });
        let materials = (0..info.n_materials)
            .map(|i| {
                let (name, props) = mesh.material(i);
                GameMaterial {
                    name,
                    properties: props.map(properties),
                }
            })
            .collect();
        Ok(GameMesh {
            loaded: ret != 0,
            opens: super::opens(),
            reads: super::reads(),
            normals_calls: info.normals_calls,
            grid_calls: info.grid_calls,
            vertices: v.as_chunks::<3>().0.to_vec(),
            triangles: t.as_chunks::<3>().0.to_vec(),
            grid,
            surfaces: mesh.surfaces(&info),
            materials,
        })
    }
    #[cfg(not(tmds_oracle_game))]
    Err(OracleError::NotBuilt)
}

/// `CollisionMesh::parseMaterialValues` on `values` (up to its first NUL), gated by [`check_values_with`] (float
/// values by the host's `atof`, see [`FLOAT_OUT_OF_RANGE`]).
pub fn game_parse_values(values: &[u8]) -> Result<GameProperties, OracleError> {
    check_values_with(values, &float_gate).map_err(reject)?;
    #[cfg(tmds_oracle_game)]
    {
        let s = values.split(|&b| b == 0).next().unwrap_or(&[]);
        let c = std::ffi::CString::new(s).map_err(|_| reject("NUL".into()))?;
        let _g = super::lock();
        Ok(properties(crate::ffi::hzc_parse_values(&c)))
    }
    #[cfg(not(tmds_oracle_game))]
    Err(OracleError::NotBuilt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_gate_matches_the_three_forms() {
        assert!(check_values(b"").is_ok());
        assert!(check_values(b"float(a)=1,bool(b)=true").is_ok());
        assert!(check_values(b"bool(a)=").is_ok());
        assert!(check_values(b"bool(a)=true\0(").is_ok());
        assert!(check_values(b":tarmac ").is_err());
        assert!(check_values(b"float(a").is_err());
        assert!(check_values(b"bool(a)").is_err());
        assert!(check_values(b"bool(a)=1,").is_ok());
        assert!(check_values(b"bool(a)=1,,").is_err());
    }

    #[test]
    fn file_gate_bounds_every_count() {
        let mut f = vec![0x0C, 0x01, 1, 0, 1, 0, 0, 0];
        assert!(check_file(&f).is_err());
        f.extend_from_slice(&[0; 12 + 6]);
        f.extend_from_slice(&0i32.to_le_bytes());
        assert!(check_file(&f).is_ok());
        assert!(check_file(&f[..f.len() - 1]).is_err());
        assert!(check_file(b"\x00\x00").is_err());
        assert!(check_file(b"\x00\x00\x00\x00\x00\x00\x00\x00").is_ok());
        assert!(check_name(b"_dup").is_err());
        assert!(check_name(b"x_dup").is_ok());
        assert!(check_name(b"abc").is_err());
    }

    /// A header with one vertex and triangle, `nCells` 1 and the given dims (nothing after them).
    fn grid_file(dims: [u32; 3]) -> Vec<u8> {
        let mut f = vec![0x0C, 0x01, 1, 0, 1, 0, 0, 0];
        f.extend_from_slice(&[0; 12 + 6]);
        f.extend_from_slice(&1i32.to_le_bytes());
        f.extend_from_slice(&[0xFF; 2]);
        for d in dims {
            f.extend_from_slice(&d.to_le_bytes());
        }
        f
    }

    #[test]
    fn dims_product_overflow_is_refused_not_wrapped() {
        // u32::MAX³ overflows u64: an error, never a panic or a wrapped product.
        let why = check_file(&grid_file([u32::MAX; 3])).unwrap_err();
        assert!(why.contains("overflows"), "{why}");
        // 2^31 · 4 · 2^31 = 2^64 also overflows (a wrapping product would give 0).
        let why = check_file(&grid_file([0x8000_0000, 4, 0x8000_0000])).unwrap_err();
        assert!(why.contains("overflows"), "{why}");
        // Not overflowing, but not nCells: the ordinary refusal.
        let why = check_file(&grid_file([2, 1, 1])).unwrap_err();
        assert!(why.contains("not the product"), "{why}");
    }

    #[test]
    fn float_check_sees_exactly_the_float_items() {
        let seen = std::cell::RefCell::new(Vec::new());
        let record = |v: &[u8]| {
            seen.borrow_mut().push(v.to_vec());
            if v == b"bad" {
                Err("bad".to_owned())
            } else {
                Ok(())
            }
        };
        assert!(
            check_values_with(
                b"float(a)=1,Float(b)=2, float(c)=3,bool(d)=x,float(e):4,float(f)=",
                &record
            )
            .is_ok()
        );
        assert_eq!(
            *seen.borrow(),
            [b"1".to_vec(), b"4".to_vec(), Vec::new()],
            "only items whose type is exactly `float`; the value starts two bytes after ')'"
        );
        assert!(check_values_with(b"bool(a)=1,float(b)=bad", &record).is_err());
        assert!(check_values_with(b"string(a)=bad", &record).is_ok());
        // check_file_with passes it down to the material strings.
        let mut f = vec![0x0C, 0x01, 1, 0, 1, 0, 1, 0];
        f.extend_from_slice(&[0; 12 + 6]);
        f.extend_from_slice(&0i32.to_le_bytes());
        f.extend_from_slice(&[0, 0]); // the surface
        f.extend_from_slice(&[0, 0]); // empty name
        let v = b"float(x)=bad";
        f.extend_from_slice(&(v.len() as u16).to_le_bytes());
        f.extend_from_slice(v);
        assert!(check_file(&f).is_ok());
        assert!(check_file_with(&f, &record).is_err());
    }

    #[cfg(tmds_oracle_game)]
    #[test]
    fn float_values_outside_the_games_conversion_are_refused() {
        for v in [
            &b"float(a)=1e300"[..],
            b"float(a)=-1e300",
            b"float(a)=524288",
            b"float(a)=-524288.001",
            b"float(a)=inf",
            b"float(a)=-INFINITY",
            b"float(a)=nan",
            b"bool(b)=true,float(a)=1e10",
        ] {
            match game_parse_values(v) {
                Err(OracleError::HzcRejected(why)) => {
                    assert!(why.contains(FLOAT_OUT_OF_RANGE), "{why}")
                }
                other => panic!("{:?}: {other:?}", String::from_utf8_lossy(v)),
            }
        }
        // In range: run, with the game's truncation toward zero; −524288.0002 still lands on INT_MIN (defined).
        let p = game_parse_values(
            b"float(a)=524287.9,float(b)=-524287.9,float(c)=none,float(d)=-524288.0002",
        )
        .unwrap();
        assert_eq!(p.floats[0].1, 2_147_483_238);
        assert_eq!(p.floats[1].1, -2_147_483_237);
        assert_eq!(p.floats[2].1, 0);
        assert_eq!(p.floats[3].1, i32::MIN);
    }
}
