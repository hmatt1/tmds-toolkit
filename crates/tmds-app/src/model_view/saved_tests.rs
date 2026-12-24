//! 3D models saved as files (`tmds-models`, `docs/studio/models.md`), against the user's own ROM (ignored by default; they fail,
//! never pass, without `TMDS_ROM`):
//! - every model of the game out and in again: the same triangles, light, pictures and names;
//! - a model, a block and a car drawn from the file, beside the original (needs a GPU adapter);
//! - those three as files, with the pictures, into `TMDS_RENDER_DIR` (outside the repository; `review-renders` feature only).
//!
//! `TMDS_ROM=<rom> cargo test -p tmds-app saved_tests -- --include-ignored --nocapture`

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::OnceLock;

use tmds_core::cars::{CarLibrary, Look, Part as CarPart, PoseSource, look_parts};
use tmds_core::pieces::{Catalog, Environment, model_file};
use tmds_core::rom::Rom;
use tmds_core::vfs::Vfs;
use tmds_models::{Document, Export, Light, Part, Reading, Written, read, write};
use tmds_render::formula::polygon_iter;
use tmds_render::math::transform_point;
use tmds_render::presets::{Lamps, ModelKind, Preset, RaceConfig, apply_lamps};
use tmds_render::{
    self as tr, DrawInstance, Mesh, ModelTransform, RenderModel, Renderer, RgbaImage, Scene,
    Vertex, ViewMode, Wireframe,
};

use super::adapter::{self, AdaptCache, LampRule};
use super::camera::Orbit;
use super::{LoadedSet, load_set, scene_for};
use crate::blocks::scene::{Placement, Variant, build_piece_view};
use crate::test_gpu::gpu;
use crate::tracks::scene::{extend_box, race_colours, transform};

struct Game {
    catalog: Catalog,
    cars: CarLibrary,
    files: BTreeMap<String, Vec<u8>>,
}

fn game() -> &'static Game {
    static GAME: OnceLock<Game> = OnceLock::new();
    GAME.get_or_init(|| {
        let path = match std::env::var_os("TMDS_ROM") {
            Some(v) if !v.is_empty() => PathBuf::from(v),
            _ => panic!("TMDS_ROM is not set: this test needs the ROM; see docs/development.md"),
        };
        let bytes =
            std::fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        let rom = Rom::open(&bytes).expect("TMDS_ROM is the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        let files = vfs.files().map(|n| {
            let bytes = vfs.read(n).expect("read").into_owned();
            (vfs.index().path(n).to_ascii_lowercase(), bytes)
        });
        Game {
            catalog: Catalog::from_rom(&rom, &vfs).expect("catalog"),
            cars: CarLibrary::from_vfs(&vfs).expect("cars"),
            files: files.collect(),
        }
    })
}

fn game_file(path: &str) -> Option<Vec<u8>> {
    game().files.get(&path.to_ascii_lowercase()).cloned()
}

