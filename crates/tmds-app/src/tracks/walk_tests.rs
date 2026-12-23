//! The recorded walk (`docs/studio/session.md` §17): about a hundred clicks, keys and drags through the ghosts of a made-up scene,
//! all through the real UI, and what is painted after each. `walk.txt` was recorded with the code from before the session, so this
//! says that the move has changed nothing a visitor sees.
//!
//! With `TMDS_WALK_DIR` it also writes there, for every step, where each text is, what was drawn ([`super::draw_log`]) and a number for the
//! picture, to compare two versions on one computer. [`the_whole_view_with_the_rom`] does the same for the whole Tracks view: its lists,
//! cameras, options, sizes and times of day. What is drawn needs no graphics card: `--features wgpu/noop` with `WGPU_BACKEND=noop` and
//! `WGPU_NOOP_BACKEND=1`. The pictures are empty then.

use std::fmt::Write as _;

use eframe::egui::{self, Event, Key, Modifiers, PointerButton};

use super::TracksView;
use super::draw_log;
use super::ghost_tests::{rom_view, view};
use super::view_tests::picture;
use crate::test_gpu::gpu;
use crate::test_ui::Window;
use crate::viewers::SourceView;

/// The view without its list: everything that has to do with ghosts.
fn ui(v: &mut TracksView, ui: &mut egui::Ui) {
    v.screen.load(super::LOAD_BUDGET);
    egui::Panel::right("details").show(ui, |ui| {
        v.ghost_info(ui);
        v.ghost_options(ui);
    });
    v.ghost_frame(ui);
    egui::Panel::top("controls").show(ui, |ui| v.controls(ui));
    v.viewport(ui);
}

struct Walk {
    w: Window,
    v: TracksView,
    texts: String,
    all: String,
    before: Vec<String>,
}

impl Walk {
    fn frame(&mut self, events: Vec<Event>) {
        let v = &mut self.v;
        self.w.frame(events, |u| ui(v, u));
        super::trial_tests::walk_check(&self.w, &self.v);
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(Vec::new());
        }
    }

    /// Writes down what has been painted by now, as the difference to the step before.
    fn note(&mut self, what: &str) {
        let now: Vec<String> = self.w.text.lines().map(|l| l.trim().to_owned()).collect();
        writeln!(self.texts, "# {what}").expect("writes");
        for (sign, a, b) in [("-", &self.before, &now), ("+", &now, &self.before)] {
            let mut left = b.clone();
            for l in a.iter().filter(|l| !l.is_empty()) {
                match left.iter().position(|x| x == l) {
                    Some(i) => drop(left.swap_remove(i)),
                    None => writeln!(self.texts, "{sign}{l}").expect("writes"),
                }
            }
        }
        self.before = now;
        writeln!(self.all, "# {what}").expect("writes");
        for (t, r) in &self.w.places {
            writeln!(self.all, "{t:?} {:.1} {:.1}", r.left(), r.top()).expect("writes");
        }
        for d in draw_log::take() {
            writeln!(self.all, "draws {d}").expect("writes");
        }
        if self.v.screen.gpu.is_some() {
            let hash = draw_log::hash(picture(&self.v).rgba);
            writeln!(self.all, "picture {hash:016x}").expect("writes");
        }
    }

    /// Lets it act and a few frames go by.
    fn events(&mut self, what: &str, events: Vec<Event>) {
        self.frame(events);
        self.frames(3);
        self.note(what);
    }

    /// Clicks on the `nth` text that contains `text`.
    fn click(&mut self, text: &str, nth: usize) {
        let mut found = self.w.places.iter().filter(|(t, _)| t.contains(text));
        let at = found.nth(nth).map(|(_, r)| r.center());
        let at = at.unwrap_or_else(|| panic!("no {text} {nth}:\n{}", self.w.text));
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(at, PointerButton::Primary, true)]);
        self.frame(vec![button(at, PointerButton::Primary, false)]);
        // Away, so that no tooltip comes up.
        self.frame(vec![Event::PointerMoved(egui::pos2(500.0, 2.0))]);
        self.frames(3);
        self.note(&format!("click {text} {nth}"));
    }

    /// Presses a key without writing down what is painted.
    fn key_only(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frames(2);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.frame(vec![event(true)]);
        self.events(&format!("key {key:?} {modifiers:?}"), vec![event(false)]);
    }

    /// Plays or pauses with the button. Not with the space bar: with that the clock used to start in the same frame, one earlier
    /// than it does now, which would hide every other difference.
    fn space(&mut self) {
        let shown = |t: &str| self.w.places.iter().any(|(p, _)| p.trim() == t);
        let button = if shown("Pause") { "Pause" } else { "Play" };
        self.click(button, 0);
    }

    /// Presses at the first place, moves along the others, noting each, and lets go.
    fn drag(&mut self, what: &str, b: PointerButton, way: &[egui::Pos2]) {
        self.frame(vec![Event::PointerMoved(way[0])]);
        self.events(&format!("{what}: press"), vec![button(way[0], b, true)]);
        for (i, at) in way.iter().enumerate().skip(1) {
            self.events(&format!("{what}: {i}"), vec![Event::PointerMoved(*at)]);
        }
        let last = way[way.len() - 1];
        self.frame(vec![button(last, b, false)]);
        self.events(
            &format!("{what}: let go"),
            vec![Event::PointerMoved(egui::pos2(500.0, 2.0))],
        );
    }

    fn on_the_timeline(&self, shares: &[f32]) -> Vec<egui::Pos2> {
        let id = egui::Id::unique("tracks_timeline");
        let r = self.w.ctx.read_response(id).expect("shown").rect;
        let x = |s: &f32| r.left() + 9.0 + (r.width() - 18.0) * s;
        shares
            .iter()
            .map(|s| egui::pos2(x(s), r.center().y))
            .collect()
    }
}

