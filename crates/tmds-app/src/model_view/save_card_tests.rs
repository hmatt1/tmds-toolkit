//! *Save as 3D model…* through the views' real UI: a made-up model without a ROM; a block, a car and a track against the user's own ROM (ignored by
//! default; it fails, never passes, without `TMDS_ROM`). With the `review-renders` feature pictures of the card go to `TMDS_RENDER_DIR`.

use std::rc::Rc;

use tmds_models::{Document, Reading, read};

use super::save_card::take_saved;
use super::synth;
use crate::data_source::{DataSource, LoadedFile};
use crate::rom_source::RomSource;
use crate::test_gpu::Gpu;
use crate::test_ui::{Patience, Window};
use crate::viewers::{OpenContext, SourceContext, SourceView};
use tmds_models::Layer;

const BUTTON: &str = "Save as 3D model\u{2026}";
const SAVE: &str = "Save\u{2026}";

/// The file that was saved last, and its name.
fn saved() -> (String, Document) {
    let (name, bytes) = take_saved().pop().expect("a file");
    let d = read(&bytes, Reading::Others).unwrap_or_else(|e| panic!("{name}: {e}"));
    (name, d)
}

#[test]
fn a_made_up_model_is_saved_as_it_is_shown() {
    let mut w = Window::new(None, [1000, 700]);
    let bytes = synth::Spec::new(2).with_tex0().build();
    let cx = OpenContext {
        path: "thing.nsbmd",
        bytes: &bytes,
        source: None,
        game: None,
        render_state: None,
    };
    let mut tabs = super::open(&cx);
    let mut v = tabs.remove(0);
    for _ in 0..3 {
        w.frame(Vec::new(), |ui| v.ui(ui, &bytes));
    }
    assert!(!w.text.contains("Blender"), "{}", w.text);
    assert!(!crate::keys::is_asked(&w.ctx));
    w.click(BUTTON, |ui| v.ui(ui, &bytes));
    // Its first frame is only measured.
    w.frame(Vec::new(), |ui| v.ui(ui, &bytes));
    assert!(crate::keys::is_asked(&w.ctx), "R begins no drive under it");
    for says in [
        "for programs like Blender and Godot",
        "Light and reflections stay as you see them now.",
        "The models belong to the makers of the game they are from.",
    ] {
        assert!(w.text.contains(says), "{says}:\n{}", w.text);
    }
    // Only what there is to choose.
    for no in ["collision", "distance", "surroundings"] {
        assert!(!w.text.contains(no), "{no}");
    }
    w.click(SAVE, |ui| v.ui(ui, &bytes));
    assert!(w.text.contains("Saved as model.glb."), "{}", w.text);
    let (name, d) = saved();
    assert_eq!((name.as_str(), d.name.as_str()), ("model.glb", "model"));
    assert_eq!(d.models[0].meshes.len(), 2);

    w.click("Light of the other program", |ui| v.ui(ui, &bytes));
    let says = "Reflections stay as you see them now.";
    assert!(w.text.contains(says), "{}", w.text);
    w.click(SAVE, |ui| v.ui(ui, &bytes));
    saved();
    // Escape closes the card, and so does its button.
    for closes in [true, false] {
        if closes {
            let key = eframe::egui::Event::Key {
                key: eframe::egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            };
            w.frame(vec![key], |ui| v.ui(ui, &bytes));
        } else {
            w.click(BUTTON, |ui| v.ui(ui, &bytes));
            w.frame(Vec::new(), |ui| v.ui(ui, &bytes));
            w.click("Close", |ui| v.ui(ui, &bytes));
        }
        w.frame(Vec::new(), |ui| v.ui(ui, &bytes));
        assert!(!w.text.contains("Blender"), "{}", w.text);
        w.frame(Vec::new(), |ui| v.ui(ui, &bytes));
        assert!(!crate::keys::is_asked(&w.ctx), "it is gone");
    }
}

