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
use tmds_core::nsbmd::Nsbmd;
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_models::adapter::model_kind;
use tmds_models::open::{
    ByName, DsLight, DsModel, DsPicture, LOOK_WRITER, LookAt, Opening, OwnPictures, Subject,
    block_looks, for_the_ds, game_look, open,
};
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

/// Polygons of a material: each corner's place in 1/4096 m, its direction or colour, and where it is on its picture in 1/16 pixel.
type Polygons = BTreeMap<String, Vec<Vec<([i32; 3], DsLight, [i32; 2])>>>;

/// Each beginning with its least corner, and all in one order.
fn in_order(mut all: Polygons) -> Polygons {
    for list in all.values_mut() {
        for p in list.iter_mut() {
            let least = (0..p.len()).min_by_key(|&k| (p[k].0, p[k].2)).unwrap_or(0);
            p.rotate_left(least);
        }
        let key = |p: &Vec<([i32; 3], DsLight, [i32; 2])>| -> Vec<([i32; 3], [i32; 2])> {
            p.iter().map(|c| (c.0, c.2)).collect()
        };
        list.sort_by_cached_key(key);
    }
    all
}

fn read_back(m: &RenderModel) -> Polygons {
    let mut out = Polygons::new();
    for mesh in &m.meshes {
        let has_place = m.materials[mesh.material]
            .texture
            .as_ref()
            .is_some_and(|t| !t.envmap);
        let list = out
            .entry(m.materials[mesh.material].name.clone())
            .or_default();
        for p in &mesh.primitives {
            for q in polygon_iter(p.kind, p.vertices.len()) {
                let corners = q.indices().iter().map(|&i| {
                    let v = &p.vertices[i];
                    let [x, y, z, _] = transform_point(v.position, &mesh.matrix);
                    let light = match (v.lit, v.normal, v.color) {
                        (true, Some(n), _) => {
                            DsLight::Normal(n.map(|v| (v * 512.0).round() as i16))
                        }
                        (_, _, Some(c)) => DsLight::Colour(c),
                        _ => DsLight::Material,
                    };
                    let on = v.texcoord.filter(|_| has_place).unwrap_or_default();
                    (
                        [x, y, z].map(|v| (v * 4096.0).round() as i32),
                        light,
                        on.map(|v| (v * 16.0).round() as i32),
                    )
                });
                list.push(corners.collect());
            }
        }
    }
    in_order(out)
}

/// `scale`: the file counts in steps of so many 1/4096 m.
fn handed_over(m: &DsModel, scale: i32) -> Polygons {
    let step = |v: i32| (f64::from(v) / f64::from(scale)).round() as i32 * scale;
    let mut out = Polygons::new();
    for m in &m.materials {
        let has_place = m.picture.is_some() && !m.reflects;
        let list = out.entry(m.name.clone()).or_default();
        for p in &m.polygons {
            let on = |c: [i32; 2]| if has_place { c } else { [0; 2] };
            list.push(
                p.iter()
                    .map(|c| (c.at.map(step), c.light, on(c.on)))
                    .collect(),
            );
        }
    }
    in_order(out)
}

