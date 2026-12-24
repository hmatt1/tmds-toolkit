//! `tmds model info|textures`: a model file's structure, its materials with the textures the game would bind,
//! and its textures as PNG files.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use tmds_core::nsbmd::bind::{self, LoadedModel, Origin, Resolution};
use tmds_core::nsbmd::gx::{GxCommand, PrimitiveKind};
use tmds_core::nsbmd::tex::{DecodeBudget, DecodedTexture};
use tmds_core::nsbmd::{Model, NodeRotation, Nsbmd, TexMtxState};
use tmds_core::vfs::Vfs;

use crate::writing::Writer;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Finds a model in the VFS: the path as given (`graphics/tracks/sta/foo.nsbmd`), or a model name
/// (`Tracks/sta/foo`) as `graphics/<name>.nsbmd`. Returns the index path.
pub fn find_model(vfs: &Vfs<'_>, path: &str) -> Result<String> {
    for candidate in [path.to_owned(), format!("graphics/{path}.nsbmd")] {
        if let Some(node) = vfs.find(&candidate)
            && !vfs.index().is_dir(node)
        {
            return Ok(vfs.index().path(node));
        }
    }
    Err(format!("no model {path:?} (tried it and graphics/{path}.nsbmd)").into())
}

/// The model and the files of its game load context (`bind::game_load_context`) that exist.
pub struct Loaded {
    pub path: String,
    pub file: Nsbmd,
    pub context: Vec<(String, Nsbmd)>,
}

pub fn load(vfs: &Vfs<'_>, path: &str) -> Result<Loaded> {
    let path = find_model(vfs, path)?;
    let file = Nsbmd::parse(&vfs.read_path(&path)?).map_err(|e| format!("{path}: {e}"))?;
    let mut context = Vec::new();
    for name in bind::game_load_context(&path) {
        let p = format!("graphics/{name}.nsbmd");
        if vfs.find(&p).is_some() {
            let f = Nsbmd::parse(&vfs.read_path(&p)?).map_err(|e| format!("{p}: {e}"))?;
            context.push((name, f));
        }
    }
    Ok(Loaded {
        path,
        file,
        context,
    })
}

impl Loaded {
    pub fn loaded(&self) -> Vec<LoadedModel<'_>> {
        self.context
            .iter()
            .map(|(name, file)| LoadedModel { name, file })
            .collect()
    }

    pub fn resolve(&self) -> Result<Resolution> {
        Ok(bind::resolve_textures(
            LoadedModel {
                name: &self.path,
                file: &self.file,
            },
            &self.loaded(),
        )?)
    }
}

fn fx(v: i64) -> String {
    let neg = v < 0;
    let a = v.unsigned_abs();
    let int = a >> 12;
    let frac = a & 0xFFF;
    let mut s = format!("{}{int}", if neg { "-" } else { "" });
    if frac != 0 {
        // Exact decimal of frac / 4096 (at most 12 digits).
        let mut digits = String::new();
        let mut f = frac * 1_000_000_000_000 / 4096;
        let mut n = 12;
        while f.is_multiple_of(10) && n > 0 {
            f /= 10;
            n -= 1;
        }
        let _ = write!(digits, "{f:0n$}");
        s.push('.');
        s.push_str(&digits);
    }
    s
}

fn rgb(c: u32) -> String {
    format!("({},{},{})", c & 31, (c >> 5) & 31, (c >> 10) & 31)
}

fn poly_attr(pa: u32) -> String {
    let mode = ["modulate", "decal", "toon/highlight", "shadow"][((pa >> 4) & 3) as usize];
    // Bits 6-7: render back faces / render front faces (`GXCull`).
    let cull =
        ["no faces drawn", "cull front", "cull back", "no culling"][((pa >> 6) & 3) as usize];
    let mut s = format!(
        "lights {:04b} {mode}, {cull}, alpha {}, id {}",
        pa & 0xF,
        (pa >> 16) & 31,
        (pa >> 24) & 63
    );
    for (bit, name) in [
        (11, "xlu-depth"),
        (12, "far-clip"),
        (13, "1dot"),
        (14, "depth-equal"),
        (15, "fog"),
    ] {
        if pa & (1 << bit) != 0 {
            s.push_str(", ");
            s.push_str(name);
        }
    }
    s
}

