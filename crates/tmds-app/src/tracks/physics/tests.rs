//! The lab in a window, on a made-up course, without a ROM.

use eframe::egui::{Event, Key, Modifiers};
use serde_json::{Value as Json, json};
use tmds_render::Camera;
use tmds_session::record::Phase;
use tmds_session::{Caller, Force, Overlays, Who, forces};

use super::draw::{self, What};
use crate::test_gpu::gpu;
use crate::test_ui::{Patience, Window};
use crate::tracks::TracksView;
use crate::tracks::camera::Mode;
use crate::tracks::ghost_tests::view;
use crate::tracks::view_tests::{assert_no_gpu_errors, picture};
use crate::widgets::check::strangers;

const ME: Caller = Caller::Person;

struct Desk {
    w: Window,
    v: TracksView,
}

/// The race's part of the view, as `ui` has it, without the ROM that all of it needs.
fn ui(v: &mut TracksView, ui: &mut eframe::egui::Ui) {
    v.begin_lab(ui);
    if v.drive_ui(ui) {
        return;
    }
    v.width = ui.available_width();
    v.screen.load(crate::tracks::LOAD_BUDGET);
    v.ghost_frame(ui);
    if v.has_lab() {
        v.lab_side(ui);
    }
    eframe::egui::Panel::top("controls").show(ui, |ui| v.controls(ui));
    v.viewport(ui);
}

impl Desk {
    fn new(shared: Option<&crate::test_gpu::Gpu>, size: [u32; 2]) -> Self {
        let w = Window::new(shared, size);
        let v = view(&w);
        let mut d = Self { w, v };
        d.frames(20);
        d
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let v = &mut self.v;
            self.w.frame(Vec::new(), |u| ui(v, u));
        }
    }

    fn click(&mut self, text: &str) {
        let mut all = self.w.places.iter();
        let at = all.find(|(t, _)| t.trim() == text).map(|(_, r)| r.center());
        let at = at.unwrap_or_else(|| panic!("no {text} to click on:\n{}", self.w.text));
        let v = &mut self.v;
        self.w.click_at(at, |u| ui(v, u));
        self.frames(2);
        assert_eq!(self.w.problems, Vec::<String>::new());
    }

    fn call(&mut self, name: &str, params: Json) {
        let done = self.w.host.shell().session().call(ME, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
        self.frames(3);
    }

    fn says(&self, text: &str) {
        assert!(self.w.text.contains(text), "no {text:?}:\n{}", self.w.text);
    }

    fn says_not(&self, text: &str) {
        assert!(!self.w.text.contains(text), "{text:?}:\n{}", self.w.text);
    }

    /// At the wheel for so many steps, and paused.
    fn drives(&mut self, steps: i32) {
        self.call("drive.start", json!({}));
        let patience = Patience::new();
        while self.v.playback.state().drive.wheel().is_none() {
            self.frames(1);
            patience.check("the wheel");
        }
        self.call("drive.hold", json!({ "accelerate": true }));
        self.call("playback.step", json!({ "steps": steps }));
        // The keys are shown with the first drive.
        if self.w.text.contains("How to drive") {
            self.click("Close");
        }
    }

    fn step(&self) -> i64 {
        let s = self.v.playback.state();
        s.drive.wheel().expect("somebody drives").step_now()
    }
}

/// The way of a beginner: the button, sentences, and only then numbers and formulas.
#[test]
fn from_the_button_to_a_formula() {
    let mut d = Desk::new(None, [1360, 900]);
    d.says_not("This step");
    d.drives(0);
    d.click("Physics");
    d.says("Nothing has happened yet.");
    d.call("playback.step", json!({ "steps": 420 }));
    for text in [
        "This step",
        "Your drive",
        "exact",
        "The engine pulls in gear",
        "The whole step",
        "5. Grip, brakes, gravity",
    ] {
        d.says(text);
    }
    // No formula, no code words, nobody's newtons.
    d.says_not("×");
    d.says_not("newton");
    let step = d.step();
    d.click("Step >");
    assert_eq!(d.step(), step + 1);
    d.click("< Step");
    assert_eq!(d.step(), step);
    // By parts: on into the next step, and back.
    d.click("Part >");
    d.says("Part 1 of 10");
    assert_eq!(d.step(), step + 1);
    d.click("< Part");
    d.says("Part 10 of 10");
    assert_eq!(d.step(), step);
    // A part opens to its rules, in words first.
    d.click("4. The engine pushes");
    d.says("Part 4 of 10");
    d.says("The engine pushes the car forward, along the road and not into it.");
    d.says_not("×");
    d.click("Formulas");
    d.says("× [pull of the engine]");
    d.click("Where from?");
    d.says("As it was before this step.");
    d.click("The whole step");
    d.says("The whole step");
    assert_eq!(d.v.playback.state().lab_phase(), None);
    assert_eq!(d.step(), step);
    // While it runs there is nothing to read, and the key stays.
    d.call("drive.resume", json!({}));
    d.says("The race is running.");
    d.says("In m/s²: 1 m of arrow is 20");
    d.says_not("5. Grip, brakes, gravity");
    d.call("drive.pause", json!({}));
    d.click("Physics");
    d.says_not("This step");
}

