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
        self.call("drive.step", json!({ "steps": steps }));
        // The keys are shown with the first drive.
        if self.w.text.contains("How to drive") {
            self.click("Close");
        }
    }

    fn step(&self) -> i64 {
        let s = self.v.playback.state();
        s.drive.wheel().expect("somebody drives").step_now()
    }

    /// What the picture shows.
    fn shown(&self) -> i64 {
        let s = self.v.playback.state();
        s.drive.wheel().expect("somebody drives").step_shown()
    }
}

/// The way of a beginner: the button and sentences; what the game works out only for whoever asks, and formulas last.
#[test]
fn from_the_button_to_a_formula() {
    // Tall enough for all rules of a part.
    let mut d = Desk::new(None, [1360, 1500]);
    d.says_not("This step");
    d.drives(0);
    d.click("Physics");
    d.says("Nothing has happened yet.");
    d.call("drive.step", json!({ "steps": 420 }));
    for text in [
        "This step",
        "Your drive",
        "exact",
        "The engine pulls in gear",
        "Shown in the picture",
        "Slowing (brakes, turned wheels)",
    ] {
        d.says(text);
    }
    // At first only that: no parts, no formula, no code words, nobody's newtons.
    for text in ["×", "newton", "Part >", "Grip, brakes, gravity", "Formulas"] {
        d.says_not(text);
    }
    d.click("> What the game works out");
    d.says("5. Grip, brakes, gravity");
    d.says_not("×");
    // By parts: into the step before, and on again.
    let step = d.shown();
    d.click("< Part");
    d.says("Part 9 of 10: Springs");
    d.says("belong to the end of the step");
    d.click("Part >");
    d.says("Part 10 of 10: The result");
    assert_eq!(d.shown(), step);
    // A part opens to its rules, in words first.
    d.click("4. The engine pushes");
    d.says("Part 4 of 10: The engine pushes");
    d.says("The engine pushes the car forward, along the road and not into it.");
    d.says_not("×");
    d.click("Formulas");
    d.says("× [pull of the engine]");
    d.click("Where from?");
    d.says("As it was before this step.");
    d.click("The whole step");
    d.says_not("Part 4 of 10");
    assert_eq!(d.v.playback.state().lab_phase(), None);
    // Closed again, the picture has the whole step, too.
    d.click("5. Grip, brakes, gravity");
    d.click("v What the game works out");
    assert_eq!(d.v.playback.state().lab_phase(), None);
    d.says_not("Part >");
    assert_eq!(d.shown(), step);
    // While it runs there is nothing to read, and the key stays.
    d.call("drive.resume", json!({}));
    d.says("The race is running.");
    d.says("In m/s²: 1 m of arrow is 20");
    d.says_not("What the game works out");
    d.call("drive.pause", json!({}));
    d.click("Physics");
    d.says_not("This step");
}

/// Looking into one's own drive never takes anything of it away: only one button does, and it says so.
#[test]
fn the_lab_looks_back_and_the_drive_waits() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(420);
    d.click("Physics");
    let end = d.step();
    let driven = |d: &Desk| {
        let s = d.v.playback.state();
        s.drive.wheel().expect("drives").drive().progress().driven
    };
    let all = driven(&d);
    d.says_not("Looking back");
    // Nothing new is driven either.
    d.click("Step >");
    assert_eq!((d.shown(), driven(&d)), (end, all));
    d.click("< Step");
    d.click("< Step");
    assert_eq!((d.shown(), d.step(), driven(&d)), (end - 2, end, all));
    // The panel says it, and the picture does not say it once more.
    d.says_not("Looking back. Your drive waits at its end.");
    d.says(&format!(
        "Your drive is whole and waits at its end, step {end}."
    ));
    d.click("Step >");
    assert_eq!(d.shown(), end - 1);
    d.click("< Step");
    d.click("To the end");
    assert_eq!(d.shown(), end);
    d.says_not("Looking back");
    // "Back 2 s" looks further back then, as its key does, and cuts nothing.
    d.click("< Step");
    d.says("Drive on from here (1 step goes)");
    d.click("Back 2 s");
    assert_eq!((d.shown(), d.step(), driven(&d)), (end - 121, end, all));
    let c = crate::keys::back(crate::keys::looks_back(&d.v.playback.state()));
    for c in c {
        d.v.playback.run(c);
    }
    assert_eq!((d.shown(), driven(&d)), (end - 241, all));
    d.click("To the end");
    // It goes on from its end.
    d.click("< Step");
    d.click("Resume");
    d.call("drive.pause", json!({}));
    assert!(d.step() >= end && d.shown() == d.step());
    // Only this cuts.
    let end = d.step();
    d.click("< Step");
    d.click("< Step");
    d.click("Drive on from here (2 steps go)");
    assert_eq!((d.step(), d.shown()), (end - 2, end - 2));
    d.says_not("Looking back");
    assert!(d.v.playback.state().stands());
}

