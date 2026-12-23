//! Synthetic `.nsbmd` files built in-test (no ROM bytes), for the adapter's regression tests. Layout per
//! `docs/formats/nsbmd.md` (§3-§11): one model, one node, one shape per material (a 4-vertex triangle strip
//! with texture coordinates and normals), materials bound to textures by explicit lists, and an optional
//! `TEX0` with 16-colour or 4-colour textures whose image data may alias.

use tmds_core::nsbmd::ResName;

fn name16(s: &str) -> [u8; 16] {
    ResName::new(s).map(|n| n.0).unwrap_or([0; 16])
}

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

/// A patricia tree as NitroSystem walks it (root node 0, refBit 127; one node per entry).
fn patricia(names: &[[u8; 16]]) -> Vec<[u8; 4]> {
    let mut nodes: Vec<[u8; 4]> = vec![[127, 0, 0, 0]];
    for (i, key) in names.iter().enumerate() {
        let entry = i as u8;
        let new = nodes.len() as u8;
        if nodes[0][1] == 0 {
            nodes.push([0, new, new, entry]);
            nodes[0][1] = new;
            continue;
        }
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
            .unwrap_or(0);
        let (mut p, mut x) = (0usize, usize::from(nodes[0][1]));
        let mut from_right = false;
        while nodes[p][0] > nodes[x][0] && nodes[x][0] > d {
            p = x;
            from_right = bit(key, nodes[x][0]);
            x = usize::from(if from_right { nodes[x][2] } else { nodes[x][1] });
        }
        nodes.push(if bit(key, d) {
            [d, x as u8, new, entry]
        } else {
            [d, new, x as u8, entry]
        });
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

fn dict_size(n: usize, unit: usize) -> usize {
    8 + 4 * (n + 1) + 4 + unit * n + 16 * n
}

fn dict(names: &[String], unit: usize, data: &[Vec<u8>]) -> Vec<u8> {
    let n = names.len();
    let keys: Vec<[u8; 16]> = names.iter().map(|s| name16(s)).collect();
    let ofs_entry = 8 + 4 * (n + 1);
    let size = dict_size(n, unit);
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
        out.extend(d);
    }
    for k in &keys {
        out.extend(k);
    }
    out
}

fn u32le(v: u32) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

/// A material.
pub struct Mat {
    pub name: String,
    /// `NNSG3dMatFlag`.
    pub flag: u16,
    pub poly_attr: u32,
    pub tex_image: u32,
    /// `origWidth`, `origHeight`.
    pub orig: (u16, u16),
    /// Texture scale (`TEXMTX_SCALEONE` must be clear in `flag`).
    pub scale: Option<[i32; 2]>,
}

/// Light 0, modulate, back faces culled, alpha 31.
pub const OPAQUE: u32 = 0x001F_0081;
/// Colours from the material, no texture matrix (`TEXMTX_SCALEONE|ROTZERO|TRANSZERO`, colours 6-11).
pub const NO_TEXMTX: u16 = 0x0FCE;
/// Repeat S and T.
pub const REPEAT: u32 = 0x0003_0000;

impl Mat {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            flag: NO_TEXMTX,
            poly_attr: OPAQUE,
            tex_image: REPEAT,
            orig: (8, 8),
            scale: None,
        }
    }
}

/// A `TEX0` texture entry.
pub struct Tex {
    pub name: String,
    /// `texImageParam` (offset / 8, size, format, colour 0 transparent).
    pub param: u32,
    /// `extraParam` (origWidth, origHeight).
    pub extra: u32,
}

impl Tex {
    /// A 16-colour texture of `8 << sw` × `8 << sh` at image offset `offset` (bytes).
    pub fn c16(name: &str, sw: u32, sh: u32, offset: usize) -> Self {
        Self::fmt(name, 3, sw, sh, offset)
    }

    /// A texture of format `fmt` (`GXTexFmt`).
    pub fn fmt(name: &str, fmt: u32, sw: u32, sh: u32, offset: usize) -> Self {
        Self {
            name: name.into(),
            param: ((offset / 8) as u32) | (sw << 20) | (sh << 23) | (fmt << 26),
            extra: (8 << sw) | ((8 << sh) << 11) | (1 << 31),
        }
    }
}

