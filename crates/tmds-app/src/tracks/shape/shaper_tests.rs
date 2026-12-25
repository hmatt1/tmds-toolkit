//! The block editor in the window, with the game's own blocks and somebody's mouse, keys and fingers. Ignored by default; without `TMDS_ROM` they fail.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, vec2};
use serde_json::json;

use super::super::TracksView;
use super::super::ghost_tests::rom_view;
use super::Work;
use crate::test_ui::{Patience, Window};
use crate::viewers::SourceView as _;

const DESKTOP: [u32; 2] = [1280, 800];
const PHONE: [u32; 2] = [390, 700];

struct Site {
    v: TracksView,
    w: Window,
}

impl Site {
    /// With this block of the game in the editor.
    fn new(size: [u32; 2], of: &str) -> Self {
        let w = Window::new(None, size);
        let mut s = Self { v: rom_view(&w), w };
        // As the app says it with a library.
        s.w.host.shell().session().set_tracks_are_stored(true);
        s.call("own.new", json!({ "of": of, "open": true }));
        s.frames(3);
        s
    }

    fn frame(&mut self, events: Vec<Event>) {
        let v = &mut self.v;
        self.w.frame(events, |ui| v.ui(ui));
    }

    fn frames(&mut self, n: usize) {
        (0..n).for_each(|_| self.frame(Vec::new()));
    }

    fn call(&self, name: &str, params: serde_json::Value) {
        self.w.host.studio().call_for_tests(name, params);
    }

    fn work(&self) -> &Work {
        self.v.shaper.work.as_ref().expect("a block in the editor")
    }

    /// A button with exactly this text: a sentence can have it, too.
    fn press(&mut self, text: &str) {
        let at = self.w.places.iter().find(|(t, _)| t == text);
        let at = at.map(|(_, r)| r.center());
        let at = at.unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text));
        let v = &mut self.v;
        self.w.click_at(at, |ui| v.ui(ui));
        self.frames(2);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
        self.frames(1);
    }

    fn button(&mut self, pos: egui::Pos2, pressed: bool) {
        let event = Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos), event]);
    }

    fn drag(&mut self, from: egui::Pos2, by: egui::Vec2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.button(from, true);
        for i in 1..=8 {
            self.frame(vec![Event::PointerMoved(from + by * (i as f32 / 8.0))]);
        }
        self.button(from + by, false);
        self.frames(2);
    }

    /// As a finger is told: a touch, and a mouse beside it.
    fn tap(&mut self, at: egui::Pos2) {
        let touch = |phase| Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase,
            pos: at,
            force: None,
        };
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let down = [
            touch(egui::TouchPhase::Start),
            Event::PointerMoved(at),
            press(true),
        ];
        self.frame(down.into());
        let up = [
            touch(egui::TouchPhase::End),
            press(false),
            Event::PointerGone,
        ];
        self.frame(up.into());
        self.frames(2);
    }

    /// Where a point of the block is in the window.
    fn at(&self, point: usize) -> egui::Pos2 {
        let w = self.work();
        let Some(Ok(stand)) = &w.stand else {
            panic!("no picture")
        };
        let id = self.v.view_id.expect("a picture");
        let rect = self.w.ctx.read_response(id).expect("drawn").rect;
        let eye = w.orbit.camera_for(rect.width() / rect.height());
        super::super::over::project(rect, &eye, stand.points(&w.block)[point]).expect("in view")
    }

    fn height(&self, point: usize) -> i16 {
        self.work().block.heights[point]
    }

    fn steps(&self) -> usize {
        self.w.host.shell().session().history().len()
    }

    fn says(&self, text: &str) -> bool {
        self.w.text.contains(text)
    }
}