fn tex_image(p: u32) -> String {
    let fmt = tmds_core::nsbmd::TexFormat::from_raw(p >> 26).name();
    let texgen = ["none", "texcoord", "normal", "vertex"][(p >> 30) as usize];
    format!(
        "{fmt} {}x{}{}{}{}{}{}, texgen {texgen}",
        8 << ((p >> 20) & 7),
        8 << ((p >> 23) & 7),
        if p & (1 << 16) != 0 { " repS" } else { "" },
        if p & (1 << 17) != 0 { " repT" } else { "" },
        if p & (1 << 18) != 0 { " flipS" } else { "" },
        if p & (1 << 19) != 0 { " flipT" } else { "" },
        if p & (1 << 29) != 0 {
            " c0-transparent"
        } else {
            ""
        },
    )
}

/// The text of `tmds model info`.
pub fn info_text(l: &Loaded) -> Result<String> {
    let f = &l.file;
    let mut o = String::new();
    writeln!(o, "File:      {} ({} bytes)", l.path, f.bytes().len())?;
    writeln!(
        o,
        "Blocks:    MDL0 {} bytes{}",
        f.mdl0.size,
        f.tex0
            .as_ref()
            .map(|t| format!(", TEX0 {} bytes", t.size))
            .unwrap_or_default()
    )?;
    let acc = f.accounting();
    writeln!(
        o,
        "Bytes:     {} structures, {} padding bytes, {} shared regions, {}",
        acc.regions.len(),
        acc.padding_bytes(),
        acc.shared.len(),
        if acc.is_complete() {
            "all accounted for".to_owned()
        } else {
            format!("{} accounting issues: {:?}", acc.issues.len(), acc.issues)
        }
    )?;
    writeln!(o, "Models:    {}", f.models.len())?;
    let res = l.resolve()?;
    for m in &f.models {
        model_text(&mut o, l, m, &res)?;
    }
    if let Some(t) = &f.tex0 {
        writeln!(
            o,
            "\nTEX0: {} textures, {} palettes",
            t.textures.len(),
            t.palettes.len()
        )?;
        for (i, e) in t.textures.iter().enumerate() {
            let pal = t
                .find_palette(&e.name.game_palette_name())
                .map(|p| format!("palette {p} {}", t.palettes[p].name))
                .unwrap_or_else(|| "no palette".into());
            writeln!(
                o,
                "  tex {i:3} {:<16} {}, image @{:#x} {} bytes, {pal}",
                e.name.to_text(),
                tex_image(e.image_param),
                e.image_offset(),
                e.image_len()
            )?;
        }
        for (i, p) in t.palettes.iter().enumerate() {
            writeln!(
                o,
                "  pal {i:3} {:<16} @{:#x}{}",
                p.name.to_text(),
                p.byte_offset(),
                if p.flag & 1 != 0 { " (4-colour)" } else { "" }
            )?;
        }
    }
    Ok(o)
}

