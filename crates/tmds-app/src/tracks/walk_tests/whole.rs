//! The whole Tracks view with real tracks: its lists, cameras, options, sizes and times of day. Nothing of it is recorded here, since it holds
//! the game's texts: it is for comparing two versions on one computer. Each area begins with a view of its own and writes a file of its own.

use std::fmt::Write as _;

use eframe::egui::{self, Event, Key, Modifiers, PointerButton};

use tmds_core::ghosts::Medal;

use super::{button, wheel};
use crate::test_gpu::gpu;
use crate::test_ui::{Patience, Window};
use crate::tracks::ghost_tests::rom_view;
use crate::tracks::view_tests::picture;
use crate::tracks::{TracksView, draw_log};
use crate::viewers::SourceView;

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
        let patience = Patience::new();
        for i in 0.. {
            let rests = self.frame(Vec::new()) == std::time::Duration::MAX;
            calm = if rests { calm + 1 } else { 0 };
            if calm > 3 {
                return i;
            }
            patience.check("rest");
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

/// Into `TMDS_WALK_DIR`, which should be outside the repository.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_WALK_DIR, checks nothing"]
fn the_whole_view_with_the_rom() {
    let Some(dir) = std::env::var_os("TMDS_WALK_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    type Area = (&'static str, fn(&mut Whole));
    let areas: [Area; 7] = [
        ("tracks", tracks),
        ("options", options),
        ("times_of_day", times_of_day),
        ("cameras", cameras),
        ("playing", playing),
        ("window", window),
        ("list", list),
    ];
    let shared = gpu("the_whole_view_with_the_rom");
    draw_log::start();
    let mut steps = 0;
    for (name, walk) in areas {
        let w = Window::new(shared.as_ref(), [1500, 1700]);
        let v = rom_view(&w);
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
        walk(&mut a);
        std::fs::write(dir.join(format!("whole_{name}.txt")), &a.all).expect("writes");
        steps += a.steps;
    }
    println!("{steps} steps");
    assert!(steps > 120, "{steps}");
}

fn words(a: &Whole) -> Vec<String> {
    let all = tmds_core::tracks::TimeOfDay::ALL;
    all.map(|t| a.v.words.time_of_day(t).to_owned()).to_vec()
}

/// Tracks of every kind and environment, one with a balloon, one with a damaged ghost.
fn tracks(a: &mut Whole) {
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
}

/// Every option, in three cameras.
fn options(a: &mut Whole) {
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
        ] {
            a.must_click(option, true);
        }
        // Lines and cars have another page. Lines are uploaded with their first use, one per frame.
        a.must_click("Ghosts and lines (3)", false);
        a.must_click("Lines", true);
        for medal in [Medal::Silver, Medal::Bronze] {
            let at = a.w.box_of(medal);
            a.frame(vec![Event::PointerMoved(at)]);
            a.frame(vec![button(at, PointerButton::Primary, true)]);
            a.frame(vec![button(at, PointerButton::Primary, false)]);
            a.settle();
            a.note(&format!("the box of {medal:?}"), 0, true);
        }
        a.must_click("Detailed cars", true);
        a.must_click("Track", false);
        for option in ["Hide ghosts that overlap", "Names over the ghosts"] {
            a.must_click(option, true);
        }
    }
}

/// They load beside the picture; and the clouds, whichever time of day has them.
fn times_of_day(a: &mut Whole) {
    let words = words(a);
    for word in words.iter().chain([&words[0]]) {
        a.must_click(word, true);
    }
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
}

/// The cameras by hand.
fn cameras(a: &mut Whole) {
    let at = |x, y| egui::pos2(x, y);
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
}

/// Playing, from the overview.
fn playing(a: &mut Whole) {
    let at = |x, y| egui::pos2(x, y);
    assert!(a.tap("Play"));
    for _ in 0..3 {
        for _ in 0..20 {
            a.frame(Vec::new());
        }
        a.note("plays", 20, false);
    }
    a.must_click("Pause", false);
    let id = crate::tracks::ghost_bar::timeline_id();
    let rail = a.w.ctx.read_response(id).expect("shown").rect;
    for share in [0.1, 0.5, 0.9] {
        let to = at(rail.left() + rail.width() * share, rail.center().y);
        a.drag("timeline", PointerButton::Primary, &[to]);
        a.must_click("Behind the car", false);
        a.must_click("Overview", false);
    }
    a.must_click("Restart", false);
}

/// Other sizes, hidden and back, without panels, and as on a phone.
fn window(a: &mut Whole) {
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
}

/// From one track to another by the list, in the same colours and in others, and what cannot be opened.
fn list(a: &mut Whole) {
    a.open("sta/practice/0");
    a.must_click("Stadium A2", true);
    a.v.select("sta/easy/9").expect_err("no such track");
    a.settle();
    a.note("no such track", 0, true);
    for environment in ["Desert", "Rally", "Your tracks", "Stadium"] {
        a.must_click(environment, false);
    }
}