/// Of a medal nothing is claimed that nobody knows, and the way to know more is beside it.
#[test]
fn a_medal_leads_to_a_drive_of_ones_own() {
    let mut d = Desk::new(None, [1360, 900]);
    d.click("Physics");
    d.says("Gold ghost");
    d.says("partly known");
    d.says("The engine, the grip and all forces are unknown.");
    d.says("Forces: unknown for this ghost");
    d.says_not("Part >");
    d.says_not("Engine");
    // It goes behind the car: from above nothing of it could be seen.
    assert_eq!(d.v.mode, Mode::Follow);
    d.click("Drive your own");
    assert!(d.v.is_driving());
}

#[test]
fn switches_change_what_is_drawn() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(420);
    d.click("Physics");
    let now = |d: &Desk| d.v.playback.state().stage.lab.overlays;
    assert_eq!(now(&d), Overlays::default());
    let after = d.w.text.split("Gravity\n").nth(1).expect("in the key");
    // It leans there: the car is on a half loop.
    assert_eq!(after.lines().next(), Some("31.5"));
    d.click("Forces");
    assert!(!now(&d).forces);
    d.says_not("Gravity");
    for (text, is_on) in [
        ("Speed", (|o| !o.speed) as fn(&Overlays) -> bool),
        ("Contacts", |o| !o.contacts),
        ("Grip", |o| !o.grip),
        ("Collision shapes", |o| o.collision),
        ("Surfaces", |o| o.surface),
        ("Checkpoints", |o| o.checkpoints),
    ] {
        d.click(text);
        assert!(is_on(&now(&d)), "{text}: {:?}", now(&d));
    }
}

/// On a phone there is no room for it (decision 4 of the requirements), even if it was open before.
#[test]
fn a_phone_has_no_lab() {
    let mut d = Desk::new(None, [1360, 900]);
    d.click("Physics");
    d.says("This step");
    d.w.size = [390, 780];
    d.frames(3);
    d.says_not("This step");
    d.says_not("Physics");
    d.w.size = [1360, 900];
    d.frames(3);
    d.says("This step");
}

/// Every widget of the panel sends a command or is known to be the window's own.
#[test]
fn no_widget_acts_by_itself() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(420);
    d.click("Physics");
    d.click("4. The engine pushes");
    d.click("Formulas");
    let heading = d.w.find("This step").expect("the panel");
    let panel =
        eframe::egui::Rect::from_min_max(heading.left_top(), eframe::egui::pos2(1330.0, 900.0));
    let found = strangers(&d.w.ctx, panel, &d.w.painted);
    assert!(found.is_empty(), "without a command: {found:#?}");
}