/// The point in the middle of a block of one cell.
const MIDDLE: usize = 40;

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_first_hill() {
    let mut s = Site::new(DESKTOP, "sta/0x02");
    assert!(s.says("Still as the game has it."), "{}", s.w.text);
    for text in ["140 km/h: rolls over it", "181 km/h", "259 km/h"] {
        assert!(s.says(text), "{text}:\n{}", s.w.text);
    }
    s.press("Hill");
    assert_eq!(s.height(MIDDLE), 100);
    let well = "All three cars get over it well. It meets the road at both ends.";
    assert!(s.says(well), "{}", s.w.text);
    // Up to 3 m, half a metre each time.
    for cm in [150, 200, 250, 300] {
        let plus =
            s.w.places
                .iter()
                .find(|(t, _)| t == "+")
                .map(|(_, r)| r.center());
        let v = &mut s.v;
        s.w.click_at(plus.expect("a button"), |ui| v.ui(ui));
        s.frames(2);
        assert_eq!(s.height(MIDDLE), cm);
    }
    assert!(s.says("km/h the car hits the road hard."), "{}", s.w.text);
    s.press("Make it 1 m");
    assert_eq!(s.height(MIDDLE), 100);
    assert!(s.says("It meets the road at both ends."));
    s.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(s.height(MIDDLE), 300);
    s.key(Key::Y, Modifiers::COMMAND);
    assert_eq!(s.height(MIDDLE), 100);
    // A dip is only there one level up, and it is said why.
    s.press("Dip");
    assert_eq!(s.height(MIDDLE), 100);
    assert!(s.says("Choose \"One level up\" first"), "{}", s.w.text);
    s.press("One level up");
    s.press("Dip");
    assert_eq!(s.height(MIDDLE), -100);
    assert!(s.says("Depth"));
    s.press("On the ground");
    assert!(s.says("One level up it is a dip."), "{}", s.w.text);
}

/// A drag that begins on a point pulls it, and is one step; one that begins beside it looks around, and is none.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_point_is_pulled() {
    let mut s = Site::new(DESKTOP, "sta/0x02");
    let (at, before) = (s.at(MIDDLE), s.steps());
    s.drag(at, vec2(0.0, -60.0));
    let high = s.height(MIDDLE);
    assert!(high >= 100 && high % 50 == 0, "{high}");
    assert_eq!(s.steps(), before + 1);
    assert_eq!(s.work().chosen, Some(MIDDLE));
    // Its neighbours come along, and the ends stay.
    assert_eq!(s.height(MIDDLE + 1), high / 2);
    let ends = s.work().ends.clone().unwrap();
    assert!(ends.points().all(|n| s.height(n) == 0));
    assert!(s.says("This point") && s.says("Points move"));
    // Down to where it was: that is one step as well, and never below the ground here.
    let at = s.at(MIDDLE);
    s.drag(at, vec2(0.0, 300.0));
    assert!(s.work().block.is_level());
    s.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(s.height(MIDDLE), high);
    // Keys, in half metres and with Shift in tenths.
    s.key(Key::PageUp, Modifiers::NONE);
    assert_eq!(s.height(MIDDLE), high + 50);
    s.key(Key::PageDown, Modifiers::SHIFT);
    assert_eq!(s.height(MIDDLE), high + 40);
    s.key(Key::Escape, Modifiers::NONE);
    assert_eq!(s.work().chosen, None);

    let (steps, yaw) = (s.steps(), s.work().orbit.yaw);
    let block = s.work().block.clone();
    let id = s.v.view_id.unwrap();
    let rect = s.w.ctx.read_response(id).unwrap().rect;
    s.drag(rect.left_bottom() + vec2(40.0, -60.0), vec2(120.0, 0.0));
    assert!((s.work().orbit.yaw - yaw).abs() > 0.1);
    assert_eq!((s.steps(), &s.work().block), (steps, &block));
    // Where a road ends nothing can be pulled, and it is said why.
    let shut = ends.points().nth(4).unwrap();
    s.key(Key::F, Modifiers::NONE);
    s.drag(s.at(shut), vec2(0.0, -60.0));
    assert_eq!((s.steps(), &s.work().block), (steps, &block));
    let at = s.at(shut);
    s.button(at, true);
    s.button(at, false);
    s.frames(2);
    assert!(s.says("A road ends there."), "{}", s.w.text);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn by_finger() {
    let mut s = Site::new(PHONE, "ral/0x02");
    assert!(s.says("Tap a point, then Higher or Lower") || s.says("Drag a point"));
    // From the first touch on there is more room for fingers, and the picture is another one.
    let id = s.v.view_id.unwrap();
    let corner = s.w.ctx.read_response(id).unwrap().rect.left_top();
    s.tap(corner + vec2(12.0, 40.0));
    s.frames(3);
    s.v.shape_act(super::Act::ShowAll);
    s.frames(2);
    let at = s.at(MIDDLE);
    s.tap(at);
    assert_eq!(s.work().chosen, Some(MIDDLE), "{}", s.w.text);
    for cm in [50, 100, 150] {
        let at = s.w.find("Higher").expect("a button").center();
        s.tap(at);
        assert_eq!(s.height(MIDDLE), cm);
    }
    let at = s.w.find("Lower").expect("a button").center();
    s.tap(at);
    assert_eq!(s.height(MIDDLE), 100);
    // "Back" lets go of the point first, and then leads out.
    s.v.shaper_goes_back();
    assert!(s.work().chosen.is_none());
    s.v.shaper_goes_back();
    s.frames(3);
    assert!(s.v.shaper.work.is_none());
    assert!(s.v.opened.is_some(), "a track is open again");
}

