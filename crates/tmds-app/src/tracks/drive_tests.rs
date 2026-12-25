//! Driving through the real UI: clicks, keys, gamepads and a made-up clock, on a made-up course without a ROM; and on the game's own tracks
//! (ignored by default; those fail, never pass, without `TMDS_ROM`). The rules alone are tested in `tmds-session`.

use eframe::egui::{Event, Key, Modifiers};
use serde_json::{Value as Json, json};
use tmds_core::ghosts::{Ghost, Medal};
use tmds_session::made_up;
use tmds_session::{Buttons, Caller, CarCamera, Check, Does, GhostKey, Status, World};
use tmds_sim::ghost::{About, Extra, Verdict, read_extra, write_ghost_driven};

use super::TracksView;
use super::camera::Mode;
use super::ghost_tests::{rom_view, view};
use super::view_tests::{assert_no_gpu_errors, picture};
use crate::host::pads::Pad;
use crate::test_gpu::gpu;
use crate::test_ui::{Patience, Window};
use crate::viewers::SourceView as _;

#[path = "layout_tests.rs"]
mod layouts;
#[path = "platform_tests.rs"]
pub(crate) mod platform;
#[path = "puzzle_tests.rs"]
mod puzzles;

/// Beginning again: from where, how shortly, and which try it is.
#[path = "tries_tests.rs"]
mod tries_tests;

const SCRIPT: Caller = Caller::Connection(1);

/// The race's part of the view, as `ui` has it, without the ROM that all of it needs.
fn ui(v: &mut TracksView, ui: &mut eframe::egui::Ui) {
    v.begin_lab(ui);
    if v.drive_ui(ui) {
        return;
    }
    v.screen.load(super::LOAD_BUDGET);
    eframe::egui::Panel::right("details").show(ui, |ui| {
        v.own_ghost(ui);
        v.ghost_info(ui);
    });
    v.ghost_frame(ui);
    v.viewport(ui);
}

struct Hall {
    w: Window,
    v: TracksView,
    /// The whole view, with a ROM.
    whole: bool,
}