/// Whoever has paused can look at the car from the side; driving on, the camera is the game's.
#[test]
fn a_paused_drive_can_be_looked_at_from_all_sides() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(420);
    let eye = |d: &mut Desk| d.v.camera().eye;
    let games = eye(&mut d);
    d.call("camera.set", json!({ "of": "behind", "yaw_deg": 90.0 }));
    assert_eq!(eye(&mut d), games, "without the lab it is the game's");
    d.click("Physics");
    assert_ne!(eye(&mut d), games);
    d.call("camera.set", json!({ "of": "behind", "yaw_deg": null }));
    // With the mouse, not with the keys that drive.
    let view = d.v.view_id.expect("shown");
    let middle = d.w.ctx.read_response(view).expect("shown").rect.center();
    let press = |pressed| Event::PointerButton {
        pos: middle,
        button: eframe::egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for events in [
        vec![Event::PointerMoved(middle)],
        vec![press(true)],
        vec![Event::PointerMoved(middle + eframe::egui::vec2(80.0, 0.0))],
        vec![press(false)],
    ] {
        let v = &mut d.v;
        d.w.frame(events, |u| ui(v, u));
    }
    d.frames(1);
    let yaw = d.v.playback.state().stage.behind.yaw;
    assert!(yaw.abs() > 0.1, "{yaw}");
    let v = &mut d.v;
    let arrow = Event::Key {
        key: Key::ArrowLeft,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    d.w.frame(vec![arrow], |u| ui(v, u));
    d.frames(2);
    assert_eq!(d.v.playback.state().stage.behind.yaw, yaw);
    assert!(!d.v.can_turn_beside_the_drive(), "it drives on");
}

/// Every arrow is as long as its number says, in one scale, whatever the camera.
#[test]
fn arrows_are_as_long_as_they_say() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(420);
    let s = d.v.playback.state();
    let seen = s.look_into_step(Who::Driver, Some(200)).expect("a step");
    let show = Overlays::default();
    let all = forces(seen.record().expect("exact"), None);
    let middle = {
        let f = seen.frame(None);
        let (at, up) = (draw::fx(f.position), draw::fx(f.up));
        [0, 1, 2].map(|k| at[k] + 0.6 * up[k])
    };
    for eye in [[10.0, 8.0, 3.0], [-40.0, 20.0, 60.0]] {
        let camera = Camera {
            eye: [0, 1, 2].map(|k| middle[k] + eye[k]),
            target: middle,
            ..Camera::default()
        };
        let drawn = draw::step(&seen, &show, None, &camera, [0.0; 3]);
        let mut named = 0;
        for t in &drawn.tips {
            let What::Force(f, a) = t.what else { continue };
            if f == Force::Springs {
                continue;
            }
            let long = (0..3)
                .map(|k| (t.at[k] - middle[k]).powi(2))
                .sum::<f32>()
                .sqrt();
            let want = (a as f32 / draw::ACCELERATION_PER_METRE).min(6.0);
            assert!((long - want).abs() < 0.01, "{f:?}: {long} m for {a}");
            let own = all
                .iter()
                .find(|p| p.force == f)
                .expect("it is one of them");
            let way = own
                .acceleration
                .map(|a| a as f32 / draw::ACCELERATION_PER_METRE);
            let off = |k: usize| (t.at[k] - middle[k] - way[k]).abs();
            assert!((0..3).all(|k| off(k) < 0.01), "{f:?}");
            named += 1;
        }
        assert!(named >= 2, "{:?}", drawn.tips);
        assert!(drawn.over.filled.len() > 40 && !drawn.behind.filled.is_empty());
    }
    // By parts: what has not happened yet is not drawn.
    let camera = Camera::default();
    let until = |p| {
        let d = draw::step(&seen, &show, Some(p), &camera, [0.0; 3]);
        d.tips
            .iter()
            .filter(|t| matches!(t.what, What::Force(..)))
            .count()
    };
    assert_eq!(until(Phase::Surface), 0);
    assert_eq!(until(Phase::Push), 1);
    // Nothing is wanted, nothing is drawn.
    let none = Overlays {
        forces: false,
        speed: false,
        contacts: false,
        grip: false,
        ..show
    };
    let d = draw::step(&seen, &none, None, &camera, [0.0; 3]);
    assert!(d.over == Default::default() && d.behind == Default::default() && d.tips.is_empty());
}

/// The arrows are in the picture itself, and gone with the lab.
#[test]
fn the_picture_has_the_arrows() {
    let Some(shared) = gpu("the_picture_has_the_arrows") else {
        return;
    };
    let mut d = Desk::new(Some(&shared), [1360, 900]);
    d.drives(420);
    let [r, g, b] = draw::force_color(Force::Gravity);
    let blue = |d: &Desk| {
        let img = picture(&d.v);
        let is_it =
            |p: &&[u8; 4]| p[0].abs_diff(r) < 9 && p[1].abs_diff(g) < 9 && p[2].abs_diff(b) < 9;
        img.rgba.as_chunks::<4>().0.iter().filter(is_it).count()
    };
    let before = blue(&d);
    d.click("Physics");
    d.frames(5);
    assert!(blue(&d) > before + 300, "{} {before}", blue(&d));
    assert_no_gpu_errors(&d.v);
    assert_eq!(d.v.screen.picture.lab.error, None);
    d.click("Physics");
    d.frames(5);
    assert!(d.v.screen.picture.lab.is_empty());
    assert_eq!(blue(&d), before);
}
