//! The editor through the real UI: a drive is kept, edited with the mouse, with keys and with a finger, on a made-up course; and what a change
//! costs on a real race (ignored by default; it fails, never passes, without `TMDS_ROM`).

use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, pos2};
use serde_json::{Value as Json, json};
use tmds_core::ghosts::Medal;
use tmds_session::{Buttons, Caller, GhostKey};

use super::timeline::{Places, ROWS, START};
use super::{Chosen, surface_id};
use crate::test_gpu::gpu;
use crate::test_ui::{Patience, Window};
use crate::tracks::TracksView;
use crate::tracks::ghost_lines::line_id;
use crate::tracks::ghost_tests::{rom_view, view};
use crate::viewers::SourceView as _;

const L: Buttons = Buttons::LEFT;
const A: Buttons = Buttons::ACCELERATE;
const RUN: GhostKey = GhostKey::Number(2);

struct Desk {
    w: Window,
    v: TracksView,
    whole: bool,
}

fn ui(v: &mut TracksView, whole: bool, ui: &mut egui::Ui) {
    if whole {
        return v.ui(ui);
    }
    if v.drive_ui(ui) {
        return;
    }
    v.screen.load(crate::tracks::LOAD_BUDGET);
    v.ghost_frame(ui);
    let rect = ui.available_rect_before_wrap();
    v.viewport(ui);
    v.sound_over(ui, rect);
}

fn key(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    }
}

impl Desk {
    fn frame(&mut self, events: Vec<Event>) -> Duration {
        let (v, whole) = (&mut self.v, self.whole);
        self.w.frame(events, |u| ui(v, whole, u))
    }

    /// Until nothing moves any more: whatever is shown asks for no more frames.
    fn rest(&mut self) {
        let patience = Patience::new();
        let mut calm = 0;
        while calm < 4 {
            let rests = self.frame(Vec::new()) == Duration::MAX;
            calm = if rests { calm + 1 } else { 0 };
            patience.check("rest");
        }
    }

