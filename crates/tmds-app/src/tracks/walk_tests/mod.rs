//! The recorded walks (`docs/studio/session.md` 17): clicks, keys and drags through a made-up scene, all through the real UI, and what is
//! painted after each. So a move that should change nothing says whether it has.
//!
//! **One file for each area**, with the text it has recorded beside it: each begins with a view of its own, so what somebody changes in one
//! area is in no other one's text. A new area is a new file, a line here, and a text recorded before the first change (an empty file; the
//! test then writes what it should hold into `TMDS_WALK_DIR`).
//!
//! With `TMDS_WALK_DIR` the walks also write there, for every step, where each text is, what was drawn ([`super::draw_log`]) and a number for
//! the picture, to compare two versions on one computer. [`whole`] does the same for the whole Tracks view with the ROM. What is drawn needs
//! no graphics card: `--features wgpu/noop` with `WGPU_BACKEND=noop` and `WGPU_NOOP_BACKEND=1`. The pictures are empty then.

mod cameras;
mod ghosts;
mod lines;
mod playback;
pub mod times;
mod whole;

use std::fmt::Write as _;

use eframe::egui::{self, Event, Key, Modifiers, PointerButton};

use tmds_core::ghosts::Medal;

use super::TracksView;
use super::draw_log;
use super::ghost_tests::view;
use super::view_tests::picture;
use crate::test_gpu::gpu;
use crate::test_ui::Window;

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
        self.click_at(at, &format!("{text} {nth}"));
    }

    fn click_at(&mut self, at: egui::Pos2, what: &str) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(at, PointerButton::Primary, true)]);
        self.frame(vec![button(at, PointerButton::Primary, false)]);
        // Away, so that no tooltip comes up.
        self.frame(vec![Event::PointerMoved(egui::pos2(500.0, 2.0))]);
        self.frames(3);
        self.note(&format!("click {what}"));
    }

    /// Clicks on what says exactly this, on the last one if there are several: a list lies over the rest.
    fn click_exactly(&mut self, text: &str) {
        let mut found = self.w.places.iter().rev();
        let at = found.find(|(t, _)| t.trim() == text);
        let at = at.unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text));
        self.click_at(at.1.center(), text);
    }

    /// Clicks on the box that shows a medal's ghost.
    fn click_box(&mut self, medal: Medal) {
        self.click_at(self.w.box_of(medal), &format!("the box of {medal:?}"));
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

/// A new view, some frames later.
fn begin(w: Window) -> Walk {
    let v = view(&w);
    let mut a = Walk {
        w,
        v,
        texts: String::new(),
        all: String::new(),
        before: Vec::new(),
    };
    a.frames(40);
    a.note("start");
    a
}

/// Walks through one area and compares what is painted with what was recorded.
fn check(area: &str, recorded: &str, walk: fn(&mut Walk)) {
    let mut a = begin(Window::new(None, [1000, 760]));
    walk(&mut a);
    if let Some(dir) = std::env::var_os("TMDS_WALK_DIR") {
        let dir = std::path::PathBuf::from(dir);
        let write =
            |name: String, text: &str| std::fs::write(dir.join(name), text).expect("writes");
        write(format!("{area}.txt"), &a.texts);
        write(format!("{area}_all.txt"), &a.all);
        if let Some(shared) = gpu(area) {
            draw_log::start();
            let mut a = begin(Window::new(Some(&shared), [1000, 760]));
            walk(&mut a);
            write(format!("{area}_gpu.txt"), &a.all);
        }
    }
    let recorded = recorded.replace("\r\n", "\n");
    let mut step = "";
    for (n, (a, b)) in a.texts.lines().zip(recorded.lines()).enumerate() {
        if b.starts_with('#') {
            step = b;
        }
        assert_eq!(a, b, "{area}, line {}, in {step}", n + 1);
    }
    assert_eq!(a.texts.lines().count(), recorded.lines().count(), "{area}");
}
