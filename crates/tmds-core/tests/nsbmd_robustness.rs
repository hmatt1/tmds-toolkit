//! `.nsbmd` files built in-test (no ROM bytes): parsing, accounting, the SBC draw walk with the game's
//! semantics, display lists, texel decoding, texture binding, and truncation/mutation robustness (errors,
//! never panics).

use std::sync::Arc;
use tmds_core::nsbmd::bind::{self, LoadedModel, Origin};

use tmds_core::nsbmd::gx::{self, GxCommand, GxInstr, PrimitiveKind};
use tmds_core::nsbmd::tex::DecodeBudget;
use tmds_core::nsbmd::{
    MAX_DECODED_TEXELS, MAX_DL_COMMANDS, MAX_DRAWS, MAX_MATRIX_OPS, MAX_SBC_COMMANDS, MatFlag,
    MatrixOp, Nsbmd, NsbmdError, ResName, TexMtxState,
};

/// Small deterministic PRNG (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn name16(s: &str) -> [u8; 16] {
    ResName::new(s).unwrap().0
}

/// Bit `b` of a name (as `NNS_G3dGetResDataByName` reads it).
fn bit(name: &[u8; 16], b: u8) -> bool {
    let w = usize::from(b >> 5);
    let word = u32::from_le_bytes([
        name[4 * w],
        name[4 * w + 1],
        name[4 * w + 2],
        name[4 * w + 3],
    ]);
    (word >> (b & 31)) & 1 != 0
}

/// A patricia tree as NitroSystem walks it: root node 0 (refBit 127), one node per entry.
fn patricia(names: &[[u8; 16]]) -> Vec<[u8; 4]> {
    // nodes: [refBit, left, right, entry]
    let mut nodes: Vec<[u8; 4]> = vec![[127, 0, 0, 0]];
    for (i, key) in names.iter().enumerate() {
        let entry = i as u8;
        let new = nodes.len() as u8;
        if nodes[0][1] == 0 {
            // First key: a node whose children point back to itself.
            nodes.push([0, new, new, entry]);
            nodes[0][1] = new;
            continue;
        }
        // Search for the closest key.
        let (mut p, mut x) = (0usize, usize::from(nodes[0][1]));
        while nodes[p][0] > nodes[x][0] {
            p = x;
            x = usize::from(if bit(key, nodes[x][0]) {
                nodes[x][2]
            } else {
                nodes[x][1]
            });
        }
        let other = names[usize::from(nodes[x][3])];
        let d = (0..127u8)
            .rev()
            .find(|&b| bit(key, b) != bit(&other, b))
            .expect("distinct names");
        // Walk again down to where d belongs.
        let (mut p, mut x) = (0usize, usize::from(nodes[0][1]));
        let mut from_right = false;
        while nodes[p][0] > nodes[x][0] && nodes[x][0] > d {
            p = x;
            from_right = bit(key, nodes[x][0]);
            x = usize::from(if from_right { nodes[x][2] } else { nodes[x][1] });
        }
        let node = if bit(key, d) {
            [d, x as u8, new, entry]
        } else {
            [d, new, x as u8, entry]
        };
        nodes.push(node);
        if p == 0 {
            nodes[0][1] = new;
        } else if from_right {
            nodes[p][2] = new;
        } else {
            nodes[p][1] = new;
        }
    }
    nodes
}

/// A dictionary with `unit`-byte entry data.
fn dict(names: &[&str], unit: usize, data: &[Vec<u8>]) -> Vec<u8> {
    let n = names.len();
    let keys: Vec<[u8; 16]> = names.iter().map(|s| name16(s)).collect();
    let ofs_entry = 8 + 4 * (n + 1);
    let size = ofs_entry + 4 + unit * n + 16 * n;
    let mut out = vec![0u8, n as u8];
    out.extend((size as u16).to_le_bytes());
    out.extend(8u16.to_le_bytes());
    out.extend((ofs_entry as u16).to_le_bytes());
    for node in patricia(&keys) {
        out.extend(node);
    }
    out.extend((unit as u16).to_le_bytes());
    out.extend(((4 + unit * n) as u16).to_le_bytes());
    for d in data {
        assert_eq!(d.len(), unit);
        out.extend(d);
    }
    for k in &keys {
        out.extend(k);
    }
    assert_eq!(out.len(), size);
    out
}

fn dict_size(n: usize, unit: usize) -> usize {
    8 + 4 * (n + 1) + 4 + unit * n + 16 * n
}

fn u32le(v: u32) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

struct Mat {
    name: &'static str,
    flag: u16,
    poly_attr: u32,
    tex_image: u32,
    scale: Option<[i32; 2]>,
    effect: bool,
}

/// A display list: one triangle strip of 4 vertices with texcoords and normals, then a zero word.
fn display_list() -> Vec<u8> {
    let w = [
        0x2321_2240u32, // BEGIN, TEXCOORD, NORMAL, VTX_16
        2,              // triangle strip
        0x0080_0000,    // s=0, t=8 texels
        0x0000_01FF,    // normal x≈1
        0x0000_0000,    // VTX_16 (0, 0,
        0x0000_0000,    //          0)
        0x4125_2622,    // TEXCOORD, VTX_XZ, VTX_XY, END
        0x0000_0080,    // s=8 texels
        0x0000_1000,    // x=1 z=0
        0x1000_1000,    // x=1 y=1
        0x0000_2800,    // NOP, VTX_DIFF, NOP, NOP (after END: END has no effect)
        0x0000_03FF,    // VTX_DIFF dx=-1
        0x0000_0000,    // zero word
    ];
    w.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Builder options beyond the materials.
struct Opts<'a> {
    mats: &'a [Mat],
    with_tex0: bool,
    sbc_extra: &'a [u8],
    /// Model dictionary entries, all pointing at the one model.
    aliases: usize,
    /// Envelope matrices (84 zero bytes each) at the model's end.
    evp: usize,
    /// Every texture entry is a 1024×1024 A3I5 image at offset 0 (one 1 MiB image, aliased).
    alias_texture: bool,
}

