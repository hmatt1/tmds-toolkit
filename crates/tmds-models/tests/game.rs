//! Models, blocks, cars and tracks of the user's own ROM as files (ignored by default; they fail, never pass, without `TMDS_ROM`):
//! - every model of the game out and in again: the same triangles, light, pictures and names;
//! - every block, every look of every car and every track is put together and saved without a problem;
//! - some of them drawn from the file, beside the original (needs a GPU adapter);
//! - wheels turn around their middle.
//!
//! `TMDS_ROM=<rom> cargo test -p tmds-models --test game -- --ignored --nocapture`

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use tmds_core::cars::CarLibrary;
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_models::adapter::model_kind;
use tmds_models::wanted::{What, Wishes, make};
use tmds_models::{Document, Light, Reading, Thing, bounds, read, things};
use tmds_render::formula::polygon_iter;
use tmds_render::math::transform_point;
use tmds_render::presets::{ModelKind, Preset, RaceConfig};
use tmds_render::{
    self as tr, Camera, DrawInstance, Mesh, ModelTransform, RenderModel, Renderer, Rgb5, RgbaImage,
    Scene, Vertex,
};

#[path = "../../tmds-render/tests/common/mod.rs"]
mod common;

struct Game {
    vfs: Vfs<'static>,
    library: TrackLibrary,
    cars: CarLibrary,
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
        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let rom = Rom::open(bytes).expect("TMDS_ROM is the supported ROM");
        let vfs = Vfs::from_rom(&rom).expect("VFS");
        Game {
            library: TrackLibrary::from_rom(&rom, &vfs).expect("tracks"),
            cars: CarLibrary::from_vfs(&vfs).expect("cars"),
            vfs,
        }
    })
}

fn wanted(name: &str, w: Wishes) -> Result<Thing, String> {
    let g = game();
    let what = What::parse(name).unwrap_or_else(|| panic!("{name}: no name"));
    make(&what, &w, &g.vfs, &g.library, &g.cars, TrackSource::name)
}

fn of_the_game(name: &str, w: Wishes) -> Thing {
    let t = wanted(name, w).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(t.problems, Vec::<String>::new(), "{name}");
    t
}

fn save(t: &Thing, light: Light) -> tmds_models::Written {
    let w = t.write(light, t.first_look());
    w.unwrap_or_else(|e| panic!("{}: {e}", t.name))
}

