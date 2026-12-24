//! The driven lines through the real view.

use std::rc::Rc;
use std::time::Duration;

use eframe::egui::{self, Event};
use serde_json::{Value as Json, json};
use tmds_core::ghosts::Medal;
use tmds_session::made_up::{self, Drive, ghost};
use tmds_session::{Caller, Gradient, PRESETS};

use super::*;
use crate::test_gpu::{Gpu, gpu};
use crate::test_ui::{Patience, Window};
use crate::tracks::ghost_tests::view;
use crate::tracks::view_tests::{assert_no_gpu_errors, picture};
use crate::widgets::check::strangers;

#[test]
fn the_driven_line_is_whole() {
    let d = Driver::new(ghost(Drive::Straight, 200), None);
    let o = line(&d, [1, 2, 3]);
    let l = &o.lines;
    assert!(l.windows(2).all(|w| w[0].b == w[1].a), "no gap");
    let (first, last) = (l[0].a, l[l.len() - 1].b);
    assert!((first[2] - 100.0).abs() < 0.01 && (last[2] - 219.5).abs() < 0.01);
    assert!(
        (first[1] - 5.5).abs() < 0.01,
        "through the car, not the road"
    );
    assert!(l.len() < 245, "standing still adds nothing");
    assert_eq!(l[0].color, [1, 2, 3, 255]);
    assert_eq!(o.along.len(), l.len());
}

// --- through the real view ----------------------------------------------------------------------------------

/// The race's part of the view, as `ui` has it.
fn ui(v: &mut TracksView, ui: &mut egui::Ui) {
    if v.drive_ui(ui) {
        return;
    }
    v.screen.load(crate::tracks::LOAD_BUDGET);
    egui::Panel::right("details")
        .default_size(300.0)
        .show(ui, |ui| v.ghost_info(ui));
    v.ghost_frame(ui);
    v.viewport(ui);
}

struct Desk {
    w: Window,
    v: TracksView,
}

impl Desk {
    fn new(gpu: Option<&Gpu>) -> Self {
        let w = Window::new(gpu, [1280, 1000]);
        let v = view(&w);
        let mut d = Self { w, v };
        d.settle();
        d
    }

    fn frame(&mut self, events: Vec<Event>) -> Duration {
        let v = &mut self.v;
        let next = self.w.frame(events, |u| ui(v, u));
        assert_eq!(self.w.problems, Vec::<String>::new());
        next
    }

    fn settle(&mut self) {
        let patience = Patience::new();
        let mut calm = 0;
        while calm < 3 {
            let rests = self.frame(Vec::new()) == Duration::MAX;
            let there = self.v.screen.picture.loading.is_none();
            calm = if rests && there { calm + 1 } else { 0 };
            patience.check("rest");
        }
    }

    fn place(&self, text: &str) -> egui::Rect {
        let found = self.w.places.iter().find(|(t, _)| t.trim() == text);
        found
            .unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text))
            .1
    }

    fn click(&mut self, text: &str) {
        self.press(self.place(text).center(), true);
        self.press(self.place(text).center(), false);
        self.frame(vec![Event::PointerMoved(egui::pos2(400.0, 2.0))]);
        self.settle();
    }

    fn press(&mut self, at: egui::Pos2, pressed: bool) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }]);
    }

    /// Where the slider with this name is: right behind it.
    fn slider(&self, name: &str) -> egui::Rect {
        let label = self.place(name);
        let from = egui::pos2(label.right() + 12.0, label.center().y - 8.0);
        egui::Rect::from_min_size(from, egui::vec2(100.0, 16.0))
    }

    fn undo(&mut self) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key: egui::Key::Z,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }]);
        }
        self.settle();
    }

    fn call(&self, name: &str, params: Json) {
        let s = self.w.host.shell();
        let done = s.session().call(Caller::Person, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    }

    fn look(&self) -> LineLook {
        self.v.playback.state().doc.line(None)
    }

    fn steps(&self) -> usize {
        self.w.host.shell().session().history().len()
    }

    /// Lines uploaded, and bytes of looks written.
    fn cost(&self) -> (usize, usize) {
        let gpu = self.v.screen.gpu.as_ref().expect("a device");
        let r = gpu.shared.renderer.borrow();
        (r.uploads_made(), r.look_bytes_written())
    }

    fn has_colour(&self, near: [u8; 3]) -> bool {
        let img = picture(&self.v);
        let px = img.rgba.as_chunks::<4>().0;
        px.iter()
            .any(|p| (0..3).all(|k| p[k].abs_diff(near[k]) < 3))
    }
}

/// While they are off there is one switch and nothing else. Every choice is a step that Ctrl+Z takes back.
#[test]
fn the_panel_begins_with_one_switch() {
    let mut d = Desk::new(None);
    for text in ["Thickness", "One colour", "By speed", "More", "Low"] {
        assert!(!d.w.text.contains(text), "{text}:\n{}", d.w.text);
    }
    d.click("Lines");
    assert!(d.v.lines.on && d.v.playback.state().doc.lines_shown());
    d.place("Thickness");
    assert!(!d.w.text.contains("Low"), "one colour has no scale");
    d.click("By speed");
    assert_eq!(d.look().gradient().map(|g| g.by), Some(LineBy::Speed));
    for text in [
        "Green to red",
        "Purple to yellow",
        "Low",
        "High",
        "Speed, km/h",
    ] {
        d.place(text);
    }
    // 0.5 u per step are 107.7 km/h.
    d.place("≤ 100");
    d.place("≥ 110");
    d.click("Blue to yellow");
    let blue = PRESETS.iter().find(|p| p.name == "Blue to yellow");
    let blue = blue.expect("there").stops();
    assert_eq!(d.look().gradient().map(|g| g.stops.clone()), Some(blue));
    d.undo();
    assert_eq!(
        d.look().gradient().map(|g| (**g).clone()),
        Some(Gradient::default())
    );
    d.undo();
    d.undo();
    assert!(!d.v.lines.on && d.steps() == 0);
    assert!(!d.w.text.contains("Thickness"));
}

