//! The game's cameras in the view: the list, the key, the car that is not drawn on board; and beside pictures of the real game, for which the same
//! buttons are driven here. The pictures show the game: with `TMDS_PICTURES_OUT`, a folder, ours are written there beside them, not into the
//! repository.

use std::path::{Path, PathBuf};

use eframe::egui;
use serde_json::json;
use tmds_core::cars::CarLibrary;
use tmds_core::tracks::TimeOfDay;
use tmds_render::RgbaImage;
use tmds_session::made_up::to_base64;
use tmds_session::{Buttons, Caller, CarCamera, GhostKey, GhostsFollow, Habits};
use tmds_sim::{Drive, RunStart, World};

use super::TracksView;
use super::camera::Mode;
use super::ghost_tests::{rom_view, view};
use super::picture::MARKERS;
use super::rom_tests::rom_source;
use super::view_tests::picture;
use crate::test_gpu::gpu;
use crate::test_ui::{Patience, Window};
use crate::viewers::SourceView as _;

/// The row and the picture.
fn ui(v: &mut TracksView, ui: &mut egui::Ui) {
    egui::Panel::top("controls").show(ui, |ui| v.controls(ui));
    v.screen.load(super::LOAD_BUDGET);
    v.ghost_frame(ui);
    v.viewport(ui);
}

fn call(w: &Window, name: &str, params: serde_json::Value) -> serde_json::Value {
    let mut session = w.host.shell().session();
    let done = session.call(Caller::Person, name, params);
    done.unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The button of the camera behind the car is a list once it is chosen, and says which one it is; what is chosen in it is for whoever watches.
#[test]
fn a_camera_is_chosen_in_the_row() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = view(&w);
    for _ in 0..10 {
        w.frame(Vec::new(), |u| ui(&mut v, u));
    }
    assert!(!w.text.contains("On board"));
    w.click("Behind the car", |u| ui(&mut v, u));
    w.frame(Vec::new(), |u| ui(&mut v, u));
    w.click("Behind the car", |u| ui(&mut v, u));
    w.frame(Vec::new(), |u| ui(&mut v, u));
    assert!(w.text.contains("On board in loops"), "{}", w.text);
    w.click("On board in loops", |u| ui(&mut v, u));
    // It stays open for the next choice.
    w.click("Far behind", |u| ui(&mut v, u));
    w.frame(Vec::new(), |u| ui(&mut v, u));
    let c = v.playback.state().stage.cameras;
    assert_eq!((c.camera, c.driving), (CarCamera::Far, Habits::DRIVING));
    assert!(c.watching.loops && !c.watching.jumps);
    // Also while another camera is looked through.
    v.set_mode(Mode::Overview);
    w.frame(Vec::new(), |u| ui(&mut v, u));
    assert!(!w.text.contains("Behind the car"));
    w.click("Far behind", |u| ui(&mut v, u));
    assert_eq!(v.mode, Mode::Follow);
}

/// On board the car that is followed is not drawn, and all others are, in the replay as in the game.
#[test]
fn the_car_under_the_camera_is_not_drawn() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = view(&w);
    for _ in 0..10 {
        w.frame(Vec::new(), |u| ui(&mut v, u));
    }
    v.playback.show([true; 3]);
    // They all drive the same way, and one car hides others in the same place.
    v.playback.hide_overlaps = false;
    v.playback.seek(200.0);
    v.set_mode(Mode::Follow);
    for (camera, is_drawn) in [("near", true), ("bumper", false), ("far", true)] {
        call(&w, "camera.choose", json!({ "camera": camera }));
        w.frame(Vec::new(), |u| ui(&mut v, u));
        let (all, cars) = (v.ghost_cars(), v.cars_in_view());
        let followed = v.playback.focus().map(|(key, _)| key);
        let is_there = cars.iter().any(|c| Some(c.key) == followed);
        assert_eq!(is_there, is_drawn, "{camera}");
        assert!(all.len() > 1 && cars.len() + usize::from(!is_drawn) == all.len());
    }
    // From above it is there again, also right after a picture from on board.
    call(&w, "camera.choose", json!({ "camera": "bumper" }));
    w.frame(Vec::new(), |u| ui(&mut v, u));
    assert_eq!(v.cars_in_view().len(), v.ghost_cars().len() - 1);
    v.set_mode(Mode::Above);
    w.frame(Vec::new(), |u| ui(&mut v, u));
    assert_eq!(v.cars_in_view().len(), v.ghost_cars().len());
}

