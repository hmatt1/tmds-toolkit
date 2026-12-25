//! An opened `.glb` through the viewer's real UI.
//!
//! - Without a ROM: a made-up one.
//! - With the user's own ROM (ignored by default; they fail, never pass, without `TMDS_ROM`): a block and a car beside their originals, with our notes and by
//!   their names alone.
//! - `files_that_are_there` looks at the files in `TMDS_GLB_DIR`, such as `tests/blender.rs` of tmds-models leaves there. **Without that variable it checks
//!   nothing and says so.** With the `review-renders` feature pictures go to `TMDS_RENDER_DIR`.

use std::rc::Rc;

use tmds_core::cars::CarLibrary;
use tmds_core::tracks::TrackLibrary;
use tmds_models::wanted::{What, Wishes, make};
use tmds_models::{Light, Thing};

use super::glb_view::tabs;
use super::made_up_glb;
use crate::data_source::LoadedFile;
use crate::rom_source::RomSource;
use crate::test_gpu::Gpu;
use crate::test_ui::Window;
use crate::viewers::{OpenContext, Viewer};

const CAR: &str = "A car for its size";
const LEAVE: &str = "Leave its colours as they are";
const ON_TRACK: &str = "Show it on the track";

fn viewer(w: &Window, bytes: &[u8], game: Option<&Rc<RomSource>>) -> Box<dyn Viewer> {
    let cx = OpenContext {
        path: "mine.glb",
        bytes,
        source: None,
        game: game.cloned(),
        render_state: w.render_state.clone(),
    };
    tabs(&cx).remove(0)
}

fn frames(w: &mut Window, v: &mut dyn Viewer, bytes: &[u8]) {
    for _ in 0..4 {
        w.frame(Vec::new(), |ui| v.ui(ui, bytes));
    }
}

#[test]
fn a_made_up_one_tells_what_it_is() {
    let mut w = Window::new(None, [1000, 700]);
    let bytes = made_up_glb();
    let mut v = viewer(&w, &bytes, None);
    frames(&mut w, v.as_mut(), &bytes);
    for says in [
        "Saved from the game",
        "4 triangles, 2 pictures",
        "1.0 m wide, 1.0 m high",
        "belong to the makers of the game they are from",
        "At most 1 % of the 2048 triangles or squares that one frame there holds",
        "can't be kept or put on a track yet",
        CAR,
        "no graphics device",
    ] {
        assert!(w.text.contains(says), "{says}:\n{}", w.text);
    }
    // Its light is exact already, and there is nothing that it could be compared with.
    assert!(!w.text.contains(LEAVE) && !w.text.contains("Compared"));

    let cut = &bytes[..100];
    let mut v = viewer(&w, cut, None);
    frames(&mut w, v.as_mut(), cut);
    assert!(
        w.text.contains("can't be opened: it is cut off."),
        "{}",
        w.text
    );
}

/// The names in a file can be a stranger's, and are shown without what cannot be seen.
#[test]
fn a_strangers_words_are_cleaned() {
    let mut w = Window::new(None, [1000, 700]);
    let mut bytes = made_up_glb();
    // The same length, so nothing else is to be changed.
    let from = b"belong to";
    let at = bytes.windows(from.len()).position(|b| b == from);
    let at = at.expect("the copyright");
    bytes[at..at + from.len()].copy_from_slice("bel\u{202e}ng!".as_bytes());
    let mut v = viewer(&w, &bytes, None);
    frames(&mut w, v.as_mut(), &bytes);
    assert!(w.text.contains("belng! the makers"), "{}", w.text);
}

fn game() -> Rc<RomSource> {
    let path = match std::env::var_os("TMDS_ROM") {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => panic!("TMDS_ROM is not set: this test needs the ROM; see docs/development.md"),
    };
    let bytes = std::fs::read(&path).expect("reading TMDS_ROM");
    let sha1 = tmds_core::rom::sha1_hex(&bytes);
    let rom = RomSource::try_new(LoadedFile::new("rom.nds".into(), bytes, sha1));
    Rc::new(rom.map_err(|(_, r)| r).expect("the supported ROM opens"))
}