/// A mesh's triangles where they are in the model, without those that are only a line.
fn triangles(m: &Mesh) -> Vec<[Vertex; 3]> {
    let mut out = Vec::new();
    for p in &m.primitives {
        for q in polygon_iter(p.kind, p.vertices.len()) {
            for t in q.triangles() {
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
    }
    out
}

/// What a file may change (models.md 4), done to the original.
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

/// Compares a model with what was read of it. How many shapes and corners.
fn compare(path: &str, original: &RenderModel, back: &RenderModel) -> (usize, usize) {
    // Not lamps that are off, and not shapes that are only lines.
    let is_seen = |m: &&Mesh| original.materials[m.material].alpha > 0 && !triangles(m).is_empty();
    let shown: Vec<&Mesh> = original.meshes.iter().filter(is_seen).collect();
    assert_eq!(back.meshes.len(), shown.len(), "{path}");
    let mut corners = 0;
    for (a, b) in shown.iter().zip(&back.meshes) {
        assert_eq!(a.name, b.name, "{path}");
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
            let wrap =
                |t: &tr::MaterialTexture| (t.repeat_s, t.repeat_t, t.flip_s, t.flip_t, t.envmap);
            assert_eq!(wrap(o), wrap(n), "{path}");
        }
        let (all, again) = (triangles(a), triangles(b));
        assert_eq!(all.len(), again.len(), "{path}: {}", old.name);
        for (x, y) in all.iter().flatten().zip(again.iter().flatten()) {
            assert_eq!(as_saved(a, old, x), *y, "{path}: {}", old.name);
            corners += 1;
        }
    }
    (shown.len(), corners)
}

/// Every model file of the game, in the light the app shows it in.
fn every_model() -> impl Iterator<Item = (String, Thing)> {
    let g = game();
    let paths = g.vfs.files().map(|n| g.vfs.index().path(n));
    paths.filter(|p| p.ends_with(".nsbmd")).map(|path| {
        let preset = match model_kind(&path) {
            ModelKind::Car => Preset::CarViewer,
            ModelKind::TrackOrMisc => Preset::Race(RaceConfig::default()),
            ModelKind::Other => Preset::Neutral,
        };
        let read = |p: &str| g.vfs.read_path(p).ok().map(|b| b.into_owned());
        let t = things::model(&path, preset, &read).unwrap_or_else(|e| panic!("{e}"));
        (path, t)
    })
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_model_out_and_in_again() {
    let mut lost: BTreeMap<String, usize> = BTreeMap::new();
    let (mut models, mut meshes, mut corners, mut bytes) = (0, 0, 0, 0);
    for (path, t) in every_model() {
        let w = save(&t, Light::Game);
        for l in &w.lost {
            *lost.entry(l.clone()).or_default() += 1;
        }
        bytes += w.bytes.len();
        // The rules of the format, as every other program needs them.
        read(&w.bytes, Reading::Others).unwrap_or_else(|e| panic!("{path}: {e}"));
        let d = read(&w.bytes, Reading::Ours).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(d.name, t.name);
        let (m, c) = compare(&path, &t.models[0], &d.models[0]);
        (models, meshes, corners) = (models + 1, meshes + m, corners + c);
    }
    println!("{models} models, {meshes} shapes, {corners} corners of triangles are the same");
    println!("{bytes} bytes; lost: {lost:#?}");
    assert_eq!(models, 1747);
}

fn draw(
    r: &mut Renderer,
    models: &[&RenderModel],
    parts: &[(usize, ModelTransform)],
    scene: &Scene,
    size: [u32; 2],
) -> RgbaImage {
    let up: Vec<tr::GpuModel> = models
        .iter()
        .map(|m| r.upload(m).expect("uploaded"))
        .collect();
    let target = r.create_target(size[0], size[1]).expect("a target");
    let all: Vec<DrawInstance<'_>> = parts
        .iter()
        .map(|(m, t)| DrawInstance::new(&up[*m], *t))
        .collect();
    r.render_scene(&target, &all, scene, &[]).expect("drawn");
    let img = pollster::block_on(r.read_rgba(&target)).expect("read back");
    assert_eq!(r.take_error(), None);
    img
}

/// The picture of the app, without the haze, which a file cannot have.
fn look(t: &Thing, camera: Camera) -> Scene {
    let mut s = t.scene(camera);
    s.fog.enabled = false;
    s.clear_alpha = 31;
    s.clear_color = Rgb5::new(23, 25, 28);
    s
}

fn draw_thing(r: &mut Renderer, t: &Thing, camera: Camera, size: [u32; 2]) -> RgbaImage {
    let models: Vec<&RenderModel> = t.models.iter().collect();
    let parts = t.parts.iter().filter(|p| !p.aside);
    let parts: Vec<_> = parts
        .filter_map(|p| Some((p.model?, p.transform)))
        .collect();
    draw(r, &models, &parts, &look(t, camera), size)
}

fn draw_file(r: &mut Renderer, d: &Document, scene: &Scene, size: [u32; 2]) -> RgbaImage {
    let models: Vec<&RenderModel> = d.models.iter().collect();
    let parts = d.nodes.iter().filter(|n| !n.aside);
    let parts: Vec<_> = parts
        .filter_map(|n| Some((n.model?, n.transform)))
        .collect();
    draw(r, &models, &parts, scene, size)
}

/// Pixels that differ, and how many of them by more than 8 of 255.
fn differ(a: &RgbaImage, b: &RgbaImage) -> (usize, usize) {
    let pairs = a.rgba.as_chunks::<4>().0.iter();
    let pairs = pairs.zip(b.rgba.as_chunks::<4>().0);
    let most = |(a, b): (&[u8; 4], &[u8; 4])| (0..3).map(|k| a[k].abs_diff(b[k])).max();
    let all: Vec<u8> = pairs.filter_map(most).filter(|d| *d > 0).collect();
    (all.len(), all.iter().filter(|d| **d > 8).count())
}

/// A camera beside a track, as the app's view of the whole of it, but near enough to see something.
fn beside(t: &Thing) -> Camera {
    let first = t.first_look();
    let nearer = 0.55;
    Camera {
        eye: std::array::from_fn(|k| first.target[k] + (first.eye[k] - first.target[k]) * nearer),
        near: 1.0,
        far: 4000.0,
        ..first
    }
}

const SIZE: [u32; 2] = [640, 480];

/// How many pixels may differ, and how many of them clearly.
type Off = (usize, usize);
/// What it is, its name, wishes, and what may differ in each reading.
type Sample = (&'static str, String, Wishes, [Off; 2]);

/// A model, a block with lamps and its collision shape, a car with glass and wheels: exactly the same. On a track turned blocks are a hair off, since the
/// game's quarter turns are not quite some.
fn samples() -> Vec<Sample> {
    let plain = Wishes::default();
    let with_shape = Wishes {
        collision: true,
        ..plain
    };
    let des = game().library.catalog.env(Environment::Desert);
    let start = des.pieces_in_walk_order().into_iter().find(|p| {
        let roles = des.roles_of(p.id);
        roles.contains(&tmds_core::pieces::Role::Start)
    });
    let start = format!("des/0x{:02x}", start.expect("a start").id);
    let bend = "tracks/sta/gtcurve2ground".to_owned();
    vec![
        ("model", bend, plain, [(0, 0); 2]),
        ("block", start, with_shape, [(0, 0); 2]),
        ("car", "rally/3".to_owned(), plain, [(0, 0); 2]),
        (
            "track",
            "sta/easy/0".to_owned(),
            with_shape,
            [(300, 150); 2],
        ),
    ]
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn files_look_like_the_original() {
    game();
    let Some(shared) = common::gpu("files_look_like_the_original") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    for (what, name, w, most) in samples() {
        let t = of_the_game(&name, w);
        let camera = if what == "track" {
            beside(&t)
        } else {
            t.first_look()
        };
        let original = draw_thing(&mut r, &t, camera, SIZE);
        assert!(!original.is_uniform());
        let file = t.write(Light::Game, camera).expect("saved");
        for (with, most) in [Reading::Ours, Reading::Others].into_iter().zip(most) {
            let d = read(&file.bytes, with).expect("our own file");
            let (n, clearly) = differ(&original, &draw_file(&mut r, &d, &look(&t, camera), SIZE));
            println!(
                "{what} ({}), {with:?}: {n} pixels differ, {clearly} clearly",
                t.name
            );
            assert!(
                n <= most.0 && clearly <= most.1,
                "{what}, {with:?}: {n}, {clearly}"
            );
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_block_with_its_collision_shape() {
    let (mut blocks, mut raised, mut simple) = (0, 0, 0);
    for env in Environment::ALL {
        for (id, piece) in &game().library.catalog.env(env).pieces {
            let name = format!("{}/0x{id:02x}", env.short_name());
            for is_raised in [false, true] {
                let w = Wishes {
                    raised: is_raised,
                    collision: true,
                    ..Wishes::default()
                };
                if is_raised && piece.raised_models(env).is_empty() {
                    assert!(wanted(&name, w).is_err(), "{name}");
                    continue;
                }
                let t = of_the_game(&name, w);
                let d = read(&save(&t, Light::Game).bytes, Reading::Ours).expect("our own file");
                let [shown, under] = &d.nodes[..] else {
                    panic!("{name}: {} parts", d.nodes.len());
                };
                assert!(!shown.aside && under.aside, "{name}");
                assert_eq!(under.name, format!("{} collision", shown.name));
                assert_eq!(shown.name, t.name);
                // Below each other: the shape is where the block is.
                let of = |n: &tmds_models::Node| bounds(&d.models[n.model.expect("a model")]);
                let (a, b) = (of(shown).expect("a size"), of(under).expect("a size"));
                let meet = (0..3).all(|k| a.0[k] <= b.1[k] && b.0[k] <= a.1[k]);
                assert!(meet, "{name}: {a:?} {b:?}");
                raised += usize::from(is_raised);
                let w = Wishes {
                    distance: true,
                    ..w
                };
                if let Ok(t) = wanted(&name, w) {
                    assert!(t.name.ends_with(" (distance)"), "{}", t.name);
                    save(&t, Light::Program);
                    simple += 1;
                }
            }
            blocks += 1;
        }
    }
    println!("{blocks} blocks, {raised} above the ground, {simple} models for the distance");
    // As counted before (`track-pieces.md` 4.3); of balloons only the first of three pictures.
    assert_eq!((blocks, simple), (402, 361 + 234));
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn cars_have_wheels_that_turn_around_their_middle() {
    for env in Environment::ALL {
        for (look, parts) in [("race", 9), ("others", 1), ("shop", 1), ("choose", 1)] {
            let name = format!("{}/16/{look}", env.name());
            let t = of_the_game(&name, Wishes::default());
            let d = read(&save(&t, Light::Game).bytes, Reading::Ours).expect("our own file");
            // Only the Stadium car has hubs.
            let hubs = if env == Environment::Stadium { 0 } else { 4 };
            let want = if look == "race" { parts - hubs } else { parts };
            assert_eq!(d.nodes.len(), want, "{name}");
            for n in d.nodes.iter().filter(|n| n.name.ends_with("wheel")) {
                let (lo, hi) = bounds(&d.models[n.model.expect("a wheel")]).expect("a size");
                // Round its axle, which goes from left to right.
                let off = (1..3).map(|k| (lo[k] + hi[k]).abs()).fold(0.0, f32::max);
                let round = (hi[1] - lo[1]) - (hi[2] - lo[2]);
                assert!(off < 0.02 && round.abs() < 0.03, "{name}: {lo:?} {hi:?}");
                // And it stands on the ground.
                let foot = n.transform.translation[1] + lo[1];
                assert!(foot.abs() < 0.02, "{name}, {}: {foot}", n.name);
                assert_eq!(n.transform.rotation, tr::math::IDENTITY3);
                let left = n.name.contains("left");
                assert_eq!(n.transform.translation[0] > 0.0, left, "{}", n.name);
            }
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_track_out_and_in_again() {
    let mut most: [(usize, String); 3] = Default::default();
    let (mut slowest, mut objects, mut count) = (Duration::ZERO, 0, 0);
    for source in TrackSource::with_track_table() {
        let name = source.name();
        let begun = Instant::now();
        let t = of_the_game(&name, Wishes::default());
        let w = save(&t, Light::Game);
        slowest = slowest.max(begun.elapsed());
        let d = read(&w.bytes, Reading::Ours).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(d.nodes.len(), t.parts.len(), "{name}");
        // Its groups come behind what has none.
        for p in &t.parts {
            let same = |n: &&tmds_models::Node| n.name == p.name && n.group == p.group;
            let n = d.nodes.iter().find(same);
            let n = n.unwrap_or_else(|| panic!("{name}: no {}", p.name));
            assert_eq!(n.model.is_some(), p.model.is_some());
            assert_eq!(n.transform.translation, p.transform.translation);
            let turned = n.transform.rotation.iter().zip(&p.transform.rotation);
            let off = turned.flat_map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()));
            assert!(off.fold(0.0, f32::max) < 1e-3, "{name}: {}", p.name);
        }
        let has = |n: &str| d.nodes.iter().any(|x| x.name == n);
        assert!(has("Sky") && has("Ground"), "{name}");
        let track = game()
            .library
            .load(&game().vfs, &source, Default::default())
            .expect("a track");
        assert_eq!(has("Start"), track.start.is_some(), "{name}");
        assert_eq!(has("Finish"), !track.placement.finish.is_empty(), "{name}");
        for k in 1..=track.placement.checkpoints.len() {
            assert!(has(&format!("Checkpoint {k}")), "{name}: {k}");
        }
        let blocks = d.nodes.iter().filter(|n| n.group == "Blocks").count();
        assert_eq!(blocks, track.placement.pieces.len(), "{name}");
        for (slot, n) in most
            .iter_mut()
            .zip([w.bytes.len(), d.nodes.len(), w.triangles])
        {
            if n > slot.0 {
                *slot = (n, name.clone());
            }
        }
        objects += d.nodes.len();
        count += 1;
    }
    println!("{count} tracks, {objects} objects; slowest {slowest:?}");
    println!(
        "most bytes {:?}, objects {:?}, triangles {:?}",
        most[0], most[1], most[2]
    );
    assert_eq!(count, 123);
}

/// Files and pictures for other programs, into `TMDS_RENDER_DIR` (outside the repository). A tool, not a check:
/// `cargo test -p tmds-models --test game -- --ignored write_samples` with that set; without it nothing is written.
#[test]
#[ignore = "needs TMDS_ROM; writes only with TMDS_RENDER_DIR"]
fn write_samples() {
    let Some(dir) = std::env::var_os("TMDS_RENDER_DIR").filter(|d| !d.is_empty()) else {
        eprintln!("TMDS_RENDER_DIR is not set: nothing is written");
        return;
    };
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo = repo.ancestors().nth(2).expect("repository root");
    let repo = repo.canonicalize().expect("repository root");
    std::fs::create_dir_all(&dir).expect("creating TMDS_RENDER_DIR");
    let dir = PathBuf::from(dir).canonicalize().expect("TMDS_RENDER_DIR");
    assert!(!dir.starts_with(&repo), "inside the repository");
    let Some(shared) = common::gpu("write_samples") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let mut cameras = String::new();
    let put = |name: String, bytes: &[u8]| std::fs::write(dir.join(name), bytes).expect("written");
    for (what, name, w, _) in samples() {
        let t = of_the_game(&name, w);
        let camera = if what == "track" {
            beside(&t)
        } else {
            t.first_look()
        };
        let original = draw_thing(&mut r, &t, camera, SIZE);
        put(
            format!("{what}_original.png"),
            &original.to_png().expect("a PNG"),
        );
        let file = t.write(Light::Game, camera).expect("saved");
        println!(
            "{what}: {}, {} triangles, {} bytes, {:?}",
            t.name,
            file.triangles,
            file.bytes.len(),
            file.lost
        );
        let d = read(&file.bytes, Reading::Others).expect("our own file");
        let again = draw_file(&mut r, &d, &look(&t, camera), SIZE);
        put(
            format!("{what}_others.png"),
            &again.to_png().expect("a PNG"),
        );
        put(format!("{what}.glb"), &file.bytes);
        let other = t.write(Light::Program, camera).expect("saved");
        put(format!("{what}_program_light.glb"), &other.bytes);
        // For another program that is to draw it from the same place.
        cameras += &format!(
            "{what} {:?} {:?} {}\n",
            camera.eye, camera.target, camera.fov_y
        );
    }
    put("cameras.txt".into(), cameras.as_bytes());
    std::fs::create_dir_all(dir.join("models")).expect("a folder");
    for (path, t) in every_model() {
        let name = path.replace(['/', '\\'], "_");
        put(format!("models/{name}.glb"), &save(&t, Light::Game).bytes);
    }
    for source in TrackSource::with_track_table() {
        let t = of_the_game(&source.name(), Wishes::default());
        let name = source.name().replace('/', "_");
        std::fs::create_dir_all(dir.join("tracks")).expect("a folder");
        put(format!("tracks/{name}.glb"), &save(&t, Light::Game).bytes);
    }
}
