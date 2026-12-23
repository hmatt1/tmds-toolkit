//! The recorded walk (`docs/studio/session.md` §17): about a hundred clicks, keys and drags through the ghosts of a made-up scene,
//! all through the real UI, and what is painted after each. `walk.txt` was recorded with the code from before the session, so this
//! says that the move has changed nothing a visitor sees.
//!
//! With `TMDS_WALK_DIR` it also writes there, for every step, where each text is and a number for the picture, to compare two
//! versions on one computer.

use std::fmt::Write as _;

use eframe::egui::{self, Event, Key, Modifiers, PointerButton};

use super::TracksView;
use super::ghost_tests::view;
use super::view_tests::picture;
use crate::test_gpu::gpu;
use crate::test_ui::Window;

/// The view without its list: everything that has to do with ghosts.
fn ui(v: &mut TracksView, ui: &mut egui::Ui) {
    v.step_loading(super::LOAD_BUDGET);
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
        if self.v.gpu.is_some() {
            let p = picture(&self.v);
            // FNV-1a.
            let hash = p.rgba.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
                (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
            });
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
