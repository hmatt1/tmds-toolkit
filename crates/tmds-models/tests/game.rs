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
use tmds_models::open::{ByName, DsPicture, Opening, OwnPictures, Subject, for_the_ds, open};
use tmds_models::wanted::{Refused, What, Wishes, make};
use tmds_models::{Document, Layer, Light, Reading, Thing, bounds, read, things};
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

fn wanted(name: &str, w: Wishes) -> Result<Thing, Refused> {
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
        let (m, c) = compare(&path, &t.shapes[0].model, &d.models[0]);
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
    let models: Vec<&RenderModel> = t.shapes.iter().map(|s| &s.model).collect();
    let parts = t.parts.iter().filter(|p| p.layer == Layer::Seen);
    let parts: Vec<_> = parts
        .filter_map(|p| Some((p.shape?, p.transform)))
        .collect();
    draw(r, &models, &parts, &look(t, camera), size)
}

fn draw_file(r: &mut Renderer, d: &Document, scene: &Scene, size: [u32; 2]) -> RgbaImage {
    let models: Vec<&RenderModel> = d.models.iter().collect();
    let parts = d.nodes.iter().filter(|n| n.layer == Layer::Seen);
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
        ("track", "sta/easy/0".to_owned(), ALL_OF_IT, [(300, 150); 2]),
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
fn every_block_with_its_other_shapes() {
    let (mut blocks, mut raised, mut simple) = (0, 0, 0);
    for env in Environment::ALL {
        for (id, piece) in &game().library.catalog.env(env).pieces {
            let name = format!("{}/0x{id:02x}", env.short_name());
            for is_raised in [false, true] {
                let mut w = Wishes {
                    raised: is_raised,
                    collision: true,
                    distance: true,
                    ..Wishes::default()
                };
                if is_raised && piece.raised_models(env).is_empty() {
                    assert!(matches!(wanted(&name, w), Err(Refused::Wish(_))), "{name}");
                    continue;
                }
                if let Err(e) = wanted(&name, w) {
                    assert!(matches!(e, Refused::Wish(_)), "{name}: {e}");
                    w.distance = false;
                }
                let t = of_the_game(&name, w);
                let d = read(&save(&t, Light::Game).bytes, Reading::Ours).expect("our own file");
                let layers: Vec<Layer> = d.nodes.iter().map(|n| n.layer).collect();
                let all = [Layer::Seen, Layer::Collision, Layer::Distance];
                assert_eq!(layers, all[..2 + usize::from(w.distance)], "{name}");
                let [seen, under, ..] = &d.nodes[..] else {
                    panic!("{name}: {} parts", d.nodes.len());
                };
                assert_eq!(seen.name, t.name);
                assert_eq!(under.name, format!("{} collision", t.name));
                for (n, role) in d.nodes.iter().zip(["block", "collision", "distance"]) {
                    let name = name.to_lowercase();
                    let note = (&n.note["role"], &n.note["block"], &n.note["turn"]);
                    assert!(note.0 == role && note.1 == name.as_str() && note.2 == 0);
                    assert_eq!(n.note["raised"].is_u64(), is_raised, "{name}");
                }
                // The others are where the block is.
                let of = |n: &tmds_models::Node| bounds(&d.models[n.model.expect("a model")]);
                let a = of(seen).expect("a size");
                for n in &d.nodes[1..] {
                    let b = of(n).expect("a size");
                    let meet = (0..3).all(|k| a.0[k] <= b.1[k] && b.0[k] <= a.1[k]);
                    assert!(meet, "{name}: {a:?} {b:?}");
                }
                raised += usize::from(is_raised);
                simple += usize::from(w.distance);
            }
            blocks += 1;
        }
    }
    println!("{blocks} blocks, {raised} above the ground, {simple} models for the distance");
    // As counted before (`track-pieces.md` 4.3); of balloons only the first of three pictures.
    assert_eq!((blocks, simple), (402, 361 + 234));
    let finish = of_the_game("sta/0x07", Wishes::default());
    assert_eq!(finish.parts[0].note["block"], "sta/0x07");
    let none = wanted("sta/0xff", Wishes::default());
    assert!(matches!(none, Err(Refused::NotFound(_))), "{none:?}");
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn cars_have_wheels_that_turn_around_their_middle() {
    for env in Environment::ALL {
        for (look, parts) in [("race", 9), ("others", 1), ("shop", 1), ("choose", 1)] {
            let name = format!("{}/16/{look}", env.name());
            let is_race = look == "race";
            let with_simple = Wishes {
                distance: true,
                ..Wishes::default()
            };
            let w = if is_race {
                with_simple
            } else {
                assert!(matches!(wanted(&name, with_simple), Err(Refused::Wish(_))));
                Wishes::default()
            };
            let t = of_the_game(&name, w);
            let d = read(&save(&t, Light::Game).bytes, Reading::Ours).expect("our own file");
            // Only the Stadium car has hubs. The simple car is one more.
            let hubs = if env == Environment::Stadium { 0 } else { 4 };
            let want = if is_race { parts - hubs + 1 } else { parts };
            assert_eq!(d.nodes.len(), want, "{name}");
            let root = if is_race { &d.note } else { &d.nodes[0].note };
            let car = format!("{}/16", env.name().to_ascii_lowercase());
            assert_eq!(
                (&root["role"], &root["look"]),
                (&"car".into(), &look.into())
            );
            assert_eq!(root["car"], car);
            let far = d.nodes.iter().filter(|n| n.layer == Layer::Distance);
            assert_eq!(far.count(), usize::from(is_race));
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

/// A track with everything there is of it.
const ALL_OF_IT: Wishes = Wishes {
    raised: false,
    distance: true,
    collision: true,
    landscape: true,
    time_of_day: None,
};

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_track_out_and_in_again() {
    for w in [Wishes::default(), ALL_OF_IT] {
        let mut most: [(usize, String); 3] = Default::default();
        let (mut slowest, mut objects, mut count) = (Duration::ZERO, 0, 0);
        for source in TrackSource::with_track_table() {
            let name = source.name();
            let begun = Instant::now();
            let t = of_the_game(&name, w);
            let file = save(&t, Light::Game);
            slowest = slowest.max(begun.elapsed());
            let d = read(&file.bytes, Reading::Ours).unwrap_or_else(|e| panic!("{name}: {e}"));
            check_track(&name, &t, &d, w.landscape);
            let sizes = [file.bytes.len(), d.nodes.len(), file.triangles];
            for (slot, n) in most.iter_mut().zip(sizes) {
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
}

fn check_track(name: &str, t: &Thing, d: &Document, has_landscape: bool) {
    assert_eq!(d.nodes.len(), t.parts.len(), "{name}");
    let track = game()
        .library
        .load(
            &game().vfs,
            &TrackSource::parse(name).expect(name),
            Default::default(),
        )
        .expect("a track");
    let time = track.table.time_of_day.name();
    let note = (&d.note["role"], &d.note["track"], &d.note["time_of_day"]);
    assert!(
        note.0 == "track" && note.1 == name && note.2 == time,
        "{note:?}"
    );
    // Its groups come behind what has none.
    for p in &t.parts {
        // One thing alone in a scene has that scene's name.
        let in_it = t.parts.iter().filter(|q| q.layer == p.layer).count();
        let same = |n: &&tmds_models::Node| {
            n.layer == p.layer && n.group == p.group && (in_it == 1 || n.name == p.name)
        };
        let n = d.nodes.iter().find(same);
        let n = n.unwrap_or_else(|| panic!("{name}: no {}", p.name));
        assert_eq!(n.model.is_some(), p.shape.is_some());
        assert_eq!(n.transform.translation, p.transform.translation);
        assert_eq!(n.note["role"], p.note["role"]);
        let turned = n.transform.rotation.iter().zip(&p.transform.rotation);
        let off = turned.flat_map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()));
        assert!(off.fold(0.0, f32::max) < 1e-3, "{name}: {}", p.name);
        // The game's own number for how a block is turned is what one sees of it.
        if p.note["role"] == "block" {
            let r = p.transform.rotation;
            let quarters = r[2][0].atan2(r[0][0]) / std::f32::consts::FRAC_PI_2;
            let quarters = (quarters.round() as i32).rem_euclid(4);
            assert_eq!(p.note["turn"], quarters, "{name}: {}", p.name);
        }
    }
    let has = |n: &str| d.nodes.iter().any(|x| x.name == n);
    assert_eq!((has("Sky"), has("Ground")), (has_landscape, has_landscape));
    let around = d.nodes.iter().filter(|n| n.group == "Surroundings");
    assert_eq!(around.count(), if has_landscape { 4 } else { 0 }, "{name}");
    assert_eq!(has("Start"), track.start.is_some(), "{name}");
    assert_eq!(has("Finish"), !track.placement.finish.is_empty(), "{name}");
    for k in 1..=track.placement.checkpoints.len() {
        assert!(has(&format!("Checkpoint {k}")), "{name}: {k}");
    }
    for n in d.nodes.iter().filter(|n| n.group == "Lines") {
        if n.note["line"] != "start" {
            let size = ["width_m", "height_m"].map(|k| n.note[k].as_f64().expect("a size"));
            assert!(
                size.iter().all(|s| (1.0..200.0).contains(s)),
                "{name}: {size:?}"
            );
        }
    }
    let blocks = d.nodes.iter().filter(|n| n.group == "Blocks").count();
    assert_eq!(blocks, track.placement.pieces.len(), "{name}");
}

/// Two shapes with one name would make the names useless, and a name must not say where a shape is used first.
#[test]
#[ignore = "needs TMDS_ROM"]
fn shapes_are_called_after_what_they_are() {
    for source in TrackSource::with_track_table() {
        let t = of_the_game(&source.name(), ALL_OF_IT);
        let mut names: Vec<&str> = t.shapes.iter().map(|s| s.name.as_str()).collect();
        names.sort_unstable();
        let all = names.len();
        names.dedup();
        assert_eq!(names.len(), all, "{}", source.name());
        for p in t.parts.iter().filter(|p| p.group == "Blocks") {
            let shape = &t.shapes[p.shape.expect("a shape")].name;
            let number = p.name.strip_prefix(shape.as_str()).map(str::trim);
            assert!(
                number.is_some_and(|n| n.parse::<u32>().is_ok()),
                "{} {shape}",
                p.name
            );
        }
    }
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
        let name = source.name().replace('/', "_");
        for (folder, w) in [("tracks", Wishes::default()), ("whole_tracks", ALL_OF_IT)] {
            let t = of_the_game(&source.name(), w);
            std::fs::create_dir_all(dir.join(folder)).expect("a folder");
            put(format!("{folder}/{name}.glb"), &save(&t, Light::Game).bytes);
        }
    }
}

/// A file of ours as Blender leaves it without *Custom Properties*: all notes are gone.
fn without_notes(file: &[u8]) -> Vec<u8> {
    fn bare(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(o) => {
                o.remove("extras");
                o.values_mut().for_each(bare);
            }
            serde_json::Value::Array(l) => l.iter_mut().for_each(bare),
            _ => {}
        }
    }
    with_description(file, bare)
}

fn with_description(file: &[u8], change: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let long = u32::from_le_bytes(file[12..16].try_into().expect("four")) as usize;
    let mut d = serde_json::from_slice(&file[20..20 + long]).expect("a description");
    change(&mut d);
    let mut text = d.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let rest = &file[20 + long..];
    let mut out = file[..8].to_vec();
    out.extend(((20 + text.len() + rest.len()) as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend(rest);
    out
}

/// Without our notes a block is known by its name. One word alone is not enough: a stranger's town has a finish, too.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_name_alone_makes_no_original() {
    let g = game();
    let wall = |object: &str, material: &str| {
        let model = RenderModel {
            meshes: vec![Mesh {
                primitives: vec![tr::Primitive {
                    kind: tr::PrimitiveKind::Triangles,
                    vertices: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
                        .map(|position| Vertex {
                            position,
                            ..Vertex::default()
                        })
                        .to_vec(),
                }],
                ..Mesh::default()
            }],
            materials: vec![tr::Material {
                name: material.into(),
                light_mask: 0,
                ..tr::Material::default()
            }],
            textures: Vec::new(),
        };
        let t = Thing::of_model(object.into(), model, Preset::Neutral);
        without_notes(&save(&t, Light::Game).bytes)
    };
    let find = |bytes: &[u8]| {
        let o = open(bytes, &Opening::default()).expect("a file");
        o.subject_by_name(&whole_game(g, &|p| read_file(g, p)))
    };
    assert_eq!(find(&wall("FinishDonut", "Bricks")), ByName::No);
    assert_eq!(find(&wall("My house", "StadiumRoad")), ByName::No);
    // As Blender leaves the finish, and with another name for the object: the shape has kept its own.
    let finish = of_the_game("sta/0x07", Wishes::default());
    let bare = without_notes(&save(&finish, Light::Game).bytes);
    let is_it = |found: ByName| {
        matches!(
            found,
            ByName::One(Subject::Block {
                environment: Environment::Stadium,
                id: 7,
                ..
            })
        )
    };
    assert!(is_it(find(&bare)));
    assert!(is_it(find(&wall("FinishDonut.001", "StadiumRoad"))));
    let car = of_the_game("rally/3", Wishes::default());
    let bare = without_notes(&save(&car, Light::Game).bytes);
    assert!(
        matches!(find(&bare), ByName::One(Subject::Car { skin: 2, .. })),
        "{:?}",
        find(&bare)
    );
}

fn read_file(g: &Game, path: &str) -> Option<Vec<u8>> {
    g.vfs.read_path(path).ok().map(|b| b.into_owned())
}

fn whole_game<'a>(g: &'a Game, read: things::Read<'a>) -> tmds_models::open::Game<'a> {
    static COLOURS: OnceLock<[RaceConfig; 3]> = OnceLock::new();
    let colours = COLOURS.get_or_init(|| {
        tmds_models::race_colours(&|p| read_file(g, p)).expect("the race's colours")
    });
    tmds_models::open::Game {
        catalog: &g.library.catalog,
        cars: &g.cars,
        colours,
        read,
    }
}

/// Every block of the game, as Blender leaves it, is found and has nothing different: with our notes by them, else by its names. In whatever light it was saved,
/// and from wherever one looked: from the side, and from straight above.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_block_is_compared_with_itself() {
    let g = game();
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let (mut blocks, mut shared, mut unknown) = (0, 0, 0);
    let begun = Instant::now();
    for environment in Environment::ALL {
        for (id, piece) in &g.library.catalog.env(environment).pieces {
            let name = format!("{}/0x{id:02x}", environment.short_name().to_lowercase());
            if piece.ground_model(environment).is_none() {
                continue;
            }
            let sideways = [
                30.0 + f32::from(*id),
                9.0 + f32::from(*id) / 4.0,
                80.0 - f32::from(*id),
            ];
            // As far up as the app's view goes.
            let (sin, cos) = 1.55f32.sin_cos();
            let above = [50.0 * cos * 0.6, 50.0 * sin, 50.0 * cos * 0.8];
            let race = Preset::Race(all.colours[environment.index()]);
            for (light, eye) in [(race, sideways), (race, above), (Preset::Neutral, sideways)] {
                // With all that a file can have: the simple model for the distance has materials of the same names, and other light in them.
                let look = |all: bool| things::BlockLook {
                    raised: None,
                    distance: all,
                    collision: all,
                };
                let make = |all: bool| {
                    let at = ModelTransform {
                        translation: g
                            .library
                            .catalog
                            .model_offset(piece, 0)
                            .map(|v| v as f32 / 4096.0),
                        ..ModelTransform::default()
                    };
                    things::block(
                        (environment, *id),
                        look(all),
                        at,
                        light,
                        &g.library.catalog,
                        &read,
                    )
                };
                let Ok(t) = make(true).or_else(|_| make(false)) else {
                    panic!("{name}");
                };
                let from = Camera {
                    eye,
                    target: [0.0; 3],
                    ..Camera::default()
                };
                let file = t.write(Light::Game, from).expect("saved").bytes;
                let what = format!("{name}, {eye:?}, neutral: {}", light == Preset::Neutral);
                let o = open(&saved_by_another(&file), &Opening::default()).expect("a file");
                let subject = o.subject().expect("its notes");
                let told = told(&all, &subject, &o);
                assert_eq!(told, Default::default(), "{what}");
                if eye == above {
                    continue;
                }
                let o = open(&without_notes(&file), &Opening::default()).expect("a file");
                match o.subject_by_name(&all) {
                    ByName::One(s) => {
                        let told = self::told(&all, &s, &o);
                        assert_eq!(told.different, Vec::<String>::new(), "{what}, by its name");
                        unknown += usize::from(told.maybe_painted);
                    }
                    ByName::Several(n) => {
                        assert!(n > 1);
                        shared += 1;
                    }
                    ByName::No => panic!("{what}: {:?}", o.names()),
                }
            }
            blocks += 1;
        }
    }
    println!(
        "{blocks} blocks; of twice as many without notes {shared} have a model that others have, too, and {unknown} have light that nobody can tell from paint; {:?}",
        begun.elapsed()
    );
    assert!(blocks > 250);
}

fn told(
    game: &tmds_models::open::Game<'_>,
    subject: &Subject,
    o: &tmds_models::open::Opened,
) -> tmds_models::open::Told {
    tmds_models::open::compare(&|light| subject.as_saved(game, light), o)
}

/// Every block of the game, on the ground and above it, as another program leaves it, and then for the DS: the corners that the game has, to 1/4096 m, its materials
/// and its pictures, and as many polygons. Prints where that is another number.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_block_for_the_ds() {
    let g = game();
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let begun = Instant::now();
    let (mut blocks, mut far, mut more, mut fewer) = (0, 0, 0, 0);
    let (mut sum, mut sum_there) = (0, 0);
    let mut worst = (0.0, String::new());
    let mut own_names = std::collections::BTreeSet::new();
    for environment in Environment::ALL {
        for (id, piece) in &g.library.catalog.env(environment).pieces {
            let ground = piece.ground_model(environment).map(|_| None);
            let raised = (0..piece.raised_models(environment).len()).map(Some);
            for raised in ground.into_iter().chain(raised) {
                let what = format!("{} 0x{id:02x} {raised:?}", environment.short_name());
                // Turned, and turned back.
                let subject = Subject::Block {
                    environment,
                    id: *id,
                    turn: (*id % 4),
                    raised,
                };
                let t = subject.as_saved(&all, "race").expect("a block");
                let file = save(&t, Light::Game).bytes;
                let o = open(&saved_by_another(&file), &Opening::default()).expect("a file");
                let l = for_the_ds(&o, &subject, &all, OwnPictures::default());
                let l = l.unwrap_or_else(|e| panic!("{what}: {e}"));

                let original = Subject::Block {
                    environment,
                    id: *id,
                    turn: 0,
                    raised,
                };
                let original = original.as_saved(&all, "race").expect("a block");
                let offset = g.library.catalog.model_offset(piece, 0);
                for (layer, model) in [
                    (Layer::Seen, Some(&l.near)),
                    (Layer::Distance, l.far.as_ref()),
                ] {
                    let mut polygons = 0;
                    let mut places = std::collections::BTreeSet::new();
                    for p in original.parts.iter().filter(|p| p.layer == layer) {
                        let Some(s) = p.shape.map(|s| &original.shapes[s].model) else {
                            continue;
                        };
                        for m in &s.meshes {
                            if s.materials[m.material].alpha == 0 {
                                continue;
                            }
                            for p in &m.primitives {
                                polygons += tr::formula::polygon_count(p.kind, p.vertices.len());
                            }
                            for v in triangles(m).iter().flatten() {
                                places.insert(v.position.map(|v| (v * 4096.0).round() as i32));
                            }
                        }
                    }
                    let Some(model) = model else {
                        assert_eq!(polygons, 0, "{what}: {layer:?}");
                        continue;
                    };
                    far += usize::from(layer == Layer::Distance);
                    let now = model.polygons();
                    (sum, sum_there) = (sum + now, sum_there + polygons);
                    more += usize::from(now > polygons);
                    fewer += usize::from(now < polygons);
                    let worse = now as f64 / polygons as f64;
                    if worse > worst.0 {
                        worst = (worse, format!("{what} {layer:?}: {now} for {polygons}"));
                    }
                    let corners = model.materials.iter().flat_map(|m| &m.polygons).flatten();
                    let near = |p: [i32; 3]| {
                        let mut box_ = places
                            .range([p[0] - 2, i32::MIN, i32::MIN]..=[p[0] + 2, i32::MAX, i32::MAX]);
                        box_.any(|q| (0..3).all(|k| p[k].abs_diff(q[k]) <= 2))
                    };
                    for c in corners {
                        assert!(near(c.at), "{what} {layer:?}: {:?} ({offset:?})", c.at);
                    }
                    for m in &model.materials {
                        assert!(
                            m.is_the_games || layer == Layer::Distance,
                            "{what} {layer:?}: {}",
                            m.name
                        );
                        own_names.extend((!m.is_the_games).then(|| m.name.clone()));
                    }
                    for p in &model.pictures {
                        assert!(
                            matches!(p, DsPicture::Game { name, .. } if !name.starts_with("own_")),
                            "{what} {layer:?}: {p:?}"
                        );
                    }
                }
                blocks += 1;
            }
        }
    }
    println!(
        "SAY {blocks} blocks, {far} simple models; {sum} polygons, the game has {sum_there}: more in {more}, fewer in {fewer}; new names {own_names:?}; {:?}",
        begun.elapsed()
    );
    println!("SAY the most more: {}", worst.1);
    assert!(blocks > 600 && far > 500);
    assert_eq!(own_names.len(), 0);
    assert!(sum * 100 <= sum_there * 102 && sum * 100 >= sum_there * 98);
    assert!(worst.0 < 2.0, "{}", worst.1);
}

/// A whole track that Blender has saved again is no block, whatever is in it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_is_not_taken_for_a_block() {
    let g = game();
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let t = of_the_game("sta/easy/0", Wishes::default());
    let file = save(&t, Light::Game).bytes;
    for bytes in [saved_by_another(&file), without_notes(&file)] {
        let o = open(&bytes, &Opening::default()).expect("a file");
        assert_eq!(o.subject(), None);
        assert_eq!(o.subject_by_name(&all), ByName::No);
    }
}

/// Files that a published version has saved say neither from where nor in which light: whether somebody has painted them can't be told, and nobody claims it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_file_of_the_first_version_can_only_be_told_so_far() {
    let g = game();
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let t = of_the_game("sta/0x07", Wishes::default());
    let first = with_description(&saved_by_another(&save(&t, Light::Game).bytes), |d| {
        for m in d["materials"].as_array_mut().into_iter().flatten() {
            let note = m["extras"]["tmds"].as_object_mut().expect("a note");
            note.remove("seen_from");
            note.remove("lit_as");
        }
    });
    let o = open(&first, &Opening::default()).expect("a file");
    let told = told(&all, &o.subject().expect("its notes"), &o);
    assert_eq!(told.different, Vec::<String>::new());
    assert!(told.maybe_painted && told.painted.is_empty());
}

/// The notes at objects and materials stay, those at shapes go, and it is another program.
fn saved_by_another(file: &[u8]) -> Vec<u8> {
    with_description(file, |d| {
        d["asset"]["generator"] = "another program".into();
        for m in d["meshes"].as_array_mut().into_iter().flatten() {
            for p in m["primitives"].as_array_mut().into_iter().flatten() {
                p.as_object_mut().expect("an object").remove("extras");
            }
        }
    })
}