/// Builds a model (+ optional TEX0). Materials are bound by name: texture `t<i>` → material i.
fn build(mats: &[Mat], with_tex0: bool, sbc_extra: &[u8]) -> Vec<u8> {
    build_opts(&Opts {
        mats,
        with_tex0,
        sbc_extra,
        aliases: 1,
        evp: 0,
        alias_texture: false,
    })
}

fn build_opts(o: &Opts<'_>) -> Vec<u8> {
    let (mats, with_tex0, sbc_extra) = (o.mats, o.with_tex0, o.sbc_extra);
    let n = mats.len();
    // ---- model parts (offsets from the model) ----
    let node_dict_at = 0x40;
    let node_data_at = node_dict_at + dict_size(1, 4);
    let node_data = {
        let mut v = 7u16.to_le_bytes().to_vec(); // identity
        v.extend(0x1000u16.to_le_bytes());
        v
    };
    let sbc_at = node_data_at + node_data.len();
    let mut sbc = vec![0x26, 0, 0, 0, 0, 0x02, 0, 1, 0x0B];
    for (i, m) in mats.iter().enumerate() {
        sbc.extend([0x04, i as u8]);
        if m.effect {
            sbc.extend([0x0C, i as u8, 0]);
        }
        sbc.extend([0x05, i as u8]);
    }
    sbc.extend(sbc_extra);
    sbc.extend([0x2B, 0x01]);
    let mut sbc_bytes = sbc;
    pad4(&mut sbc_bytes);
    let mat_at = sbc_at + sbc_bytes.len();
    // material block
    let names: Vec<&str> = mats.iter().map(|m| m.name).collect();
    let tex_names: Vec<String> = (0..n).map(|i| format!("t{i}")).collect();
    let pl_names: Vec<String> = (0..n).map(|i| format!("t{i}_pl")).collect();
    let tn: Vec<&str> = tex_names.iter().map(String::as_str).collect();
    let pn: Vec<&str> = pl_names.iter().map(String::as_str).collect();
    let d_mat = 4;
    let d_t = d_mat + dict_size(n, 4);
    let d_p = d_t + dict_size(n, 4);
    let lists_at = d_p + dict_size(n, 4);
    let mut mat_data = Vec::new();
    let mut mat_offsets = Vec::new();
    let data_at = (lists_at + 2 * n).div_ceil(4) * 4;
    for m in mats {
        mat_offsets.push(data_at + mat_data.len());
        let mut size = 0x2C + if m.effect { 64 } else { 0 };
        if m.scale.is_some() {
            size += 8;
        }
        let mut v = Vec::new();
        v.extend(0u16.to_le_bytes());
        v.extend((size as u16).to_le_bytes());
        v.extend(u32le(0x4210_C210));
        v.extend(u32le(0x4210_4210));
        v.extend(u32le(m.poly_attr));
        v.extend(u32le(0x3F1F_F8FF));
        v.extend(u32le(m.tex_image));
        v.extend(u32le(0xFFFF_FFFF));
        v.extend(0u16.to_le_bytes());
        v.extend(m.flag.to_le_bytes());
        v.extend(8u16.to_le_bytes());
        v.extend(8u16.to_le_bytes());
        v.extend(u32le(0x1000));
        v.extend(u32le(0x1000));
        if let Some([s, t]) = m.scale {
            v.extend(u32le(s as u32));
            v.extend(u32le(t as u32));
        }
        if m.effect {
            for k in 0..16 {
                v.extend(u32le(if k % 5 == 0 { 0x1000 } else { 0 }));
            }
        }
        assert_eq!(v.len(), size);
        mat_data.extend(v);
    }
    let mut mb = Vec::new();
    mb.extend((d_t as u16).to_le_bytes());
    mb.extend((d_p as u16).to_le_bytes());
    mb.extend(dict(
        &names,
        4,
        &mat_offsets
            .iter()
            .map(|&o| u32le(o as u32))
            .collect::<Vec<_>>(),
    ));
    let entry = |list: usize| {
        let mut v = (list as u16).to_le_bytes().to_vec();
        v.extend([1, 0]);
        v
    };
    mb.extend(dict(
        &tn,
        4,
        &(0..n).map(|i| entry(lists_at + i)).collect::<Vec<_>>(),
    ));
    mb.extend(dict(
        &pn,
        4,
        &(0..n).map(|i| entry(lists_at + n + i)).collect::<Vec<_>>(),
    ));
    assert_eq!(mb.len(), lists_at);
    mb.extend((0..n as u8).chain(0..n as u8));
    pad4(&mut mb);
    assert_eq!(mb.len(), data_at);
    mb.extend(mat_data);
    let shp_at = mat_at + mb.len();
    // shape block
    let dl = display_list();
    let shp_names: Vec<String> = (0..n).map(|i| format!("s{i}")).collect();
    let sn: Vec<&str> = shp_names.iter().map(String::as_str).collect();
    let shp_data_at = dict_size(n, 4);
    let dl_at = shp_data_at + 16 * n;
    let mut sb = dict(
        &sn,
        4,
        &(0..n)
            .map(|i| u32le((shp_data_at + 16 * i) as u32))
            .collect::<Vec<_>>(),
    );
    for i in 0..n {
        let me = shp_data_at + 16 * i;
        sb.extend(0u16.to_le_bytes());
        sb.extend(16u16.to_le_bytes());
        sb.extend(u32le(0x5));
        sb.extend(u32le((dl_at + dl.len() * i - me) as u32));
        sb.extend(u32le(dl.len() as u32));
    }
    for _ in 0..n {
        sb.extend(&dl);
    }
    let evp_at = shp_at + sb.len();
    sb.extend(vec![0u8; 84 * o.evp]);
    let model_size = shp_at + sb.len();
    let mut model = Vec::new();
    for v in [model_size, sbc_at, mat_at, shp_at, evp_at] {
        model.extend(u32le(v as u32));
    }
    model.extend([0, 0, 0, 1, n as u8, n as u8, 1, 0]);
    model.extend(u32le(0x4000));
    model.extend(u32le(0x400));
    for v in [10u16, 4, 4, 0] {
        model.extend(v.to_le_bytes());
    }
    for v in [-0x800i16, -0x800, -0x800, 0x1000, 0x1000, 0x1000] {
        model.extend(v.to_le_bytes());
    }
    model.extend(u32le(0x1000));
    model.extend(u32le(0x1000));
    assert_eq!(model.len(), 0x40);
    model.extend(dict(&["node0"], 4, &[u32le(dict_size(1, 4) as u32)]));
    model.extend(&node_data);
    model.extend(&sbc_bytes);
    model.extend(mb);
    model.extend(sb);
    assert_eq!(model.len(), model_size);

    // ---- MDL0 ----
    let mut mdl0 = b"MDL0".to_vec();
    let model_names: Vec<String> = (0..o.aliases).map(|i| format!("model{i}")).collect();
    let mn: Vec<&str> = model_names.iter().map(String::as_str).collect();
    let model_at = u32le((8 + dict_size(o.aliases, 4)) as u32);
    let mdl_dict = dict(&mn, 4, &vec![model_at; o.aliases]);
    let mdl0_size = 8 + mdl_dict.len() + model.len();
    mdl0.extend(u32le(mdl0_size as u32));
    mdl0.extend(mdl_dict);
    mdl0.extend(model);

    // ---- TEX0: t<i> as 16-colour 8x8 (i even) or 4x4 8x8 (i odd), palettes t<i>_pl ----
    let tex0 = with_tex0.then(|| {
        let td = 0x3C;
        let pd = td + dict_size(n, 8);
        let tex_at = pd + dict_size(n, 4);
        let (mut texdata, mut c4, mut idx, mut pal) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut tentries = Vec::new();
        let mut pentries = Vec::new();
        if o.alias_texture {
            texdata = vec![0x1F; 1 << 20];
        }
        for i in 0..n {
            if o.alias_texture {
                let mut e = u32le((1 << 26) | (7 << 20) | (7 << 23));
                e.extend(u32le(1024 | (1024 << 11) | (1 << 31)));
                tentries.push(e);
                let mut pe = ((pal.len() / 8) as u16).to_le_bytes().to_vec();
                pe.extend(0u16.to_le_bytes());
                pentries.push(pe);
                pal.extend((0..32u16).flat_map(|k| (k * 0x0421).to_le_bytes()));
                continue;
            }
            let comp = i % 2 == 1;
            let fmt: u32 = if comp { 5 } else { 3 };
            let off = if comp { c4.len() } else { texdata.len() } / 8;
            let param = (off as u32) | (fmt << 26) | (u32::from(!comp) << 29);
            let mut e = u32le(param);
            e.extend(u32le(8 | (8 << 11) | (1 << 31)));
            tentries.push(e);
            if comp {
                c4.extend([0b1110_0100u8; 16]);
                idx.extend([0x00, 0x40, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x80]);
            } else {
                texdata.extend((0..32u8).map(|k| k.wrapping_mul(17)));
            }
            let mut pe = ((pal.len() / 8) as u16).to_le_bytes().to_vec();
            pe.extend(0u16.to_le_bytes());
            pentries.push(pe);
            pal.extend((0..16u16).flat_map(|k| (k * 0x0421).to_le_bytes()));
        }
        let c4_at = tex_at + texdata.len();
        let idx_at = c4_at + c4.len();
        let pal_at = idx_at + idx.len();
        let size = pal_at + pal.len();
        let mut t = b"TEX0".to_vec();
        t.extend(u32le(size as u32));
        t.extend(u32le(0));
        // sizeTex is a u16 (/8): a 1 MiB aliased image does not fit it; the field is not what reads use.
        t.extend(((texdata.len() / 8).min(0xFFFF) as u16).to_le_bytes());
        t.extend(0x3Cu16.to_le_bytes());
        t.extend([0, 0, 0, 0]);
        t.extend(u32le(tex_at as u32));
        t.extend(u32le(0));
        t.extend(((c4.len() / 8) as u16).to_le_bytes());
        t.extend(0x3Cu16.to_le_bytes());
        t.extend([0, 0, 0, 0]);
        t.extend(u32le(c4_at as u32));
        t.extend(u32le(idx_at as u32));
        t.extend(u32le(0));
        t.extend(((pal.len() / 8) as u16).to_le_bytes());
        t.extend(0u16.to_le_bytes());
        t.extend((pd as u16).to_le_bytes());
        t.extend(0u16.to_le_bytes());
        t.extend(u32le(pal_at as u32));
        assert_eq!(t.len(), 0x3C);
        t.extend(dict(&tn, 8, &tentries));
        t.extend(dict(&pn, 4, &pentries));
        t.extend(texdata);
        t.extend(c4);
        t.extend(idx);
        t.extend(pal);
        assert_eq!(t.len(), size);
        t
    });

    let blocks = 1 + usize::from(with_tex0);
    let mut file = b"BMD0".to_vec();
    file.extend(0xFEFFu16.to_le_bytes());
    file.extend(2u16.to_le_bytes());
    let total = 16 + 4 * blocks + mdl0.len() + tex0.as_ref().map_or(0, Vec::len);
    file.extend(u32le(total as u32));
    file.extend(16u16.to_le_bytes());
    file.extend((blocks as u16).to_le_bytes());
    file.extend(u32le((16 + 4 * blocks) as u32));
    if let Some(t) = &tex0 {
        file.extend(u32le((16 + 4 * blocks + mdl0.len()) as u32));
        let _ = t;
    }
    file.extend(mdl0);
    if let Some(t) = tex0 {
        file.extend(t);
    }
    assert_eq!(file.len(), total);
    file
}