/// Nor is the smoke of whoever drives, which would come from under the picture; behind the car it is there.
#[test]
fn on_board_there_is_no_smoke_of_the_own_car() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = view(&w);
    let frames = |w: &mut Window, v: &mut TracksView| {
        for _ in 0..10 {
            w.frame(Vec::new(), |u| ui(v, u));
        }
    };
    frames(&mut w, &mut v);
    call(&w, "drive.start", json!({}));
    frames(&mut w, &mut v);
    v.set_mode(Mode::Follow);
    call(&w, "drive.hold", json!({ "accelerate": true }));
    call(&w, "drive.step", json!({ "steps": 420 }));
    call(
        &w,
        "drive.hold",
        json!({ "accelerate": false, "brake": true, "left": true }),
    );
    let has_smoke = |v: &TracksView| !v.playback.state().looks_of_the_driver().puffs.is_empty();
    for _ in 0..200 {
        if has_smoke(&v) {
            break;
        }
        call(&w, "drive.step", json!({ "steps": 1 }));
    }
    assert!(has_smoke(&v), "it brakes hard");
    // The game's camera of a loop would be on board by itself.
    call(&w, "physics.open", json!({}));
    call(&w, "camera.choose", json!({ "camera": "bumper" }));
    for (lab, smokes) in [("physics.open", true), ("physics.close", false)] {
        call(&w, lab, json!({}));
        w.frame(Vec::new(), |u| ui(&mut v, u));
        assert_eq!(v.on_board, !smokes, "{lab}");
        assert_eq!(!v.cars_and_smoke(&[]).1.is_empty(), smokes, "{lab}");
    }
}

/// On board nothing is turned or zoomed by hand, and what was turned before is there again behind the car.
#[test]
fn on_board_nothing_is_turned_by_hand() {
    let mut w = Window::new(None, [1280, 800]);
    let mut v = view(&w);
    for _ in 0..10 {
        w.frame(Vec::new(), |u| ui(&mut v, u));
    }
    v.set_mode(Mode::Follow);
    let turn = json!({ "of": "behind", "yaw_deg": 70, "pitch_deg": 10, "distance": 2 });
    let mut look = |w: &mut Window, camera: &str, events: Vec<egui::Event>| {
        call(w, "camera.choose", json!({ "camera": camera }));
        w.frame(Vec::new(), |u| ui(&mut v, u));
        for e in events {
            w.frame(vec![e], |u| ui(&mut v, u));
        }
        for _ in 0..20 {
            w.frame(Vec::new(), |u| ui(&mut v, u));
        }
        (v.camera(), v.playback.behind())
    };
    let (own, _) = look(&mut w, "bumper", Vec::new());
    call(&w, "camera.set", turn);
    let (behind, turned) = look(&mut w, "near", Vec::new());
    assert_eq!(look(&mut w, "bumper", Vec::new()), (own, turned));
    // A drag and the wheel.
    let at = |x| egui::pos2(x, 400.0);
    let press = |pressed, x| egui::Event::PointerButton {
        pos: at(x),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 200.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    };
    let hand = || {
        vec![
            egui::Event::PointerMoved(at(600.0)),
            press(true, 600.0),
            egui::Event::PointerMoved(at(700.0)),
            press(false, 700.0),
            wheel.clone(),
        ]
    };
    assert_eq!(look(&mut w, "bumper", hand()), (own, turned));
    assert_eq!(look(&mut w, "near", Vec::new()), (behind, turned));
    // The same hand turns that one.
    let (_, now) = look(&mut w, "near", hand());
    assert!(now.yaw != turned.yaw && now.distance != turned.distance);
    let _ = look(&mut w, "bumper", Vec::new());
    assert!(w.text.contains(super::camera_menu::ON_BOARD));
}

