//! The builder in the window, with the game's own blocks and somebody's mouse, keys and fingers.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, pos2, vec2};
use serde_json::json;

use super::super::TracksView;
use super::super::ghost_tests::rom_view;
use super::Work;
use crate::stays::Stays;
use crate::test_ui::Window;
use crate::viewers::SourceView as _;

const DESKTOP: [u32; 2] = [1280, 800];
const PHONE: [u32; 2] = [390, 700];

struct Site {
    v: TracksView,
    w: Window,
}

impl Site {
    /// With a new Stadium track.
    fn new(size: [u32; 2]) -> Self {
        let w = Window::new(None, size);
        let mut s = Self { v: rom_view(&w), w };
        s.call(
            "build.new",
            json!({ "environment": "stadium", "open": true }),
        );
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

    /// Long enough for the next click to be meant.
    fn wait(&mut self) {
        self.frames(25);
    }

    fn call(&self, name: &str, params: serde_json::Value) {
        self.w.host.studio().call_for_tests(name, params);
    }

    fn work(&self) -> &Work {
        self.v
            .builder
            .work
            .as_ref()
            .expect("a track in the builder")
    }

    /// Every block, in order: which, its cell and its turn.
    fn blocks(&self) -> Vec<(u8, [u8; 3], u8)> {
        let all = self.work().track.layout.blocks();
        all.map(|(_, b)| (b.id, b.cell, b.turn)).collect()
    }

    fn press(&mut self, text: &str) {
        let v = &mut self.v;
        self.w.click(text, |ui| v.ui(ui));
    }

    fn click(&mut self, at: egui::Pos2) {
        let v = &mut self.v;
        self.w.click_at(at, |ui| v.ui(ui));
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

    fn drag(&mut self, button: PointerButton, from: egui::Pos2, by: egui::Vec2) {
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![press(from, true)]);
        for i in 1..=5 {
            self.frame(vec![Event::PointerMoved(from + by * (i as f32 / 5.0))]);
        }
        self.frame(vec![press(from + by, false)]);
        self.frames(1);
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
        let down = vec![
            touch(egui::TouchPhase::Start),
            Event::PointerMoved(at),
            press(true),
        ];
        self.frame(down);
        let up = vec![
            touch(egui::TouchPhase::End),
            press(false),
            Event::PointerGone,
        ];
        self.frame(up);
        self.frames(2);
    }

    fn tap_on(&mut self, text: &str) {
        let at = self.w.find(text);
        let at = at.unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text));
        self.tap(at.center());
    }

    fn says(&self, text: &str) -> bool {
        self.w.text.contains(text)
    }

    /// Where a point of the world is in the window.
    fn place(&self, at: [f32; 3]) -> egui::Pos2 {
        let eye = self.work().orbit.camera_for(self.v.aspect);
        let id = self.v.view_id.expect("a picture");
        let rect = self.w.ctx.read_response(id).expect("drawn").rect;
        super::super::over::project(rect, &eye, at).expect("in view")
    }

    /// Where the road goes on.
    fn on_the_road(&self) -> egui::Pos2 {
        let e = self.work().end.expect("an open end");
        let (at, on) = (e.at(), e.onwards());
        self.place([
            at[0] + 16.0 * on[0] as f32,
            at[1],
            at[2] + 16.0 * on[1] as f32,
        ])
    }

    /// The middle of the picture, where a new track goes on.
    fn middle(&self) -> egui::Pos2 {
        let id = self.v.view_id.expect("a picture");
        let r = self.w.ctx.read_response(id).expect("drawn");
        r.rect.center()
    }
}