/// With Enter to the wheel at full speed, over the hill, back there with R, another speed with 3, and out with Escape: nothing counts, and the editor is as it was.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_test_drive() {
    let mut s = Site::new(DESKTOP, "sta/0x02");
    s.press("Hill");
    let steps = s.steps();
    s.key(Key::Enter, Modifiers::NONE);
    let wheel = |s: &Site| {
        let state = s.w.host.studio();
        let state = state.read();
        let w = state.drive.wheel()?;
        Some((
            w.step_now(),
            w.is_running(),
            w.drive().state().car.speed / 4096,
            w.is_test(),
        ))
    };
    let patience = Patience::new();
    let get_there = |s: &mut Site| {
        loop {
            s.w.host.turn_by(&s.w.ctx, 1.0 / 60.0);
            s.frames(1);
            if let Some(w) = wheel(s) {
                return w;
            }
            patience.check("the wheel");
        }
    };
    let (at, runs, speed, is_test) = get_there(&mut s);
    assert!(is_test && !runs && speed > 35, "{speed} m/s");
    assert!(
        s.says("At full speed") && s.says("Back to the block"),
        "{}",
        s.w.text
    );
    assert!(!s.says("Paused"));
    // It waits for somebody.
    for _ in 0..30 {
        s.w.host.turn_by(&s.w.ctx, 1.0 / 60.0);
        s.frames(1);
    }
    assert_eq!(wheel(&s).unwrap().0, at);
    s.w.host
        .shell()
        .session()
        .press(tmds_session::Buttons::ACCELERATE);
    s.call("drive.step", json!({ "steps": 90 }));
    assert!(wheel(&s).unwrap().0 == at + 90);
    s.call("drive.restart", json!({}));
    assert_eq!(wheel(&s).unwrap().0, at);
    s.key(Key::Num3, Modifiers::NONE);
    let (_, _, fast, _) = get_there(&mut s);
    assert!(fast > speed + 15, "{fast} m/s after {speed}");
    s.key(Key::Escape, Modifiers::NONE);
    s.frames(3);
    assert!(wheel(&s).is_none() && s.v.shaper.drive.is_none());
    assert_eq!(s.height(MIDDLE), 100);
    assert_eq!(s.steps(), steps);
    assert!(s.says("259 km/h: flies, lands well") && s.v.shaper.speed() == 2);
    assert!(!s.w.host.shell().session().has_unsaved());
}

/// From the builder and back: the track stands there as before, with the block of the game on it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn from_the_builder() {
    let w = Window::new(None, DESKTOP);
    let mut s = Site { v: rom_view(&w), w };
    s.call(
        "build.new",
        json!({ "environment": "desert", "open": true }),
    );
    let straight =
        json!({ "blocks": [{ "block": "des/0x02", "cell": [8, 0, 16], "rotation": 1 }] });
    s.call("build.place", straight);
    s.frames(3);
    s.call("own.new", json!({ "of": "des/0x02", "open": true }));
    s.frames(3);
    assert!(
        s.says("< Track") && s.says("Three trial cars"),
        "{}",
        s.w.text
    );
    s.press("Table");
    let table = s.height(MIDDLE);
    assert_ne!(table, 0);
    s.press("< Track");
    s.frames(2);
    assert!(s.v.shaper.work.is_none() && s.v.builder.is_open());
    assert!(s.says("Test drive") && s.says("Fits here"), "{}", s.w.text);
    // Undo there is about the track, by the key as by the button. The block stays as it was changed.
    let blocks = |s: &Site| {
        s.w.host
            .studio()
            .read()
            .doc
            .built(1)
            .map(|t| t.layout.len())
    };
    assert_eq!(blocks(&s), Some(2), "with the start");
    assert!(s.w.host.studio().read().building.can_undo());
    let command = crate::keys::undo(&s.w.host.studio());
    s.w.host.studio().send(command);
    s.frames(3);
    assert!(s.v.shaper.work.is_none() && s.v.builder.is_open());
    assert_eq!(blocks(&s), Some(1));
    let again = super::change(
        &s.w.host.studio().read(),
        super::BlockName::parse("des/0x02").unwrap(),
    );
    s.w.host.studio().send(again);
    s.frames(3);
    assert!(s.v.shaper.work.is_some() && s.steps() == 0);
    assert_eq!(s.height(MIDDLE), table);
    // Another track from elsewhere: nobody changes a block any more, and it is still there.
    s.v.select("sta/practice/0").expect("a race");
    s.frames(3);
    assert!(s.v.shaper.work.is_none() && !s.v.builder.is_open());
    let again = super::change(
        &s.w.host.studio().read(),
        super::BlockName::parse("des/0x02").unwrap(),
    );
    assert!(matches!(again, super::Command::OwnOpen(_)));
}