/// However wide the window is, a phone's 390 points among them: the row takes no more lines, and the picture does not move, when the button
/// becomes a list, whichever camera is chosen in it.
#[test]
fn the_row_gets_no_longer() {
    for width in (320..1000).step_by(7).chain([390]) {
        let mut w = Window::new(None, [width, 780]);
        let mut v = view(&w);
        let time = |w: &mut Window, v: &mut TracksView, mode| {
            v.set_mode(mode);
            for _ in 0..3 {
                w.frame(Vec::new(), |u| ui(v, u));
            }
            let picture = w.ctx.read_response(v.view_id.expect("shown"));
            picture.expect("shown").rect.top()
        };
        let without = time(&mut w, &mut v, Mode::Above);
        for camera in ["near", "bumper", "far"] {
            call(&w, "camera.choose", json!({ "camera": camera }));
            let with = time(&mut w, &mut v, Mode::Follow);
            assert!(with <= without, "{width}, {camera}: {with}, not {without}");
        }
        // Once it is turned, the button that comes has its place already.
        call(&w, "camera.choose", json!({ "camera": "near" }));
        let before = time(&mut w, &mut v, Mode::Follow);
        call(&w, "camera.set", json!({ "of": "behind", "yaw_deg": 40 }));
        assert_eq!(time(&mut w, &mut v, Mode::Follow), before, "{width}");
        let reset = w.find("Reset view").expect("the last button");
        assert!(reset.right() <= width as f32);
    }
}

// --- beside the real game -----------------------------------------------------------------------------------

fn variable(name: &str) -> PathBuf {
    let v = std::env::var_os(name).filter(|v| !v.is_empty());
    v.unwrap_or_else(|| panic!("{name} is not set; see docs/development.md"))
        .into()
}

/// A drive of which the emulator took pictures.
struct Shown {
    folder: &'static str,
    /// Another drive from the same place, whose log tells how many updates it had gone on before the first button.
    log: &'static str,
    track: &'static str,
    medals: bool,
    camera: CarCamera,
}

const fn shown(
    folder: &'static str,
    log: &'static str,
    track: &'static str,
    medals: bool,
) -> Shown {
    Shown {
        folder,
        log,
        track,
        medals,
        camera: CarCamera::Near,
    }
}

/// StadiumB3 or DesertC3 through one of the cameras, without other cars.
const fn through(
    folder: &'static str,
    log: &'static str,
    track: &'static str,
    camera: CarCamera,
) -> Shown {
    Shown {
        camera,
        ..shown(folder, log, track, false)
    }
}

const SHOWN: [Shown; 13] = [
    shown(
        "StadiumA1-finish",
        "StadiumA1-finish",
        "sta/practice/0",
        true,
    ),
    shown("StadiumC2-finish", "StadiumC2-finish", "sta/medium/1", true),
    shown("DesertC3-finish", "DesertC3-finish", "des/medium/2", true),
    shown("DesertD4-finish", "DesertD4-finish", "des/hard/3", true),
    shown("RallyB5-finish", "RallyB5-finish", "ral/easy/4", true),
    shown(
        "StadiumA1-brake-and-reverse",
        "StadiumA1-finish",
        "sta/practice/0",
        false,
    ),
    shown(
        "DesertC3-brake-and-reverse",
        "DesertC3-finish",
        "des/medium/2",
        false,
    ),
    shown(
        "RallyB2-brake-and-reverse",
        "RallyB2-finish",
        "ral/easy/1",
        false,
    ),
    shown(
        "RallyC4-long-drift",
        "RallyC4-finish-balloon-0",
        "ral/medium/3",
        true,
    ),
    through(
        "StadiumB3-camera-near",
        "StadiumB3-finish",
        "sta/easy/2",
        CarCamera::Near,
    ),
    through(
        "StadiumB3-camera-bumper",
        "StadiumB3-finish",
        "sta/easy/2",
        CarCamera::Bumper,
    ),
    through(
        "StadiumB3-camera-far",
        "StadiumB3-finish",
        "sta/easy/2",
        CarCamera::Far,
    ),
    through(
        "DesertC3-camera-bumper",
        "DesertC3-finish",
        "des/medium/2",
        CarCamera::Bumper,
    ),
];