/// **All of the game's blocks, on the ground and above it, near and in the distance, written anew** out of a `.glb` that another program has saved: our own reader has
/// the same polygons, colours and pictures back, the picture is the original's, and there are not more corners than the game has. Prints how near that is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_look_is_written_and_read_again() {
    let g = game();
    let Some(shared) = common::gpu("every_look_is_written_and_read_again") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let begun = Instant::now();
    let (mut looks, mut same, mut near_enough) = ([0; 2], 0, 0);
    // Polygons, corners and bytes: ours and the game's.
    let mut sums = [[[0usize; 2]; 3]; 2];
    let mut worst: Vec<(usize, usize, String)> = Vec::new();
    let (mut missing, mut writing) = (0, Duration::ZERO);
    let mut empty = 0;
    let mut most_corners = (0.0, String::new());
    for environment in Environment::ALL {
        for (id, piece) in &g.library.catalog.env(environment).pieces {
            for raised in [false, true] {
                let has = match raised {
                    false => piece.ground_model(environment).is_some(),
                    true => !piece.raised_models(environment).is_empty(),
                };
                if !has {
                    continue;
                }
                let subject = Subject::Block {
                    environment,
                    id: *id,
                    turn: *id % 4,
                    raised: raised.then_some(0),
                };
                let t = subject.as_saved(&all, "race").expect("a block");
                let file = saved_by_another(&save(&t, Light::Game).bytes);
                for far in [false, true] {
                    let what = format!(
                        "{} 0x{id:02x} raised {raised} far {far}",
                        environment.short_name()
                    );
                    let at = LookAt {
                        environment,
                        id: *id,
                        raised,
                        far,
                    };
                    let own = OwnPictures::default();
                    let start = Instant::now();
                    let l =
                        game_look(&file, at, &all, own).unwrap_or_else(|e| panic!("{what}: {e}"));
                    writing += start.elapsed();
                    if id.is_multiple_of(10) {
                        let again = game_look(&file, at, &all, own).expect("once more");
                        assert!(l == again, "{what}: always the same bytes");
                    }
                    let Some(path) = l.replaces.first() else {
                        assert!(far, "{what}: nothing to replace");
                        continue;
                    };
                    assert_eq!(
                        l.replaces.len(),
                        if raised {
                            piece.raised_models(environment).len()
                        } else {
                            1
                        }
                    );

                    // --- the form
                    let old = read(path).expect("the game's file");
                    let (ours, theirs) = (
                        Nsbmd::parse(&l.bytes).expect("ours"),
                        Nsbmd::parse(&old).expect("the game's"),
                    );
                    let account = ours.accounting();
                    assert!(account.is_complete(), "{what}: {:?}", account.issues);
                    let m = ours.model().expect("a model");
                    let dicts = [
                        &m.node_dict,
                        &m.materials.dict,
                        &m.materials.tex_to_mat_dict,
                        &m.materials.pltt_to_mat_dict,
                        &m.shapes.dict,
                    ];
                    assert!(dicts.iter().all(|d| d.tree_misses().is_empty()), "{what}");
                    assert!(ours.tex0.is_none(), "{what}: nothing is new");
                    let their_model = theirs.model().expect("a model");
                    assert_eq!(m.name, their_model.name);
                    let corners = |f: &Nsbmd| -> usize {
                        let m = f.model().expect("a model");
                        let all = (0..m.shapes.shapes.len())
                            .map(|s| m.shape_primitives(f, s as u8).expect("a shape"));
                        all.flat_map(|p| p.primitives)
                            .map(|p| p.vertices.len())
                            .sum()
                    };
                    let sent = corners(&ours);
                    assert_eq!(sent, l.corners, "{what}");
                    let polygons =
                        |f: &Nsbmd| usize::from(f.model().expect("a model").info.num_polygon);
                    assert_eq!(polygons(&ours), l.polygons, "{what}");
                    let k = usize::from(far);
                    for (sum, both) in sums[k].iter_mut().zip([
                        [l.polygons, polygons(&theirs)],
                        [sent, corners(&theirs)],
                        [l.bytes.len(), old.len()],
                    ]) {
                        (0..2).for_each(|i| sum[i] += both[i]);
                    }
                    let more = sent as f64 / corners(&theirs) as f64;
                    if more > most_corners.0 {
                        most_corners = (more, format!("{what}: {sent} for {}", corners(&theirs)));
                    }
                    // The box is the game's: its corner, its size.
                    let reach = |f: &Nsbmd| -> Vec<f64> {
                        let i = &f.model().expect("a model").info;
                        let s = f64::from(i.box_pos_scale) / 4096.0 / 4096.0;
                        let all = i.box_xyz.iter().chain(&i.box_whd);
                        all.map(|v| f64::from(*v) * s).collect()
                    };
                    // Five of the game's have what is in them moved, and the box not. Ours is around what is seen.
                    if their_model.nodes[0].trans.is_none() {
                        let mut both = reach(&ours).into_iter().zip(reach(&theirs));
                        assert!(
                            both.all(|(a, b)| (a - b).abs() < 0.05),
                            "{what}: the box {:?}, the game's {:?}",
                            reach(&ours),
                            reach(&theirs)
                        );
                    }

                    // --- what our reader makes of it
                    let spec = tmds_models::Spec {
                        path: path.clone(),
                        usage: tmds_models::Use::Model,
                    };
                    let colours = (all.colours[environment.index()], Rgb5::default());
                    let of = |bytes: Option<&[u8]>| {
                        let read = |p: &str| match bytes {
                            Some(b) if p == path => Some(b.to_vec()),
                            _ => read_file(g, p),
                        };
                        let made = tmds_models::Converter::default().convert(colours, &spec, &read);
                        let made = made.unwrap_or_else(|e| panic!("{what}: {e}"));
                        (made.model, made.problems)
                    };
                    let ((new, now), (original, before)) = (of(Some(&l.bytes)), of(None));
                    // Every material that is seen, with all three lamps of a start. Two simple models have a shape without any area.
                    let has_area = |t: &[Vertex; 3]| {
                        let [a, b, c] = t.map(|v| v.position);
                        tr::math::cross(tr::math::sub(b, a), tr::math::sub(c, a)) != [0.0; 3]
                    };
                    for mesh in &original.meshes {
                        let name = &original.materials[mesh.material].name;
                        let is_there = new.materials.iter().any(|m| m.name == *name);
                        assert!(
                            is_there || !triangles(mesh).iter().any(has_area),
                            "{what}: {name}"
                        );
                        empty += usize::from(!is_there);
                    }
                    // One of the Desert's signs has a picture that is nowhere in the game. Ours does not name it, and is drawn without one as well.
                    assert_eq!(now, Vec::<String>::new(), "{what}");
                    missing += before.len();
                    let o = open(&file, &Opening::default()).expect("a file");
                    let handed = for_the_ds(&o, &subject, &all, own).expect("a look");
                    let want = if far {
                        handed.far.as_ref().expect("one")
                    } else {
                        &handed.near
                    };
                    let want = handed_over(want, m.info.pos_scale / 4096);
                    let mut got = read_back(&new);
                    // A saved start has only one of its lamps.
                    got.retain(|name, _| {
                        want.contains_key(name)
                            || !["StartAmber", "StartGreen"].contains(&name.as_str())
                    });
                    assert_eq!(
                        got.keys().collect::<Vec<_>>(),
                        want.keys().collect::<Vec<_>>(),
                        "{what}"
                    );
                    for (name, polygons) in &want {
                        assert!(
                            &got[name] == polygons,
                            "{what}, {name}: other polygons came back"
                        );
                    }

                    // --- the picture
                    let (lo, hi) = bounds(&original).expect("a size");
                    let middle: [f32; 3] = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
                    let far_off = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f32>().sqrt();
                    let camera = Camera {
                        eye: std::array::from_fn(|k| middle[k] + [0.7, 0.55, 0.9][k] * far_off),
                        target: middle,
                        near: 0.5,
                        far: 4000.0,
                        ..Camera::default()
                    };
                    let at = [(0, ModelTransform::default())];
                    let mut shoot =
                        |m: &RenderModel| draw(&mut r, &[m], &at, &look(&t, camera), SIZE);
                    let (a, b) = (shoot(&original), shoot(&new));
                    assert!(!a.is_uniform(), "{what}");
                    let (n, clearly) = differ(&a, &b);
                    same += usize::from(n == 0);
                    near_enough += usize::from(clearly < 60);
                    worst.push((clearly, n, what));
                    looks[k] += 1;
                }
            }
        }
    }
    worst.sort();
    let each = writing / (looks[0] + looks[1]) as u32;
    println!(
        "SAY {looks:?} looks, near and far, in {:?}, {each:?} for each; {missing} pictures that the game has not",
        begun.elapsed()
    );
    for (k, name) in ["near", "far"].iter().enumerate() {
        let [p, c, b] = sums[k];
        println!(
            "SAY {name}: polygons {} (the game {}), corners {} ({}), bytes {} ({})",
            p[0], p[1], c[0], c[1], b[0], b[1]
        );
    }
    println!(
        "SAY the most more corners: {:.2}, {}",
        most_corners.0, most_corners.1
    );
    let half = &worst[worst.len() / 2];
    println!(
        "SAY pictures of {} x {}: {same} are the same to the pixel, {near_enough} differ clearly at less than 60; half have {} or fewer",
        SIZE[0], SIZE[1], half.0
    );
    let (clearly, n, what) = worst.last().expect("some");
    println!("SAY at most: {what}: {n} pixels differ, {clearly} clearly");
    assert!(looks[0] > 600 && looks[1] > 580, "{looks:?}");
    println!("SAY {empty} shapes with nothing to see are left out");
    assert!(empty < 6, "{empty}");
    // Where one differs, squares whose picture lies unevenly are divided along the other side here. The DS does not divide them.
    assert!(same > 880 && *clearly < 9_000, "{same}, {clearly}");
    for [_, [ours, games], _] in sums {
        assert!(ours <= games, "corners: {ours}, and the game has {games}");
    }
    assert!(most_corners.0 < 1.4, "{most_corners:?}");
}