    fn call(&mut self, name: &str, params: Json) -> Json {
        let mut s = self.w.host.shell().session();
        let r = s.call(Caller::Person, name, params);
        r.unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn click(&mut self, text: &str) {
        let mut all = self.w.places.iter();
        let at = all.find(|(t, _)| t.trim() == text).map(|(_, r)| r.center());
        let at = at.unwrap_or_else(|| panic!("no {text} to click on:\n{}", self.w.text));
        let (v, whole) = (&mut self.v, self.whole);
        self.w.click_at(at, |u| ui(v, whole, u));
    }

    fn tap(&mut self, k: Key, m: Modifiers) {
        self.frame(vec![key(k, true, m)]);
        self.frame(vec![key(k, false, m)]);
    }

    fn says(&self, text: &str) {
        let all = &self.w.text;
        assert!(all.contains(text), "no {text:?} in\n{all}");
    }

    fn places(&self) -> Places {
        let rect = self.w.ctx.read_response(surface_id()).expect("open").rect;
        Places::new(rect, self.w.size[0] < 860)
    }

    /// Where a step is in the row of a button, in the middle of the step.
    fn at(&self, b: Buttons, step: i32) -> Pos2 {
        let p = self.places();
        let i = ROWS.iter().position(|r| r.0 == b).expect("a row");
        let update = (step + START as i32) as f32 + 0.5;
        pos2(self.v.editor.line.x(&p, update), p.row_of(i).center().y)
    }

    fn drag(&mut self, way: &[Pos2], m: Modifiers) {
        let steps = |s: &Self| s.w.host.shell().session().history().len();
        let before = steps(self);
        self.frame(vec![Event::PointerMoved(way[0])]);
        self.frame(vec![button(way[0], true, m)]);
        for at in &way[1..] {
            self.frame(vec![Event::PointerMoved(*at)]);
        }
        self.frame(vec![button(way[way.len() - 1], false, m)]);
        self.frame(Vec::new());
        assert!(steps(self) <= before + 1, "a drag is one step");
    }

    fn held(&self) -> Vec<Buttons> {
        let s = self.v.playback.state();
        s.buttons(RUN).expect("a run").to_vec()
    }

    /// The presses of one button, in steps.
    fn presses(&self, b: Buttons) -> Vec<(i32, i32)> {
        let held = self.held();
        let all = tmds_session::presses_of(&held, 0, held.len());
        let step = |u: usize| u as i32 - START as i32;
        let own = all.into_iter().filter(|p| p.0 == b);
        own.map(|(_, from, to)| (step(from), step(to))).collect()
    }

    fn steps(&self) -> usize {
        self.w.host.shell().session().history().len()
    }

    fn no_problems(&self) {
        assert_eq!(self.w.problems, Vec::<String>::new());
    }

    /// Drives and keeps `g1`, with the gas held, and waits until its buttons have been tried.
    fn keep_a_drive(&mut self, steps: i32) {
        self.call("drive.start", json!({}));
        let patience = Patience::new();
        while self.v.playback.state().drive.wheel().is_none() {
            self.frame(Vec::new());
            patience.check("the wheel");
        }
        self.call("drive.hold", json!({ "accelerate": true }));
        self.call("drive.step", json!({ "steps": steps }));
        self.call("drive.stop", json!({ "keep": true, "name": "Mine" }));
        while self
            .v
            .playback
            .state()
            .can_take_over(GhostKey::Number(1))
            .is_err()
        {
            self.frame(Vec::new());
            patience.check("the check");
        }
        self.rest();
    }
}

fn desk(gpu: Option<&crate::test_gpu::Gpu>, size: [u32; 2]) -> Desk {
    let w = Window::new(gpu, size);
    let v = view(&w);
    let mut d = Desk { w, v, whole: false };
    d.rest();
    d.keep_a_drive(500);
    d
}

/// With the editor open, at the start of the race.
fn editing(gpu: Option<&crate::test_gpu::Gpu>) -> Desk {
    let mut d = desk(gpu, [1280, 800]);
    d.click("Edit");
    d.v.playback.seek(0.0);
    d.rest();
    d.says("Still the same as Mine.");
    d
}

/// The whole way of somebody who has never seen it: Edit, a press, its end, another place, what it says, undo, keeping.
#[test]
fn a_press_is_drawn_and_changed() {
    let mut d = editing(None);
    let steps = d.steps();
    d.says("Drag in a row to press a button");
    for (_, name, _) in ROWS {
        d.says(name);
    }
    // Drawn, forwards and backwards.
    d.drag(&[d.at(L, 20), d.at(L, 30), d.at(L, 49)], Modifiers::NONE);
    assert_eq!(d.presses(L), [(20, 50)]);
    d.drag(&[d.at(L, 120), d.at(L, 101)], Modifiers::NONE);
    assert_eq!(d.presses(L), [(20, 50), (101, 121)]);
    assert_eq!(d.steps(), steps + 2);
    d.says("Not the same as Mine from 0:00.3");
    d.says("20 steps");
    // Its ends, over the other press and back: that one is whole again.
    d.click("+");
    d.rest();
    let end = |d: &Desk, step| {
        d.at(L, step)
            - egui::vec2(
                d.v.editor.line.x(&d.places(), 0.5) - d.v.editor.line.x(&d.places(), 0.0),
                0.0,
            )
    };
    d.drag(&[end(&d, 50), d.at(L, 110), end(&d, 60)], Modifiers::NONE);
    assert_eq!(d.presses(L), [(20, 60), (101, 121)]);
    d.drag(&[end(&d, 20), end(&d, 10)], Modifiers::NONE);
    assert_eq!(d.presses(L), [(10, 60), (101, 121)]);
    // The whole press.
    d.drag(&[d.at(L, 35), d.at(L, 45)], Modifiers::NONE);
    assert_eq!(d.presses(L), [(20, 70), (101, 121)]);
    // Never shorter than a step, and turned round where it is pulled over its other end.
    d.drag(&[end(&d, 70), end(&d, 20)], Modifiers::NONE);
    assert_eq!(d.presses(L)[0], (20, 21));
    d.tap(Key::Z, Modifiers::COMMAND);
    // Left and right exclude each other.
    d.drag(
        &[d.at(Buttons::RIGHT, 40), d.at(Buttons::RIGHT, 49)],
        Modifiers::NONE,
    );
    assert_eq!(d.presses(L), [(20, 40), (50, 70), (101, 121)]);
    // All of it back, one after the other.
    while d.steps() > steps {
        d.tap(Key::Z, Modifiers::COMMAND);
    }
    assert_eq!(d.presses(L), []);
    d.says("Still the same as Mine.");
    d.drag(
        &[d.at(Buttons::BRAKE, 60), d.at(Buttons::BRAKE, 80)],
        Modifiers::NONE,
    );
    d.click("Keep as a ghost");
    d.rest();
    d.says("Mine, edited is a ghost now");
    d.says("Follow");
    assert!(d.v.playback.state().doc.file(2).is_some());
    // Undone it is a run again, and nothing says that a ghost has been kept.
    d.tap(Key::Z, Modifiers::COMMAND);
    d.rest();
    assert!(!d.w.text.contains("is a ghost now"), "{}", d.w.text);
    d.no_problems();
}

/// A run is made, then a drive is kept, then the run: the line under the picture is about what was kept last, whatever its number.
#[test]
fn the_line_is_about_what_was_kept_last() {
    let mut d = editing(None);
    d.drag(
        &[d.at(Buttons::BRAKE, 60), d.at(Buttons::BRAKE, 80)],
        Modifiers::NONE,
    );
    d.call("timeline.close", json!({}));
    d.call("drive.start", json!({}));
    let patience = Patience::new();
    while d.v.playback.state().drive.wheel().is_none() {
        d.frame(Vec::new());
        patience.check("the wheel");
    }
    d.call("drive.step", json!({ "steps": 300 }));
    d.call("drive.stop", json!({ "keep": true, "name": "Later" }));
    d.rest();
    d.says("Later is a ghost now");
    d.call("runs.keep", json!({ "run": "g2" }));
    d.rest();
    d.says("Mine, edited is a ghost now");
    // Undone and done again, it is there again. Another run kept later is told of, too.
    d.call("edit.undo", json!({}));
    d.rest();
    assert!(!d.w.text.contains("is a ghost now"), "{}", d.w.text);
    d.call("edit.redo", json!({}));
    d.rest();
    d.says("Mine, edited is a ghost now");
    d.click("OK");
    d.rest();
    assert!(!d.w.text.contains("is a ghost now"), "{}", d.w.text);
    d.no_problems();
}

/// Kept, undone, opened and done again: the timeline is about a ghost then whose buttons are tried like those of every other one.
#[test]
fn a_ghost_that_comes_back_under_the_timeline() {
    let mut d = editing(None);
    d.drag(
        &[d.at(Buttons::BRAKE, 60), d.at(Buttons::BRAKE, 80)],
        Modifiers::NONE,
    );
    d.click("Keep as a ghost");
    d.rest();
    d.tap(Key::Z, Modifiers::COMMAND);
    d.rest();
    d.click("Edit");
    d.rest();
    d.says("Not the same as Mine from");
    // The key alone: a run that is open is what it is about.
    d.frame(vec![key(Key::Y, true, Modifiers::COMMAND)]);
    let patience = Patience::new();
    loop {
        let text = &d.w.text;
        assert!(!text.contains("cannot be edited"), "{text}");
        if text.contains("They give exactly this drive.") {
            break;
        }
        d.frame(Vec::new());
        patience.check("the check");
    }
    // The panel has another height now.
    d.rest();
    d.click("Edit");
    d.rest();
    let s = d.v.playback.state();
    assert_eq!(s.stage.timeline, Some(GhostKey::Number(3)));
    drop(s);
    d.says("Still the same as Mine, edited.");
    d.no_problems();
}

/// What stands beside the picture is about the run, too, and offers nothing that only a kept ghost has.
#[test]
fn the_details_know_a_run() {
    let mut d = editing(None);
    d.w.frame(Vec::new(), |u| {
        egui::Panel::right("details").show(u, |u| {
            d.v.own_ghost(u);
            d.v.ghost_info(u);
        });
        ui(&mut d.v, false, u);
    });
    d.says("Its buttons can be changed.");
    d.says("Rename");
    for text in [
        "no buttons",
        "Besides the drive",
        "on this device",
        "keep it",
        "Move to the bin",
    ] {
        assert!(!d.w.text.contains(text), "{text}:\n{}", d.w.text);
    }
}

/// The clock and the timeline are one, with the countdown; and all the keys.
#[test]
fn keys_and_the_clock() {
    let mut d = editing(None);
    let ticks = |d: &Desk| d.v.playback.ticks();
    // A click goes there, and so does the ruler.
    let at = d.at(L, 100);
    d.drag(&[at], Modifiers::NONE);
    assert_eq!(ticks(&d), 100.0);
    assert_eq!(d.presses(L), [(100, 101)], "a click is one step");
    d.says("Step 100 \u{b7} ");
    d.tap(Key::Z, Modifiers::COMMAND);
    // With Select it only goes there.
    d.click("Select");
    d.drag(&[d.at(L, 90)], Modifiers::NONE);
    assert_eq!((ticks(&d), d.presses(L)), (90.0, Vec::new()));
    d.click("Draw");
    let ruler = |d: &Desk, step| pos2(d.at(L, step).x, d.places().all.top() + 5.0);
    d.drag(&[ruler(&d, 50), ruler(&d, -60)], Modifiers::NONE);
    assert_eq!(ticks(&d), -60.0);
    d.tap(Key::ArrowRight, Modifiers::NONE);
    d.tap(Key::ArrowRight, Modifiers::SHIFT);
    d.tap(Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(ticks(&d), 0.0);
    d.tap(Key::Space, Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.v.playback.playing());
    d.tap(Key::Space, Modifiers::NONE);
    assert!(!d.v.playback.playing());

    d.drag(&[d.at(L, 20), d.at(L, 29)], Modifiers::NONE);
    d.frame(vec![Event::Copy]);
    let text = d.w.copied.clone().expect("copied");
    assert!(text.contains("tmds_presses"), "{text}");
    d.v.playback.seek(80.0);
    d.frame(vec![Event::Paste(text)]);
    assert_eq!(d.presses(L), [(20, 30), (80, 90)]);
    // What is in the clipboard is something else: then what was copied here.
    d.v.playback.seek(120.0);
    d.frame(vec![Event::Paste("hello".into())]);
    assert_eq!(d.presses(L), [(20, 30), (80, 90), (120, 130)]);
    d.tap(Key::Delete, Modifiers::NONE);
    assert_eq!(d.presses(L), [(20, 30), (80, 90)]);
    // A stretch of time, taken out and put in.
    let long = d.held().len();
    d.drag(&[d.at(A, 10), d.at(A, 60)], Modifiers::SHIFT);
    assert!(matches!(d.v.editor.line.chosen, Some(Chosen::Time(_))));
    let n =
        d.v.editor
            .line
            .chosen
            .as_ref()
            .map_or(0, |c| c.updates().len());
    d.click("Take time out");
    assert_eq!(d.held().len(), long - n);
    assert_eq!(d.v.editor.line.chosen, None);
    assert_eq!(d.presses(L), [(80 - n as i32, 90 - n as i32)]);
    d.tap(Key::Z, Modifiers::COMMAND);
    d.drag(&[d.at(A, 10), d.at(A, 60)], Modifiers::SHIFT);
    d.click("Insert time");
    assert_eq!(d.held().len(), long + n);
    d.tap(Key::A, Modifiers::COMMAND);
    d.frame(vec![Event::Cut]);
    assert!(d.held().iter().all(|b| *b == Buttons::NONE));
    d.says("The buttons end at");
    d.tap(Key::Escape, Modifiers::NONE);
    assert_eq!(d.v.editor.line.chosen, None);
    d.no_problems();
}

/// A click chooses a bar and leaves it as it is, wherever on it, also with a hand that is not quite still.
#[test]
fn a_click_on_a_bar_changes_nothing() {
    let mut d = editing(None);
    d.drag(&[d.at(L, 20), d.at(L, 59)], Modifiers::NONE);
    for zoom in 0..4 {
        let (held, steps) = (d.held(), d.steps());
        let p = d.places();
        let row = p.row_of(0).center().y;
        let ends = [20.0, 60.0].map(|step| d.v.editor.line.x(&p, step + START as f32));
        for x in [
            ends[0] - 3.0,
            ends[0],
            ends[0] + 2.0,
            ends[0] + 9.0,
            ends[1] - 3.0,
            ends[1],
            ends[1] + 4.0,
        ] {
            d.v.editor.line.chosen = None;
            let at = pos2(x, row);
            d.drag(
                &[at, at + egui::vec2(2.0, 1.0), at + egui::vec2(-2.0, 0.0)],
                Modifiers::NONE,
            );
            assert!(
                d.held() == held && d.steps() == steps,
                "zoom {zoom}, {x} of {ends:?}"
            );
            assert_eq!(
                d.v.editor.line.chosen,
                Some(Chosen::Press(L, START + 20..START + 60))
            );
        }
        // Taken beside its end it does not jump there: it moves by as much as the mouse does.
        let from = pos2(ends[1] - 3.0, row);
        let wide = d.v.editor.line.x(&p, 1.0) - d.v.editor.line.x(&p, 0.0);
        d.drag(&[from, from + egui::vec2(8.0 * wide, 0.0)], Modifiers::NONE);
        assert_eq!(d.presses(L), [(20, 68)], "zoom {zoom}");
        d.tap(Key::Z, Modifiers::COMMAND);
        d.click("+");
        d.rest();
    }
}

/// A number that is still being typed when the mouse goes elsewhere: it counts, for the press it was typed for.
#[test]
fn a_typed_number_is_not_lost() {
    let two = |d: &mut Desk| {
        d.drag(&[d.at(L, 120), d.at(L, 139)], Modifiers::NONE);
        d.drag(&[d.at(L, 20), d.at(L, 49)], Modifiers::NONE);
        d.click("50");
        d.tap(Key::A, Modifiers::COMMAND);
        d.frame(vec![Event::Text("61".into())]);
    };
    // Another bar is clicked.
    let mut d = editing(None);
    two(&mut d);
    let steps = d.steps();
    d.drag(&[d.at(L, 130)], Modifiers::NONE);
    assert_eq!(d.presses(L), [(20, 61), (120, 140)]);
    assert_eq!(
        d.v.editor.line.chosen,
        Some(Chosen::Press(L, START + 120..START + 140))
    );
    assert_eq!(d.steps(), steps + 1);
    // Another bar is pulled at once: two steps, one after the other.
    let mut d = editing(None);
    two(&mut d);
    let steps = d.steps();
    let (from, to) = (d.at(L, 130), d.at(L, 140));
    d.frame(vec![Event::PointerMoved(from)]);
    d.frame(vec![button(from, true, Modifiers::NONE)]);
    d.frame(vec![Event::PointerMoved(to)]);
    d.frame(vec![button(to, false, Modifiers::NONE)]);
    d.frame(Vec::new());
    assert_eq!(d.presses(L), [(20, 61), (130, 150)]);
    assert_eq!(d.steps(), steps + 2);
    d.tap(Key::Z, Modifiers::COMMAND);
    assert_eq!(d.presses(L), [(20, 61), (120, 140)]);
    // The bar itself is pulled.
    let mut d = editing(None);
    two(&mut d);
    let (from, to) = (d.at(L, 30), d.at(L, 40));
    d.frame(vec![Event::PointerMoved(from)]);
    d.frame(vec![button(from, true, Modifiers::NONE)]);
    d.frame(vec![Event::PointerMoved(to)]);
    d.frame(vec![button(to, false, Modifiers::NONE)]);
    d.frame(Vec::new());
    assert_eq!(d.presses(L), [(30, 71), (120, 140)]);
    // With Escape it is nothing.
    let mut d = editing(None);
    two(&mut d);
    let steps = d.steps();
    d.tap(Key::Escape, Modifiers::NONE);
    d.rest();
    assert_eq!(
        (d.presses(L), d.steps()),
        (vec![(20, 50), (120, 140)], steps)
    );
    assert!(d.v.editor.line.chosen.is_some(), "that was the field's key");
    // And a button is pressed.
    let mut d = editing(None);
    two(&mut d);
    d.click("New variant");
    d.rest();
    let three = GhostKey::Number(3);
    let held =
        d.v.playback
            .state()
            .buttons(three)
            .expect("a variant")
            .to_vec();
    let left = tmds_session::presses_of(&held, 0, held.len())
        .into_iter()
        .filter(|p| p.0 == L);
    let ends: Vec<usize> = left.map(|p| p.2 - START).collect();
    assert_eq!(ends, [61, 140]);
    d.no_problems();
    // The same with one after which there is no run to change any more.
    let mut d = editing(None);
    two(&mut d);
    d.click("Keep as a ghost");
    d.rest();
    let kept = d.held();
    let left = tmds_session::presses_of(&kept, 0, kept.len())
        .into_iter()
        .filter(|p| p.0 == L);
    assert_eq!(left.map(|p| p.2 - START).collect::<Vec<_>>(), [61, 140]);
    d.no_problems();
}

#[test]
fn undone_steps_come_back_by_key_and_button() {
    let mut d = editing(None);
    d.drag(&[d.at(L, 20), d.at(L, 49)], Modifiers::NONE);
    d.drag(&[d.at(L, 120), d.at(L, 139)], Modifiers::NONE);
    let both = d.presses(L);
    d.tap(Key::Z, Modifiers::COMMAND);
    d.tap(Key::Z, Modifiers::COMMAND);
    assert_eq!(d.presses(L), []);
    d.tap(Key::Y, Modifiers::COMMAND);
    d.click("Redo");
    assert_eq!(d.presses(L), both);
    let steps = d.steps();
    d.click("Redo");
    d.tap(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!((d.presses(L), d.steps()), (both, steps), "nothing is left");
    d.no_problems();
}

/// Tries beside each other: made, named, and gone between, with the view where it was.
#[test]
fn variants_beside_each_other() {
    let mut d = editing(None);
    d.click("+");
    d.rest();
    assert!(!d.w.text.contains("no finish"), "alone it needs no list");
    d.drag(&[d.at(L, 20), d.at(L, 49)], Modifiers::NONE);
    let seen = d.at(L, 20);
    d.click("New variant");
    d.rest();
    assert_eq!(
        d.v.playback.state().stage.timeline,
        Some(GhostKey::Number(3))
    );
    for name in ["Mine, edited  no finish", "Mine, edited 2  no finish"] {
        assert_eq!(
            d.w.places.iter().filter(|(t, _)| t == name).count(),
            1,
            "{name}:\n{}",
            d.w.text
        );
    }
    // Its name is typed over, and going to the other one is enough to be done with that.
    d.click("Mine, edited 2");
    d.tap(Key::A, Modifiers::COMMAND);
    d.frame(vec![Event::Text("Later brake".into())]);
    d.click("Mine, edited  no finish");
    d.rest();
    assert_eq!(d.v.playback.state().stage.timeline, Some(RUN));
    assert_eq!(d.at(L, 20), seen, "the view stays");
    let name = |d: &Desk, n| {
        d.v.playback
            .state()
            .doc
            .name(GhostKey::Number(n))
            .map(str::to_owned)
    };
    assert_eq!(
        (name(&d, 2), name(&d, 3)),
        (Some("Mine, edited".into()), Some("Later brake".into()))
    );
    d.says("Later brake  no finish");
    // Escape leaves a name as it was.
    d.click("Mine, edited");
    d.frame(vec![Event::Text("x".into())]);
    d.tap(Key::Escape, Modifiers::NONE);
    d.rest();
    assert_eq!(name(&d, 2), Some("Mine, edited".into()));
    assert!(d.v.is_editing());
    d.no_problems();
}

/// The buttons end just before the finish, and one press brings the car there.
#[test]
fn the_last_buttons_are_held_when_asked() {
    let mut d = Desk {
        w: Window::new(None, [1400, 800]),
        v: view(&Window::new(None, [1, 1])),
        whole: false,
    };
    d.v = view(&d.w);
    d.rest();
    d.keep_a_drive(5000);
    d.click("Edit");
    d.v.playback.seek(0.0);
    d.rest();
    let finish = {
        let s = d.v.playback.state();
        let driven = s.driven(2).and_then(|r| r.result()?.ghost.finish_record());
        driven.expect("finishes") as i32
    };
    assert!(!d.w.text.contains("Hold the last buttons"));
    let end = d.held().len() as i32 - START as i32;
    let cut = json!({ "run": "g2", "from_step": finish - 30, "to_step": end });
    d.call("runs.delete_steps", cut);
    d.rest();
    let before = (d.steps(), d.held().len());
    d.says("the buttons end at");
    d.click("Hold the last buttons until the finish");
    d.rest();
    d.says("Finish 0:");
    assert_eq!(d.steps(), before.0 + 1);
    assert!((29..33).contains(&(d.held().len() - before.1)));
    // Without gas it does not get there: the button says so and does nothing.
    d.tap(Key::Z, Modifiers::COMMAND);
    let none = json!({ "run": "g2", "from_step": 20, "to_step": finish - 30, "presses": [] });
    d.call("runs.set_presses", none);
    d.rest();
    let steps = d.steps();
    d.click("Hold the last buttons until the finish");
    assert_eq!(d.steps(), steps);
    d.no_problems();
}

/// Where the clock is, how fast the car is there and how far from the original, and what a row stands for.
#[test]
fn it_says_what_is_at_the_white_line() {
    let mut d = editing(None);
    d.v.playback.seek(150.0);
    d.rest();
    d.says("Step 150 \u{b7} ");
    d.says("with the original");
    d.drag(
        &[d.at(Buttons::BRAKE, 60), d.at(Buttons::BRAKE, 100)],
        Modifiers::NONE,
    );
    d.v.playback.seek(150.0);
    d.rest();
    d.says(" m from the original");
    d.says("km/h (-");
    let p = d.places();
    let name = pos2(p.all.left() + 30.0, p.row_of(5).center().y);
    d.says("Back to checkpoint");
    d.frame(vec![Event::PointerMoved(name)]);
    let patience = Patience::new();
    while !d.w.text.contains("back to the last checkpoint") {
        d.frame(Vec::new());
        patience.check("the explanation");
    }
}

/// The lines of the run and of its original are drawn as such for as long as it is edited, and not a moment longer.
#[test]
fn editing_changes_the_lines_and_leaves_them() {
    let Some(shared) = gpu("editing_changes_the_lines_and_leaves_them") else {
        return;
    };
    let mut d = desk(Some(&shared), [1280, 800]);
    d.call("lines.set", json!({ "shown": true, "opacity": 0.8 }));
    d.rest();
    let seen = |d: &Desk| {
        (
            d.v.ghost_lines().iter().map(|l| l.id).collect::<Vec<_>>(),
            crate::tracks::view_tests::picture(&d.v).rgba,
        )
    };
    let (ids, before) = seen(&d);
    assert_eq!(ids.len(), 2, "gold and the drive");
    d.click("Edit");
    d.rest();
    let (ids, editing) = seen(&d);
    assert!(ids.len() == 3 && editing != before);
    // Closed without a change, everything is as it was, to the last pixel.
    d.click("Close");
    d.rest();
    let (ids, after) = seen(&d);
    assert_eq!(ids.len(), 2);
    assert!(after == before);
    // The same with lines switched off: then there are none before and after.
    d.call("lines.set", json!({ "shown": false }));
    d.rest();
    assert_eq!(seen(&d).0.len(), 0);
    d.click("Edit");
    d.rest();
    assert_eq!(seen(&d).0.len(), 2);
    // And their colours have a scale as long as they are seen.
    d.call("lines.set", json!({ "colour": { "by": "speed" } }));
    d.rest();
    d.says("Speed, km/h");
    d.click("Close");
    d.rest();
    assert_eq!(seen(&d).0.len(), 0);
    assert!(!d.w.text.contains("Speed, km/h"));
}

/// The run and its original are drawn in full also if trails are chosen, shown or not, and as thick and strong as lines are: else nobody would see
/// where a change leads.
#[test]
fn editing_shows_whole_lines_beside_trails() {
    let Some(shared) = gpu("editing_shows_whole_lines_beside_trails") else {
        return;
    };
    let mut d = desk(Some(&shared), [1280, 800]);
    d.call("ghosts.set", json!({ "ghosts": "gold", "shown": false }));
    d.call("lines.set", json!({ "shown": true, "width": 5 }));
    d.click("Edit");
    d.rest();
    let picture = |d: &Desk| crate::tracks::view_tests::picture(&d.v).rgba;
    let whole = picture(&d);
    for part in ["trail", "driven", "next"] {
        for shown in [true, false] {
            d.call("lines.set", json!({ "shown": shown, "part": part }));
            d.rest();
            assert!(picture(&d) == whole, "{part}, {shown}");
        }
    }
    // Closed, they are trails again.
    d.call("lines.set", json!({ "shown": true, "part": "trail" }));
    d.click("Close");
    d.rest();
    assert!(picture(&d) != whole);
}

/// What a drag changes is driven, and its line is on the graphics card, in the frame in which the mouse moves.
#[test]
fn a_change_is_seen_in_the_same_frame() {
    let Some(shared) = gpu("a_change_is_seen_in_the_same_frame") else {
        return;
    };
    let mut d = editing(Some(&shared));
    let made_of = |d: &Desk| {
        d.v.lines
            .runs
            .get(&line_id(RUN))
            .map(std::sync::Weak::as_ptr)
    };
    let driven = |d: &Desk| {
        let driver = d.v.playback.driver(RUN).expect("a run");
        std::sync::Arc::as_ptr(&driver)
    };
    let held = |d: &Desk, key| d.v.screen.picture.lines.holds(line_id(key));
    // Without any switch for lines: the run's and that of its original.
    assert!(held(&d, RUN) && held(&d, GhostKey::Number(1)) && !held(&d, Medal::Gold.into()));
    let from = d.at(L, 30);
    d.frame(vec![Event::PointerMoved(from)]);
    d.frame(vec![button(from, true, Modifiers::NONE)]);
    for step in [40, 60, 90] {
        let before = driven(&d);
        let to = d.at(L, step);
        d.frame(vec![Event::PointerMoved(to)]);
        assert_ne!(driven(&d), before, "driven again");
        assert_eq!(made_of(&d), Some(driven(&d)), "its line, too");
    }
    d.frame(vec![button(d.at(L, 90), false, Modifiers::NONE)]);
    d.rest();
    crate::tracks::view_tests::assert_no_gpu_errors(&d.v);
    // Closed, the lines are as they were chosen.
    let lines = |d: &Desk| d.v.ghost_lines().len();
    assert_eq!(lines(&d), 2);
    d.click("Close");
    d.rest();
    assert_eq!(lines(&d), 0);
}

/// A field that shows a number outside its limits says nothing: no step, also after undo, and the window comes to rest.
#[test]
fn showing_a_number_is_no_edit() {
    let mut w = Window::new(None, [400, 200]);
    let studio = w.host.studio();
    for now in [-7, 5, 500] {
        for _ in 0..3 {
            w.frame(Vec::new(), |ui| {
                let mut widgets = crate::widgets::Widgets::new(ui, &studio);
                assert_eq!(widgets.step_field("from", "a step", now, (0, 10)), None);
            });
        }
        let last = w.frame(Vec::new(), |ui| {
            let mut widgets = crate::widgets::Widgets::new(ui, &studio);
            assert_eq!(widgets.step_field("from", "a step", now, (0, 10)), None);
        });
        assert_eq!(last, Duration::MAX, "{now}: comes to rest");
        assert!(w.text.contains(&now.to_string()), "{}", w.text);
    }
}

#[test]
fn steps_are_typed() {
    let mut d = editing(None);
    d.drag(&[d.at(L, 20), d.at(L, 29)], Modifiers::NONE);
    let steps = d.steps();
    let field = |d: &mut Desk, shown: &str, typed: &str| {
        d.click(shown);
        d.tap(Key::A, Modifiers::COMMAND);
        d.frame(vec![Event::Text(typed.into())]);
        d.tap(Key::Enter, Modifiers::NONE);
        d.frame(Vec::new());
    };
    field(&mut d, "30", "77");
    assert_eq!((d.presses(L), d.steps()), (vec![(20, 77)], steps + 1));
    field(&mut d, "20", "-15");
    assert_eq!((d.presses(L), d.steps()), (vec![(-15, 77)], steps + 2));
    // As far as it goes.
    field(&mut d, "-15", "900");
    assert_eq!(d.presses(L), [(76, 77)]);
    d.rest();
    let steps = d.steps();
    d.tap(Key::Z, Modifiers::COMMAND);
    d.rest();
    assert_eq!((d.presses(L), d.steps()), (vec![(-15, 77)], steps - 1));
    d.no_problems();
}

#[test]
fn a_medal_shows_its_steering() {
    let mut d = desk(None, [1280, 800]);
    d.v.playback.set_focus(Medal::Gold);
    d.rest();
    // The bar has no button for that, but the page of the ghosts has.
    assert!(d.w.find("Steering").is_none(), "{}", d.w.text);
    d.call("timeline.open", json!({ "ghost": "gold" }));
    d.rest();
    d.says("How Gold was steered. The game does not record which buttons were pressed");
    assert!(!d.w.text.contains("Accelerate") && !d.w.text.contains("Keep as a ghost"));
    let steps = d.steps();
    let p = d.places();
    let from = p.all.center();
    d.drag(&[from, from + egui::vec2(60.0, 0.0)], Modifiers::NONE);
    assert_eq!(d.steps(), steps, "it only goes there");
    assert!(d.v.playback.ticks() > 0.0);
    // From there to an edited drive of one's own.
    d.click("Drive your own and edit it");
    assert!(d.v.is_driving());
    let patience = Patience::new();
    while d.v.playback.state().drive.wheel().is_none() {
        d.frame(Vec::new());
        patience.check("the wheel");
    }
    // A driving key: whoever presses one has read what they do.
    d.tap(Key::ArrowUp, Modifiers::NONE);
    d.call("drive.step", json!({ "steps": 300 }));
    d.frame(Vec::new());
    d.click("Stop");
    d.click("Keep it");
    d.rest();
    d.says("Drive 1 is a ghost now");
    while !d.v.playback.state().can_take_over(RUN).is_ok() {
        d.frame(Vec::new());
        patience.check("the check");
    }
    // The panel has another height now.
    d.rest();
    d.click("Edit");
    d.rest();
    d.says("Still the same as Drive 1.");
    d.no_problems();
}

/// Whoever presses Left sees the curve go to the side that says Left.
#[test]
fn left_is_left() {
    let mut d = editing(None);
    d.drag(&[d.at(L, 60), d.at(L, 90)], Modifiers::NONE);
    d.frame(Vec::new());
    let steering = &d.v.editor.own.steering;
    let (least, most) = steering
        .iter()
        .fold((0.0f32, 0.0f32), |(a, b), v| (a.min(*v), b.max(*v)));
    assert!(
        least == 0.0 && most > 0.5,
        "above the middle: {least} {most}"
    );
}

/// The sound is not out of reach because somebody edits: its card opens over the picture, or over all of a small window.
#[test]
fn the_sound_is_there_while_editing() {
    for size in [[1280, 800], [1000, 700], [390, 780]] {
        let mut d = desk(None, size);
        d.click("Edit");
        d.rest();
        for text in [
            "Play",
            "Undo",
            "Redo",
            "New variant",
            "Keep as a ghost",
            "Discard",
            "Close",
        ] {
            assert!(
                d.w.find(text).is_some(),
                "{size:?}: no {text}:\n{}",
                d.w.text
            );
        }
        let arrow = d.w.sound_arrow().expect("the arrow");
        let (v, whole) = (&mut d.v, d.whole);
        d.w.click_at(arrow, |u| ui(v, whole, u));
        d.rest();
        d.says("What you hear");
        d.says("The sound is off.");
        assert!(d.w.find("Sound").is_some(), "its switch");
        let ways_out = d.w.places.iter().filter(|(t, _)| t == "Close").count();
        assert!(ways_out >= 1, "{size:?}:\n{}", d.w.text);
        d.no_problems();
    }
}

/// With a finger, on a phone: nothing is drawn by accident.
#[test]
fn on_a_phone_buttons_do_it() {
    let mut d = desk(None, [390, 780]);
    let height = |d: &Desk| {
        let picture = d.w.ctx.read_response(d.v.view_id.expect("shown"));
        picture.expect("shown").rect.height()
    };
    d.click("Edit");
    d.rest();
    assert!(height(&d) > 200.0, "{}", height(&d));
    d.says("Tap a bar to change it");
    d.drag(&[d.at(L, 60), d.at(L, 100)], Modifiers::NONE);
    assert_eq!(d.presses(L), [], "it goes along the timeline");
    let at = d.v.playback.ticks() as i32;
    // Whatever is said, nothing moves away under the finger.
    let surface = d.places().all;
    d.click("Press Left here");
    assert_eq!(d.places().all, surface);
    assert_eq!(d.presses(L), [(at, at + 10)]);
    d.click("End +");
    d.click("Start -");
    assert_eq!(d.presses(L), [(at - 1, at + 11)]);
    d.click("End -");
    let steps = d.steps();
    d.click("Undo");
    assert_eq!(
        (d.presses(L), d.steps()),
        (vec![(at - 1, at + 11)], steps - 1)
    );
    d.click("Delete");
    assert_eq!(d.presses(L), []);
    // Everything can be reached.
    for text in [
        "Redo",
        "New variant",
        "Play",
        "Paste",
        "Keep as a ghost",
        "Discard",
        "Close",
    ] {
        assert!(d.w.find(text).is_some(), "no {text}:\n{}", d.w.text);
    }
    d.no_problems();
}

/// From the white line on by hand, and it is the same run with the same timeline.
#[test]
fn driving_on_by_hand() {
    let mut d = editing(None);
    d.v.playback.seek(100.0);
    d.frame(Vec::new());
    d.click("Drive from here");
    let patience = Patience::new();
    while d.v.playback.state().drive.wheel().is_none() {
        d.frame(Vec::new());
        patience.check("the wheel");
    }
    d.frame(vec![key(Key::ArrowUp, true, Modifiers::NONE)]);
    d.frame(vec![key(Key::ArrowLeft, true, Modifiers::NONE)]);
    for _ in 0..60 {
        d.frame(Vec::new());
    }
    d.click("Stop");
    d.click("Put it into the run");
    d.rest();
    assert!(d.v.is_editing());
    let left = d.presses(L);
    assert!(
        left.len() == 1 && (100..104).contains(&left[0].0),
        "{left:?}"
    );
    assert!((150..180).contains(&(d.held().len() - START)));
    d.says("The buttons end at");
    d.click("Undo");
    assert_eq!(d.presses(L), []);
    d.no_problems();
}

/// Zooming keeps the place under the pointer, goes from the whole run to single steps, and no further.
#[test]
fn the_wheel_zooms() {
    let mut d = editing(None);
    let at = d.at(A, 150);
    let step_at = |d: &Desk, x: f32| {
        let p = d.places();
        let (a, b) = (d.v.editor.line.x(&p, 0.0), d.v.editor.line.x(&p, 1.0));
        ((x - a) / (b - a), b - a)
    };
    let (before, whole) = step_at(&d, at.x);
    let wheel = |by: f32| Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, by),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    };
    d.frame(vec![Event::PointerMoved(at)]);
    d.frame(vec![wheel(120.0)]);
    d.rest();
    let (after, wide) = step_at(&d, at.x);
    assert!(
        (after - before).abs() < 0.2 && wide > whole * 1.5,
        "{before} {after}"
    );
    for _ in 0..20 {
        d.frame(vec![wheel(300.0)]);
    }
    d.rest();
    assert_eq!(step_at(&d, at.x).1, 12.0);
    for _ in 0..30 {
        d.frame(vec![wheel(-300.0)]);
    }
    d.rest();
    assert!((step_at(&d, at.x).1 - whole).abs() < 1.0e-3);
}

/// Nothing of egui's own is used, and nothing in the panel reacts without sending something.
#[test]
fn the_fence_stands_round_the_editor() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tracks/editor");
    for f in std::fs::read_dir(&dir).expect("reads").flatten() {
        let text = std::fs::read_to_string(f.path()).expect("reads");
        let line = "#![forbid(clippy::disallowed_methods)]";
        let is_tests = f.file_name() == "tests.rs";
        assert!(is_tests || text.lines().any(|l| l == line), "{f:?}");
    }
    let d = editing(None);
    let bar = d.w.ctx.read_response(surface_id()).expect("open").rect;
    let all = egui::Rect::from_min_max(
        pos2(0.0, bar.top() - 60.0),
        pos2(d.w.size[0] as f32, d.w.size[1] as f32),
    );
    let found = crate::widgets::check::strangers(&d.w.ctx, all, &d.w.painted);
    assert!(found.is_empty(), "without a command: {found:#?}");
}