fn button(pos: egui::Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn wheel(by: f32) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, by),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    }
}

fn walk(w: Window, v: TracksView) -> Walk {
    let mut a = Walk {
        w,
        v,
        texts: String::new(),
        all: String::new(),
        before: Vec::new(),
    };
    let none = Modifiers::NONE;
    let at = |x, y| egui::pos2(x, y);
    a.frames(40);
    a.note("start");
    // Play goes behind the car; the clock, in frames of a sixtieth.
    a.click("Play", 0);
    for _ in 0..4 {
        a.frames(20);
        a.note("20 frames");
    }
    a.click("Pause", 0);
    a.click("Restart", 0);
    for _ in 0..3 {
        a.click("\u{203a}", 0);
    }
    a.click("\u{2039}", 0);
    for k in [Key::Period, Key::Comma, Key::ArrowRight, Key::ArrowLeft] {
        a.key(k, none);
    }
    a.key(Key::ArrowRight, Modifiers::SHIFT);
    a.key(Key::ArrowRight, Modifiers::SHIFT);
    a.key(Key::ArrowLeft, Modifiers::SHIFT);
    // The ghosts: the boxes come first, then the choices of whom to follow.
    a.click("Silver", 0);
    a.click("Bronze", 0);
    a.click("Silver", 1);
    a.click("Bronze", 1);
    a.click("silver", 0);
    a.click("gold", 0);
    a.click("Gold", 0);
    a.click("Gold", 0);
    a.click("Gold", 1);
    for option in [
        "Driven lines",
        "Detailed cars",
        "Names over the ghosts",
        "Hide ghosts that overlap",
        "Detailed cars",
        "Names over the ghosts",
        "Hide ghosts that overlap",
    ] {
        a.click(option, 0);
    }
    // The timeline, paused and playing.
    let way = a.on_the_timeline(&[0.2, 0.3, 0.5, 0.95, 1.2, 0.4]);
    a.drag("timeline", PointerButton::Primary, &way);
    a.key(Key::ArrowRight, none);
    a.space();
    a.frames(10);
    a.note("10 frames");
    let way = a.on_the_timeline(&[0.7, 0.1]);
    a.drag("timeline while it plays", PointerButton::Primary, &way);
    a.space();
    // Every speed.
    for speed in ["1/4x", "1/2x", "2x", "4x", "1x"] {
        a.click(speed, 0);
        a.space();
        a.frames(15);
        a.note("15 frames");
        a.space();
    }
    // The camera behind the car: turned, zoomed, by keys, and back.
    let way = [
        at(300.0, 250.0),
        at(340.0, 260.0),
        at(420.0, 220.0),
        at(200.0, 300.0),
    ];
    a.drag("behind", PointerButton::Primary, &way);
    a.drag(
        "behind, other button",
        PointerButton::Secondary,
        &[at(300.0, 250.0), at(330.0, 250.0)],
    );
    a.frame(vec![Event::PointerMoved(at(300.0, 250.0))]);
    for by in [120.0, -400.0] {
        a.frame(vec![wheel(by)]);
        a.frames(20);
        a.note(&format!("wheel {by}"));
    }
    a.key(Key::ArrowUp, none);
    a.key(Key::Plus, none);
    a.space();
    a.frames(10);
    a.note("10 frames");
    a.space();
    a.click("Reset view", 0);
    for camera in ["Above the car", "Overview", "Start line", "Behind the car"] {
        a.click(camera, 0);
        a.click("\u{203a}", 0);
    }
    // To the end, and from there again.
    let way = a.on_the_timeline(&[0.97, 0.97]);
    a.drag("near the end", PointerButton::Primary, &way);
    a.space();
    a.frames(60);
    a.note("60 frames");
    a.space();
    a.frames(10);
    a.note("10 frames");
    // Nobody left, and back.
    for m in ["Gold", "Silver", "Bronze"] {
        a.click(m, 0);
    }
    a.space();
    a.click("Bronze", 0);
    a.click("Play", 0);
    a.frames(10);
    a.note("10 frames");
    // The space bar does what the button does.
    for _ in 0..3 {
        a.key_only(Key::Space);
        let playing = a.w.text.contains("Pause");
        writeln!(
            a.texts,
            "# Space: {}",
            if playing { "plays" } else { "pauses" }
        )
        .expect("writes");
    }
    a
}