/// After the finish the lab can be opened and looked into, and the result is there again at the end.
#[test]
fn a_finished_drive_can_be_looked_into() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(420);
    for _ in 0..200 {
        d.call("drive.step", json!({ "steps": 50 }));
        let s = d.v.playback.state();
        if s.drive.wheel().expect("drives").status() == tmds_session::Status::Over {
            break;
        }
    }
    let time = |d: &Desk| {
        d.v.playback
            .state()
            .drive
            .wheel()
            .expect("drives")
            .finish_raw()
    };
    let finish = time(&d);
    assert!(finish.is_some());
    d.says("Keep it");
    d.click("Physics");
    d.click("< Step");
    d.says_not("Keep it");
    d.says("Your drive is whole");
    for _ in 0..3 {
        d.click("< Step");
    }
    assert_eq!(time(&d), finish);
    d.click("To the end");
    d.says("Keep it");
    // Cut before the finish, it is held.
    d.call("physics.step", json!({ "steps": -900 }));
    d.click("Drive on from here (900 steps go)");
    assert_eq!(time(&d), None);
    d.says("Keep the last drive (");
}

/// The last and the fastest finished drive are both offered, in the bar of whoever drives and above the other one.
#[test]
fn the_fastest_drive_is_offered_beside_the_last() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(0);
    for wait in [181, 300] {
        d.call("drive.restart", json!({}));
        d.call("drive.hold", json!({ "accelerate": false }));
        d.call("drive.step", json!({ "steps": wait }));
        d.call("drive.hold", json!({ "accelerate": true }));
        d.call("drive.step", json!({ "steps": 3000 }));
        let s = d.v.playback.state();
        assert!(s.drive.wheel().expect("drives").finish_raw().is_some());
    }
    d.call("drive.restart", json!({}));
    d.says("Keep the last drive (");
    d.says("Keep the fastest drive (");
    d.call("drive.stop", json!({}));
    d.says("Your last drive, ");
    d.says(", and your fastest, ");
    d.click("Keep the fastest drive");
    d.says_not("Keep the fastest drive");
    d.says("Keep the last drive");
    assert!(d.v.playback.state().doc.has(1));
}

/// The number at an arrow is that arrow's own, before and after a hit.
#[test]
fn the_speed_that_is_written_is_the_arrows() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(260);
    d.call("drive.hold", json!({ "left": true }));
    d.call("drive.step", json!({ "steps": 640 }));
    let s = d.v.playback.state();
    let end = s.drive.wheel().expect("drives").step_now();
    let show = Overlays::default();
    let camera = Camera::default();
    let (mut hits, mut rests) = (0, 0);
    // From the start line on, where it stands and the game still has a little velocity in it.
    for step in -170..=end {
        let seen = s.look_into_step(Who::Driver, Some(step)).expect("a step");
        let r = seen.record().expect("exact");
        for phase in [None, Some(Phase::Air), Some(Phase::Contacts)] {
            let v = r.car_after(phase.unwrap_or(Phase::Result)).velocity;
            let want = if r.still { 0.0 } else { draw::kmh(v) };
            rests += usize::from(r.still && v != [0; 3]);
            let drawn = draw::step(&seen, &show, phase, &camera, [0.0; 3]);
            let said = drawn.tips.iter().find_map(|t| match t.what {
                What::Speed(kmh) => Some(kmh),
                What::Force(..) => None,
            });
            assert_eq!(said, Some(want).filter(|w| *w > 1.8), "{step}");
        }
        let shown = f64::from(tmds_sim::math::kmh(r.shown_speed));
        let own = draw::kmh(r.after.car.velocity);
        hits += usize::from(!r.corners.is_empty() && (shown - own).abs() > 5.0);
    }
    assert!(hits > 0, "a hit in which the display says something else");
    assert!(rests > 0, "a car that stands with some velocity left");
}