/// The buttons from the reset on, and how many updates of them are before the first picture could be.
fn buttons(folder: &Path, s: &Shown) -> (Vec<Buttons>, i64) {
    let log = std::fs::read_to_string(folder.join(format!("{}.jsonl", s.log))).expect("the log");
    let steps: Vec<serde_json::Value> = log
        .lines()
        .skip(1)
        .map(|l| serde_json::from_str(l).expect("JSON"))
        .collect();
    let first = steps[0]["frame_count"].as_u64().expect("a number") as usize - 17;
    let own = folder.join("pictures").join(s.folder).join("inputs.txt");
    let raw: Vec<u16> = match std::fs::read_to_string(own) {
        Err(_) => steps
            .iter()
            .map(|t| t["keys"].as_u64().expect("a number") as u16)
            .collect(),
        Ok(text) => text
            .split_whitespace()
            .flat_map(|part| {
                let (keys, times) = part.split_once(':').expect("keys:times");
                let all = keys.split('+').map(|k| match k {
                    "a" => 1,
                    "b" => 2,
                    "right" => 0x10,
                    "left" => 0x20,
                    // Changing the camera drives nothing.
                    "-" | "select" => 0,
                    k => panic!("{k}?"),
                });
                let held = all.fold(0, |a, b| a | b);
                std::iter::repeat_n(held, times.parse().expect("a number"))
            })
            .collect(),
    };
    let mut all = vec![Buttons::NONE; first];
    for keys in raw {
        let before = all.last().copied().unwrap_or_default();
        all.push(Buttons::from_pad(Buttons(keys & Buttons::ALL.0), before));
    }
    (all, first as i64)
}

/// The number and what is seen of each picture of a drive.
fn pictures_of(folder: &Path) -> Vec<(i64, String)> {
    let text = std::fs::read_to_string(folder.join("moments.csv")).expect("the list");
    let mut lines = text.lines();
    let heads: Vec<&str> = lines.next().expect("a head").split(',').collect();
    let what = heads.iter().position(|h| *h == "what");
    lines
        .map(|l| {
            let row: Vec<&str> = l.split(',').collect();
            let what = what.map_or("", |i| row[i]).to_owned();
            (row[0].parse().expect("a number"), what)
        })
        .collect()
}

/// Without what the console writes over the picture, and without its last lines: brightness, 256 x 192.
struct Grey(Vec<i32>);

const FROM: [i32; 2] = [16, 30];
const TO: [i32; 2] = [240, 150];

impl Grey {
    fn of(rgba: &[u8]) -> Self {
        let px = rgba.as_chunks::<4>().0.iter();
        Self(
            px.map(|p| (i32::from(p[0]) * 3 + i32::from(p[1]) * 6 + i32::from(p[2])) / 10)
                .collect(),
        )
    }

    /// How far apart both are where ours is moved by so many pixels, a pixel on average.
    fn apart(&self, ours: &Self, [dx, dy]: [i32; 2]) -> f64 {
        let mut sum = 0;
        for y in FROM[1]..TO[1] {
            for x in FROM[0]..TO[0] {
                let a = self.0[(y * 256 + x) as usize];
                let b = ours.0[((y - dy) * 256 + x - dx) as usize];
                sum += (a - b).abs().min(60);
            }
        }
        f64::from(sum) / f64::from((TO[0] - FROM[0]) * (TO[1] - FROM[1]))
    }