pub(crate) fn thing(game: &RomSource, name: &str) -> Thing {
    let made = game.with_views(|rom, vfs| {
        let library = TrackLibrary::from_rom(rom, vfs).expect("tracks");
        let cars = CarLibrary::from_vfs(vfs).expect("cars");
        let what = What::parse(name).expect("a name");
        let title = tmds_session::track_title;
        make(&what, &Wishes::default(), vfs, &library, &cars, title).expect(name)
    });
    made.expect("the game")
}

#[cfg(feature = "review-renders")]
fn shoot(w: &mut Window, gpu: &Gpu, v: &mut dyn Viewer, bytes: &[u8], name: &str) {
    use crate::tracks::ghost_lines::renders;
    if std::env::var_os("TMDS_RENDER_DIR").is_some() {
        let file = renders::folder().join(format!("{name}.png"));
        renders::shoot(w, gpu, &file, |ui| v.ui(ui, bytes));
    }
}

#[cfg(not(feature = "review-renders"))]
fn shoot(_: &mut Window, _: &Gpu, _: &mut dyn Viewer, _: &[u8], _: &str) {}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_thing_of_the_game_stands_beside_its_original() {
    let Some(gpu) = crate::test_gpu::gpu("a_thing_of_the_game_stands_beside_its_original") else {
        return;
    };
    let mut w = Window::new(Some(&gpu), [1280, 800]);
    let game = game();
    for (name, says) in [("sta/0x07", "260 triangles"), ("rally/3", "659 triangles")] {
        let t = thing(&game, name);
        let bytes = t.write(Light::Game, t.first_look()).expect("saved").bytes;
        let mut v = viewer(&w, &bytes, Some(&game));
        frames(&mut w, v.as_mut(), &bytes);
        for says in [
            says,
            "Compared with the game's",
            "Nothing is different in its shape, materials, pictures, colours and shading.",
        ] {
            assert!(w.text.contains(says), "{name}, {says}:\n{}", w.text);
        }
        // A car needs none beside it.
        let is_block = name != "rally/3";
        assert_eq!(w.text.contains(CAR), is_block);
        // What the real game has room for, and the way to the track, are for blocks.
        for says in [
            "As a block in the real game",
            "makes a block of your own out of it, and that can go into a copy of your game.",
            "This one has about 1",
            "the game's own has 141. It has no model of its own for the distance.",
            "Its pictures are the game's",
            ON_TRACK,
        ] {
            assert_eq!(w.text.contains(says), is_block, "{says}:\n{}", w.text);
        }
        if is_block {
            assert!(v.wants_on_track().is_none());
            w.click(ON_TRACK, |ui| v.ui(ui, &bytes));
            let wanted = v.wants_on_track().expect("it is wanted");
            assert!(wanted.bytes == bytes && !wanted.leaves_colours);
            assert!(v.wants_on_track().is_none(), "only once");
        }
        shoot(&mut w, &gpu, v.as_mut(), &bytes, &name.replace('/', "_"));
        // Without the game it stands alone, and it is said how it would not.
        let mut v = viewer(&w, &bytes, None);
        frames(&mut w, v.as_mut(), &bytes);
        assert!(!w.text.contains("Compared"), "{}", w.text);
        assert!(w.text.contains("Add your game"), "{}", w.text);
        assert!(!w.text.contains(ON_TRACK), "{}", w.text);
        // On a phone the details are behind a button.
        w.size = [390, 700];
        frames(&mut w, v.as_mut(), &bytes);
        assert!(!w.text.contains("On a DS") && w.text.contains("Reset view"));
        w.click("Details", |ui| v.ui(ui, &bytes));
        assert!(w.text.contains("On a DS"), "{}", w.text);
        w.size = [1280, 800];
    }
}