/// What is not in the file is said once it is saved, and not before.
#[test]
fn the_card_says_what_is_missing() {
    let mut w = Window::new(None, [1000, 700]);
    // Pictures that nobody has, and a shape that breaks off.
    let bytes = synth::Spec::new(2).build();
    let cx = OpenContext {
        path: "thing.nsbmd",
        bytes: &bytes,
        source: None,
        game: None,
        render_state: None,
    };
    let mut v = super::open(&cx).remove(0);
    for _ in 0..3 {
        w.frame(Vec::new(), |ui| v.ui(ui, &bytes));
    }
    w.click(BUTTON, |ui| v.ui(ui, &bytes));
    w.frame(Vec::new(), |ui| v.ui(ui, &bytes));
    let says = "pictures were not found, so their places are plain.";
    assert!(!w.text.contains(says), "{}", w.text);
    w.click(SAVE, |ui| v.ui(ui, &bytes));
    assert!(w.text.contains(says), "{}", w.text);
    saved();
}

fn game(w: &Window) -> SourceContext {
    let path = match std::env::var_os("TMDS_ROM") {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => panic!("TMDS_ROM is not set: this test needs the ROM; see docs/development.md"),
    };
    let bytes = std::fs::read(&path).expect("reading TMDS_ROM");
    let sha1 = tmds_core::rom::sha1_hex(&bytes);
    let rom = RomSource::try_new(LoadedFile::new("rom.nds".into(), bytes, sha1));
    let rom = Rc::new(rom.map_err(|(_, r)| r).expect("the supported ROM opens"));
    let source: Rc<dyn DataSource> = rom.clone();
    SourceContext {
        rom,
        source,
        render_state: w.render_state.clone(),
        studio: w.host.studio(),
        films: Default::default(),
    }
}

/// A picture of the window, for looking at.
#[cfg(feature = "review-renders")]
fn shoot(w: &mut Window, gpu: &Gpu, v: &mut dyn SourceView, name: &str) {
    use crate::tracks::ghost_lines::renders;
    if std::env::var_os("TMDS_RENDER_DIR").is_some() {
        // It fades in.
        for _ in 0..30 {
            w.frame(Vec::new(), |ui| v.ui(ui));
        }
        let file = renders::folder().join(format!("{name}.png"));
        renders::shoot(w, gpu, &file, |ui| v.ui(ui));
    }
}

#[cfg(not(feature = "review-renders"))]
fn shoot(_: &mut Window, _: &Gpu, _: &mut dyn SourceView, _: &str) {}

/// Turns the view with the mouse while the card is open, and saves again.
fn turn_and_save(w: &mut Window, v: &mut dyn SourceView) -> Document {
    use eframe::egui::{Event, Modifiers, PointerButton, pos2};
    w.click(BUTTON, |ui| v.ui(ui));
    w.frame(Vec::new(), |ui| v.ui(ui));
    let from = pos2(500.0, 350.0);
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    w.frame(vec![Event::PointerMoved(from)], |ui| v.ui(ui));
    w.frame(vec![press(from, true)], |ui| v.ui(ui));
    let to = pos2(620.0, 350.0);
    w.frame(vec![Event::PointerMoved(to)], |ui| v.ui(ui));
    w.frame(vec![press(to, false)], |ui| v.ui(ui));
    w.click(SAVE, |ui| v.ui(ui));
    let (_, d) = saved();
    w.click("Close", |ui| v.ui(ui));
    d
}

/// Shows it, opens the card, ticks what is to be ticked, and saves.
fn save(
    w: &mut Window,
    gpu: &Gpu,
    v: &mut dyn SourceView,
    (what, ticks): (&str, &[&str]),
) -> (String, Document) {
    v.select(what).unwrap_or_else(|e| panic!("{what}: {e}"));
    let out = save_shown(w, gpu, v, (what, ticks));
    // It has windows, and the card says after saving what became of them.
    let is_said = w.text.contains("Reflections stand still.");
    assert_eq!(
        is_said,
        what == "rally/3" || what == "sta/easy/0",
        "{what}: {}",
        w.text
    );
    w.click("Close", |ui| v.ui(ui));
    out
}