fn model_text(o: &mut String, l: &Loaded, m: &Model, res: &Resolution) -> Result<()> {
    let f = &l.file;
    let i = &m.info;
    writeln!(o, "\nModel {:?} ({} bytes)", m.name.to_text(), m.size)?;
    writeln!(
        o,
        "  nodes {}, materials {}, shapes {}; vertices {}, polygons {} (triangles {}, quads {})",
        i.num_node, i.num_mat, i.num_shp, i.num_vertex, i.num_polygon, i.num_triangle, i.num_quad
    )?;
    writeln!(
        o,
        "  posScale {} (inverse {}), scaling rule {}, texture-matrix mode {}",
        fx(i.pos_scale.into()),
        fx(i.inv_pos_scale.into()),
        i.scaling_rule,
        i.tex_mtx_mode
    )?;
    let bs = i64::from(i.box_pos_scale);
    let b = |v: i16| fx((i64::from(v) * bs) >> 12);
    writeln!(
        o,
        "  box corner ({}, {}, {}) size ({}, {}, {})",
        b(i.box_xyz[0]),
        b(i.box_xyz[1]),
        b(i.box_xyz[2]),
        b(i.box_whd[0]),
        b(i.box_whd[1]),
        b(i.box_whd[2])
    )?;
    writeln!(o, "  Nodes:")?;
    for (k, n) in m.nodes.iter().enumerate() {
        let mut s = format!("    {k} {:<16} flag {:#06x}", n.name.to_text(), n.flag);
        if let Some(t) = n.trans {
            let _ = write!(
                s,
                " T({}, {}, {})",
                fx(t[0].into()),
                fx(t[1].into()),
                fx(t[2].into())
            );
        }
        match n.rot {
            NodeRotation::Identity => {}
            r => {
                let mtx = r.matrix().map(|v| fx(v.into()));
                let _ = write!(s, " R[{}]", mtx.join(", "));
            }
        }
        if let Some((sc, _)) = n.scale {
            let _ = write!(
                s,
                " S({}, {}, {})",
                fx(sc[0].into()),
                fx(sc[1].into()),
                fx(sc[2].into())
            );
        }
        writeln!(o, "{s}")?;
    }
    writeln!(o, "  SBC ({} bytes):", m.sbc_len)?;
    for ins in &m.sbc {
        writeln!(o, "    {ins}")?;
    }
    let ctx: Vec<&str> = l.context.iter().map(|(n, _)| n.as_str()).collect();
    writeln!(
        o,
        "  Materials (texture binding after the game's load context {ctx:?}):"
    )?;
    let binding = res.binding.as_ref();
    for (k, mat) in m.materials.materials.iter().enumerate() {
        writeln!(
            o,
            "    {k:2} {:<16} flag {:#06x} size {:#x}",
            mat.name.to_text(),
            mat.flag,
            mat.size
        )?;
        writeln!(
            o,
            "       diffuse {} ambient {} specular {} emission {}{}{}",
            rgb(mat.dif_amb),
            rgb(mat.dif_amb >> 16),
            rgb(mat.spe_emi),
            rgb(mat.spe_emi >> 16),
            if mat.dif_amb & 0x8000 != 0 {
                ", vertex colour"
            } else {
                ""
            },
            if mat.spe_emi & 0x8000 != 0 {
                ", shininess table"
            } else {
                ""
            },
        )?;
        writeln!(o, "       {}", poly_attr(mat.poly_attr))?;
        let mb = binding.and_then(|b| b.materials.get(k));
        let param = mb.map_or(mat.tex_image_param, |b| b.tex_image_param);
        let texture = match mb.and_then(|b| b.texture) {
            Some(t) => {
                let gt = &res.manager.textures[t];
                let from = match gt.file {
                    bind::FileId::Model => "own TEX0".to_owned(),
                    bind::FileId::Loaded(i) => l.context.get(i).map_or("?".into(), |c| c.0.clone()),
                };
                let pal = mb
                    .and_then(|b| b.palette_of)
                    .and_then(|p| res.manager.textures.get(p))
                    .map(|p| p.palette_name.to_text())
                    .unwrap_or_else(|| "none".into());
                format!(
                    "texture {:?} from {from}, palette {pal:?}: {}",
                    gt.name.to_text(),
                    tex_image(param)
                )
            }
            None if (param >> 26) & 7 == 0 => "untextured".to_owned(),
            None => format!("unbound: {}", tex_image(param)),
        };
        writeln!(o, "       {texture}")?;
        if let Some([s, t]) = mat.tex_scale {
            writeln!(
                o,
                "       texture scale ({}, {})",
                fx(s.into()),
                fx(t.into())
            )?;
        }
    }
    if let Some(b) = binding {
        let missing: Vec<String> = b
            .entries
            .iter()
            .filter(|e| e.origin == Origin::NotFound || e.origin == Origin::OwnIndexOutOfRange)
            .map(|e| e.name.to_text())
            .collect();
        if !missing.is_empty() {
            writeln!(
                o,
                "  Textures the game does not find in this context: {missing:?}"
            )?;
        }
    }
    writeln!(o, "  Shapes:")?;
    for (k, s) in m.shapes.shapes.iter().enumerate() {
        let dl = m.shape_commands(f, k as u8)?;
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for c in &dl.commands {
            if !matches!(c.cmd, GxCommand::Nop) {
                *counts.entry(c.cmd.name()).or_default() += 1;
            }
        }
        let prims = m.shape_primitives(f, k as u8)?;
        let mut pk: BTreeMap<PrimitiveKind, (usize, usize)> = BTreeMap::new();
        for p in &prims.primitives {
            let e = pk.entry(p.kind).or_default();
            e.0 += 1;
            e.1 += p.vertices.len();
        }
        writeln!(
            o,
            "    {k:2} {:<16} flag {:#x} display list {} bytes; primitives {:?}; commands {:?}",
            s.name.to_text(),
            s.flag,
            s.size_dl,
            pk.iter()
                .map(|(k, (n, v))| format!("{k:?} {n} ({v} vertices)"))
                .collect::<Vec<_>>(),
            counts
        )?;
    }
    writeln!(o, "  Draw order (SBC as the game runs it):")?;
    for d in m.draw_list()? {
        let tm = match &d.tex_mtx {
            TexMtxState::Unknown => String::new(),
            TexMtxState::Loaded(_) => ", texture matrix".into(),
            TexMtxState::EnvMap(_) => ", environment map".into(),
            TexMtxState::PrjMap { .. } => ", projection map".into(),
        };
        writeln!(o, "    shape {:?} material {:?}{tm}", d.shape(), d.material)?;
    }
    Ok(())
}

