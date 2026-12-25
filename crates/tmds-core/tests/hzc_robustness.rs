//! `.hzc` robustness: a synthetic mesh built in-test (no ROM data), every rule of `docs/formats/hzc.md` §2.1 broken
//! one at a time → its typed error; truncations and random mutations → an error or a valid mesh, never a panic, and
//! no count is trusted before it is bounded by the bytes left.

mod common;

use common::Rng;
use tmds_core::hzc::{Hzc, HzcError, Malformed, NONE};

/// A tetrahedron-ish mesh: 4 vertices, 2 triangles, a 2×1×1 grid, 2 materials.
struct Synth {
    magic: u16,
    verts: Vec<[i32; 3]>,
    tris: Vec<[u16; 3]>,
    n_cells: Option<i32>,
    cells: Vec<u16>,
    dims: [u32; 3],
    links: Vec<(u16, u16)>,
    n_mats: u16,
    surfaces: Vec<i16>,
    mats: Vec<(Vec<u8>, Vec<u8>)>,
    trailing: Vec<u8>,
}

impl Synth {
    fn new() -> Self {
        Self {
            magic: 0x010C,
            verts: vec![[0, 0, 0], [4096, 0, 0], [0, 0, 4096], [4096, 4096, 4096]],
            tris: vec![[0, 1, 2], [1, 3, 2]],
            n_cells: None,
            cells: vec![0, 2],
            dims: [2, 1, 1],
            links: vec![(0, 1), (1, NONE), (1, NONE)],
            n_mats: 2,
            surfaces: vec![0, 11],
            mats: vec![
                (
                    b"Tarmac_Col".to_vec(),
                    b"float(grip)=1.5,bool(x)=true".to_vec(),
                ),
                (b"Stone".to_vec(), Vec::new()),
            ],
            trailing: Vec::new(),
        }
    }

    fn build(&self) -> Vec<u8> {
        let mut o = Vec::new();
        let p16 = |o: &mut Vec<u8>, v: u16| o.extend_from_slice(&v.to_le_bytes());
        let p32 = |o: &mut Vec<u8>, v: u32| o.extend_from_slice(&v.to_le_bytes());
        p16(&mut o, self.magic);
        p16(&mut o, self.verts.len() as u16);
        p16(&mut o, self.tris.len() as u16);
        p16(&mut o, self.n_mats);
        for v in &self.verts {
            for &x in v {
                p32(&mut o, x as u32);
            }
        }
        for t in &self.tris {
            for &i in t {
                p16(&mut o, i);
            }
        }
        let n_cells = self.n_cells.unwrap_or(self.cells.len() as i32);
        p32(&mut o, n_cells as u32);
        if n_cells != 0 {
            for &c in &self.cells {
                p16(&mut o, c);
            }
            for d in self.dims {
                p32(&mut o, d);
            }
            for v in [-4096i32, -4096, -4096, 16384, 8192, 16384] {
                p32(&mut o, v as u32);
            }
            p32(&mut o, self.links.len() as u32);
            for &(t, n) in &self.links {
                p16(&mut o, t);
                p16(&mut o, n);
            }
        }
        if self.n_mats != 0 {
            for &s in &self.surfaces {
                p16(&mut o, s as u16);
            }
            for (name, values) in &self.mats {
                p16(&mut o, name.len() as u16);
                o.extend_from_slice(name);
                p16(&mut o, values.len() as u16);
                o.extend_from_slice(values);
            }
        }
        o.extend_from_slice(&self.trailing);
        o
    }
}

