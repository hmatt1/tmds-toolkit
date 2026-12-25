//! The pictures in README and guide, all of them at once: `python tools/pictures.py` (`docs/development.md`, "The pictures in README and guide"). Each is named as its file in `docs/images/`.
//!
//! Nothing in them is anybody's: the library is empty at first, the drives are driven here, and the save is made up. The scenes are set by commands, and by clicks only where there is no other way.

use serde_json::Value as Json;
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;

use super::*;

/// Stadium A1, for which there is a good drive in the tests.
const A1: &str = "sta/practice/0";
/// Desert A1.
const DESERT: &str = "des/practice/0";

/// How the car is driven that follows the gold ghost's way: it steers to where gold was so many steps later, and brakes if it is so many km/h faster than gold was a little later. Both were
/// searched for, so that it is as fast as gold.
struct Driver {
    steers_to: usize,
    looks: usize,
    more_kmh: f64,
}

/// 0:18.88 on [`DESERT`], where gold has 0:18.89.
const IN_THE_DESERT: Driver = Driver {
    steers_to: 30,
    looks: 6,
    more_kmh: 6.0,
};
const IN_THE_FOREST: Driver = Driver {
    steers_to: 30,
    looks: 6,
    more_kmh: 20.0,
};

type Vector = [f64; 3];

fn vector(v: &Json) -> Vector {
    [0, 1, 2].map(|k| v[k].as_f64().expect("a number"))
}

fn dot(a: Vector, b: Vector) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn between(from: Vector, to: Vector) -> Vector {
    [0, 1, 2].map(|k| to[k] - from[k])
}

/// What all scenes begin with.
struct Scenes<'g> {
    gpu: &'g Gpu,
    dir: std::path::PathBuf,
    /// Only this one.
    only: String,
}

impl<'g> Scenes<'g> {
    /// With the game, if one of these is wanted.
    fn app(&self, names: &[&str]) -> Option<App<'g>> {
        let is_wanted = self.only.is_empty() || names.contains(&&self.only[..]);
        is_wanted.then(|| {
            let mut a = App::with_the_game(self.gpu, DESKTOP, &self.dir);
            a.click_if_there("OK");
            a
        })
    }
}