    /// The move of our picture that makes both most alike.
    fn shift(&self, ours: &Self) -> [i32; 2] {
        let all = (-12..=12).flat_map(|dy| (-12..=12).map(move |dx| [dx, dy]));
        all.min_by(|a, b| {
            // Of two that are as good the smaller one.
            let of =
                |s: &[i32; 2]| self.apart(ours, *s) + f64::from(s[0].abs() + s[1].abs()) * 1e-6;
            of(a).total_cmp(&of(b))
        })
        .expect("some")
    }
}

fn beside(ours: &RgbaImage, theirs: &[u8]) -> RgbaImage {
    let mut rgba = Vec::new();
    for y in 0..192 {
        for from in [theirs, &ours.rgba] {
            rgba.extend_from_slice(&from[y * 1024..(y + 1) * 1024]);
        }
    }
    RgbaImage {
        width: 512,
        height: 192,
        rgba,
    }
}

/// Until everything is there, or a frame more.
fn look(w: &mut Window, v: &mut TracksView) -> bool {
    let mut loads = false;
    w.frame(Vec::new(), |ui| {
        v.screen.load(super::LOAD_BUDGET);
        loads = v.step_ghosts(ui.ctx());
        v.viewport(ui);
    });
    !loads && v.screen.picture.loading.is_none() && v.playback.state().is_ready()
}

/// What the camera does by itself for whoever watches: all that it does while driving, or as in the game's replay.
fn rules(w: &Window, on: bool) {
    let all = json!({ "when": "watching", "loops": on, "jumps": on, "boosts": on, "finish": on });
    call(w, "camera.choose", all);
}

/// The view with this drive as the followed ghost, driven here by the same buttons, and how many updates there were before the log.
fn driven(w: &mut Window, folder: &Path, s: &Shown) -> (TracksView, i64) {
    let mut v = rom_view(w);
    v.select(s.track).expect("selects");
    v.set_time_of_day(TimeOfDay::Rise);
    v.show[MARKERS] = false;
    v.playback.names = false;
    let patience = Patience::new();
    while !look(w, &mut v) {
        patience.check("the track");
    }
    let (all, first) = buttons(folder, s);
    let world = {
        let (super::DataState::Ready(data), Some(o)) = (&v.state, &v.opened) else {
            panic!("a track");
        };
        let read = rom_source().with_views(|_, vfs| {
            let cars = CarLibrary::from_vfs(vfs).map_err(|e| e.to_string())?;
            World::load(vfs, &data.library, &cars, &o.track).map_err(|e| e.to_string())
        });
        read.and_then(|r| r).expect("something to drive on")
    };
    let mut drive = Drive::new(world, RunStart::default());
    drive.extend(&all).expect("room");
    while drive.advance(1000).left > 0 && drive.progress().stop.is_none() {}
    let about = tmds_sim::ghost::About {
        skin: Some(0),
        ..Default::default()
    };
    let file = tmds_sim::ghost::write_ghost(&drive, &about).expect("a ghost");
    let from = json!({ "from": { "bytes": to_base64(&file) } });
    call(w, "ghosts.import", from);
    call(w, "playback.set", json!({ "countdown": true }));
    let own = GhostKey::Number(1);
    let patience = Patience::new();
    while !look(w, &mut v) || v.playback.state().watched(own).is_none() {
        patience.check("the drive");
    }
    v.playback.run(GhostsFollow::of(own));
    if !s.medals {
        v.playback.show([false; 3]);
    }
    v.set_mode(Mode::Follow);
    rules(w, true);
    let patience = Patience::new();
    while v
        .playback
        .state()
        .watched(own)
        .is_none_or(|w| w.motion.is_none())
    {
        look(w, &mut v);
        patience.check("what its wheels stood on");
    }
    (v, first)
}

/// The step of the race that a picture shows. Its number counts updates since the log began, and it shows the update two before it.
fn step_of(number: i64, first: i64) -> i64 {
    first + number - 2 + 1 - tmds_session::COUNTDOWN
}