/// Trails are beside the lines, without opening anything, and each choice is one step. Off and back, and lines and back, bring what was there.
#[test]
fn trails_are_found_beside_the_lines() {
    let mut d = Desk::new(None);
    let shown = |d: &Desk| {
        let s = d.v.playback.state();
        (s.doc.lines_shown(), s.doc.line(None).part)
    };
    d.click("Trails");
    assert_eq!((shown(&d), d.steps()), ((true, LinePart::Trail), 1));
    d.place("2.5");
    d.place("0.70");
    // As long as the slider says, in one step.
    let rail = d.slider("Length");
    d.press(rail.center(), true);
    d.frame(vec![Event::PointerMoved(rail.right_center())]);
    d.press(rail.right_center(), false);
    d.settle();
    assert!(d.look().trail_s > 10.0 && d.steps() == 2);
    d.undo();
    assert_eq!(d.look().trail_s, 2.5);
    d.click("Off");
    assert!(!shown(&d).0 && !d.w.text.contains("Length"));
    d.click("Trails");
    assert_eq!(shown(&d), (true, LinePart::Trail));
    d.click("Lines");
    assert_eq!(shown(&d), (true, LinePart::Whole));
    assert!(!d.w.text.contains("Length"));
    // Lines and trails have a thickness and a strength each: what is chosen for the one is not the other's, and is there again.
    d.call("lines.set", json!({ "width": 6, "opacity": 0.9 }));
    d.click("Trails");
    d.place("0.70");
    d.call("lines.set", json!({ "width": 1.2, "opacity": 0.4 }));
    let of = |d: &Desk| {
        let l = d.look();
        (l.width.value(), l.width.of, (l.opacity * 100.0).round())
    };
    d.settle();
    d.place("1.20");
    d.click("Lines");
    assert_eq!(of(&d), (6.0, WidthIn::Screen, 90.0));
    d.click("Trails");
    assert_eq!(of(&d), (1.2, WidthIn::World, 40.0));
    d.click("Lines");
    // Another part of the lines comes back, too, and is not lost by switching them off.
    d.click("More");
    d.click("So far");
    d.click("Off");
    d.click("Lines");
    assert_eq!(shown(&d), (true, LinePart::Driven));
    d.click("Trails");
    d.click("Lines");
    assert_eq!(shown(&d), (true, LinePart::Driven));
    // One ghost alone.
    d.click("Silver");
    d.click("Trail");
    let silver = d.v.playback.state().line(Medal::Silver.into());
    assert_eq!(
        (silver.part, shown(&d).1),
        (LinePart::Trail, LinePart::Driven)
    );
    d.place("Length");
    // With the others again it has nothing left of its own, whatever part it had it for.
    d.call(
        "lines.set",
        json!({ "ghosts": "silver", "width": 2, "opacity": 0.3, "trail_s": 8 }),
    );
    d.settle();
    d.click("Same as all");
    let own = |d: &Desk| {
        let s = d.v.playback.state();
        let source = s.race.as_ref().expect("a race").source;
        s.doc.has_own_line(Whose::of(source, Medal::Silver.into()))
    };
    assert!(!own(&d));
}