/// Where names would cover each other only the largest is there; the springs are at the wheels.
#[test]
fn only_the_largest_of_a_crowd_is_named() {
    let at = |x: f32, y: f32| Some(eframe::egui::pos2(x, y));
    let all = [
        (What::Force(Force::Engine, 9.9), at(514.0, 561.0)),
        (What::Force(Force::Grip, 3.3), at(525.0, 540.0)),
        (What::Force(Force::Slowing, 3.3), at(507.0, 581.0)),
        (What::Force(Force::Gravity, 45.0), at(510.0, 760.0)),
        (What::Force(Force::Springs, 87.0), at(500.0, 560.0)),
        (What::Speed(165.0), at(515.0, 550.0)),
        (What::Force(Force::Drag, 99.0), None),
    ];
    let out: Vec<usize> = (0..all.len())
        .filter(|i| super::is_crowded_out(*i, &all))
        .collect();
    assert_eq!(out, [1, 2]);
}

/// Where the arrow says something else than the display, that is explained, once.
#[test]
fn two_speeds_are_explained() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(420);
    d.click("Physics");
    let line = "The display shows how far the car came in this step.";
    let mut seen = [0; 2];
    for _ in 0..60 {
        let differs = {
            let s = d.v.playback.state();
            super::differs_from_the_display(&s.look_into().expect("a step"), None)
        };
        assert_eq!(d.w.text.contains(line), differs, "{}", d.w.text);
        seen[usize::from(differs)] += 1;
        // Back to the start line, where both are 0.
        d.call("physics.step", json!({ "steps": -5 }));
    }
    assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
}

/// In a part of a step the wheels stand as the picture has them, and do not jump.
#[test]
fn wheels_do_not_jump_in_a_part_of_a_step() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(420);
    d.click("Physics");
    let whole = d.v.drivers_car().expect("a car").parts;
    d.call("physics.step_stages", json!({ "stages": 0 }));
    assert_eq!(d.v.playback.state().lab_phase(), Some(Phase::Result));
    let car = d.v.drivers_car();
    let staged = d.v.stage_the_driver(car).expect("a car").parts;
    assert_eq!(format!("{staged:?}"), format!("{whole:?}"));
}

/// Of a medal nothing is claimed that nobody knows, and the way to know more is beside it.
#[test]
fn a_medal_leads_to_a_drive_of_ones_own() {
    let mut d = Desk::new(None, [1360, 900]);
    d.call("physics.open", json!({}));
    d.says("Gold ghost");
    d.says("partly known");
    d.says("The engine, the grip and all forces are unknown.");
    d.says("Forces: unknown for this ghost");
    d.says_not("What the game works out");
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
        ("Hit lines", |o| o.hit_lines),
    ] {
        d.click(text);
        assert!(is_on(&now(&d)), "{text}: {:?}", now(&d));
    }
}

/// Why a wheel is in the road and what the hitbox is: only for whoever asks, with this step's own numbers, and also beside a medal.
#[test]
fn how_the_car_feels_the_track_is_explained() {
    let mut d = Desk::new(None, [1360, 2200]);
    d.call("physics.open", json!({}));
    d.says_not("Wheels are springs");
    d.click("> How the car feels the track");
    for text in [
        "Lines, and no box around the car",
        "Wheels are springs",
        "The body has no springs",
        "Where it is different",
        "count when a single point goes through them",
    ] {
        d.says(text);
    }
    d.says_not("That is so in this step.");
    // Closed meanwhile, so that there is only one "Close": the lab opens again as it was.
    d.call("physics.close", json!({}));
    d.drives(420);
    d.call("physics.open", json!({}));
    let deep = {
        let s = d.v.playback.state();
        super::feels::deep(&s.look_into().expect("a step"))
    };
    let r = {
        let s = d.v.playback.state();
        s.look_into()
            .expect("a step")
            .record()
            .expect("exact")
            .clone()
    };
    for (i, w) in r.after.car.wheels.iter().enumerate() {
        assert_eq!(deep[i].is_some(), w.touches, "{i}");
        let pressed = tmds_sim::math::to_f64(w.compression);
        assert!(deep[i].is_none_or(|d| d == pressed), "{i}");
    }
    assert!(deep.iter().any(Option::is_some));
    d.says("Pressed in this step: front left ");
    d.click("v How the car feels the track");
    d.says_not("Wheels are springs");
}