// --- against the ROM ----------------------------------------------------------------------------------------

/// What a change costs on a race of a minute: in the session, and the whole frame with the line on the graphics card.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_a_change_costs() {
    let shared = gpu("what_a_change_costs");
    let w = Window::new(shared.as_ref(), [1280, 800]);
    let v = rom_view(&w);
    let mut d = Desk { w, v, whole: true };
    d.v.select("ral/easy/1").expect("a race");
    d.frame(Vec::new());
    let patience = Patience::new();
    while d.v.screen.picture.loading.is_some() || !d.v.playback.state().is_ready() {
        d.frame(Vec::new());
        patience.check("the track");
    }
    // A minute, wherever it goes.
    d.keep_a_drive(3600 + START as i32);
    d.call("runs.add", json!({ "of": "g1", "open": true }));
    d.rest();
    let median = |mut all: Vec<Duration>| {
        all.sort();
        (all[all.len() / 2], all[all.len() * 19 / 20])
    };
    for step in [-100, 0, 1800, 3500] {
        let (mut alone, mut frames) = (Vec::new(), Vec::new());
        for i in 0..60 {
            let set = |to: i32| {
                json!({ "run": "g2", "from_step": step, "to_step": step + 60, "buttons": ["left"],
                    "presses": [{ "button": "left", "from_step": step, "to_step": step + to }] })
            };
            let before = d.steps();
            let start = Instant::now();
            d.call("runs.set_presses", set(10 + 2 * (i % 20)));
            alone.push(start.elapsed());
            assert_eq!(d.steps(), before + 1, "it changes something");
            // The same with everything that a frame does.
            d.frame(Vec::new());
            let start = Instant::now();
            d.call("runs.set_presses", set(11 + 2 * (i % 20)));
            d.frame(Vec::new());
            if let Some(g) = &shared {
                let all = wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: None,
                };
                g.device.poll(all).expect("the device");
            }
            frames.push(start.elapsed());
        }
        let ((a, b), (c, e)) = (median(alone), median(frames));
        println!(
            "a change at step {step:4}: session {a:?}, 95 % under {b:?}; with the whole frame and the GPU {c:?}, 95 % under {e:?}"
        );
    }
    let mut frames = Vec::new();
    for _ in 0..60 {
        let start = Instant::now();
        d.frame(Vec::new());
        frames.push(start.elapsed());
    }
    println!("a frame without a change: {:?}", median(frames).0);
    // Longer ones, changed at the start: up to 200 seconds in one go, then in portions.
    for seconds in [180, 600] {
        let end = seconds * 60;
        let hold = json!({ "run": "g2", "from_step": 0, "to_step": end, "buttons": ["horn"],
            "presses": [{ "button": "horn", "from_step": end - 5, "to_step": end }] });
        d.call("runs.set_presses", hold);
        d.rest();
        let (mut first, mut whole) = (Vec::new(), Vec::new());
        for i in 0..20 {
            let set = json!({ "run": "g2", "from_step": 0, "to_step": 60, "buttons": ["left"],
                "presses": [{ "button": "left", "from_step": 0, "to_step": 10 + i }] });
            let start = Instant::now();
            d.call("runs.set_presses", set);
            first.push(start.elapsed());
            while !d.v.playback.state().driven(2).expect("a run").is_done() {
                d.frame(Vec::new());
            }
            whole.push(start.elapsed());
        }
        println!(
            "a run of {seconds} s, changed at the start: {:?}, all of it after {:?}",
            median(first).0,
            median(whole).0
        );
    }
    // What a program can try, with a minute again.
    let cut = json!({ "run": "g2", "from_step": 3600, "to_step": 36_000 });
    d.call("runs.delete_steps", cut);
    d.rest();
    for from in [0, 1800, 3500] {
        let variants: Vec<Json> = (0..2000)
            .map(|i| {
                json!({ "changes": [{ "from_step": from, "to_step": from + 60, "buttons": ["left"],
                    "presses": [{ "button": "left", "from_step": from + i % 50, "to_step": from + i % 50 + 8 }] }] })
            })
            .collect();
        for until in [None, Some(from + 120)] {
            let ask = json!({ "run": "g2", "variants": variants, "until_step": until, "at_step": from + 100,
                "most_steps": 100_000 });
            let start = Instant::now();
            let r = d.call("runs.try", ask);
            let (took, n) = (start.elapsed(), r["tried"].as_u64().expect("a number"));
            println!(
                "variants from step {from}, until {until:?}: {n} in {took:?}, {:.0} a second",
                n as f64 / took.as_secs_f64()
            );
        }
        // How long the window stands still if nothing is said about that.
        let ask = json!({ "run": "g2", "variants": variants, "until_step": from + 120 });
        let start = Instant::now();
        let n = d.call("runs.try", ask)["tried"].clone();
        println!("one call as it is by default: {n} in {:?}", start.elapsed());
    }
    // The longest run there is, of which one step is another one: nearly all of it is copying and comparing.
    let set = json!({ "run": "g2", "from_step": 107_000, "to_step": 107_001, "buttons": ["horn"],
        "presses": [{ "button": "horn", "from_step": 107_000, "to_step": 107_001 }] });
    d.call("runs.set_presses", set);
    d.rest();
    let end = 107_001;
    let last = json!({ "from_step": end - 1, "to_step": end, "presses": [] });
    let whole = json!({ "from_step": 0, "to_step": end, "buttons": ["horn"], "presses": [] });
    for (what, change) in [("one step", last), ("every step", whole)] {
        let ask = json!({ "run": "g2", "variants": vec![json!({ "changes": [change] }); 500], "until_step": 0 });
        let start = Instant::now();
        let n = d.call("runs.try", ask)["tried"].clone();
        println!("half an hour, {what} changed: {n} in {:?}", start.elapsed());
    }
    d.no_problems();
}
