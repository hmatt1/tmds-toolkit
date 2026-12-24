//! An opened `.glb` through the viewer's real UI: a made-up one without a ROM; a changed block beside its original against the user's own ROM (ignored by
//! default; it fails, never passes, without `TMDS_ROM`). With the `review-renders` feature pictures go to `TMDS_RENDER_DIR`, also of the files in
//! `TMDS_GLB_DIR`, such as `tests/blender.rs` of tmds-models leaves there.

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
        "1 % of the 2048 triangles",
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

fn thing(game: &RomSource, name: &str) -> Thing {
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
        for says in [says, "Compared with the game's", "Nothing is different."] {
            assert!(w.text.contains(says), "{name}, {says}:\n{}", w.text);
        }
        // A car needs none beside it.
        assert_eq!(w.text.contains(CAR), name != "rally/3");
        shoot(&mut w, &gpu, v.as_mut(), &bytes, &name.replace('/', "_"));
        // Without the game it stands alone, and it is said how it would not.
        let mut v = viewer(&w, &bytes, None);
        frames(&mut w, v.as_mut(), &bytes);
        assert!(!w.text.contains("Compared"), "{}", w.text);
        assert!(w.text.contains("Add your game"), "{}", w.text);
        // On a phone the details are behind a button.
        w.size = [390, 700];
        frames(&mut w, v.as_mut(), &bytes);
        assert!(!w.text.contains("On a DS") && w.text.contains("Reset view"));
        w.click("Details", |ui| v.ui(ui, &bytes));
        assert!(w.text.contains("On a DS"), "{}", w.text);
        w.size = [1280, 800];
    }
    let Some(dir) = std::env::var_os("TMDS_GLB_DIR").filter(|d| !d.is_empty()) else {
        return;
    };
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
        }
        shoot(&mut w, &gpu, v.as_mut(), &bytes, &format!("app_{name}"));
    }
}