/// Every line that the game sends out is drawn where it goes, red from where the body has met something, and none before the car has felt for the track.
#[test]
fn the_hit_lines_are_the_games() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(260);
    d.call("drive.hold", json!({ "left": true }));
    d.call("drive.step", json!({ "steps": 640 }));
    let s = d.v.playback.state();
    let end = s.drive.wheel().expect("drives").step_now();
    let show = Overlays {
        forces: false,
        speed: false,
        contacts: false,
        grip: false,
        hit_lines: true,
        ..Overlays::default()
    };
    let camera = Camera::default();
    let struck = [255, 60, 60, 255];
    let (mut hits, mut calm) = (0, 0);
    for step in -170..=end {
        let seen = s.look_into_step(Who::Driver, Some(step)).expect("a step");
        let r = seen.record().expect("exact");
        let of = |phase| draw::step(&seen, &show, phase, &camera, [0.0; 3]).over;
        assert!(of(Some(Phase::Air)).filled.is_empty(), "{step}");
        let drawn = of(None);
        assert!(!drawn.filled.is_empty(), "{step}");
        assert!(drawn == of(Some(Phase::Contacts)), "{step}");
        let is_red = format!("{:?}", drawn.filled).contains(&format!("{struck:?}"));
        assert_eq!(is_red, !r.corners.is_empty(), "{step}");
        hits += usize::from(is_red);
        calm += usize::from(!is_red);
    }
    assert!(hits > 0 && calm > 0, "{hits} {calm}");
}

/// Of a medal only its wheels' lines are drawn, and the key says that the others are unknown.
#[test]
fn a_medals_body_lines_are_unknown() {
    let mut d = Desk::new(None, [1360, 900]);
    d.call("physics.open", json!({}));
    d.call("physics.set_overlays", json!({ "hit_lines": true }));
    d.says("Body lines: unknown for this ghost");
    d.says_not("Body line: a crash");
    let seen = d.v.playback.state().look_into().expect("a step");
    assert!(seen.record().is_none());
    let show = d.v.playback.state().stage.lab.overlays;
    let drawn = draw::step(&seen, &show, None, &Camera::default(), [0.0; 3]);
    let [r, g, b] = draw::BODY_LINE;
    assert!(!format!("{:?}", drawn.over.filled).contains(&format!("[{r}, {g}, {b}, 255]")));
}

/// That the car is still pushed away is said only where the push makes it come less far, and never of a car that stands.
#[test]
fn the_push_is_blamed_only_for_what_it_does() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(260);
    d.call("drive.hold", json!({ "left": true }));
    d.call("drive.step", json!({ "steps": 640 }));
    let s = d.v.playback.state();
    let end = s.drive.wheel().expect("drives").step_now();
    let mut held = 0;
    for step in -170..=end {
        let seen = s.look_into_step(Who::Driver, Some(step)).expect("a step");
        let r = seen.record().expect("exact");
        if super::is_held_back(&seen) {
            held += 1;
            assert!(!r.still, "{step}");
            let own = r.car_after(Phase::Move);
            // Without the push it would have come further.
            assert!(own.push != [0; 3], "{step}");
            assert!(draw::kmh(r.moving) < draw::kmh(own.velocity), "{step}");
        }
    }
    assert!(held > 0, "a hit that holds the car back");
}

/// On a phone there is no room for it (decision 4 of the requirements), even if it was open before.
#[test]
fn a_phone_has_no_lab() {
    let mut d = Desk::new(None, [1360, 900]);
    d.call("physics.open", json!({}));
    d.says("This step");
    d.w.size = [390, 780];
    d.frames(3);
    d.says_not("This step");
    d.says_not("Physics");
    d.w.size = [1360, 900];
    d.frames(3);
    d.says("This step");
}