/// Every block that can be changed can be shown at each height, with its points on its road, and lifted.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_block_that_can_be_changed() {
    let mut s = Site::new(DESKTOP, "sta/0x02");
    let kit = s.work().kit.clone();
    let cat = &kit.library().catalog;
    let (mut count, mut others) = ([0; 2], 0);
    for env in tmds_core::pieces::Environment::ALL {
        for p in cat.env(env).pieces_in_walk_order() {
            let of = super::BlockName {
                environment: env,
                id: p.id,
            };
            if super::cannot_change(cat, of).is_some() {
                continue;
            }
            s.call("own.new", json!({ "of": of.to_string(), "open": true }));
            s.frames(2);
            for text in ["On the ground", "One level up"] {
                let raised = usize::from(text == "One level up");
                if !s.work().heights[raised] {
                    continue;
                }
                s.press(text);
                let w = s.work();
                if let Some(Err(e)) = &w.stand {
                    panic!("{of} {text}: {e}");
                }
                assert!(matches!(w.tried, Some(Ok(_))), "{of} {text}");
                count[0] += 1;
                let has_cars = w
                    .tried
                    .as_ref()
                    .is_some_and(|t| t.as_ref().is_ok_and(|t| !t.cars.is_empty()));
                count[1] += usize::from(has_cars);
            }
            s.press("Hill");
            assert!(s.says("Real DS"), "{of}: {}", s.w.text);
            // A T has three ends.
            let ends = s.work().ends.as_ref().map_or(0, |e| e.count);
            assert!(ends == 2 || !s.says("at both ends"), "{of}: {ends}");
            others += usize::from(ends != 2 && s.says("at every end."));
        }
    }
    println!("{} forms, {} of them with trial cars", count[0], count[1]);
    assert!(count[0] > 100 && count[1] > 50 && others > 0, "{others}");
}

/// What spoils a drive and no trial car can show comes before what the cars say, and a button that helps does help.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_most_important_sentence() {
    let mut s = Site::new(DESKTOP, "sta/0x02");
    s.call("own.shape", json!({ "kind": "hill", "height_m": 11 }));
    s.frames(2);
    assert!(s.says("gets stuck"), "{}", s.w.text);
    assert!(s.says("the game may lose the road under the car"));
    assert!(!s.says("You can leave it like that."));
    s.press("One level up");
    s.call("own.shape", json!({ "kind": "dip", "height_m": 5 }));
    s.frames(2);
    let hits = s.work().tried.as_ref().is_some_and(|t| {
        let cars = &t.as_ref().expect("it can be made").cars;
        cars.iter().any(|(_, t)| super::place::is_bad(t))
    });
    assert!(hits, "a dip of 5 m drives badly");
    assert!(s.says("can be pulled up through the road"), "{}", s.w.text);
    assert!(!s.says("You can leave it like that."));
    s.press("On the ground");
    // Low enough, but too short; and both.
    for (high, button) in [(1.0, "Make it 32 m long"), (3.0, "Make it 1 m, 32 m long")] {
        let short = json!({ "kind": "hill", "height_m": high, "length_m": 8 });
        s.call("own.shape", short);
        s.frames(2);
        assert!(
            s.says("You can leave it like that."),
            "{high}: {}",
            s.w.text
        );
        s.press(button);
        assert!(s.says("All three cars get over it well."), "{}", s.w.text);
    }
}