/// What somebody does with a block, as the game gets it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_changed_look_is_written() {
    let g = game();
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let own = OwnPictures::default();
    let sta = Environment::Stadium;
    let look = |file: &[u8], id: u8, far: bool| {
        let at = LookAt {
            environment: sta,
            id,
            raised: false,
            far,
        };
        game_look(file, at, &all, own).unwrap_or_else(|e| panic!("0x{id:02x}: {e}"))
    };
    let saved = |id: u8, turn: u8| {
        let s = Subject::Block {
            environment: sta,
            id,
            turn,
            raised: None,
        };
        let t = s.as_saved(&all, "race").expect("a block");
        saved_by_another(&save(&t, Light::Game).bytes)
    };

    // One colour over the road: a picture of its own, with the game's beside it by their names, and the same one in the distance, where nobody has touched anything.
    let finish = saved(0x07, 0);
    let red = with_description(&finish, |d| {
        let near = |n: &serde_json::Value| n["extras"]["tmds"]["role"] == "block";
        let nodes = d["nodes"].as_array().expect("nodes");
        let mesh = nodes
            .iter()
            .find(|n| near(n) && n.get("mesh").is_some())
            .expect("the block");
        let mesh = mesh["mesh"].as_u64().expect("a shape") as usize;
        let used: Vec<usize> = d["meshes"][mesh]["primitives"]
            .as_array()
            .expect("pieces")
            .iter()
            .map(|p| p["material"].as_u64().expect("one") as usize)
            .collect();
        let names: Vec<String> = used
            .iter()
            .map(|m| {
                d["materials"][*m]["name"]
                    .as_str()
                    .expect("a name")
                    .to_owned()
            })
            .collect();
        let road = names
            .iter()
            .position(|n| n == "start_track")
            .unwrap_or_else(|| panic!("{names:?}"));
        // Of its own: the simple model has the same one in our file, and a copy of it in Blender's.
        let mut m = d["materials"][used[road]].clone();
        m["pbrMetallicRoughness"]["baseColorFactor"] = serde_json::json!([1, 0, 0, 1]);
        let all = d["materials"].as_array_mut().expect("materials");
        all.push(m);
        let new = all.len() - 1;
        d["meshes"][mesh]["primitives"][road]["material"] = new.into();
    });
    let (near, far) = (look(&red, 0x07, false), look(&red, 0x07, true));
    let mut own_names = Vec::new();
    for l in [&near, &far] {
        let f = Nsbmd::parse(&l.bytes).expect("a file");
        let t = f.tex0.as_ref().expect("a picture of its own");
        let m = &f.model().expect("a model").materials;
        // The game takes them by their number, so both lists are in one order.
        let names: Vec<_> = t.textures.iter().map(|t| t.name).collect();
        assert_eq!(names, m.tex_to_mat_dict.names);
        assert!(t.tex_dict.tree_misses().is_empty() && t.pltt_dict.tree_misses().is_empty());
        let own: Vec<String> = names
            .iter()
            .map(|n| n.to_text())
            .filter(|n| n.starts_with("own_"))
            .collect();
        assert_eq!(own.len(), 1, "{names:?}");
        assert!(names.len() > 3);
        // The game's have next to nothing here.
        assert!(
            l.picture_bytes > 0 && l.picture_bytes <= 64 * 64 / 2,
            "{}",
            l.picture_bytes
        );
        assert!(l.bytes.len() < 30_000, "{}", l.bytes.len());
        own_names.push(own);
    }
    assert_eq!(own_names[0], own_names[1]);
    assert!(
        far.said
            .iter()
            .any(|t| t.contains("Your new pictures are in the simple model")),
        "{:?}",
        far.said
    );
    assert!(
        near.said
            .iter()
            .any(|t| t.contains("these colours are in pictures now: start_track")),
        "{:?}",
        near.said
    );

    // Without a simple model all of it is there from afar, and that is said.
    let bare = with_description(&finish, |d| {
        for n in d["nodes"].as_array_mut().into_iter().flatten() {
            if n["extras"]["tmds"]["role"] == "distance" {
                n.as_object_mut().expect("an object").remove("mesh");
            }
        }
    });
    let l = look(&bare, 0x07, true);
    assert_eq!(l.polygons, look(&finish, 0x07, false).polygons);
    assert!(l.replaces[0].ends_with("_low.nsbmd"));
    assert!(
        l.said
            .iter()
            .any(|t| t.contains("so all of it is shown there")),
        "{:?}",
        l.said
    );

    // A block of several cells takes the place of a smaller one, and stands in the same first cell, however it was turned when it was saved.
    let catalog = &g.library.catalog;
    let pieces = &catalog.env(sta).pieces;
    let offset = |id: &u8, turn| catalog.model_offset(&pieces[id], turn);
    let large = pieces
        .keys()
        .find(|id| offset(id, 1) != [0; 3] && pieces[id].ground_model(sta).is_some());
    let large = *large.expect("one with more cells than one");
    let mine: Vec<_> = (0..4)
        .map(|turn| look(&saved(large, turn), 0x02, false))
        .collect();
    assert!(mine.iter().all(|l| l.bytes == mine[0].bytes), "turned back");
    let reach = |l: &tmds_models::open::GameLook| {
        let f = Nsbmd::parse(&l.bytes).expect("a file");
        let i = &f.model().expect("a model").info;
        i.box_xyz
            .map(|v| i64::from(v) * i64::from(i.box_pos_scale) / 4096)
    };
    let (here, there) = (
        reach(&mine[0]),
        reach(&look(&saved(large, 0), large, false)),
    );
    for k in 0..3 {
        let by = i64::from(offset(&large, 0)[k] - offset(&0x02, 0)[k]);
        assert!(
            (here[k] - there[k] - by).abs() < 64,
            "{k}: {here:?} {there:?} {by}"
        );
    }

    // What is too much is refused.
    let many = with_description(&finish, |d| {
        for i in 0..20 {
            let mut n = d["nodes"]
                .as_array()
                .expect("nodes")
                .iter()
                .find(|n| n.get("mesh").is_some())
                .expect("one")
                .clone();
            n["translation"] = serde_json::json!([i, i, i]);
            let all = d["nodes"].as_array_mut().expect("nodes");
            all.push(n);
            let new = all.len() - 1;
            d["scenes"][0]["nodes"]
                .as_array_mut()
                .expect("a scene")
                .push(new.into());
        }
    });
    let at = LookAt {
        environment: sta,
        id: 0x07,
        raised: false,
        far: false,
    };
    let e = game_look(&many, at, &all, own).expect_err("too much");
    assert!(e.contains("more than 2048 triangles or squares"), "{e}");
    let e = game_look(&finish, LookAt { id: 0xfe, ..at }, &all, own).expect_err("no such block");
    assert!(e.contains("no such block"), "{e}");
}

