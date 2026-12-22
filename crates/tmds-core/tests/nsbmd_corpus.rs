//! `.nsbmd` corpus tests against the user's own ROM: every model file parses, every byte is accounted for (L1),
//! and the census matches `docs/formats/nsbmd.md` §16. Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test -p tmds-core --test nsbmd_corpus -- --include-ignored`. When included and
//! `TMDS_ROM` is missing they fail, never pass. The census is written to `$CARGO_TARGET_TMPDIR/nsbmd_census.txt`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::OnceLock;

use tmds_core::nsbmd::bind::{self, LoadedModel, Origin};
use tmds_core::nsbmd::gx::PrimitiveKind;
use tmds_core::nsbmd::sbc::SbcCommand;
use tmds_core::nsbmd::tex::TexFormat;
use tmds_core::nsbmd::{MatFlag, Nsbmd, ShapeFlag, TexMtxState};
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;

fn env_path(var: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => panic!("{var} is not set: corpus tests need the ROM ({var}); see docs/development.md"),
    }
}

/// Every `.nsbmd` in the VFS: (index path, bytes), in entry order.
fn files() -> &'static [(String, Vec<u8>)] {
    static FILES: OnceLock<Vec<(String, Vec<u8>)>> = OnceLock::new();
    FILES.get_or_init(|| {
        let path = env_path("TMDS_ROM");
        let rom_bytes =
            std::fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        let rom = Rom::open(&rom_bytes).expect("TMDS_ROM is the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        vfs.files()
            .filter_map(|node| {
                let p = vfs.index().path(node);
                p.ends_with(".nsbmd")
                    .then(|| (p, vfs.read(node).expect("read model").into_owned()))
            })
            .collect()
    })
}

fn parsed() -> &'static [(String, Nsbmd)] {
    static P: OnceLock<Vec<(String, Nsbmd)>> = OnceLock::new();
    P.get_or_init(|| {
        files()
            .iter()
            .map(|(p, b)| {
                (
                    p.clone(),
                    Nsbmd::parse(b).unwrap_or_else(|e| panic!("{p}: {e}")),
                )
            })
            .collect()
    })
}

fn write_census(name: &str, text: &str) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let _ = std::fs::write(dir.join(name), text);
}