const OPAQUE: u32 = 0x001F_0081; // light 0, modulate, cull back, alpha 31
const TRANSPARENT: u32 = 0x0000_0081; // alpha 0
const NO_TEXMTX: u16 = 0x1FCE;

fn mat(name: &'static str, flag: u16, poly_attr: u32) -> Mat {
    Mat {
        name,
        flag,
        poly_attr,
        tex_image: 0x0003_0000,
        scale: None,
        effect: false,
    }
}

fn sample() -> Vec<u8> {
    build(
        &[
            mat("m0", NO_TEXMTX, OPAQUE),
            mat("m1", NO_TEXMTX, OPAQUE),
            mat("m2", NO_TEXMTX, OPAQUE),
        ],
        true,
        &[],
    )
}

#[test]
fn synthetic_model_parses_and_is_fully_accounted() {
    let bytes = sample();
    let f = Nsbmd::parse(&bytes).unwrap();
    let m = f.model().unwrap();
    assert_eq!(m.materials.materials.len(), 3);
    assert_eq!(m.shapes.shapes.len(), 3);
    assert_eq!(m.nodes.len(), 1);
    let a = f.accounting();
    assert!(a.is_complete(), "{:?}", a.issues);
    // Patricia lookups find every entry (also through the tree).
    for d in [
        &m.materials.dict,
        &m.materials.tex_to_mat_dict,
        &f.tex0.as_ref().unwrap().pltt_dict,
    ] {
        assert!(d.tree_misses().is_empty());
        for (i, n) in d.names.iter().enumerate() {
            assert_eq!(d.find_tree(n), Some(i));
            assert_eq!(d.find(n), Some(i));
        }
        assert_eq!(d.find(&ResName::new("nope").unwrap()), None);
    }
    // Display lists.
    let p = m.shape_primitives(&f, 0).unwrap();
    assert_eq!(p.primitives.len(), 1);
    let prim = &p.primitives[0];
    assert_eq!(prim.kind, PrimitiveKind::TriangleStrip);
    let pos: Vec<[i16; 3]> = prim.vertices.iter().map(|v| v.position).collect();
    assert_eq!(
        pos,
        [
            [0, 0, 0],
            [0x1000, 0, 0],
            [0x1000, 0x1000, 0],
            [0x0FFF, 0x1000, 0]
        ]
    );
    assert_eq!(prim.vertices[0].texcoord, Some([0, 0x80]));
    assert_eq!(prim.vertices[1].texcoord, Some([0x80, 0]));
    assert_eq!(prim.vertices[0].normal, Some([511, 0, 0]));
    assert_eq!(prim.triangles().len(), 2);
}

