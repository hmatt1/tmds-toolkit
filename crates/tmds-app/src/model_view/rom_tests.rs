//! Corpus tests against the user's own ROM (ignored by default; they fail, never pass, without `TMDS_ROM`):
//! - every model through the adapter and the renderer's CPU-side validation, with the ROM's maxima for each
//!   limit (printed; asserted to stay well under the limits);
//! - the two billboard models (`EnvMaps/windowHi*`): no node transform under the billboard;
//! - a headless GPU render of a few models (skipped loudly without a GPU adapter; with `TMDS_REQUIRE_GPU=1` a
//!   missing adapter fails);
//! - review renders as PNG files into `TMDS_RENDER_DIR` (never inside the repository; only with the
//!   `review-renders` feature, see `write_review_renders`).
//!
//! `TMDS_ROM=<rom> cargo test -p tmds-app model_view::rom_tests -- --include-ignored --nocapture`

use std::collections::{BTreeMap, HashMap, HashSet};
#[cfg(feature = "review-renders")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

use tmds_core::nsbmd::MatrixOp;
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;
use tmds_render::limits;
use tmds_render::presets::{ModelKind, Preset, RaceConfig};
use tmds_render::{RenderError, Renderer, ViewMode, Wireframe};

use super::adapter::{self, AdaptCache, Adapted, TextureStatus};
use super::camera::Orbit;
use super::{LoadedSet, load_set, scene_for};