#[test]
fn the_recorded_walk_shows_the_same() {
    let without = Window::new(None, [1000, 760]);
    let v = view(&without);
    let a = walk(without, v);
    let steps = a.texts.lines().filter(|l| l.starts_with('#')).count();
    assert!(steps > 100, "{steps}");
    let recorded = include_str!("walk.txt").replace("\r\n", "\n");
    if let Some(dir) = std::env::var_os("TMDS_WALK_DIR") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::write(dir.join("walk.txt"), &a.texts).expect("writes");
        std::fs::write(dir.join("walk_all.txt"), &a.all).expect("writes");
        if let Some(shared) = gpu("the_recorded_walk_shows_the_same") {
            draw_log::start();
            let w = Window::new(Some(&shared), [1000, 760]);
            let v = view(&w);
            let a = walk(w, v);
            std::fs::write(dir.join("walk_gpu.txt"), &a.all).expect("writes");
        }
    }
    let mut step = "";
    for (n, (a, b)) in a.texts.lines().zip(recorded.lines()).enumerate() {
        if b.starts_with('#') {
            step = b;
        }
        assert_eq!(a, b, "line {}, in {step}", n + 1);
    }
    assert_eq!(a.texts.lines().count(), recorded.lines().count());
}

/// A walk through the whole view with the ROM.
struct Whole {
    w: Window,
    v: TracksView,
    all: String,
    steps: usize,
}

impl Whole {
    fn frame(&mut self, events: Vec<Event>) -> std::time::Duration {
        let v = &mut self.v;
        self.w.frame(events, |u| v.ui(u))
    }

    /// Until nothing moves any more. How many frames that took.
    fn settle(&mut self) -> usize {
        let mut calm = 0;
        for i in 0.. {
            let rests = self.frame(Vec::new()) == std::time::Duration::MAX;
            calm = if rests { calm + 1 } else { 0 };
            if calm > 3 {
                return i;
            }
            assert!(i < 3000, "never comes to rest");
        }
        0
    }

