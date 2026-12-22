//! L2 for M2: NitroSystem g3d as the game ships it (host-built from the decompilation, `tmds_oracle::g3d`) against
//! tmds-core's `nsbmd`, on every model file in the ROM (1747). See docs/oracle.md, "g3d".
//!
//! 1. Dictionaries: every name of every dictionary through g3d's lookups gives the index tmds-core's `Dict::find`
//!    gives, and names, entry data and misses agree.
//! 2. Texture/palette binding: (a) the g3d functions the game's texture manager calls (`NNS_G3dGetResDataByName`
//!    and `NNS_G3dGetResDictIdxByName` on the palette dictionary with the `_pl` name, `NNS_G3dPlttGetRequiredSize`)
//!    against `Tex0::find_palette` / `game_palette_size`; (b) g3d's own `NNS_G3dBindMdlTex`/`NNS_G3dBindMdlPltt`,
//!    offered the TEX0 blocks in the order the game's manager searches them (the model's load context), against
//!    `resolve_textures`, on everything that does not depend on VRAM.
//! 3. Model info, material values (`model.c`'s accessors) and node SRT (the game's own NODEDESC with the joint
//!    functions of its tables) against tmds-core's decoded values.
//! 4. The texture matrix: `NNSi_G3dSendTexSRTMaya` against `nsbmd::texmtx::maya` on every material that uses one,
//!    every flag combination, and stress inputs.
//!
//! Ignored by default; fail (never pass) without `TMDS_ROM` and a build with `TMDS_DECOMP_DIR`.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use tmds_core::nsbmd::bind::{self, FileId, LoadedModel};
use tmds_core::nsbmd::sbc::SbcCommand;
use tmds_core::nsbmd::texmtx::{self, MatResult};
use tmds_core::nsbmd::{Dict, MatFlag, NodeRotation, Nsbmd, ResName};
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;
use tmds_oracle::g3d::{
    self, DictKind, G3dFile, JNT_ROT_ZERO, JNT_SCALE_ONE, JNT_TRANS_ZERO, MatAnmInput, NodeDescCmd,
    g3op,
};
use tmds_oracle::game_code_built;

struct Model {
    path: String,
    core: Nsbmd,
    g3d: G3dFile,
}

/// Every `.nsbmd` in the VFS, parsed by tmds-core and accepted by the g3d gate (both must succeed).
fn models() -> &'static [Model] {
    static M: OnceLock<Vec<Model>> = OnceLock::new();
    M.get_or_init(|| {
        assert!(
            game_code_built(),
            "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
        );
        let rom_data = common::rom_bytes();
        let rom = Rom::open(&rom_data).unwrap_or_else(|e| panic!("ROM: {e}"));
        let vfs = Vfs::from_rom(&rom).unwrap_or_else(|e| panic!("VFS: {e}"));
        let mut out = Vec::new();
        for node in vfs.files() {
            let path = vfs.index().path(node);
            if !path.ends_with(".nsbmd") {
                continue;
            }
            let bytes = vfs.read(node).unwrap_or_else(|e| panic!("{path}: {e}"));
            let core = Nsbmd::parse(&bytes).unwrap_or_else(|e| panic!("{path}: tmds-core: {e}"));
            let g3d = G3dFile::new(&bytes).unwrap_or_else(|e| panic!("{path}: g3d gate: {e}"));
            out.push(Model { path, core, g3d });
        }
        assert_eq!(out.len(), 1747, "model files in the ROM");
        out
    })
}