/// Ours beside the game's, in every picture of these drives: boost pads, jumps, crashes, drifts, reversing, loops, and the finish. Nowhere is
/// ours moved by more than a pixel. By the replay's rules it is, where a car flies, so the pictures can tell.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn the_cameras_are_where_the_games_are() {
    let Some(shared) = gpu("the_cameras_are_where_the_games_are") else {
        return;
    };
    let folder = variable("TMDS_EMULATOR_TRACES");
    let out = std::env::var_os("TMDS_PICTURES_OUT").filter(|v| !v.is_empty());
    let (mut far_off, mut clouds) = (Vec::new(), 0);
    // Pictures at exactly the same place, all of them, and the largest move: by all rules, and by the replay's.
    let mut sum = [(0, 0, 0); 2];
    for s in &SHOWN {
        let mut w = Window::new(Some(&shared), [256 + 16, 192 + 16]);
        let (mut v, first) = driven(&mut w, &folder, s);
        let camera = serde_json::to_value(s.camera).expect("a name");
        call(&w, "camera.choose", json!({ "camera": camera }));
        let pictures = folder.join("pictures").join(s.folder);
        let mut count = [(0, 0, 0); 2];
        for (which, count) in count.iter_mut().enumerate() {
            rules(&w, which == 0);
            for (number, what) in pictures_of(&pictures) {
                let path = pictures.join(format!("step{number:05}_top.png"));
                let step = step_of(number, first) as f64;
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                if step > v.playback.ends().1 {
                    continue;
                }
                let theirs = eframe::icon_data::from_png_bytes(&bytes).expect("a picture");
                v.playback.seek(step);
                look(&mut w, &mut v);
                let ours = picture(&v);
                assert_eq!((ours.width, ours.height), (256, 192));
                let (a, b) = (Grey::of(&theirs.rgba), Grey::of(&ours.rgba));
                let [dx, dy] = a.shift(&b);
                let far = dx.abs().max(dy.abs());
                *count = (
                    count.0 + usize::from(far == 0),
                    count.1 + 1,
                    count.2.max(far),
                );
                // Where nearly all is sky its clouds decide, and how far those have turned depends on how long the game has been running: then
                // no move makes both much more alike.
                let is_clear = a.apart(&b, [dx, dy]) < a.apart(&b, [0, 0]) * 0.9;
                clouds += usize::from(which == 0 && far > 1 && !is_clear);
                if which == 0 && far > 1 && is_clear {
                    far_off.push(format!("{} {number} ({what}): {dx}, {dy}", s.folder));
                }
                if let Some(out) = &out {
                    let rules = ["all", "replay"][which];
                    let name = format!("{}-{number:05}-{rules}.png", s.folder);
                    let png = beside(&ours, &theirs.rgba).to_png().expect("a picture");
                    std::fs::write(Path::new(out).join(name), png).expect("written");
                }
            }
        }
        println!(
            ">> {}: {:?}, by the replay's rules {:?}",
            s.folder, count[0], count[1]
        );
        for (sum, c) in sum.iter_mut().zip(count) {
            *sum = (sum.0 + c.0, sum.1 + c.1, sum.2.max(c.2));
        }
    }
    println!(
        ">> all: {:?}, by the replay's rules {:?}; {clouds} by their clouds",
        sum[0], sum[1]
    );
    assert!(clouds <= 5, "{clouds}");
    assert!(far_off.is_empty(), "{far_off:#?}");
    assert!(sum[0].1 > 1200 && sum[0].0 * 5 > sum[0].1 * 4, "{sum:?}");
    assert!(sum[1].2 > 5, "the pictures would not tell: {sum:?}");
}

