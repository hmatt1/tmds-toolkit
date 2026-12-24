//! A changed block on the game's own tracks, through the view's real UI (ignored by default; these fail, never pass, without `TMDS_ROM`). Whether a drive is the
//! same with it is in `drive_tests.rs`. With the `review-renders` feature pictures go to `TMDS_RENDER_DIR`; `TMDS_GLB_DIR` with the files of tmds-models'
//! `tests/blender.rs` adds real ones, and without it that part says that it was skipped.

use std::collections::BTreeSet;
use std::rc::Rc;

use tmds_core::pieces::{Catalog, Environment};
use tmds_core::tracks::TimeOfDay;
use tmds_models::open::{Opening, open};
use tmds_models::things::{self, BlockLook};
use tmds_models::{Light, race_colours};
use tmds_render::presets::Preset;

use super::camera::Mode;
use super::film::{FilmOrder, Shown};
use super::film_tests::{gpu, pixels, settle_whole};
use super::ghost_tests::rom_view;
use super::my_block::ChangedBlock;
use super::view_tests::{assert_no_gpu_errors, picture};
use super::{DataState, TracksView};
use crate::test_ui::Window;
use crate::viewers::SourceView as _;

/// A block of the game as a `.glb`: as we write it, or as another program leaves it.
pub fn saved(
    v: &TracksView,
    (environment, id): (Environment, u8),
    raised: Option<usize>,
    by_us: bool,
) -> Vec<u8> {
    let DataState::Ready(data) = &v.state else {
        panic!("the data is not read")
    };
    let read = |p: &str| v.library.read(p);
    let light = Preset::Race(race_colours(&read).expect("colours")[environment.index()]);
    let look = BlockLook {
        raised,
        ..BlockLook::default()
    };
    // Turned, so that it has to be turned back.
    let catalog: &Catalog = &data.library.catalog;
    let piece = &catalog.env(environment).pieces[&id];
    let at = crate::blocks::scene::piece_transform(catalog, piece, 1);
    let t = things::block((environment, id), look, at, light, catalog, &read).expect("a block");
    let file = t.write(Light::Game, t.first_look()).expect("saved").bytes;
    if by_us {
        return file;
    }
    changed(&file, |d| {
        d["asset"]["generator"] = "another program".into();
        for m in d["meshes"].as_array_mut().into_iter().flatten() {
            for p in m["primitives"].as_array_mut().into_iter().flatten() {
                p.as_object_mut().expect("an object").remove("extras");
            }
        }
    })
}

pub fn changed(file: &[u8], change: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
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

/// All of it this much higher, as somebody moves it in Blender.
pub fn lifted(file: &[u8], by: f64) -> Vec<u8> {
    changed(file, |d| {
        for n in d["nodes"].as_array_mut().into_iter().flatten() {
            if n.get("mesh").is_some() {
                let y = n["translation"][1].as_f64().unwrap_or(0.0);
                if n.get("translation").is_none() {
                    n["translation"] = serde_json::json!([0, 0, 0]);
                }
                n["translation"][1] = (y + by).into();
            }
        }
    })
}

pub fn block(bytes: Vec<u8>) -> Rc<ChangedBlock> {
    let opened = open(&bytes, &Opening::default()).expect("a file");
    Rc::new(ChangedBlock {
        subject: opened.subject().expect("its notes"),
        opened: Rc::new(opened),
        bytes,
        leaves_colours: false,
        painted: BTreeSet::new(),
    })
}

fn select(w: &mut Window, v: &mut TracksView, track: &str) {
    v.select(track).unwrap_or_else(|e| panic!("{track}: {e}"));
    settle_whole(w, v);
}

/// The picture again, with whatever has been changed.
fn again(w: &mut Window, v: &mut TracksView) -> Vec<u8> {
    v.screen.render_needed = true;
    settle_whole(w, v);
    assert_no_gpu_errors(v);
    picture(v).rgba
}

fn differ(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len());
    let pairs = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
    pairs.filter(|(a, b)| a != b).count()
}