/// A file-name-safe version of a texture name: ASCII letters, digits, `-` and `_` only (so no dots, spaces or
/// separators), and never a Windows device name (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`9`, `LPT1`-`9`, checked as
/// `vfs extract` does), which gets a leading `_`.
fn file_stem(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "_".into()
    } else if crate::windows_reserved(&s) {
        format!("_{s}")
    } else {
        s
    }
}

/// `tmds model textures`: the file's own `TEX0` textures (each with its game palette), or, for a model
/// without one, the textures its materials resolve to in the game's load context. Each texture is decoded,
/// encoded and written before the next one is decoded; all of them go through one
/// [`tmds_core::nsbmd::tex::DecodeBudget`]. Returns the files written.
pub fn write_textures(l: &Loaded, (to, outdir): (&Writer<'_>, &Path)) -> Result<Vec<String>> {
    let mut budget = DecodeBudget::new();
    let mut writer = PngWriter {
        to,
        outdir,
        used: HashSet::new(),
        written: Vec::new(),
    };
    if let Some(t) = &l.file.tex0 {
        for (i, e) in t.textures.iter().enumerate() {
            let pal = t.find_palette(&e.name.game_palette_name());
            let d = t.decode_budgeted(i, pal, &mut budget)?;
            writer.write(&e.name.to_text(), &d)?;
        }
    } else {
        let res = l.resolve()?;
        let loaded = l.loaded();
        let mut seen = HashSet::new();
        if let Some(b) = &res.binding {
            for (k, mb) in b.materials.iter().enumerate() {
                let Some(t) = mb.texture else { continue };
                if !seen.insert((t, mb.palette_of)) {
                    continue;
                }
                if let Some(d) = res.decode_material_budgeted(&loaded, &l.file, k, &mut budget)? {
                    let name = res
                        .manager
                        .textures
                        .get(t)
                        .map_or_else(String::new, |g| g.name.to_text());
                    writer.write(&name, &d)?;
                }
            }
        }
    }
    Ok(writer.written)
}

struct PngWriter<'a> {
    to: &'a Writer<'a>,
    outdir: &'a Path,
    used: HashSet<String>,
    written: Vec<String>,
}

impl PngWriter<'_> {
    fn write(&mut self, name: &str, d: &DecodedTexture) -> Result<()> {
        let base = file_stem(name);
        let mut stem = base.clone();
        let mut n = 1;
        while !self.used.insert(stem.to_ascii_lowercase()) {
            n += 1;
            stem = format!("{base}_{n}");
        }
        let file = format!("{stem}.png");
        let (w, h) = (u32::try_from(d.width)?, u32::try_from(d.height)?);
        let png = png_rgba(w, h, &d.rgba)?;
        let path = self.outdir.join(&file);
        self.to.write(&path, &png)?;
        self.written.push(file);
        Ok(())
    }
}

/// Largest image `png_rgba` encodes (filtered bytes): 1 GiB.
const MAX_PNG_RAW: usize = 1 << 30;