/// The looks of a block's file. A ready one is taken only from a newer writer, and only if it is a file of the game's form.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_blocks_looks_are_made() {
    use tmds_core::blocks::{BlockFile, BlockId, Look, OwnBlock, Part};
    let g = game();
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let saved = |environment, id: u8, raised: bool| {
        let s = Subject::Block {
            environment,
            id,
            turn: 0,
            raised: raised.then_some(0),
        };
        save(&s.as_saved(&all, "race").expect("a block"), Light::Game).bytes
    };
    let file = |environment, id: u8, looks: [[Option<&[u8]>; 2]; 2]| {
        let part = |[near, far]: [Option<&[u8]>; 2]| Part {
            shape: None,
            look: near.map(Look::new),
            far: far.map(Look::new),
        };
        let block = OwnBlock {
            environment,
            stands_for: id,
            ground: part(looks[0]),
            raised: part(looks[1]),
        };
        BlockFile::new(block, BlockId([1; 8]), "Mine", [1; 3])
    };
    let sta = Environment::Stadium;
    let (straight, finish) = (saved(sta, 0x02, false), saved(sta, 0x07, false));
    let which = |f: &BlockFile| -> Vec<(bool, bool)> {
        let all = block_looks(f, &all).expect("made");
        all.iter().map(|l| (l.raised, l.far)).collect()
    };
    let near = file(sta, 0x02, [[Some(&straight), None], [None; 2]]);
    assert_eq!(which(&near), [(false, false), (false, true)]);
    let far = file(sta, 0x02, [[None; 2], [None, Some(&straight)]]);
    assert_eq!(which(&far), [(true, true)]);
    assert_eq!(which(&file(sta, 0x02, [[None; 2]; 2])), []);

    // A file for the distance alone needs no mark in it.
    let bare = with_description(&finish, |d| {
        for n in d["nodes"].as_array_mut().into_iter().flatten() {
            if n["extras"]["tmds"]["role"] == "distance" {
                n.as_object_mut().expect("an object").remove("mesh");
            }
        }
    });
    let says = |f: &BlockFile| {
        let all = block_looks(f, &all).expect("made");
        all.iter().any(|l| {
            l.said
                .iter()
                .any(|s| s.contains("so all of it is shown there"))
        })
    };
    assert!(says(&file(sta, 0x07, [[Some(&bare), None], [None; 2]])));
    assert!(!says(&file(
        sta,
        0x07,
        [[Some(&bare), Some(&bare)], [None; 2]]
    )));

    // Whose ready one counts.
    let made = block_looks(&near, &all).expect("made");
    let other: std::sync::Arc<[u8]> =
        block_looks(&file(sta, 0x07, [[Some(&finish), None], [None; 2]]), &all).expect("made")[0]
            .bytes
            .clone();
    let with = |writer: u32, bytes: &std::sync::Arc<[u8]>| {
        let mut f = near.clone();
        f.set_ready_look(false, false, writer, bytes.clone());
        block_looks(&f, &all).expect("made")
    };
    assert_eq!(with(LOOK_WRITER, &other), made, "nobody has to believe it");
    let newer = with(LOOK_WRITER + 1, &other);
    assert!(newer[0].bytes == other && newer[0].writer == LOOK_WRITER + 1);
    assert_eq!(newer[1], made[1]);
    let broken: std::sync::Arc<[u8]> = other[..other.len() - 9].into();
    assert_eq!(with(LOOK_WRITER + 1, &broken), made);

    // The Desert's raised multilap block has an amber lamp that is not in a file: that is the game's.
    let des = Environment::Desert;
    let mut with_lamps = Vec::new();
    for id in g.library.catalog.env(des).pieces.keys() {
        let piece = &g.library.catalog.env(des).pieces[id];
        if piece.has_one_shape() {
            continue;
        }
        let f = file(des, *id, [[None; 2], [Some(&straight), None]]);
        let l = block_looks(&f, &all).expect("made");
        if l.iter().any(|l| l.has_the_games_lamps) {
            with_lamps.push(*id);
        }
    }
    println!("SAY lamps: {with_lamps:02x?}");
    assert_eq!(with_lamps.len(), 1);

    let e = block_looks(&file(sta, 0x02, [[None; 2], [Some(b"glTF"), None]]), &all);
    let e = e.expect_err("no file");
    assert!(e.raised && !e.far && !e.why.is_empty(), "{e:?}");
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

/// How far the game's own looks are from its own shapes: what is said about a block of one's own is worth something only if few of these have it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_games_blocks_beside_themselves() {
    use tmds_core::blocks::seen::beside;
    use tmds_core::blocks::{Footprint, triangles_of};
    use tmds_core::hzc::Hzc;
    use tmds_core::pieces::{PieceList, collision_file, model_file};
    let g = game();
    let read = |p: &str| read_file(g, p);
    let catalog = &g.library.catalog;
    let colours = tmds_models::race_colours(&read).expect("colours");
    let mut forms = Vec::new();
    for e in Environment::ALL {
        let mut converter = tmds_models::Converter::default();
        for piece in catalog.env(e).pieces.values() {
            if piece.list != PieceList::TopFolder {
                continue;
            }
            let on = Footprint::of(catalog, piece).expect("its cells");
            let ground = piece.ground_model(e);
            let raised = piece.raised_models(e).into_iter().next();
            let raised = raised.filter(|m| Some(m) != ground.as_ref());
            for (is_raised, model) in [(false, ground), (true, raised)] {
                let Some(model) = model else { continue };
                let Some(bytes) = read(&collision_file(&model)) else {
                    continue;
                };
                let shape = Hzc::parse(&bytes).expect("a shape");
                let spec = tmds_models::Spec {
                    path: model_file(&model).to_ascii_lowercase(),
                    usage: tmds_models::Use::Model,
                };
                let light = (colours[e.index()], Rgb5::default());
                let look = converter
                    .convert(light, &spec, &read)
                    .expect("a look")
                    .model;
                let name = format!(
                    "{}/0x{:02x} {}",
                    e.short_name(),
                    piece.id,
                    model.rsplit('/').next().unwrap_or("")
                );
                let has_floor = !is_raised && piece.name1.is_some();
                forms.push((
                    name,
                    triangles_of(&shape),
                    tmds_models::open::drawn(&[look]),
                    on.clone(),
                    has_floor,
                ));
            }
        }
    }
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut quiet, mut slowest) = (0, Duration::ZERO);
    for (name, driven, seen, on, has_floor) in &forms {
        let begun = Instant::now();
        let b = beside(driven, seen, on, *has_floor).expect("little work");
        slowest = slowest.max(begun.elapsed());
        let all = b.findings(None);
        quiet += usize::from(all.is_empty());
        for f in &all {
            *names.entry(f.code()).or_default() += 1;
            println!("ALL {name}: {f}");
        }
        assert!(b.findings(Some(&b)).is_empty(), "{name}: beside itself");
    }
    println!(
        "SAY {quiet} of {} have nothing, slowest {slowest:?}: {names:?}",
        forms.len()
    );
    assert_eq!((quiet, forms.len()), (363, 470));
}