/// The same with what is shown already.
fn save_shown(
    w: &mut Window,
    gpu: &Gpu,
    v: &mut dyn SourceView,
    (what, ticks): (&str, &[&str]),
) -> (String, Document) {
    let patience = Patience::new();
    let mut calm = 0;
    let mut is_folded = true;
    while calm < 5 {
        w.frame(Vec::new(), |ui| v.ui(ui));
        // With a track it is not among the first things.
        if is_folded && w.find(BUTTON).is_none() && w.find("More options").is_some() {
            is_folded = false;
            w.click("More options", |ui| v.ui(ui));
        }
        let is_ready = w.find(BUTTON).is_some() && !w.text.contains("Building the track");
        calm = if is_ready { calm + 1 } else { 0 };
        patience.check(what);
    }
    w.click(BUTTON, |ui| v.ui(ui));
    for t in ticks {
        w.click(t, |ui| v.ui(ui));
    }
    w.click(SAVE, |ui| v.ui(ui));
    let name = what.replace('/', "_");
    shoot(w, gpu, v, &format!("card_{name}"));
    let out = saved();
    assert!(w.text.contains(&format!("Saved as {}.", out.0)), "{what}");
    out
}

const SHAPE: &str = "With its collision shape";
const SIMPLE: &str = "With the simple models for the distance";
const AROUND: &str = "With sky, ground and surroundings";

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_a_car_and_a_track_are_saved() {
    let Some(gpu) = crate::test_gpu::gpu("a_block_a_car_and_a_track_are_saved") else {
        return;
    };
    let mut w = Window::new(Some(&gpu), [1280, 800]);
    let cx = game(&w);

    let mut v = crate::blocks::open(&cx);
    let (name, d) = save(&mut w, &gpu, v.as_mut(), ("sta/0x07", &[SHAPE]));
    assert_eq!(name, "FinishDonut.glb");
    let layers = |d: &Document| d.nodes.iter().map(|n| n.layer).collect::<Vec<_>>();
    assert_eq!(layers(&d), [Layer::Seen, Layer::Collision]);
    // The card does not lie over the block, so it can be turned, and the light is another one then.
    let turned = turn_and_save(&mut w, v.as_mut());
    assert_eq!(turned.nodes, d.nodes);
    assert!(turned.models != d.models, "it was not turned");
    // The choice stays: now both.
    let (name, d) = save(&mut w, &gpu, v.as_mut(), ("sta/0x07", &[SIMPLE]));
    assert_eq!(name, "FinishDonut.glb");
    let all = [Layer::Seen, Layer::Collision, Layer::Distance];
    assert_eq!(layers(&d), all);
    drop(v);

    let mut v = crate::cars::open(&cx);
    let (name, d) = save(&mut w, &gpu, v.as_mut(), ("rally/3", &[]));
    assert_eq!(name, "Rally_car_skin_3.glb");
    assert_eq!(d.nodes.len(), 5);
    assert!(!w.text.contains(SHAPE), "cars have none");
    drop(v);

    // High enough for all of *More options*.
    w.size = [1280, 1100];
    let mut v = crate::tracks::open(&cx);
    let (name, d) = save(&mut w, &gpu, v.as_mut(), ("sta/easy/0", &[]));
    assert_eq!(name, "Stadium_B1.glb");
    let has = |d: &Document, n: &str| d.nodes.iter().any(|x| x.name == n);
    assert!(
        ["Start", "Finish", "Checkpoint 1"]
            .iter()
            .all(|n| has(&d, n))
    );
    assert!(!has(&d, "Sky"));
    let (_, d) = save(&mut w, &gpu, v.as_mut(), ("sta/easy/0", &[AROUND]));
    assert!(has(&d, "Sky") && has(&d, "Ground"));
}