    /// Writes down what there is to see, and what has been drawn since the last step. `loaded`: the step has loaded something, which
    /// takes more or fewer frames each time; then only the last one counts.
    fn note(&mut self, what: &str, frames: usize, loaded: bool) {
        self.steps += 1;
        let mut draws = draw_log::take();
        if loaded {
            draws.drain(..draws.len().saturating_sub(1));
            writeln!(self.all, "# {what}").expect("writes");
        } else {
            writeln!(self.all, "# {what}: {frames} frames").expect("writes");
        }
        for (t, r) in &self.w.places {
            writeln!(self.all, "{t:?} {:.1} {:.1}", r.left(), r.top()).expect("writes");
        }
        for d in draws {
            writeln!(self.all, "draws {d}").expect("writes");
        }
        if self.v.screen.gpu.is_some() {
            let hash = draw_log::hash(picture(&self.v).rgba);
            writeln!(self.all, "picture {hash:016x}").expect("writes");
        }
    }

    fn events(&mut self, what: &str, events: Vec<Event>) {
        self.frame(events);
        let n = self.settle();
        self.note(what, n, false);
    }

    /// Clicks on the first text whose first line is `text`, if there is one.
    fn tap(&mut self, text: &str) -> bool {
        let is_it = |t: &str| t.trim().lines().next() == Some(text);
        let found = self.w.places.iter().find(|(t, _)| is_it(t));
        let Some(at) = found.map(|(_, r)| r.center()) else {
            return false;
        };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(at, PointerButton::Primary, true)]);
        self.frame(vec![button(at, PointerButton::Primary, false)]);
        self.frame(vec![Event::PointerMoved(egui::pos2(700.0, 1.0))]);
        true
    }

    fn click(&mut self, text: &str, loads: bool) -> bool {
        let there = self.tap(text);
        if there {
            let n = self.settle();
            self.note(&format!("click {text}"), n, loads);
        }
        there
    }

    fn must_click(&mut self, text: &str, loads: bool) {
        let there = self.click(text, loads);
        assert!(there, "no {text}:\n{}", self.w.text);
    }

    fn drag(&mut self, what: &str, b: PointerButton, way: &[egui::Pos2]) {
        self.frame(vec![Event::PointerMoved(way[0])]);
        self.events(&format!("{what}: press"), vec![button(way[0], b, true)]);
        for at in &way[1..] {
            self.events(&format!("{what}: {at:?}"), vec![Event::PointerMoved(*at)]);
        }
        let last = way[way.len() - 1];
        self.events(&format!("{what}: let go"), vec![button(last, b, false)]);
    }

    fn key(&mut self, key: Key) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![event(true)]);
        self.events(&format!("key {key:?}"), vec![event(false)]);
    }

    fn open(&mut self, name: &str) {
        self.v
            .select(name)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        self.settle();
        self.note(&format!("open {name}"), 0, true);
    }
}