/// Every `.nsbmd` of the VFS: game path → bytes.
fn models() -> &'static BTreeMap<String, Vec<u8>> {
    static FILES: OnceLock<BTreeMap<String, Vec<u8>>> = OnceLock::new();
    FILES.get_or_init(|| {
        let path = match std::env::var_os("TMDS_ROM") {
            Some(v) if !v.is_empty() => PathBuf::from(v),
            _ => panic!("TMDS_ROM is not set: corpus tests need the ROM; see docs/development.md"),
        };
        let bytes =
            std::fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        let rom = Rom::open(&bytes).expect("TMDS_ROM is the supported ROM");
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

fn load(name: &str) -> LoadedSet {
    let files = models();
    let bytes = files
        .get(name)
        .unwrap_or_else(|| panic!("{name} is not in the VFS"));
    load_set(name, bytes, |p| files.get(p).cloned()).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The preset the viewer opens a model with.
fn default_preset(kind: ModelKind) -> Preset {
    match kind {
        ModelKind::Car => Preset::CarViewer,
        ModelKind::TrackOrMisc => Preset::Race(RaceConfig::default()),
        ModelKind::Other => Preset::Neutral,
    }
}

fn adapt(set: &LoadedSet, preset: &Preset) -> Adapted {
    adapter::adapt(
        &set.files(),
        preset,
        &HashMap::new(),
        &mut AdaptCache::default(),
    )
    .unwrap_or_else(|e| panic!("{}: {e}", set.name))
}

#[derive(Default, Debug)]
struct Maxima {
    meshes: (usize, String),
    vertices: (usize, String),
    triangles: (usize, String),
    textures: (usize, String),
    texels: (usize, String),
    gallery: (usize, String),
    gallery_texels: (usize, String),
    side: (usize, String),
}

fn bump(slot: &mut (usize, String), v: usize, name: &str) {
    if v > slot.0 {
        *slot = (v, name.to_owned());
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_model_converts_and_validates() {
    let files = models();
    assert_eq!(files.len(), 1747, "model files");
    let mut total = adapter::Stats::default();
    let mut max = Maxima::default();
    let mut missing_context = 0;
    let mut with_unresolved = Vec::new();
    let mut notes: BTreeMap<String, usize> = BTreeMap::new();
    let mut found_elsewhere = 0;
    for name in files.keys() {
        let set = load(name);
        missing_context += set.missing.len();
        let kind = adapter::model_kind(name);
        // The viewer's default preset, the race (lamps) and the neutral one (no load-time edits); one cache, as
        // the viewer keeps it across preset changes.
        let mut cache = AdaptCache::default();
        let presets = [
            default_preset(kind),
            Preset::Race(RaceConfig::default()),
            Preset::Neutral,
        ];
        for (k, preset) in presets.iter().enumerate() {
            let a = adapter::adapt(&set.files(), preset, &HashMap::new(), &mut cache)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(
                a.errors.is_empty() && a.errors_suppressed == 0,
                "{name}: {:?}",
                a.errors
            );
            for n in &a.notes {
                *notes.entry(n.clone()).or_default() += 1;
            }
            let s = a.stats;
            bump(&mut max.meshes, s.meshes, name);
            bump(&mut max.vertices, s.vertices, name);
            bump(&mut max.triangles, s.triangles, name);
            bump(&mut max.textures, s.textures, name);
            bump(&mut max.texels, s.texels, name);
            bump(&mut max.gallery, a.gallery.len(), name);
            let gallery_texels = a
                .gallery
                .iter()
                .map(|g| g.width as usize * g.height as usize)
                .sum();
            bump(&mut max.gallery_texels, gallery_texels, name);
            for g in &a.gallery {
                bump(&mut max.side, g.width.max(g.height) as usize, name);
            }
            if k != 0 {
                continue;
            }
            total.draws += s.draws;
            total.meshes += s.meshes;
            total.vertices += s.vertices;
            total.polygons += s.polygons;
            total.triangles += s.triangles;
            total.materials += s.materials;
            total.textured += s.textured;
            total.untextured += s.untextured;
            total.unresolved += s.unresolved;
            found_elsewhere += a
                .rows
                .iter()
                .filter(|r| matches!(r.texture, TextureStatus::FoundElsewhere { .. }))
                .count();
            if !a.unresolved.is_empty() {
                let names: Vec<String> = a.unresolved.iter().map(|n| n.to_text()).collect();
                with_unresolved.push(format!("{name}: {names:?}"));
            }
        }
    }
    println!("models {}", files.len());
    println!("{total:#?}");
    println!("ROM maxima per model (value, model): {max:#?}");
    println!("context models missing: {missing_context}");
    println!(
        "models with textures the game does not find: {}",
        with_unresolved.len()
    );
    for l in with_unresolved.iter().take(10) {
        println!("  {l}");
    }
    println!("notes: {notes:?}");
    assert_eq!(found_elsewhere, 0);
    assert_eq!(missing_context, 0, "every load-context model exists");
    assert_eq!(total.textured + total.untextured, total.materials);
    assert!(total.meshes > 0 && total.triangles > 0);
    // The limits sit far above the ROM (at least 8× each).
    assert!(max.meshes.0 * 8 <= limits::MAX_MESHES, "{max:?}");
    assert!(max.vertices.0 * 8 <= limits::MAX_VERTICES, "{max:?}");
    assert!(max.triangles.0 * 8 <= limits::MAX_TRIANGLES, "{max:?}");
    assert!(max.textures.0 * 8 <= limits::MAX_TEXTURES, "{max:?}");
    assert!(max.texels.0 * 8 <= limits::MAX_TOTAL_TEXELS, "{max:?}");
    assert!(
        max.gallery_texels.0 * 8 <= tmds_core::nsbmd::MAX_DECODED_TEXELS,
        "{max:?}"
    );
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn billboards_carry_no_node_transform() {
    // B1: in the two billboard models the draw's matrix is only what follows the BB (POSSCALE), not the
    // billboard node's SRT.
    let names: Vec<&String> = models()
        .keys()
        .filter(|n| n.contains("envmaps/windowhi"))
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    for name in names {
        let set = load(name);
        let model = set.file.model().expect("model");
        let draws = model.draw_list().expect("draws");
        let a = adapt(&set, &Preset::Neutral);
        let mut billboards = 0;
        for (item, mesh) in draws.iter().zip(&a.model.meshes) {
            if !mesh.billboard {
                continue;
            }
            billboards += 1;
            // The matrix the BB reads back: every operation but the BB itself. The old (wrong) result also
            // multiplied the BB node's SRT.
            let plain: Vec<MatrixOp> = item
                .matrix
                .iter()
                .filter(|op| !matches!(op, MatrixOp::Billboard { .. }))
                .cloned()
                .collect();
            let with_node: Vec<MatrixOp> = item
                .matrix
                .iter()
                .map(|op| match op {
                    MatrixOp::Billboard { node, .. } => MatrixOp::Node(*node),
                    other => other.clone(),
                })
                .collect();
            let (expected, _) = tmds_core::nsbmd::float::draw_matrix(model, &plain);
            let (old, _) = tmds_core::nsbmd::float::draw_matrix(model, &with_node);
            assert_eq!(mesh.matrix, expected, "{name}");
            let bb_node = item.matrix.iter().find_map(|op| match op {
                MatrixOp::Billboard { node, .. } => Some(*node),
                _ => None,
            });
            let node = bb_node.and_then(|n| model.nodes.get(usize::from(n)));
            println!(
                "{name}: ops {:?}; BB node {bb_node:?} scale {:?} rot {:?}; matrix row 0 now {:?}, before the fix {:?}",
                item.matrix,
                node.and_then(|n| n.scale).map(|s| s.0),
                node.map(|n| n.rot),
                mesh.matrix[0],
                old[0]
            );
        }
        assert!(billboards > 0, "{name}: no billboard draw");
    }
}

/// The models of the review renders and the GPU test: (game path, file stem).
const REVIEW: &[(&str, &str)] = &[
    ("graphics/cars/stadium/0/lod1.nsbmd", "car_stadium_0_lod1"),
    ("graphics/cars/desert/0/lod1.nsbmd", "car_desert_0_lod1"),
    ("graphics/cars/rally/0/lod1.nsbmd", "car_rally_0_lod1"),
    (
        "graphics/tracks/sta/archstartground.nsbmd",
        "track_sta_archstartground",
    ),
    (
        "graphics/tracks/sta/gtcurve2ground.nsbmd",
        "track_sta_gtcurve2ground",
    ),
    ("graphics/sky/sta/sky_day.nsbmd", "sky_sta_sky_day"),
    (
        "graphics/tracks/sta/texturebatch.nsbmd",
        "track_sta_texturebatch",
    ),
];

/// A device, or `None` after a loud skip message. With `TMDS_REQUIRE_GPU=1` a missing adapter fails.
fn device(test: &str) -> Option<(tmds_render::wgpu::Device, tmds_render::wgpu::Queue)> {
    match pollster::block_on(tmds_render::create_device()) {
        Ok((d, q, info)) => {
            eprintln!("{test}: rendering on {} ({:?})", info.name, info.backend);
            Some((d, q))
        }
        Err(RenderError::NoAdapter(e)) => {
            assert!(
                std::env::var("TMDS_REQUIRE_GPU").as_deref() != Ok("1"),
                "{test}: TMDS_REQUIRE_GPU=1 but there is no GPU adapter ({e})"
            );
            eprintln!("\n!!!!!!!!!! SKIPPED {test}: no GPU adapter ({e}) !!!!!!!!!!\n");
            None
        }
        Err(e) => panic!("{test}: device: {e}"),
    }
}

fn render(renderer: &mut Renderer, set: &LoadedSet, w: u32, h: u32) -> tmds_render::RgbaImage {
    let kind = adapter::model_kind(&set.name);
    let preset = default_preset(kind);
    let a = adapt(set, &preset);
    let gpu = renderer
        .upload(&a.model)
        .unwrap_or_else(|e| panic!("{}: upload: {e}", set.name));
    let target = renderer.create_target(w, h).expect("target");
    let orbit = Orbit::fitted(a.bounds);
    let scene = scene_for(&preset, &orbit, ViewMode::Shaded, Wireframe::Off);
    renderer.render(&target, &gpu, &scene).expect("render");
    let img = pollster::block_on(renderer.read_rgba(&target)).expect("readback");
    assert_eq!(renderer.take_error(), None, "{}: GPU error", set.name);
    img
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn rom_models_render_headless() {
    models();
    let Some((device, queue)) = device("rom_models_render_headless") else {
        return;
    };
    let mut renderer = Renderer::new(&device, &queue);
    for (name, _) in REVIEW.iter().filter(|(n, _)| !n.contains("texturebatch")) {
        let img = render(&mut renderer, &load(name), 128, 96);
        assert!(!img.is_uniform(), "{name}: the render is one colour");
        let distinct: HashSet<&[u8; 4]> = img.rgba.as_chunks::<4>().0.iter().collect();
        eprintln!("{name}: {} distinct colours", distinct.len());
        assert!(
            distinct.len() > 8,
            "{name}: only {} colours",
            distinct.len()
        );
    }
}

/// Writes the review renders (512×384) to `TMDS_RENDER_DIR`, which must be outside the repository.
///
/// A tool, not a check: compiled only with the `review-renders` feature, so the normal ROM test run
/// (`--include-ignored` with `TMDS_ROM`/`TMDS_DECOMP_DIR`) does not include it:
/// `cargo test -p tmds-app --features review-renders -- --ignored write_review_renders`.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_review_renders() {
    models();
    let dir = match std::env::var_os("TMDS_RENDER_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => panic!("TMDS_RENDER_DIR is not set (a directory outside the repository)"),
    };
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("repository root")
        .canonicalize()
        .expect("repository root");
    std::fs::create_dir_all(&dir).expect("creating TMDS_RENDER_DIR");
    let dir = dir.canonicalize().expect("TMDS_RENDER_DIR");
    assert!(
        !dir.starts_with(&repo),
        "refusing to write renders inside the repository ({})",
        dir.display()
    );
    let Some((device, queue)) = device("write_review_renders") else {
        return;
    };
    let mut renderer = Renderer::new(&device, &queue);
    for (name, stem) in REVIEW {
        let set = load(name);
        let img = render(&mut renderer, &set, 512, 384);
        let file = dir.join(format!("{stem}.png"));
        let png = img
            .to_png()
            .unwrap_or_else(|e| panic!("encoding {}: {e}", file.display()));
        std::fs::write(&file, png).unwrap_or_else(|e| panic!("writing {}: {e}", file.display()));
        println!("{}", file.display());
    }
}