/// The same file without any note, as Blender saves it by itself, and one where only a word is the same.
#[test]
#[ignore = "needs TMDS_ROM"]
fn without_notes_it_is_known_by_its_names() {
    let mut w = Window::new(None, [1280, 800]);
    let game = game();
    for name in ["sta/0x07", "rally/3"] {
        let t = thing(&game, name);
        let bytes = t.write(Light::Game, t.first_look()).expect("saved").bytes;
        let bytes = without_notes(&bytes, |_| {});
        let mut v = viewer(&w, &bytes, Some(&game));
        frames(&mut w, v.as_mut(), &bytes);
        for says in [
            "Yours, made from the game",
            "Nothing is different in its shape, materials, pictures and shading.",
            "Our notes are gone from this file",
            "Tick Custom Properties",
        ] {
            assert!(w.text.contains(says), "{name}, {says}:\n{}", w.text);
        }
        assert!(!w.text.contains(LEAVE), "{}", w.text);
        // A stranger's, with an object of that name.
        let strange = without_notes(&bytes, |d| {
            for key in ["materials", "images"] {
                for m in d[key].as_array_mut().into_iter().flatten() {
                    m["name"] = "brick".into();
                }
            }
        });
        let mut v = viewer(&w, &strange, Some(&game));
        frames(&mut w, v.as_mut(), &strange);
        assert!(w.text.contains("A 3D model"), "{}", w.text);
        assert!(!w.text.contains("Compared"), "{}", w.text);
    }
}

/// A note can speak of a block that the game does not have. Then the model is shown all the same.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_note_about_a_block_that_is_not_there() {
    let mut w = Window::new(None, [1280, 800]);
    let game = game();
    let t = thing(&game, "sta/0x07");
    let bytes = t.write(Light::Game, t.first_look()).expect("saved").bytes;
    let bytes = with_description(&bytes, |d| {
        for n in d["nodes"].as_array_mut().into_iter().flatten() {
            n["extras"]["tmds"]["block"] = "sta/0xfe".into();
        }
    });
    let mut v = viewer(&w, &bytes, Some(&game));
    frames(&mut w, v.as_mut(), &bytes);
    for says in [
        "260 triangles",
        "There is nothing to compare it with: Stadium has no block 0xfe.",
    ] {
        assert!(w.text.contains(says), "{says}:\n{}", w.text);
    }
}

fn without_notes(file: &[u8], more: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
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
    with_description(file, |d| {
        bare(d);
        more(d);
    })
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

/// See above: only with `TMDS_GLB_DIR`.
#[test]
#[ignore = "needs TMDS_ROM; looks only at what is in TMDS_GLB_DIR"]
fn files_that_are_there() {
    let game = game();
    let Some(dir) = std::env::var_os("TMDS_GLB_DIR").filter(|d| !d.is_empty()) else {
        eprintln!("SKIPPED files_that_are_there: TMDS_GLB_DIR is not set, so nothing is checked");
        return;
    };
    let Some(gpu) = crate::test_gpu::gpu("files_that_are_there") else {
        return;
    };
    let mut w = Window::new(Some(&gpu), [1280, 800]);
    // Those of `tests/blender.rs`; else anybody's, only for looking at.
    let from_blender = std::path::Path::new(&dir).join("block.glb").is_file();
    for f in std::fs::read_dir(dir).expect("TMDS_GLB_DIR").flatten() {
        let path = f.path();
        if path.extension().is_none_or(|e| e != "glb") {
            continue;
        }
        let bytes = std::fs::read(&path).expect("a file");
        let mut v = viewer(&w, &bytes, Some(&game));
        frames(&mut w, v.as_mut(), &bytes);
        let name = path
            .file_stem()
            .expect("a name")
            .to_string_lossy()
            .into_owned();
        println!("--- {name}\n{}", w.text);
        if from_blender {
            assert!(w.text.contains("Compared with the game's"), "{name}");
            let has_notes = !name.ends_with("_unticked") && name != "block";
            assert_eq!(w.text.contains(LEAVE), has_notes, "{name}");
            assert_eq!(
                w.text
                    .contains("Painted: start_track. It keeps your colours"),
                name == "painted",
                "{name}"
            );
        }
        shoot(&mut w, &gpu, v.as_mut(), &bytes, &format!("app_{name}"));
    }
}