/// The whole view with real tracks, into `TMDS_WALK_DIR`, outside the repository: what is written holds the game's texts.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_WALK_DIR, checks nothing"]
fn the_whole_view_with_the_rom() {
    let Some(dir) = std::env::var_os("TMDS_WALK_DIR") else {
        return;
    };
    let shared = gpu("the_whole_view_with_the_rom");
    let w = Window::new(shared.as_ref(), [1500, 1700]);
    let v = rom_view(&w);
    draw_log::start();
    let mut a = Whole {
        w,
        v,
        all: String::new(),
        steps: 0,
    };
    a.settle();
    a.note("the first look", 0, true);
    a.must_click("More options", false);
    a.must_click("Technical details", false);
    let at = |x, y| egui::pos2(x, y);
    // Tracks of every kind and environment, one with a balloon, one with a damaged ghost.
    for name in [
        "sta/easy/0",
        "des/practice/1",
        "ral/extreme/0",
        "pla/medium/2",
        "puz/easy/1",
        "tracks/prebuild2",
    ] {
        a.open(name);
        for camera in [
            "Start line",
            "Behind the car",
            "Above the car",
            "Fly around",
            "Overview",
        ] {
            a.click(camera, false);
        }
    }
    // Every option, in three cameras.
    a.open("sta/easy/0");
    for camera in ["Overview", "Start line", "Behind the car"] {
        a.must_click(camera, false);
        for option in [
            "Start, checkpoints, finish",
            "Building grid",
            "Collision shapes",
            "Show lines through the track",
            "Outline every polygon",
            "Distance haze",
            "Driven lines",
        ] {
            // Lines are uploaded with their first use, one per frame.
            a.must_click(option, true);
        }
        for medal in ["Silver", "Bronze"] {
            let text = a.w.places.iter().find(|(t, _)| t.trim().starts_with(medal));
            let text = text.expect("shown").0.trim().to_owned();
            a.must_click(&text, true);
        }
        for option in [
            "Detailed cars",
            "Hide ghosts that overlap",
            "Names over the ghosts",
        ] {
            a.must_click(option, true);
        }
    }
    a.must_click("Reset view", false);
    a.must_click("Overview", false);
    // Times of day, which load beside the picture.
    let words = tmds_core::tracks::TimeOfDay::ALL.map(|t| a.v.words.time_of_day(t).to_owned());
    for word in words.iter().chain([&words[0]]) {
        a.must_click(word, true);
    }
    // The cameras by hand.
    let way = [at(700.0, 500.0), at(760.0, 520.0), at(640.0, 440.0)];
    a.drag("overview", PointerButton::Primary, &way);
    a.drag("overview, moved", PointerButton::Secondary, &way);
    a.events("wheel", vec![Event::PointerMoved(way[0]), wheel(200.0)]);
    a.key(Key::ArrowLeft);
    a.key(Key::Minus);
    a.must_click("Start line", false);
    a.drag("from the start line", PointerButton::Primary, &way);
    a.key(Key::W);
    a.key(Key::Q);
    a.events("wheel", vec![Event::PointerMoved(way[0]), wheel(200.0)]);
    a.must_click("Above the car", false);
    a.drag("above", PointerButton::Primary, &way);
    a.must_click("Reset view", false);
    a.must_click("Overview", false);
    a.must_click("Reset view", false);
    // Playing, from the overview and with the clouds, whichever time of day has them.
    assert!(a.tap("Play"));
    for _ in 0..3 {
        for _ in 0..20 {
            a.frame(Vec::new());
        }
        a.note("plays", 20, false);
    }
    a.must_click("Pause", false);
    let id = super::ghost_bar::timeline_id();
    let rail = a.w.ctx.read_response(id).expect("shown").rect;
    for share in [0.1, 0.5, 0.9] {
        let to = at(rail.left() + rail.width() * share, rail.center().y);
        a.drag("timeline", PointerButton::Primary, &[to]);
        a.must_click("Behind the car", false);
        a.must_click("Overview", false);
    }
    a.must_click("Restart", false);
    for word in &words {
        a.must_click(word, true);
        a.v.moving_sky = true;
        for _ in 0..12 {
            a.frame(Vec::new());
        }
        a.v.moving_sky = false;
        let n = a.settle();
        a.note("clouds", n, false);
    }
    // Other sizes, hidden and back, without panels, and as on a phone.
    for size in [[1100, 900], [700, 900], [390, 800], [1500, 1700]] {
        a.w.size = size;
        a.settle();
        a.note(&format!("size {size:?}"), 0, false);
        a.v.hide();
        a.w.frame(Vec::new(), |_| {});
        let n = a.settle();
        a.note("hidden and back", n, false);
    }
    // The smallest one has closed both.
    for panel in ["List", "Details", "List", "Details", "List", "Details"] {
        a.click(panel, false);
    }
    // From one track to another by the list, in the same colours and in others, and what cannot be opened.
    a.open("sta/practice/0");
    a.must_click("Stadium A2", true);
    a.v.select("sta/easy/9").expect_err("no such track");
    a.settle();
    a.note("no such track", 0, true);
    for environment in ["Desert", "Rally", "Your tracks", "Stadium"] {
        a.must_click(environment, false);
    }
    let dir = std::path::PathBuf::from(dir);
    std::fs::write(dir.join("walk_whole.txt"), &a.all).expect("writes");
    println!("{} steps", a.steps);
    assert!(a.steps > 120, "{}", a.steps);
}