/// Its arrows need a car: whoever has chosen the view on board sees it from behind while the lab is open, at each step they look back at, and after the
/// finish, too. Closed, or where there is no room for it, everything is as it was.
#[test]
fn the_lab_always_has_a_car_in_its_picture() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(300);
    let apart = |d: &mut Desk| {
        let eye = d.v.camera().eye;
        let car = d.v.playback.focus_position().expect("a car");
        let sum: f32 = (0..3).map(|k| (eye[k] - car[k]).powi(2)).sum();
        (d.v.on_board, sum.sqrt())
    };
    // Not the picture's shape, which the panel changes.
    let sees = |d: &Desk| d.v.playback.state().driver_sees().expect("a car");
    let near = sees(&d);
    d.call("camera.choose", json!({ "camera": "bumper" }));
    let on_board = sees(&d);
    assert!(d.v.on_board && on_board != near);
    d.click("Physics");
    assert_eq!((sees(&d), d.v.on_board), (near, false));
    // The mouse turns it, and the choice is still the person's.
    let eye = d.v.camera().eye;
    d.call("camera.set", json!({ "of": "behind", "yaw_deg": 90.0 }));
    assert_ne!(d.v.camera().eye, eye);
    d.call("camera.set", json!({ "of": "behind", "yaw_deg": null }));
    let chosen = d.v.playback.state().stage.cameras.camera;
    assert_eq!(chosen, tmds_session::CarCamera::Bumper);
    // It goes with the step that is shown, back and on again.
    d.call("physics.step", json!({ "steps": -100 }));
    let (is_on_board, far) = apart(&mut d);
    assert!(!is_on_board && (1.0..12.0).contains(&far), "{far}");
    assert_ne!(sees(&d), near);
    d.click("To the end");
    assert_eq!(sees(&d), near);
    // On a phone it is not there.
    d.w.size = [390, 780];
    d.frames(3);
    assert!(!d.v.has_lab());
    assert_eq!((sees(&d), d.v.on_board), (on_board, true));
    d.w.size = [1360, 900];
    d.frames(3);
    assert_eq!((sees(&d), d.v.on_board), (near, false));
    d.click("Physics");
    assert_eq!((sees(&d), d.v.on_board), (on_board, true));

    // In the middle of a loop, where the game is on board or on the way there, whichever camera is chosen.
    d.call("camera.choose", json!({ "camera": "near" }));
    d.call("drive.step", json!({ "steps": 120 }));
    let in_the_loop = sees(&d);
    assert!(in_the_loop.share > 0.0);
    assert!(!d.v.playback.state().can_change_camera());
    d.click("Physics");
    assert_eq!((sees(&d).share, d.v.on_board), (0.0, false));
    assert!(d.v.playback.state().can_change_camera());
    d.click("Physics");
    assert_eq!(sees(&d), in_the_loop, "nothing has become of it");

    // At the finish the game's camera stays, and the car drives away from it.
    d.call("camera.choose", json!({ "camera": "far" }));
    for _ in 0..200 {
        d.call("drive.step", json!({ "steps": 50 }));
        let s = d.v.playback.state();
        if s.drive.wheel().expect("drives").status() == tmds_session::Status::Over {
            break;
        }
    }
    let (_, stays) = apart(&mut d);
    assert!(stays > 20.0, "{stays}");
    d.click("Physics");
    let (_, with_it) = apart(&mut d);
    assert!(with_it < 14.0, "{with_it}");
    d.click("Physics");
    assert_eq!(apart(&mut d).1, stays);
}

/// The same for a ghost, whose list of cameras says so.
#[test]
fn the_list_of_cameras_knows_of_the_lab() {
    let mut d = Desk::new(None, [1360, 900]);
    d.v.set_mode(Mode::Follow);
    d.call("camera.choose", json!({ "camera": "bumper" }));
    d.says(crate::tracks::camera_menu::ON_BOARD);
    assert!(d.v.on_board && d.v.cars_in_view().len() < d.v.ghost_cars().len());
    d.call("physics.open", json!({}));
    d.says(crate::tracks::camera_menu::IN_THE_LAB);
    d.says_not(crate::tracks::camera_menu::ON_BOARD);
    // Not over the key to the arrows, in the upper corner.
    let said = d.w.find("While the physics lab is open").expect("said");
    let key = d.w.find("Where it goes").expect("the key");
    assert!(said.top() > key.bottom() + 100.0, "{said:?} {key:?}");
    assert!(!d.v.on_board && d.v.cars_in_view().len() == d.v.ghost_cars().len());
    d.call("physics.close", json!({}));
    d.says(crate::tracks::camera_menu::ON_BOARD);
    assert!(d.v.on_board);
}

/// Every widget of the panel sends a command or is known to be the window's own.
#[test]
fn no_widget_acts_by_itself() {
    let mut d = Desk::new(None, [1360, 900]);
    d.drives(420);
    d.click("Physics");
    d.click("< Step");
    d.click("> How the car feels the track");
    d.frames(2);
    d.click("v How the car feels the track");
    d.click("> What the game works out");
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