#[test]
fn draw_list_follows_the_game() {
    // m0 alpha 0 (not drawn), m1 drawn; then MAT 1 again (no rebuild), SHP 0 drawn with m1.
    let bytes = build(
        &[
            mat("m0", NO_TEXMTX, TRANSPARENT),
            mat("m1", NO_TEXMTX, OPAQUE),
        ],
        false,
        &[0x04, 1, 0x05, 0],
    );
    let f = Nsbmd::parse(&bytes).unwrap();
    let list = f.model().unwrap().draw_list().unwrap();
    let draws: Vec<(Option<u8>, Option<u8>)> =
        list.iter().map(|d| (d.shape(), d.material)).collect();
    assert_eq!(draws, [(Some(1), Some(1)), (Some(0), Some(1))]);
    assert_eq!(list[0].poly_attr, OPAQUE);
    // Node then POSSCALE.
    assert_eq!(list[0].matrix.len(), 2);
    // Swapped culling.
    let sw = f.model().unwrap().draw_list_with(true).unwrap();
    assert_eq!(sw[0].poly_attr, (OPAQUE & !0xC0) | 0x40);
}

#[test]
fn texture_matrix_flags_persist_between_materials() {
    // m0: TEXMTX_USE with every component identity (sets SCALEONE in the shared result);
    // m1: TEXMTX_USE with a scale: the game ignores the scale (SCALEONE stays set) (spec §7).
    // m2: no TEXMTX_USE, but a texture matrix is still sent.
    let m0 = Mat {
        flag: NO_TEXMTX | MatFlag::TEXMTX_USE,
        ..mat("m0", 0, OPAQUE)
    };
    let m1 = Mat {
        flag: (NO_TEXMTX & !MatFlag::TEXMTX_SCALEONE) | MatFlag::TEXMTX_USE,
        scale: Some([0x2000, 0x6000]),
        ..mat("m1", 0, OPAQUE)
    };
    let m2 = mat("m2", NO_TEXMTX, OPAQUE);
    let bytes = build(&[m0, m1, m2], false, &[]);
    let f = Nsbmd::parse(&bytes).unwrap();
    let list = f.model().unwrap().draw_list().unwrap();
    assert_eq!(list.len(), 3);
    for d in &list {
        let TexMtxState::Loaded(mx) = &d.tex_mtx else {
            panic!("{:?}", d.tex_mtx)
        };
        assert_eq!(
            (mx[0], mx[5], mx[13]),
            (0x1000, 0x1000, 0),
            "identity for all three"
        );
    }
    // Alone, m1's scale is used.
    let m1 = Mat {
        flag: (NO_TEXMTX & !MatFlag::TEXMTX_SCALEONE) | MatFlag::TEXMTX_USE,
        scale: Some([0x2000, 0x6000]),
        ..mat("m1", 0, OPAQUE)
    };
    let f = Nsbmd::parse(&build(&[m1], false, &[])).unwrap();
    let list = f.model().unwrap().draw_list().unwrap();
    let TexMtxState::Loaded(mx) = &list[0].tex_mtx else {
        panic!()
    };
    assert_eq!((mx[0], mx[5]), (0x2000, 0x6000));
    assert_eq!(mx[13], (2 * 0x1000 - 2 * 0x6000) * 8 * 8);
}