/// Prints how long a frame takes while three ghosts drive in slow motion, with all of the UI, on the GPU. To compare versions, with
/// `--release -- --ignored --nocapture frame_times`.
#[test]
#[ignore = "prints times, checks nothing"]
fn frame_times() {
    let Some(shared) = gpu("frame_times") else {
        return;
    };
    let w = Window::new(Some(&shared), [1000, 760]);
    let v = view(&w);
    let mut a = Walk {
        w,
        v,
        texts: String::new(),
        all: String::new(),
        before: Vec::new(),
    };
    a.frames(40);
    for text in [
        "Silver",
        "Bronze",
        "Hide ghosts that overlap",
        "Driven lines",
        "1/4x",
        "Play",
    ] {
        a.click(text, 0);
    }
    let mut all = Vec::new();
    for _ in 0..600 {
        let start = std::time::Instant::now();
        let v = &mut a.v;
        a.w.frame(Vec::new(), |u| ui(v, u));
        all.push(start.elapsed());
    }
    assert!(a.w.text.contains("Pause"), "it plays to the last frame");
    all.sort();
    let mean = all.iter().sum::<std::time::Duration>() / 600;
    println!(
        "frame: median {:?}, mean {mean:?}, 95 % under {:?}",
        all[300], all[570]
    );
}

/// Prints how long a frame of 1920 x 1080 takes with 100 ghosts beside the medals on a real track (R4.5), without the list and the bar,
/// which are not made for so many yet: until it is handed to the graphics card, and until that has drawn it. In a quiet moment, with
/// `--release -- --ignored --nocapture a_crowd_of_ghosts_takes`.
#[test]
#[ignore = "needs TMDS_ROM, prints times, checks nothing"]
fn a_crowd_of_ghosts_takes() {
    use tmds_core::ghosts::{Ghost, Medal, MedalGhost};
    use tmds_core::tracks::TrackSource;
    use tmds_session::GhostFile;

    let Some(shared) = gpu("a_crowd_of_ghosts_takes") else {
        return;
    };
    let name = "sta/easy/0";
    let source = TrackSource::parse(name).expect("a race");
    let rom = super::rom_tests::rom_source();
    let gold = MedalGhost {
        source,
        medal: Medal::Gold,
    };
    let path = gold.path().expect("a file");
    let bytes = rom.with_views(|_, vfs| vfs.read_path(&path).expect("reads").to_vec());
    let bytes = bytes.expect("the ROM");
    let ghost = Ghost::decode(&bytes).expect("a ghost");
    for own in [0, 100] {
        let mut w = Window::new(Some(&shared), [1920, 1080]);
        let mut v = rom_view(&w);
        v.select(name).expect("selects");
        let file = GhostFile::new(source, &bytes, &ghost);
        w.host.shell().session().put_ghosts(vec![file; own]);
        // One after another, so that they are seen in a row.
        for i in 1..=own {
            let set = serde_json::json!({ "ghosts": format!("g{i}"), "offset_steps": i * 8, "skin": i % 13 });
            let who = tmds_session::Caller::Start;
            let done = w.host.shell().session().call(who, "ghosts.set", set);
            done.expect("sets");
        }
        v.playback.show([true; 3]);
        let mut frame = |v: &mut TracksView| {
            w.frame(Vec::new(), |ui| {
                v.screen.load(super::LOAD_BUDGET);
                v.step_ghosts(ui.ctx());
                v.viewport(ui);
            });
        };
        for _ in 0..400 {
            frame(&mut v);
        }
        for (mode, detailed) in [
            (super::Mode::Follow, true),
            (super::Mode::Overview, true),
            (super::Mode::Overview, false),
        ] {
            v.set_mode(mode);
            v.playback.detailed = detailed;
            v.playback.seek(900.0);
            v.playback.play();
            for _ in 0..30 {
                frame(&mut v);
            }
            let (mut handed, mut drawn) = (Vec::new(), Vec::new());
            for _ in 0..300 {
                let start = std::time::Instant::now();
                frame(&mut v);
                handed.push(start.elapsed());
                let all = wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: None,
                };
                shared.device.poll(all).expect("the device");
                drawn.push(start.elapsed());
            }
            assert!(v.playback.playing(), "to the last frame");
            let cars = v.ghost_cars().len();
            handed.sort();
            drawn.sort();
            println!(
                "{cars:3} cars, {mode:?}, {}: handed over median {:?}, 95 % under {:?}; drawn median {:?}, 95 % under {:?}",
                if detailed { "detailed" } else { "simple" },
                handed[150],
                handed[285],
                drawn[150],
                drawn[285]
            );
        }
    }
}