/// The start of a new track, where the game has its own.
fn start(s: &Site) -> (u8, [u8; 3], u8) {
    s.blocks()[0]
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_first_minute() {
    let mut s = Site::new(DESKTOP);
    assert_eq!(start(&s).1, [8, 0, 12]);
    assert!(s.says("To be raced it still needs a finish."));
    // The first block that fits is in the hand and in its place, before the mouse is anywhere.
    assert!(s.work().seen.as_ref().is_some_and(|x| x.snaps));
    // One click after the other, without moving: the road goes on, and nothing of it is replaced.
    let at = s.middle();
    for n in 2..=6 {
        s.click(at);
        assert_eq!(s.blocks().len(), n);
        s.wait();
    }
    let z: Vec<u8> = s.blocks().iter().map(|b| b.1[2]).collect();
    assert!(z.is_sorted_by(|a, b| a > b), "{z:?}");
    s.press("Curve 3 x 3");
    let at = s.on_the_road();
    s.click(at);
    s.wait();
    assert_eq!(s.blocks().len(), 7);
    s.press("Show finish blocks");
    s.wait();
    let at = s.on_the_road();
    s.click(at);
    s.frames(2);
    assert_eq!(s.blocks().len(), 8);
    assert!(s.says("All it needs is there. Drive it to the finish."));
    // Nothing is in the hand after a finish, and the list is as it was before.
    assert!(s.work().hand.is_none() && s.work().ends.is_empty());
    assert!(s.says("No road is open any more"), "{}", s.w.text);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn each_button_of_the_mouse_does_one_thing() {
    let mut s = Site::new(DESKTOP);
    let at = s.middle();
    // A double click puts one block.
    s.click(at);
    s.click(at);
    assert_eq!(s.blocks().len(), 2);
    s.wait();
    // The right one looks around and never builds.
    let before = (s.blocks(), s.work().orbit);
    s.drag(PointerButton::Secondary, at, vec2(120.0, 40.0));
    assert_eq!(s.blocks(), before.0);
    let now = s.work().orbit;
    assert!(now.yaw != before.1.yaw && now.target == before.1.target);
    s.drag(PointerButton::Middle, at, vec2(60.0, 0.0));
    let moved = s.work().orbit;
    assert!(moved.yaw == now.yaw && moved.target != now.target);
    let press = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    s.frame(vec![press(true)]);
    s.frame(vec![press(false)]);
    s.frames(1);
    assert_eq!(s.blocks(), before.0);
    // The left one does not look around.
    s.drag(PointerButton::Primary, at, vec2(120.0, 0.0));
    assert_eq!((s.blocks(), s.work().orbit), (before.0, moved));
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_keys_turn_raise_and_take_away() {
    let mut s = Site::new(DESKTOP);
    let none = Modifiers::NONE;
    let at = s.middle();
    s.press("Straight");
    s.frame(vec![Event::PointerMoved(at)]);
    let block = |s: &Site| {
        s.work()
            .seen
            .as_ref()
            .map(|x| (x.block.cell[1], x.block.turn, x.snaps))
    };
    let (row, turn, snaps) = block(&s).expect("in the hand");
    assert!(row == 0 && snaps);
    s.key(Key::R, none);
    let (_, other, still) = block(&s).expect("in the hand");
    assert!(other != turn && still, "the other way round fits as well");
    s.key(Key::R, Modifiers::SHIFT);
    assert_eq!(block(&s).expect("in the hand").1, turn);
    for n in 1..=2 {
        s.key(Key::PageUp, none);
        assert_eq!(block(&s).expect("in the hand").0, n);
    }
    assert!(!block(&s).expect("in the hand").2, "it stands freely");
    s.key(Key::PageDown, none);
    s.click(at);
    s.frames(1);
    let two = s.blocks();
    assert_eq!((two.len(), two[1].1[1]), (2, 1));
    // Nothing in the hand: a click chooses what stands there, and Delete takes it away.
    s.wait();
    s.key(Key::Escape, none);
    assert!(s.work().hand.is_none());
    let c = two[0].1.map(f32::from);
    let on_start = s.place([c[0] * 32.0, 1.0, c[2] * 32.0 + 10.0]);
    s.click(on_start);
    assert_eq!(s.work().chosen.map(|b| b.id), Some(two[0].0));
    s.key(Key::Delete, none);
    assert_eq!(s.blocks(), two[1..]);
    assert!(s.says("A track needs a start."));
    // Undo and doing it again, only here.
    let command = Modifiers::COMMAND | Modifiers::CTRL;
    s.key(Key::Z, command);
    assert_eq!(s.blocks(), two);
    s.key(Key::Z, command);
    assert_eq!(s.blocks(), two[..1]);
    s.key(Key::Z, command);
    assert_eq!(s.blocks(), two[..1], "it never vanishes");
    s.key(Key::Y, command);
    assert_eq!(s.blocks(), two);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn what_would_go_and_why_not_is_said_before() {
    let mut s = Site::new(DESKTOP);
    let at = s.middle();
    for _ in 0..3 {
        s.click(at);
        s.wait();
    }
    let before = s.blocks();
    s.press("Straight");
    // Over a block that stands there, freely.
    s.frame(vec![Event::PointerMoved(at)]);
    s.key(Key::PageUp, Modifiers::NONE);
    s.key(Key::PageDown, Modifiers::NONE);
    let c = before[1].1.map(f32::from);
    let there = s.place([c[0] * 32.0, 0.0, c[2] * 32.0]);
    s.frame(vec![Event::PointerMoved(there)]);
    s.frames(1);
    assert!(s.says("1 block goes for it"), "{}", s.w.text);
    assert_eq!(s.blocks(), before, "nothing has gone yet");
    s.click(there);
    s.frames(1);
    assert_eq!(s.blocks().len(), before.len());
    // One that only stands on the ground says so, and stays there.
    s.press("Show finish blocks");
    s.frame(vec![Event::PointerMoved(at)]);
    for _ in 0..30 {
        s.key(Key::PageUp, Modifiers::NONE);
    }
    assert!(s.says("This block can't stand any higher."), "{}", s.w.text);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn with_a_finger() {
    let mut s = Site::new(PHONE);
    s.tap_on("Put it here");
    s.wait();
    assert_eq!(s.blocks().len(), 2);
    // A tap only says where.
    s.tap_on("Straight");
    let at = s.middle();
    let far = s.place([11.0 * 32.0, 0.0, 6.0 * 32.0]);
    s.tap(far);
    assert_eq!(s.blocks().len(), 2);
    let seen = s.work().seen.as_ref().map(|x| (x.block, x.snaps));
    let (block, snaps) = seen.expect("in the hand");
    assert!(!snaps, "far from the road");
    s.tap_on("Higher");
    s.tap_on("Turn");
    s.tap_on("Put it here");
    s.frames(2);
    let last = *s.blocks().last().expect("a block");
    assert_eq!(
        (last.0, last.1[0], last.1[2]),
        (block.id, block.cell[0], block.cell[2])
    );
    assert_eq!((last.1[1], last.2), (1, (block.turn + 1) % 4));
    // One finger turns the view.
    let before = s.work().orbit.yaw;
    let touch = |phase, pos| Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(2),
        phase,
        pos,
        force: None,
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let down = touch(egui::TouchPhase::Start, at);
    s.frame(vec![down, Event::PointerMoved(at), button(at, true)]);
    for i in 1..=5 {
        let to = at + vec2(20.0 * i as f32, 0.0);
        let moved = touch(egui::TouchPhase::Move, to);
        s.frame(vec![moved, Event::PointerMoved(to)]);
    }
    let to = at + vec2(100.0, 0.0);
    let up = touch(egui::TouchPhase::End, to);
    s.frame(vec![up, button(to, false), Event::PointerGone]);
    s.frames(1);
    assert_ne!(s.work().orbit.yaw, before);
    assert_eq!(s.blocks().len(), 3);
}

/// Everything that can be pressed is inside the window and does something that a test can see.
#[test]
#[ignore = "needs TMDS_ROM"]
fn nothing_sticks_out_at_any_size() {
    for size in [[1280, 800], [1000, 700], [600, 600], PHONE, [360, 640]] {
        let mut s = Site::new(size);
        let window =
            egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(size[0] as f32, size[1] as f32));
        for text in [
            "Undo",
            "Redo",
            "Test drive",
            "Fits here",
            "All blocks",
            "of 126",
        ] {
            assert!(s.w.find(text).is_some(), "{size:?}: {text}\n{}", s.w.text);
        }
        for text in ["More", "View"] {
            let at = s.w.find(text).unwrap_or_else(|| panic!("{size:?}: {text}"));
            assert!(window.contains_rect(at));
        }
        // No text lies on another one below the picture.
        let line = s.w.find("To be raced").expect("the line");
        let button = s.w.find("Show finish blocks").expect("its button");
        let count = s.w.find("of 126").expect("the count");
        assert!(
            !line.intersects(button) && !button.intersects(count),
            "{size:?} {line:?} {button:?} {count:?}"
        );
        s.frames(1);
        let strange = crate::widgets::check::strangers(&s.w.ctx, window, &s.w.painted);
        // egui's own: the scroll bar, and the edge by which the list is made wider.
        let is_thin = |w: &&String| {
            let at = w.split_once(" at ").map_or("", |(_, at)| at);
            let numbers = at.split(|c: char| !c.is_ascii_digit() && c != '.');
            let n: Vec<f32> = numbers.filter_map(|n| n.parse().ok()).collect();
            matches!(n[..], [x0, y0, x1, y1] if (x1 - x0).min(y1 - y0) <= 10.0)
        };
        let others: Vec<&String> = strange.iter().filter(|w| !is_thin(w)).collect();
        assert!(others.is_empty(), "{size:?}: {others:#?}");
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn the_way_in_and_out() {
    let w = Window::new(None, DESKTOP);
    let mut s = Site { v: rom_view(&w), w };
    s.v.select("des/easy/0").expect("a race");
    s.frames(3);
    s.press("Build a track");
    s.frames(2);
    assert_eq!(s.work().env(), tmds_core::pieces::Environment::Desert);
    let at = s.middle();
    s.click(at);
    s.wait();
    s.press("< Tracks");
    s.frames(3);
    // The race is there again, and the track in the list.
    let name = |s: &Site| s.v.opened.as_ref().map(|o| o.track.source.name());
    assert_eq!(name(&s).as_deref(), Some("des/easy/0"));
    assert!(
        s.says("Built here") && s.says("Desert · 2 blocks"),
        "{}",
        s.w.text
    );
    // Undo opens it first: nothing is undone where nobody sees it.
    let command = Modifiers::COMMAND | Modifiers::CTRL;
    s.key(Key::Z, command);
    s.frames(2);
    assert_eq!(s.blocks().len(), 2);
    s.key(Key::Z, command);
    assert_eq!(s.blocks().len(), 1);
    s.press("< Tracks");
    s.frames(3);
    s.press("My track");
    s.frames(2);
    assert_eq!(s.blocks().len(), 1);
    // A copy is another track, and is opened.
    let first = s.work().number;
    s.press("More");
    s.press("Make a copy");
    s.frames(2);
    assert_ne!(s.work().number, first);
    assert!(s.says("My track (copy)"));
}

/// Whoever has done a thing once needs no hint for it, also the next time.
#[test]
#[ignore = "needs TMDS_ROM"]
fn hints_go_once_and_for_all() {
    let mut s = Site::new(DESKTOP);
    assert!(s.says("Click: put it here") && s.says("R: turn"));
    let at = s.middle();
    s.click(at);
    s.key(Key::R, Modifiers::NONE);
    s.key(Key::PageUp, Modifiers::NONE);
    s.drag(PointerButton::Secondary, at, vec2(50.0, 0.0));
    assert!(!s.says("Click: put it here") && !s.says("R: turn"));
    assert!(s.says("Esc: nothing in the hand"));
    let mut told = Stays::default();
    s.v.choices(&mut told);
    let table = crate::stays_tests::table();
    for name in told.names.iter().filter(|n| n.starts_with("tracks.build_")) {
        assert!(crate::stays_tests::is_named(&table, name), "{name}");
    }
    let knows = |n: &str| told.told.contains_key(&format!("tracks.build_knows_{n}"));
    assert!(["put", "turn", "height", "look"].iter().all(|n| knows(n)));
    assert!(!knows("nothing"));
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_block_has_a_name_and_a_picture() {
    use tmds_core::pieces::Environment;
    let mut s = Site::new(DESKTOP);
    for env in Environment::ALL {
        let name = env.name().to_lowercase();
        s.call("build.new", json!({ "environment": name, "open": true }));
        s.frames(2);
        let b = &s.v.builder;
        let icons = b.icons.as_ref().expect("pictures");
        let offered = s.work().catalog().pieces_in_walk_order();
        let offered = offered.iter().filter(|p| p.tp_name.is_some()).count();
        assert_eq!(b.names.len(), offered);
        println!("--- {name}, {offered}");
        for n in &b.names {
            println!("{:?} 0x{:02x} {}", n.group, n.id, n.name);
            assert!(!n.name.trim().is_empty() && n.name.len() < 48, "{n:?}");
            assert!(icons.get(n.id).is_some(), "{n:?}");
        }
        let mut names: Vec<&str> = b.names.iter().map(|n| n.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), offered, "two have the same name");
    }
}