#[test]
fn envmap_forces_texgen_and_records_the_matrix() {
    let m0 = Mat {
        flag: 0x3FCF,
        effect: true,
        ..mat("m0", 0, OPAQUE)
    };
    let f = Nsbmd::parse(&build(&[m0], false, &[])).unwrap();
    let list = f.model().unwrap().draw_list().unwrap();
    assert_eq!(list[0].tex_image_param >> 30, 2);
    let TexMtxState::EnvMap(e) = &list[0].tex_mtx else {
        panic!()
    };
    assert_eq!(e.scale, [8 << 15, -8 << 15, 1 << 16]);
    assert_eq!(e.texcoord, [64, 64]);
    assert!(e.effect_mtx.is_some());
    assert!(matches!(e.base, TexMtxState::Loaded(_)));
}

#[test]
fn textures_decode_and_bind() {
    let bytes = sample();
    let f = Nsbmd::parse(&bytes).unwrap();
    let t = f.tex0.as_ref().unwrap();
    // 16-colour with colour 0 transparent: texel bytes k*17 → low nibble first.
    let d = t.decode(0, Some(0)).unwrap();
    assert_eq!((d.width, d.height), (8, 8));
    assert_eq!(d.texels[0].alpha, 0); // index 0
    assert_eq!(d.texels[2].rgb, 0x0421); // byte 1 = 0x11 → index 1
    assert_eq!(d.missing_palette_texels, 0);
    // 4x4: block 0 mode 1 → texel 3 transparent, texel 2 = average of colours 0 and 1.
    let d = t.decode(1, Some(1)).unwrap();
    assert_eq!(d.texels[3].alpha, 0);
    assert_eq!(d.texels[1].rgb, 0x0421);
    assert_eq!(d.texels[2].rgb, 0); // (0 + 1) / 2 per channel
    // Binding with the model's own TEX0.
    let res = bind::resolve_textures(
        LoadedModel {
            name: "x",
            file: &f,
        },
        &[],
    )
    .unwrap();
    let b = res.binding.as_ref().unwrap();
    assert!(b.entries.iter().all(|e| e.origin == Origin::OwnTex0));
    for (i, mb) in b.materials.iter().enumerate() {
        assert_eq!(mb.texture, Some(i));
        assert_eq!(mb.palette_of, Some(i));
        let fmt = if i % 2 == 1 { 5 } else { 3 };
        assert_eq!((mb.tex_image_param >> 26) & 7, fmt);
        assert_eq!(
            (mb.tex_image_param >> 16) & 3,
            3,
            "material repeat bits kept"
        );
    }
    let d = res.decode_material(&[], &f, 0).unwrap().unwrap();
    assert_eq!(d.width, 8);
    // A model without TEX0 finds the textures in a registered batch, and nothing without one.
    let plain = Nsbmd::parse(&build(&[mat("m0", NO_TEXMTX, OPAQUE)], false, &[])).unwrap();
    let batch = LoadedModel {
        name: "Tracks/x/textureBatch",
        file: &f,
    };
    let res = bind::resolve_textures(
        LoadedModel {
            name: "tracks/x/a",
            file: &plain,
        },
        &[batch],
    )
    .unwrap();
    let b = res.binding.unwrap();
    assert_eq!(b.entries[0].origin, Origin::Batch(0));
    assert!(b.materials[0].texture.is_some());
    let res = bind::resolve_textures(
        LoadedModel {
            name: "tracks/x/a",
            file: &plain,
        },
        &[],
    )
    .unwrap();
    assert_eq!(res.binding.unwrap().entries[0].origin, Origin::NotFound);
    // A bound sibling's textures are found in the existing table.
    let sib = LoadedModel {
        name: "cars/a/1/lod1",
        file: &f,
    };
    let res = bind::resolve_textures(
        LoadedModel {
            name: "cars/a/1/lod3",
            file: &plain,
        },
        &[sib],
    )
    .unwrap();
    assert_eq!(res.binding.unwrap().entries[0].origin, Origin::Existing(0));
}

#[test]
fn header_checks() {
    let good = sample();
    let mut bad = good.clone();
    bad[0] = b'X';
    assert!(matches!(
        Nsbmd::parse(&bad),
        Err(NsbmdError::BadValue {
            field: "signature",
            ..
        })
    ));
    let mut bad = good.clone();
    bad[6] = 1;
    assert!(matches!(
        Nsbmd::parse(&bad),
        Err(NsbmdError::BadValue {
            field: "version",
            ..
        })
    ));
    let mut bad = good.clone();
    bad.push(0);
    assert!(Nsbmd::parse(&bad).is_err());
    // An SBC opcode without a handler.
    let bytes = build(&[mat("m0", NO_TEXMTX, OPAQUE)], false, &[0x0E]);
    assert!(matches!(
        Nsbmd::parse(&bytes),
        Err(NsbmdError::BadSbcOpcode { byte: 0x0E, .. })
    ));
}