/// Blocks that nobody has changed, in the place of the game's: not one pixel is another one, at any time of day, turned as they are there, near and from afar, and at the
/// start with each of its lamps.
#[test]
#[ignore = "needs TMDS_ROM"]
fn an_untouched_block_changes_no_pixel() {
    let Some(shared) = gpu("an_untouched_block_changes_no_pixel") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1100, 700]);
    let mut v = rom_view(&w);
    use Environment::{Desert, Rally, Stadium};
    // On the ground, above it, with things to see through, and the start of each environment.
    for (track, block_of) in [
        ("sta/easy/1", Some(((Stadium, 0x73), Some(0)))),
        ("sta/practice/0", Some(((Stadium, 0x89), Some(0)))),
        ("sta/medium/4", Some(((Stadium, 0x87), None))),
        ("des/medium/4", Some(((Desert, 0x22), Some(0)))),
        ("ral/practice/4", Some(((Rally, 0x2d), Some(0)))),
        ("sta/practice/0", None),
        ("des/practice/0", None),
        ("ral/practice/0", None),
    ] {
        select(&mut w, &mut v, track);
        let is_start = block_of.is_none();
        // With the countdown, the amber lamp is lit in its last second.
        v.playback.run(tmds_session::PlaybackSet {
            countdown: Some(true),
            ..tmds_session::PlaybackSet::of()
        });
        let (block_of, raised) = block_of.unwrap_or_else(|| {
            let track = &v.opened.as_ref().expect("a track").track;
            let start = track.placement.start.expect("a start");
            let p = &track.placement.pieces[start];
            ((track.table.environment, p.id), p.raised.then_some(0))
        });
        for by_us in [true, false] {
            let file = saved(&v, block_of, raised, by_us);
            v.show_block(&block(file));
            settle_whole(&mut w, &mut v);
            let o = v.opened.as_ref().expect("a track");
            // It is here, so nobody is taken away.
            assert_eq!(o.track.source.name(), track);
            assert!(w.text.contains("Your block is here"), "{track}: {}", w.text);
            for time in TimeOfDay::ALL {
                v.set_time_of_day(time);
                let mut lamps = Vec::new();
                for (mode, seconds) in [
                    (Mode::Overview, 0.0),
                    (Mode::Start, -2.9),
                    (Mode::Start, -0.5),
                    (Mode::Start, 0.5),
                ] {
                    v.playback.seek(seconds * 60.0);
                    v.set_mode(mode);
                    let mut shoot = |is_shown| {
                        v.screen.picture.my_block.as_mut().expect("it").is_shown = is_shown;
                        again(&mut w, &mut v)
                    };
                    let (games, mine) = (shoot(false), shoot(true));
                    let b = v.screen.picture.my_block.as_ref().expect("it");
                    assert!(b.is_drawn(), "{track}: it is on the graphics card");
                    let what = format!(
                        "{track} {block_of:?}, by us: {by_us}, {time:?}, {mode:?}, {seconds}"
                    );
                    let off = differ(&mine, &games);
                    println!("{what}: {off} pixels differ");
                    assert_eq!(off, 0, "{what}");
                    if mode == Mode::Start {
                        lamps.push((v.start_lamp(), games));
                    }
                }
                if is_start {
                    println!("SAY {track} {time:?}: {:?}", [0, 1, 2].map(|i| lamps[i].0));
                    for (a, b) in [(0, 1), (1, 2), (0, 2)] {
                        assert_ne!(lamps[a].0, lamps[b].0, "{track}: each lamp was lit");
                    }
                }
            }
            v.screen.picture.my_block = None;
        }
    }
}