/// An uncompressed (stored-deflate) RGBA8 PNG. No dependency: PNG needs only CRC-32 and Adler-32 here.
/// Sizes are checked (also on 32-bit targets); `rgba` shorter than `width × height × 4` is padded with zeros
/// (transparent black), longer is cut.
pub fn png_rgba(width: u32, height: u32, rgba: &[u8]) -> std::result::Result<Vec<u8>, String> {
    let too_big = || format!("{width}x{height} image is too large to encode");
    let row = usize::try_from(width)
        .ok()
        .and_then(|w| w.checked_mul(4))
        .ok_or_else(too_big)?;
    let h = usize::try_from(height).map_err(|_| too_big())?;
    let raw_len = row
        .checked_add(1)
        .and_then(|r| r.checked_mul(h))
        .filter(|&n| n <= MAX_PNG_RAW)
        .ok_or_else(too_big)?;
    let mut raw = Vec::with_capacity(raw_len);
    for y in 0..h {
        raw.push(0); // filter: none
        let start = y.saturating_mul(row);
        let have = rgba.get(start..).unwrap_or(&[]);
        let take = have.len().min(row);
        raw.extend_from_slice(&have[..take]);
        raw.resize(raw.len() + (row - take), 0);
    }
    // zlib stream with stored blocks (5 bytes of header per 65535 bytes).
    let blocks = raw.len().div_ceil(0xFFFF).max(1);
    let mut z = Vec::with_capacity(raw.len() + 5 * blocks + 6);
    z.extend([0x78, 0x01]);
    let mut chunks = raw.chunks(0xFFFF).peekable();
    if chunks.peek().is_none() {
        z.extend([1, 0, 0, 0xFF, 0xFF]);
    }
    while let Some(c) = chunks.next() {
        z.push(u8::from(chunks.peek().is_none()));
        let len = c.len() as u16; // chunks of at most 0xFFFF bytes
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let idat_len = u32::try_from(z.len()).map_err(|_| too_big())?;

    let mut out = Vec::with_capacity(z.len() + 64);
    out.extend([0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut ihdr = Vec::new();
    ihdr.extend(width.to_be_bytes());
    ihdr.extend(height.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]); // 8-bit RGBA
    for (kind, data, len) in [
        (b"IHDR", &ihdr, 13),
        (b"IDAT", &z, idat_len),
        (b"IEND", &Vec::new(), 0),
    ] {
        out.extend(len.to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend(crc.to_be_bytes());
    }
    Ok(out)
}
fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
        }
    }
    !c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_structure() {
        let png = png_rgba(2, 1, &[255, 0, 0, 255, 0, 255, 0, 128]).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[12..16], b"IHDR");
        assert!(png.ends_with(&[0xAE, 0x42, 0x60, 0x82])); // IEND's CRC
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn png_pads_short_input_and_checks_sizes() {
        // 2x2 with only one pixel given: same file as the explicit zero padding.
        let short = png_rgba(2, 2, &[9, 9, 9, 9]).unwrap();
        let mut full = vec![0u8; 16];
        full[..4].copy_from_slice(&[9, 9, 9, 9]);
        assert_eq!(short, png_rgba(2, 2, &full).unwrap());
        // Larger than the encoder's limit (and than 32-bit sizes): an error, no allocation.
        assert!(png_rgba(u32::MAX, u32::MAX, &[]).is_err());
        assert!(png_rgba(1 << 15, 1 << 15, &[]).is_err());
        // A 70 000-byte image spans two stored blocks.
        let big = png_rgba(100, 175, &[]).unwrap();
        assert!(big.len() > 70_000);
    }

    #[test]
    fn fixed_point_text() {
        assert_eq!(fx(0x1000), "1");
        assert_eq!(fx(0x800), "0.5");
        assert_eq!(fx(-0x1800), "-1.5");
        assert_eq!(fx(1), "0.000244140625");
    }

    #[test]
    fn stems() {
        assert_eq!(file_stem("Sta/Road D"), "Sta_Road_D");
        assert_eq!(file_stem(""), "_");
        for reserved in ["CON", "con", "nul", "COM1", "lpt9", "aux", "PRN"] {
            assert_eq!(file_stem(reserved), format!("_{reserved}"));
        }
        // "CON .txt" / "nul.x": the space and dot become `_`, so the stem is not a device name any more.
        assert_eq!(file_stem("CON .txt"), "CON__txt");
        assert_eq!(file_stem("nul.x"), "nul_x");
        for ok in ["COM0", "COM10", "console", "LPT"] {
            assert_eq!(file_stem(ok), ok);
        }
        for s in ["CON", "aux", "CON .txt", "Sta/Road D", "a:b*c"] {
            assert!(
                crate::safe_component(&format!("{}.png", file_stem(s))),
                "{s}"
            );
        }
    }
}