/// Everything the decoder offers, run on possibly broken input: must return, never panic.
fn exercise(bytes: &[u8]) {
    let Ok(f) = Nsbmd::parse(bytes) else { return };
    // Every decode below is charged to one budget, as the app's are.
    let _ = f.accounting();
    for m in &f.models {
        let _ = m.draw_list();
        let _ = m.draw_list_with(true);
        for s in 0..m.shapes.shapes.len() {
            let _ = m.shape_primitives(&f, s as u8);
        }
        for s in 0..m.shapes.shapes.len() {
            let _ = m.shape_commands(&f, s as u8);
        }
        for d in [
            &m.materials.dict,
            &m.node_dict,
            &m.shapes.dict,
            &m.materials.tex_to_mat_dict,
            &m.materials.pltt_to_mat_dict,
        ] {
            let _ = d.tree_misses();
            for n in &d.names {
                let _ = d.find(n);
            }
        }
    }
    if let Some(t) = &f.tex0 {
        let mut budget = DecodeBudget::new();
        for i in 0..t.textures.len() {
            let _ = t.decode_budgeted(i, Some(i), &mut budget);
            let _ = t.decode_budgeted(
                i,
                t.find_palette(&t.textures[i].name.game_palette_name()),
                &mut budget,
            );
        }
        let _ = t.pltt_dict.tree_misses();
    }
    if let Ok(res) = bind::resolve_textures(
        LoadedModel {
            name: "a",
            file: &f,
        },
        &[],
    ) {
        let mut budget = DecodeBudget::new();
        for i in 0..f.model().map(|m| m.materials.materials.len()).unwrap_or(0) {
            let _ = res.decode_material_budgeted(&[], &f, i, &mut budget);
        }
    }
}

#[test]
fn truncation_never_panics() {
    let bytes = sample();
    for len in 0..bytes.len() {
        exercise(&bytes[..len]);
        assert!(
            Nsbmd::parse(&bytes[..len]).is_err(),
            "truncated to {len} parsed"
        );
    }
}

/// 16 materials, shapes, textures and palettes: every dictionary has 16 entries, so lookups by name take the
/// patricia path (`numEntry >= 16`).
fn sample16() -> Vec<u8> {
    const NAMES: [&str; 16] = [
        "m0", "m1", "m2", "m3", "m4", "m5", "m6", "m7", "m8", "m9", "m10", "m11", "m12", "m13",
        "m14", "m15",
    ];
    let mats: Vec<Mat> = NAMES.iter().map(|&n| mat(n, NO_TEXMTX, OPAQUE)).collect();
    build(&mats, true, &[])
}

#[test]
fn mutation_never_panics() {
    mutate(&sample(), 20_000, 0x0BAD_5EED, 5_000);
}

#[test]
fn mutation_of_16_entry_dictionaries_never_panics() {
    let base = sample16();
    let f = Nsbmd::parse(&base).unwrap();
    let t = f.tex0.as_ref().unwrap();
    // The game's palette lookup walks the patricia tree here, and finds every palette.
    assert_eq!(t.pltt_dict.len(), 16);
    for (i, p) in t.palettes.iter().enumerate() {
        assert_eq!(t.find_palette(&p.name), Some(i));
    }
    mutate(&base, 8_000, 0x0016_1616, 2_000);
}

fn mutate(base: &[u8], rounds: usize, seed: u64, min_parsed: usize) {
    let mut rng = Rng(seed);
    let mut parsed = 0;
    for _ in 0..rounds {
        let mut b = base.to_vec();
        for _ in 0..1 + rng.below(4) {
            let i = rng.below(b.len());
            b[i] = match rng.below(4) {
                0 => 0,
                1 => 0xFF,
                _ => rng.next() as u8,
            };
        }
        parsed += usize::from(Nsbmd::parse(&b).is_ok());
        exercise(&b);
    }
    // Most mutations hit data (names, colours, texels, display lists) and still parse, so the decoders behind
    // the parser run on broken values too.
    assert!(parsed > min_parsed, "only {parsed} mutated files parsed");
}

// ---- Limits and the semantics of rarely used SBC commands (review M2 fixes A1-A9) ----

fn repeat(bytes: &[u8], n: usize) -> Vec<u8> {
    bytes
        .iter()
        .copied()
        .cycle()
        .take(bytes.len() * n)
        .collect()
}

fn envmap_mat() -> Mat {
    Mat {
        flag: 0x3FCF,
        effect: true,
        ..mat("m0", 0, OPAQUE)
    }
}

#[test]
fn many_envmaps_stay_flat() {
    // A1: 50 000 ENVMAP + SHP pairs exceed the file's SBC budget: a typed error, no work.
    let huge = build(
        &[envmap_mat()],
        false,
        &repeat(&[0x0C, 0, 0, 0x05, 0], 50_000),
    );
    assert!(matches!(
        Nsbmd::parse(&huge),
        Err(NsbmdError::LimitExceeded {
            limit: MAX_SBC_COMMANDS,
            ..
        })
    ));
    // Within the budget: 4000 ENVMAPs, each followed by a SHP, no MAT load in between. The state never
    // nests: every draw's ENVMAP has the MAT-loaded base and counts the earlier ENVMAPs.
    let f = Nsbmd::parse(&build(
        &[envmap_mat()],
        false,
        &repeat(&[0x0C, 0, 0, 0x05, 0], 4000),
    ))
    .unwrap();
    let list = f.model().unwrap().draw_list().unwrap();
    assert_eq!(list.len(), 4001);
    for (k, d) in list.iter().enumerate() {
        let TexMtxState::EnvMap(e) = &d.tex_mtx else {
            panic!("draw {k}: {:?}", d.tex_mtx)
        };
        assert!(matches!(e.base, TexMtxState::Loaded(_)), "draw {k}");
        assert_eq!(e.earlier, k as u32);
    }
    // Clone and drop of the whole list are flat (this would overflow the stack with nested states).
    let copy = list.clone();
    drop(list);
    drop(copy);
}