impl App<'_> {
    fn ask(&self, name: &str, params: Json) -> Json {
        let mut session = self.app.host.shell().session();
        let done = session.call(Caller::Person, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// As with the options at the start of the program (`docs/app.md`).
    fn show(&mut self, view: &str, select: &str, ghosts: Option<(&str, f64)>) {
        let startup = Startup {
            view: Some(view.to_owned()),
            select: Some(select.to_owned()),
            ghosts: ghosts.map(|g| g.0.to_owned()),
            time: ghosts.map(|g| g.1),
            ..Startup::default()
        };
        self.app.apply_startup(&startup);
        assert_eq!(self.app.error, None, "{view}, {select}");
        self.settle();
    }

    /// Ready to drive against gold.
    fn begins(&mut self, track: &str) {
        self.show("Tracks", track, Some(("gold", 0.0)));
        self.at_the_wheel();
        self.frame();
        // The keys come with the first drive. From here on only commands let time go by.
        if self.w.find("Start").is_some() {
            self.press_only("Start");
        }
        self.call("drive.pause", json!({}));
    }

    /// The good drive on [`A1`], to its finish.
    fn drives_on_a1(&mut self) {
        self.begins(A1);
        let shell = self.app.host.shell();
        let done = crate::test_drive::to_the_line(&mut shell.session(), 1, 0);
        assert!(done, "it gets there");
    }

    /// Drives along gold's way, up to this step of the race or to the finish.
    fn drives_like_gold(&mut self, by: &Driver, until: i64) {
        let way = self.ask("ghosts.get_path", json!({ "ghost": "gold" }));
        let way = way["points"].as_array().expect("its way").iter();
        let way = way.map(|p| (vector(&p["position_m"]), p["kmh"].as_f64().unwrap_or(0.0)));
        let way: Vec<(Vector, f64)> = way.collect();
        let last = way.len() - 1;
        let mut at = 0;
        // Into the countdown, in which nobody steers.
        self.call("drive.step", json!({ "steps": 150 }));
        while self.step().is_none_or(|s| s < until) {
            let now = self.ask("physics.get_step", json!({}));
            let here = vector(&now["position_m"]);
            let far = |i: &usize| {
                let d = between(here, way[*i].0);
                dot(d, d)
            };
            let near = (at..=(at + 40).min(last)).min_by(|a, b| far(a).total_cmp(&far(b)));
            at = near.unwrap_or(at);
            assert!(far(&at) < 1000.0, "it has lost the way");
            let to = between(here, way[(at + by.steers_to).min(last)].0);
            let side = dot(to, vector(&now["left"]));
            let angle = side.atan2(dot(to, vector(&now["forward"])));
            let kmh = now["kmh"].as_f64().unwrap_or(0.0);
            let brakes = kmh > way[(at + by.looks).min(last)].1 + by.more_kmh;
            let hold = json!({ "accelerate": !brakes, "brake": brakes, "left": angle > 0.05, "right": angle < -0.05 });
            self.call("drive.hold", hold);
            self.call("drive.step", json!({ "steps": 1 }));
            let session = self.app.host.shell().session();
            let wheel = session.state().drive.wheel();
            if wheel.and_then(|w| w.finish_raw()).is_some() {
                break;
            }
        }
        self.settle();
    }

    /// Drives there as well, and gets up.
    fn has_driven(&mut self, track: &str, by: &Driver) {
        self.begins(track);
        self.drives_like_gold(by, i64::MAX);
        self.gets_up();
    }

    fn gets_up(&mut self) {
        self.call("drive.stop", json!({}));
        self.settle();
        self.click_if_there("OK");
    }

    /// The page with the ghosts, beside the picture.
    fn ghosts_page(&mut self) {
        self.press_ghosts();
        self.settle();
    }

    /// Somebody has looked around once: then no hint lies over the picture any more.
    fn has_looked_around(&mut self) {
        self.look_from_the_side(egui::pos2(700.0, 420.0));
        self.click_if_there("Reset view");
    }

    /// Turns the mouse wheel over the middle of the picture.
    fn closer(&mut self, turns: usize, by: f32) {
        let middle = egui::pos2(self.w.size[0] as f32 / 2.0, self.w.size[1] as f32 / 2.0);
        for _ in 0..turns {
            let wheel = egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, by),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            };
            let events = vec![egui::Event::PointerMoved(middle), wheel];
            let app = &mut self.app;
            self.w.frame(events, |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
        }
        self.settle();
    }

    /// The picture has the room of the panels beside it.
    fn without(&mut self, panels: &[&str]) {
        for panel in panels {
            self.click(panel);
        }
    }

    /// Chooses the press of a button on the timeline that is held at this moment of the race.
    fn chooses_press(&mut self, row: &str, seconds: f32) {
        let x = |text: &str| self.w.find(text).expect("the time").center().x;
        let (from, to) = (x("0:10"), x("0:12"));
        let row = self.w.find(row).expect("its row").center().y;
        self.click_at(egui::pos2(from + (to - from) * (seconds - 10.0) / 2.0, row));
    }
}