/// Every block of the game, saved as a look of one's own over the game's shape: nothing is said that the game's block does not have as well. Raised by a metre, it is said of nearly all.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_repainted_block_is_seen_where_it_is_driven_on() {
    use tmds_core::blocks::{BlockFile, BlockId, Finding, Look, OwnBlock, Part};
    use tmds_core::pieces::PieceList;
    use tmds_models::open::not_as_seen;
    let g = game();
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let (mut count, mut wrong, mut high) = (0, Vec::new(), 0);
    for e in Environment::ALL {
        for piece in g.library.catalog.env(e).pieces.values() {
            if piece.list != PieceList::TopFolder {
                continue;
            }
            for raised in [false, true] {
                if raised && piece.has_one_shape() {
                    continue;
                }
                let s = Subject::Block {
                    environment: e,
                    id: piece.id,
                    turn: 0,
                    raised: raised.then_some(0),
                };
                let saved = save(&s.as_saved(&all, "race").expect("a block"), Light::Game).bytes;
                let lifted = with_description(&saved, |d| {
                    let nodes = d["nodes"].as_array_mut().expect("nodes");
                    let children = |n: &serde_json::Value| -> Vec<u64> {
                        let all = n["children"].as_array().into_iter().flatten();
                        all.filter_map(serde_json::Value::as_u64).collect()
                    };
                    let below: Vec<u64> = nodes.iter().flat_map(children).collect();
                    for (i, n) in nodes.iter_mut().enumerate() {
                        if below.contains(&(i as u64)) {
                            continue;
                        }
                        match n["translation"].as_array_mut() {
                            Some(t) => t[1] = (t[1].as_f64().expect("a number") + 1.0).into(),
                            None => n["translation"] = serde_json::json!([0.0, 1.0, 0.0]),
                        }
                    }
                });
                let says = |glb: &[u8]| -> Vec<Finding> {
                    let look = Part {
                        look: Some(Look::new(glb)),
                        ..Part::default()
                    };
                    let mut block = OwnBlock {
                        environment: e,
                        stands_for: piece.id,
                        ground: Part::default(),
                        raised: Part::default(),
                    };
                    *(if raised {
                        &mut block.raised
                    } else {
                        &mut block.ground
                    }) = look;
                    let file = BlockFile::new(block, BlockId([1; 8]), "Mine", [1; 3]);
                    let all = not_as_seen(&file, &all);
                    assert!(all[usize::from(!raised)].is_none());
                    let here = all[usize::from(raised)].clone().expect("a look");
                    here.unwrap_or_else(|e| panic!("{e}"))
                };
                count += 1;
                for f in says(&saved) {
                    wrong.push(format!(
                        "{}/0x{:02x} {raised}: {f}",
                        e.short_name(),
                        piece.id
                    ));
                }
                high += usize::from(says(&lifted).iter().any(|f| f.code() == "sinks_in"));
            }
        }
    }
    println!(
        "SAY {count} looks, {high} sink in a metre higher; said of what is as it was: {wrong:#?}"
    );
    assert!(wrong.is_empty() && count > 460 && high * 10 > count * 8);
}

/// What of the game is in a look is found by comparing, without any note: its models by their corners, its pictures by their pixels. Made-up ones are not taken for the game's.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_the_games_in_a_look_is_found() {
    use tmds_core::blocks::{BlockFile, BlockId, Corners, Look, OwnBlock, Part};
    use tmds_models::open::{BlockLook, FromGame, GamesLooks, Whose, drawn};
    let g = game();
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let paths = g.vfs.files().map(|n| g.vfs.index().path(n));
    let begun = Instant::now();
    let games = GamesLooks::read(paths, &g.library.catalog, &read);
    println!("SAY all of the game's: {:?}", begun.elapsed());

    // The models themselves: as they are, with every triangle cut in two, and a quarter of each.
    let mut found = [0; 4];
    for (_, t) in every_model() {
        let models: Vec<RenderModel> = t.shapes.iter().map(|s| s.model.clone()).collect();
        let whole = drawn(&models);
        let cut = whole.iter().flat_map(|[a, b, c]| {
            let m = std::array::from_fn(|k| (a[k] + b[k]) / 2);
            [[*a, m, *c], [m, *b, *c]]
        });
        let cut: Vec<Corners> = cut.collect();
        let part = &whole[..whole.len() / 4];
        found[0] += 1;
        for (n, of) in found[1..].iter_mut().zip([&whole[..], &cut, part]) {
            *n += usize::from(games.copied_from(of).is_some());
        }
    }
    println!("SAY of all models: whole, cut, a quarter: {found:?}");
    assert_eq!(found, [1747, 1720, 1700, 1590]);

    // Made-up ones, on whole and quarter metres as somebody builds them.
    let field = |step: i32, height: &dyn Fn(i32, i32) -> i32| -> Vec<Corners> {
        let p = |i: i32, j: i32| {
            [
                (i * step - 16) * 4096,
                height(i, j) * 1024,
                (j * step - 16) * 4096,
            ]
        };
        let n = 32 / step;
        let one = |i, j| {
            let [a, b, c, d] = [p(i, j), p(i, j + 1), p(i + 1, j + 1), p(i + 1, j)];
            [[a, b, c], [a, c, d]]
        };
        (0..n)
            .flat_map(|i| (0..n).flat_map(move |j| one(i, j)))
            .collect()
    };
    for step in [1, 2, 4, 8, 16, 32] {
        for high in 0..24 {
            let flat = field(step, &|_, _| high);
            let hills = field(step, &|i, j| (i * 7 + j * 13 + i * j * 5 + high) % 12);
            assert_eq!(games.copied_from(&flat), None, "{step} {high}");
            assert_eq!(games.copied_from(&hills), None, "{step} {high}");
        }
    }

    // Whole files, without our notes.
    let compared = |glb: &[u8]| -> FromGame {
        let part = Part {
            look: Some(Look::new(glb)),
            ..Part::default()
        };
        let block = OwnBlock {
            environment: Environment::Stadium,
            stands_for: 0x07,
            ground: part,
            raised: Part::default(),
        };
        let file = BlockFile::new(block, BlockId([1; 8]), "Mine", [1; 3]);
        let made = block_looks(&file, &all).unwrap_or_default();
        let made: Vec<&BlockLook> = made.iter().collect();
        games.compare(glb, &made, &all)
    };
    let s = Subject::Block {
        environment: Environment::Stadium,
        id: 0x07,
        turn: 0,
        raised: None,
    };
    let finish = save(&s.as_saved(&all, "race").expect("a block"), Light::Game).bytes;
    let from = compared(&without_notes(&finish));
    println!("SAY the finish: {from:?}");
    assert!(from.is_certain() && from.are_shapes_compared && from.unread == 0);
    assert!(from.pictures.len() > 1 && from.pictures.iter().all(|p| p.is_exact));
    assert!(matches!(&from.shape, Some(s) if matches!(s.of, Whose::Block(_))));

    // Its pictures alone, in a file that shows none of them.
    let hidden = with_description(&without_notes(&finish), |d| {
        d["nodes"] = serde_json::json!([{ "name": "Nothing" }]);
        d["scenes"] = serde_json::json!([{ "nodes": [0] }]);
    });
    let from = compared(&hidden);
    assert!(from.shape.is_none() && !from.are_shapes_compared && from.is_certain());
    // Pictures that cannot be read are counted.
    let broken = with_description(&finish, |d| {
        for i in d["images"].as_array_mut().expect("pictures") {
            i["bufferView"] = 99_999.into();
        }
    });
    let from = compared(&broken);
    assert!(from.count == 0 && from.unread > 1, "{from:?}");
    assert_eq!(compared(b"no file").unread, 1);
}