/// What is said, the way there and back, and what happens when the track is placed anew.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_line_says_what_is_whose() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = rom_view(&w);
    let stadium = |id| (Environment::Stadium, id);
    select(&mut w, &mut v, "des/practice/0");
    // Nothing is said while there is none.
    assert!(!w.text.contains("Your block"));
    let finish = saved(&v, stadium(0x07), None, false);
    // It is not on the open track: the first one that has it is opened.
    v.show_block(&block(finish.clone()));
    settle_whole(&mut w, &mut v);
    let track = v.opened.as_ref().expect("a track").track.source.name();
    assert!(track.starts_with("sta/practice/"), "{track}");
    for says in [
        "Your block is here once",
        "Only the look is yours: cars drive on the game's block, and times and medals stay.",
    ] {
        assert!(w.text.contains(says), "{says}: {}", w.text);
    }
    // The road is where it was.
    assert!(!w.text.contains("What one drives on"), "{}", w.text);
    w.click("Show the game's", |ui| v.ui(ui));
    settle_whole(&mut w, &mut v);
    assert!(
        w.text.contains("Hidden for now: your block is here once"),
        "{}",
        w.text
    );
    w.click("Show yours", |ui| v.ui(ui));
    // On a track without it.
    select(&mut w, &mut v, "ral/practice/0");
    assert!(
        w.text.contains("Your block isn't on this track."),
        "{}",
        w.text
    );
    w.click("Go to one that has it", |ui| v.ui(ui));
    settle_whole(&mut w, &mut v);
    assert_eq!(
        v.opened.as_ref().expect("a track").track.source.name(),
        track
    );
    w.click("Take it away", |ui| v.ui(ui));
    settle_whole(&mut w, &mut v);
    assert!(!w.text.contains("Your block"), "{}", w.text);

    // The road is higher than cars drive.
    v.show_block(&block(lifted(&finish, 1.0)));
    settle_whole(&mut w, &mut v);
    assert!(
        w.text.contains("What one drives on isn't where you see it"),
        "{}",
        w.text
    );
    // On a phone, too, and the picture has room.
    w.size = [390, 760];
    settle_whole(&mut w, &mut v);
    assert!(w.text.contains("Only the look is yours"), "{}", w.text);
}

/// Another picture of the balloon places the track anew. Whatever stands on it stays.
#[test]
#[ignore = "needs TMDS_ROM"]
fn it_stays_when_the_track_is_placed_anew() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = rom_view(&w);
    // A track with a balloon, and the balloon itself.
    let entries: Vec<_> = match &v.state {
        DataState::Ready(d) => d.entries.iter().map(|e| e.source).collect(),
        _ => panic!("the data is not read"),
    };
    let mut found = None;
    for source in entries {
        v.open(source);
        let track = &v.opened.as_ref().expect("a track").track;
        let mut all = track.placement.pieces.iter();
        let balloon = all.find(|p| p.raised && p.model.to_ascii_lowercase().contains("/balloon"));
        if let Some(p) = balloon {
            found = Some((source, (track.table.environment, p.id)));
            break;
        }
    }
    let (source, balloon) = found.expect("a balloon");
    v.open(source);
    settle_whole(&mut w, &mut v);
    let file = saved(&v, balloon, Some(0), false);
    v.show_block(&block(file));
    settle_whole(&mut w, &mut v);
    let count = |w: &Window| w.text.contains("Your block is here");
    assert!(count(&w), "{}", w.text);
    for variant in [1, 2, 0] {
        v.options.balloon_variant = variant;
        v.place(source, Some(v.time_of_day));
        settle_whole(&mut w, &mut v);
        assert!(count(&w), "picture {variant}: {}", w.text);
        let p = &v.screen.picture;
        let (track, stage) = (
            &v.opened.as_ref().expect("a track").track,
            p.stage().expect("a stage"),
        );
        let places = p.my_block.as_ref().expect("it").places(track, &stage.plan);
        assert!(!places.is_empty(), "picture {variant}: it is drawn");
    }
}