/// A whole file.
pub struct Spec {
    /// Node data after the flag/`_00` words' position: the full node data (flag u16, `_00` i16, then the
    /// parts the flag says are present).
    pub node_data: Vec<u8>,
    /// fx32.
    pub pos_scale: i32,
    pub mats: Vec<Mat>,
    /// The SBC including its `RET`.
    pub sbc: Vec<u8>,
    /// Texture→material bindings: (texture name, materials).
    pub tex_bind: Vec<(String, Vec<u8>)>,
    /// Palette→material bindings: (palette name, materials).
    pub pltt_bind: Vec<(String, Vec<u8>)>,
    /// `TEX0` (if any): textures, palette names with their offsets (bytes), texel data, palette data.
    pub tex0: Option<Tex0Spec>,
    /// Every shape's display list (default: a 4-vertex strip).
    pub dl: Option<Vec<u8>>,
}

/// A display list with one triangle strip of `1 + 4·k` vertices (VTX_16, then VTX_DIFF steps), then a zero
/// word: `4·k − 1` triangles.
pub fn long_strip(k: usize) -> Vec<u8> {
    let mut w = vec![0x0000_2340u32, 2, 0, 0];
    for _ in 0..k {
        w.extend([0x2828_2828, 1, 1 << 10, 1, 1 << 10]);
    }
    w.push(0);
    w.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// `TEX0` contents.
pub struct Tex0Spec {
    pub textures: Vec<Tex>,
    /// (palette name, byte offset into `pal`, 4-colour flag).
    pub palettes: Vec<(String, usize, bool)>,
    pub texdata: Vec<u8>,
    pub pal: Vec<u8>,
}

/// Identity node (`TRANS_ZERO|ROT_ZERO|SCALE_ONE`).
pub fn identity_node() -> Vec<u8> {
    let mut v = 7u16.to_le_bytes().to_vec();
    v.extend(0x1000u16.to_le_bytes());
    v
}

/// A node with only a scale (`TRANS_ZERO|ROT_ZERO`, scale and inverse scale present), fx32.
pub fn scale_node(s: [i32; 3]) -> Vec<u8> {
    let mut v = 3u16.to_le_bytes().to_vec();
    v.extend(0x1000u16.to_le_bytes());
    for x in s {
        v.extend(u32le(x as u32));
    }
    for x in s {
        let inv = if x == 0 {
            0
        } else {
            (0x100_0000i64 / i64::from(x)) as i32
        };
        v.extend(u32le(inv as u32));
    }
    v
}

/// The usual SBC: NODEDESC, NODE, POSSCALE, then MAT i / SHP i for every material, POSSCALE[001], RET.
pub fn default_sbc(n: usize) -> Vec<u8> {
    let mut sbc = vec![0x26, 0, 0, 0, 0, 0x02, 0, 1, 0x0B];
    for i in 0..n {
        sbc.extend([0x04, i as u8, 0x05, i as u8]);
    }
    sbc.extend([0x2B, 0x01]);
    sbc
}

impl Spec {
    /// `n` materials `m<i>`, each bound to texture `t<i>` with palette `t<i>_pl`, no `TEX0`.
    pub fn new(n: usize) -> Self {
        Self {
            node_data: identity_node(),
            pos_scale: 0x1000,
            mats: (0..n).map(|i| Mat::new(&format!("m{i}"))).collect(),
            sbc: default_sbc(n),
            tex_bind: (0..n).map(|i| (format!("t{i}"), vec![i as u8])).collect(),
            pltt_bind: (0..n)
                .map(|i| (format!("t{i}_pl"), vec![i as u8]))
                .collect(),
            tex0: None,
            dl: None,
        }
    }

    /// Own `TEX0` with textures `t<i>` (16-colour 8×8, own image data) and palettes `t<i>_pl`.
    pub fn with_tex0(mut self) -> Self {
        let n = self.mats.len();
        let textures = (0..n)
            .map(|i| Tex::c16(&format!("t{i}"), 0, 0, 32 * i))
            .collect();
        let palettes = (0..n)
            .map(|i| (format!("t{i}_pl"), 32 * i, false))
            .collect();
        let texdata = (0..32 * n).map(|k| (k as u8).wrapping_mul(17)).collect();
        let pal = (0..16 * n as u16)
            .flat_map(|k| k.wrapping_mul(0x0421).to_le_bytes())
            .collect();
        self.tex0 = Some(Tex0Spec {
            textures,
            palettes,
            texdata,
            pal,
        });
        self
    }

    pub fn build(&self) -> Vec<u8> {
        let n = self.mats.len();
        let node_dict_at = 0x40;
        let node_data_at = node_dict_at + dict_size(1, 4);
        let sbc_at = node_data_at + self.node_data.len();
        let mut sbc_bytes = self.sbc.clone();
        pad4(&mut sbc_bytes);
        let mat_at = sbc_at + sbc_bytes.len();

        // Material block.
        let names: Vec<String> = self.mats.iter().map(|m| m.name.clone()).collect();
        let tn: Vec<String> = self.tex_bind.iter().map(|b| b.0.clone()).collect();
        let pn: Vec<String> = self.pltt_bind.iter().map(|b| b.0.clone()).collect();
        let d_t = 4 + dict_size(n, 4);
        let d_p = d_t + dict_size(tn.len(), 4);
        let lists_at = d_p + dict_size(pn.len(), 4);
        let mut lists = Vec::new();
        let mut entry = |mats: &[u8]| {
            let mut v = ((lists_at + lists.len()) as u16).to_le_bytes().to_vec();
            v.extend([mats.len() as u8, 0]);
            lists.extend_from_slice(mats);
            v
        };
        let t_entries: Vec<Vec<u8>> = self.tex_bind.iter().map(|b| entry(&b.1)).collect();
        let p_entries: Vec<Vec<u8>> = self.pltt_bind.iter().map(|b| entry(&b.1)).collect();
        let data_at = (lists_at + lists.len()).div_ceil(4) * 4;
        let mut mat_data = Vec::new();
        let mut mat_offsets = Vec::new();
        for m in &self.mats {
            mat_offsets.push(data_at + mat_data.len());
            let size = 0x2C + if m.scale.is_some() { 8 } else { 0 };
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
            v.extend(m.orig.0.to_le_bytes());
            v.extend(m.orig.1.to_le_bytes());
            v.extend(u32le(0x1000));
            v.extend(u32le(0x1000));
            if let Some([s, t]) = m.scale {
                v.extend(u32le(s as u32));
                v.extend(u32le(t as u32));
            }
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
        mb.extend(dict(&tn, 4, &t_entries));
        mb.extend(dict(&pn, 4, &p_entries));
        mb.extend(&lists);
        pad4(&mut mb);
        mb.extend(mat_data);
        let shp_at = mat_at + mb.len();

        // Shapes: one triangle strip per material.
        let dl = self.dl.clone().unwrap_or_else(display_list);
        let sn: Vec<String> = (0..n).map(|i| format!("s{i}")).collect();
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
        let model_size = shp_at + sb.len();
        let mut model = Vec::new();
        for v in [model_size, sbc_at, mat_at, shp_at, model_size] {
            model.extend(u32le(v as u32));
        }
        model.extend([0, 0, 0, 1, n as u8, n as u8, 1, 0]);
        model.extend(u32le(self.pos_scale as u32));
        let inv = if self.pos_scale == 0 {
            0
        } else {
            (0x100_0000i64 / i64::from(self.pos_scale)) as i32
        };
        model.extend(u32le(inv as u32));
        for v in [10u16, 4, 4, 0] {
            model.extend(v.to_le_bytes());
        }
        for v in [-0x800i16, -0x800, -0x800, 0x1000, 0x1000, 0x1000] {
            model.extend(v.to_le_bytes());
        }
        model.extend(u32le(0x1000));
        model.extend(u32le(0x1000));
        model.extend(dict(
            &["node0".to_owned()],
            4,
            &[u32le(dict_size(1, 4) as u32)],
        ));
        model.extend(&self.node_data);
        model.extend(&sbc_bytes);
        model.extend(mb);
        model.extend(sb);

        let mut mdl0 = b"MDL0".to_vec();
        let mdl_dict = dict(
            &["model".to_owned()],
            4,
            &[u32le((8 + dict_size(1, 4)) as u32)],
        );
        mdl0.extend(u32le((8 + mdl_dict.len() + model.len()) as u32));
        mdl0.extend(mdl_dict);
        mdl0.extend(model);

        let tex0 = self.tex0.as_ref().map(|t| {
            let nt = t.textures.len();
            let np = t.palettes.len();
            let td = 0x3C;
            let pd = td + dict_size(nt, 8);
            let tex_at = pd + dict_size(np, 4);
            let pal_at = tex_at + t.texdata.len();
            let size = pal_at + t.pal.len();
            let mut b = b"TEX0".to_vec();
            b.extend(u32le(size as u32));
            b.extend(u32le(0));
            b.extend(((t.texdata.len() / 8) as u16).to_le_bytes());
            b.extend(0x3Cu16.to_le_bytes());
            b.extend([0, 0, 0, 0]);
            b.extend(u32le(tex_at as u32));
            b.extend(u32le(0));
            b.extend(0u16.to_le_bytes());
            b.extend(0x3Cu16.to_le_bytes());
            b.extend([0, 0, 0, 0]);
            b.extend(u32le(pal_at as u32));
            b.extend(u32le(pal_at as u32));
            b.extend(u32le(0));
            b.extend(((t.pal.len() / 8) as u16).to_le_bytes());
            b.extend(0u16.to_le_bytes());
            b.extend((pd as u16).to_le_bytes());
            b.extend(0u16.to_le_bytes());
            b.extend(u32le(pal_at as u32));
            let tnames: Vec<String> = t.textures.iter().map(|x| x.name.clone()).collect();
            let tentries: Vec<Vec<u8>> = t
                .textures
                .iter()
                .map(|x| {
                    let mut e = u32le(x.param);
                    e.extend(u32le(x.extra));
                    e
                })
                .collect();
            b.extend(dict(&tnames, 8, &tentries));
            let pnames: Vec<String> = t.palettes.iter().map(|p| p.0.clone()).collect();
            let pentries: Vec<Vec<u8>> = t
                .palettes
                .iter()
                .map(|p| {
                    // Offsets are in 8-byte units (`PaletteEntry::byte_offset`).
                    let mut e = ((p.1 / 8) as u16).to_le_bytes().to_vec();
                    e.extend(u16::from(p.2).to_le_bytes());
                    e
                })
                .collect();
            b.extend(dict(&pnames, 4, &pentries));
            b.extend(&t.texdata);
            b.extend(&t.pal);
            b
        });

        let blocks = 1 + usize::from(tex0.is_some());
        let mut file = b"BMD0".to_vec();
        file.extend(0xFEFFu16.to_le_bytes());
        file.extend(2u16.to_le_bytes());
        let total = 16 + 4 * blocks + mdl0.len() + tex0.as_ref().map_or(0, Vec::len);
        file.extend(u32le(total as u32));
        file.extend(16u16.to_le_bytes());
        file.extend((blocks as u16).to_le_bytes());
        file.extend(u32le((16 + 4 * blocks) as u32));
        if tex0.is_some() {
            file.extend(u32le((16 + 4 * blocks + mdl0.len()) as u32));
        }
        file.extend(mdl0);
        if let Some(t) = tex0 {
            file.extend(t);
        }
        file
    }
}

/// A script compiled by the Lua 5.0 of any other program on a PC, which does nothing: whole, but for the size of its numbers and
/// the test number (doubles) as the game's are. It names its source, as they all do.
pub fn foreign_script(source: &str) -> Vec<u8> {
    let mut b = b"\x1bLua\x50\x01\x04\x04\x04\x06\x08\x09\x09\x08".to_vec();
    b.extend(3.141_592_653_589_793e7_f64.to_le_bytes());
    let source = format!("@C:/Users/{source}/script.lua\0");
    b.extend(u32le(source.len() as u32));
    b.extend(source.as_bytes());
    b.extend(u32le(0));
    // Upvalues, parameters, varargs, registers; then no lines, locals, names of upvalues, constants and functions.
    b.extend([0, 0, 0, 2]);
    b.extend([0; 5 * 4]);
    // One instruction: RETURN 0 1.
    b.extend(u32le(1));
    b.extend(u32le(27 | 1 << 15));
    b
}

/// One triangle strip of 4 vertices with texture coordinates and normals, then a zero word.
fn display_list() -> Vec<u8> {
    let w = [
        0x2321_2240u32, // BEGIN, TEXCOORD, NORMAL, VTX_16
        2,              // triangle strip
        0x0080_0000,    // s = 0, t = 8 texels
        0x0000_01FF,    // normal x ≈ 1
        0x0000_0000,    // VTX_16 (0, 0,
        0x0000_0000,    //          0)
        0x4125_2622,    // TEXCOORD, VTX_XZ, VTX_XY, END
        0x0000_0080,    // s = 8 texels
        0x0000_1000,    // x = 1, z = 0
        0x1000_1000,    // x = 1, y = 1
        0x0000_2800,    // VTX_DIFF
        0x0000_03FF,    // dx = −1
        0x0000_0000,    // zero word
    ];
    w.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tmds_core::nsbmd::Nsbmd;

    #[test]
    fn builds_parseable_files() {
        let f = Nsbmd::parse(&Spec::new(3).with_tex0().build()).expect("parses");
        let m = f.model().expect("model");
        assert_eq!(m.materials.materials.len(), 3);
        assert_eq!(f.tex0.as_ref().map(|t| t.textures.len()), Some(3));
        assert_eq!(m.draw_list().expect("draws").len(), 3);
        let mut s = Spec::new(1);
        s.node_data = scale_node([0x2000; 3]);
        s.pos_scale = 0x4000;
        let f = Nsbmd::parse(&s.build()).expect("parses");
        assert!(f.model().expect("model").nodes[0].scale.is_some());
    }
}