/// A recipe for all of a block's cells: as high as `metres`, and a stripe of another ground across it.
fn recipe_for(
    name: tmds_core::blocks::BlockName,
    centimetres: i16,
    paint: Option<tmds_core::blocks::Ground>,
) -> (tmds_core::blocks::Recipe, [u8; 3]) {
    use tmds_core::blocks::lift::{FIELDS, Kind};
    let catalog = &game().library.catalog;
    let piece = &catalog.env(name.environment).pieces[&name.id];
    let size = catalog.shape(piece).expect("its cells").size;
    let cells = [size[0], size[2]];
    let mut hill = Kind::Hill.usual(1);
    hill.height = centimetres.max(1);
    let mut heights = hill.heights(cells);
    if centimetres == 0 {
        heights.fill(0);
    }
    let mut recipe = tmds_core::blocks::Recipe::new(name, cells, heights);
    let wide = usize::from(cells[1]) * FIELDS;
    let n = usize::from(cells[0]) * FIELDS * wide;
    recipe.grounds = paint.map(|p| {
        let all = (0..n).map(|i| (i / wide == 3).then_some(p));
        (1, all.collect())
    });
    (recipe, size)
}

/// The DS's files of a look for one form of a block.
fn on_the_ds(
    name: tmds_core::blocks::BlockName,
    raised: bool,
    glb: &[u8],
    all: &tmds_models::open::Game<'_>,
) -> Vec<tmds_models::open::BlockLook> {
    use tmds_core::blocks::{BlockFile, BlockId, Look, OwnBlock, Part};
    let part = Part {
        look: Some(Look::new(glb)),
        ..Part::default()
    };
    let mut block = OwnBlock {
        environment: name.environment,
        stands_for: name.id,
        ground: Part::default(),
        raised: Part::default(),
    };
    *(if raised {
        &mut block.raised
    } else {
        &mut block.ground
    }) = part;
    let file = BlockFile::new(block, BlockId([1; 8]), "Mine", [1; 3]);
    block_looks(&file, all).unwrap_or_else(|e| panic!("{name} {raised}: {e:?}"))
}