/// A film has what the window shows: theirs, or the game's.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_film_has_the_block_of_the_window() {
    let Some(shared) = gpu("a_film_has_the_block_of_the_window") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [900, 700]);
    let mut v = rom_view(&w);
    select(&mut w, &mut v, "sta/practice/0");
    let file = lifted(
        &saved(&v, (Environment::Stadium, 0x89), Some(0), false),
        3.0,
    );
    v.show_block(&block(file));
    v.set_mode(Mode::Overview);
    settle_whole(&mut w, &mut v);
    let order = FilmOrder {
        size: (640, 360),
        rate: tmds_video::Ratio { num: 60, den: 1 },
        countdown: false,
        shown: Shown::default(),
        music: false,
    };
    let at = tmds_video::Moment {
        step: 60,
        part: 0,
        of: 1,
    };
    let shoot = |v: &TracksView| {
        let film = v
            .race_film(&w.ctx, &order)
            .unwrap_or_else(|e| panic!("{e}"));
        pixels(&shared, &film, 0, at)
    };
    let mine = shoot(&v);
    // What the window does after that is not in it.
    v.screen.picture.my_block.as_mut().expect("it").is_shown = false;
    let games = shoot(&v);
    v.screen.picture.my_block = None;
    let none = shoot(&v);
    assert_eq!(differ(&games, &none), 0, "the game's is the game's");
    assert!(differ(&mine, &games) > 200, "{}", differ(&mine, &games));
}

/// A block with more and more triangles on its many places: how long a picture takes, and that it is said. Prints numbers.
#[test]
#[ignore = "needs TMDS_ROM"]
fn how_long_large_blocks_take() {
    let Some(shared) = gpu("how_long_large_blocks_take") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1920, 1080]);
    let mut v = rom_view(&w);
    println!("SAY on {}", shared.adapter.get_info().name);
    select(&mut w, &mut v, "sta/easy/1");
    let game = saved(&v, (Environment::Stadium, 0x73), Some(0), false);
    // Up to 170,000 in each was measured once (model-import.md 13). A card that others need as well is not to be filled every time.
    for per_block in [0usize, 2_000, 30_000, 60_000] {
        if per_block > 0 {
            let begun = web_time::Instant::now();
            v.show_block(&block(finer(&game, per_block)));
            v.set_mode(Mode::Overview);
            v.reset_overview();
            settle_whole(&mut w, &mut v);
            println!(
                "SAY {per_block} triangles are there after {:?}",
                begun.elapsed()
            );
        }
        v.set_mode(Mode::Overview);
        v.reset_overview();
        settle_whole(&mut w, &mut v);
        let here = v.my_block_count();
        // Whole pictures, each waited for.
        let mut all: Vec<f64> = Vec::new();
        for _ in 0..24 {
            v.screen.render_needed = true;
            let begun = web_time::Instant::now();
            w.frame(Vec::new(), |ui| v.ui(ui));
            shared
                .device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("polls");
            all.push(begun.elapsed().as_secs_f64() * 1e3);
        }
        all.sort_by(f64::total_cmp);
        println!(
            "SAY {per_block} triangles in {here} places: {:.2} million, {:.1} ms a picture (slowest {:.1})",
            (per_block * here) as f64 / 1e6,
            all[all.len() / 2],
            all[all.len() - 1]
        );
        assert_no_gpu_errors(&v);
        let is_said = w.text.contains("too much for many computers");
        assert_eq!(is_said, per_block * here > 2_000_000, "{per_block}");
    }
}