fn core_dict(m: &Nsbmd, kind: DictKind, model: usize) -> Option<&Dict> {
    let md = m.models.get(model);
    match kind {
        DictKind::Models => Some(&m.model_dict),
        DictKind::Nodes => md.map(|x| &x.node_dict),
        DictKind::Materials => md.map(|x| &x.materials.dict),
        DictKind::Shapes => md.map(|x| &x.shapes.dict),
        DictKind::TexToMat => md.map(|x| &x.materials.tex_to_mat_dict),
        DictKind::PlttToMat => md.map(|x| &x.materials.pltt_to_mat_dict),
        DictKind::Textures => m.tex0.as_ref().map(|t| &t.tex_dict),
        DictKind::Palettes => m.tex0.as_ref().map(|t| &t.pltt_dict),
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// Names that must not be found (or are found only if the dictionary happens to hold them): each entry's name
/// with its first byte's case flipped, its last character dropped, one character appended, and a byte past the
/// first NUL set (NUL padding is part of the compared words); plus all-zero and a name of 16 characters.
fn miss_variants(name: &[u8; 16]) -> Vec<[u8; 16]> {
    let len = name.iter().position(|&b| b == 0).unwrap_or(16);
    let mut v = Vec::new();
    if len > 0 {
        let mut a = *name;
        a[0] ^= 0x20;
        v.push(a);
        let mut b = *name;
        b[len - 1] = 0;
        v.push(b);
    }
    if len < 16 {
        let mut c = *name;
        c[len] = b'x';
        v.push(c);
    }
    if len < 15 {
        let mut d = *name;
        d[15] = b'z';
        v.push(d);
    }
    v.push([0; 16]);
    v.push(*b"tmds_not_a_name!");
    v
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn g3d_dictionary_lookups_match_core() {
    let mut dicts: BTreeMap<DictKind, usize> = BTreeMap::new();
    let mut names: BTreeMap<DictKind, usize> = BTreeMap::new();
    let mut tree_dicts: BTreeMap<DictKind, usize> = BTreeMap::new();
    let (mut queries, mut hits, mut misses) = (0usize, 0usize, 0usize);
    let mut failures = Vec::new();
    for m in models() {
        for model in 0..m.core.models.len() {
            for kind in DictKind::ALL {
                if !kind.per_model() && model > 0 {
                    continue;
                }
                let cd = core_dict(&m.core, kind, model);
                let gl = m.g3d.dict_len(kind, model).unwrap();
                assert_eq!(
                    gl,
                    cd.map(Dict::len),
                    "{}: {kind:?} of model {model}: entry count",
                    m.path
                );
                let Some(cd) = cd else { continue };
                *dicts.entry(kind).or_default() += 1;
                *names.entry(kind).or_default() += cd.len();
                if cd.len() >= 16 {
                    *tree_dicts.entry(kind).or_default() += 1;
                }
                for (i, name) in cd.names.iter().enumerate() {
                    let (gname, gword) = m.g3d.dict_entry(kind, model, i).unwrap();
                    assert_eq!(gname, name.0, "{}: {kind:?} entry {i}: name", m.path);
                    assert_eq!(
                        gword,
                        u32_at(m.core.bytes(), cd.entry_data_offset(i)),
                        "{}: {kind:?} entry {i}: data word at tmds-core's entry offset",
                        m.path
                    );
                    let mut check = |query: &[u8; 16], expect_hit: bool| {
                        let core = cd.find(&ResName(*query));
                        let g = m.g3d.find(kind, model, query).unwrap();
                        queries += 1;
                        if core.is_some() {
                            hits += 1;
                        } else {
                            misses += 1;
                        }
                        let agree = g.typed == core
                            && g.dict_idx == core
                            && g.data_idx == core
                            && g.data_word
                                == core
                                    .map_or(0, |c| u32_at(m.core.bytes(), cd.entry_data_offset(c)));
                        if !agree || (expect_hit && core.is_none()) {
                            failures.push(format!(
                                "{} {kind:?} model {model} query {:?}: core {core:?}, g3d {g:?}",
                                m.path,
                                ResName(*query)
                            ));
                        }
                    };
                    check(&name.0, true);
                    for q in miss_variants(&name.0) {
                        check(&q, false);
                    }
                }
            }
        }
    }
    println!(
        "dictionaries {dicts:?}\nnames {names:?}\ndictionaries walked as trees (>= 16 entries) {tree_dicts:?}\n\
         queries {queries}: {hits} found, {misses} not found"
    );
    assert!(
        failures.is_empty(),
        "{} disagreements, first: {:#?}",
        failures.len(),
        &failures[..failures.len().min(10)]
    );
    assert!(queries > 0 && !tree_dicts.is_empty());
}

/// The game's palette name for a texture (`TextureManager::createTexture`, texture_manager.cpp:144-159): "_pl"
/// written from the first NUL on, as far as it fits. A transcription (that code is the game's, not g3d's, and runs
/// inside createTexture with VRAM allocation; it is not host-built): the same rule as tmds-core's, kept separate
/// so a change on either side shows.
fn game_palette_name(name: &[u8; 16]) -> [u8; 16] {
    let mut out = *name;
    let mut n = out.iter().position(|&b| b == 0).unwrap_or(16);
    for &c in b"_pl" {
        if n < 16 {
            out[n] = c;
            n += 1;
        }
    }
    out
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn g3d_palette_lookups_as_the_texture_manager_drives_them_match_core() {
    let (mut files, mut textures, mut found, mut not_found) = (0usize, 0usize, 0usize, 0usize);
    let mut sizes: BTreeMap<usize, usize> = BTreeMap::new();
    for m in models() {
        let required = m.g3d.pltt_required_size().unwrap();
        let Some(tex0) = &m.core.tex0 else {
            assert_eq!(required, None, "{}", m.path);
            continue;
        };
        files += 1;
        // NNS_G3dPlttGetRequiredSize = plttInfo.sizePltt << 3.
        assert_eq!(
            required,
            Some(u32::from(tex0.pltt_size) * 8),
            "{}: palette size",
            m.path
        );
        for t in &tex0.textures {
            textures += 1;
            let pname = game_palette_name(&t.name.0);
            assert_eq!(
                pname,
                t.name.game_palette_name().0,
                "{}: palette name",
                m.path
            );
            // createTexture: NNS_G3dGetResDataByName(palette dictionary, name) -> offset, flag.
            let g = m.g3d.find(DictKind::Palettes, 0, &pname).unwrap();
            let core = tex0.find_palette(&ResName(pname));
            assert_eq!(g.data_idx, core, "{}: palette of {}", m.path, t.name);
            assert_eq!(g.typed, core, "{}: NNS_G3dGetPlttIdxByName", m.path);
            // getPaletteSize: NNS_G3dGetResDictIdxByName on the same dictionary.
            assert_eq!(g.dict_idx, core, "{}: NNS_G3dGetResDictIdxByName", m.path);
            let Some(pi) = core else {
                not_found += 1;
                continue;
            };
            found += 1;
            let p = &tex0.palettes[pi];
            assert_eq!(
                (g.data_word & 0xFFFF, g.data_word >> 16),
                (u32::from(p.offset), u32::from(p.flag)),
                "{}: palette entry of {}",
                m.path,
                t.name
            );
            // getPaletteSize (texture_manager.cpp:297-334) from g3d's answers: the per-format sizes, else up to
            // the next palette's offset or the end of the palette data (u16 arithmetic).
            let fmt = (t.image_param >> 26) & 7;
            let size_u16 = (required.unwrap() & 0xFFFF) as u16;
            let game_size = match fmt {
                4 => 0x200,
                1 => 0x40,
                3 => 0x20,
                6 => 0x10,
                2 => 8,
                _ => {
                    let idx = g.dict_idx.unwrap() + 1;
                    let n = m.g3d.dict_len(DictKind::Palettes, 0).unwrap().unwrap();
                    let offset = (g.data_word & 0xFFFF) as u16;
                    if idx < n {
                        let next = (m.g3d.dict_entry(DictKind::Palettes, 0, idx).unwrap().1
                            & 0xFFFF) as u16;
                        if next > offset {
                            usize::from(next.wrapping_sub(offset).wrapping_mul(8))
                        } else {
                            usize::from(size_u16.wrapping_sub(offset.wrapping_mul(8)))
                        }
                    } else {
                        usize::from(size_u16.wrapping_sub(offset.wrapping_mul(8)))
                    }
                }
            };
            assert_eq!(
                game_size,
                tex0.game_palette_size(pi, t.format()),
                "{}: palette size of {} (format {fmt})",
                m.path,
                t.name
            );
            *sizes.entry(game_size).or_default() += 1;
        }
    }
    println!(
        "files with TEX0 {files}, textures {textures}: palette found {found}, not found {not_found}; \
         palette upload sizes {sizes:?}"
    );
    assert!(files > 0 && found > 0);
}

/// Where a texture or palette came from, in g3d's run: the file offered at that step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Src {
    Loaded(usize),
    Own,
}

type Binds = (G3dFile, Vec<Option<Src>>, Vec<Option<Src>>);

/// Binds a fresh copy of `m`'s model 0 with each offered TEX0 in turn (`NNS_G3dBindMdlTex` +
/// `NNS_G3dBindMdlPltt`; each binds only entries not bound yet) and notes, from the entries' bound flags, which
/// offer bound each texture->material and palette->material entry.
fn run_binds(m: &Model, offers: &[(Src, &G3dFile)]) -> Binds {
    let model = m.core.model().unwrap();
    let mut g = m.g3d.clone();
    let mut tex_src: Vec<Option<Src>> = vec![None; model.materials.tex_to_mat.len()];
    let mut pltt_src: Vec<Option<Src>> = vec![None; model.materials.pltt_to_mat.len()];
    for (src, tf) in offers {
        g.bind(0, tf).unwrap().expect("offered files have a TEX0");
        for (kind, srcs) in [
            (DictKind::TexToMat, &mut tex_src),
            (DictKind::PlttToMat, &mut pltt_src),
        ] {
            for (i, s) in srcs.iter_mut().enumerate() {
                // NNSG3dResDictTexToMatIdxData / ...PlttToMatIdxData: offset u16, numIdx u8, flag u8.
                let flag = g.dict_entry(kind, 0, i).unwrap().1 >> 24;
                if s.is_none() && flag & 1 != 0 {
                    *s = Some(*src);
                }
            }
        }
    }
    (g, tex_src, pltt_src)
}

fn pick<'a>(s: Src, own: &'a Model, loaded: &[&'a Model]) -> &'a Model {
    match s {
        Src::Own => own,
        Src::Loaded(k) => loaded[k],
    }
}

#[derive(Debug, Default)]
struct BindCounts {
    models: usize,
    tex_entries: usize,
    tex_agree: usize,
    tex_both_unbound: usize,
    pltt_materials: usize,
    pltt_agree: usize,
    pltt_both_unbound: usize,
    materials_bound: usize,
    param_agree: usize,
    pltt_base_checked: usize,
    /// Entries whose source changes when g3d is offered the files in the reverse order (own TEX0 first). 0 means
    /// the ROM's load contexts cannot tell the search order apart (no name is in two offered TEX0 blocks).
    order_sensitive_entries: usize,
    /// Negative control: entries whose result changes when the load context is dropped (only the model's own
    /// TEX0 offered): the comparison can tell a missing context apart.
    context_sensitive_entries: usize,
    divergences: BTreeMap<String, usize>,
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn g3d_binding_in_the_games_load_order_matches_core() {
    let all = models();
    let by_name: HashMap<String, &Model> = all
        .iter()
        .map(|m| {
            let n = m
                .path
                .trim_start_matches("graphics/")
                .trim_end_matches(".nsbmd")
                .to_owned();
            (n, m)
        })
        .collect();
    let mut c = BindCounts::default();
    let mut examples: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut diverge = |c: &mut BindCounts, class: &str, detail: String| {
        *c.divergences.entry(class.to_owned()).or_default() += 1;
        let e = examples.entry(class.to_owned()).or_default();
        if e.len() < 3 {
            e.push(detail);
        }
    };
    for m in all {
        if bind::is_texture_batch(&m.path) {
            continue; // the game never binds a batch's materials (Model::bindTextures returns at once)
        }
        let ctx: Vec<String> = bind::game_load_context(&m.path)
            .into_iter()
            .filter(|n| by_name.contains_key(n))
            .collect();
        let loaded: Vec<&Model> = ctx.iter().map(|n| by_name[n]).collect();
        let core_loaded: Vec<LoadedModel<'_>> = ctx
            .iter()
            .zip(&loaded)
            .map(|(n, l)| LoadedModel {
                name: n,
                file: &l.core,
            })
            .collect();
        let res = bind::resolve_textures(
            LoadedModel {
                name: &m.path,
                file: &m.core,
            },
            &core_loaded,
        )
        .unwrap();
        let binding = res.binding.as_ref().expect("non-batch models are bound");
        let model = m.core.model().unwrap();
        c.models += 1;

        // g3d: the TEX0 blocks in the order the game's manager would search them: the context's files in load
        // order (their textures are in the manager's table, or registered batches), then the model's own.
        let mut offers: Vec<(Src, &G3dFile)> = loaded
            .iter()
            .enumerate()
            .filter(|(_, l)| l.g3d.has_tex0())
            .map(|(k, l)| (Src::Loaded(k), &l.g3d))
            .collect();
        if m.g3d.has_tex0() {
            offers.push((Src::Own, &m.g3d));
        }
        let (g, tex_src, pltt_src) = run_binds(m, &offers);
        let mut reversed = offers.clone();
        reversed.reverse();
        let (_, tex_src_rev, _) = run_binds(m, &reversed);
        c.order_sensitive_entries += tex_src
            .iter()
            .zip(&tex_src_rev)
            .filter(|(a, b)| a != b)
            .count();
        let own_only: Vec<(Src, &G3dFile)> = offers
            .iter()
            .copied()
            .filter(|(s, _)| *s == Src::Own)
            .collect();
        let (_, tex_src_own, _) = run_binds(m, &own_only);
        c.context_sensitive_entries += tex_src
            .iter()
            .zip(&tex_src_own)
            .filter(|(a, b)| a != b)
            .count();
        let file_of = |s: Src| &pick(s, m, &loaded).g3d;
        let core_file_of = |s: Src| &pick(s, m, &loaded).core;
        let src_of = |f: FileId| match f {
            FileId::Model => Src::Own,
            FileId::Loaded(k) => Src::Loaded(k),
        };

        // Texture -> material entries: which file and texture index each got.
        for (i, e) in model.materials.tex_to_mat.iter().enumerate() {
            c.tex_entries += 1;
            let gs = tex_src[i].map(|s| {
                let t = file_of(s).find(DictKind::Textures, 0, &e.name.0).unwrap();
                (s, t.typed.expect("bound by name, so found"))
            });
            let cs = binding.entries[i]
                .texture
                .and_then(|k| res.manager.textures.get(k))
                .map(|t| (src_of(t.file), t.texture));
            match (gs, cs) {
                (a, b) if a == b => {
                    if a.is_none() {
                        c.tex_both_unbound += 1;
                    }
                    c.tex_agree += 1;
                }
                (Some(_), None) => diverge(
                    &mut c,
                    "texture bound by g3d, not by the game",
                    format!("{} {}: g3d {gs:?}", m.path, e.name),
                ),
                (None, Some(_)) => diverge(
                    &mut c,
                    "texture bound by the game, not by g3d",
                    format!("{} {}: core {cs:?}", m.path, e.name),
                ),
                _ => diverge(
                    &mut c,
                    "texture from different files",
                    format!("{} {}: g3d {gs:?}, core {cs:?}", m.path, e.name),
                ),
            }
        }

        // Palette -> material entries, per material: which file and palette index.
        let mut g_pltt: Vec<Option<(Src, usize)>> = vec![None; model.materials.materials.len()];
        for (j, e) in model.materials.pltt_to_mat.iter().enumerate() {
            if let Some(s) = pltt_src[j] {
                let p = file_of(s).find(DictKind::Palettes, 0, &e.name.0).unwrap();
                let pi = p.typed.expect("bound by name, so found");
                for &mi in &e.materials {
                    g_pltt[usize::from(mi)] = Some((s, pi));
                }
            }
        }
        let in_pltt_list: Vec<bool> = (0..model.materials.materials.len())
            .map(|mi| {
                model
                    .materials
                    .pltt_to_mat
                    .iter()
                    .any(|e| e.materials.contains(&(mi as u8)))
            })
            .collect();
        for (mi, mb) in binding.materials.iter().enumerate() {
            if !in_pltt_list[mi] {
                continue;
            }
            c.pltt_materials += 1;
            let cs = mb
                .palette_of
                .and_then(|k| res.manager.textures.get(k))
                .and_then(|t| t.palette.map(|p| (src_of(t.file), p)));
            let gs = g_pltt[mi];
            if gs == cs {
                c.pltt_agree += 1;
                if gs.is_none() {
                    c.pltt_both_unbound += 1;
                }
            } else {
                diverge(
                    &mut c,
                    match (gs, cs) {
                        (Some(_), None) => "palette bound by g3d, not by the game",
                        (None, Some(_)) => "palette bound by the game, not by g3d",
                        _ => "palette from different files",
                    },
                    format!("{} material {mi}: g3d {gs:?}, core {cs:?}", m.path),
                );
            }
        }

        // Material values after binding: texImageParam bits 16-31 (bits 0-15 are the VRAM address), magW, magH.
        // And g3d's texPlttBase: with the ROM's VRAM keys (0) it is the palette's own offset (>> 1 unless the
        // 4-colour flag is set), which identifies the palette g3d bound; the game writes the VRAM key there
        // instead, so this is checked against the palette, not against tmds-core's value.
        for (mi, mb) in binding.materials.iter().enumerate() {
            let gm = g.material(0, mi).unwrap();
            let bound_by_both = mb.texture.is_some()
                && model
                    .materials
                    .tex_to_mat
                    .iter()
                    .enumerate()
                    .any(|(i, e)| e.materials.contains(&(mi as u8)) && tex_src[i].is_some());
            if bound_by_both {
                c.materials_bound += 1;
                if (gm.tex_image_param & 0xFFFF_0000, gm.mag_w, gm.mag_h)
                    == (mb.tex_image_param & 0xFFFF_0000, mb.mag_w, mb.mag_h)
                {
                    c.param_agree += 1;
                } else {
                    diverge(
                        &mut c,
                        "texImageParam/magW/magH differ",
                        format!(
                            "{} material {mi}: g3d {:#010x} {:#x} {:#x}, core {:#010x} {:#x} {:#x}",
                            m.path,
                            gm.tex_image_param,
                            gm.mag_w,
                            gm.mag_h,
                            mb.tex_image_param,
                            mb.mag_w,
                            mb.mag_h
                        ),
                    );
                }
            }
            if let Some((s, pi)) = g_pltt[mi] {
                let tex0 = core_file_of(s).tex0.as_ref().unwrap();
                let p = &tex0.palettes[pi];
                let expect = if p.flag & 1 != 0 {
                    p.offset
                } else {
                    p.offset >> 1
                };
                c.pltt_base_checked += 1;
                assert_eq!(
                    gm.tex_pltt_base, expect,
                    "{} material {mi}: g3d texPlttBase with VRAM key 0",
                    m.path
                );
            }
        }
    }
    println!("{c:#?}");
    for (class, e) in &examples {
        println!("{class}: {e:#?}");
    }
    assert!(c.models > 0 && c.tex_entries > 0 && c.materials_bound > 0);
    assert!(
        c.context_sensitive_entries > 0,
        "negative control: dropping the load context changed nothing, so the comparison could not detect it"
    );
    assert!(
        c.divergences.is_empty(),
        "g3d's binding and tmds-core's differ: {:?} (examples above)",
        c.divergences
    );
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn g3d_model_info_and_material_accessors_match_core() {
    let (mut infos, mut mats) = (0usize, 0usize);
    let mut values: BTreeMap<&str, BTreeMap<u32, usize>> = BTreeMap::new();
    for m in models() {
        for (mi, model) in m.core.models.iter().enumerate() {
            let g = m.g3d.model_info(mi).unwrap();
            let i = &model.info;
            assert_eq!(
                (
                    g.sbc_type,
                    g.scaling_rule,
                    g.tex_mtx_mode,
                    g.num_node,
                    g.num_mat,
                    g.num_shp,
                    g.first_unused_mtx_stack_id
                ),
                (
                    i.sbc_type,
                    i.scaling_rule,
                    i.tex_mtx_mode,
                    i.num_node,
                    i.num_mat,
                    i.num_shp,
                    i.first_unused_mtx_stack_id
                ),
                "{}: model info bytes",
                m.path
            );
            assert_eq!(
                (
                    g.pos_scale,
                    g.inv_pos_scale,
                    g.box_pos_scale,
                    g.box_inv_pos_scale
                ),
                (
                    i.pos_scale,
                    i.inv_pos_scale,
                    i.box_pos_scale,
                    i.box_inv_pos_scale
                ),
                "{}: scales",
                m.path
            );
            assert_eq!(
                (g.num_vertex, g.num_polygon, g.num_triangle, g.num_quad),
                (i.num_vertex, i.num_polygon, i.num_triangle, i.num_quad),
                "{}: counts",
                m.path
            );
            let b = [i.box_xyz, i.box_whd].concat();
            assert_eq!(g.box_.to_vec(), b, "{}: box", m.path);
            assert_eq!(
                (g.size, g.ofs_sbc, g.ofs_mat, g.ofs_shp, g.ofs_evp_mtx),
                (
                    model.size,
                    model.ofs_sbc,
                    model.ofs_mat,
                    model.ofs_shp,
                    model.ofs_evp_mtx
                ),
                "{}: model header",
                m.path
            );
            *values
                .entry("scaling rule")
                .or_default()
                .entry(u32::from(g.scaling_rule))
                .or_default() += 1;
            *values
                .entry("texture matrix mode")
                .or_default()
                .entry(u32::from(g.tex_mtx_mode))
                .or_default() += 1;
            infos += 1;

            for (k, mat) in model.materials.materials.iter().enumerate() {
                let g = m.g3d.material(mi, k).unwrap();
                mats += 1;
                // Raw NNSG3dResMatData through g3d's struct.
                assert_eq!(
                    (
                        g.item_tag,
                        g.size,
                        g.diff_amb,
                        g.spec_emi,
                        g.poly_attr,
                        g.poly_attr_mask
                    ),
                    (
                        mat.item_tag,
                        mat.size,
                        mat.dif_amb,
                        mat.spe_emi,
                        mat.poly_attr,
                        mat.poly_attr_mask
                    ),
                    "{} material {k}: colour/attribute words",
                    m.path
                );
                assert_eq!(
                    (
                        g.tex_image_param,
                        g.tex_image_param_mask,
                        g.tex_pltt_base,
                        g.flag,
                        g.orig_width,
                        g.orig_height,
                        g.mag_w,
                        g.mag_h
                    ),
                    (
                        mat.tex_image_param,
                        mat.tex_image_param_mask,
                        mat.tex_pltt_base,
                        mat.flag,
                        mat.orig_width,
                        mat.orig_height,
                        mat.mag_w,
                        mat.mag_h
                    ),
                    "{} material {k}: texture fields",
                    m.path
                );
                // model.c's accessors (SDK register masks) against the bit layout of the spec (nds-3d.md §5:
                // DIF_AMB / SPE_EMI; §6: POLYGON_ATTR) applied to tmds-core's words.
                let (da, se, pa) = (mat.dif_amb, mat.spe_emi, mat.poly_attr);
                let spec = (
                    (da & 0x7FFF) as u16,
                    ((da >> 16) & 0x7FFF) as u16,
                    (se & 0x7FFF) as u16,
                    ((se >> 16) & 0x7FFF) as u16,
                    pa & 0xF,
                    (pa >> 4) & 3,
                    (pa >> 6) & 3,
                    (pa >> 24) & 0x3F,
                    (pa >> 16) & 0x1F,
                );
                let flags = (
                    pa & (1 << 15) != 0,
                    pa & (1 << 14) != 0,
                    pa & (1 << 13) != 0,
                    pa & (1 << 12) != 0,
                    pa & (1 << 11) != 0,
                );
                assert_eq!(
                    (
                        g.diff,
                        g.amb,
                        g.spec,
                        g.emi,
                        g.light,
                        g.polygon_mode,
                        g.cull_mode,
                        g.polygon_id,
                        g.alpha
                    ),
                    spec,
                    "{} material {k}: model.c accessors",
                    m.path
                );
                assert_eq!(
                    (
                        g.fog,
                        g.depth_test_cond,
                        g.one_dot,
                        g.far_clip,
                        g.xl_depth_update
                    ),
                    flags,
                    "{} material {k}: model.c flag accessors",
                    m.path
                );
                for (what, v) in [
                    ("light mask", g.light),
                    ("polygon mode", g.polygon_mode),
                    ("cull mode", g.cull_mode),
                    ("alpha", g.alpha),
                    ("polygon id", g.polygon_id),
                ] {
                    *values.entry(what).or_default().entry(v).or_default() += 1;
                }
            }
        }
    }
    println!("models {infos}, materials {mats}\nvalue census {values:#?}");
    assert!(mats > 0);
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn g3d_nodedesc_matches_core_node_srt() {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut count = |k: String| *counts.entry(k).or_default() += 1;
    for m in models() {
        for (mi, model) in m.core.models.iter().enumerate() {
            // The SBC's own NODEDESC commands, in order, in one draw state; then one synthetic command per node
            // (no stack operands, no Maya flags) in a fresh state.
            let sbc: Vec<(usize, u8, usize)> = model
                .sbc
                .iter()
                .filter_map(|i| match i.cmd {
                    SbcCommand::NodeDesc { node, .. } => Some((i.offset, node, i.len)),
                    _ => None,
                })
                .collect();
            let cmds: Vec<NodeDescCmd> = sbc
                .iter()
                .map(|&(o, _, _)| NodeDescCmd::InFile(o))
                .collect();
            let from_sbc = m.g3d.node_descs(mi, &cmds).unwrap().unwrap_or_else(|| {
                panic!(
                    "{}: scaling rule {} has no joint function in the game",
                    m.path, model.info.scaling_rule
                )
            });
            let synth: Vec<NodeDescCmd> = (0..model.nodes.len())
                .map(|k| NodeDescCmd::Synthetic([0x06, k as u8, 0, 0, 0, 0]))
                .collect();
            let each = m.g3d.node_descs(mi, &synth).unwrap().unwrap();
            let runs = sbc
                .iter()
                .zip(&from_sbc)
                .map(|(&(_, node, len), r)| (usize::from(node), Some(len), r))
                .chain(each.iter().enumerate().map(|(k, r)| (k, None, r)));
            for (k, sbc_len, r) in runs {
                let node = &model.nodes[k];
                let what = format!("{} model {mi} node {k}", m.path);
                if let Some(len) = sbc_len {
                    assert_eq!(r.cmd_len as usize, len, "{what}: NODEDESC length");
                }
                let (kind, sent) = check_joint(node, r, &what);
                count(format!("result flag {:#04x}, rotation {kind}", r.flag));
                count(format!("rule {} sends [{sent}]", model.info.scaling_rule));
            }
        }
    }
    println!("{counts:#?}");
    assert!(!counts.is_empty());
}

/// Compares one NODEDESC result with tmds-core's node: the result flags and values, and the matrix commands the
/// game's joint function sent. Returns the rotation kind and the command list, for the census.
fn check_joint(
    node: &tmds_core::nsbmd::Node,
    r: &g3d::JointResult,
    what: &str,
) -> (&'static str, String) {
    assert_eq!(
        r.flag & JNT_TRANS_ZERO != 0,
        node.trans.is_none(),
        "{what}: TRANS_ZERO"
    );
    assert_eq!(
        r.flag & JNT_ROT_ZERO != 0,
        node.rot == NodeRotation::Identity,
        "{what}: ROT_ZERO"
    );
    assert_eq!(
        r.flag & JNT_SCALE_ONE != 0,
        node.scale.is_none(),
        "{what}: SCALE_ONE"
    );
    if let Some(t) = node.trans {
        assert_eq!(r.trans, t, "{what}: translation");
    }
    if node.rot != NodeRotation::Identity {
        assert_eq!(r.rot, node.rot.matrix(), "{what}: rotation");
    }
    if let Some((s, _inv)) = node.scale {
        assert_eq!(r.scale, s, "{what}: scale");
    }
    let kind = match node.rot {
        NodeRotation::Identity => "identity",
        NodeRotation::Full(_) => "full",
        NodeRotation::Pivot { .. } => "pivot",
    };
    // What the game's joint function sent to the geometry engine, against tmds-core's values.
    let mut sent = Vec::new();
    for c in &r.commands {
        let p: Vec<i32> = c.params.iter().map(|&v| v as i32).collect();
        match c.op {
            g3op::MTX_MULT_4X3 => {
                assert_eq!(p[..9], node.rot.matrix(), "{what}: MULT_4x3 rotation");
                assert_eq!(
                    Some(&p[9..12]),
                    node.trans.as_ref().map(|t| &t[..]),
                    "{what}: MULT_4x3 translation"
                );
                sent.push("MULT_4x3(R,T)");
            }
            g3op::MTX_MULT_3X3 => {
                assert_eq!(p[..], node.rot.matrix(), "{what}: MULT_3x3");
                sent.push("MULT_3x3(R)");
            }
            g3op::MTX_TRANS => {
                assert_eq!(
                    Some(&p[..]),
                    node.trans.as_ref().map(|t| &t[..]),
                    "{what}: TRANS"
                );
                sent.push("TRANS(T)");
            }
            g3op::MTX_SCALE => {
                assert_eq!(
                    Some(&p[..]),
                    node.scale.as_ref().map(|s| &s.0[..]),
                    "{what}: SCALE"
                );
                sent.push("SCALE(S)");
            }
            g3op::MTX_STORE => sent.push("STORE"),
            g3op::MTX_RESTORE => sent.push("RESTORE"),
            other => panic!("{what}: unexpected command {other:#x}"),
        }
    }
    (kind, sent.join(", "))
}

/// The ROM's nodes are almost all identity (two pivot rotations, no full rotation). This reuses the one ROM node
/// that has translation, a pivot rotation and a scale (44 bytes of node data) and rewrites it in memory, keeping its
/// size: every pivot index / sign combination, and the full-rotation layout (no translation, 8 rotation fx16 +
/// `_00`, scale), with spread values. Each variant must parse in tmds-core and pass the g3d gate; then the game's
/// NODEDESC result must match tmds-core's decoded node. Nothing is written anywhere.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn g3d_nodedesc_matches_core_on_rewritten_rotations() {
    const TRANS_ZERO: u16 = 0x0001;
    const SCALE_ONE: u16 = 0x0004;
    const PIVOT_EXIST: u16 = 0x0008;
    let (m, node) = models()
        .iter()
        .find_map(|m| {
            let n = m.core.model().ok()?.nodes.first()?;
            (n.flag & (TRANS_ZERO | 0x0002 | SCALE_ONE) == 0 && n.flag & PIVOT_EXIST != 0)
                .then_some((m, n))
        })
        .expect("a ROM node with translation, pivot rotation and scale");
    assert_eq!(node.size, 44, "{}: node data size", m.path);
    let at = node.offset;
    let bytes = m.core.bytes().to_vec();
    let mut variants = 0usize;
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut run = |data: Vec<u8>, what: String| {
        let core = Nsbmd::parse(&data).unwrap_or_else(|e| panic!("{what}: tmds-core: {e}"));
        let g = G3dFile::new(&data).unwrap_or_else(|e| panic!("{what}: gate: {e}"));
        let n = &core.model().unwrap().nodes[0];
        let r = g
            .node_descs(0, &[NodeDescCmd::Synthetic([0x06, 0, 0, 0, 0, 0])])
            .unwrap()
            .unwrap();
        let (kind, sent) = check_joint(n, &r[0], &what);
        *kinds.entry(format!("{kind}: [{sent}]")).or_default() += 1;
        variants += 1;
    };
    let ab: [(i16, i16); 4] = [
        (0x0B50, -0x0B50),
        (-0x1000, 0x7FFF),
        (0x1234, i16::MIN),
        (0, 1),
    ];
    for pivot in 0..9u16 {
        for signs in 0..8u16 {
            for &(a, b) in &ab {
                let mut d = bytes.clone();
                let flag = (node.flag & !0x07F0) | (pivot << 4) | (signs << 8);
                d[at..at + 2].copy_from_slice(&flag.to_le_bytes());
                // Translation (12 bytes) then A, B.
                d[at + 16..at + 18].copy_from_slice(&a.to_le_bytes());
                d[at + 18..at + 20].copy_from_slice(&b.to_le_bytes());
                run(d, format!("pivot {pivot} signs {signs:03b} A {a} B {b}"));
            }
        }
    }
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for i in 0..256 {
        let mut d = bytes.clone();
        // TRANS_ZERO, full rotation, scale present: 4 + 16 + 24 = 44 bytes.
        let flag = TRANS_ZERO;
        d[at..at + 2].copy_from_slice(&flag.to_le_bytes());
        for k in 0..9 {
            // _00 in the header, then 8 fx16.
            let p = if k == 0 { at + 2 } else { at + 4 + 2 * (k - 1) };
            d[p..p + 2].copy_from_slice(&(next() as i16).to_le_bytes());
        }
        for k in 0..6 {
            let p = at + 20 + 4 * k;
            d[p..p + 4].copy_from_slice(&((next() as i32) >> (i % 20)).to_le_bytes());
        }
        run(d, format!("full rotation {i}"));
    }
    println!("rewritten node variants {variants}: {kinds:#?}");
    assert_eq!(variants, 9 * 8 * 4 + 256);
}

/// The `MatResult` MAT builds for a material on a fresh result (`sbc_tm.c:521-614`; `Model::draw_list`'s rule): SET,
/// the identity flags for the parts the material leaves out, and its own size and magnification.
fn mat_result(mat: &tmds_core::nsbmd::Material) -> MatResult {
    let mut r = MatResult::default();
    match mat.tex_scale {
        Some([s, t]) if mat.flag & MatFlag::TEXMTX_SCALEONE == 0 => {
            r.scale_s = s;
            r.scale_t = t;
        }
        _ => r.flag |= texmtx::RESULT_SCALEONE,
    }
    match mat.tex_rot {
        Some([s, c]) if mat.flag & MatFlag::TEXMTX_ROTZERO == 0 => {
            r.sin_r = s;
            r.cos_r = c;
        }
        _ => r.flag |= texmtx::RESULT_ROTZERO,
    }
    match mat.tex_trans {
        Some([s, t]) if mat.flag & MatFlag::TEXMTX_TRANSZERO == 0 => {
            r.trans_s = s;
            r.trans_t = t;
        }
        _ => r.flag |= texmtx::RESULT_TRANSZERO,
    }
    r.flag |= texmtx::RESULT_SET;
    r.orig_width = mat.orig_width;
    r.orig_height = mat.orig_height;
    r.mag_w = mat.mag_w;
    r.mag_h = mat.mag_h;
    r
}

fn input_of(r: &MatResult) -> MatAnmInput {
    MatAnmInput {
        flag: r.flag,
        scale_s: r.scale_s,
        scale_t: r.scale_t,
        sin_r: r.sin_r,
        cos_r: r.cos_r,
        trans_s: r.trans_s,
        trans_t: r.trans_t,
        orig_width: r.orig_width,
        orig_height: r.orig_height,
        mag_w: r.mag_w,
        mag_h: r.mag_h,
    }
}

fn compare_texmtx(r: &MatResult, what: &str) -> [i32; 16] {
    let g = g3d::send_tex_srt_maya(&input_of(r)).unwrap_or_else(|e| panic!("{what}: {e}"));
    let set = r.flag & texmtx::RESULT_SET != 0;
    // MTX_MODE(texture), LOAD_4x4 (SET) or MULT_4x4, MTX_MODE(position/vector).
    let expect_op = g3op::MTX_MODE
        | (if set {
            g3op::MTX_LOAD_4X4
        } else {
            g3op::MTX_MULT_4X4
        }) << 8
        | g3op::MTX_MODE << 16;
    assert_eq!(g.packed_op, expect_op, "{what}: command");
    assert_eq!(
        (g.mode_before, g.mode_after),
        (3, 2),
        "{what}: matrix modes"
    );
    assert_eq!(
        g.matrix,
        texmtx::maya(r),
        "{what}: texture matrix for {r:?}"
    );
    g.matrix
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn g3d_texture_matrix_matches_core() {
    let (mut rom_materials, mut variants) = (0usize, 0usize);
    let mut cases: BTreeMap<u32, usize> = BTreeMap::new();
    for m in models() {
        for model in &m.core.models {
            for (k, mat) in model.materials.materials.iter().enumerate() {
                let base = mat_result(mat);
                // Every flag combination on this material's values (the 8 texmtxCalc_ cases), as the persisting
                // result flags of later materials can produce (nsbmd.md §7).
                for case in 0..8u32 {
                    let mut r = base;
                    r.flag = texmtx::RESULT_SET | case;
                    compare_texmtx(&r, &format!("{} material {k} case {case}", m.path));
                    variants += 1;
                }
                if mat.flag & MatFlag::TEXMTX_USE != 0 {
                    compare_texmtx(&base, &format!("{} material {k}", m.path));
                    rom_materials += 1;
                    *cases.entry(base.flag & 7).or_default() += 1;
                }
            }
        }
    }
    // Stress: edge values and a deterministic pseudo-random spread, all 8 cases, SET and MULT, magnification on
    // and off (wrapping products, negative values, zero sizes going to the divider).
    let edges: [i32; 9] = [
        0,
        1,
        -1,
        0x1000,
        -0x1000,
        0x7FFF_FFFF,
        i32::MIN,
        0x12345,
        -0x7654,
    ];
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut stress = 0usize;
    let (mut wrong_case_differs, mut no_mag_differs) = (0usize, 0usize);
    for i in 0..20_000usize {
        let pick = |v: u64| -> i32 {
            if v.is_multiple_of(4) {
                edges[(v / 4 % edges.len() as u64) as usize]
            } else {
                (v >> 8) as i32 >> (v % 17)
            }
        };
        let r = MatResult {
            flag: (if i % 2 == 0 {
                texmtx::RESULT_SET
            } else {
                texmtx::RESULT_MULT
            }) | (i as u32 % 8),
            scale_s: pick(next()),
            scale_t: pick(next()),
            sin_r: pick(next()) as i16,
            cos_r: pick(next()) as i16,
            trans_s: pick(next()),
            trans_t: pick(next()),
            orig_width: (next() % 1025) as u16,
            orig_height: (next() % 1025) as u16,
            mag_w: if i % 3 == 0 { 0x1000 } else { pick(next()) },
            mag_h: if i % 5 == 0 { 0x1000 } else { pick(next()) },
            ..Default::default()
        };
        let g = compare_texmtx(&r, &format!("stress {i}"));
        stress += 1;
        // Negative controls: the same inputs through the wrong case, and without the magnification step.
        let mut wrong = r;
        wrong.flag ^= 7;
        wrong_case_differs += usize::from(texmtx::maya(&wrong) != g);
        let mut no_mag = r;
        no_mag.mag_w = 0x1000;
        no_mag.mag_h = 0x1000;
        no_mag_differs += usize::from(texmtx::maya(&no_mag) != g);
    }
    println!(
        "ROM materials with a texture matrix {rom_materials} (cases by SCALEONE|ROTZERO|TRANSZERO {cases:?}); \
         flag variants on every material {variants}; stress inputs {stress}; negative controls: wrong case \
         differs {wrong_case_differs}, magnification skipped differs {no_mag_differs}"
    );
    assert!(wrong_case_differs > stress / 2 && no_mag_differs > stress / 2);
}