#[test]
fn matrix_chains_are_shared_and_capped() {
    // A2: 50 000 POSSCALE + 50 000 SHP and 50 000 NODEDESC exceed the SBC budget.
    for extra in [
        [repeat(&[0x0B], 50_000), repeat(&[0x05, 0], 50_000)].concat(),
        repeat(&[0x26, 0, 0, 0, 0], 50_000),
    ] {
        let bytes = build(&[mat("m0", NO_TEXMTX, OPAQUE)], false, &extra);
        assert!(matches!(
            Nsbmd::parse(&bytes),
            Err(NsbmdError::LimitExceeded { .. })
        ));
    }
    // A chain longer than MAX_MATRIX_OPS: typed error from the draw list.
    let bytes = build(
        &[mat("m0", NO_TEXMTX, OPAQUE)],
        false,
        &repeat(&[0x0B], MAX_MATRIX_OPS),
    );
    let f = Nsbmd::parse(&bytes).unwrap();
    assert!(matches!(
        f.model().unwrap().draw_list(),
        Err(NsbmdError::LimitExceeded {
            limit: MAX_MATRIX_OPS,
            ..
        })
    ));
    // 60 POSSCALEs then 4000 SHPs: every draw shares one chain (no copy per draw).
    let extra = [repeat(&[0x0B], 60), repeat(&[0x05, 0], 4000)].concat();
    let f = Nsbmd::parse(&build(&[mat("m0", NO_TEXMTX, OPAQUE)], false, &extra)).unwrap();
    let list = f.model().unwrap().draw_list().unwrap();
    assert_eq!(list.len(), 4001);
    assert_eq!(list[1].matrix.len(), 2 + 60);
    assert!(
        list[1..]
            .iter()
            .all(|d| Arc::ptr_eq(&d.matrix, &list[1].matrix))
    );
    // 8000 NODEDESC[010] restoring an unset slot: the chain stays 2 long.
    let extra = [repeat(&[0x46, 0, 0, 0, 5], 8000), vec![0x05, 0]].concat();
    let f = Nsbmd::parse(&build(&[mat("m0", NO_TEXMTX, OPAQUE)], false, &extra)).unwrap();
    let list = f.model().unwrap().draw_list().unwrap();
    assert_eq!(
        &list[1].matrix[..],
        [MatrixOp::RestoreUnknown(5), MatrixOp::Node(0)]
    );
    // More than MAX_DRAWS draws.
    let extra = repeat(&[0x05, 0], MAX_DRAWS);
    let f = Nsbmd::parse(&build(&[mat("m0", NO_TEXMTX, OPAQUE)], false, &extra)).unwrap();
    assert!(matches!(
        f.model().unwrap().draw_list(),
        Err(NsbmdError::LimitExceeded {
            limit: MAX_DRAWS,
            ..
        })
    ));
}

#[test]
fn aliased_models_and_nop_programs_are_rejected() {
    // A3: 255 dictionary entries aliasing one model (here with a 20 000-byte NOP SBC).
    let nops = vec![0u8; 20_000];
    let mats = [mat("m0", NO_TEXMTX, OPAQUE)];
    let bytes = build_opts(&Opts {
        mats: &mats,
        with_tex0: false,
        sbc_extra: &nops,
        aliases: 255,
        evp: 0,
        alias_texture: false,
    });
    let err = Nsbmd::parse(&bytes).unwrap_err();
    assert!(
        matches!(err, NsbmdError::Invalid { what: "models", .. }),
        "{err}"
    );
    // One model with the NOP program: over the file's SBC budget.
    let bytes = build(&mats, false, &nops);
    assert!(matches!(
        Nsbmd::parse(&bytes),
        Err(NsbmdError::LimitExceeded {
            limit: MAX_SBC_COMMANDS,
            ..
        })
    ));
}

#[test]
fn display_list_commands_are_small_and_streamed() {
    // A4: a command is at most 24 bytes; a 1 MiB list of zero words (4 Mi NOPs) is over the per-list limit,
    // both when decoded and when assembled (streamed, nothing kept per command).
    assert!(std::mem::size_of::<GxCommand>() <= 16);
    assert!(std::mem::size_of::<GxInstr>() <= 24);
    let zeros = vec![0u8; 1 << 20];
    let limit = |r: Result<(), NsbmdError>| {
        matches!(
            r,
            Err(NsbmdError::LimitExceeded {
                limit: MAX_DL_COMMANDS,
                ..
            })
        )
    };
    assert!(limit(gx::decode(&zeros, 0).map(|_| ())));
    assert!(limit(gx::assemble_bytes(&zeros, 0).map(|_| ())));
    // Exactly at the limit: fine.
    let at_limit = vec![0u8; MAX_DL_COMMANDS];
    assert_eq!(
        gx::decode(&at_limit, 0).unwrap().commands.len(),
        MAX_DL_COMMANDS
    );
    assert!(
        gx::assemble_bytes(&at_limit, 0)
            .unwrap()
            .primitives
            .is_empty()
    );
    // A5: offsets that do not fit are errors, not overflows.
    assert!(gx::decode(&[0; 8], usize::MAX - 2).is_err());
    assert!(gx::decode(&[0; 8], 1 << 40).is_err());
    // A matrix payload decodes (boxed) and is still refused by the assembler.
    let mut dl = vec![0x1Bu8, 0, 0, 0];
    dl.extend([0u8; 12]);
    let d = gx::decode(&dl, 0).unwrap();
    assert_eq!(d.commands[0].cmd, GxCommand::MtxScale(Box::new([0; 3])));
    assert!(matches!(
        gx::assemble(&d),
        Err(NsbmdError::GxUnsupported("MTX_SCALE"))
    ));
}

#[test]
fn comp4x4_counts_missing_colours_per_texel() {
    // A6: mode 2 needs four colours; a two-colour palette is short, but only texels selecting slot 2 or 3
    // are missing.
    let e = tmds_core::nsbmd::TextureEntry {
        name: ResName::new("t").unwrap(),
        image_param: 5 << 26,
        extra_param: 8 | (8 << 11),
    };
    let mut img = vec![0u8; 16]; // every texel selects slot 0
    img[0] = 0b11_10_01_00; // block 0 row 0: slots 0, 1, 2, 3
    let mut idx = vec![0u8; 8];
    for b in 0..4 {
        idx[2 * b + 1] = 0x80; // mode 2, palette offset 0
    }
    let d = tmds_core::nsbmd::tex::decode_texels(&e, &img, Some(&idx), &[0x1F, 0x3E0]).unwrap();
    assert_eq!(d.missing_palette_texels, 2);
    assert_eq!(d.texels[1].rgb, 0x3E0);
}

