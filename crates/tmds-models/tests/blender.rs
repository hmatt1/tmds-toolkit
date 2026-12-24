//! A block of the user's own ROM, changed in real Blenders without a window, and opened again (ignored by default; it fails, never passes, without what it
//! needs): moved corners, a new material, another picture, a photo, a new name, a copy, one that is stretched and mirrored, paint, a shifted picture, and a
//! cube beside it; each with Blender's *Custom Properties* ticked and not.
//!
//! `TMDS_ROM=<rom> TMDS_BLENDER="<blender>;<another one>" cargo test -p tmds-models --test blender -- --ignored --nocapture`
//!
//! With `TMDS_RENDER_DIR` (outside the repository) it leaves the files there, and a picture of each beside the original.

use std::path::{Path, PathBuf};
use std::process::Command;

use tmds_core::cars::CarLibrary;
use tmds_core::rom::Rom;
use tmds_core::tracks::{TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_models::open::{Opened, Opening, Origin, Subject, compare, open};
use tmds_models::wanted::{What, Wishes, make};
use tmds_models::{Layer, Light, Thing};
use tmds_render::{
    Camera, DrawInstance, ModelTransform, RenderModel, Renderer, Rgb5, RgbaImage, Scene,
};

#[path = "../../tmds-render/tests/common/mod.rs"]
mod common;

fn needed(name: &str) -> String {
    match std::env::var(name) {
        Ok(v) if !v.is_empty() => v,
        _ => panic!("{name} is not set: this test needs it; see docs/development.md"),
    }
}

/// The Stadium's finish, as somebody saves it.
fn finish() -> Thing {
    let bytes = std::fs::read(needed("TMDS_ROM")).expect("reading TMDS_ROM");
    let rom = Rom::open(&bytes).expect("TMDS_ROM is the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("VFS");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("tracks");
    let cars = CarLibrary::from_vfs(&vfs).expect("cars");
    let w = Wishes {
        collision: true,
        distance: true,
        ..Wishes::default()
    };
    let what = What::parse("sta/0x07").expect("a block");
    make(&what, &w, &vfs, &library, &cars, TrackSource::name).expect("the finish")
}

const SIZE: [u32; 2] = [640, 480];

fn draw(
    r: &mut Renderer,
    models: &[&RenderModel],
    parts: &[(usize, ModelTransform)],
    scene: &Scene,
) -> RgbaImage {
    let up: Vec<_> = models
        .iter()
        .map(|m| r.upload(m).expect("uploaded"))
        .collect();
    let target = r.create_target(SIZE[0], SIZE[1]).expect("a target");
    let all = parts.iter().map(|(m, t)| DrawInstance::new(&up[*m], *t));
    let all: Vec<DrawInstance<'_>> = all.collect();
    r.render_scene(&target, &all, scene, &[]).expect("drawn");
    let img = pollster::block_on(r.read_rgba(&target)).expect("read back");
    assert_eq!(r.take_error(), None);
    img
}

fn draw_original(r: &mut Renderer, t: &Thing, scene: &Scene) -> RgbaImage {
    let models: Vec<&RenderModel> = t.shapes.iter().map(|s| &s.model).collect();
    let parts = t.parts.iter().filter(|p| p.layer == Layer::Seen);
    let parts: Vec<_> = parts
        .filter_map(|p| Some((p.shape?, p.transform)))
        .collect();
    draw(r, &models, &parts, scene)
}

fn draw_opened(r: &mut Renderer, o: &Opened, scene: &Scene) -> RgbaImage {
    let models: Vec<&RenderModel> = o.document.models.iter().collect();
    let nodes = o.document.nodes.iter();
    let parts = nodes.filter(|n| n.layer == Layer::Seen);
    let parts: Vec<_> = parts
        .filter_map(|n| Some((n.model?, n.transform)))
        .collect();
    draw(r, &models, &parts, scene)
}

/// How many pixels differ, by how much on average, and how many by more than 24 of 255.
fn differ(a: &RgbaImage, b: &RgbaImage) -> (usize, f64, usize) {
    let pairs = a.rgba.as_chunks::<4>().0.iter();
    let pairs = pairs.zip(b.rgba.as_chunks::<4>().0);
    let most = |(a, b): (&[u8; 4], &[u8; 4])| (0..3).map(|k| a[k].abs_diff(b[k])).max();
    let all: Vec<u8> = pairs.filter_map(most).filter(|d| *d > 0).collect();
    let sum: f64 = all.iter().map(|d| f64::from(*d)).sum();
    let far = all.iter().filter(|d| **d > 24).count();
    (all.len(), sum / (all.len().max(1) as f64), far)
}

fn beside(a: &RgbaImage, b: &RgbaImage) -> RgbaImage {
    let wide = SIZE[0] as usize * 4;
    let rows = a.rgba.chunks_exact(wide).zip(b.rgba.chunks_exact(wide));
    RgbaImage {
        width: SIZE[0] * 2,
        height: SIZE[1],
        rgba: rows.flat_map(|(a, b)| [a, b].concat()).collect(),
    }
}

/// What each change is to be told as, by the start of the sentences.
const CHANGES: [(&str, &[&str]); 11] = [
    ("untouched", &[]),
    ("corners", &["corners have moved or are new"]),
    (
        "material",
        &["New material: Lawn.", "No longer there: the material"],
    ),
    ("picture", &["Another picture: "]),
    ("photo", &["Another picture: photo."]),
    ("renamed", &[]),
    (
        "copied",
        &["The original has 260", "corners have moved or are new"],
    ),
    ("turned", &["corners have moved or are new"]),
    (
        "painted",
        &[
            "Painted at its corners: the material",
            "Leave its colours as they are",
        ],
    ),
    ("shifted", &["The picture lies otherwise at "]),
    ("cube", &["New object: Cube.", "New material: Material."]),
];

#[test]
#[ignore = "needs TMDS_ROM and TMDS_BLENDER"]
fn a_block_changed_in_blender() {
    let blenders = needed("TMDS_BLENDER");
    let original = finish();
    let Some(shared) = common::gpu("a_block_changed_in_blender") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let saved_from = original.first_look();
    let file = original.write(Light::Game, saved_from).expect("saved");
    let kept = std::env::var_os("TMDS_RENDER_DIR").filter(|d| !d.is_empty());
    let root = kept.as_ref().map_or_else(std::env::temp_dir, PathBuf::from);
    // Another place to look from than the one where it was saved: the light has to go along.
    let elsewhere = Camera {
        eye: [-30.0, 14.0, -26.0],
        ..saved_from
    };
    let look = |from: Camera| {
        let mut s = original.scene(from);
        s.fog.enabled = false;
        (s.clear_alpha, s.clear_color) = (31, Rgb5::new(4, 5, 6));
        s
    };
    let seen = [saved_from, elsewhere].map(|c| draw_original(&mut r, &original, &look(c)));
    for (i, blender) in blenders.split(';').enumerate() {
        let name = format!("tmds-blender-{}-{i}", std::process::id());
        let folder = root.join(if kept.is_some() {
            format!("blender-{i}")
        } else {
            name
        });
        std::fs::create_dir_all(&folder).expect("a folder");
        let block = folder.join("block.glb");
        std::fs::write(&block, &file.bytes).expect("written");
        change(Path::new(blender), &block, &folder);
        for (what, says) in CHANGES {
            for is_ticked in [true, false] {
                let name = if is_ticked {
                    what.to_owned()
                } else {
                    format!("{what}_unticked")
                };
                let bytes = std::fs::read(folder.join(format!("{name}.glb"))).expect("a file");
                let o = open(&bytes, &Opening::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
                let told = compare(&original, &o);
                // Without our notes nobody knows which light is in the colours, so nobody can tell paint from it.
                assert_eq!(told.maybe_painted, !is_ticked, "{name}");
                let told = told.different;
                let is_hidden = what == "painted" && !is_ticked;
                println!("{i} {name}: {told:?} {:?}", o.different);
                check(&name, &o, is_ticked);
                // A block that is in the file twice has twice the triangles.
                let is_said = |s: &&str| told.iter().any(|t| t.contains(*s));
                assert!(is_hidden || says.iter().all(is_said), "{name}: {told:?}");
                let is_empty = says.is_empty() || is_hidden;
                assert_eq!(told.is_empty(), is_empty, "{name}: {told:?}");
                let pictures = [saved_from, elsewhere].map(|c| draw_opened(&mut r, &o, &look(c)));
                let off = [0, 1].map(|k| differ(&seen[k], &pictures[k]));
                println!("    pixels that differ from the original: {off:?}");
                if kept.is_some() {
                    let png = beside(&seen[0], &pictures[0]).to_png().expect("a PNG");
                    std::fs::write(folder.join(format!("{name}.png")), png).expect("written");
                    let png = beside(&seen[1], &pictures[1]).to_png().expect("a PNG");
                    std::fs::write(folder.join(format!("{name}_elsewhere.png")), png)
                        .expect("written");
                }
                if what == "painted" && is_ticked {
                    // Dropped, which was said; and it is there for whoever asks.
                    assert_eq!([off[0].2, off[1].2], [0, 0], "{name}: {off:?}");
                    let how = Opening {
                        leaves_colours: true,
                        ..Opening::default()
                    };
                    let left = o.again(&bytes, &how).expect("the same");
                    let shown = draw_opened(&mut r, &left, &look(saved_from));
                    assert!(differ(&seen[0], &shown).2 > 1000);
                } else if matches!(what, "untouched" | "renamed") {
                    // With our notes it is the same, from wherever one looks. Without them only from where it was saved, but for what is half transparent:
                    // there Blender writes white instead of the colours.
                    let most = if is_ticked { [0, 0] } else { [400, usize::MAX] };
                    assert!(
                        off[0].2 <= most[0] && off[1].2 <= most[1],
                        "{name}: {off:?}"
                    );
                } else {
                    // The cube is small.
                    let least = if what == "cube" { 300 } else { 1000 };
                    assert!(off[0].2 > least, "{name}: {off:?}");
                }
            }
        }
        if kept.is_none() {
            std::fs::remove_dir_all(&folder).expect("gone");
        }
    }
}

fn change(blender: &Path, block: &Path, folder: &Path) {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/blender/change.py");
    let mut c = Command::new(blender);
    c.args(["--background", "--factory-startup", "--python"])
        .arg(script)
        .arg("--")
        .args([block, folder]);
    let out = c.output().unwrap_or_else(|e| panic!("TMDS_BLENDER: {e}"));
    let said = String::from_utf8_lossy(&out.stdout);
    let more = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("CHANGED ALL"), "{said}\n{more}");
}

/// What it is, by the notes or by the names.
fn check(name: &str, o: &Opened, is_ticked: bool) {
    let layers = |l: Layer| o.document.nodes.iter().filter(|n| n.layer == l).count();
    let blocks = if name.starts_with("copied") || name.starts_with("cube") {
        2
    } else {
        1
    };
    let all = [Layer::Seen, Layer::Collision, Layer::Distance].map(layers);
    assert_eq!(all, [blocks, 1, 1], "{name}");
    assert!(o.names().contains("FinishDonut"), "{name}: {:?}", o.names());
    if is_ticked {
        assert_eq!((o.origin, o.has_light_in_it), (Origin::Changed, true));
        let Some(Subject::Block { id, turn, .. }) = o.subject() else {
            panic!("{name}: {:?}", o.subject());
        };
        assert_eq!((id, turn), (7, 0), "{name}");
        let mut seen = o.document.nodes.iter().filter(|n| n.layer == Layer::Seen);
        let is_renamed = seen.any(|n| n.name == "My own finish");
        assert_eq!(is_renamed, name == "renamed", "{name}");
    } else {
        assert_eq!((o.origin, o.subject()), (Origin::Elsewhere, None), "{name}");
    }
}