fn load(path: &str) -> LoadedSet {
    let bytes = game_file(path).unwrap_or_else(|| panic!("{path}: not in the game"));
    load_set(path, &bytes, game_file).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The names of the shapes that a converted model draws. Lamps that are off are not among them.
fn shapes(set: &LoadedSet, converted: &RenderModel) -> Vec<String> {
    let model = set.file.model().expect("a model");
    let all = model.draw_list().expect("draws");
    let mut all = all.iter().map(|d| {
        let material = d.material.expect("a material");
        let material = &model.materials.materials[usize::from(material)];
        let shape = &model.shapes.shapes[usize::from(d.shape().expect("a shape"))];
        (material.name.to_text(), shape.name.to_text())
    });
    let drawn = converted.meshes.iter().map(|m| {
        let name = &converted.materials[m.material].name;
        all.find(|(n, _)| n == name).expect("drawn by the game").1
    });
    drawn.collect()
}

/// A thing as the app shows it.
struct Shown {
    name: String,
    /// Each model once.
    models: Vec<(RenderModel, Vec<String>)>,
    /// Name, model, place.
    parts: Vec<(String, usize, ModelTransform)>,
    scene: Scene,
}

/// The app's first look at something of this size, without the haze, which a file cannot have.
fn look(preset: &Preset, bounds: Option<([f32; 3], [f32; 3])>) -> Scene {
    let camera = Orbit::fitted(bounds).camera_for(4.0 / 3.0);
    let mut s = scene_for(preset, camera, ViewMode::Shaded, Wireframe::Off);
    s.fog.enabled = false;
    s.clear_alpha = 31;
    s.clear_color = tr::Rgb5::new(23, 25, 28);
    s
}

fn race(env: Environment) -> Preset {
    Preset::Race(race_colours(&game_file).expect("the race's colours")[env.index()])
}

fn a_model(path: &str) -> Shown {
    let set = load(path);
    let preset = match adapter::model_kind(path) {
        ModelKind::Car => Preset::CarViewer,
        ModelKind::TrackOrMisc => Preset::Race(RaceConfig::default()),
        ModelKind::Other => Preset::Neutral,
    };
    let a = adapter::adapt(
        &set.files(),
        &preset,
        &HashMap::new(),
        &mut AdaptCache::default(),
    )
    .unwrap_or_else(|e| panic!("{path}: {e}"));
    let scene = look(&preset, a.bounds);
    let shapes = shapes(&set, &a.model);
    let name = set.file.model().expect("a model").name.to_text();
    Shown {
        models: vec![(a.model, shapes)],
        parts: vec![(name.clone(), 0, ModelTransform::default())],
        name,
        scene,
    }
}

fn a_block(env: Environment, id: u8, variant: Variant) -> Shown {
    let place = Placement {
        env,
        id,
        variant,
        low: false,
        rotation: 0,
    };
    let preset = race(env);
    let cache = &mut AdaptCache::default();
    let v = build_piece_view(&game().catalog, place, &preset, cache, &game_file).expect("a block");
    let a = v.adapted.expect("a model");
    let shapes = shapes(&v.set.expect("files"), &a.model);
    let name = v.model_name.rsplit('/').next().unwrap_or_default();
    Shown {
        name: name.to_owned(),
        scene: look(&preset, a.bounds),
        models: vec![(a.model, shapes)],
        parts: vec![(name.to_owned(), 0, v.transform)],
    }
}

/// The car one drives, at rest on the ground. Its shadow is no surface but a space in which the console darkens the ground.
fn a_car(car: Environment, skin: u8) -> Shown {
    let preset = race(car);
    let rest = game().cars.rest_pose(car).expect("a car at rest");
    let pose = rest.pose(rest.level_matrix([0; 3]));
    let at = game().cars.rig(car).assemble(&pose, PoseSource::Physics);
    let at = at.expect("its parts");
    let mut files: Vec<String> = Vec::new();
    let mut out = Shown {
        name: format!("{} car, skin {}", car.name(), skin + 1),
        models: Vec::new(),
        parts: Vec::new(),
        scene: look(&preset, None),
    };
    let mut bounds = None;
    for p in look_parts(car, skin, Look::RaceNear).expect("a skin") {
        if p.part == CarPart::Shadow {
            continue;
        }
        let path = model_file(&p.model);
        let place = transform(at.matrix(p.part));
        let model = files.iter().position(|f| *f == path).unwrap_or_else(|| {
            let set = load(&path);
            let (none, cache) = (HashMap::new(), &mut AdaptCache::default());
            let a = adapter::adapt_with(&set.files(), &preset, LampRule::None, &none, cache);
            let mut a = a.unwrap_or_else(|e| panic!("{path}: {e}"));
            let lamps = Lamps::race_car_at_rest(car == Environment::Desert);
            apply_lamps(&lamps, &mut a.model.materials);
            extend_box(&mut bounds, a.bounds.expect("a size"), &place);
            let shapes = shapes(&set, &a.model);
            out.models.push((a.model, shapes));
            files.push(path);
            files.len() - 1
        });
        out.parts.push((p.part.name(), model, place));
    }
    out.scene = look(&preset, bounds);
    out
}

fn save(s: &Shown, light: Light) -> Written {
    let parts = s.parts.iter().map(|(name, model, transform)| Part {
        name: name.clone(),
        model: &s.models[*model].0,
        shapes: &s.models[*model].1,
        transform: *transform,
    });
    let e = Export {
        name: &s.name,
        parts: parts.collect(),
        light,
        scene: &s.scene,
    };
    write(&e).unwrap_or_else(|e| panic!("{}: {e}", s.name))
}

/// A mesh's triangles where they are in the model, without those that are only a line.
fn triangles(m: &Mesh) -> Vec<[Vertex; 3]> {
    let mut out = Vec::new();
    for p in &m.primitives {
        for t in
            polygon_iter(p.kind, p.vertices.len()).flat_map(|q| q.triangles().collect::<Vec<_>>())
        {
            let t = t.map(|i| {
                let mut v = p.vertices[i];
                let [x, y, z, _] = transform_point(v.position, &m.matrix);
                v.position = [x, y, z];
                v
            });
            let [a, b, c] = t.map(|v| v.position);
            if a != b && b != c && a != c {
                out.push(t);
            }
        }
    }
    out
}

/// What a file may change (models.md 6), done to the original.
fn as_saved(m: &Mesh, material: &tr::Material, v: &Vertex) -> Vertex {
    let mut v = *v;
    v.normal = v
        .normal
        .map(|n| tr::math::transform_dir(n, &m.normal_matrix));
    v.texcoord = match &material.texture {
        None => None,
        Some(t) if t.envmap => None,
        Some(t) if t.texgen == tr::TexGen::TexCoord => {
            let st = v.texcoord.unwrap_or_default();
            Some(tr::formula::texgen_texcoord(st, &t.matrix))
        }
        Some(_) => Some(v.texcoord.unwrap_or_default()),
    };
    v
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_model_out_and_in_again() {
    let mut lost: BTreeMap<String, usize> = BTreeMap::new();
    let (mut models, mut meshes, mut corners) = (0, 0, 0);
    let (mut bytes, mut largest) = (0, (0, String::new()));
    let (mut lines, mut without_surface) = (0, 0);
    for path in game().files.keys().filter(|p| p.ends_with(".nsbmd")) {
        let s = a_model(path);
        let (original, names) = &s.models[0];
        // Lamps that are off, and shapes that are only lines.
        let is_seen = |m: &Mesh| original.materials[m.material].alpha > 0;
        let (shown, names): (Vec<&Mesh>, Vec<String>) = original
            .meshes
            .iter()
            .zip(names.iter().cloned())
            .filter(|(m, _)| is_seen(m) && !triangles(m).is_empty())
            .unzip();
        without_surface += original.meshes.iter().filter(|m| is_seen(m)).count() - shown.len();
        let w = save(&s, Light::Game);
        for l in &w.lost {
            *lost.entry(l.clone()).or_default() += 1;
        }
        bytes += w.bytes.len();
        largest = largest.max((w.bytes.len(), path.clone()));
        // The rules of the format, as every other program needs them.
        read(&w.bytes, Reading::Others).unwrap_or_else(|e| panic!("{path}: {e}"));
        let d = read(&w.bytes, Reading::Ours).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(d.name, s.name);
        let back = &d.models[0];
        assert_eq!(back.meshes.len(), shown.len(), "{path}");
        assert_eq!(d.shapes[0], names, "{path}");
        for (a, b) in shown.into_iter().zip(&back.meshes) {
            let (old, new) = (&original.materials[a.material], &back.materials[b.material]);
            let bare = |m: &tr::Material| tr::Material {
                texture: None,
                ..m.clone()
            };
            assert_eq!(bare(old), bare(new), "{path}");
            assert_eq!(old.texture.is_some(), new.texture.is_some(), "{path}");
            if let (Some(o), Some(n)) = (&old.texture, &new.texture) {
                // Not by `assert_eq`: that would print the whole picture.
                let same = original.textures[o.texture] == back.textures[n.texture];
                assert!(same, "{path}: another picture");
                let wrap = |t: &tr::MaterialTexture| {
                    (t.repeat_s, t.repeat_t, t.flip_s, t.flip_t, t.envmap)
                };
                assert_eq!(wrap(o), wrap(n), "{path}");
            }
            let (all, again) = (triangles(a), triangles(b));
            let raw: usize = a
                .primitives
                .iter()
                .map(|p| tr::formula::triangle_count(p.kind, p.vertices.len()))
                .sum();
            lines += raw - all.len();
            assert_eq!(all.len(), again.len(), "{path}: {}", old.name);
            for (x, y) in all.iter().flatten().zip(again.iter().flatten()) {
                assert_eq!(as_saved(a, old, x), *y, "{path}: {}", old.name);
                corners += 1;
            }
            meshes += 1;
        }
        models += 1;
    }
    println!("{models} models, {meshes} shapes, {corners} corners of triangles are the same");
    println!("{lines} triangles that are only lines and {without_surface} shapes of them left out");
    println!("{bytes} bytes, the largest {largest:?}");
    println!("lost: {lost:#?}");
    assert_eq!(models, 1747);
}

fn draw(
    renderer: &mut Renderer,
    models: &[&RenderModel],
    parts: &[(usize, ModelTransform)],
    scene: &Scene,
    size: [u32; 2],
) -> RgbaImage {
    let up: Vec<tr::GpuModel> = models
        .iter()
        .map(|m| renderer.upload(m).expect("uploaded"))
        .collect();
    let target = renderer.create_target(size[0], size[1]).expect("a target");
    let all: Vec<DrawInstance<'_>> = parts
        .iter()
        .map(|(m, t)| DrawInstance::new(&up[*m], *t))
        .collect();
    let drawn = renderer.render_scene(&target, &all, scene, &[]);
    drawn.expect("drawn");
    let img = pollster::block_on(renderer.read_rgba(&target)).expect("read back");
    assert_eq!(renderer.take_error(), None);
    img
}

fn draw_shown(r: &mut Renderer, s: &Shown, size: [u32; 2]) -> RgbaImage {
    let models: Vec<&RenderModel> = s.models.iter().map(|m| &m.0).collect();
    let parts: Vec<_> = s.parts.iter().map(|(_, m, t)| (*m, *t)).collect();
    draw(r, &models, &parts, &s.scene, size)
}

fn draw_file(r: &mut Renderer, d: &Document, scene: &Scene, size: [u32; 2]) -> RgbaImage {
    let models: Vec<&RenderModel> = d.models.iter().collect();
    let parts: Vec<_> = d.nodes.iter().map(|n| (n.model, n.transform)).collect();
    draw(r, &models, &parts, scene, size)
}

/// Pixels that differ, and the largest difference of a channel.
fn differ(a: &RgbaImage, b: &RgbaImage) -> (usize, u8) {
    let pairs = a.rgba.as_chunks::<4>().0.iter();
    let pairs = pairs.zip(b.rgba.as_chunks::<4>().0);
    let most = |(a, b): (&[u8; 4], &[u8; 4])| (0..3).map(|k| a[k].abs_diff(b[k])).max();
    let all: Vec<u8> = pairs.filter_map(most).filter(|d| *d > 0).collect();
    (all.len(), all.into_iter().max().unwrap_or(0))
}

/// A Stadium bend, the Desert's start on the ground, and the Rally car: many pictures, a block with lamps, parts with glass.
fn samples() -> Vec<(&'static str, Shown)> {
    let des = game().catalog.env(Environment::Desert);
    let start = des.pieces_in_walk_order().into_iter().find(|p| {
        let roles = des.roles_of(p.id);
        roles.contains(&tmds_core::pieces::Role::Start)
    });
    let start = start.expect("a start").id;
    vec![
        ("model", a_model("graphics/tracks/sta/gtcurve2ground.nsbmd")),
        (
            "block",
            a_block(Environment::Desert, start, Variant::Ground),
        ),
        ("car", a_car(Environment::Rally, 2)),
    ]
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_model_a_block_and_a_car_look_the_same() {
    game();
    let Some(shared) = gpu("a_model_a_block_and_a_car_look_the_same") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let size = [640, 480];
    for (what, s) in samples() {
        let original = draw_shown(&mut r, &s, size);
        assert!(!original.is_uniform());
        let w = save(&s, Light::Game);
        for (with, most) in [(Reading::Ours, 60), (Reading::Others, 1500)] {
            let d = read(&w.bytes, with).expect("our own file");
            let (n, by) = differ(&original, &draw_file(&mut r, &d, &s.scene, size));
            println!(
                "{what} ({}), {with:?}: {n} of {} pixels differ, by {by} of 255 at most",
                s.name,
                size[0] * size[1]
            );
            assert!(n <= most, "{what}, {with:?}: {n} pixels differ");
        }
    }
}

/// `cargo test -p tmds-app --features review-renders -- --ignored write_saved_models`. A tool, not a check.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_saved_models() {
    let dir = match std::env::var_os("TMDS_RENDER_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => panic!("TMDS_RENDER_DIR is not set (a directory outside the repository)"),
    };
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo = repo.ancestors().nth(2).expect("repository root");
    let repo = repo.canonicalize().expect("repository root");
    std::fs::create_dir_all(&dir).expect("creating TMDS_RENDER_DIR");
    let dir = dir.canonicalize().expect("TMDS_RENDER_DIR");
    assert!(!dir.starts_with(&repo), "inside the repository");
    let Some(shared) = gpu("write_saved_models") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let size = [640, 480];
    let mut cameras = String::new();
    for (what, s) in samples() {
        let put = |name: String, bytes: Vec<u8>| {
            std::fs::write(dir.join(&name), bytes).expect("written");
        };
        let original = draw_shown(&mut r, &s, size);
        put(
            format!("{what}_original.png"),
            original.to_png().expect("a PNG"),
        );
        let w = save(&s, Light::Game);
        println!(
            "{what}: {}, {} triangles, {} bytes, lost: {:?}",
            s.name,
            w.triangles,
            w.bytes.len(),
            w.lost
        );
        for (with, name) in [(Reading::Ours, "ours"), (Reading::Others, "others")] {
            let d = read(&w.bytes, with).expect("our own file");
            let img = draw_file(&mut r, &d, &s.scene, size);
            put(format!("{what}_{name}.png"), img.to_png().expect("a PNG"));
        }
        put(format!("{what}.glb"), w.bytes);
        put(
            format!("{what}_program_light.glb"),
            save(&s, Light::Program).bytes,
        );
        let c = &s.scene.camera;
        // For another program that is to draw it from the same place.
        cameras += &format!("{what} {:?} {:?} {}\n", c.eye, c.target, c.fov_y);
    }
    std::fs::write(dir.join("cameras.txt"), cameras).expect("written");
    // Every model, for the Khronos validator.
    let all = dir.join("all");
    std::fs::create_dir_all(&all).expect("a folder");
    for path in game().files.keys().filter(|p| p.ends_with(".nsbmd")) {
        let name = path.replace('/', "_").replace(".nsbmd", ".glb");
        std::fs::write(all.join(name), save(&a_model(path), Light::Game).bytes).expect("written");
    }
}