#[test]
fn aliased_large_textures_hit_the_decode_budget() {
    // A9: 16 texture entries all aliasing one 1024x1024 image: a budget decodes 4, then refuses.
    const NAMES: [&str; 16] = [
        "m0", "m1", "m2", "m3", "m4", "m5", "m6", "m7", "m8", "m9", "m10", "m11", "m12", "m13",
        "m14", "m15",
    ];
    let mats: Vec<Mat> = NAMES.iter().map(|&n| mat(n, NO_TEXMTX, OPAQUE)).collect();
    let bytes = build_opts(&Opts {
        mats: &mats,
        with_tex0: true,
        sbc_extra: &[],
        aliases: 1,
        evp: 0,
        alias_texture: true,
    });
    let f = Nsbmd::parse(&bytes).unwrap();
    let t = f.tex0.as_ref().unwrap();
    let mut budget = DecodeBudget::new();
    let mut ok = 0;
    let mut err = None;
    for i in 0..t.textures.len() {
        match t.decode_budgeted(i, Some(i), &mut budget) {
            Ok(d) => {
                assert_eq!((d.width, d.height), (1024, 1024));
                ok += 1;
            }
            Err(e) => {
                err = Some(e);
                break;
            }
        }
    }
    assert_eq!(ok, MAX_DECODED_TEXELS / (1024 * 1024));
    assert!(matches!(
        err,
        Some(NsbmdError::LimitExceeded {
            what: "decoded texels",
            ..
        })
    ));
    assert_eq!(budget.texels(), MAX_DECODED_TEXELS);
    // The same through the binding (every material bound to its own aliased texture).
    let res = bind::resolve_textures(
        LoadedModel {
            name: "a",
            file: &f,
        },
        &[],
    )
    .unwrap();
    let mut budget = DecodeBudget::new();
    let results: Vec<_> = (0..16)
        .map(|m| res.decode_material_budgeted(&[], &f, m, &mut budget))
        .collect();
    assert_eq!(
        results.iter().filter(|r| matches!(r, Ok(Some(_)))).count(),
        4
    );
    // Budget arithmetic is checked.
    let mut b = DecodeBudget::new();
    assert!(b.charge(usize::MAX, 2).is_err());
    assert_eq!((b.textures(), b.texels()), (0, 0));
}

#[test]
fn rare_sbc_commands_follow_the_game() {
    // A8: NODEMIX, CALLDL, BB, BBY, PRJMAP and the MAT cache flags.
    let mats = [mat("m0", NO_TEXMTX, OPAQUE), mat("m1", NO_TEXMTX, OPAQUE)];
    // NODEMIX dest 3 from (stack 0, envelope 1, weight 255) and (stack 1, envelope 0, 1); then SHP; restore 3.
    let extra = [
        0x09, 3, 2, 0, 1, 255, 1, 0, 1, 0x05, 0, // NODEMIX, SHP
        0x03, 3, 0x05, 1, // MTX restore 3, SHP
        0x07, 0, 0x05, 0, // BB node 0, SHP
        0x68, 0, 7, 3, 0x05, 0, // BBY[011] node 0 dest 7 src 3, SHP
        0x0D, 1, 0, 0x05, 1, // PRJMAP mat 1, SHP
        0x0A, 4, 0, 0, 0, 8, 0, 0, 0, // CALLDL rel 4, size 8
    ];
    let bytes = build_opts(&Opts {
        mats: &mats,
        with_tex0: false,
        sbc_extra: &extra,
        aliases: 1,
        evp: 2,
        alias_texture: false,
    });
    let f = Nsbmd::parse(&bytes).unwrap();
    let m = f.model().unwrap();
    assert_eq!(m.evp_mtx.len(), 2);
    let list = m.draw_list().unwrap();
    let mix = &list[2];
    assert!(matches!(mix.matrix[..], [MatrixOp::NodeMix { .. }]));
    assert_eq!(
        list[3].matrix, mix.matrix,
        "MTX restore of the NODEMIX slot"
    );
    assert_eq!(
        list[4].matrix.last(),
        Some(&MatrixOp::Billboard {
            node: 0,
            y_axis: false
        })
    );
    // BBY[011]: restore 3 (the NODEMIX matrix), then the billboard.
    assert!(matches!(
        list[5].matrix[..],
        [
            MatrixOp::NodeMix { .. },
            MatrixOp::Billboard {
                node: 0,
                y_axis: true
            }
        ]
    ));
    assert_eq!(list[6].tex_image_param >> 30, 3);
    assert_eq!(list[6].tex_mtx, TexMtxState::PrjMap { material: 1 });
    let call = &list[7];
    assert_eq!(call.shape(), None);
    let tmds_core::nsbmd::DrawSource::CallDl { offset, size } = call.source else {
        panic!()
    };
    assert_eq!((offset, size), (call.sbc_offset + 4, 8));

    // MAT[010] writes the cache on a miss and reads it on a hit: ENVMAP's texgen change to the cached result
    // survives a later MAT[010] of the same material; with MAT[001] (read only) the material is rebuilt.
    for (flag, texgen) in [(0x40u8, 2), (0x20, 0)] {
        let extra = [
            0x04 | flag,
            0,
            0x0C,
            0,
            0,
            0x05,
            0, // MAT[flag] 0, ENVMAP 0, SHP 0
            0x04,
            1,
            0x05,
            1, // MAT 1, SHP 1
            0x04 | flag,
            0,
            0x05,
            0, // MAT[flag] 0, SHP 0
        ];
        let f = Nsbmd::parse(&build(&mats, false, &extra)).unwrap();
        let list = f.model().unwrap().draw_list().unwrap();
        let last = list.last().unwrap();
        assert_eq!(last.material, Some(0));
        assert_eq!(last.tex_image_param >> 30, texgen, "flag {flag:#x}");
    }
}