/// On a phone the line below says how it drives, and that it is stored: nobody has to look for that.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_phone_says_it_too() {
    for size in [PHONE, [844, 390]] {
        let mut s = Site::new(size, "sta/0x02");
        crate::phone::has_no_mouse(&s.w.ctx);
        crate::touch::set_used(&s.w.ctx, true);
        s.frames(3);
        assert!(!s.says("Click"), "a finger taps: {}", s.w.text);
        s.call("own.shape", json!({ "kind": "hill" }));
        s.frames(3);
        assert!(s.says("All three cars get over it well."), "{}", s.w.text);
        assert!(s.says("Real DS: may stutter") && !s.says("Stored"));
        let (number, block) = (s.work().number, s.work().block.clone());
        let kit = s.work().kit.clone();
        let rom = s.v.rom.as_ref().expect("the game");
        let made = rom.with_views(|_, vfs| block.made_for_a_file(&kit.library().catalog, vfs));
        let made = made.expect("the game").expect("a hill");
        let mut session = s.w.host.shell().session();
        let id = tmds_core::blocks::BlockId([1; 8]);
        let next = session
            .state()
            .next_file(number, &made, [1; 3], (id, None), None);
        let item = ("bf1".to_owned(), "0".repeat(40));
        session.block_is_stored(number, block, next.expect("a file").0, item);
        drop(session);
        s.frames(2);
        assert!(s.says("Stored"), "{}", s.w.text);
    }
}

/// The middle of a field, in the window.
fn field(s: &Site, x: usize, z: usize) -> egui::Pos2 {
    let corners = [x * 9 + z, x * 9 + z + 1, x * 9 + z + 9, x * 9 + z + 10];
    let sum = corners.iter().map(|n| s.at(*n).to_vec2());
    (sum.fold(egui::Vec2::ZERO, |a, b| a + b) / 4.0).to_pos2()
}

fn painted(s: &Site) -> Vec<usize> {
    let all = s.work().block.grounds.iter().enumerate();
    all.filter_map(|(n, g)| g.map(|_| n)).collect()
}

/// One drag over the block is one step, however quick; beside it one looks around, whatever comes under the mouse. The cars say how fast they leave it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn grounds_by_mouse() {
    let mut s = Site::new(DESKTOP, "sta/0x02");
    s.press("Ground");
    assert!(s.says("Choose a ground, and drag over the block."));
    assert_eq!(
        s.v.shaper.swatches.values().flatten().count(),
        2,
        "pictures"
    );
    let (fresh, before) = (s.work().block.clone(), s.steps());
    let (from, to) = (field(&s, 1, 3), field(&s, 6, 3));
    s.drag(from, to - from);
    assert_eq!(painted(&s), [11, 19, 27, 35, 43, 51]);
    assert_eq!(s.steps(), before + 1);
    assert!(
        s.says("They don't steer: try a turn on it yourself."),
        "{}",
        s.w.text
    );
    assert!(s.says("Real DS: fine") && s.says(" behind"));
    // The same once more is no step.
    s.drag(from, to - from);
    assert_eq!(s.steps(), before + 1);
    // It is painted at both heights.
    s.press("One level up");
    assert!(matches!(s.work().stand, Some(Ok(_))) && painted(&s).len() == 6);
    s.press("On the ground");
    s.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(s.work().block, fresh);
    s.key(Key::Y, Modifiers::COMMAND);
    // A click takes one of them away, and is one step.
    s.press("As it was");
    let at = field(&s, 3, 3);
    s.button(at, true);
    s.button(at, false);
    s.frames(2);
    assert_eq!(painted(&s), [11, 19, 35, 43, 51]);
    assert_eq!(s.steps(), before + 2);

    let (steps, yaw) = (s.steps(), s.work().orbit.yaw);
    let rect = s.w.ctx.read_response(s.v.view_id.unwrap()).unwrap().rect;
    let beside = rect.left_bottom() + vec2(40.0, -60.0);
    s.drag(beside, field(&s, 4, 4) - beside);
    assert!((s.work().orbit.yaw - yaw).abs() > 0.1);
    assert_eq!((s.steps(), painted(&s).len()), (steps, 5));

    let speeds = |s: &Site| -> Vec<i32> {
        let tried = s.work().tried.as_ref().expect("tried").as_ref();
        let cars = &tried.expect("it can be made").cars;
        cars.iter().map(|(_, t)| t.speed_behind).collect()
    };
    s.press("The whole block");
    assert_eq!(s.work().block, fresh);
    let plain = speeds(&s);
    s.press("Boost");
    s.press("The whole block");
    assert_eq!(painted(&s).len(), 64);
    assert!(speeds(&s).iter().zip(&plain).all(|(b, p)| b > p));
    assert!(s.says("and leave it with "), "{}", s.w.text);
    // The other tool keeps the paint, and has its points again.
    s.press("Shape");
    s.press("Hill");
    assert_eq!((s.height(MIDDLE), painted(&s).len()), (100, 64));
    s.press("Ground");
    s.press("As it was");
    s.press("The whole block");
    assert_eq!((s.height(MIDDLE), painted(&s).len()), (100, 0));
    s.press("Shape");
    s.press("Flat");
    assert!(s.work().block.is_level() && s.says("Real DS: fine"));
}