/// The colours are taken from the picture: it shows what was chosen, in the frame in which it was chosen, and nothing is uploaded for it.
#[test]
fn looks_change_at_once_and_upload_nothing() {
    let Some(gpu) = gpu("looks_change_at_once_and_upload_nothing") else {
        return;
    };
    let mut d = Desk::new(Some(&gpu));
    d.click("Lines");
    let uploads = d.cost().0;
    let gold = crate::tracks::ghost_ui::usual_color(Medal::Gold.into());
    assert!(d.has_colour(gold), "each its own");
    // All of them go at one speed here: the highest colour, or nearly.
    d.call(
        "lines.set",
        json!({ "colour": { "by": "speed", "range": { "min": 10, "max": 50 } }, "width": 6 }),
    );
    d.settle();
    assert!(d.has_colour([230, 40, 40]) && !d.has_colour(gold));

    // A drag of the slider: a step of the undo list, however many frames it takes, and each is seen in its own.
    let steps = d.steps();
    let rail = d.slider("Thickness");
    let at = |share: f32| egui::pos2(rail.left() + rail.width() * share, rail.center().y);
    d.press(at(0.5), true);
    for i in 0..10 {
        let before = (d.look().width, picture(&d.v).rgba);
        d.frame(vec![Event::PointerMoved(at(0.52 + i as f32 * 0.04))]);
        assert!(d.look().width.value() > before.0.value(), "{i}");
        assert!(picture(&d.v).rgba != before.1, "{i}: not in this frame");
    }
    // It still moves in the frame in which it is let go: that belongs to the drag as well.
    let before = d.look().width.value();
    let end = at(0.98);
    d.frame(vec![
        Event::PointerMoved(end),
        Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    d.settle();
    assert_eq!(d.steps(), steps + 1);
    assert!(d.look().width.value() > before && before > 10.0);
    d.undo();
    assert_eq!(d.look().width.value(), 6.0);

    // What the colours stand for: other values in the same places. All are 5 u high.
    d.call(
        "lines.set",
        json!({ "colour": { "by": "height", "range": { "min": 0, "max": 10 } } }),
    );
    d.settle();
    assert!(d.has_colour([250, 220, 40]) && !d.has_colour([230, 40, 40]));
    d.call("lines.set", json!({ "colour": { "by": "speed" } }));
    d.call(
        "lines.set",
        json!({ "colour": { "by": "speed", "range": { "min": 10, "max": 50 } } }),
    );
    d.settle();
    assert!(d.has_colour([230, 40, 40]), "and back");
    assert_eq!(d.cost().0, uploads, "nothing was uploaded for any of it");
    assert_no_gpu_errors(&d.v);
}

/// One ghost can differ, by the panel too, and go with the others again.
#[test]
fn a_ghost_can_have_a_look_of_its_own() {
    let Some(gpu) = gpu("a_ghost_can_have_a_look_of_its_own") else {
        return;
    };
    let mut d = Desk::new(Some(&gpu));
    d.call("ghosts.set", json!({ "ghosts": "all", "shown": true }));
    d.click("Lines");
    d.click("More");
    let held = d.v.screen.picture.lines.len();
    assert_eq!((held, d.v.ghost_lines().len()), (3, 3));
    // The first "Silver" of the window is the one in the panel.
    d.click("Silver");
    d.place("The line of silver");
    d.click("By speed");
    d.click("Show this line");
    let line = |d: &Desk, m: Medal| d.v.playback.state().line(m.into());
    let silver = line(&d, Medal::Silver);
    assert!(silver.gradient().is_some() && silver.shown == Some(false));
    assert_eq!(line(&d, Medal::Gold).colour, LineColour::Own);
    assert_eq!(d.look().colour, LineColour::Own);
    assert_eq!(d.v.ghost_lines().len(), 2, "silver's is not drawn");
    d.click("Same as all");
    assert_eq!(
        line(&d, Medal::Silver),
        d.v.playback.state().line(Medal::Bronze.into())
    );
    assert_eq!(d.v.ghost_lines().len(), 3);
    // One colour for it, though all others go by speed.
    d.click("All");
    d.click("By speed");
    d.click("Silver");
    assert!(line(&d, Medal::Silver).gradient().is_some(), "like all");
    d.click("One colour");
    assert_eq!(line(&d, Medal::Silver).colour, LineColour::Own);
    assert!(line(&d, Medal::Bronze).gradient().is_some());
    // Off and on again leaves nothing behind: the switch for all is for this one, too.
    d.click("Show this line");
    assert_eq!(d.v.ghost_lines().len(), 2);
    d.click("Show this line");
    assert_eq!(line(&d, Medal::Silver).shown, None);
    d.click("Off");
    assert_eq!(d.v.ghost_lines().len(), 0);
    assert!(!d.w.text.contains("still shown"));
    // A program can have the line of one ghost alone. The panel says so, and what to do about it.
    for (ghosts, text, button) in [
        (json!("silver"), "1 line is still shown.", "Hide it"),
        (
            json!(["silver", "gold"]),
            "2 lines are still shown.",
            "Hide them",
        ),
    ] {
        let set = json!({ "ghosts": ghosts, "shown": true });
        d.call("lines.set", set);
        d.settle();
        d.place(text);
        d.click(button);
        assert_eq!(d.v.ghost_lines().len(), 0);
        assert!(!d.w.text.contains("still shown"));
        assert_eq!(line(&d, Medal::Silver).shown, None, "and goes with all");
    }
    // The ghost of the panel can go.
    d.v.lines.whose = Some(GhostKey::Number(9));
    d.click("Lines");
    assert_eq!(d.v.line_target(), None);
}

/// While it plays and while somebody drives, with a part of the lines that moves: nothing is uploaded, nothing is written but the frame's own
/// few numbers, and the list of lines is the one from before.
#[test]
fn playing_and_driving_cost_the_lines_nothing() {
    let Some(gpu) = gpu("playing_and_driving_cost_the_lines_nothing") else {
        return;
    };
    let mut d = Desk::new(Some(&gpu));
    d.call("ghosts.set", json!({ "ghosts": "all", "shown": true }));
    let set =
        json!({ "shown": true, "part": "driven", "colour": { "by": "speed" }, "opacity": 0.7 });
    d.call("lines.set", set);
    d.settle();
    d.v.playback.seek(20.0);
    d.v.playback.play();
    d.frame(Vec::new());
    let (cost, lines, seen) = (d.cost(), d.v.ghost_lines(), picture(&d.v).rgba);
    for i in 0..60 {
        d.frame(Vec::new());
        assert_eq!(d.cost(), cost, "frame {i}");
        assert!(Rc::ptr_eq(&d.v.ghost_lines(), &lines), "frame {i}");
    }
    assert!(d.v.playback.playing() && picture(&d.v).rgba != seen);

    d.call("drive.start", json!({}));
    let has_begun = |d: &Desk| {
        let s = d.v.playback.state();
        s.drive.wheel().is_some_and(|w| w.has_begun())
    };
    let patience = Patience::new();
    let gas = |pressed| Event::Key {
        key: egui::Key::ArrowUp,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    d.frame(vec![gas(true)]);
    while !has_begun(&d) {
        d.frame(Vec::new());
        patience.check("the start");
    }
    d.frame(Vec::new());
    let (cost, lines) = (d.cost(), d.v.ghost_lines());
    assert_eq!(lines.len(), 3, "the others' lines stay");
    let revision = |d: &Desk| d.v.playback.state().revision;
    let before = revision(&d);
    for i in 0..120 {
        // What has nothing to do with lines, though the session has another state after it.
        if i % 10 == 0 {
            d.call("drive.pause", json!({}));
            d.call("drive.resume", json!({}));
        }
        d.frame(Vec::new());
        assert_eq!(d.cost(), cost, "frame {i} of the drive");
        assert!(Rc::ptr_eq(&d.v.ghost_lines(), &lines), "frame {i}");
    }
    let told = revision(&d) - before;
    assert!(d.v.is_driving() && told >= 12, "{told}");
    // Not even a ghost that somebody adds now is uploaded before the drive is over.
    let import =
        json!({ "from": { "bytes": made_up::to_base64(&made_up::file(Drive::Straight, 200)) } });
    d.call("ghosts.import", import);
    made_up::finish_jobs(&mut d.w.host.shell().session());
    for _ in 0..10 {
        d.frame(Vec::new());
    }
    assert_eq!(d.v.playback.shown().len(), 4);
    assert_eq!(d.v.screen.picture.lines.len(), 3);
    d.call("drive.stop", json!({}));
    d.settle();
    assert_eq!(d.v.screen.picture.lines.len(), 4);
    assert_no_gpu_errors(&d.v);
}

/// Only a trail fades, and one that lies on the road stays thick enough on a screen with more pixels, too.
#[test]
fn a_trail_is_dressed_as_one() {
    let d = Desk::new(None);
    let dressed = |set: Json, pixels: f32| {
        d.call("lines.set", set);
        look(&d.look(), [1, 2, 3], [0.0, 1.0], 7, pixels, Through::Faint)
    };
    let whole = dressed(json!({ "shown": true }), 2.0);
    assert_eq!((whole.fades, whole.least, whole.part), (false, 0.0, None));
    let trail = dressed(json!({ "part": "trail", "trail_s": 2 }), 2.0);
    assert!(trail.fades && trail.least == 2.0 * LEAST_TRAIL);
    let part = trail.part.expect("a part");
    assert!((part[0] + 2.0 * 59.83).abs() < 0.2 && part[1] == 0.0);
    assert!(matches!(trail.width, RibbonWidth::World { width, .. } if width == 0.7));
    // One on the screen is as thin as somebody wants it.
    let thin = dressed(json!({ "width_in": "screen", "width": 1.5 }), 2.0);
    assert_eq!((thin.least, thin.width), (3.0, RibbonWidth::Screen(3.0)));
    assert!(!dressed(json!({ "part": "driven" }), 1.0).fades);
}

/// The run that is edited and its original are whole lines beside the others' trails, the original fainter; and the first ghost of the list is
/// painted last.
#[test]
fn an_edited_run_is_drawn_as_a_line() {
    let d = Desk::new(None);
    d.call("ghosts.set", json!({ "ghosts": "all", "shown": true }));
    let line = json!({ "shown": false, "width": 5, "opacity": 0.5 });
    d.call("lines.set", line);
    d.call("lines.set", json!({ "part": "trail" }));
    let [bronze, silver, gold] = Medal::ALL.map(GhostKey::from);
    let s = d.v.playback.state();
    let of = |key| {
        let l = TracksView::drawn_as(&s, Some((gold, silver)), key);
        (l.shown, l.part, l.width.value(), l.opacity)
    };
    let whole = LinePart::Whole;
    assert_eq!(of(gold), (Some(true), whole, 5.0, 0.5));
    assert_eq!(of(silver), (Some(true), whole, 5.0, 0.5 * ORIGINAL));
    assert_eq!(of(bronze), (None, LinePart::Trail, 0.7, 0.65));
    drop(s);
    let mut d = d;
    d.call("lines.set", json!({ "shown": true }));
    d.settle();
    let ids: Vec<LineId> = d.v.ghost_lines().iter().map(|l| l.id).collect();
    assert_eq!(ids, [bronze, silver, gold].map(line_id));
}

/// Somebody drives, and the car has a trail: room for it once, then a point for each step and nothing else. The ghosts beside it have theirs. It is
/// gone with the drive, and nothing leads across a return to the start.
#[test]
fn the_car_that_is_driven_has_a_trail() {
    let Some(gpu) = gpu("the_car_that_is_driven_has_a_trail") else {
        return;
    };
    let mut d = Desk::new(Some(&gpu));
    d.call("ghosts.set", json!({ "ghosts": "gold", "shown": true }));
    // A colour that nothing else has.
    let set = json!({ "shown": true, "part": "trail", "width": 12, "width_in": "screen", "opacity": 1, "through": "full", "colour": "#ff00ff" });
    d.call("lines.set", set);
    d.call(
        "lines.set",
        json!({ "ghosts": "gold", "colour": "#00ffff" }),
    );
    d.settle();
    let gold = line_id(Medal::Gold.into());
    let ids = |d: &Desk| d.v.ghost_lines().iter().map(|l| l.id).collect::<Vec<_>>();
    assert_eq!(ids(&d), [gold]);
    // How much of the picture has nearly this colour.
    let painted = |d: &Desk, near: [u8; 3]| {
        let img = picture(&d.v);
        let px = img.rgba.as_chunks::<4>().0;
        let is = |p: &&[u8; 4]| (0..3).all(|k| p[k].abs_diff(near[k]) < 60);
        px.iter().filter(is).count()
    };
    let own = |d: &Desk| painted(d, [255, 0, 255]);
    d.call("drive.start", json!({}));
    let patience = Patience::new();
    while d.v.playback.state().drive.wheel().is_none() {
        d.frame(Vec::new());
        patience.check("the wheel");
    }
    // While the race waits for the person: room for the trail is asked for once.
    for _ in 0..5 {
        d.frame(Vec::new());
    }
    let uploads = d.cost().0;
    for _ in 0..5 {
        d.frame(Vec::new());
        assert!(d.v.screen.picture.lines.holds(DRIVEN));
    }
    assert_eq!(d.cost().0, uploads, "once");
    let step = |d: &Desk| {
        let s = d.v.playback.state();
        s.drive
            .wheel()
            .filter(|w| w.has_begun())
            .map(|w| w.step_now())
    };
    let gas = Event::Key {
        key: egui::Key::ArrowUp,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    d.frame(vec![gas]);
    while step(&d).is_none() {
        d.frame(Vec::new());
        patience.check("the start");
    }
    d.v.set_mode(crate::tracks::camera::Mode::Overview);
    d.frame(Vec::new());
    assert_eq!(ids(&d), [gold, DRIVEN], "one's own over the others");
    assert_eq!(own(&d), 0, "it has not come from anywhere yet");
    let (cost, lines) = (d.cost(), d.v.ghost_lines());
    let mut most = 0;
    while step(&d).is_some_and(|s| s < 200) {
        d.frame(Vec::new());
        assert_eq!(d.cost(), cost, "no upload and no look");
        assert!(Rc::ptr_eq(&d.v.ghost_lines(), &lines));
        // It is where the car is, in the frame that shows it.
        let way = d.v.playback.state().drive.wheel().map(|w| w.trail());
        assert_eq!(d.v.lines.trail.map(|t| t.way), way);
        most = most.max(own(&d));
    }
    assert!(most > 100, "{most}");
    // Its end is where the car is shown, also between two steps: nothing of it is ahead of the car, and it goes up to there.
    // From close above, where a step is many pixels.
    d.call("playback.set", json!({ "smooth": true }));
    d.v.set_mode(crate::tracks::camera::Mode::Above);
    let usual = std::mem::replace(&mut d.w.seconds, 1.0 / 144.0);
    let mut between = 0;
    for _ in 0..40 {
        d.frame(Vec::new());
        let camera = d.v.camera();
        let (car, before, to_go) = {
            let s = d.v.playback.state();
            let w = s.drive.wheel().expect("somebody drives");
            let last = w.trail().last;
            let up = w.passed(last - 1, LineBy::Speed).next().expect("one").up;
            let at = w.position();
            let car: [f32; 3] = std::array::from_fn(|k| at[k] + up[k] * LINE_HEIGHT);
            let old = w.passed(last - 30, LineBy::Speed).next().expect("one").at;
            (car, old, w.to_go())
        };
        between += usize::from(to_go > 0.4 && to_go < 0.9);
        let img = picture(&d.v);
        let all = egui::vec2(img.width as f32, img.height as f32);
        let all = egui::Rect::from_min_size(egui::Pos2::ZERO, all);
        let on_screen = |p| crate::tracks::over::project(all, &camera, p).expect("in front");
        let (head, tail) = (on_screen(car), on_screen(before));
        let way = (head - tail).normalized();
        let px = img.rgba.as_chunks::<4>().0.iter().enumerate();
        let own = px.filter(|(_, p)| p[0] > 200 && p[1] < 60 && p[2] > 200);
        let ahead = own.map(|(i, _)| {
            let i = i as u32;
            let at = egui::pos2((i % img.width) as f32, (i / img.width) as f32);
            (at + egui::vec2(0.5, 0.5) - head).dot(way)
        });
        let most = ahead.fold(f32::MIN, f32::max);
        let step = {
            let s = d.v.playback.state();
            let w = s.drive.wheel().expect("somebody drives");
            let last: Vec<_> = w.passed(w.trail().last - 2, LineBy::Speed).collect();
            (on_screen(last[1].at) - on_screen(last[0].at)).length()
        };
        assert!(step > 4.0, "{step} pixels are too few to tell");
        assert!(
            most.abs() < 1.5,
            "{most} pixels ahead of the car, {to_go} to go"
        );
    }
    assert!(between > 5, "{between}");
    d.call("playback.set", json!({ "smooth": false }));
    d.w.seconds = usual;
    d.v.set_mode(crate::tracks::camera::Mode::Overview);
    d.frame(Vec::new());
    // Other colours stand for other values: 50 km/h are above this range, and a height of 5 is below it.
    let stops = json!([{ "at": 0, "colour": "#0000ff" }, { "at": 1, "colour": "#ff0000" }]);
    for (by, expected, other) in [
        ("speed", [255, 0, 0], [0, 0, 255]),
        ("height", [0, 0, 255], [255, 0, 0]),
    ] {
        let range = json!({ "min": 20, "max": 25 });
        let colour = json!({ "by": by, "stops": stops, "range": range });
        d.call("lines.set", json!({ "colour": colour }));
        d.frame(Vec::new());
        let seen = [expected, other].map(|c| painted(&d, c));
        assert!(seen[0] > 20 && seen[1] < 5, "{by}: {seen:?}");
    }
    // Before the first checkpoint it is put to the start, far from there: the way in between is not painted.
    d.call("lines.set", json!({ "colour": "#ff00ff", "trail_s": 1 }));
    d.frame(Vec::new());
    d.call("drive.hold", json!({ "respawn": true }));
    let mut before = own(&d);
    let was_put = |d: &Desk| {
        let s = d.v.playback.state();
        let w = s.drive.wheel().expect("somebody drives");
        w.passed(w.trail().last - 3, LineBy::Speed)
            .any(|p| p.is_put)
    };
    while !was_put(&d) {
        before = own(&d);
        d.frame(Vec::new());
        patience.check("the return");
    }
    d.frame(Vec::new());
    let after = own(&d);
    // The piece from before has a round end now. The way back would be twice as long as all of it.
    assert!(
        before > 20 && after > 20 && after > 20 && after <= before + 120,
        "a streak: {after} after {before}"
    );
    // Off and on again in the middle of it.
    d.call("lines.set", json!({ "part": "whole" }));
    d.frame(Vec::new());
    assert!(!ids(&d).contains(&DRIVEN) && !d.v.screen.picture.lines.holds(DRIVEN));
    d.call("lines.set", json!({ "part": "trail" }));
    d.frame(Vec::new());
    assert!(ids(&d).contains(&DRIVEN));
    d.call("drive.stop", json!({}));
    d.settle();
    assert_eq!(ids(&d), [gold]);
    assert_eq!(d.v.screen.picture.lines.len(), 1);
    assert_no_gpu_errors(&d.v);
}

/// While somebody drives alone, the colours of the trail have a scale, too.
#[test]
fn a_trail_has_a_scale_without_ghosts() {
    let mut d = Desk::new(None);
    d.call("ghosts.set", json!({ "ghosts": "all", "shown": false }));
    d.call(
        "lines.set",
        json!({ "shown": true, "part": "trail", "colour": { "by": "speed" } }),
    );
    d.settle();
    assert!(d.v.lines_scale().is_none(), "nobody drives");
    d.call("drive.start", json!({}));
    let patience = Patience::new();
    while d.v.playback.state().drive.wheel().is_none() {
        d.frame(Vec::new());
        patience.check("the wheel");
    }
    d.frame(Vec::new());
    let scale = d.v.lines_scale().expect("one's own");
    assert_eq!((scale.whose, scale.legend.range), (None, [0.0, 300.0]));
    // Beside ghosts it is theirs, and holds for all.
    d.call("ghosts.set", json!({ "ghosts": "gold", "shown": true }));
    d.frame(Vec::new());
    let scale = d.v.lines_scale().expect("everybody's");
    assert_eq!((scale.whose, scale.legend.range), (None, [100.0, 110.0]));
    d.call("lines.set", json!({ "colour": null }));
    let by_height = json!({ "ghosts": "gold", "colour": { "by": "height" } });
    d.call("lines.set", by_height);
    d.frame(Vec::new());
    let scale = d.v.lines_scale().expect("gold's");
    assert_eq!(scale.whose, Some(Medal::Gold.into()));
}

/// The part up to the ghost ends where its car is, whatever its offset.
#[test]
fn the_driven_part_ends_at_the_car() {
    let Some(gpu) = gpu("the_driven_part_ends_at_the_car") else {
        return;
    };
    let mut d = Desk::new(Some(&gpu));
    let red = |d: &Desk| {
        let img = picture(&d.v);
        let px = img.rgba.as_chunks::<4>().0;
        px.iter().filter(|p| p[..3] == [255, 0, 0]).count()
    };
    let set = json!({ "shown": true, "part": "driven", "colour": "#ff0000", "width": 4, "through": "full" });
    d.call("lines.set", set);
    let mut last = 0;
    for step in [30.0, 100.0, 200.0, 300.0] {
        d.v.playback.seek(step);
        d.settle();
        let now = red(&d);
        assert!(now > last, "step {step}: {now} after {last}");
        last = now;
    }
    // Starting 200 steps later it has come as far at 300 as it had at 100.
    d.v.playback.seek(100.0);
    d.settle();
    let at_100 = red(&d);
    d.call(
        "ghosts.set",
        json!({ "ghosts": "gold", "offset_steps": 200 }),
    );
    d.v.playback.seek(300.0);
    d.settle();
    assert_eq!(red(&d), at_100);
    // And ahead of it: nothing at the end of the recording.
    d.call("lines.set", json!({ "part": "next" }));
    d.settle();
    assert!(red(&d) > 0);
    d.v.playback.seek(d.v.playback.end());
    d.settle();
    assert_eq!(red(&d), 0);
}

/// Whatever a program has chosen, showing it is no choice: no step is made, also not after Ctrl+Z, and the window comes to rest.
#[test]
fn showing_a_value_does_not_change_it() {
    let mut d = Desk::new(None);
    d.v.lines.is_open = true;
    d.call("ghosts.set", json!({ "ghosts": "all", "shown": true }));
    d.call("lines.set", json!({ "shown": true }));
    let range = |by: &str, min: f64, max: f64| json!({ "colour": { "by": by, "range": { "min": min, "max": max } } });
    let stops = json!([{ "at": 0.0, "colour": "#0a0b0c" }, { "at": 0.123, "colour": "#fe0301" }, { "at": 1.0, "colour": "#7f8081" }]);
    for set in [
        json!({ "width": 2.25 }),
        json!({ "width": 0.505 }),
        json!({ "width": 0.055, "width_in": "world" }),
        json!({ "opacity": 0.07 }),
        json!({ "part": "next", "next_s": 0.555 }),
        json!({ "part": "trail", "trail_s": 0.555, "width": 0.123, "width_in": "world" }),
        range("speed", 100.0, 700.0),
        range("speed", -50.0, 99.5),
        range("height", -1000.0, 0.25),
        json!({ "colour": { "by": "slide", "range": "ghost" } }),
        json!({ "colour": { "by": "acceleration", "stops": stops, "range": "shown" } }),
        json!({ "colour": { "by": "speed", "stops": stops, "range": { "min": 0.1, "max": 0.7 } } }),
        json!({ "colour": "#010203" }),
    ] {
        for whose in [None, Some(GhostKey::from(Medal::Silver))] {
            d.v.lines.whose = whose;
            let mut params = set.clone();
            if whose.is_some() {
                params["ghosts"] = json!("silver");
            }
            let doc = |d: &Desk| d.v.playback.state().doc.clone();
            let (steps, before) = (d.steps(), doc(&d));
            d.call("lines.set", params);
            let after = doc(&d);
            d.settle();
            assert!(d.steps() == steps + 1 && doc(&d) == after, "{set}");
            d.undo();
            assert!(d.steps() == steps && doc(&d) == before, "{set}");
        }
    }
    // Nor is looking at a number closely, and leaving it as it is.
    d.v.lines.whose = None;
    d.call(
        "lines.set",
        json!({ "width": 2.25, "colour": { "by": "speed" } }),
    );
    d.settle();
    let steps = d.steps();
    let number = d.place("2.25").center();
    d.press(number, true);
    d.press(number, false);
    d.frame(Vec::new());
    assert!(d.w.ctx.memory(|m| m.focused()).is_some(), "it can be typed");
    d.press(egui::pos2(400.0, 2.0), true);
    d.press(egui::pos2(400.0, 2.0), false);
    d.settle();
    assert_eq!((d.steps(), d.look().width.value()), (steps, 2.25));
}

/// Lines that a program switches on have the right thickness on a screen with more pixels in a point, before the panel was ever there.
#[test]
fn lines_are_as_thick_on_a_dense_screen() {
    let Some(gpu) = gpu("lines_are_as_thick_on_a_dense_screen") else {
        return;
    };
    let width = |dense: f32| {
        let mut w = Window::new(Some(&gpu), [900, 600]);
        w.ctx.set_pixels_per_point(dense);
        let mut v = view(&w);
        let set = json!({ "shown": true, "width": 5, "colour": "#ff0000", "through": "full" });
        let done = w
            .host
            .shell()
            .session()
            .call(Caller::Connection(1), "lines.set", set);
        done.expect("sets");
        let patience = Patience::new();
        let mut calm = 0;
        while calm < 3 {
            // Without the details, where the panel is.
            let next = w.frame(Vec::new(), |ui| {
                v.screen.load(crate::tracks::LOAD_BUDGET);
                v.ghost_frame(ui);
                v.viewport(ui);
            });
            calm = if next == Duration::MAX { calm + 1 } else { 0 };
            patience.check("rest");
        }
        assert_no_gpu_errors(&v);
        assert_eq!(v.lines.pixels.get(), dense);
        let img = picture(&v);
        let px = img.rgba.as_chunks::<4>().0;
        let red = px.iter().filter(|p| p[..3] == [255, 0, 0]).count();
        red as f32 / px.len() as f32
    };
    // The same share of the picture is red: twice the pixels each way, and lines twice as thick.
    let (one, two) = (width(1.0), width(2.0));
    assert!(one > 0.0 && (two / one - 1.0).abs() < 0.12, "{one} {two}");
}

/// The scale is that of the colours in the panel, whoever is followed; and where it does not hold for all lines, it says whose it is.
#[test]
fn the_scale_says_whose_it_is() {
    let mut d = Desk::new(None);
    d.call("ghosts.set", json!({ "ghosts": "all", "shown": true }));
    let fixed = |min: i32, max: i32| json!({ "by": "speed", "range": { "min": min, "max": max } });
    let has = |d: &mut Desk, whose: Option<&str>, low: &str, high: &str| {
        d.settle();
        d.place(low);
        d.place(high);
        let named: Vec<&str> =
            d.w.text
                .lines()
                .filter(|l| l.contains("The line of"))
                .collect();
        // The panel has a title, too, for a ghost alone; and the scale is there and over the picture.
        let titles = usize::from(d.v.lines.whose.is_some());
        assert_eq!(
            named.len(),
            titles + 2 * usize::from(whose.is_some()),
            "{named:?}"
        );
        let whose = whose.map(|w| format!("The line of {w}"));
        assert!(
            whose.is_none_or(|w| named.iter().all(|n| n.trim() == w)),
            "{named:?}"
        );
    };
    d.call(
        "lines.set",
        json!({ "shown": true, "colour": fixed(10, 50) }),
    );
    has(&mut d, None, "≤ 10", "≥ 50");
    // The followed one has others: the panel is still about all.
    d.call("ghosts.follow", json!({ "ghost": "silver" }));
    d.call(
        "lines.set",
        json!({ "ghosts": "silver", "colour": fixed(20, 60) }),
    );
    has(&mut d, Some("gold"), "≤ 10", "≥ 50");
    d.v.lines.whose = Some(Medal::Silver.into());
    has(&mut d, Some("silver"), "≤ 20", "≥ 60");
    // Not drawn: nobody sees those colours.
    d.call("lines.set", json!({ "ghosts": "silver", "shown": false }));
    d.settle();
    assert!(!d.w.text.contains("≤"), "{}", d.w.text);
    d.v.lines.whose = None;
    has(&mut d, None, "≤ 10", "≥ 50");
    // Over the picture it is, too, in its upper right corner.
    let picture =
        d.w.ctx
            .read_response(d.v.view_id.expect("shown"))
            .expect("shown")
            .rect;
    let over =
        d.w.places
            .iter()
            .filter(|(t, r)| t == "≥ 50" && picture.contains_rect(*r));
    let over: Vec<egui::Rect> = over.map(|(_, r)| *r).collect();
    assert_eq!(over.len(), 1, "{:?}", d.w.places);
    assert!(over[0].right() > picture.right() - 24.0 && over[0].top() < picture.top() + 48.0);
    // The ghost of the panel belongs to another track.
    d.v.lines.whose = Some(GhostKey::Number(9));
    d.settle();
    assert_eq!(d.v.line_target(), None);
    d.place("≤ 10");
    d.v.lines.whose = None;
    // Each one its own: another one's would be another. Here all have the same speeds, but not one that is somewhere else.
    d.call(
        "lines.set",
        json!({ "ghosts": "silver", "as_all_others": true }),
    );
    d.call(
        "lines.set",
        json!({ "colour": { "by": "speed", "range": "ghost" } }),
    );
    has(&mut d, None, "≤ 100", "≥ 110");
    // One colour for all, and one that has a scale.
    d.call("lines.set", json!({ "colour": null }));
    d.call(
        "lines.set",
        json!({ "ghosts": "bronze", "colour": fixed(30, 70) }),
    );
    d.settle();
    let scale = d.v.lines_scale().expect("bronze has one");
    assert_eq!(
        (scale.whose, scale.legend.range),
        (Some(Medal::Bronze.into()), [30.0, 70.0])
    );
    d.call("lines.set", json!({ "legend": false }));
    assert!(d.v.lines_scale().is_none());
}

/// One kind of colours and back: what was chosen is there again, and the hints say what is so.
#[test]
fn both_kinds_of_colours_are_remembered() {
    let mut d = Desk::new(None);
    d.click("Lines");
    d.click("More");
    d.click("By speed");
    d.click("Slide");
    d.click("Blue to yellow");
    let chosen = d.look().colour;
    let tip = |d: &mut Desk, over: &str, says: &str| {
        d.frame(vec![Event::PointerMoved(d.place(over).center())]);
        let patience = Patience::new();
        while !d.w.text.contains(says) {
            d.frame(Vec::new());
            patience.check(says);
        }
        d.frame(vec![Event::PointerMoved(egui::pos2(400.0, 2.0))]);
        d.settle();
    };
    tip(&mut d, "By slide", "where the car slid");
    tip(&mut d, "One colour", "Each ghost has a colour of its own");
    d.click("One colour");
    assert_eq!(d.look().colour, LineColour::Own);
    d.click("By slide");
    assert_eq!(d.look().colour, chosen);
    d.click("Height");
    tip(&mut d, "By height", "how high the car was");
    let chosen = d.look().colour;
    // One that somebody has chosen for all.
    d.call("lines.set", json!({ "colour": "#123456" }));
    d.settle();
    tip(&mut d, "One colour", "All lines have the colour you chose");
    d.click("By height");
    assert_eq!(d.look().colour, chosen);
    d.click("One colour");
    assert_eq!(d.look().colour, LineColour::One(Rgb([0x12, 0x34, 0x56])));
    // A ghost that never had any begins with those of all.
    d.click("Gold");
    d.click("By height");
    let gold = d.v.playback.state().line(Medal::Gold.into());
    assert_eq!(gold.colour, chosen);
    d.click("All");
    d.click("Each its own");
    assert_eq!(d.look().colour, LineColour::Own);
}

/// What did not fit is not tried again and again, also where one ghost has said that its line is to be shown.
#[test]
fn what_does_not_fit_is_tried_again_only_when_asked() {
    let Some(gpu) = gpu("what_does_not_fit_is_tried_again_only_when_asked") else {
        return;
    };
    let mut d = Desk::new(Some(&gpu));
    d.call("lines.set", json!({ "ghosts": "gold", "shown": true }));
    d.click("Lines");
    let id = line_id(Medal::Gold.into());
    let line = d.v.screen.picture.lines.get(id).expect("gold's line");
    line.work().fail("no memory".into());
    d.v.screen.render_needed = true;
    d.settle();
    let uploads = d.cost().0;
    d.settle();
    assert!(d.w.text.contains("cannot be shown: no memory"));
    assert_eq!((d.cost().0, d.v.screen.picture.lines.len()), (uploads, 0));
    d.click("Off");
    assert!(!d.w.text.contains("cannot be shown"));
    d.click("Lines");
    assert_eq!(d.v.screen.picture.lines.len(), 1);
}

/// With everything open, on a phone as well: all of it is in the window, and nothing reacts without sending a command.
#[test]
fn everything_fits_a_phone_and_sends_commands() {
    let mut w = Window::new(None, [390, 1600]);
    let mut v = view(&w);
    let call = |w: &Window, params: Json| {
        let done = w
            .host
            .shell()
            .session()
            .call(Caller::Person, "lines.set", params);
        done.expect("sets");
    };
    let stops: Vec<Json> = (0..8)
        .map(|i| json!({ "at": f64::from(i) / 7.0, "colour": "#808080" }))
        .collect();
    let colour =
        json!({ "by": "acceleration", "stops": stops, "range": { "min": -20, "max": 50 } });
    v.lines.is_open = true;
    for set in [
        json!({ "shown": true, "part": "next", "width_in": "world" }),
        json!({ "part": "trail" }),
        json!({ "part": "next", "colour": colour }),
    ] {
        let seconds = if set["part"] == "trail" {
            "Length"
        } else {
            "Seconds"
        };
        call(&w, set);
        for whose in [None, Some(GhostKey::from(Medal::Silver))] {
            v.lines.whose = whose;
            let mut place = egui::Rect::NOTHING;
            for _ in 0..4 {
                w.frame(Vec::new(), |ui| {
                    v.lines_option(ui);
                    place = ui.min_rect();
                });
            }
            assert!(place.right() <= 390.0, "{place:?}");
            let outside = w.painted.iter().filter(|r| r.right() > 390.0);
            assert_eq!(outside.count(), 0, "{}", w.text);
            let found = strangers(&w.ctx, place, &w.painted);
            assert!(found.is_empty(), "without a command: {found:#?}");
            for text in ["Trails", seconds, "Strength", "Behind things", "Less"] {
                assert!(w.text.contains(text), "{text}:\n{}", w.text);
            }
        }
    }
    for text in [
        "Lowest",
        "Highest",
        "Colour 7",
        "Show the scale",
        "Same as all",
    ] {
        assert!(w.text.contains(text), "{text}:\n{}", w.text);
    }
    assert_eq!(w.problems, Vec::<String>::new());
}

/// Prints how long a picture of 1920 x 1080 takes with 1, 10 and 100 drives of a minute on a real track, by speed, thin and as thick
/// translucent ribbons, until it is handed to the graphics card and until that has drawn it; the same without lines; and what a slider that
/// is dragged costs. In a quiet moment, with `--release -- --ignored --nocapture how_long_lines_take`.
#[test]
#[ignore = "needs TMDS_ROM, prints times, checks nothing"]
fn how_long_lines_take() {
    use crate::tracks::camera::Mode;
    use crate::viewers::SourceView;
    use tmds_core::ghosts::{Ghost, MedalGhost};
    use tmds_core::tracks::TrackSource;

    let Some(shared) = gpu("how_long_lines_take") else {
        return;
    };
    let name = "sta/easy/0";
    let source = TrackSource::parse(name).expect("a race");
    let medal = Medal::Gold;
    let path = MedalGhost { source, medal }.path().expect("a file");
    let rom = crate::tracks::rom_tests::rom_source();
    let bytes = rom.with_views(|_, vfs| vfs.read_path(&path).expect("reads").to_vec());
    let bytes = bytes.expect("the ROM");
    let ghost = Ghost::decode(&bytes).expect("a ghost");
    let d = Driver::new(ghost.clone(), None);
    let start = std::time::Instant::now();
    let made = line(&d, [0; 3]);
    println!(
        "{} steps are {} stretches, made in {:?}",
        ghost.records().len(),
        made.lines.len(),
        start.elapsed()
    );
    for n in [1, 10, 100] {
        let mut w = Window::new(Some(&shared), [1920, 1080]);
        let mut v = crate::tracks::ghost_tests::rom_view(&w);
        v.select(name).expect("selects");
        let file = tmds_session::GhostFile::new(source, &bytes, &ghost);
        w.host.shell().session().put_ghosts(vec![file; n]);
        v.playback.show([false; 3]);
        let call = |w: &Window, name: &str, params| {
            let done = w.host.shell().session().call(Caller::Start, name, params);
            done.expect("works");
        };
        for i in 1..=n {
            let set = json!({ "ghosts": format!("g{i}"), "offset_steps": i * 8 });
            call(&w, "ghosts.set", set);
        }
        call(
            &w,
            "lines.set",
            json!({ "shown": true, "colour": { "by": "speed" } }),
        );
        let frame = |w: &mut Window, v: &mut TracksView| {
            w.frame(Vec::new(), |ui| {
                v.screen.load(crate::tracks::LOAD_BUDGET);
                v.step_ghosts(ui.ctx());
                v.viewport(ui);
            });
        };
        let patience = Patience::new();
        while v.screen.picture.lines.len() < n {
            frame(&mut w, &mut v);
            patience.check("the lines");
        }
        let looks = [
            ("no lines", json!({ "shown": false })),
            ("usual", json!({ "shown": true })),
            ("driven part", json!({ "part": "driven" })),
            (
                "14 points, half strong",
                json!({ "part": null, "width": 14, "opacity": 0.5 }),
            ),
            (
                "ribbons of 2 m",
                json!({ "opacity": null, "width": 2, "width_in": "world" }),
            ),
            (
                "trails",
                json!({ "part": "trail", "width": null, "width_in": null }),
            ),
            (
                "dragging the slider",
                json!({ "part": null, "width": null }),
            ),
        ];
        for mode in [Mode::Follow, Mode::Overview] {
            v.set_mode(mode);
            v.playback.play();
            // In turns, so that whatever else the computer does meanwhile meets all of them.
            let mut times: [[Vec<Duration>; 2]; 7] = Default::default();
            for _ in 0..8 {
                for ((what, look), [handed, drawn]) in looks.iter().zip(&mut times) {
                    call(&w, "lines.set", look.clone());
                    v.playback.seek(900.0);
                    for _ in 0..8 {
                        frame(&mut w, &mut v);
                    }
                    for i in 0..40 {
                        if what.starts_with("dragging") {
                            let width = 1.0 + f64::from(i) * 0.25;
                            call(&w, "lines.set", json!({ "width": width }));
                        }
                        let start = std::time::Instant::now();
                        frame(&mut w, &mut v);
                        handed.push(start.elapsed());
                        let all = wgpu::PollType::Wait {
                            submission_index: None,
                            timeout: None,
                        };
                        shared.device.poll(all).expect("the device");
                        drawn.push(start.elapsed());
                    }
                }
            }
            assert_no_gpu_errors(&v);
            for ((what, _), [mut handed, mut drawn]) in looks.iter().zip(times) {
                handed.sort();
                drawn.sort();
                let last = handed.len() - 1;
                let (half, most) = (last / 2, last * 95 / 100);
                println!(
                    "{n:3} lines, {mode:?}, {what}: handed over median {:?}, 95 % under {:?}; drawn median {:?}, 95 % under {:?}",
                    handed[half], handed[most], drawn[half], drawn[most]
                );
            }
        }
    }
}

/// Prints how long a picture of 1920 x 1080 takes while somebody drives a real track beside three ghosts, with their own trail and without it, in turns
/// within one drive. The ghosts' lines are the same in both: only what the driver's trail costs differs. As above.
#[test]
#[ignore = "needs TMDS_ROM, prints times, checks nothing"]
fn how_long_a_trail_takes_while_driving() {
    use crate::viewers::SourceView;

    let Some(shared) = gpu("how_long_a_trail_takes_while_driving") else {
        return;
    };
    let mut w = Window::new(Some(&shared), [1920, 1080]);
    let mut v = crate::tracks::ghost_tests::rom_view(&w);
    v.select("sta/easy/0").expect("selects");
    let call = |w: &Window, name: &str, params| {
        let done = w.host.shell().session().call(Caller::Person, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
    };
    let frame = |w: &mut Window, v: &mut TracksView, events| {
        w.frame(events, |ui| v.ui(ui));
    };
    let patience = Patience::new();
    let look = json!({ "shown": true, "part": "trail", "colour": { "by": "speed" } });
    call(&w, "ghosts.set", json!({ "ghosts": "all", "shown": true }));
    call(&w, "lines.set", look);
    while v.screen.picture.lines.len() < 3 {
        frame(&mut w, &mut v, Vec::new());
        patience.check("the lines");
    }
    for ghost in ["gold", "silver", "bronze"] {
        call(&w, "lines.set", json!({ "ghosts": ghost, "part": "trail" }));
    }
    call(&w, "drive.start", json!({}));
    let gas = Event::Key {
        key: egui::Key::ArrowUp,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut w, &mut v, vec![gas]);
    let begun = |v: &TracksView| {
        let s = v.playback.state();
        s.drive.wheel().is_some_and(|w| w.has_begun())
    };
    while !begun(&v) {
        frame(&mut w, &mut v, Vec::new());
        patience.check("the start");
    }
    for _ in 0..300 {
        frame(&mut w, &mut v, Vec::new());
    }
    for seconds in [2.5, 60.0] {
        // Handed over and drawn, without and with.
        let mut times: [[Vec<Duration>; 2]; 2] = Default::default();
        for round in 0..40 {
            let on = round % 2;
            let part = ["whole", "trail"][on];
            call(&w, "lines.set", json!({ "part": part, "trail_s": seconds }));
            for i in 0..110 {
                let start = std::time::Instant::now();
                frame(&mut w, &mut v, Vec::new());
                let handed = start.elapsed();
                let all = wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: None,
                };
                shared.device.poll(all).expect("the device");
                let drawn = start.elapsed();
                assert_eq!(v.screen.picture.lines.holds(DRIVEN), on == 1);
                // The room for it is asked for before the race.
                if i >= 10 {
                    times[on][0].push(handed);
                    times[on][1].push(drawn);
                }
            }
        }
        assert!(v.is_driving());
        assert_no_gpu_errors(&v);
        for (on, of) in times.iter_mut().enumerate() {
            for (what, all) in ["handed over", "drawn"].into_iter().zip(of) {
                all.sort();
                let at = |share: f32| all[((all.len() - 1) as f32 * share) as usize];
                let trail = ["without", "with"][on];
                println!(
                    "{trail} a trail of {seconds} s, {what}: median {:?}, 95 % under {:?}, 99 % under {:?}, most {:?}",
                    at(0.5),
                    at(0.95),
                    at(0.99),
                    at(1.0)
                );
            }
        }
    }
}

/// The panel is behind the fence, and there is no file beside it that is not.
#[test]
fn the_fence_stands_round_the_lines() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tracks/ghost_lines");
    let panel = std::fs::read_to_string(dir.join("panel.rs")).expect("reads");
    let line = "#![forbid(clippy::disallowed_methods)]";
    assert!(panel.lines().any(|l| l == line));
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .expect("reads")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(files, ["panel.rs", "renders.rs", "tests.rs"]);
}