fn count<K: Ord>(m: &mut BTreeMap<K, usize>, k: K) {
    *m.entry(k).or_default() += 1;
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_file_parses_and_is_fully_accounted() {
    let p = parsed();
    assert_eq!(p.len(), 1747);
    let mut padding: BTreeMap<String, usize> = BTreeMap::new();
    let mut shared = 0;
    for (path, f) in p {
        let a = f.accounting();
        assert!(a.is_complete(), "{path}: {:?}", a.issues);
        for (_, len, kind) in &a.padding {
            *padding.entry(format!("{kind:?}")).or_default() += len;
        }
        shared += a.shared.len();
    }
    // Padding only after the SBC (to a multiple of 4), after the binding index lists (spec §6, §8.1) and the
    // 8 bytes after each of the 87 4-colour palettes (the next palette starts on a 16-byte boundary, §11).
    println!("padding {padding:?}, shared {shared}");
    let kinds: Vec<&str> = padding.keys().map(String::as_str).collect();
    assert_eq!(
        kinds,
        ["Some(BindingList)", "Some(Palette)", "Some(Sbc)"],
        "{padding:?}"
    );
    assert_eq!(padding["Some(Palette)"], 87 * 8);
    // Shared image data: `glass`/`white` in 34 car models; one shared palette (spec §11).
    assert_eq!(shared, 35, "shared regions");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn structure_census_matches_spec() {
    let p = parsed();
    let mut c = String::new();
    let mut top: BTreeMap<String, usize> = BTreeMap::new();
    let mut low = 0;
    let (mut with_tex, mut models, mut nodes, mut mats, mut shps) = (0, 0, 0, 0, 0);
    let (mut vtx, mut poly, mut max_vtx, mut max_poly) = (0usize, 0usize, 0u16, 0u16);
    let (mut min_size, mut max_size) = (usize::MAX, 0);
    let mut per_model_mat = BTreeSet::new();
    let mut pos_scale: BTreeMap<i32, usize> = BTreeMap::new();
    let mut node_flags: BTreeMap<u16, usize> = BTreeMap::new();
    let mut mat_flags: BTreeMap<u16, usize> = BTreeMap::new();
    let mut dict_dummy: BTreeMap<u16, usize> = BTreeMap::new();
    let mut tree_misses = 0;
    for (path, f) in p {
        let first = path.split('/').nth(1).unwrap_or("").to_owned();
        count(&mut top, first);
        low += usize::from(path.ends_with("_low.nsbmd"));
        with_tex += usize::from(f.tex0.is_some());
        models += f.models.len();
        min_size = min_size.min(f.bytes().len());
        max_size = max_size.max(f.bytes().len());
        let m = f.model().unwrap();
        assert_eq!(
            (m.info.scaling_rule, m.info.tex_mtx_mode, m.info.sbc_type),
            (0, 0, 0),
            "{path}"
        );
        assert_eq!(m.info.num_mat, m.info.num_shp, "{path}");
        assert_eq!(usize::from(m.info.num_mat), m.materials.materials.len());
        assert_eq!(m.ofs_evp_mtx, m.size, "{path}: envelope matrices");
        assert_eq!(
            i64::from(m.info.pos_scale) * i64::from(m.info.inv_pos_scale),
            1 << 24,
            "{path}"
        );
        nodes += m.nodes.len();
        mats += m.materials.materials.len();
        shps += m.shapes.shapes.len();
        per_model_mat.insert(m.materials.materials.len());
        vtx += usize::from(m.info.num_vertex);
        poly += usize::from(m.info.num_polygon);
        max_vtx = max_vtx.max(m.info.num_vertex);
        max_poly = max_poly.max(m.info.num_polygon);
        count(&mut pos_scale, m.info.pos_scale);
        for n in &m.nodes {
            count(&mut node_flags, n.flag);
        }
        for mat in &m.materials.materials {
            count(&mut mat_flags, mat.flag);
            assert_eq!(usize::from(mat.size), mat.parts_len(), "{path}");
        }
        let mut dicts = vec![
            &f.model_dict,
            &m.node_dict,
            &m.materials.dict,
            &m.materials.tex_to_mat_dict,
            &m.materials.pltt_to_mat_dict,
            &m.shapes.dict,
        ];
        if let Some(t) = &f.tex0 {
            dicts.push(&t.tex_dict);
            dicts.push(&t.pltt_dict);
        }
        for d in dicts {
            assert_eq!(d.revision, 0, "{path}");
            count(&mut dict_dummy, d.dummy);
            tree_misses += d.tree_misses().len();
            if let Some(root) = d.nodes.first() {
                assert_eq!((root.ref_bit, root.idx_entry), (127, 0), "{path}");
            }
        }
    }
    writeln!(c, "top-level dirs: {top:?}; _low {low}").unwrap();
    writeln!(
        c,
        "with TEX0 {with_tex}; models {models}; nodes {nodes}; materials {mats}; shapes {shps}"
    )
    .unwrap();
    writeln!(c, "materials per model {per_model_mat:?}").unwrap();
    writeln!(
        c,
        "vertices {vtx} polygons {poly}; max {max_vtx}/{max_poly}; sizes {min_size}..{max_size}"
    )
    .unwrap();
    writeln!(c, "posScale {pos_scale:?}").unwrap();
    writeln!(c, "node flags {node_flags:?}").unwrap();
    writeln!(c, "material flags {mat_flags:?}").unwrap();
    writeln!(c, "dict dummy {dict_dummy:?}; tree misses {tree_misses}").unwrap();
    write_census("nsbmd_census.txt", &c);
    println!("{c}");

    let expect_top: BTreeMap<String, usize> = [
        ("cars", 265),
        ("envmaps", 4),
        ("hud", 1),
        ("misc", 9),
        ("network", 1),
        ("particles", 3),
        ("sky", 9),
        ("tracks", 1455),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    assert_eq!(top, expect_top);
    assert_eq!(low, 651);
    assert_eq!((with_tex, models, nodes), (128, 1747, 1747));
    assert_eq!((mats, shps), (5756, 5756));
    assert_eq!(per_model_mat.first(), Some(&1));
    assert_eq!(per_model_mat.last(), Some(&17));
    assert_eq!(
        (vtx, poly, max_vtx, max_poly),
        (886_149, 354_456, 8382, 2714)
    );
    assert_eq!(min_size, 480);
    assert!(
        max_size <= 312 * 1024 && max_size > 311 * 1024,
        "{max_size}"
    );
    assert_eq!(pos_scale.get(&0x1000), Some(&232));
    assert_eq!(pos_scale.get(&0x4000), Some(&791));
    assert_eq!(
        pos_scale.keys().copied().collect::<Vec<_>>(),
        [
            0x1000, 0x2000, 0x4000, 0x8000, 0x1_0000, 0x2_0000, 0x8_0000, 0x10_0000
        ]
    );
    assert_eq!(
        node_flags,
        BTreeMap::from([(3, 2), (6, 7), (7, 1737), (0x288, 1)])
    );
    assert_eq!(
        mat_flags,
        BTreeMap::from([(0x1FCD, 17), (0x1FCE, 5563), (0x3FCF, 176)])
    );
    assert_eq!(dict_dummy.keys().copied().collect::<Vec<_>>(), [8]);
    assert_eq!(tree_misses, 0);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn sbc_and_display_list_census_matches_spec() {
    let p = parsed();
    let mut sbc: BTreeMap<String, usize> = BTreeMap::new();
    let mut gx: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut prims: BTreeMap<PrimitiveKind, usize> = BTreeMap::new();
    let mut shape_flags: BTreeMap<&'static str, usize> = BTreeMap::new();
    let (mut draws, mut outside, mut leftover) = (0, 0, 0);
    let mut persisted = 0;
    let mut texmtx: BTreeMap<String, usize> = BTreeMap::new();
    for (path, f) in p {
        let m = f.model().unwrap();
        for i in &m.sbc {
            let key = if i.byte >> 5 != 0 {
                format!("{}[{:03b}]", i.cmd.name(), i.byte >> 5)
            } else {
                i.cmd.name().to_owned()
            };
            count(&mut sbc, key);
        }
        // Every material and shape is referenced; every MAT is followed by its SHP.
        let mut used_mat = BTreeSet::new();
        let mut used_shp = BTreeSet::new();
        for i in &m.sbc {
            match i.cmd {
                SbcCommand::Mat { material, .. } => {
                    used_mat.insert(material);
                }
                SbcCommand::Shp { shape } => {
                    used_shp.insert(shape);
                }
                _ => {}
            }
        }
        assert_eq!(used_mat.len(), m.materials.materials.len(), "{path}");
        assert_eq!(used_shp.len(), m.shapes.shapes.len(), "{path}");
        let list = m.draw_list().unwrap();
        draws += list.len();
        for item in &list {
            let key = match &item.tex_mtx {
                TexMtxState::Unknown => "unknown".to_owned(),
                TexMtxState::Loaded(mx) => {
                    let id = mx[0] == 0x1000 && mx[5] == 0x1000 && mx[12] == 0 && mx[13] == 0;
                    if id {
                        "identity".to_owned()
                    } else {
                        "scaled".to_owned()
                    }
                }
                TexMtxState::EnvMap(_) => "envmap".to_owned(),
                TexMtxState::PrjMap { .. } => "prjmap".to_owned(),
            };
            count(&mut texmtx, key);
            // A material without TEXMTX_USE whose draw still loads a texture matrix (result-flag persistence).
            if let Some(mi) = item.material {
                let mat = &m.materials.materials[usize::from(mi)];
                if mat.flag & MatFlag::TEXMTX_USE == 0
                    && matches!(item.tex_mtx, TexMtxState::Loaded(_))
                {
                    persisted += 1;
                }
                // A material with a scale whose loaded matrix lost it.
                if let (Some([s, _]), TexMtxState::Loaded(mx)) = (mat.tex_scale, &item.tex_mtx)
                    && mat.flag & MatFlag::TEXMTX_USE != 0
                {
                    assert_eq!(mx[0], s, "{path}: scale dropped by flag persistence");
                }
            }
        }
        for (si, s) in m.shapes.shapes.iter().enumerate() {
            let dl = m
                .shape_commands(f, si as u8)
                .unwrap_or_else(|e| panic!("{path}: {e}"));
            assert_eq!(dl.len, s.size_dl as usize);
            assert!(dl.ends_with_zero_word, "{path} shape {si}");
            let mut has = BTreeSet::new();
            for c in &dl.commands {
                count(&mut gx, c.cmd.name());
                has.insert(c.cmd.opcode());
            }
            for (bit, op, name) in [
                (ShapeFlag::USE_NORMAL, 0x21, "normal"),
                (ShapeFlag::USE_COLOR, 0x20, "color"),
                (ShapeFlag::USE_TEXCOORD, 0x22, "texcoord"),
                (ShapeFlag::USE_RESTOREMTX, 0x14, "restoremtx"),
            ] {
                assert_eq!(
                    s.flag & bit != 0,
                    has.contains(&op),
                    "{path} shape {si} {name}"
                );
                if s.flag & bit != 0 {
                    count(&mut shape_flags, name);
                }
            }
            let pr = m.shape_primitives(f, si as u8).unwrap();
            outside += pr.vertices_outside;
            for prim in &pr.primitives {
                count(&mut prims, prim.kind);
                let n = prim.vertices.len();
                leftover += match prim.kind {
                    PrimitiveKind::Triangles => n % 3,
                    PrimitiveKind::Quads => n % 4,
                    PrimitiveKind::TriangleStrip => usize::from(n < 3),
                    PrimitiveKind::QuadStrip => usize::from(n < 4 || n % 2 != 0),
                };
            }
            assert!(pr.other_commands.is_empty(), "{path}");
        }
    }
    let text = format!(
        "SBC {sbc:?}\nGX {gx:?}\nprimitives {prims:?}\nshape flags {shape_flags:?}\ndraws {draws}, \
         texmtx {texmtx:?}, persisted texmtx {persisted}\n"
    );
    write_census("nsbmd_census_sbc.txt", &text);
    println!("{text}");
    let s = |k: &str| sbc.get(k).copied().unwrap_or(0);
    assert_eq!(s("NODEDESC[001]"), 1747);
    assert_eq!(
        (s("NODE"), s("MAT"), s("SHP"), s("RET")),
        (1747, 5756, 5756, 1747)
    );
    assert_eq!((s("POSSCALE"), s("POSSCALE[001]")), (1515, 1515));
    assert_eq!((s("ENVMAP"), s("BB")), (176, 2));
    assert_eq!(sbc.len(), 9, "{sbc:?}");
    let g = |k: &str| gx.get(k).copied().unwrap_or(0);
    assert_eq!(
        [
            g("TEXCOORD"),
            g("NORMAL"),
            g("VTX_16"),
            g("VTX_DIFF"),
            g("VTX_XY"),
            g("VTX_XZ"),
            g("VTX_YZ"),
            g("VTX_10"),
            g("COLOR")
        ],
        [
            853_944, 472_240, 355_573, 173_623, 165_990, 115_124, 69_366, 6473, 2272
        ]
    );
    assert_eq!(
        (g("BEGIN_VTXS"), g("END_VTXS"), g("NOP")),
        (80_782, 80_782, 104_063)
    );
    assert_eq!(gx.len(), 12, "{gx:?}");
    assert_eq!(
        prims,
        BTreeMap::from([
            (PrimitiveKind::Triangles, 1925),
            (PrimitiveKind::Quads, 3871),
            (PrimitiveKind::TriangleStrip, 52_614),
            (PrimitiveKind::QuadStrip, 22_372),
        ])
    );
    assert_eq!((outside, leftover), (0, 0));
    assert_eq!(
        shape_flags,
        BTreeMap::from([("color", 2247), ("normal", 5714), ("texcoord", 5539)])
    );
    assert_eq!(draws, 5756);
    // Result-flag persistence (spec §7): 428 draws of materials without TEXMTX_USE still load a texture matrix
    // (an earlier material's), harmless since all of them have texgen 0; no scale is ever dropped (asserted
    // above), and every ENVMAP draw sees the ENVMAP matrix.
    assert_eq!(persisted, 428);
    assert_eq!(
        texmtx,
        BTreeMap::from([
            ("envmap".to_owned(), 176),
            ("identity".to_owned(), 352),
            ("scaled".to_owned(), 93),
            ("unknown".to_owned(), 5135),
        ])
    );
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn material_census_matches_spec() {
    let p = parsed();
    let mut light: BTreeMap<u32, usize> = BTreeMap::new();
    let mut mode: BTreeMap<u32, usize> = BTreeMap::new();
    let mut cull: BTreeMap<u32, usize> = BTreeMap::new();
    let mut texgen: BTreeMap<u32, usize> = BTreeMap::new();
    let mut other = BTreeSet::new();
    let (mut textured, mut repeat, mut flip, mut decal_equal) = (0, 0, 0, 0);
    let mut num_idx = BTreeSet::new();
    for (path, f) in p {
        let m = f.model().unwrap();
        for e in m
            .materials
            .tex_to_mat
            .iter()
            .chain(&m.materials.pltt_to_mat)
        {
            num_idx.insert(e.num_idx);
            assert_eq!(e.flag, 0, "{path}");
        }
        for mat in &m.materials.materials {
            let pa = mat.poly_attr;
            count(&mut light, pa & 0xF);
            count(&mut mode, (pa >> 4) & 3);
            count(&mut cull, (pa >> 6) & 3);
            count(&mut texgen, mat.tex_image_param >> 30);
            other.insert((
                (pa >> 16) & 31,
                (pa >> 24) & 63,
                (pa >> 15) & 1,
                mat.poly_attr_mask,
                mat.tex_image_param_mask,
                mat.mag_w,
                mat.mag_h,
                mat.tex_pltt_base,
                mat.dif_amb >> 15 & 1,
                mat.spe_emi >> 15 & 1,
            ));
            assert_eq!(pa & !mat.poly_attr_mask, 0, "{path}");
            if (pa >> 4) & 3 == 1 {
                decal_equal += usize::from(pa & (1 << 14) != 0);
            }
            let bound = m
                .materials
                .tex_to_mat
                .iter()
                .any(|e| e.materials.contains(&mat_index(m, mat)));
            if bound {
                textured += 1;
                repeat += usize::from((mat.tex_image_param >> 16) & 3 == 3);
                flip += usize::from((mat.tex_image_param >> 18) & 3 != 0);
            }
            if mat.flag & MatFlag::WIREFRAME != 0 {
                panic!("{path}: wireframe");
            }
        }
    }
    println!("light {light:?} mode {mode:?} cull {cull:?} texgen {texgen:?} other {other:?}");
    assert_eq!(light, BTreeMap::from([(0, 42), (1, 4631), (8, 1083)]));
    assert_eq!(mode, BTreeMap::from([(0, 5724), (1, 32)]));
    assert_eq!(decal_equal, 32);
    assert_eq!(cull, BTreeMap::from([(2, 5729), (3, 27)]));
    assert_eq!(texgen, BTreeMap::from([(0, 5563), (1, 17), (2, 176)]));
    assert_eq!(
        other,
        BTreeSet::from([(31, 0, 0, 0x3F1F_F8FF, 0xFFFF_FFFF, 0x1000, 0x1000, 0, 1, 0)])
    );
    assert_eq!((textured, repeat, flip), (5715, 5715, 0));
    assert_eq!(num_idx, BTreeSet::from([1, 2, 3]));
}

fn mat_index(m: &tmds_core::nsbmd::Model, mat: &tmds_core::nsbmd::Material) -> u8 {
    m.materials
        .materials
        .iter()
        .position(|x| std::ptr::eq(x, mat))
        .unwrap() as u8
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn texture_census_matches_spec() {
    let p = parsed();
    let mut formats: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut sizes: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut names = BTreeSet::new();
    let (mut textures, mut palettes, mut trns256, mut missing) = (0, 0, 0, 0);
    let mut pltt4_blocks = 0;
    let mut spans: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (path, f) in p {
        let Some(t) = &f.tex0 else { continue };
        let has4 = t.textures.iter().any(|e| e.format() == TexFormat::Pltt4);
        assert_eq!(t.pltt_flag == 0x8000, has4, "{path}");
        pltt4_blocks += usize::from(has4);
        assert_eq!((t.tex_ofs_dict, t.tex4x4_ofs_dict), (0x3C, 0x3C), "{path}");
        palettes += t.palettes.len();
        for (i, e) in t.textures.iter().enumerate() {
            textures += 1;
            names.insert(e.name);
            count(&mut formats, e.format().name());
            count(&mut sizes, (e.width(), e.height()));
            trns256 += usize::from(e.format() == TexFormat::Pltt256 && e.color0_transparent());
            assert_eq!(
                (e.orig_width() as usize, e.orig_height() as usize),
                (e.width(), e.height())
            );
            assert_eq!(e.extra_param & !0x3F_FFFF, 0x8000_0000, "{path}");
            assert_eq!((e.image_param >> 16) & 0xF, 0, "{path}");
            assert_eq!(e.image_param >> 30, 0, "{path}");
            assert_eq!(e.game_size(), e.image_len(), "{path}");
            // Every texture has its game-named palette in the same TEX0; decode with it.
            let pi = t
                .find_palette(&e.name.game_palette_name())
                .unwrap_or_else(|| panic!("{path}"));
            assert_eq!(
                t.palettes[pi].flag & 1 != 0,
                e.format() == TexFormat::Pltt4,
                "{path}"
            );
            let d = t
                .decode(i, Some(pi))
                .unwrap_or_else(|err| panic!("{path} {}: {err}", e.name));
            assert_eq!(d.rgba.len(), 4 * e.width() * e.height());
            missing += d.missing_palette_texels;
        }
        // Every palette is named after a texture by the game's rule; the game's upload size equals the stored
        // span (to the next palette or the end), except 4-colour palettes (8 bytes in a 16-byte span).
        let end = usize::from(t.pltt_size) * 8;
        for (pi, pe) in t.palettes.iter().enumerate() {
            let owner = t
                .textures
                .iter()
                .find(|e| e.name.game_palette_name() == pe.name);
            let owner = owner.unwrap_or_else(|| panic!("{path}: {}", pe.name));
            let next = t
                .palettes
                .iter()
                .map(|q| q.byte_offset())
                .filter(|&o| o > pe.byte_offset())
                .min()
                .unwrap_or(end);
            let span = next - pe.byte_offset();
            let game = t.game_palette_size(pi, owner.format());
            let key = if owner.format() == TexFormat::Pltt4 || game != span {
                (game, span)
            } else {
                (1, 0)
            };
            // The texture uses only the colours stored in the span (the rest of what the game uploads belongs
            // to the next palettes).
            let ti = t
                .textures
                .iter()
                .position(|e| e.name == owner.name)
                .unwrap();
            let colors = t.palette_colors(pi, owner.format()).unwrap();
            let cut = &colors[..colors.len().min(span / 2)];
            let (img, idx) = t.image_bytes(owner).unwrap();
            let d = tmds_core::nsbmd::tex::decode_texels(&t.textures[ti], img, idx, cut).unwrap();
            assert_eq!(d.missing_palette_texels, 0, "{path} {}", owner.name);
            count(&mut spans, key);
        }
    }
    println!("formats {formats:?} sizes {sizes:?} missing {missing} palette spans {spans:?}");
    // (1, 0): the game's upload size = the stored span; (8, 16): 4-colour palettes; (upload, span) otherwise:
    // 33 palettes are stored shorter than the game uploads (spec §11).
    assert_eq!(
        spans,
        BTreeMap::from([
            ((1, 0), 467),
            ((8, 16), 87),
            ((32, 16), 1),
            ((64, 32), 3),
            ((512, 32), 1),
            ((512, 64), 1),
            ((512, 96), 1),
            ((512, 128), 2),
            ((512, 240), 1),
            ((512, 304), 1),
            ((512, 384), 17),
            ((512, 432), 1),
            ((512, 448), 2),
            ((512, 480), 1),
            ((512, 496), 1),
        ])
    );
    assert_eq!(
        (textures, names.len(), palettes, pltt4_blocks),
        (587, 197, 587, 52)
    );
    assert_eq!(
        formats,
        BTreeMap::from([
            ("16-colour", 76),
            ("256-colour", 96),
            ("4-colour", 87),
            ("4x4", 217),
            ("A3I5", 8),
            ("A5I3", 103),
        ])
    );
    assert_eq!(trns256, 35);
    assert_eq!(sizes.get(&(512, 512)), Some(&48));
    assert_eq!(sizes.get(&(256, 256)), Some(&97));
    assert_eq!(sizes.get(&(64, 64)), Some(&114));
    assert_eq!(sizes.keys().next(), Some(&(8, 8)));
    assert_eq!(missing, 0, "texels indexing past their palette");
}

/// Texture resolution with the game's load context (spec §13: own 477, batch 4710, sibling 438, none 26).
#[test]
#[ignore = "needs TMDS_ROM"]
fn texture_resolution_matches_spec() {
    let p = parsed();
    let by_name: HashMap<String, &Nsbmd> = p
        .iter()
        .map(|(path, f)| {
            let n = path
                .trim_start_matches("graphics/")
                .trim_end_matches(".nsbmd")
                .to_owned();
            (n, f)
        })
        .collect();
    let mut origins: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut not_found = BTreeSet::new();
    let mut not_found_by: BTreeMap<String, usize> = BTreeMap::new();
    let mut order_mismatch = 0;
    let (mut bound_mats, mut palette_mismatch) = (0, 0);
    for (path, f) in p {
        let m = f.model().unwrap();
        if let Some(t) = &f.tex0 {
            // The game binds own textures by position: the binding dictionary lists the TEX0 names in order.
            for (i, e) in m.materials.tex_to_mat.iter().enumerate() {
                if t.textures.get(i).map(|x| x.name) != Some(e.name) {
                    order_mismatch += 1;
                }
            }
        }
        let ctx = bind::game_load_context(path);
        let ctx_names: Vec<String> = ctx
            .into_iter()
            .filter(|n| by_name.contains_key(n))
            .collect();
        let loaded: Vec<LoadedModel<'_>> = ctx_names
            .iter()
            .map(|n| LoadedModel {
                name: n,
                file: by_name[n],
            })
            .collect();
        let res = bind::resolve_textures(
            LoadedModel {
                name: path,
                file: f,
            },
            &loaded,
        )
        .unwrap();
        let Some(b) = &res.binding else {
            assert!(bind::is_texture_batch(path));
            assert!(m.materials.tex_to_mat.is_empty(), "{path}");
            continue;
        };
        for (e, r) in m.materials.tex_to_mat.iter().zip(&b.entries) {
            let key = match r.origin {
                Origin::OwnTex0 => "own",
                Origin::Batch(_) => "batch",
                Origin::Existing(_) => "existing",
                Origin::NotFound => "none",
                Origin::OwnIndexOutOfRange => "own-out-of-range",
            };
            count(&mut origins, key);
            if r.texture.is_none() {
                let file = path.rsplit('/').next().unwrap_or("");
                let dir = path.split('/').nth(2).unwrap_or("");
                not_found.insert((dir.to_owned(), file.to_owned(), e.name.to_text()));
                let group = if file == "lod0shop.nsbmd" {
                    format!("{dir}/*/lod0shop {}", e.name)
                } else {
                    e.name.to_text()
                };
                count(&mut not_found_by, group);
            }
        }
        for (mi, mb) in b.materials.iter().enumerate() {
            if mb.texture.is_some() {
                bound_mats += 1;
                palette_mismatch += usize::from(mb.palette_of != mb.texture);
                // The decoded texture has the bound size.
                let d = res.decode_material(&loaded, f, mi).unwrap().unwrap();
                assert_eq!(d.missing_palette_texels, 0, "{path} material {mi}");
            }
        }
    }
    println!(
        "origins {origins:?}\nnot found {not_found:?}\nnot found by group {not_found_by:?}\nbound materials {bound_mats}"
    );
    assert_eq!(order_mismatch, 0);
    assert_eq!(palette_mismatch, 0);
    // Spec §13: with each model's screen context (`game_load_context`).
    assert_eq!(
        origins,
        BTreeMap::from([
            ("batch", 4710),
            ("existing", 374),
            ("none", 90),
            ("own", 477)
        ])
    );
    let nf: Vec<(&str, usize)> = not_found_by.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(
        nf,
        [
            ("SpeedRailPattern", 8),
            ("StaRoadRaceD", 2),
            ("desert/*/lod0shop envmap", 16),
            ("desert/*/lod0shop glass", 16),
            ("rally/*/lod0shop envmap", 16),
            ("rally/*/lod0shop glass", 16),
            ("stadium/*/lod0shop CarDetails_s", 16),
        ]
    );
}

/// The decoder's limits (`tmds_core::nsbmd::MAX_*`) against the ROM's maxima: every limit must be far above
/// what the ROM needs (the maxima are quoted in the constants' docs and in the M2 fix report).
#[test]
#[ignore = "needs TMDS_ROM"]
fn limits_are_far_above_the_rom_maxima() {
    use tmds_core::nsbmd::{
        MAX_DECODED_TEXELS, MAX_DECODED_TEXTURES, MAX_DL_COMMANDS, MAX_DRAWS, MAX_MATRIX_OPS,
        MAX_SBC_COMMANDS, MAX_STRUCTURES,
    };
    let p = parsed();
    let (mut sbc, mut structures, mut draws, mut chain, mut dl, mut earlier) = (0, 0, 0, 0, 0, 0);
    let (mut textures, mut texels) = (0, 0);
    let mut tex0_by_dir: BTreeMap<String, usize> = BTreeMap::new();
    for (path, f) in p {
        let m = f.model().unwrap();
        sbc = sbc.max(f.models.iter().map(|m| m.sbc.len()).sum::<usize>());
        let mut dicts = vec![&f.model_dict];
        for m in &f.models {
            dicts.extend([
                &m.node_dict,
                &m.materials.dict,
                &m.materials.tex_to_mat_dict,
                &m.materials.pltt_to_mat_dict,
                &m.shapes.dict,
            ]);
        }
        if let Some(t) = &f.tex0 {
            dicts.extend([&t.tex_dict, &t.pltt_dict]);
            textures = textures.max(t.textures.len());
            texels = texels.max(
                t.textures
                    .iter()
                    .map(|e| e.width() * e.height())
                    .sum::<usize>(),
            );
            let parts: Vec<&str> = path.split('/').collect();
            let key = match parts.get(1).copied() {
                Some("cars") => {
                    let file = parts.last().copied().unwrap_or("");
                    format!("cars/{file}")
                }
                Some(d) => d.to_owned(),
                None => String::new(),
            };
            count(&mut tex0_by_dir, key);
        }
        structures = structures.max(dicts.iter().map(|d| d.len()).sum::<usize>());
        let list = m.draw_list().unwrap();
        draws = draws.max(list.len());
        for d in &list {
            chain = chain.max(d.matrix.len());
            if let TexMtxState::EnvMap(e) = &d.tex_mtx {
                assert!(!matches!(e.base, TexMtxState::EnvMap(_)), "{path}");
                earlier = earlier.max(e.earlier);
            }
        }
        for s in 0..m.shapes.shapes.len() {
            dl = dl.max(m.shape_commands(f, s as u8).unwrap().commands.len());
        }
    }
    let text = format!(
        "max per file: SBC commands {sbc}, dictionary entries {structures}, draws {draws}, matrix chain \
         {chain}, display-list commands {dl}, earlier ENVMAPs {earlier}, textures in a TEX0 {textures}, \
         texels in a TEX0 {texels}\nTEX0 by directory {tex0_by_dir:?}\n"
    );
    write_census("nsbmd_limits.txt", &text);
    println!("{text}");
    assert_eq!(
        (sbc, structures, draws, chain, dl, earlier, textures, texels),
        (39, 84, 17, 2, 12_844, 0, 40, 364_608)
    );
    // At least 10x headroom everywhere (the decode budgets are per model view, so 10x a whole TEX0).
    for (max, limit) in [
        (sbc, MAX_SBC_COMMANDS),
        (structures, MAX_STRUCTURES),
        (draws, MAX_DRAWS),
        (chain, MAX_MATRIX_OPS),
        (dl, MAX_DL_COMMANDS),
        (textures, MAX_DECODED_TEXTURES),
    ] {
        assert!(max * 10 <= limit, "{max} vs {limit}");
    }
    assert!(texels * 10 <= MAX_DECODED_TEXELS);
    // nsbmd.md §16 "Blocks": TEX0 in car lod0 ×48, lod1 ×48, lwheel ×3, sky ×9, texture batches ×3, Misc ×8,
    // EnvMaps ×4, Particles ×3, hud ×1, Network ×1.
    let by: Vec<(&str, usize)> = tex0_by_dir.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(
        by,
        [
            ("cars/lod0.nsbmd", 48),
            ("cars/lod1.nsbmd", 48),
            ("cars/lwheel.nsbmd", 3),
            ("envmaps", 4),
            ("hud", 1),
            ("misc", 8),
            ("network", 1),
            ("particles", 3),
            ("sky", 9),
            ("tracks", 3),
        ]
    );
}