/// From above, a field with each tap, and "back" leads out of it first.
#[test]
#[ignore = "needs TMDS_ROM"]
fn grounds_by_finger() {
    for size in [PHONE, [844, 390]] {
        let mut s = Site::new(size, "sta/0x02");
        crate::phone::has_no_mouse(&s.w.ctx);
        crate::touch::set_used(&s.w.ctx, true);
        s.frames(3);
        let pitch = s.work().orbit.pitch;
        let tap = |s: &mut Site, text: &str| {
            let at = s.w.places.iter().find(|(t, _)| t == text);
            let at = at.unwrap_or_else(|| panic!("no {text}:\n{}", s.w.text));
            let at = at.1.center();
            s.tap(at);
        };
        tap(&mut s, "Ground");
        s.frames(2);
        assert!(s.work().orbit.pitch != pitch && s.says("Tap a field to paint it"));
        assert!(!s.says("Drag") && !s.says("drag"), "{}", s.w.text);
        let steps = s.steps();
        // As large as a finger needs it, about.
        let wide = field(&s, 3, 3).distance(field(&s, 3, 4));
        assert!(wide > 18.0, "{size:?}: {wide}");
        for (x, z) in [(3, 3), (4, 3), (0, 0), (7, 7)] {
            let at = field(&s, x, z);
            s.tap(at);
        }
        assert_eq!(painted(&s), [0, 27, 35, 63], "{size:?}");
        assert_eq!(s.steps(), steps + 4);
        assert!(
            s.says("They don't steer") && s.says("Real DS: "),
            "{}",
            s.w.text
        );
        tap(&mut s, "Boost");
        let at = field(&s, 3, 3);
        s.tap(at);
        assert!(s.work().block.has_ground(tmds_core::blocks::Ground::Boost));
        s.v.shaper_goes_back();
        s.frames(2);
        assert_eq!(s.work().orbit.pitch, pitch);
        assert!(s.work().tool == super::Tool::Shape && painted(&s).len() == 4);
        s.v.shaper_goes_back();
        s.frames(3);
        assert!(s.v.shaper.work.is_none());
    }
}

/// At the wheel paint counts as for the trial cars: over a boost somebody gets faster than over the road.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_test_drive_on_a_boost() {
    let mut s = Site::new(DESKTOP, "sta/0x02");
    let mut speed_after = |ground: &str| {
        s.call("own.ground", json!({ "ground": ground }));
        s.frames(2);
        s.key(Key::Enter, Modifiers::NONE);
        let patience = Patience::new();
        while s.w.host.studio().read().drive.wheel().is_none() {
            s.w.host.turn_by(&s.w.ctx, 1.0 / 60.0);
            s.frames(1);
            patience.check("the wheel");
        }
        let press = tmds_session::Buttons::ACCELERATE;
        s.w.host.shell().session().press(press);
        s.call("drive.step", json!({ "steps": 120 }));
        let speed = {
            let studio = s.w.host.studio();
            let state = studio.read();
            let wheel = state.drive.wheel().expect("the wheel");
            wheel.drive().state().car.speed / 4096
        };
        s.key(Key::Escape, Modifiers::NONE);
        s.frames(3);
        speed
    };
    let (road, boost) = (speed_after("as_it_was"), speed_after("boost"));
    assert!(boost > road + 5, "{boost} m/s, and {road} on the road");
}
/// A test drive that can't begin says so below, and not over a block that is there to be seen.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_test_drive_that_cannot_begin() {
    let mut s = Site::new(DESKTOP, "sta/0x02");
    s.press("Hill");
    let rom = s.v.rom.take();
    s.key(Key::Enter, Modifiers::NONE);
    assert!(
        s.says("Nobody can drive on it just now: no game is open."),
        "{}",
        s.w.text
    );
    assert!(!s.says("cannot be shown") && s.v.shaper.drive.is_none());
    s.v.rom = rom;
    s.press("Waves");
    assert!(!s.says("Nobody can drive on it"));
}