/// The look of a lifted block, near and in the distance, comes through to the DS's own form for every form of every block, whatever is painted on it. A level one is the game's own. All corners have a
/// direction and none a colour of its own, so the light is the game's at each time of day; and the lamps of a start are all in the file.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_lifted_block_gets_a_look() {
    use tmds_core::blocks::lift::{Ground, forms};
    use tmds_core::blocks::{BlockName, triangles_of};
    use tmds_core::pieces::{PieceList, model_file};
    let g = game();
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let catalog = &g.library.catalog;
    let (mut count, mut same, mut large) = (0, 0, [[0usize; 2]; 3]);
    let (mut far, mut free) = (0, BTreeMap::new());
    for e in Environment::ALL {
        let loaded = loaded_pictures(e);
        for piece in catalog.env(e).pieces.values() {
            if piece.list != PieceList::TopFolder {
                continue;
            }
            let id = piece.id;
            let name = BlockName { environment: e, id };
            for (raised, form) in [false, true].into_iter().zip(forms(e, piece)) {
                let Some(form) = form else { continue };
                let glb = |centimetres, paint| {
                    let (recipe, _) = recipe_for(name, centimetres, paint);
                    let made = tmds_models::lifted::look_file(name, raised, &recipe, 1, &all);
                    made.unwrap_or_else(|e| panic!("{name} {raised}: {e}"))
                };
                let saved = Subject::Block {
                    environment: e,
                    id,
                    turn: 0,
                    raised: raised.then_some(0),
                };
                let saved =
                    save(&saved.as_saved(&all, "race").expect("a block"), Light::Game).bytes;
                let numbers = |glb: &[u8]| -> Vec<(bool, usize, usize)> {
                    let all = on_the_ds(name, raised, glb, &all);
                    all.iter().map(|l| (l.far, l.polygons, l.corners)).collect()
                };
                let (level, games) = (numbers(&glb(0, None)), numbers(&saved));
                same += usize::from(level == games);
                let is_alike = |(a, b): (&(bool, usize, usize), &(bool, usize, usize))| {
                    (a.0, a.1) == (b.0, b.1) && a.2.abs_diff(b.2) <= 2
                };
                assert!(
                    level.len() == games.len() && level.iter().zip(&games).all(is_alike),
                    "{name} {raised}: {level:?} {games:?}"
                );

                let paint = Ground::ALL[count % Ground::ALL.len()];
                let painted = glb(100, Some(paint));
                let made = on_the_ds(name, raised, &painted, &all);
                let mut paths = vec![model_file(&form.model).to_ascii_lowercase()];
                paths.push(paths[0].replace(".nsbmd", "_low.nsbmd"));
                for l in &made {
                    assert!(!l.has_the_games_lamps, "{name} {raised}");
                    far += usize::from(l.far);
                    let f = Nsbmd::parse(&l.bytes).expect("a file");
                    let info = &f.model().expect("a model").info;
                    assert_eq!(
                        [info.num_polygon, info.num_vertex].map(usize::from),
                        [l.polygons, l.corners]
                    );
                    // Whatever picture it only names is loaded before any block, with its colours.
                    let m = &f.model().expect("a model").materials;
                    let names = m
                        .tex_to_mat_dict
                        .names
                        .iter()
                        .zip(&m.pltt_to_mat_dict.names);
                    for (picture, colours) in names {
                        let (picture, colours) = (picture.to_text(), colours.to_text());
                        assert!(
                            picture.starts_with("own_")
                                || loaded.contains(&(picture.clone(), colours)),
                            "{name} {raised} {}: {picture} is not there",
                            paint.name()
                        );
                    }
                    // Which of its pictures the DS has to load anew.
                    let own = f.tex0.is_some();
                    *free.entry((e.short_name(), paint.name())).or_insert(true) &= !own;
                    let games =
                        Nsbmd::parse(&read(&paths[usize::from(l.far)]).expect("the game's"))
                            .expect("a file");
                    let games = usize::from(games.model().expect("a model").info.num_vertex);
                    let most = &mut large[e.index()][usize::from(l.far)];
                    *most = (*most).max(games);
                    let own = |p: &str| {
                        if p == paths[0] {
                            Some(l.bytes.to_vec())
                        } else {
                            read(p)
                        }
                    };
                    let spec = tmds_models::Spec {
                        path: paths[0].clone(),
                        usage: tmds_models::Use::Model,
                    };
                    let light = (all.colours[e.index()], Rgb5::default());
                    let model = tmds_models::Converter::default()
                        .convert(light, &spec, &own)
                        .expect("reads")
                        .model;
                    let shines =
                        |m: &RenderModel| m.materials.iter().any(|m| m.specular != Rgb5::BLACK);
                    let games = games_model(&paths[usize::from(l.far)], light);
                    assert!(
                        !shines(&model) || shines(&games),
                        "{name} {raised}: it shines"
                    );
                    let corners = model
                        .meshes
                        .iter()
                        .flat_map(|m| &m.primitives)
                        .flat_map(|p| &p.vertices);
                    let is_lit = |v: &Vertex| v.normal.is_some() && v.lit && v.color.is_none();
                    let lit = corners.clone().filter(|v| is_lit(v)).count();
                    let games = every_colour(&games_model(&paths[usize::from(l.far)], light));
                    assert!(
                        lit == corners.count() || games > 0,
                        "{name} {raised}: a colour that the game's block does not have"
                    );
                    // What is seen there is what is driven on: the same place within 3 cm, for some of them.
                    if !l.far && count % 40 == 0 {
                        let (recipe, _) = recipe_for(name, 100, Some(paint));
                        let shapes = recipe
                            .make(catalog, &|p| read(p).ok_or_else(|| p.to_owned()))
                            .expect("shapes");
                        let shape = if raised { shapes.raised } else { shapes.ground };
                        let (shape, seen) =
                            (shape.expect("a shape"), tmds_models::open::drawn(&[model]));
                        let games = tmds_core::blocks::apart(
                            &games_shape(&form.model),
                            &tmds_models::open::drawn(&[games_model(&paths[0], light)]),
                        );
                        let mine = tmds_core::blocks::apart(&triangles_of(shape.mesh()), &seen);
                        let [mine, games] = [mine, games].map(|a| a.expect("both").0);
                        println!(
                            "SAY {name} {raised}: seen and driven on are {mine} raw apart, the game's {games}"
                        );
                        assert!(mine <= games + 4096 / 2, "{name} {raised}: {mine} {games}");
                    }
                }
                count += 1;
            }
        }
    }
    println!(
        "SAY {count} forms, {far} with one for the distance; {same} level ones are the game's to the last corner; the game's most corners: {large:?}; paint that costs no picture: {free:?}"
    );
    assert_eq!((count, same >= 460), (469, true));
    assert!(
        free[&("Sta", "grass")]
            && free[&("Sta", "boost")]
            && free[&("Ral", "grass")]
            && free[&("Des", "sand")]
    );
}

/// The pictures that a race has before its first block, each with the name of its colours: those of the environment, and the ground around the track (`trackSceneLoad`).
fn loaded_pictures(e: Environment) -> std::collections::BTreeSet<(String, String)> {
    let ground = tmds_core::tracks::ground_name(e).to_ascii_lowercase();
    let env = e.short_name().to_ascii_lowercase();
    let mut out = std::collections::BTreeSet::new();
    for path in [
        format!("graphics/tracks/{env}/texturebatch.nsbmd"),
        format!("graphics/misc/{ground}/{ground}.nsbmd"),
    ] {
        let file = Nsbmd::parse(&read_file(game(), &path).expect("the file")).expect("a file");
        let all = file.tex0.as_ref().expect("pictures");
        for t in &all.textures {
            let colours = t.name.game_palette_name();
            if all.find_palette(&colours).is_some() {
                out.insert((t.name.to_text(), colours.to_text()));
            }
        }
    }
    out
}

fn games_model(path: &str, light: (RaceConfig, Rgb5)) -> RenderModel {
    let read = |p: &str| read_file(game(), p);
    let spec = tmds_models::Spec {
        path: path.to_owned(),
        usage: tmds_models::Use::Model,
    };
    let made = tmds_models::Converter::default().convert(light, &spec, &read);
    made.expect("the game's").model
}

fn games_shape(model: &str) -> Vec<tmds_core::blocks::Corners> {
    let bytes = read_file(game(), &tmds_core::pieces::collision_file(model)).expect("a shape");
    let shape = tmds_core::hzc::Hzc::parse(&bytes).expect("a shape");
    tmds_core::blocks::triangles_of(&shape)
}

/// Corners with a colour of their own, or without light.
fn every_colour(m: &RenderModel) -> usize {
    let all = m.meshes.iter().flat_map(|m| &m.primitives);
    let all = all.flat_map(|p| &p.vertices);
    all.filter(|v| v.color.is_some() || v.normal.is_none() || !v.lit)
        .count()
}