/// The same block with a fine sheet of so many triangles over it.
fn finer(file: &[u8], triangles: usize) -> Vec<u8> {
    let side = ((triangles / 2) as f64).sqrt() as usize;
    let (mut places, mut list): (Vec<f32>, Vec<u32>) = (Vec::new(), Vec::new());
    for z in 0..=side {
        for x in 0..=side {
            let [a, b] = [x, z].map(|v| v as f32 / side as f32 * 30.0 - 15.0);
            places.extend([a, 1.0 + (a * 0.7).sin() * (b * 0.6).cos(), b]);
        }
    }
    let wide = side as u32 + 1;
    for z in 0..side as u32 {
        for x in 0..side as u32 {
            let i = z * wide + x;
            list.extend([i, i + wide, i + 1, i + 1, i + wide, i + wide + 1]);
        }
    }
    let long = u32::from_le_bytes(file[12..16].try_into().expect("four")) as usize;
    let mut d: serde_json::Value = serde_json::from_slice(&file[20..20 + long]).expect("JSON");
    let mut bin = file[28 + long..].to_vec();
    let add = |d: &mut serde_json::Value, key: &str, v: serde_json::Value| {
        let all = d[key].as_array_mut().expect("a list");
        all.push(v);
        all.len() - 1
    };
    let at = bin.len();
    bin.extend(places.iter().flat_map(|v| v.to_le_bytes()));
    let view = add(
        &mut d,
        "bufferViews",
        serde_json::json!({"buffer": 0, "byteOffset": at, "byteLength": bin.len() - at}),
    );
    let position = add(
        &mut d,
        "accessors",
        serde_json::json!({"bufferView": view, "componentType": 5126, "count": places.len() / 3, "type": "VEC3"}),
    );
    let at = bin.len();
    bin.extend(list.iter().flat_map(|v| v.to_le_bytes()));
    let view = add(
        &mut d,
        "bufferViews",
        serde_json::json!({"buffer": 0, "byteOffset": at, "byteLength": bin.len() - at}),
    );
    let indices = add(
        &mut d,
        "accessors",
        serde_json::json!({"bufferView": view, "componentType": 5125, "count": list.len(), "type": "SCALAR"}),
    );
    let material = add(
        &mut d,
        "materials",
        serde_json::json!({"name": "Fine", "doubleSided": true}),
    );
    let piece = serde_json::json!({"attributes": {"POSITION": position}, "indices": indices, "material": material});
    d["meshes"][0]["primitives"]
        .as_array_mut()
        .expect("pieces")
        .push(piece);
    d["buffers"][0]["byteLength"] = bin.len().into();
    let mut text = d.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend(((28 + text.len() + bin.len()) as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    out
}

/// Real files out of Blender on the track, as pictures.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM, TMDS_GLB_DIR and TMDS_RENDER_DIR"]
fn pictures_of_changed_blocks() {
    use super::ghost_lines::renders;
    let Some(dir) = std::env::var_os("TMDS_GLB_DIR").filter(|d| !d.is_empty()) else {
        eprintln!("SKIPPED pictures_of_changed_blocks: TMDS_GLB_DIR is not set");
        return;
    };
    let Some(shared) = gpu("pictures_of_changed_blocks") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1280, 800]);
    let mut v = rom_view(&w);
    for name in ["corners", "photo", "painted"] {
        let bytes =
            std::fs::read(std::path::Path::new(&dir).join(format!("{name}.glb"))).expect("a file");
        let mut b = Rc::into_inner(block(bytes)).expect("ours alone");
        if name == "painted" {
            b.painted = ["start_track".to_owned()].into();
        }
        v.show_block(&Rc::new(b));
        settle_whole(&mut w, &mut v);
        let file = renders::folder().join(format!("on_track_{name}.png"));
        renders::shoot(&w, &shared, &file, |ui| v.ui(ui));
        assert!(w.text.contains("Your block is here"), "{}", w.text);
    }
    // Where the road is no longer what one drives on, in a window and on a phone.
    let file = lifted(
        &saved(&v, (Environment::Stadium, 0x89), Some(0), false),
        1.0,
    );
    v.show_block(&block(file));
    settle_whole(&mut w, &mut v);
    for (size, name) in [([1280, 800], "lifted"), ([390, 760], "lifted_phone")] {
        w.size = size;
        settle_whole(&mut w, &mut v);
        let file = renders::folder().join(format!("on_track_{name}.png"));
        renders::shoot(&w, &shared, &file, |ui| v.ui(ui));
        assert!(
            w.text.contains("What one drives on isn't where you see it"),
            "{}",
            w.text
        );
    }
}