/// A save with tracks of the game under names of our own.
fn made_up_save() -> Vec<u8> {
    let rom = std::fs::read(std::env::var_os("TMDS_ROM").expect("TMDS_ROM")).expect("the game");
    let rom = Rom::open(&rom).expect("the supported game");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("its tracks");
    let track = |source: &str, name: &str| {
        let source = TrackSource::parse(source).expect("a track");
        let track = library.load(&vfs, &source, PlaceOptions::default());
        crate::test_saves::Packed {
            author_name: crate::test_saves::name("SOMEBODY"),
            ..crate::tracks::saved(&track.expect("it loads"), name)
        }
    };
    let mut save = crate::test_saves::Image::default();
    for (slot, source, name) in [
        (0, "sta/medium/1", "LOOP ONE"),
        (1, "pla/easy/1", "DON'T FALL"),
        (2, "des/easy/2", "DUNES"),
        (4, "ral/hard/1", "CASTLE RUN"),
    ] {
        save.save(slot, &track(source, name).pack());
    }
    save.build()
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR, writes the pictures of README and guide"]
fn write_guide_pictures() {
    let Some(shared) = gpu("write_guide_pictures") else {
        return;
    };
    let s = Scenes {
        gpu: &shared,
        dir: folder(),
        only: std::env::var("TMDS_RENDER_ONLY").unwrap_or_default(),
    };
    driving(&s);
    looking(&s);
    editing(&s);
    building(&s);
    exploring(&s);
    training(&s);
}

fn driving(s: &Scenes<'_>) {
    // The car slides through a bend, with gold just ahead.
    if let Some(mut a) = s.app(&["drive"]) {
        a.begins(DESERT);
        let trail =
            json!({ "shown": true, "part": "trail", "colour": { "by": "speed" }, "legend": true });
        a.call("lines.set", trail);
        a.drives_like_gold(&IN_THE_DESERT, 386);
        // While the race runs, or it says that it waits.
        a.call("drive.resume", json!({}));
        a.frame();
        a.picture("drive");
    }
    if let Some(mut a) = s.app(&["drive-finish", "home", "tracks", "library"]) {
        a.drives_on_a1();
        a.until(|a| a.w.text.contains("Stored as"));
        a.picture("drive-finish");
        a.gets_up();
        // Three drives, and what the places say of them.
        a.has_driven(DESERT, &IN_THE_DESERT);
        a.has_driven("ral/easy/1", &IN_THE_FOREST);
        a.go(Page::Tracks);
        a.picture("tracks");
        a.go(Page::Home);
        a.picture("home");
        let file = a.dir.join("Summer.sav");
        std::fs::write(&file, made_up_save()).expect("writes");
        a.app.loader.load_path(&a.w.ctx, file.clone());
        a.settle();
        std::fs::remove_file(file).expect("it is not needed any more");
        a.click_if_there("OK");
        a.go(Page::Library);
        a.picture("library");
    }
    // The physics lab, where the same car needs more grip than there is.
    if let Some(mut a) = s.app(&["physics"]) {
        a.begins(DESERT);
        a.drives_like_gold(&IN_THE_DESERT, 700);
        a.call(
            "drive.stop",
            json!({ "keep": true, "name": "My best drive" }),
        );
        a.settle();
        a.click_if_there("OK");
        a.call("ghosts.set", json!({ "ghosts": "gold", "shown": false }));
        a.call("ghosts.follow", json!({ "ghost": "last" }));
        a.call("physics.open", json!({}));
        a.click_if_there("OK");
        a.without(&["List"]);
        a.call("playback.seek", json!({ "at": { "step": 411 } }));
        a.settle();
        a.picture("physics");
    }
}

fn looking(s: &Scenes<'_>) {
    if let Some(mut a) = s.app(&["ghosts"]) {
        a.show(
            "Tracks",
            "sta/easy/0",
            Some(("gold,silver,bronze", 215.0 / 60.0)),
        );
        a.has_looked_around();
        a.ghosts_page();
        a.picture("ghosts");
    }
    if let Some(mut a) = s.app(&["line-speed"]) {
        a.show("Tracks", "sta/medium/1", None);
        let line = json!({ "shown": true, "part": "whole", "width": 5.5, "width_in": "screen", "colour": { "by": "speed" }, "legend": true });
        a.call("lines.set", line);
        a.has_looked_around();
        a.ghosts_page();
        a.picture("line-speed");
    }
    // One behind the other into a loop.
    if let Some(mut a) = s.app(&["many-ghosts"]) {
        a.show("Tracks", "sta/medium/1", Some(("gold", 0.0)));
        const COLOURS: [&str; 7] = [
            "#f48fb1", "#a5d66f", "#ffb74d", "#b388ff", "#4dd0e1", "#ff8a65", "#fff176",
        ];
        // Three lines, each so much earlier that all of them get there together.
        let medals = [("gold", 0), ("silver", -193), ("bronze", -347)];
        for n in 1..=27_i64 {
            let (medal, earlier) = medals[n as usize % 3];
            a.call("ghosts.duplicate", json!({ "ghosts": medal }));
            let look = json!({ "ghosts": "last", "name": format!("Try {n}"), "skin": n % 16, "colour": COLOURS[n as usize % 7], "offset_steps": earlier - 5 * n, "name_tag": false, "shown": true });
            a.call("ghosts.set", look);
        }
        a.call(
            "lines.set",
            json!({ "shown": true, "part": "trail", "trail_s": 2.5 }),
        );
        a.call("ghosts.set", json!({ "ghosts": "gold", "name_tag": false }));
        a.call("ghosts.follow", json!({ "ghost": "gold" }));
        a.call("playback.seek", json!({ "at": { "step": 2660 } }));
        a.settle();
        a.has_looked_around();
        a.without(&["List"]);
        a.call(
            "camera.set",
            json!({ "of": "behind", "yaw_deg": 22, "pitch_deg": 14, "distance": 2.6 }),
        );
        a.settle();
        a.ghosts_page();
        a.picture("many-ghosts");
    }
}

fn editing(s: &Scenes<'_>) {
    let Some(mut a) = s.app(&["editor"]) else {
        return;
    };
    a.drives_on_a1();
    a.call("drive.stop", json!({ "keep": true, "name": "Good" }));
    a.settle();
    // Somebody steers to the right too late, and pays for it.
    let late = |run: &Json, presses: Json| json!({ "run": run, "from_step": 810, "to_step": 850, "buttons": ["left", "right"], "presses": presses });
    let mine = a.ask("runs.add", json!({ "of": "last" }))["run"].clone();
    a.call("runs.set_presses", late(&mine, json!([])));
    a.call("runs.hold_last", json!({ "run": mine }));
    a.call("runs.keep", json!({ "run": mine, "name": "Drive 1" }));
    a.settle();
    a.call(
        "ghosts.set",
        json!({ "ghosts": ["gold", { "name": "Good" }], "shown": false }),
    );
    // Then the press is where it belongs.
    let run = a.ask("runs.add", json!({ "of": mine, "open": true }))["run"].clone();
    let presses = json!([
        { "button": "left", "from_step": 810, "to_step": 819 },
        { "button": "right", "from_step": 819, "to_step": 850 },
    ]);
    a.call("runs.set_presses", late(&run, presses));
    a.call(
        "lines.set",
        json!({ "shown": true, "part": "whole", "width": 5 }),
    );
    a.call("ghosts.set", json!({ "ghosts": mine, "colour": "#ff7ad9" }));
    a.call("ghosts.set", json!({ "ghosts": run, "colour": "#7dff5a" }));
    a.call(
        "playback.seek",
        json!({ "at": { "of": { "ghost": run, "step": 984 } } }),
    );
    a.settle();
    a.click_if_there("OK");
    a.click("Above the car");
    a.has_looked_around();
    a.without(&["List", "Details"]);
    a.chooses_press("Right", 15.0);
    a.picture("editor");
}

fn building(s: &Scenes<'_>) {
    if let Some(mut a) = s.app(&["build"]) {
        // The builder is where the tracks are.
        a.show("Tracks", A1, None);
        a.call(
            "build.new",
            json!({ "environment": "stadium", "open": true, "name": "My first track" }),
        );
        // Which blocks go together is worked out first.
        a.until(|a| {
            let mut session = a.app.host.shell().session();
            let ends = session.call(Caller::Person, "build.ends", json!({}));
            ends.is_ok()
        });
        let way = [0x02, 0x0c, 0x02, 0x18, 0x0f, 0x02, 0x0c, 0x08, 0x02];
        a.grow(way.len(), |i, fits| {
            let is_it = |f: &Json| f["block"] == format!("sta/0x{:02x}", way[i]);
            fits.iter().position(is_it).unwrap_or(0)
        });
        a.settle();
        a.click("View");
        a.click("Show all of it");
        a.click_at(egui::pos2(1220.0, 330.0));
        a.picture("build");
    }
    if let Some(mut a) = s.app(&["your-tracks"]) {
        let file = a.dir.join("Summer.sav");
        std::fs::write(&file, made_up_save()).expect("writes");
        a.app.loader.load_path(&a.w.ctx, file.clone());
        a.settle();
        std::fs::remove_file(file).expect("it is not needed any more");
        a.click_if_there("OK");
        a.show("Tracks", "save/1", None);
        a.has_looked_around();
        a.picture("your-tracks");
    }
}

fn exploring(s: &Scenes<'_>) {
    if let Some(mut a) = s.app(&["cars", "blocks", "sounds"]) {
        a.show("Cars", "desert/1", None);
        a.picture("cars");
        a.show("Blocks", "sta/0x07", None);
        a.picture("blocks");
        a.show("Sounds", "Stadium race music", None);
        a.picture("sounds");
    }
}

/// Thousands of tries of a training from above. `PACK`: their file, which is in no repository.
fn training(s: &Scenes<'_>) {
    let Some(pack) = std::env::var_os("PACK").filter(|p| !p.is_empty()) else {
        println!("no PACK is given: there is no picture \"tries\"");
        return;
    };
    if !s.only.is_empty() && s.only != "tries" {
        return;
    }
    // Large, as only the middle of the window is kept (`tools/pictures.py`).
    let mut a = App::with_the_game(s.gpu, LARGE, &s.dir);
    a.click_if_there("OK");
    a.app.loader.load_path(&a.w.ctx, pack.into());
    let patience = Patience::new();
    let coming = |a: &App<'_>| {
        let session = a.app.host.shell().session();
        let first = session.state().crowds().first().map(|c| c.count().coming);
        first.unwrap_or(usize::MAX)
    };
    while coming(&a) > 0 {
        a.click_if_there("Watch them");
        a.frame();
        patience.check("the tries");
    }
    a.settle();
    a.click_if_there("OK");
    let look = json!({ "crowd": 1, "colour": "training", "part": [0, 1], "lines": true });
    a.call("crowds.set", look);
    a.call(
        "ghosts.set",
        json!({ "ghosts": ["gold", "silver", "bronze"], "shown": false }),
    );
    a.call("playback.seek", json!({ "at": { "step": 1000 } }));
    a.settle();
    a.has_looked_around();
    a.without(&["List", "Details"]);
    a.closer(3, 60.0);
    a.picture("tries");
}