/// A raised block of Rally's stands on a pillar that stays as high as it was. Where the block goes up, walls go down to that: seen in the real game, there was sky between the two.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_lifted_block_still_stands_on_its_pillar() {
    use tmds_core::blocks::lift::{forms, stands_on_a_pillar};
    let g = game();
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let e = Environment::Rally;
    let light = (all.colours[e.index()], Rgb5::default());
    let (mut count, mut feet) = ([0; 2], 0);
    for (id, piece) in &g.library.catalog.env(e).pieces {
        let [_, Some(form)] = forms(e, piece).map(|f| f.filter(|f| stands_on_a_pillar(piece, f)))
        else {
            continue;
        };
        let name = tmds_core::blocks::BlockName {
            environment: e,
            id: *id,
        };
        let (recipe, _) = recipe_for(name, 100, None);
        for far in [false, true] {
            let make = match far {
                false => tmds_models::lifted::LiftedBase::new(
                    name,
                    true,
                    &g.library.catalog,
                    light,
                    &read,
                )
                .map(Some),
                true => tmds_models::lifted::LiftedBase::for_the_distance(
                    name,
                    true,
                    &g.library.catalog,
                    light,
                    &read,
                ),
            };
            let Some(base) = make.expect("a base") else {
                continue;
            };
            // Along each side of the block, every metre: how low it comes there.
            let low = |level: bool| -> Vec<Option<f32>> {
                let mut r = recipe.clone();
                if level {
                    r.heights.fill(0);
                }
                let m = base.model(&r, &read).expect("a model");
                let edges = drawn_edges(&m);
                let [w, d] = recipe.cells.map(|c| f32::from(c) * 32.0);
                let places = (1..32).flat_map(|k| {
                    let t = k as f32;
                    [
                        [-16.0, t - 16.0],
                        [w - 16.0, t - 16.0],
                        [t - 16.0, -16.0],
                        [t - 16.0, d - 16.0],
                    ]
                });
                places.map(|at| lowest_at(&edges, at)).collect()
            };
            let (was, is) = (low(true), low(false));
            for (was, is) in was.iter().zip(&is) {
                let (Some(was), Some(is)) = (was, is) else {
                    continue;
                };
                // Its feet. Higher up there are open ends of the road, where the next block goes on.
                if *was < 0.05 {
                    assert!(
                        is - was < 0.06,
                        "{name} far {far} in {}: {was} m before, {is} m now",
                        form.model
                    );
                    feet += 1;
                }
            }
            count[usize::from(far)] += 1;
        }
    }
    println!("SAY {count:?} raised blocks of Rally on pillars, looked at in {feet} places");
    assert!(count[0] > 20 && feet > 500, "{count:?} {feet}");
}

/// The edges of all polygons that are drawn, from the block's own place, in metres.
fn drawn_edges(m: &RenderModel) -> Vec<[[f32; 3]; 2]> {
    let all = tmds_models::open::drawn(std::slice::from_ref(m));
    let all = all.iter().map(|t| t.map(|c| c.map(|v| v as f32 / 4096.0)));
    all.flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]])
        .collect()
}

/// How low an edge comes over this place of an outer side, 30 cm to each side of it.
fn lowest_at(edges: &[[[f32; 3]; 2]], at: [f32; 2]) -> Option<f32> {
    let k = if at[0].abs() < at[1].abs() { 0 } else { 2 };
    let (across, side) = (2 - k, [at[0], at[1]]);
    let on = edges
        .iter()
        .filter(|e| e.iter().all(|c| (c[across] - side[across / 2]).abs() < 0.3));
    let high = on.filter_map(|[a, b]| {
        let t = (side[k / 2] - a[k]) / (b[k] - a[k]);
        (0.0..=1.0).contains(&t).then(|| a[1] + t * (b[1] - a[1]))
    });
    high.min_by(f32::total_cmp)
}

/// What the DS gets of a hill with paint on it, drawn beside what the window shows of its recipe: the same picture in the light of each time of day.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_lifted_look_is_what_the_window_shows() {
    use tmds_core::blocks::{BlockName, Ground};
    use tmds_core::tracks::{TRACKS_CONFIG_PATH, TimeOfDay, evaluate_chunk, read_preset};
    let g = game();
    let read = |p: &str| read_file(g, p);
    let all = whole_game(g, &read);
    let Some(shared) = common::gpu("a_lifted_look_is_what_the_window_shows") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let config = read(TRACKS_CONFIG_PATH).expect("the presets");
    let config = evaluate_chunk(TRACKS_CONFIG_PATH, &config).expect("the presets");
    let mut most = (0, 0);
    for (block, raised, paint) in [
        ("sta/0x02", false, Ground::Grass),
        ("sta/0x02", true, Ground::Boost),
        ("sta/0x07", false, Ground::EngineOff),
        ("des/0x02", false, Ground::Boost),
        ("ral/0x02", false, Ground::Grass),
    ] {
        let name = BlockName::parse(block).expect("a name");
        let e = name.environment;
        let (recipe, _) = recipe_for(name, 150, Some(paint));
        let glb = tmds_models::lifted::look_file(name, raised, &recipe, 0, &all).expect("a look");
        let ds = on_the_ds(name, raised, &glb, &all);
        for time in TimeOfDay::ALL {
            let preset = read_preset(&config, e, time).expect("a preset");
            let light = (tmds_models::race_config(&preset), Rgb5::default());
            let base = tmds_models::lifted::LiftedBase::new(
                name,
                raised,
                &g.library.catalog,
                light,
                &read,
            );
            let mut base = base.expect("a base");
            base.turn = 0;
            let window = base.model(&recipe, &read).expect("a model");
            let own = |p: &str| {
                if p == base.path {
                    Some(ds[0].bytes.to_vec())
                } else {
                    read(p)
                }
            };
            let spec = tmds_models::Spec {
                path: base.path.clone(),
                usage: tmds_models::Use::Model,
            };
            let there = tmds_models::Converter::default()
                .convert(light, &spec, &own)
                .expect("reads")
                .model;
            // A picture that the file only names is the one that is loaded already: another test looks whether it is.
            let mut there = there;
            // The landscape's is not at hand for this reader.
            for m in there.materials.iter_mut().filter(|m| m.texture.is_none()) {
                let ground = window.textures.iter().rposition(|t| t.name == "grass");
                let ground = ground.expect("only that one is missing");
                let mut all = window.materials.iter().filter_map(|m| m.texture.clone());
                let mut on = all.find(|t| t.texture == ground).expect("its material");
                on.texture = there.textures.len();
                there.textures.push(window.textures[ground].clone());
                m.texture = Some(on);
            }
            for t in &mut there.textures {
                let known = window.textures.iter().find(|w| w.name == t.name);
                if let Some(known) = known.filter(|_| !t.name.starts_with("own_")) {
                    *t = known.clone();
                }
            }
            let thing =
                |m: &RenderModel| Thing::of_model("it".into(), m.clone(), Preset::Race(light.0));
            let camera = beside(&thing(&window));
            let shots = [&window, &there].map(|m| draw_thing(&mut r, &thing(m), camera, SIZE));
            let off = differ(&shots[0], &shots[1]);
            println!(
                "SAY {block} {raised} {} {time:?}: {off:?} pixels differ",
                paint.name()
            );
            most = (most.0.max(off.0), most.1.max(off.1));
            // Not an empty picture.
            let empty = RenderModel::default();
            let nothing = draw(&mut r, &[&empty], &[], &look(&thing(&window), camera), SIZE);
            assert!(differ(&shots[0], &nothing).0 > 20_000);
        }
    }
    assert!(most.1 < 1500, "{most:?}");
}