fn key(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

impl Hall {
    fn made_up() -> Self {
        let w = Window::new(None, [1280, 800]);
        let v = view(&w);
        let whole = false;
        let mut h = Self { w, v, whole };
        h.frames(20);
        h
    }

    fn frame(&mut self, events: Vec<Event>) {
        let (v, whole) = (&mut self.v, self.whole);
        self.w
            .frame(events, |u| if whole { v.ui(u) } else { ui(v, u) });
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(Vec::new());
        }
    }

    /// Frames until something is so that a job makes.
    fn wait(&mut self, what: &str, is_so: impl Fn(&Self) -> bool) {
        let patience = Patience::new();
        while !is_so(self) {
            self.frame(Vec::new());
            patience.check(what);
        }
    }

    /// Clicks on what says exactly this.
    fn click(&mut self, text: &str) {
        let mut all = self.w.places.iter();
        let at = all.find(|(t, _)| t.trim() == text).map(|(_, r)| r.center());
        let at = at.unwrap_or_else(|| panic!("no {text} to click on:\n{}", self.w.text));
        let (v, whole) = (&mut self.v, self.whole);
        self.w
            .click_at(at, |u| if whole { v.ui(u) } else { ui(v, u) });
    }

    fn down(&mut self, k: Key) {
        self.frame(vec![key(k, true)]);
    }

    fn up(&mut self, k: Key) {
        self.frame(vec![key(k, false)]);
    }

    fn tap(&mut self, k: Key) {
        self.down(k);
        self.up(k);
    }

    fn wheel<T>(&self, f: impl Fn(&tmds_session::Wheel) -> T) -> T {
        let s = self.v.playback.state();
        f(s.drive.wheel().expect("somebody drives"))
    }

    fn step(&self) -> i64 {
        self.wheel(|w| w.step_now())
    }

    fn status(&self) -> Status {
        self.wheel(|w| w.status())
    }

    /// What the last update was driven with.
    fn last(&self) -> Buttons {
        self.wheel(|w| *w.drive().buttons().last().expect("driven"))
    }

    fn until(&mut self, step: i64) {
        for _ in 0..20_000 {
            if self.step() >= step {
                return;
            }
            self.frame(Vec::new());
        }
        panic!("never gets to {step}:\n{}", self.w.text);
    }

    /// Clicks on Drive, reads what the keys are, and presses the gas.
    fn drive(&mut self) {
        self.click("Drive");
        self.wait("the keys", |h| h.w.text.contains("How to drive"));
        self.down(Key::ArrowUp);
        self.wait("the start", Self::has_begun);
    }

    fn has_begun(&self) -> bool {
        let s = self.v.playback.state();
        s.drive.wheel().is_some_and(|w| w.has_begun())
    }

    fn is_checked(&self) -> bool {
        self.v.playback.state().checks.get(&1) == Some(&Check::Same)
    }

    fn says(&self, text: &str) {
        assert!(
            self.w.text.contains(text),
            "no {text:?} in\n{}",
            self.w.text
        );
    }

    fn no_problems(&self) {
        assert_eq!(self.w.problems, Vec::<String>::new());
    }

    fn call(&mut self, name: &str, params: Json) -> Json {
        let r = self.w.host.shell().session().call(SCRIPT, name, params);
        r.unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn call_person(&mut self, name: &str, params: Json) {
        let r = self
            .w
            .host
            .shell()
            .session()
            .call(Caller::Person, name, params);
        r.unwrap_or_else(|e| panic!("{name}: {e}"));
    }

    fn file(&self, number: u32) -> Vec<u8> {
        self.v.playback.state().file_of(number).expect("kept")
    }
}

/// What `tmds ghosts check` says.
fn verdict(bytes: &[u8], ground: World) -> Verdict {
    let g = Ghost::decode(bytes).expect("a ghost");
    let Extra::Good(b) = read_extra(bytes, &g) else {
        panic!("no buttons");
    };
    let mut d = b.drive(ground).expect("fits");
    d.advance(usize::MAX);
    b.compare(&d, &g, bytes)
}

/// The whole way of a visitor: Drive, the keys, the countdown, the race, the finish, Keep it, Watch it, a file.
#[test]
fn from_drive_to_a_file() {
    let mut h = Hall::made_up();
    h.v.set_mode(Mode::Above);
    h.frames(2);
    h.click("Drive");
    h.frames(5);
    // The keys come up with the first drive, and the race waits for whoever reads them.
    for said in [
        "How to drive",
        "Up arrow  or  W  or  X",
        "Steer left",
        // What a pad does, or on Linux that it does nothing yet.
        "Gamepad",
    ] {
        h.says(said);
    }
    h.frames(200);
    assert!(!h.wheel(|w| w.has_begun()));
    assert!(h.w.find("Play").is_none(), "nothing for watchers");
    h.down(Key::ArrowUp);
    h.frames(3);
    assert!(!h.w.text.contains("How to drive"));
    h.until(-170);
    h.says("3");
    assert_eq!(h.v.mode, Mode::Follow);
    // The ghosts' clock is the driver's, and so is the camera.
    assert_eq!(h.v.playback.ticks(), h.step() as f64);
    h.until(5);
    h.says("Go!");
    h.until(90);
    assert!(!h.w.text.contains("Go!"));
    h.says("km/h");
    assert!(h.wheel(|w| w.kmh()) > 10);
    assert_eq!(h.last(), Buttons::ACCELERATE);
    let car = h.wheel(|w| w.position());
    let camera = h.v.camera();
    let away = (0..3)
        .map(|k| (camera.eye[k] - car[k]).powi(2))
        .sum::<f32>();
    assert!(away.sqrt() < 12.0, "right behind the car: {away}");

    for _ in 0..5000 {
        if h.status() == Status::Over {
            break;
        }
        h.frame(Vec::new());
    }
    h.frames(2);
    let time = h.wheel(|w| w.finish_raw()).expect("a time");
    let shown = tmds_core::tracks::HudTime::from_raw(time).to_string();
    h.says(&shown);
    for said in ["Keep it", "Drive again", "Watch it", "medal"] {
        h.says(said);
    }
    h.click("Keep it");
    h.up(Key::ArrowUp);
    h.frames(3);
    h.says("Drive 1 is a ghost now, and not stored on this device.");
    h.says("until you close");
    assert!(!h.v.is_driving());
    // Its buttons are tried, and it says so.
    h.wait("the check", Hall::is_checked);
    h.frames(2);
    h.says("its buttons give exactly this drive");
    assert_eq!(verdict(&h.file(1), made_up::ground()), Verdict::Same);
    h.click("Save as a file");
    let (name, bytes) = h.v.driving.saver.saved.pop().expect("saved");
    assert_eq!(name, "Drive_1.ghost");
    assert!(bytes == h.file(1));
    h.click("Watch it");
    h.frames(10);
    let (key, _) = h.v.playback.focus().expect("the ghost");
    assert_eq!(key, GhostKey::Number(1));
    assert!(h.v.playback.playing() && h.v.playback.ticks() > 3.0);

    // The second time nobody has to read the keys again.
    h.click("Drive again");
    h.wait("the start", Hall::has_begun);
    h.click("Stop");
    h.frames(2);
    h.says("Not started yet");
    h.click("Leave");
    h.frames(2);
    assert!(!h.v.is_driving());
    h.no_problems();
}

/// What a finger does in a frame is in the picture of that frame.
#[test]
fn a_key_is_in_the_same_frame() {
    let mut h = Hall::made_up();
    h.drive();
    h.until(60);
    // Two updates in every frame, so that there is one in each.
    h.w.seconds = 1.0 / 29.0;
    let before = h.step();
    h.down(Key::ArrowLeft);
    assert!(h.step() > before);
    assert_eq!(h.last(), Buttons::ACCELERATE | Buttons::LEFT);
    assert_eq!(h.v.playback.ticks(), h.step() as f64);
    h.up(Key::ArrowLeft);
    assert_eq!(h.last(), Buttons::ACCELERATE);
    // Two keys for one thing: it is held until both are up.
    h.down(Key::W);
    h.up(Key::ArrowUp);
    assert_eq!(h.last(), Buttons::ACCELERATE);
    h.up(Key::W);
    assert_eq!(h.last(), Buttons::NONE);
    // Down is the console's B; V is its Down.
    h.down(Key::ArrowDown);
    assert_eq!(h.last(), Buttons::BRAKE);
    h.up(Key::ArrowDown);
    h.down(Key::V);
    assert_eq!(h.last(), Buttons::DOWN);
    h.up(Key::V);
    // Ctrl+W is somebody else's.
    let mut e = key(Key::W, true);
    if let Event::Key { modifiers, .. } = &mut e {
        *modifiers = Modifiers::CTRL;
    }
    h.frame(vec![e]);
    assert_eq!(h.last(), Buttons::NONE);
    h.no_problems();
}

/// The same fingers at the same times give the same ghost at 30, 60 and 144 pictures per second.
#[test]
fn the_rate_of_pictures_changes_nothing() {
    // In sixths of a second, where all three have a picture.
    let fingers = [
        (12, Key::ArrowLeft, true),
        (15, Key::ArrowUp, true),
        (18, Key::ArrowLeft, false),
        (27, Key::ArrowRight, true),
        (28, Key::ArrowRight, false),
        (33, Key::ArrowDown, true),
        (35, Key::ArrowDown, false),
        (40, Key::V, true),
        (41, Key::V, false),
    ];
    let drive = |rate: usize| {
        let mut h = Hall::made_up();
        h.drive();
        h.up(Key::ArrowUp);
        // From the beginning, now with this rate, and with all of the countdown.
        h.w.host.studio().want_short_countdown(false);
        h.w.seconds = 1.0 / rate as f64;
        h.down(Key::R);
        assert_eq!(h.step(), -181);
        for sixth in 0..48 {
            let now = fingers.iter().filter(|(at, ..)| *at == sixth);
            let mut events: Vec<Event> = now.map(|(_, k, down)| key(*k, *down)).collect();
            if sixth == 0 {
                events.push(key(Key::R, false));
            }
            for _ in 0..rate / 6 {
                h.frame(std::mem::take(&mut events));
            }
        }
        // The same end for all, whatever the frames of the clicks do.
        h.tap(Key::Escape);
        let back = h.step() - 280;
        assert!(back >= 0, "{back}");
        if back > 0 {
            let steps = json!({ "steps": -back });
            let r =
                h.w.host
                    .shell()
                    .session()
                    .call(Caller::Person, "drive.step", steps);
            r.expect("goes back");
        }
        h.click("Stop");
        h.click("Keep it");
        h.no_problems();
        h.file(1)
    };
    let sixty = drive(60);
    assert_eq!(verdict(&sixty, made_up::ground()), Verdict::Same);
    let read = |bytes: &[u8]| {
        let g = Ghost::decode(bytes).expect("a ghost");
        match read_extra(bytes, &g) {
            Extra::Good(b) => b.buttons.clone(),
            _ => panic!("no buttons"),
        }
    };
    for rate in [30, 144] {
        let other = drive(rate);
        let (a, b) = (read(&sixty), read(&other));
        let first = a.iter().zip(&b).position(|(a, b)| a != b);
        assert_eq!((a.len(), first), (b.len(), None), "{rate} per second");
        assert!(sixty == other, "{rate} per second");
    }
}

/// No key sticks, whatever happens to the window, and the race waits for whoever comes back.
#[test]
fn the_window_loses_the_keyboard() {
    let mut h = Hall::made_up();
    h.drive();
    h.until(50);
    h.w.unfocused = true;
    let at = h.step();
    h.frame(vec![Event::WindowFocused(false)]);
    h.frames(30);
    assert_eq!((h.step(), h.status()), (at, Status::Paused));
    h.says("Steer, accelerate or brake to go on.");
    // The key went up somewhere else, so nobody told.
    h.w.unfocused = false;
    h.frame(vec![Event::WindowFocused(true)]);
    h.frames(30);
    assert_eq!(h.step(), at, "it waits");
    h.down(Key::ArrowLeft);
    h.frames(5);
    assert_eq!(h.last(), Buttons::LEFT);
    h.up(Key::ArrowLeft);

    // Hidden: only turns, and no picture.
    let at = h.step();
    for _ in 0..20 {
        h.w.host.turn_by(&h.w.ctx, 0.1);
    }
    assert!(h.step() <= at + 7, "{} {at}", h.step());
    assert_eq!(h.status(), Status::Paused);
    h.frames(30);
    assert_eq!(h.status(), Status::Paused);
    h.down(Key::ArrowUp);
    h.frames(3);
    assert_eq!(h.last(), Buttons::ACCELERATE);

    // Another view: the same, and its keys are its own.
    h.w.frame(Vec::new(), |_| {});
    h.w.frame(vec![key(Key::ArrowLeft, true)], |_| {});
    h.w.frame(Vec::new(), |_| {});
    let there = h.w.ctx.input(|i| i.events.len());
    assert_eq!((h.status(), there), (Status::Paused, 0));
    h.no_problems();
}

/// Letters that are typed into a field do not drive.
#[test]
fn typing_does_not_drive() {
    let mut h = Hall::made_up();
    h.drive();
    h.up(Key::ArrowUp);
    h.until(20);
    let mut text = String::new();
    let v = &mut h.v;
    for i in 0..6 {
        let typed = vec![key(Key::A, true), Event::Text("a".into())];
        let events = if i == 3 { typed } else { Vec::new() };
        h.w.frame(events, |u| {
            u.text_edit_singleline(&mut text).request_focus();
            ui(v, u);
        });
    }
    assert_eq!((text.as_str(), h.last()), ("a", Buttons::NONE));
    h.no_problems();
}

/// Pause, back, restart and stop, by key and by button.
#[test]
fn the_small_bar() {
    let mut h = Hall::made_up();
    h.drive();
    h.until(200);
    h.tap(Key::Escape);
    let at = h.step();
    h.frames(20);
    assert_eq!((h.step(), h.status()), (at, Status::Paused));
    h.tap(Key::P);
    h.frames(3);
    assert_eq!(h.last(), Buttons::ACCELERATE, "still held");
    h.click("Pause");
    assert_eq!(h.status(), Status::Paused);
    let at = h.step();
    h.click("Back 2 s");
    assert_eq!((h.step(), h.status()), (at - 120, Status::Paused));
    h.frames(30);
    assert_eq!(h.step(), at - 120, "until somebody is ready");
    h.click("Resume");
    h.frames(3);
    assert!(h.step() > at - 120);
    h.tap(Key::B);
    assert!(h.step() < at - 200 && h.status() == Status::Paused);
    h.tap(Key::R);
    h.frames(2);
    assert!((-60..-50).contains(&h.step()) && h.status() == Status::Driving);
    h.until(30);
    h.click("Restart");
    h.frames(1);
    assert!((-60..-50).contains(&h.step()), "{}", h.step());
    h.until(30);
    h.click("Stop");
    h.says("Stopped before the finish");
    assert_eq!(h.status(), Status::Paused);
    h.click("Drive on");
    h.frames(3);
    assert_eq!(h.status(), Status::Driving);
    assert!(!h.w.text.contains("Keep it"));
    h.click("Stop");
    h.click("Leave");
    h.frames(2);
    assert!(!h.v.is_driving());
    assert!(h.w.find("Gold").is_some() && !h.w.text.contains("Kept"));
    assert!(!h.w.text.contains("last drive"), "it had no finish");
    h.no_problems();
}

impl Hall {
    /// The heights of the rows in which these are.
    fn rows(&self, words: &[&str]) -> Vec<i32> {
        let y = |t: &&str| {
            let at = self.w.find(t);
            at.unwrap_or_else(|| panic!("no {t}:\n{}", self.w.text))
                .center()
                .y
        };
        let mut all: Vec<i32> = words.iter().map(|t| y(t).round() as i32 / 8).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The mouse comes from elsewhere and rests on it.
    fn points_at(&mut self, text: &str) {
        let at = self.w.find(text).expect("there").center();
        for at in [eframe::egui::pos2(600.0, 300.0), at] {
            self.frame(vec![Event::PointerMoved(at)]);
            self.frames(60);
        }
    }

    fn bar_says(&self, key: &str) -> bool {
        // In the lowest part of the window, where the buttons are.
        let low = self.w.size[1] as f32 - 170.0;
        self.w
            .places
            .iter()
            .any(|(t, r)| t.trim() == key && r.top() > low)
    }
}

const BAR: [&str; 6] = ["Pause", "Restart", "Back 2 s", "Stop", "Keys", "Sound"];

/// The key is beside the word: the one somebody has chosen, as it is printed, or the pad's. No button goes into another row for it.
#[test]
fn the_keys_are_on_the_buttons() {
    let mut h = Hall::made_up();
    h.drive();
    h.until(20);
    for size in [[1280, 800], [1000, 700]] {
        h.w.size = size;
        h.frames(3);
        let all: Vec<&str> = BAR.into_iter().chain(["Physics"]).collect();
        assert_eq!(h.rows(&all).len(), 1, "{size:?}");
        for key in ["Esc", "R", "Backspace", "B"] {
            assert!(h.bar_says(key), "{key} at {size:?}");
        }
    }
    // Also with the last drive beside them.
    h.wait("the finish", |h| h.status() == Status::Over);
    h.tap(Key::R);
    h.frames(3);
    let last =
        h.w.places
            .iter()
            .find(|(t, _)| t.starts_with("Keep the last"));
    let last = last.expect("offered").0.clone();
    let all: Vec<&str> = BAR.iter().copied().chain([last.as_str()]).collect();
    assert_eq!(h.rows(&all).len(), 1);
    // As narrow as a phone there is no key too many: as many rows as without.
    h.w.size = [390, 844];
    h.frames(3);
    let rows = h.rows(&all).len();
    assert!(rows <= 3, "{rows} rows");
    assert!(h.w.find("Restart").is_some() && h.w.find("To the start").is_some());
    assert!(
        h.bar_says("R"),
        "the one that somebody looks for in a hurry"
    );
    // Another key, which is printed elsewhere on this keyboard.
    h.w.size = [1280, 800];
    h.call_person(
        "drive.set_keys",
        json!({ "does": "restart", "keys": ["Q", "T"] }),
    );
    h.frame(vec![Event::Key {
        key: Key::A,
        physical_key: Some(Key::Q),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    h.frames(3);
    assert!(h.bar_says("A") && !h.bar_says("R"));
    // The pad's, as soon as it is used, and the keyboard's again.
    let gas = Pad {
        south: true,
        ..Pad::default()
    };
    h.w.host.pads.made_up = Some(gas);
    h.frames(3);
    for key in ["Menu (Start)", "RB", "Y", "LB"] {
        assert!(h.bar_says(key), "{key}");
    }
    assert!(!h.bar_says("View (Select)"), "the camera has no button");
    assert!(!h.bar_says("Backspace"));
    h.w.size = [1000, 700];
    h.frames(3);
    assert_eq!(h.rows(&all).len(), 1, "with the long names, too");
    assert!(h.bar_says("RB"));
    h.w.size = [1280, 800];
    // Unplugged: its names go with it, though no key has been pressed. Also if that happened between two drives.
    h.w.host.pads.made_up = None;
    h.frames(3);
    assert!(h.bar_says("Backspace") && !h.bar_says("LB"));
    h.w.host.pads.made_up = Some(gas);
    h.frames(3);
    assert!(h.bar_says("LB"));
    h.click("Stop");
    h.click("Leave");
    h.w.host.pads.made_up = None;
    h.frames(3);
    h.drive_again();
    h.frames(3);
    assert!(h.bar_says("Backspace") && !h.bar_says("LB"));
    h.w.host.pads.made_up = Some(gas);
    h.frames(3);
    h.down(Key::ArrowLeft);
    h.frames(2);
    assert!(h.bar_says("Backspace") && !h.bar_says("LB"));
    // None at all: only the word.
    h.call_person("drive.set_keys", json!({ "does": "respawn", "keys": [] }));
    h.frames(2);
    assert!(!h.bar_says("Backspace") && h.w.find("To the start").is_some());
    h.no_problems();
}

/// The button for the last checkpoint does what the game's X does, and says where it goes.
#[test]
fn back_to_the_checkpoint_by_button() {
    let mut h = Hall::made_up();
    h.v.playback.open(Some(made_up::laps_race()));
    h.drive();
    assert!(h.w.find("To the start").is_some());
    h.until(60);
    h.click("To the start");
    h.frames(3);
    assert!(
        h.step() < -150 && h.status() == Status::Driving,
        "{}",
        h.step()
    );
    let passed = |h: &Hall| h.wheel(|w| w.drive().state().race.checkpoints_passed);
    h.wait("a checkpoint", |h| passed(h) > 0);
    h.frames(20);
    let (step, kmh) = (h.step(), h.wheel(|w| w.kmh()));
    h.click("Checkpoint");
    h.frames(2);
    assert_eq!(h.wheel(|w| w.respawns()), 1);
    assert!(
        h.step() > step && h.wheel(|w| w.kmh()) < kmh / 2,
        "the clock runs on"
    );
    // Paused it waits for somebody, and behind the finish the game does nothing with it. It says so.
    h.tap(Key::Escape);
    h.click("Checkpoint");
    h.points_at("Checkpoint");
    h.says("Drive on first.");
    h.tap(Key::Escape);
    h.frames(5);
    assert_eq!(h.wheel(|w| w.respawns()), 1);
    h.no_problems();
    let mut h = Hall::made_up();
    h.drive();
    h.wait("the finish", |h| h.wheel(|w| w.finish_raw()).is_some());
    let step = h.step();
    h.click("Checkpoint");
    h.frames(5);
    assert!(h.wheel(|w| w.finish_raw()).is_some() && h.step() > step);
    // So does the key.
    let (step, time) = (h.step(), h.wheel(|w| w.finish_raw()));
    h.tap(Key::Backspace);
    h.frames(5);
    assert!(h.step() > step && h.wheel(|w| w.finish_raw()) == time);
    assert_eq!(h.wheel(|w| w.respawns()), 0);
    h.points_at("Checkpoint");
    h.says("The race is over.");
    h.no_problems();
}

/// R begins again whatever is on the screen, and a finished drive that nobody has decided about is held.
#[test]
fn the_race_begins_again_from_anywhere() {
    let mut h = Hall::made_up();
    h.drive();
    let again = |h: &mut Hall, what: &str| {
        h.tap(Key::R);
        h.frames(3);
        assert!((-60..-50).contains(&h.step()), "{what}: {}", h.step());
        assert_eq!(h.status(), Status::Driving, "{what}");
        for card in ["Drive again", "How to drive", "What you hear"] {
            assert!(!h.w.text.contains(card), "{what}: {card}");
        }
        h.until(40);
    };
    h.until(40);
    again(&mut h, "underway");
    h.tap(Key::Escape);
    again(&mut h, "paused");
    h.click("Back 2 s");
    again(&mut h, "gone back");
    h.click("Stop");
    h.says("Stopped before the finish");
    again(&mut h, "stopped");
    h.click("Keys");
    h.frames(2);
    h.says("How to drive");
    again(&mut h, "the keys");
    let arrow = h.w.sound_arrow().expect("the arrow");
    h.w.click_at(arrow, |u| ui(&mut h.v, u));
    h.frames(2);
    h.says("What you hear");
    again(&mut h, "the sounds");
    let held = |h: &Hall| h.v.playback.state().last.as_ref().and_then(|l| l.time_raw);
    assert_eq!(held(&h), None);
    h.wait("the line", |h| h.wheel(|w| w.finish_raw()).is_some());
    let time = h.wheel(|w| w.finish_raw());
    again(&mut h, "just behind the line");
    assert_eq!(held(&h), time);
    h.wait("the card", |h| h.w.text.contains("Drive again"));
    let time = h.wheel(|w| w.finish_raw());
    let card = h.w.places.iter().find(|(t, _)| t.trim() == "Drive again");
    let card = card.expect("the card").1;
    let beside = |(t, r): &(String, eframe::egui::Rect)| {
        t.trim() == "R" && (r.center().y - card.center().y).abs() < 6.0 && r.left() > card.right()
    };
    assert!(h.w.places.iter().any(beside), "its key is on it");
    again(&mut h, "the card");
    assert_eq!(held(&h), time);
    // With the pad, too.
    h.wait("the card", |h| h.w.text.contains("Drive again"));
    h.w.host.pads.made_up = Some(Pad::default());
    h.frames(2);
    h.w.host.pads.made_up = Some(Pad {
        right_shoulder: true,
        ..Pad::default()
    });
    h.frames(3);
    assert!((-60..-50).contains(&h.step()) && h.status() == Status::Driving);
    h.no_problems();
}

/// The quiet line: when, how often, what takes it away, and where it is.
#[test]
fn a_quiet_line_says_which_key_helps() {
    const LINE: &str = "R: restart";
    let mut h = Hall::made_up();
    let shows = |h: &Hall| h.w.text.contains(LINE);
    // Stands still, long enough that nobody means to.
    let crash = |h: &mut Hall| {
        h.up(Key::ArrowUp);
        h.until(1);
        h.down(Key::ArrowUp);
        h.wait("speed", |h| h.wheel(|w| w.kmh()) > 40);
        h.up(Key::ArrowUp);
        h.down(Key::ArrowDown);
        h.wait("standing", |h| h.wheel(|w| w.kmh()) < 5);
        h.up(Key::ArrowDown);
    };
    h.drive();
    h.up(Key::ArrowUp);
    h.until(150);
    assert!(!shows(&h), "whoever has not begun yet has not crashed");
    crash(&mut h);
    assert!(!shows(&h), "not at once");
    h.frames(110);
    assert!(shows(&h), "{}", h.w.text);
    assert!(!h.w.text.contains("last checkpoint"), "there is none yet");
    // Between the clock and the speed, below the car.
    let (at, _) = {
        let found = h.w.places.iter().find(|(t, _)| t.contains(LINE));
        let r = found.expect("in the window").1;
        (r, 0)
    };
    assert!(
        at.top() > 690.0 && at.left() > 400.0 && at.right() < 880.0,
        "{at:?}"
    );
    // Whoever is stuck tries one key after the other: it stays.
    for k in [Key::ArrowLeft, Key::ArrowRight, Key::H, Key::ArrowDown] {
        h.tap(k);
        h.frames(10);
        assert!(shows(&h), "{k:?}");
    }
    h.frames(400);
    assert!(shows(&h), "nor does it go by itself");
    // Driving on takes it away, and in this try it does not come again.
    h.down(Key::ArrowUp);
    h.wait("speed", |h| h.wheel(|w| w.kmh()) > 40);
    h.frames(2);
    assert!(!shows(&h));
    h.up(Key::ArrowUp);
    h.down(Key::ArrowDown);
    h.wait("standing", |h| h.wheel(|w| w.kmh()) < 5);
    h.up(Key::ArrowDown);
    h.frames(200);
    assert!(!shows(&h));
    // In the next one it does; three times in all.
    for n in 2..=4 {
        h.tap(Key::R);
        crash(&mut h);
        h.frames(110);
        assert_eq!(shows(&h), n <= 3, "try {n}");
        if n == 2 {
            // Off again at once: it can still be read for three seconds.
            h.down(Key::ArrowUp);
            h.wait("speed", |h| h.wheel(|w| w.kmh()) > 40);
            assert!(shows(&h));
            h.up(Key::ArrowUp);
        }
    }
    h.v.driving.hint = Default::default();
    h.tap(Key::R);
    crash(&mut h);
    h.frames(110);
    assert!(shows(&h));
    h.tap(Key::B);
    h.frames(2);
    assert!(!shows(&h), "going back takes it away at once");
    // Off the track. In a new window, as it were.
    h.v.driving.hint = Default::default();
    h.tap(Key::R);
    h.until(1);
    h.down(Key::ArrowUp);
    h.until(80);
    h.down(Key::ArrowLeft);
    h.frames(20);
    h.up(Key::ArrowLeft);
    h.wait("the ground beside the road", |h| {
        h.wheel(|w| w.drive().state().near.current == tmds_sim::NO_PIECE)
    });
    assert!(!shows(&h));
    h.wait("the line", shows);
    // Switched off.
    h.v.driving.hint = Default::default();
    h.click("Keys");
    h.frames(2);
    h.click("Remind me of the keys after a crash");
    assert!(h.v.driving.hint.off);
    h.tap(Key::R);
    crash(&mut h);
    h.frames(120);
    assert!(!shows(&h));
    // In the physics lab somebody stops wherever they like.
    h.v.driving.hint = Default::default();
    h.tap(Key::R);
    h.click("Physics");
    crash(&mut h);
    h.frames(200);
    assert!(h.v.has_lab() && !shows(&h));
    h.click("Physics");
    h.frames(110);
    assert!(!h.v.has_lab() && shows(&h), "nor has it been used up there");
    // Whoever has used the key knows it.
    h.v.driving.hint = Default::default();
    h.v.playback.open(Some(made_up::laps_race()));
    h.frames(3);
    h.drive_again();
    h.down(Key::ArrowUp);
    h.wait("a checkpoint", |h| {
        h.wheel(|w| w.drive().state().race.checkpoints_passed) > 0
    });
    h.up(Key::ArrowUp);
    h.down(Key::ArrowDown);
    h.wait("standing", |h| h.wheel(|w| w.kmh()) < 5);
    h.up(Key::ArrowDown);
    h.frames(110);
    h.says("Backspace: last checkpoint  ·  R: restart");
    h.tap(Key::Backspace);
    h.frames(3);
    assert!(!shows(&h));
    h.tap(Key::R);
    crash(&mut h);
    h.frames(120);
    assert!(!shows(&h));
    h.no_problems();
}

/// A ghost that has gone back to a checkpoint is taken over: that was not whoever drives now, so they are told.
#[test]
fn the_returns_of_a_ghost_are_not_mine() {
    let mut h = Hall::made_up();
    h.v.playback.open(Some(made_up::laps_race()));
    h.drive();
    h.wait("a checkpoint", |h| {
        h.wheel(|w| w.drive().state().race.checkpoints_passed) > 0
    });
    h.tap(Key::Backspace);
    h.frames(60);
    assert_eq!(h.wheel(|w| w.respawns()), 1);
    let step = h.step();
    h.click("Stop");
    h.click("Keep it");
    h.up(Key::ArrowUp);
    h.wait("the check", Hall::is_checked);
    // As if the window were new.
    h.v.driving.hint = Default::default();
    h.call_person(
        "drive.take_over",
        json!({ "ghost": "g1", "at": { "step": step - 5 } }),
    );
    h.wait("the wheel", Hall::has_begun);
    h.down(Key::ArrowUp);
    h.wait("speed", |h| h.wheel(|w| w.kmh()) > 40);
    assert_eq!(h.wheel(|w| w.respawns()), 1, "the ghost's");
    h.up(Key::ArrowUp);
    h.down(Key::ArrowDown);
    h.wait("standing", |h| h.wheel(|w| w.kmh()) < 5);
    h.up(Key::ArrowDown);
    h.frames(110);
    h.says("Backspace: last checkpoint");
    // One's own counts.
    h.tap(Key::Backspace);
    h.frames(3);
    assert!(!h.w.text.contains("last checkpoint"));
    h.no_problems();
}

/// Two finishes in a row: the last one and the faster one are held, and the bar and the card say so.
#[test]
fn a_slower_finish_does_not_replace_a_faster_one() {
    // `waits`: so many steps are lost before the gas.
    let finish = |h: &mut Hall, waits: i64| {
        h.up(Key::ArrowUp);
        h.until(waits);
        h.down(Key::ArrowUp);
        h.wait("the finish", |h| h.wheel(|w| w.finish_raw()).is_some());
        h.wheel(|w| w.finish_raw()).expect("a time")
    };
    let held = |h: &Hall| {
        let s = h.v.playback.state();
        let (last, fastest) = s.held();
        let of = |d: &tmds_session::LastDrive| (d.time_raw.expect("a time"), d.id());
        (last.map(of).expect("held"), fastest.map(of))
    };
    let named = |raw| tmds_core::tracks::HudTime::from_raw(raw).to_string();
    let mut h = Hall::made_up();
    h.drive();
    let fast = finish(&mut h, 1);
    h.wait("the card", |h| h.w.text.contains("Drive again"));
    h.points_at("Drive again");
    h.says("You can still keep this drive then: ");
    h.tap(Key::R);
    h.frames(2);
    let (first, None) = held(&h) else {
        panic!("one is both")
    };
    let slow = finish(&mut h, 90);
    assert!(first.0 == fast && slow > fast, "{slow} {fast}");
    h.wait("the card", |h| h.w.text.contains("Drive again"));
    h.points_at("Drive again");
    h.says(&format!("and your fastest, {}, too", named(fast)));
    h.tap(Key::R);
    h.frames(2);
    let (last, best) = held(&h);
    assert_eq!((last.0, best), (slow, Some(first)));
    // Both are in the bar, and there is still room for the keys.
    let both = [("last", slow), ("fastest", fast)];
    let both = both.map(|(which, t)| format!("Keep the {which} drive ({})", named(t)));
    let row: Vec<&str> = BAR.into_iter().chain(both.iter().map(|t| &**t)).collect();
    assert_eq!(h.rows(&row).len(), 1);
    assert!(h.bar_says("R") && h.bar_says("Backspace"));
    // The same time once more: the earlier one stays the best.
    assert_eq!(finish(&mut h, 1), fast);
    h.tap(Key::R);
    h.frames(2);
    let (last, best) = held(&h);
    assert!(last.0 == fast && last.1 != first.1 && best == Some(first));
    // Going back over the line is a way out, too.
    finish(&mut h, 90);
    h.tap(Key::B);
    h.tap(Key::R);
    h.frames(2);
    let (last, best) = held(&h);
    assert_eq!((last.0, best), (slow, Some(first)));
    // The other way round only the new one is held.
    let mut h = Hall::made_up();
    h.drive();
    let slow = finish(&mut h, 90);
    h.tap(Key::R);
    h.frames(2);
    assert_eq!(held(&h).0.0, slow);
    let fast = finish(&mut h, 1);
    h.tap(Key::R);
    h.frames(2);
    let (last, best) = held(&h);
    assert_eq!((last.0, best), (fast, None));
    h.no_problems();
}

/// The person chooses another key; Escape leaves it as it was.
#[test]
fn a_key_can_be_chosen() {
    let mut h = Hall::made_up();
    h.click("Drive");
    h.frames(5);
    // The pad's buttons are called the same here as in the bar.
    if cfg!(any(windows, target_os = "macos")) {
        for name in Does::ALL.into_iter().filter_map(Pad::name) {
            h.says(name);
        }
    }
    h.click("Change");
    h.says("press a key");
    // Ctrl would be part of every shortcut.
    h.tap(Key::ControlLeft);
    h.frames(2);
    h.says("not that one");
    // A finger stays on a key for some frames.
    h.down(Key::Q);
    h.frames(5);
    h.says("Q");
    assert!(
        !h.wheel(|w| w.touched || w.has_begun()),
        "that was no driving"
    );
    h.up(Key::Q);
    h.frames(2);
    let does = |h: &Hall, k: &str| h.v.playback.state().keys.does(k);
    assert_eq!((does(&h, "Q"), does(&h, "Left")), (Some(Does::Left), None));
    assert!(!h.wheel(|w| w.touched), "that was no driving");
    h.click("Change");
    h.tap(Key::Escape);
    h.frames(2);
    assert_eq!(does(&h, "Q"), Some(Does::Left));
    assert_eq!(does(&h, "Escape"), Some(Does::Pause));
    h.click("Usual keys");
    h.frames(2);
    assert_eq!((does(&h, "Q"), does(&h, "Left")), (None, Some(Does::Left)));
    h.click("Start");
    h.frames(5);
    assert!(h.wheel(|w| w.has_begun()));
    h.no_problems();
}

/// What the camera does by itself while somebody drives is in the card with the keys, whatever it does for whoever watches.
#[test]
fn the_card_has_the_camera_of_whoever_drives() {
    for size in [[1280, 800], [390, 780]] {
        let mut h = Hall::made_up();
        h.w.size = size;
        h.frames(3);
        h.click("Drive");
        h.wait("the keys", |h| h.w.text.contains("How to drive"));
        h.frames(3);
        let line = |h: &Hall, text: &str| h.w.find(text).expect("in the card");
        let button = line(&h, "Behind the car");
        assert!((button.center().y - line(&h, "Smoother picture").center().y).abs() < 6.0);
        assert!(button.right() <= size[0] as f32);
        h.click("Behind the car");
        // In its first picture egui only measures it, and shows nothing. From the next one on it stays where it is.
        h.frames(1);
        let at = line(&h, "Far behind");
        h.frames(3);
        assert_eq!(line(&h, "Far behind"), at, "{size:?}: the list jumps");
        h.click("Stays at the finish");
        h.click("Far behind");
        h.frames(2);
        let c = h.v.playback.state().stage.cameras;
        assert!(!c.driving.finish && c.driving.loops && c.camera == CarCamera::Far);
        assert_eq!(c.watching, tmds_session::Habits::WATCHING);
        h.no_problems();
    }
}

/// Select on a pad is the console's: the drive goes on. The right shoulder button restarts, and up is the horn.
#[test]
fn a_pads_select_changes_the_camera() {
    let mut h = Hall::made_up();
    h.w.host.pads.made_up = Some(Pad::default());
    h.drive();
    h.until(40);
    let camera = |h: &Hall| h.v.playback.state().stage.cameras.camera;
    let press = |h: &mut Hall, pad: Pad| {
        h.w.host.pads.made_up = Some(pad);
        h.frames(2);
    };
    let none = Pad::default();
    press(
        &mut h,
        Pad {
            select: true,
            ..none
        },
    );
    assert_eq!(camera(&h), CarCamera::Bumper);
    press(&mut h, none);
    assert!(h.step() >= 40, "nothing is lost");
    press(&mut h, Pad { up: true, ..none });
    assert!(h.last().has(Buttons::HORN) && h.step() >= 40);
    press(
        &mut h,
        Pad {
            right_shoulder: true,
            ..none
        },
    );
    assert!(h.step() < 0);
    assert_eq!(camera(&h), CarCamera::Bumper);
    h.no_problems();
}

/// As in the game F does nothing after the finish: the camera stands still, and the next drive begins with the one that was chosen.
#[test]
fn a_key_changes_no_camera_after_the_finish() {
    let mut h = Hall::made_up();
    h.drive();
    h.until(30);
    let camera = |h: &Hall| h.v.playback.state().stage.cameras.camera;
    h.tap(Key::F);
    assert_eq!(camera(&h), CarCamera::Bumper);
    h.wait("the finish", |h| h.wheel(|w| w.finish_raw().is_some()));
    h.tap(Key::F);
    assert_eq!(camera(&h), CarCamera::Bumper);
    h.no_problems();
}

/// F is the console's SELECT. On the bumper the own car is not drawn, and everybody else's is.
#[test]
fn a_key_changes_the_camera() {
    let mut h = Hall::made_up();
    h.drive();
    h.until(30);
    let look = |h: &mut Hall| {
        let eye = h.v.camera().eye;
        let near = h.wheel(|w| w.position());
        let others = h.v.ghost_cars().len();
        (eye.map(|x| x.to_bits()), near, h.v.on_board, others)
    };
    let one = look(&mut h);
    assert!(!one.2);
    let mut seen = Vec::new();
    for on_board in [true, false, false] {
        h.tap(Key::F);
        let now = look(&mut h);
        assert_eq!((now.2, now.3), (on_board, one.3));
        seen.push(h.v.playback.state().stage.cameras.camera);
    }
    assert_eq!(seen, [CarCamera::Bumper, CarCamera::Far, CarCamera::Near]);
    h.no_problems();
}

#[test]
fn a_gamepad_drives() {
    let mut h = Hall::made_up();
    let gas = Pad {
        south: true,
        ..Pad::default()
    };
    h.w.host.pads.made_up = Some(Pad::default());
    h.click("Drive");
    h.frames(5);
    h.w.host.pads.made_up = Some(gas);
    h.frames(5);
    assert!(h.wheel(|w| w.has_begun()), "the keys are read");
    h.until(40);
    assert_eq!(h.last(), Buttons::ACCELERATE);
    h.w.host.pads.made_up = Some(Pad { stick: -0.8, ..gas });
    h.frames(2);
    assert_eq!(h.last(), Buttons::ACCELERATE | Buttons::LEFT);
    // The keyboard goes along with it.
    h.down(Key::ArrowUp);
    h.w.host.pads.made_up = Some(Pad::default());
    h.frames(2);
    assert_eq!(h.last(), Buttons::ACCELERATE);
    h.up(Key::ArrowUp);
    h.frames(2);
    assert_eq!(h.last(), Buttons::NONE);
    let start = Pad {
        start: true,
        ..Pad::default()
    };
    h.w.host.pads.made_up = Some(start);
    h.frames(5);
    assert_eq!(h.status(), Status::Paused, "held is one press");
    // Unplugged while something is held: nobody can drive now.
    h.w.host.pads.made_up = Some(gas);
    h.frames(5);
    assert_eq!(
        (h.last(), h.status()),
        (Buttons::ACCELERATE, Status::Driving)
    );
    h.w.host.pads.made_up = None;
    h.frames(3);
    assert_eq!(h.status(), Status::Paused);
    h.down(Key::ArrowLeft);
    h.frames(3);
    assert_eq!(h.last(), Buttons::LEFT);
    // One that only lies there does not matter.
    h.w.host.pads.made_up = Some(Pad::default());
    h.frames(3);
    h.w.host.pads.made_up = None;
    h.frames(3);
    assert_eq!(h.status(), Status::Driving);
    h.no_problems();
}

/// Whoever loses their pad cannot drive: that holds the race, and never lets it go on.
#[test]
fn a_pad_that_goes_to_sleep_only_pauses() {
    let mut h = Hall::made_up();
    let gas = Pad {
        south: true,
        ..Pad::default()
    };
    let start = Pad {
        start: true,
        ..Pad::default()
    };
    let pad = |h: &mut Hall, pad: Option<Pad>| {
        h.w.host.pads.made_up = pad;
        h.frames(5);
    };
    pad(&mut h, Some(Pad::default()));
    h.click("Drive");
    h.frames(5);
    pad(&mut h, Some(gas));
    h.until(40);
    // While it drives.
    pad(&mut h, None);
    assert_eq!(h.status(), Status::Paused);
    // While somebody has paused.
    pad(&mut h, Some(gas));
    assert_eq!(h.status(), Status::Driving);
    pad(&mut h, Some(start));
    pad(&mut h, Some(Pad::default()));
    assert_eq!(h.status(), Status::Paused);
    let at = h.step();
    pad(&mut h, None);
    h.frames(20);
    assert_eq!((h.status(), h.step()), (Status::Paused, at));
    // On the card after the finish.
    pad(&mut h, Some(gas));
    h.wait("the card", |h| h.status() == Status::Over);
    h.frames(2);
    h.says("Keep it");
    let at = h.step();
    pad(&mut h, None);
    h.frames(20);
    assert_eq!((h.status(), h.step()), (Status::Over, at));
    h.says("Keep it");
    h.no_problems();
}

/// Escape closes what lies over the race, the list before the card that it is in, and the race goes on waiting. Then it is the key for going on again.
#[test]
fn escape_closes_what_is_open_and_nothing_else() {
    let mut h = Hall::made_up();
    h.click("Drive");
    h.wait("the keys", |h| h.w.text.contains("How to drive"));
    // Before the race has begun closing the card would begin it.
    h.tap(Key::Escape);
    h.frames(30);
    h.says("How to drive");
    assert!(!h.has_begun());
    h.click("Behind the car");
    h.says("Stays at the finish");
    h.tap(Key::Escape);
    h.frames(3);
    assert!(!h.w.text.contains("Stays at the finish"), "{}", h.w.text);
    h.says("How to drive");
    h.down(Key::ArrowUp);
    h.wait("the start", Hall::has_begun);
    h.up(Key::ArrowUp);
    h.until(40);

    let waits = |h: &mut Hall, at: i64, what: &str| {
        h.frames(10);
        assert_eq!((h.status(), h.step()), (Status::Paused, at), "{what}");
    };
    h.click("Keys");
    let at = h.step();
    h.click("Behind the car");
    h.says("Stays at the finish");
    h.tap(Key::Escape);
    waits(&mut h, at, "the list");
    assert!(!h.w.text.contains("Stays at the finish"));
    h.says("How to drive");
    h.tap(Key::Escape);
    waits(&mut h, at, "the keys");
    assert!(!h.w.text.contains("How to drive"));
    h.says("Paused");
    let arrow = h.w.sound_arrow().expect("the arrow");
    h.w.click_at(arrow, |u| ui(&mut h.v, u));
    h.frames(2);
    h.says("What you hear");
    h.tap(Key::Escape);
    waits(&mut h, at, "the sounds");
    assert!(!h.w.text.contains("What you hear"));
    h.click("Stop");
    h.says("Stopped before the finish");
    h.tap(Key::Escape);
    waits(&mut h, at, "what is to become of it");
    assert!(!h.w.text.contains("Stopped before the finish"));
    h.tap(Key::Escape);
    h.frames(5);
    assert!(h.status() == Status::Driving && h.step() > at);
    h.no_problems();
}

/// With the physics lab open each press of the key shows another camera, and none is on the bumper when it is closed.
#[test]
fn a_key_leaves_the_bumper_out_in_the_lab() {
    let mut h = Hall::made_up();
    h.drive();
    h.until(60);
    h.tap(Key::Escape);
    h.click("Physics");
    h.frames(3);
    assert!(h.v.has_lab());
    for want in [CarCamera::Far, CarCamera::Near, CarCamera::Far] {
        let before = h.v.camera().eye;
        h.tap(Key::F);
        h.frames(2);
        assert_eq!(h.v.playback.state().stage.cameras.camera, want);
        assert_ne!(h.v.camera().eye, before);
    }
    h.click("Physics");
    h.frames(3);
    assert!(!h.v.has_lab() && !h.v.on_board);
    h.no_problems();
}

/// The window was elsewhere, and the finger is still on the trigger: that alone does not go on, but it counts as soon as the race does.
#[test]
fn a_trigger_that_is_still_held_counts_again() {
    let mut h = Hall::made_up();
    h.w.host.pads.made_up = Some(Pad::default());
    h.click("Drive");
    h.frames(5);
    let gas = Pad {
        right_trigger: true,
        ..Pad::default()
    };
    h.w.host.pads.made_up = Some(gas);
    h.wait("the start", Hall::has_begun);
    h.until(30);
    h.w.unfocused = true;
    h.frame(vec![Event::WindowFocused(false)]);
    h.frames(10);
    h.w.unfocused = false;
    h.frame(vec![Event::WindowFocused(true)]);
    h.frames(30);
    assert_eq!(h.status(), Status::Paused);
    h.down(Key::ArrowLeft);
    h.frames(3);
    assert_eq!(h.last(), Buttons::LEFT | Buttons::ACCELERATE);
    h.no_problems();
}

/// A finished drive, taken away by the key, is offered in the bar; one that was left, over the bar for watchers.
#[test]
fn the_last_drive_can_still_be_kept() {
    let mut h = Hall::made_up();
    let finish = |h: &mut Hall| {
        h.wait("the finish", |h| h.status() == Status::Over);
        h.wheel(|w| w.finish_raw()).expect("a time")
    };
    h.drive();
    let time = finish(&mut h);
    h.tap(Key::R);
    h.frames(3);
    assert_eq!(h.status(), Status::Driving, "it begins at once");
    let time = tmds_core::tracks::HudTime::from_raw(time).to_string();
    h.click(&format!("Keep the last drive ({time})"));
    h.frames(3);
    assert!(h.v.is_driving() && h.v.playback.state().doc.has(1));
    assert!(!h.w.text.contains("Keep the last drive"));
    // The next one is left on purpose, and still there.
    finish(&mut h);
    h.click("Leave");
    h.frames(2);
    h.says("is not stored.");
    h.says("Drive 1 is a ghost now");
    h.click("Keep the last drive");
    h.frames(3);
    h.says("Drive 2 is a ghost now");
    assert!(!h.w.text.contains("is not stored."));
    h.wait("the check", |h| {
        h.v.playback.state().checks.get(&2) == Some(&Check::Same)
    });

    // Ctrl+Z, held for a while, is one step back.
    let undo = |repeat| Event::Key {
        key: Key::Z,
        physical_key: Some(Key::Z),
        pressed: true,
        repeat,
        modifiers: Modifiers::COMMAND,
    };
    h.frame(vec![undo(false)]);
    for _ in 0..10 {
        h.frame(vec![undo(true)]);
    }
    let there = |h: &Hall| [1, 2].map(|n| h.v.playback.state().doc.has(n));
    assert_eq!(there(&h), [true, false]);
    h.says("Drive 2 was undone.");
    h.click("Bring it back");
    h.frames(3);
    assert_eq!(there(&h), [true, true]);
    h.says("Drive 2 is a ghost now");
    assert!(!h.w.text.contains("was undone"));
    // Saved as a file, it need not be named any more.
    assert_eq!(h.v.playback.state().unsaved(), ["Drive 1", "Drive 2"]);
    h.click("Save as a file");
    h.frames(2);
    assert_eq!(h.v.playback.state().unsaved(), ["Drive 1"]);
    h.no_problems();
}

/// Three finishes, the newest one left on purpose: it is what is offered as the last, beside the fastest. And whoever has hidden the line for some is told
/// of each later one.
#[test]
fn leave_offers_the_drive_that_was_left() {
    let finish = |h: &mut Hall, waits: i64| {
        h.up(Key::ArrowUp);
        h.until(waits);
        h.down(Key::ArrowUp);
        h.wait("the card", |h| h.w.text.contains("Leave"));
        let time = h.wheel(|w| w.finish_raw()).expect("a time");
        tmds_core::tracks::HudTime::from_raw(time).to_string()
    };
    let mut h = Hall::made_up();
    h.drive();
    let fast = finish(&mut h, 1);
    h.tap(Key::R);
    finish(&mut h, 120);
    h.tap(Key::R);
    let middle = finish(&mut h, 60);
    h.click("Leave");
    h.frames(2);
    h.says(&format!(
        "Your last drive, {middle}, and your fastest, {fast}, are not stored."
    ));
    for (i, waits) in [90, 60, 120, 90, 60, 120].into_iter().enumerate() {
        // Every other time nobody hides it.
        if i % 2 == 0 {
            h.click("OK");
            h.frames(2);
            assert!(!h.w.text.contains("are not stored."));
        }
        h.up(Key::ArrowUp);
        h.click("Drive");
        h.wait("the start", Hall::has_begun);
        let last = finish(&mut h, waits);
        h.click("Leave");
        h.frames(2);
        h.says(&format!(
            "Your last drive, {last}, and your fastest, {fast},"
        ));
    }
    h.no_problems();
}

/// Keys go by their place: on a French keyboard, W is where Z is printed.
#[test]
fn letters_go_by_their_place() {
    let mut h = Hall::made_up();
    let at = |key, place, pressed| Event::Key {
        key,
        physical_key: Some(place),
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    h.click("Drive");
    h.frames(5);
    h.says("Up arrow  or  W  or  X");
    h.frame(vec![at(Key::Z, Key::W, true)]);
    h.wait("the start", Hall::has_begun);
    h.until(20);
    assert_eq!(h.last(), Buttons::ACCELERATE);
    h.frame(vec![at(Key::Q, Key::A, true)]);
    h.frames(2);
    assert_eq!(h.last(), Buttons::ACCELERATE | Buttons::LEFT);
    h.frame(vec![at(Key::Q, Key::A, false), at(Key::Z, Key::W, false)]);
    h.frames(2);
    assert_eq!(h.last(), Buttons::NONE);
    // What it means elsewhere does nothing: their A is where Q is.
    h.frame(vec![at(Key::A, Key::Q, true)]);
    h.frames(2);
    assert_eq!(h.last(), Buttons::NONE);
    h.click("Keys");
    h.frames(2);
    h.says("Up arrow  or  Z  or  X");
    h.says("Left arrow  or  Q");
    h.no_problems();
}

/// What is being prepared is said before the work begins, which can take longer than a frame.
#[test]
fn it_says_that_it_prepares() {
    let mut h = Hall::made_up();
    h.click("Drive");
    let mut said = h.w.text.contains("Getting the car ready.");
    for _ in 0..3 {
        said |= h.w.text.contains("Getting the car ready.");
        assert!(said || h.v.playback.state().drive.wheel().is_none());
        h.frame(Vec::new());
    }
    assert!(said);
}

/// Where the simulation cannot go on, it says so in one sentence, and there is a way out.
#[test]
fn a_place_it_cannot_drive_past() {
    let mut h = Hall::made_up();
    h.v.playback.open(Some(made_up::crowded_race()));
    h.drive();
    for _ in 0..3000 {
        if h.w.text.contains("It cannot go on from here") {
            break;
        }
        h.frame(Vec::new());
    }
    h.says("It cannot go on from here");
    let at = h.step();
    assert!(at > 60, "{at}");
    // The gas is still held, and nothing moves.
    h.frames(100);
    assert_eq!(h.step(), at);
    h.click("Go back 2 seconds");
    h.frames(30);
    assert_eq!((h.step(), h.status()), (at - 120, Status::Paused));
    h.says("Steer, accelerate or brake to go on.");
    h.up(Key::ArrowUp);
    h.down(Key::ArrowDown);
    h.frames(60);
    assert_eq!((h.last(), h.status()), (Buttons::BRAKE, Status::Driving));
    // Up to there it is a ghost like any other.
    let ground = h.wheel(|w| w.world().clone());
    h.click("Stop");
    h.click("Keep it");
    assert_eq!(verdict(&h.file(1), ground), Verdict::Same);
    h.no_problems();
}

/// Another track, or no game any more, in the middle of a drive.
#[test]
fn the_track_goes_away() {
    let mut h = Hall::made_up();
    h.drive();
    h.until(20);
    h.v.playback.open(Some(made_up::race()));
    h.frames(3);
    assert!(!h.v.is_driving() && h.w.find("Play").is_some());
    assert_eq!(h.v.playback.ticks(), 0.0);
    h.drive_again();
    h.until(20);
    h.w.host.close_game();
    h.frames(3);
    assert!(!h.v.is_driving());
    h.no_problems();
}

impl Hall {
    /// The keys are known by now.
    fn drive_again(&mut self) {
        self.click("Drive");
        self.wait("the start", Self::has_begun);
    }
}

/// Without a ghost there is nothing to play, but something to drive on; and on a phone it says what is missing.
#[test]
fn alone_and_on_a_phone() {
    let mut h = Hall::made_up();
    h.v.playback.show([false; 3]);
    h.frames(3);
    h.drive();
    h.until(10);
    h.click("Stop");
    h.click("Leave");
    h.up(Key::ArrowUp);
    h.w.size = [390, 700];
    h.frames(3);
    h.v.driving = Default::default();
    h.click("Drive");
    h.frames(5);
    h.says("Touch the screen to drive with your thumbs.");
    for button in ["Start", "Not now", "Pause", "Restart", "Back 2 s", "Stop"] {
        assert!(h.w.find(button).is_some(), "{button} cannot be seen");
    }
    h.click("Start");
    h.frames(5);
    h.click("Stop");
    h.click("Leave");
    h.click("Drive");
    h.frames(5);
    h.says("Touch the screen to drive with your thumbs.");
    h.click("Not now");
    h.frames(2);
    assert!(!h.v.is_driving());
    h.no_problems();
}

/// The card with the keys fits into every window: on a phone the keys are under the names, and each can still be changed.
#[test]
fn the_keys_fit_a_phone() {
    for width in [340, 390, 519, 560, 1000] {
        let mut h = Hall::made_up();
        // In a lower one the list of keys scrolls, and sooner in a phone's: its buttons are as high as a finger needs them.
        h.w.size = [width, if width < 560 { 1300 } else { 880 }];
        h.frames(3);
        h.click("Drive");
        h.wait("the keys", |h| h.w.text.contains("How to drive"));
        h.frames(10);
        let place = |text: &str| h.w.find(text).unwrap_or_else(|| panic!("{width}: {text}"));
        let (name, keys) = (place("Steer left"), place("Left arrow"));
        assert!(
            name.left() >= 0.0 && place("How to drive").left() >= 0.0,
            "{width}"
        );
        assert_eq!(keys.top() > name.bottom() - 4.0, width < 520, "{width}");
        let changes = || h.w.places.iter().filter(|(t, _)| t == "Change");
        assert_eq!(
            changes().count(),
            Does::ALL.len(),
            "{width}:
{}",
            h.w.text
        );
        assert!(changes().all(|(_, r)| r.right() <= width as f32));
        for text in [
            "Smoother picture",
            "Remind me of the keys after a crash",
            "Start",
            "Not now",
        ] {
            assert!(place(text).right() <= width as f32, "{width}: {text}");
        }
        h.click("Change");
        h.frames(1);
        h.says("press a key");
        h.no_problems();
    }
}

/// Without the lab the picture says that somebody looks back, at the top.
#[test]
fn looking_back_is_said_at_the_top() {
    let mut h = Hall::made_up();
    h.drive();
    h.until(200);
    h.click("Pause");
    h.call_person("physics.step", json!({ "steps": -30 }));
    h.frames(2);
    let said = h.w.find("Looking back. Your drive waits at its end.");
    assert!(said.expect("said").bottom() < 200.0);
    h.no_problems();
}

/// The driven car is in the picture, and a ghost in the same place is not. Everything that is loaded is loaded before the countdown.
#[test]
fn the_drivers_car_is_drawn() {
    let Some(shared) = gpu("the_drivers_car_is_drawn") else {
        return;
    };
    let w = Window::new(Some(&shared), [900, 600]);
    let v = view(&w);
    let whole = false;
    let mut h = Hall { w, v, whole };
    h.frames(40);
    h.drive();
    let held = h.v.screen.picture.garage.held();
    let mine = h.v.drivers_car().expect("a car");
    let there = h.v.playback.state();
    let worn = there
        .race
        .as_ref()
        .expect("a race")
        .ghosts
        .iter()
        .any(|e| e.skin == mine.skin);
    assert!(!worn, "a paint of its own");
    drop(there);
    h.until(30);
    let one = picture(&h.v);
    h.until(60);
    assert_ne!(picture(&h.v).rgba, one.rgba);
    assert_eq!(
        h.v.screen.picture.garage.held(),
        held,
        "nothing is loaded on the way"
    );
    // On board nobody sees their own car.
    for (camera, is_drawn) in [("bumper", false), ("near", true)] {
        let mut s = h.w.host.shell().session();
        let choose = serde_json::json!({ "camera": camera });
        s.call(Caller::Person, "camera.choose", choose)
            .expect("chosen");
        drop(s);
        h.frames(1);
        assert_eq!(h.v.drivers_car_in_view().is_some(), is_drawn, "{camera}");
    }
    assert_no_gpu_errors(&h.v);
    h.no_problems();
}

// --- against the ROM ----------------------------------------------------------------------------------------

/// The button files of `tools/emulator-trace/cases` with what the real game made of them, as `tmds-oracle` has them pinned
/// (`sim_vs_emulator.rs`): the car's counter in the first step, the pictures that were never read, respawns, restarts, checkpoints, the
/// finish without its low bits, and the steps.
type Case = (
    &'static str,
    usize,
    &'static [(usize, usize)],
    u64,
    usize,
    usize,
    i64,
    usize,
);
const CASES: [Case; 6] = [
    ("stadium-straight", 34, &[], 0, 0, 0, 0, 900),
    (
        "stadium-steer-brake-restart",
        34,
        &[(632, 3), (782, 2)],
        0,
        2,
        0,
        0,
        983,
    ),
    ("stadium-loop", 34, &[], 0, 0, 2, 0, 2400),
    ("stadium-respawn", 34, &[(1200, 1)], 1, 0, 1, 0, 1602),
    ("desert-landing", 36, &[], 0, 0, 1, 0, 2600),
    ("rally-finish", 36, &[], 0, 0, 1, 117_952, 1997),
];

/// The race's name in the game, and the buttons of each step.
fn case_keys(name: &str, unread: &[(usize, usize)], steps: usize) -> (String, Vec<Vec<String>>) {
    let root = env!("CARGO_MANIFEST_DIR");
    let path = format!("{root}/../../tools/emulator-trace/cases/{name}.txt");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let (race, rest) = text.split_once('\n').expect("a race, then buttons");
    let words = rest.lines().filter(|l| !l.starts_with('#'));
    let mut all = Vec::new();
    for part in words.flat_map(str::split_whitespace) {
        let (names, n) = part.split_once(':').expect("buttons:pictures");
        let names: Vec<String> = names.split('+').map(str::to_owned).collect();
        all.extend(std::iter::repeat_n(names, n.parse().expect("a number")));
    }
    let mut out = Vec::new();
    let mut at = 0;
    for step in 0..steps {
        out.push(all[at].clone());
        let skipped = unread.iter().filter(|u| u.0 == step).map(|u| u.1);
        at += 1 + skipped.sum::<usize>();
    }
    (race.trim_start_matches(['#', ' ']).trim().to_owned(), out)
}

fn rom_hall(gpu: Option<&crate::test_gpu::Gpu>) -> Hall {
    let w = Window::new(gpu, [1280, 800]);
    let v = rom_view(&w);
    let whole = true;
    Hall { w, v, whole }
}

impl Hall {
    fn select(&mut self, track: &str) {
        self.v
            .select(track)
            .unwrap_or_else(|e| panic!("{track}: {e}"));
        // Not before the first frame, in which the track is opened.
        self.frame(Vec::new());
        self.wait(track, |h| {
            let loads = h.v.screen.picture.loading.is_some();
            !loads && h.v.playback.unread() == 0 && h.v.playback.state().is_ready()
        });
    }

    /// What is driven on.
    fn ground(&self) -> World {
        self.wheel(|w| w.world().clone())
    }
}

/// The six drives of the emulator through the commands, as a program would drive them: what comes out is what the real game made of them.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_six_cases_by_commands() {
    let mut h = rom_hall(None);
    for (n, case) in CASES.iter().enumerate() {
        let (name, count, unread, respawns, restarts, checkpoints, finish, steps) = *case;
        let (race, keys) = case_keys(name, unread, steps);
        let track = tracks_by_code(&race);
        h.select(&track);
        h.call("drive.start", json!({ "skin": 0 }));
        h.frame(Vec::new());
        // Nothing is held until the file begins, in the middle of the countdown.
        h.call("drive.step", json!({ "steps": count - 17 }));
        let mut from = 0;
        while from < keys.len() {
            let now = &keys[from];
            let run = keys[from..].iter().take_while(|k| *k == now).count();
            let on = |b: &str| now.iter().any(|k| k == b);
            let held = json!({
                "accelerate": on("a"), "brake": on("b"), "left": on("left"),
                "right": on("right"), "respawn": on("x"), "restart": on("y"),
            });
            h.call("drive.hold", held);
            h.call("drive.step", json!({ "steps": run }));
            from += run;
        }
        let is = h.call("drive.get", json!({}));
        assert_eq!(is["respawns"], respawns, "{name}");
        let (driven, attempts) =
            h.wheel(|w| (w.drive().progress().driven, w.drive().attempts().len()));
        assert_eq!(
            (driven, attempts),
            (count - 17 + steps, 1 + restarts),
            "{name}"
        );
        let time = is["finish_time_raw"].as_i64().unwrap_or(0);
        assert_eq!(time & !0x1F, finish, "{name}");
        if finish != 0 {
            assert_eq!(is["state"], "over");
        }
        let ground = h.ground();
        h.call("drive.stop", json!({ "keep": true }));
        let file = h.file(n as u32 + 1);
        let g = Ghost::decode(&file).expect("a ghost");
        let passed = g.checkpoint_times().iter().filter(|t| **t != 0).count();
        assert_eq!(passed, checkpoints, "{name}");
        assert_eq!(verdict(&file, ground.clone()), Verdict::Same, "{name}");
        // And it is, byte for byte, the ghost that `tmds-oracle` holds against every step of the real car.
        let mut d = tmds_sim::Drive::new(ground, tmds_sim::RunStart::default());
        let mut all = vec![Buttons::NONE; count - 17];
        all.extend(keys.iter().map(|k| {
            k.iter().fold(Buttons::NONE, |held, b| {
                held | match b.as_str() {
                    "a" => Buttons::ACCELERATE,
                    "b" => Buttons::BRAKE,
                    "left" => Buttons::LEFT,
                    "right" => Buttons::RIGHT,
                    "x" => Buttons::RESPAWN,
                    "y" => Buttons::RESTART,
                    _ => Buttons::NONE,
                }
            })
        }));
        d.extend(&all).expect("fits");
        d.advance(usize::MAX);
        let about = About {
            skin: Some(0),
            date_utc: h.v.playback.state().day_of(n as u32 + 1),
            ..About::default()
        };
        assert!(about.date_utc > Some(20_000), "the day is in it");
        // Step by step, which nobody can do on the console.
        let again = write_ghost_driven(&d, &about, Some(tmds_sim::ghost::STEPPED));
        assert!(file == again.expect("a file"), "{name}");
        println!("{name} on {track}: {is}");
    }
    assert_eq!(h.w.problems, Vec::<String>::new());
}

/// A whole race of the game with the arrow keys, from the click on Drive to the finish: with one update in every picture, the keys of the
/// emulator's drive give the emulator's time.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_race_by_keys_to_the_finish() {
    const UPDATE: f64 = tmds_sim::driver::IN_SECONDS as f64 / tmds_sim::driver::UPDATES as f64;
    let mut h = rom_hall(None);
    let (name, count, unread, _, _, _, finish, steps) = CASES[5];
    let (race, keys) = case_keys(name, unread, steps);
    h.select(&tracks_by_code(&race));
    h.drive();
    h.up(Key::ArrowUp);
    h.w.host.studio().want_short_countdown(false);
    h.down(Key::R);
    // The half keeps it away from the edge between two updates.
    h.w.seconds = 1.5 * UPDATE;
    let of = |n: usize| match n.checked_sub(count - 17) {
        Some(n) => keys.get(n).cloned().unwrap_or_default(),
        None => Vec::new(),
    };
    let names = [
        ("a", Key::ArrowUp),
        ("b", Key::ArrowDown),
        ("left", Key::ArrowLeft),
        ("right", Key::ArrowRight),
    ];
    let mut held: Vec<String> = Vec::new();
    for n in 0..count - 17 + steps {
        assert_eq!(h.step(), n as i64 - 181, "one update in every picture");
        let now = of(n);
        let has = |all: &[String], b: &str| all.iter().any(|k| k == b);
        let changes = names.iter().filter(|(b, _)| has(&held, b) != has(&now, b));
        let events = changes.map(|(b, k)| key(*k, has(&now, b))).collect();
        h.frame(events);
        assert!(!h.w.text.contains("R: restart"), "nobody needs help here");
        held = now;
        h.w.seconds = UPDATE;
    }
    h.frames(2);
    assert_eq!(h.status(), Status::Over);
    let time = h.wheel(|w| w.finish_raw()).expect("a time");
    assert_eq!(i64::from(time) & !0x1F, finish);
    for said in [
        "0:28.80",
        "No medal this time",
        "0:04.76 slower than bronze",
        "Keep it",
    ] {
        h.says(said);
    }
    h.no_problems();
}

/// Into the wall beside the start: the car stands, and the line comes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_real_crash_brings_the_line() {
    let mut h = rom_hall(None);
    h.select("sta/practice/0");
    h.drive();
    h.until(5);
    h.down(Key::ArrowRight);
    for _ in 0..900 {
        if h.w.text.contains("R: restart") {
            break;
        }
        h.frame(Vec::new());
    }
    h.says("R: restart");
    let how = h.wheel(|w| {
        let s = w.drive().state();
        (
            w.kmh(),
            w.step_now(),
            s.car.upside_down,
            s.car.on_ground,
            s.near.current,
        )
    });
    let (kmh, step, ..) = how;
    assert!(
        kmh < 40 && step < 300,
        "against the wall, not later on the grass: {how:?}"
    );
    h.no_problems();
}

/// `RallyB2` is `ral/easy/1`: the letters A to E are the difficulties.
fn tracks_by_code(code: &str) -> String {
    let at = code.len() - 2;
    let (env, place) = code.split_at(at);
    let env = &env.to_lowercase()[..3];
    let (letter, number) = place.split_at(1);
    let difficulty = match letter {
        "A" => "practice",
        "B" => "easy",
        "C" => "medium",
        "D" => "hard",
        _ => "extreme",
    };
    let number: u32 = number.parse().expect("a number");
    format!("{env}/{difficulty}/{}", number - 1)
}

/// The real thing with the real UI: a race of the game with the arrow keys, kept, and taken over in the middle.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_real_race_through_the_ui() {
    let Some(shared) = gpu("a_real_race_through_the_ui") else {
        return;
    };
    let mut h = rom_hall(Some(&shared));
    h.select("sta/practice/0");
    h.v.turn_to_ghosts();
    h.frames(30);
    h.drive();
    h.until(150);
    // The straight, before the first bend.
    assert!(h.wheel(|w| w.kmh()) > 150, "{}", h.w.text);
    h.down(Key::ArrowLeft);
    h.frames(20);
    h.up(Key::ArrowLeft);
    h.until(400);
    h.up(Key::ArrowUp);
    let ground = h.ground();
    h.click("Stop");
    h.click("Keep it");
    h.wait("the check", Hall::is_checked);
    h.frames(2);
    h.says("its buttons give exactly this drive");
    let file = h.file(1);
    assert_eq!(verdict(&file, ground), Verdict::Same);
    if let Some(dir) = std::env::var_os("TMDS_RENDER_DIR") {
        // For `tmds ghosts check`.
        let path = std::path::Path::new(&dir).join("driven.ghost");
        std::fs::write(path, &file).expect("writes");
    }
    let about = "Besides the drive, its file holds its buttons, its paint, the day of the drive (2";
    assert!(!h.w.text.contains(about), "where the file is made");
    h.click("Save as a file");
    h.frames(2);
    h.says(about);
    // From here on somebody else.
    h.v.playback.seek(200.0);
    h.frames(2);
    h.click("Drive from here");
    h.wait("the wheel", Hall::has_begun);
    h.frames(5);
    assert_eq!((h.step(), h.status()), (200, Status::Paused));
    h.down(Key::ArrowUp);
    h.until(260);
    assert_no_gpu_errors(&h.v);
    // A medal ghost has no buttons.
    h.click("Stop");
    h.click("Leave");
    h.v.playback.set_focus(Medal::Gold);
    h.frames(3);
    assert!(!h.w.text.contains("Drive from here"));
    h.no_problems();
}

/// A save that is dropped on the window while somebody drives waits until they are done.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_dropped_save_waits() {
    let mut h = rom_hall(None);
    h.select("sta/practice/0");
    h.drive();
    h.until(100);
    let saves = [super::own::tests::made_up_save()];
    assert!(h.v.set_saves(&saves, Some(saves[0].id)));
    h.frames(20);
    assert!(h.v.is_driving() && h.step() > 100);
    h.up(Key::ArrowUp);
    h.click("Stop");
    h.click("Keep it");
    h.frames(5);
    assert!(h.v.playback.state().doc.has(1));
    let shown = h.v.selected.expect("a track");
    assert!(shown.as_custom().is_some(), "now it is its turn: {shown:?}");
    h.no_problems();
}

/// A ghost of ours says where it was driven, and is refused elsewhere, with the track's name.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_drive_belongs_to_its_track() {
    let mut h = rom_hall(None);
    let drive = |h: &mut Hall| {
        h.call("drive.start", json!({}));
        h.frame(Vec::new());
        h.call("drive.step", json!({ "steps": 260 }));
        h.call("drive.stop", json!({ "keep": true }));
    };
    h.select("sta/practice/0");
    drive(&mut h);
    let to = json!({ "ghost": "g1", "to": "return" });
    let file = h.call("ghosts.export", to);
    let mut import = |track: &str| {
        h.select(track);
        let from = json!({ "from": { "bytes": file["bytes"] } });
        let is = h.call("ghosts.import", from);
        h.wait("the import", |h| !h.w.host.shell().session().is_busy());
        h.call("jobs.get", json!({ "job": is["job"] }))
    };
    // As many laps and checkpoints: only the layout tells them apart.
    let job = import("sta/practice/1");
    let error = &job["error"]["data"];
    assert_eq!(
        (&error["why"], &error["track"]),
        (&json!("another_track"), &json!("sta/practice/0")),
        "{job}"
    );
    assert_eq!(import("sta/practice/0")["state"], "done");
}