/// Everything that a car can have beside it, seen from on board, for looking at: trails, lines, smoke and lamps of all, ghosts that can be seen
/// through, for whoever watches and for whoever drives. Written to `TMDS_RENDER_DIR`, not for the repository.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM, TMDS_EMULATOR_TRACES and TMDS_RENDER_DIR"]
fn write_on_board_review_renders() {
    let shared = gpu("write_on_board_review_renders").expect("a GPU");
    let folder = variable("TMDS_EMULATOR_TRACES");
    let out = variable("TMDS_RENDER_DIR");
    let drives = [
        ("drift", 8, vec![900, 1000, 1100, 1300]),
        ("reverse", 7, vec![250, 350, 450, 500]),
        ("loop", 9, vec![1190, 1208, 1260, 1330, 1400]),
    ];
    for (name, which, numbers) in drives {
        let s = &SHOWN[which];
        let mut w = Window::new(Some(&shared), [640 + 16, 360 + 16]);
        let (mut v, first) = driven(&mut w, &folder, s);
        v.playback.show([true; 3]);
        call(&w, "camera.choose", json!({ "camera": "bumper" }));
        call(&w, "effects.set", json!({ "seen": "everything" }));
        call(&w, "ghosts.set", json!({ "ghosts": "all", "opacity": 0.4 }));
        for part in ["trail", "next", "whole"] {
            // Each as it is by itself, and as a broad ribbon in the world.
            call(&w, "lines.set", json!({ "shown": true, "part": part }));
            for number in &numbers {
                v.playback.seek(step_of(*number, first) as f64);
                let patience = Patience::new();
                while !look(&mut w, &mut v) {
                    patience.check("the picture");
                }
                for _ in 0..30 {
                    look(&mut w, &mut v);
                }
                assert!(v.on_board);
                let png = picture(&v).to_png().expect("a picture");
                let file = format!("onboard-{name}-{part}-{number}-watched.png");
                std::fs::write(out.join(file), png).expect("written");
                // The same moment at the wheel.
                if part != "trail" {
                    continue;
                }
                let at = json!({ "ghost": "g1", "at": { "step": step_of(*number, first) } });
                call(&w, "drive.take_over", at);
                let patience = Patience::new();
                while v.playback.state().drive.wheel().is_none() {
                    look(&mut w, &mut v);
                    patience.check("the wheel");
                }
                for _ in 0..30 {
                    look(&mut w, &mut v);
                }
                let png = picture(&v).to_png().expect("a picture");
                let file = format!("onboard-{name}-{part}-{number}-driven.png");
                std::fs::write(out.join(file), png).expect("written");
                call(&w, "drive.stop", json!({}));
                v.set_mode(Mode::Follow);
            }
        }
    }
}

/// A real loop and a long jump through each camera, for looking at: written to `TMDS_RENDER_DIR`. They are drawn from the
/// ROM: not for the repository.
#[cfg(feature = "review-renders")]
#[test]
#[ignore = "needs TMDS_ROM, TMDS_EMULATOR_TRACES and TMDS_RENDER_DIR"]
fn write_camera_review_renders() {
    let shared = gpu("write_camera_review_renders").expect("a GPU");
    let folder = variable("TMDS_EMULATOR_TRACES");
    let out = variable("TMDS_RENDER_DIR");
    let write = |name: String, image: &RgbaImage| {
        let png = image.to_png().expect("a picture");
        std::fs::write(out.join(name), png).expect("written");
    };
    let s = shown("StadiumB3", "StadiumB3-finish", "sta/easy/2", true);
    let mut w = Window::new(Some(&shared), [640 + 16, 360 + 16]);
    let (mut v, first) = driven(&mut w, &folder, &s);
    for camera in ["near", "bumper", "far"] {
        call(&w, "camera.choose", json!({ "camera": camera }));
        for number in [
            1190, 1208, 1218, 1228, 1260, 1330, 1400, 1495, 1505, 1540, 2350, 2390,
        ] {
            v.playback.seek(step_of(number, first) as f64);
            look(&mut w, &mut v);
            write(format!("loop-{camera}-{number}.png"), &picture(&v));
        }
    }
}