/// A puzzle as it is given, a track out of a save and one that is built here. The last two are called only by what they are, and the same is said of the makers.
#[test]
#[ignore = "needs TMDS_ROM"]
fn tracks_of_ones_own_and_puzzles_are_saved() {
    use tmds_core::custom::PackedTrack;
    use tmds_core::save::SaveFile;
    use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource};
    let Some(gpu) = crate::test_gpu::gpu("tracks_of_ones_own_and_puzzles_are_saved") else {
        return;
    };
    // High enough for all that is said of a track of one's own, and for *More options* below it.
    let mut w = Window::new(Some(&gpu), [1280, 1800]);
    let cx = game(&w);
    let mut v = crate::tracks::open(&cx);
    let blocks = |d: &Document| {
        let all = d.nodes.iter().filter(|n| n.layer == Layer::Seen);
        let mut all: Vec<_> = all.map(|n| n.name.clone()).collect();
        all.sort();
        all
    };
    let (name, d) = save(&mut w, &gpu, v.as_mut(), ("puz/easy/0", &[]));
    assert_eq!(
        (name.as_str(), d.name.as_str()),
        ("Puzzle_B1.glb", "Puzzle B1")
    );
    let (_, theirs) = save(&mut w, &gpu, v.as_mut(), ("sta/easy/0", &[]));

    // The same blocks, saved in the game.
    let easy = TrackSource::parse("sta/easy/0").expect("a race");
    let track = cx.rom.with_views(|rom, vfs| {
        let library = TrackLibrary::from_rom(rom, vfs).expect("its tracks");
        library.load(vfs, &easy, PlaceOptions::default())
    });
    let mine = crate::tracks::saved(&track.expect("the ROM").expect("placed"), "ANNA");
    let mut image = crate::test_saves::Image::default();
    image.save(3, &mine.pack());
    let bytes = image.build();
    let saves = [crate::viewers::OpenSave {
        id: 1,
        call: "s1".into(),
        name: "Annas save".into(),
        save: Rc::new(SaveFile::parse(&bytes).expect("a save")),
        bytes: Rc::new(bytes),
        sha1: "1".into(),
        source: None,
        kept: None,
    }];
    assert!(v.set_saves(&saves, Some(1)));
    let is = PackedTrack::decode(&mine.pack()).expect("a track");
    let is = is.identity().expect("an environment");
    let made = serde_json::json!({ "of": "des/easy/1", "name": "Annas Berg" });
    let copied = |w: &Window, what: serde_json::Value| {
        let mut s = w.host.shell().session();
        s.call(tmds_session::Caller::Person, "build.copy", what)
            .expect("a copy");
        s.own_track("last", tmds_session::Caller::Person)
            .expect("a name")
            .expect("a track")
            .packed
            .identity()
            .expect("an environment")
    };
    for (track, is_same) in [(Some(is), true), (None, false)] {
        let track = track.unwrap_or_else(|| {
            // A copy is made of what is shown.
            v.select("des/easy/1").expect("a race");
            w.frame(Vec::new(), |ui| v.ui(ui));
            copied(&w, made.clone())
        });
        assert!(v.open_track(track));
        let what = track.name();
        let (name, d) = save_shown(&mut w, &gpu, v.as_mut(), (&what, &[]));
        let env = track.folder_environment.expect("its own").name();
        assert_eq!(name, format!("{env}_track.glb"));
        assert_eq!(d.name, format!("{env} track"));
        assert_eq!(blocks(&d) == blocks(&theirs), is_same, "{what}");
        assert!(
            w.text
                .contains("The models belong to the makers of the game they are from.")
        );
        let (_, bytes) = (name, format!("{d:?}"));
        assert!(!bytes.contains("ANNA") && !bytes.contains("Annas"));
        w.click("Close", |ui| v.ui(ui));
    }
}