#[test]
fn synthetic_mesh_parses() {
    let bytes = Synth::new().build();
    let h = Hzc::parse(&bytes).expect("valid");
    assert_eq!(h.vertices.len(), 4);
    assert_eq!(h.triangles, [[0, 1, 2], [1, 3, 2]]);
    let g = h.grid.as_ref().expect("grid");
    assert_eq!(g.cell_triangles(0).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(g.cell_triangles(1).collect::<Vec<_>>(), [1]);
    assert_eq!(g.cell_index(1, 0, 0), Some(1));
    assert_eq!(g.cell_index(2, 0, 0), None);
    // Hand-built dims whose cell count overflows u64: out of range, not a panic.
    let mut huge = g.clone();
    huge.dims = [u32::MAX; 3];
    let top = u32::MAX - 1;
    assert_eq!(huge.cell_index(top, top, top), None);
    assert_eq!(
        g.cell_bounds(1, 0, 0),
        ([4096, -4096, -4096], [12288, 4096, 12288])
    );
    assert_eq!(h.surface(1), 11);
    assert_eq!(h.materials[0].game_name(), b"tarmac_col");
    assert_eq!(h.materials[0].properties.floats[0].fx, Some(6144));
    assert!(h.materials[0].properties.bools[0].value);
    let total: usize = h.layout().iter().map(|f| f.len).sum();
    assert_eq!(total, bytes.len());
    // 5 distinct edges, each with the first triangle's surface.
    assert_eq!(h.edges().len(), 5);

    // No grid, no materials.
    let mut s = Synth::new();
    s.cells.clear();
    s.n_mats = 0;
    let h = Hzc::parse(&s.build()).expect("valid");
    assert!(h.grid.is_none() && h.materials.is_empty());
    assert_eq!(h.surface(0), -1);
}

#[test]
fn each_rule_has_its_error() {
    let err = |s: Synth| Hzc::parse(&s.build()).expect_err("must fail");
    let mut s = Synth::new();
    s.magic = 0x010D;
    assert_eq!(err(s), HzcError::BadMagic { found: 0x010D });
    let mut s = Synth::new();
    s.verts.clear();
    assert_eq!(err(s), HzcError::ZeroCount { what: "nVerts" });
    let mut s = Synth::new();
    s.tris.clear();
    assert_eq!(err(s), HzcError::ZeroCount { what: "nTris" });
    let mut s = Synth::new();
    s.tris[1][2] = 4;
    assert!(matches!(
        err(s),
        HzcError::IndexOutOfRange {
            what: "triangle",
            index: 1,
            value: 4,
            ..
        }
    ));
    let mut s = Synth::new();
    s.dims = [3, 1, 1];
    assert!(matches!(
        err(s),
        HzcError::CellCount {
            n_cells: 2,
            product: 3,
            ..
        }
    ));
    let mut s = Synth::new();
    s.dims = [u32::MAX, u32::MAX, u32::MAX];
    assert!(matches!(err(s), HzcError::CellCount { .. }));
    let mut s = Synth::new();
    s.n_cells = Some(-2);
    assert!(matches!(err(s), HzcError::CellCount { n_cells: -2, .. }));
    // A huge count is bounded by the bytes left before anything is allocated.
    let mut s = Synth::new();
    s.n_cells = Some(i32::MAX);
    assert!(matches!(err(s), HzcError::OutOfBounds { .. }));
    let mut s = Synth::new();
    s.cells[1] = 3;
    assert!(matches!(
        err(s),
        HzcError::IndexOutOfRange { what: "cell", .. }
    ));
    let mut s = Synth::new();
    s.links[2].0 = 2;
    assert!(matches!(
        err(s),
        HzcError::IndexOutOfRange {
            what: "link triangle",
            ..
        }
    ));
    let mut s = Synth::new();
    s.links[2].1 = 3;
    assert!(matches!(
        err(s),
        HzcError::IndexOutOfRange {
            what: "link next",
            ..
        }
    ));
    let mut s = Synth::new();
    s.links[1].1 = 0;
    assert!(matches!(err(s), HzcError::LinkCycle { .. }));
    let mut s = Synth::new();
    s.cells[1] = 1;
    assert_eq!(err(s), HzcError::SharedLink { link: 1 });
    let mut s = Synth::new();
    s.cells[1] = NONE;
    assert_eq!(err(s), HzcError::UnusedLink { link: 2 });
    let mut s = Synth::new();
    s.trailing = vec![0];
    assert_eq!(
        err(s),
        HzcError::TrailingBytes {
            offset: Synth::new().build().len(),
            trailing: 1
        }
    );
    // nMats far beyond the bytes left: refused before reserving.
    let mut s = Synth::new();
    s.n_mats = u16::MAX;
    s.mats.clear();
    assert!(matches!(
        err(s),
        HzcError::OutOfBounds {
            what: "materials",
            ..
        }
    ));
    // A material whose length runs past the end.
    let mut b = Synth::new().build();
    b.truncate(b.len() - 1);
    assert!(matches!(Hzc::parse(&b), Err(HzcError::OutOfBounds { .. })));
}

#[test]
fn malformed_values_never_fail_the_file() {
    for v in [
        &b":tarmac "[..],
        b"bool(a)",
        b"float(x",
        b"(",
        b")",
        b"a(b)c,",
        b"\0\0",
    ] {
        let mut s = Synth::new();
        s.mats[1].1 = v.to_vec();
        let h = Hzc::parse(&s.build()).expect("value strings never fail the file");
        let p = &h.materials[1].properties;
        if v == b":tarmac " {
            assert_eq!(p.malformed, Some(Malformed::NoOpenParen { at: 0 }));
        }
        if v == b"bool(a)" {
            assert_eq!(p.malformed, Some(Malformed::CloseParenLast { close: 6 }));
        }
    }
}

#[test]
fn truncation_never_panics() {
    let bytes = Synth::new().build();
    for len in 0..bytes.len() {
        assert!(Hzc::parse(&bytes[..len]).is_err(), "truncated to {len}");
    }
}

#[test]
fn mutations_never_panic() {
    let base = Synth::new().build();
    let mut rng = Rng::new(0x4D33_485A);
    let mut ok = 0;
    for _ in 0..20_000 {
        let mut b = base.clone();
        for _ in 0..1 + rng.below(4) {
            let i = rng.below(b.len());
            b[i] = rng.next_u64() as u8;
        }
        if let Ok(h) = Hzc::parse(&b) {
            ok += 1;
            // Whatever parses is self-consistent.
            let total: usize = h.layout().iter().map(|f| f.len).sum();
            assert_eq!(total, b.len());
            if let Some(g) = &h.grid {
                for c in 0..g.cells.len() {
                    assert!(g.cell_triangles(c).count() <= g.links.len());
                }
            }
            let _ = h.edges();
        }
    }
    assert!(ok > 0, "some mutations keep the file valid");
}