/// Races, platform tracks and puzzles can be driven. The editor's starter tracks cannot.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drive_is_on_every_kind_of_track() {
    let mut h = rom_hall(None);
    for (track, can) in [
        ("sta/extreme/0", true),
        ("des/easy/2", true),
        ("ral/hard/1", true),
        ("pla/practice/0", true),
        ("puz/practice/0", true),
        ("tracks/prebuild0", false),
    ] {
        if h.v.select(track).is_err() {
            panic!("no {track}");
        }
        h.frames(5);
        assert_eq!(h.w.middle_of("Drive").is_some(), can, "{track}");
    }
}

/// **Only the look.** The same fingers on the same track give the same drive to the last bit, whatever stands in the place of the game's block: the file with its
/// buttons and its checksums, the ground, and where the medal ghosts are.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_changed_block_changes_no_drive() {
    use super::my_block_tests::{block, lifted, saved};
    use tmds_core::pieces::Environment::Stadium;

    let drive = |with_block: bool| {
        let mut h = rom_hall(None);
        h.select("sta/practice/0");
        if with_block {
            // The start itself, three metres higher.
            let file = lifted(&saved(&h.v, (Stadium, 0x04), None, false), 3.0);
            h.v.show_block(&block(file));
            h.frames(3);
            h.says("Your block is here");
            h.says("You have moved the road or a wall.");
        }
        h.call("drive.start", json!({ "skin": 0 }));
        h.frame(Vec::new());
        h.call("drive.step", json!({ "steps": 180 }));
        for (steps, left, right) in [
            (150, false, false),
            (25, true, false),
            (120, false, false),
            (40, false, true),
            (300, false, false),
        ] {
            let held = json!({ "accelerate": true, "left": left, "right": right });
            h.call("drive.hold", held);
            h.call("drive.step", json!({ "steps": steps }));
        }
        let at = h.wheel(|w| (w.position(), w.kmh(), w.step_now()));
        let ground = h.ground();
        h.call("drive.stop", json!({ "keep": true }));
        h.frame(Vec::new());
        // Which cars are listed goes by the camera, and that goes to the block at first.
        h.v.set_mode(Mode::Overview);
        h.v.playback.seek(400.0);
        h.frames(3);
        let ghosts = h.v.ghost_cars();
        let ghosts: Vec<_> = ghosts.iter().map(|c| (c.key, c.parts)).collect();
        (at, ghosts, h.file(1), ground)
    };
    let (games, mine) = (drive(false), drive(true));
    assert!(games.0.2 > 400, "it has driven: {:?}", games.0);
    assert!(!games.1.is_empty(), "there are ghosts");
    assert_eq!(games.0, mine.0);
    assert!(games.1 == mine.1, "the ghosts are elsewhere");
    // Each file is the same drive on the other's ground.
    assert_eq!(verdict(&games.2, mine.3), Verdict::Same);
    assert_eq!(verdict(&mine.2, games.3), Verdict::Same);
    assert!(games.2 == mine.2, "byte for byte");
}
