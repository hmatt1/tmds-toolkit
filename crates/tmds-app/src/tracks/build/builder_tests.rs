//! The builder in the window, with the game's own blocks and somebody's mouse, keys and fingers.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, pos2, vec2};
use serde_json::json;

use super::super::TracksView;
use super::super::ghost_tests::rom_view;
use super::Work;
use crate::stays::Stays;
use crate::test_ui::Window;
use crate::viewers::SourceView as _;

#[path = "solving_tests.rs"]
mod solving_tests;
#[path = "yours_tests.rs"]
mod yours_tests;

const DESKTOP: [u32; 2] = [1280, 800];
const PHONE: [u32; 2] = [390, 700];

struct Site {
    v: TracksView,
    w: Window,
}

impl Site {
    /// With a new Stadium track.
    fn new(size: [u32; 2]) -> Self {
        Self::with(Window::new(None, size))
    }

    fn with(w: Window) -> Self {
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

    fn work_mut(&mut self) -> &mut Work {
        self.v
            .builder
            .work
            .as_mut()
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

    /// Taps the middle of a block that stands there, which has to choose it and no other.
    fn tap_block(&mut self, i: usize) {
        let (id, cell, _) = self.blocks()[i];
        let [x, y, z] = cell.map(f32::from);
        let at = self.place([x * 32.0, y * 8.0 + 0.4, z * 32.0]);
        self.tap(at);
        let chosen = self.work().chosen.map(|b| (b.id, b.cell));
        let size = self.w.size;
        assert_eq!(chosen, Some((id, cell)), "{size:?}: block {i} at {at}");
    }

    /// Has this block in the hand, by a tap if it is not there yet.
    fn take(&mut self, name: &str) {
        let id = self.v.builder.names.iter().find(|n| n.name == name);
        let id = id.map(|n| n.id).expect("a block");
        if self.work().hand.map(|h| h.id) != Some(id) {
            self.tap_on(name);
        }
        assert_eq!(self.work().hand.map(|h| h.id), Some(id));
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
    assert_eq!(start(&s).1, [8, 0, 17]);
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
    // It goes to the end of the road, wherever somebody clicks.
    s.press("Show finish blocks");
    s.wait();
    let at = s.middle() + vec2(-30.0, 120.0);
    s.frame(vec![Event::PointerMoved(at)]);
    assert!(!s.says("Replaces"));
    s.click(at);
    s.frames(2);
    assert_eq!(s.blocks().len(), 8);
    assert!(s.says("All it needs is there. Drive it to the finish."));
    // Nothing is in the hand after a finish, and the list is as it was before.
    assert!(s.work().hand.is_none() && s.work().ends.is_empty());
    assert!(s.says("Your track is ready."), "{}", s.w.text);
}

/// What is in the hand first is plain road, whatever the game's tracks do most often.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_first_block_is_plain_road() {
    let s = Site::new(DESKTOP);
    let w = s.work();
    let name = |id: u8| {
        let mut all = s.v.builder.names.iter();
        all.find(|n| n.id == id).map(|n| n.name.as_str())
    };
    assert_eq!(w.hand.and_then(|h| name(h.id)), Some("Straight"));
    assert_eq!(
        name(w.offers[0].id),
        Some("Boost"),
        "the list has its order"
    );
}

/// A whole track: straights from the start to a finish.
fn whole(size: [u32; 2]) -> Site {
    let mut s = Site::new(size);
    for _ in 0..3 {
        s.v.builder.now += 1.0;
        s.v.put_it_down();
        s.frames(2);
    }
    s.press("Show finish blocks");
    s.v.put_it_down();
    s.frames(2);
    assert!(s.work().missing.is_empty() && s.work().ends.is_empty());
    s.wait();
    s
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_whole_track_can_be_built_on() {
    let mut s = whole(DESKTOP);
    let before = s.blocks();
    s.press("Put a checkpoint into the road");
    // Over a straight it takes its place, turned as the road goes.
    let c = before[2].1.map(f32::from);
    let at = s.place([c[0] * 32.0, 1.0, c[2] * 32.0]);
    s.frame(vec![Event::PointerMoved(at)]);
    s.frames(1);
    assert!(s.says("Replaces 1 block"), "{}", s.w.text);
    s.click(at);
    s.frames(2);
    let now = s.blocks();
    assert_eq!(now.len(), before.len());
    assert!(now.iter().any(|b| b.1 == before[2].1 && b.0 != before[2].0));
    assert!(s.work().ends.is_empty(), "the road goes through it");
    assert!(s.says("Your track is ready."), "{}", s.w.text);
    // Longer: the finish goes, and the road goes on where it was.
    s.wait();
    let finish = before[before.len() - 1];
    s.press("Make it longer");
    s.frames(2);
    assert!(s.blocks().iter().all(|b| b.0 != finish.0));
    let seen = s.work().seen.as_ref().map(|x| (x.block.cell, x.snaps));
    assert_eq!(seen, Some((finish.1, true)));
    // On a phone the same is below the picture.
    let mut s = whole(PHONE);
    assert!(s.w.find("Put a checkpoint into the road").is_some());
    s.frames(1);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_crowded_place_is_told_once() {
    let mut s = whole(DESKTOP);
    assert!(!s.says("close together"));
    // Small blocks that stand above each other without pillars.
    let id = {
        let w = s.work();
        let rules = w.kit.rules();
        let small = |id: u8, y: u8| {
            let b = tmds_core::build::Block {
                id,
                cell: [3, y, 3],
                turn: 0,
                own: None,
            };
            rules.can_stand(w.env(), b).is_ok()
                && rules.footprint(w.env(), b).is_ok_and(|c| c.len() == 1)
        };
        let has_pillars = |id: u8| w.catalog().pieces[&id].combo_parts.is_some();
        let mut all = s.v.builder.names.iter().map(|n| n.id);
        // Another start would be one too many.
        let is_plain = |id: u8| w.catalog().roles_of(id).is_empty();
        all.find(|id| small(*id, 0) && small(*id, 1) && !has_pillars(*id) && is_plain(*id))
    };
    let id = id.expect("such a block");
    let block = |i: i32| json!({ "block": format!("sta/0x{id:02x}"), "cell": [3 + i % 3, i / 9, 3 + i / 3 % 3] });
    let some: Vec<_> = (0..10).map(block).collect();
    s.call("build.place", json!({ "blocks": some }));
    s.frames(2);
    assert!(
        !s.says("close together"),
        "no more than in many of the game's"
    );
    s.call("build.place", json!({ "blocks": [block(10), block(11)] }));
    s.frames(2);
    assert_eq!(s.work().missing, []);
    assert!(s.says("close together"), "{}", s.w.text);
    s.press("Show it");
    s.frames(2);
    assert!(!s.says("close together"));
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
    // Dragged, the left one looks around as well, and builds nothing.
    s.drag(PointerButton::Primary, at, vec2(120.0, 0.0));
    assert_eq!(s.blocks(), before.0);
    assert_ne!(s.work().orbit.yaw, moved.yaw);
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
    // Turned half round a straight looks the same: that is left out, and a full round leads back to the road.
    s.key(Key::R, none);
    let (_, across, snaps) = block(&s).expect("it is still seen");
    assert!((across + turn) % 2 == 1 && !snaps);
    s.key(Key::R, none);
    assert_eq!(block(&s).expect("in the hand"), (0, turn, true));
    s.key(Key::R, Modifiers::SHIFT);
    s.key(Key::R, Modifiers::SHIFT);
    assert_eq!(block(&s).expect("in the hand"), (0, turn, true));
    let where_it_is = |s: &Site| {
        s.work()
            .seen
            .as_ref()
            .map(|x| [x.block.cell[0], x.block.cell[2]])
    };
    let place = where_it_is(&s);
    for n in 1..=2 {
        s.key(Key::PageUp, none);
        assert_eq!(block(&s).expect("in the hand").0, n);
        assert_eq!(where_it_is(&s), place, "it rises where it is");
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
    // Over a block that stands there, freely.
    s.frame(vec![Event::PointerMoved(at)]);
    s.key(Key::PageUp, Modifiers::NONE);
    s.key(Key::PageDown, Modifiers::NONE);
    let c = before[1].1.map(f32::from);
    let there = s.place([c[0] * 32.0, 0.0, c[2] * 32.0]);
    s.frame(vec![Event::PointerMoved(there)]);
    s.frames(1);
    assert!(s.says("Replaces 1 block"), "{}", s.w.text);
    assert_eq!(s.blocks(), before, "nothing has gone yet");
    s.click(there);
    s.frames(1);
    assert_eq!(s.blocks().len(), before.len());
    // Up in the air one that only stands on the ground says so, and a click puts nothing there.
    let id = {
        let w = s.work();
        let rows = |id: u8| w.kit.rules().rows(w.env(), id).expect("known");
        let mut all = s.v.builder.names.iter();
        all.find(|n| rows(n.id) == (0, 0)).map(|n| n.id)
    };
    s.wait();
    s.frame(vec![Event::PointerMoved(at)]);
    for _ in 0..3 {
        s.key(Key::PageUp, Modifiers::NONE);
    }
    s.work_mut().hand = None;
    s.work_mut()
        .pick(id.expect("one that only stands on the ground"));
    let there = s.place([13.0 * 32.0, 24.0, 12.0 * 32.0]);
    s.frame(vec![Event::PointerMoved(there)]);
    s.frames(1);
    s.work_mut().row = 3;
    s.frame(vec![Event::PointerMoved(there + vec2(1.0, 0.0))]);
    s.frames(1);
    assert!(
        s.says("This block only stands on the ground."),
        "{}",
        s.w.text
    );
    let before = s.blocks();
    s.wait();
    s.click(there);
    assert_eq!(s.blocks(), before);
}

/// The first and the last block of a road, upright and on its side, where they have been put and with all of it in view: the last one is far away, and the one
/// before it must not be taken for it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_finger_gets_at_both_ends_of_a_road() {
    for size in [PHONE, [360, 560], [844, 390], [640, 300]] {
        let w = Window::new(None, size);
        crate::phone::has_no_mouse(&w.ctx);
        crate::touch::set_used(&w.ctx, true);
        let mut s = Site::with(w);
        for _ in 0..8 {
            s.wait();
            s.tap_on("Put it here");
        }
        s.wait();
        s.tap_on("Put back");
        let last = s.blocks().len() - 1;
        assert_eq!(last, 8);
        s.tap_block(0);
        s.tap_block(last);
        s.tap_on("View");
        s.tap_on("Show all of it");
        // The first tap beside a menu only closes it.
        let aside = s.middle() - vec2(150.0, 0.0);
        s.tap(aside);
        // Each time the buttons of the one before are there, and over none of them.
        for i in 0..=last {
            s.tap_block(i);
        }
    }
}

/// What can be done with a chosen block is in the picture, on every phone.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_buttons_of_a_chosen_block_fit() {
    for size in [[360, 560], PHONE, [640, 300], [844, 390], [820, 1180]] {
        let w = Window::new(None, size);
        crate::phone::has_no_mouse(&w.ctx);
        crate::touch::set_used(&w.ctx, true);
        let mut s = Site::with(w);
        for _ in 0..3 {
            s.tap_on("Put it here");
            s.wait();
        }
        s.tap_on("Put back");
        // A straight: a start has fewer.
        s.tap_block(3);
        let id = s.v.view_id.expect("a picture");
        let picture = s.w.ctx.read_response(id).expect("drawn").rect;
        for name in ["Move", "Remove", "Change this block", "Drive from here"] {
            let at = s.w.find(name);
            let is_in = at.is_some_and(|at| picture.contains_rect(at.expand(6.0)));
            assert!(
                is_in,
                "{size:?}: {name} is at {at:?}, and the picture {picture:?}"
            );
        }
        s.tap_on("Change this block");
        s.frames(3);
        assert!(s.v.shaper.is_open(), "{size:?}");
    }
}

/// All of a long road, and of the game's own tracks when they are opened to be changed: nothing of it is under a button, wherever that is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn all_of_it_is_beside_the_buttons() {
    let tablet = [820, 1180];
    for size in [PHONE, [360, 560], [844, 390], [640, 300], tablet, DESKTOP] {
        for track in [None, Some("ral/hard/1")] {
            let w = Window::new(None, size);
            let is_phone = size != DESKTOP;
            if is_phone {
                crate::phone::has_no_mouse(&w.ctx);
                crate::touch::set_used(&w.ctx, true);
            }
            let mut s = Site::with(w);
            if let Some(track) = track {
                s.v.open_track(tmds_core::tracks::TrackSource::parse(track).expect("a track"));
                s.frames(5);
                s.call("build.copy", json!({ "of": track, "open": true }));
                s.frames(4);
            } else {
                for _ in 0..14 {
                    s.wait();
                    s.v.put_it_down();
                }
                s.wait();
                s.v.act(super::Act::Nothing);
                s.v.act(super::Act::ShowAll);
                s.frames(3);
            }
            let all = s.blocks();
            assert!(all.len() > 5, "{track:?}: {}", all.len());
            // With one chosen, all buttons are there.
            let first = s.work().track.layout.blocks().next().map(|(_, b)| b);
            s.work_mut().chosen = first;
            s.frames(2);
            let names = ["View", "Next end", "Move", "Remove", "Drive from here"];
            let buttons: Vec<_> = names.iter().filter_map(|n| s.w.find(n)).collect();
            assert!(buttons.len() >= 3, "{size:?} {track:?}: {}", s.w.text);
            let id = s.v.view_id.expect("a picture");
            let picture = s.w.ctx.read_response(id).expect("drawn").rect;
            let points = s.work().extent().expect("placed").1;
            for p in points {
                let at = s.place(p);
                assert!(picture.contains(at), "{size:?} {track:?}: {at} is outside");
                // The text with the room around it.
                let on = buttons
                    .iter()
                    .find(|b| b.expand2(vec2(8.0, 14.0)).contains(at));
                assert_eq!(on, None, "{size:?} {track:?}: {at}");
            }
            let o = s.work().orbit;
            // Large blocks need nothing, and a mouse hits small ones as well.
            let is_steeper = o.pitch > super::super::camera::OVERVIEW_PITCH;
            assert!(is_steeper == is_phone, "{size:?} {track:?}");
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn with_a_finger() {
    let mut s = Site::new(PHONE);
    s.tap_on("Put it here");
    s.wait();
    assert_eq!(s.blocks().len(), 2);
    // A tap only says where.
    s.take("Straight");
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
    // Four in a row after that: each goes on from the road, not where somebody has tapped once.
    s.take("Straight");
    for n in 4..=7 {
        s.wait();
        assert!(s.work().seen.as_ref().is_some_and(|x| x.snaps), "{n}");
        s.tap_on("Put it here");
        assert_eq!(s.blocks().len(), n, "nothing is replaced");
    }
    s.wait();
    // Not over the buttons at the top of the picture.
    let aside = s.middle() - vec2(150.0, 0.0);
    s.tap(aside);
    assert!(s.work().seen.as_ref().is_some_and(|x| !x.snaps));
    s.tap_on("Show finish blocks");
    assert!(s.work().seen.as_ref().is_some_and(|x| x.snaps));
    // Back out of the hand, and a block is removed.
    s.wait();
    s.tap_on("Put back");
    assert!(s.work().hand.is_none());
    assert!(s.says("Tap a block that stands there to move it or take it away"));
    // Where the camera is by now depends on what was tapped: somebody who wants a block that is out of sight has all of them shown.
    s.tap_on("View");
    s.tap_on("Show all of it");
    // The first tap beside a menu only closes it.
    let aside = s.middle() - vec2(150.0, 0.0);
    s.tap(aside);
    let before = s.blocks();
    for i in [0, before.len() - 1] {
        s.tap_block(i);
    }
    s.tap_on("Remove");
    s.frames(1);
    assert_eq!(s.blocks(), before[..6], "the last one, and no other");
    let at = s.middle();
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
    assert_eq!(s.blocks().len(), 6);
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

/// Straight on until the building area ends: that is said, undo leads out of it, and the hand is not empty after that.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_road_ends_at_the_edge() {
    let mut s = Site::new(DESKTOP);
    s.press("Straight");
    s.press("Straight");
    s.wait();
    s.frames(20);
    let at = s.middle();
    for _ in 0..17 {
        assert!(!s.says("The building area ends here"));
        s.click(at);
        s.wait();
    }
    assert_eq!(s.blocks().len(), 18);
    assert!(
        s.says("The building area ends here. Undo, and turn earlier."),
        "{}",
        s.w.text
    );
    assert!(s.work().hand.is_none());
    s.press("Undo it");
    s.frames(2);
    assert_eq!(s.blocks().len(), 17);
    assert!(
        s.work().seen.as_ref().is_some_and(|x| x.snaps),
        "something is in the hand again"
    );
    assert!(!s.says("The building area ends here"));
    // Whoever has emptied it takes the arrow.
    s.key(Key::Escape, Modifiers::NONE);
    s.key(Key::Z, Modifiers::COMMAND | Modifiers::CTRL);
    assert!(s.work().hand.is_none(), "that was meant so");
    s.key(Key::F, Modifiers::NONE);
    s.wait();
    let e = s.work().end.expect("an end");
    let (p, on) = (e.at(), e.onwards());
    let arrow = s.place([
        p[0] + 8.0 * on[0] as f32,
        p[1] + 0.8,
        p[2] + 8.0 * on[1] as f32,
    ]);
    s.click(arrow);
    assert!(s.work().hand.is_some());
}

/// Undo gives back what was in the hand, and leaves alone what somebody has taken since.
#[test]
#[ignore = "needs TMDS_ROM"]
fn undo_and_the_hand() {
    let command = Modifiers::COMMAND | Modifiers::CTRL;
    let mut s = Site::new(DESKTOP);
    s.key(Key::Space, Modifiers::NONE);
    assert_eq!(s.blocks().len(), 2, "without a mouse");
    s.wait();
    s.press("Show finish blocks");
    let finish = s.work().hand.map(|h| h.id);
    let at = s.on_the_road();
    // A double click puts the finish down, and chooses nothing.
    s.click(at);
    s.click(at);
    assert!(s.work().hand.is_none() && s.work().chosen.is_none());
    s.wait();
    s.key(Key::Z, command);
    assert_eq!(s.blocks().len(), 2);
    assert_eq!(s.work().hand.map(|h| h.id), finish);
    s.press("Curve 3 x 3");
    let curve = s.work().hand.map(|h| h.id);
    s.key(Key::Z, command);
    assert_eq!((s.blocks().len(), s.work().hand.map(|h| h.id)), (1, curve));
}

/// Beside an open menu a click closes that, and builds nothing.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_click_beside_a_menu_only_closes_it() {
    let mut s = Site::new(DESKTOP);
    for menu in ["More", "View"] {
        s.press(menu);
        s.frames(2);
        let at = s.middle() + vec2(-200.0, 150.0);
        s.click(at);
        s.frames(2);
        assert_eq!(s.blocks().len(), 1, "{menu}");
        assert!(
            !s.says("Make a copy") && !s.says("Show all of it"),
            "{menu}"
        );
    }
    let at = s.middle();
    s.click(at);
    assert_eq!(s.blocks().len(), 2);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn what_was_used_stays_near() {
    let mut s = Site::new(DESKTOP);
    // Those that the game's tracks seldom have behind themselves.
    let place = |s: &Site, id: u8| s.work().offers.iter().position(|o| o.id == id);
    let all: Vec<u8> = s.work().offers.iter().map(|o| o.id).collect();
    let mut shown = 0;
    for id in all {
        s.wait();
        s.work_mut().hand = None;
        s.work_mut().pick(id);
        s.frames(1);
        s.v.put_it_down();
        s.frames(2);
        if place(&s, id) >= Some(8) {
            let name = s.v.builder.names.iter().find(|n| n.id == id);
            let name = name.expect("a name").name.clone();
            let behind = s.w.find("Also possible").expect("the rest").top();
            let first = s.w.places.iter().find(|(t, _)| *t == name);
            assert!(first.is_some_and(|(_, at)| at.top() < behind), "{name}");
            shown += 1;
        }
        s.call("edit.undo", json!({}));
        s.frames(2);
    }
    assert!(shown > 5, "{shown}");
    // A road is found by that word.
    s.v.builder.shows.look_for("road");
    s.frames(2);
    assert!(s.says("Straight") && s.says("Tight curve"), "{}", s.w.text);
}

/// Another hint goes only for what it says.
#[test]
#[ignore = "needs TMDS_ROM"]
fn only_turning_teaches_to_turn() {
    let mut s = Site::new(DESKTOP);
    let at = s.middle();
    s.frame(vec![Event::PointerMoved(at)]);
    s.frame(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 60.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    }]);
    s.wait();
    assert!(s.says("Drag: look around"));
    // The arrow keys do it as well, without a click before.
    let yaw = s.work().orbit.yaw;
    s.key(Key::ArrowLeft, Modifiers::NONE);
    assert_ne!(s.work().orbit.yaw, yaw);
    assert!(!s.says("Drag: look around"));
}

impl Site {
    fn down(&mut self, key: Key, pressed: bool, repeat: bool) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers: Modifiers::NONE,
        }]);
    }

    fn drives(&self) -> bool {
        self.v.playback.state().drive.is_on()
    }

    /// Frames until the race is at this step.
    fn until_step(&mut self, step: i64) {
        for _ in 0..5000 {
            let now = {
                let s = self.v.playback.state();
                s.drive.wheel().map(|w| (w.has_begun(), w.step_now()))
            };
            if now.is_some_and(|(begun, at)| begun && at >= step) {
                return;
            }
            self.frames(1);
        }
        panic!("never gets to {step}:\n{}", self.w.text);
    }

    /// Everything that has to be there again after a test drive.
    fn everything(&self) -> impl PartialEq + std::fmt::Debug + use<> {
        let w = self.work();
        let o = &w.orbit;
        let seen = w.seen.as_ref().map(|s| (s.block, s.snaps));
        let steps = {
            let s = self.v.playback.state();
            (s.building.can_undo(), s.building.can_redo())
        };
        (
            (self.blocks(), w.hand, w.over, w.end, w.row, seen),
            (o.yaw, o.pitch, o.distance, o.target),
            (steps, w.changes, w.used.clone(), w.hands.len()),
            self.v.mode as usize,
        )
    }
}

/// The heart of it: Enter, the countdown, the finish; and Escape leads back to the same place with the same block in the hand.
#[test]
#[ignore = "needs TMDS_ROM and a graphics card"]
fn a_test_drive_and_back() {
    let gpu = crate::test_gpu::gpu("a_test_drive_and_back");
    let mut s = Site::with(Window::new(gpu.as_ref(), DESKTOP));
    for _ in 0..3 {
        s.v.builder.now += 1.0;
        s.v.put_it_down();
        s.frames(2);
    }
    s.press("Show finish blocks");
    s.v.put_it_down();
    s.wait();
    // Somebody looks at it from elsewhere, and has a block in the hand that stands freely.
    let at = s.middle();
    s.drag(PointerButton::Secondary, at, vec2(140.0, 60.0));
    s.press("Put a checkpoint into the road");
    s.frame(vec![Event::PointerMoved(at + vec2(220.0, 40.0))]);
    s.key(Key::PageUp, Modifiers::NONE);
    s.wait();
    let before = s.everything();
    assert!(s.work().hand.is_some());

    s.down(Key::Enter, true, false);
    s.down(Key::Enter, true, true);
    s.down(Key::Enter, false, false);
    assert!(s.drives(), "{}", s.w.text);
    s.until_step(-120);
    // At once: no card about keys, but a line; and nothing of the builder.
    assert!(
        !s.says("How to drive") && !s.says("Fits here"),
        "{}",
        s.w.text
    );
    assert!(s.says("Esc: back to building"), "{}", s.w.text);
    assert!(s.says("Back to building") && !s.says("Stop"));
    // Beside the buttons as well: P is for a pause, and Esc leads back.
    let after = |text: &str| {
        let mut all = s.w.text.lines().skip_while(|l| l.trim() != text);
        all.nth(1).map(str::to_owned)
    };
    assert_eq!(after("Pause").as_deref(), Some("P"), "{}", s.w.text);
    assert_eq!(after("Back to building").as_deref(), Some("Esc"));
    s.down(Key::ArrowUp, true, false);
    s.until_step(5);
    // The gas alone is no sign that somebody knows the others.
    assert!(s.says("Esc: back to building"), "{}", s.w.text);
    s.down(Key::ArrowLeft, true, false);
    s.down(Key::ArrowLeft, false, false);
    s.frames(1);
    assert!(!s.says("Esc: back to building"));
    assert!(
        !s.v.knows_keys(),
        "the card about the keys comes with the first race"
    );
    for _ in 0..5000 {
        if s.says("Drive again") {
            break;
        }
        s.frames(1);
    }
    // The time, and where to go. Nobody is asked what is to become of it.
    let time = {
        let state = s.v.playback.state();
        let w = state.drive.wheel().expect("at the wheel");
        w.finish_raw().expect("a time")
    };
    let said = tmds_core::tracks::HudTime::from_raw(time).to_string();
    assert!(s.says(&said), "{}", s.w.text);
    for no in ["Keep", "medal", "Leave", "Watch it"] {
        assert!(!s.says(no), "{no}:\n{}", s.w.text);
    }
    // Once more with R, and away in the middle of it, with the gas still held.
    s.down(Key::R, true, false);
    s.down(Key::R, false, false);
    assert!(!s.says("Drive again"), "{}", s.w.text);
    s.until_step(20);
    s.down(Key::Escape, true, false);
    s.frames(1);
    assert!(!s.drives());
    for _ in 0..20 {
        s.down(Key::Escape, true, true);
        s.down(Key::ArrowUp, true, true);
    }
    s.down(Key::Escape, false, false);
    s.down(Key::ArrowUp, false, false);
    s.frames(3);
    assert_eq!(s.everything(), before);
    assert!(s.says(&format!("Your best time: {said}.")), "{}", s.w.text);
    assert!(!s.says("not stored") && !s.says("You left the road here"));
    assert!(!s.v.playback.has_race());
    assert!(!s.w.host.shell().session().has_unsaved());
    // The builder goes on: undo takes back the last block, not the drive. An arrow turns the camera again.
    s.down(Key::ArrowLeft, true, false);
    s.down(Key::ArrowLeft, false, false);
    assert_ne!(s.everything(), before);
    let n = s.blocks().len();
    s.key(Key::Z, Modifiers::COMMAND);
    s.frames(2);
    assert_eq!(s.blocks().len(), n - 1);
    assert_eq!(s.w.problems, Vec::<String>::new());
}

/// Twenty times in a row there is never a word about it, and only one time in the track.
#[test]
#[ignore = "needs TMDS_ROM and a graphics card"]
fn twenty_test_drives() {
    let gpu = crate::test_gpu::gpu("twenty_test_drives");
    let mut s = Site::with(Window::new(gpu.as_ref(), DESKTOP));
    let steps = s.w.host.shell().session().history().len();
    for n in 0..20 {
        s.press("Test drive");
        assert!(s.drives(), "{n}:\n{}", s.w.text);
        s.until_step(-170);
        s.press("Back to building");
        s.frames(2);
        assert!(!s.drives() && s.says("Fits here"), "{n}:\n{}", s.w.text);
        assert!(!s.says("not stored"), "{}", s.w.text);
    }
    // The hand is with the road, and not where the button was, until the mouse moves.
    assert!(s.work().seen.as_ref().is_some_and(|x| x.snaps));
    assert_eq!(s.w.host.shell().session().history().len(), steps);
    assert_eq!(
        s.w.host.shell().session().state().doc.own_ghosts().count(),
        0
    );
}

/// Whoever falls off sees where, until they change something.
#[test]
#[ignore = "needs TMDS_ROM and a graphics card"]
fn where_the_road_was_left() {
    let gpu = crate::test_gpu::gpu("where_the_road_was_left");
    let mut s = Site::with(Window::new(gpu.as_ref(), DESKTOP));
    s.v.put_it_down();
    s.wait();
    // Straight on, over the end.
    s.press("Test drive");
    s.down(Key::ArrowUp, true, false);
    for _ in 0..3000 {
        if s.v.builder.trial.as_ref().is_some_and(|t| t.is_off) {
            break;
        }
        s.frames(1);
    }
    s.frames(20);
    s.down(Key::Escape, true, false);
    s.down(Key::ArrowUp, false, false);
    s.frames(3);
    assert!(s.says("You left the road here"), "{}", s.w.text);
    let (at, _) = s.work().left_at.expect("a place");
    let last = s.blocks().last().expect("a block").1.map(f32::from);
    let away = (at[0] - last[0] * 32.0)
        .abs()
        .max((at[2] - last[2] * 32.0).abs());
    assert!(away < 40.0, "{at:?} {last:?}");
    s.v.put_it_down();
    s.frames(3);
    assert!(!s.says("You left the road here"), "{}", s.w.text);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn without_a_start_nobody_drives() {
    let mut s = Site::new(DESKTOP);
    let (id, cell, _) = start(&s);
    let block = json!({ "block": format!("sta/0x{id:02x}"), "cell": cell });
    s.call("build.remove", json!({ "blocks": [block] }));
    s.frames(2);
    s.press("Test drive");
    s.key(Key::Enter, Modifiers::NONE);
    s.frames(2);
    assert!(
        !s.drives() && s.says("A track needs a start."),
        "{}",
        s.w.text
    );
}

/// A block that came into the hand by itself stays with the first click on its picture. Only what somebody has picked goes back.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_first_click_on_the_block_in_the_hand_picks_it() {
    let mut s = Site::new(DESKTOP);
    let id = |s: &Site| s.work().hand.map(|h| (h.id, h.is_picked));
    let (first, picked) = id(&s).expect("a block");
    assert!(!picked);
    s.wait();
    s.press("Straight");
    assert_eq!(id(&s), Some((first, true)));
    s.wait();
    s.press("Straight");
    assert_eq!(id(&s), None);
    s.wait();
    s.press("Straight");
    assert_eq!(id(&s), Some((first, true)));
    // The one that a button has brought is not picked by hand either.
    s.press("Show finish blocks");
    let finish = id(&s).expect("a finish").0;
    s.wait();
    let name = s.v.builder.names.iter().find(|n| n.id == finish);
    let name = name.expect("a name").name.clone();
    s.press(&name);
    assert_eq!(id(&s).map(|h| h.0), Some(finish));
}

/// Standing at the start, or driving over a slope, nobody has left the road.
#[test]
#[ignore = "needs TMDS_ROM and a graphics card"]
fn on_the_road_nothing_is_marked() {
    let gpu = crate::test_gpu::gpu("on_the_road_nothing_is_marked");
    let mut s = Site::with(Window::new(gpu.as_ref(), DESKTOP));
    let names: Vec<_> =
        s.v.builder
            .names
            .iter()
            .map(|n| (n.id, n.name.clone()))
            .collect();
    let mut slopes = names.iter().filter(|(_, n)| n == "Slope begins");
    let slope = slopes.find(|(id, _)| s.work().offers.iter().any(|o| o.id == *id));
    let slope = slope.unwrap_or_else(|| panic!("no slope: {names:?}")).0;
    s.work_mut().hand = None;
    s.work_mut().pick(slope);
    s.frames(1);
    s.v.put_it_down();
    s.wait();
    for _ in 0..3 {
        s.v.builder.now += 1.0;
        s.v.put_it_down();
        s.frames(2);
    }
    let high = s.blocks().iter().map(|b| b.1[1]).max();
    assert!(high > Some(0), "{:?}", s.blocks());
    s.press("Test drive");
    s.until_step(-100);
    assert!(!s.v.builder.trial.as_ref().expect("a drive").is_off);
    s.down(Key::ArrowUp, true, false);
    let top = f32::from(high.unwrap_or(0)) * 8.0;
    for _ in 0..3000 {
        s.frames(1);
        let at =
            s.v.playback
                .state()
                .drive
                .wheel()
                .expect("drives")
                .position();
        assert!(
            !s.v.builder.trial.as_ref().expect("a drive").is_off,
            "{at:?}"
        );
        if at[1] > top {
            return;
        }
    }
    panic!("never on top");
}

/// How long it takes until a block that is picked for the first time is in the picture, and the longest frame meanwhile.
#[test]
#[ignore = "needs TMDS_ROM and a graphics card, prints times, checks nothing"]
fn how_long_a_new_block_takes() {
    let gpu = crate::test_gpu::gpu("how_long_a_new_block_takes");
    for env in ["stadium", "desert", "rally"] {
        let mut s = Site::with(Window::new(gpu.as_ref(), DESKTOP));
        s.call("build.new", json!({ "environment": env, "open": true }));
        while s.v.screen.picture.loading.is_some() || s.v.screen.picture.shown.is_none() {
            s.frames(1);
        }
        s.wait();
        let mut usual = Vec::new();
        for _ in 0..20 {
            let t = std::time::Instant::now();
            s.v.screen.render_needed = true;
            s.frames(1);
            usual.push(t.elapsed().as_secs_f64() * 1e3);
        }
        usual.sort_by(f64::total_cmp);
        let all: Vec<u8> = s.work().offers.iter().map(|o| o.id).collect();
        let mut out = Vec::new();
        for id in all {
            s.work_mut().hand = None;
            s.work_mut().pick(id);
            let (start, mut frames, mut longest) = (std::time::Instant::now(), 0, 0.0_f64);
            loop {
                let t = std::time::Instant::now();
                s.frames(1);
                longest = longest.max(t.elapsed().as_secs_f64() * 1e3);
                frames += 1;
                if s.v.screen.picture.loading.is_none() {
                    break;
                }
            }
            out.push((longest, frames, start.elapsed().as_secs_f64() * 1e3));
        }
        let first = &out[..out.len().min(8)];
        let most = |all: &[(f64, i32, f64)]| all.iter().map(|o| o.0).fold(0.0, f64::max);
        println!(
            "{env}: a usual frame {:.1} ms; of the first {} blocks the longest frame {:.1} ms, of all {} {:.1} ms; frames until it is there: at most {}",
            usual[10],
            first.len(),
            most(first),
            out.len(),
            most(&out),
            out.iter().map(|o| o.1).max().unwrap_or(0)
        );
    }
}

/// What the game's editor makes a sound for, each once.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_somebody_does_is_heard() {
    use super::heard::Cue::{Delete, NotPossible, Place, Rotate};
    let mut s = Site::new(DESKTOP);
    let at = s.middle();
    let heard = |s: &mut Site| {
        s.frames(3);
        std::mem::take(&mut s.v.builder.heard)
    };
    assert_eq!(heard(&mut s), []);
    s.wait();
    s.click(at);
    assert_eq!(heard(&mut s), [Place]);
    s.key(Key::R, Modifiers::NONE);
    assert_eq!(heard(&mut s), [Rotate]);
    s.key(Key::PageDown, Modifiers::NONE);
    assert_eq!(
        heard(&mut s),
        [NotPossible],
        "it stands on the ground already"
    );
    // Undo and redo are heard like placing, another name and what a program builds are not.
    s.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(heard(&mut s), [Place]);
    s.key(Key::Y, Modifiers::COMMAND);
    assert_eq!(heard(&mut s), [Place]);
    s.call("build.set", json!({ "name": "Hill" }));
    assert_eq!(heard(&mut s), []);
    // Taken away.
    s.key(Key::Escape, Modifiers::NONE);
    let last = s.blocks().last().expect("a block").1.map(f32::from);
    let there = s.place([last[0] * 32.0, 0.5, last[2] * 32.0]);
    s.wait();
    s.click(there);
    s.key(Key::Delete, Modifiers::NONE);
    assert_eq!(heard(&mut s), [Delete]);
    // Where it can't be.
    s.wait();
    let id = {
        let w = s.work();
        let rows = |id: u8| w.kit.rules().rows(w.env(), id).expect("known");
        let mut all = s.v.builder.names.iter();
        all.find(|n| rows(n.id) == (0, 0)).map(|n| n.id)
    };
    s.work_mut()
        .pick(id.expect("one that only stands on the ground"));
    let there = s.place([13.0 * 32.0, 24.0, 12.0 * 32.0]);
    s.frame(vec![Event::PointerMoved(there)]);
    s.work_mut().row = 3;
    s.frame(vec![Event::PointerMoved(there + vec2(1.0, 0.0))]);
    s.frames(1);
    heard(&mut s);
    s.wait();
    s.click(there);
    assert_eq!(heard(&mut s), [NotPossible]);
}

/// *Watch* in the library, while a track is being built, and in the middle of a test drive: the race is shown, and not the builder.
#[test]
#[ignore = "needs TMDS_ROM"]
fn another_track_from_elsewhere() {
    let other = tmds_core::tracks::TrackSource::parse("sta/practice/1").expect("a race");
    for drives in [false, true] {
        let mut s = Site::new(DESKTOP);
        s.v.put_it_down();
        s.frames(2);
        if drives {
            s.press("Test drive");
            assert!(s.drives());
        }
        s.v.open_track(other);
        s.frames(5);
        assert!(!s.drives() && s.v.builder.work.is_none() && !s.v.is_testing());
        assert!(!s.says("Fits here"), "{}", s.w.text);
        let now = s.v.playback.state().race.as_ref().map(|r| r.source);
        assert_eq!((now, s.v.selected), (Some(other), Some(other)));
        // What was built is there, and can be opened again.
        s.call("build.open", json!({ "track": "t1" }));
        s.frames(3);
        assert_eq!(s.blocks().len(), 2);
        assert!(s.says("Fits here"));
    }
}

/// Turned away from the road or raised, a block is loose. It is on the road again as soon as it is turned and as high as that goes on.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_loose_block_finds_the_road_again() {
    let mut s = Site::new(DESKTOP);
    s.press("Tight curve");
    let on = s.on_the_road();
    s.frame(vec![Event::PointerMoved(on)]);
    s.frames(1);
    let snaps = |s: &Site| s.work().seen.as_ref().map(|x| x.snaps);
    let goes = s.work().seen.as_ref().expect("a place").block;
    assert_eq!(snaps(&s), Some(true));
    // Until it does not go on, and then the mouse moves: it follows that, and is still loose.
    for _ in 0..4 {
        s.key(Key::R, Modifiers::NONE);
        if snaps(&s) == Some(false) {
            break;
        }
    }
    assert_eq!(snaps(&s), Some(false));
    let away = on + vec2(0.0, 26.0);
    s.frame(vec![Event::PointerMoved(away)]);
    s.frames(1);
    assert_eq!(snaps(&s), Some(false));
    // Turned on, it is back on the road, without the mouse being anywhere else.
    let mut turns = 0;
    while snaps(&s) == Some(false) {
        s.key(Key::R, Modifiers::NONE);
        s.frame(vec![Event::PointerMoved(away + vec2(0.0, 1.0))]);
        turns += 1;
        assert!(turns < 5, "never again");
    }
    // Up and down again, with the mouse moving between.
    s.frame(vec![Event::PointerMoved(on)]);
    s.key(Key::PageUp, Modifiers::NONE);
    assert_eq!(snaps(&s), Some(false));
    s.frame(vec![Event::PointerMoved(away)]);
    s.frames(1);
    assert_eq!(snaps(&s), Some(false), "up there no road goes on");
    s.key(Key::PageDown, Modifiers::NONE);
    s.frame(vec![Event::PointerMoved(on)]);
    s.frames(1);
    assert_eq!(snaps(&s), Some(true));
    assert_eq!(
        s.work().seen.as_ref().expect("a place").block.cell[1],
        goes.cell[1]
    );
}

/// On a track without an open road the block that somebody has picked stays, whatever they undo, and whatever they call the track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_was_picked_stays_in_the_hand() {
    let mut s = whole(DESKTOP);
    s.press("Put a checkpoint into the road");
    assert!(s.says("Click on a straight piece of road"), "{}", s.w.text);
    let c = s.blocks()[2].1.map(f32::from);
    let at = s.place([c[0] * 32.0, 1.0, c[2] * 32.0]);
    s.frame(vec![Event::PointerMoved(at)]);
    s.frames(1);
    let hand = s.work().hand;
    assert!(hand.is_some());
    s.call("build.set", json!({ "name": "Hill" }));
    s.frames(2);
    assert_eq!(s.work().hand, hand);
    let before = s.blocks();
    s.wait();
    s.click(at);
    s.frames(2);
    assert_ne!(s.blocks(), before);
    assert!(!s.says("The road is open here now."), "it goes through");
    s.key(Key::Z, Modifiers::COMMAND);
    s.frames(2);
    assert_eq!(s.blocks(), before);
    assert_eq!(
        s.work().hand.map(|h| h.id),
        hand.map(|h| h.id),
        "to be put elsewhere"
    );
    // Something that the road does not go through: that is said at once, where it was all right before.
    s.work_mut().hand = None;
    let curve = s.v.builder.names.iter().find(|n| n.name == "Tight curve");
    let curve = curve.expect("a curve").id;
    s.work_mut().pick(curve);
    s.frame(vec![Event::PointerMoved(at + vec2(1.0, 0.0))]);
    s.frames(1);
    s.wait();
    s.click(at + vec2(1.0, 0.0));
    s.frames(2);
    assert!(!s.work().ends.is_empty(), "{:?}", s.blocks());
    assert!(s.says("The road is open here now."), "{}", s.w.text);
}

impl Site {
    fn finger(&mut self, id: u64, phase: egui::TouchPhase, pos: egui::Pos2) {
        self.frame(vec![Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        }]);
    }
}

/// On a phone the test drive has the fields for the thumbs, and the way back is always there, not only in a pause.
#[test]
#[ignore = "needs TMDS_ROM and a graphics card"]
fn a_test_drive_with_two_thumbs() {
    use egui::TouchPhase::{End, Start};
    let gpu = crate::test_gpu::gpu("a_test_drive_with_two_thumbs");
    for size in [[390, 844], [844, 390]] {
        let mut s = Site::with(Window::new(gpu.as_ref(), size));
        for _ in 0..3 {
            s.v.builder.now += 1.0;
            s.v.put_it_down();
            s.frames(2);
        }
        s.tap_on("Test drive");
        s.until_step(-120);
        for said in ["Gas", "Brake", "Pause", "Restart", "Back to"] {
            assert!(s.w.find(said).is_some(), "{size:?}: {said}: {}", s.w.text);
        }
        for no in ["keyboard", "accelerate", "Esc", "Stop"] {
            assert!(!s.says(no), "{size:?}: {no}: {}", s.w.text);
        }
        let gas = s.w.find("Gas").expect("there").center();
        s.finger(1, Start, gas);
        s.until_step(60);
        // With the thumb still on the gas.
        let back = s.w.find("Back to").expect("there").center();
        s.finger(2, Start, back);
        s.finger(2, End, back);
        s.frames(3);
        assert!(!s.drives(), "{size:?}: {}", s.w.text);
        s.finger(1, End, gas);
        s.frames(3);
        assert_eq!(s.blocks().len(), 4, "and nothing was built by it");
        // In a pause it is there as well, and there is no other *Stop*.
        s.tap_on("Test drive");
        s.until_step(10);
        s.tap_on("Pause");
        s.frames(3);
        assert!(s.says("Resume") && !s.says("Stop"), "{}", s.w.text);
        s.tap_on("Back to");
        assert!(!s.drives() && s.says("Fits here"), "{size:?}: {}", s.w.text);
        assert_eq!(s.w.problems, Vec::<String>::new());
    }
}

/// While somebody builds, *Sound* is at hand, and its card says what there is to be heard. Escape closes it, and does nothing to the hand.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_sound_is_at_hand() {
    let mut s = Site::new(DESKTOP);
    s.press("Sound");
    s.frames(2);
    assert!(s.v.playback.state().stage.sound.on);
    let arrow = s.w.sound_arrow().expect("the arrow");
    s.click(arrow);
    s.frames(2);
    assert!(s.says("While you build you hear"), "{}", s.w.text);
    let hand = s.work().hand;
    s.key(Key::Escape, Modifiers::NONE);
    s.frames(2);
    assert!(!s.says("What you hear and see"), "{}", s.w.text);
    assert_eq!(s.work().hand, hand);
    // On a phone it is in the menu.
    let mut s = Site::new(PHONE);
    s.press("More");
    s.frames(2);
    assert!(s.w.find("Sound").is_some(), "{}", s.w.text);
}

/// Where too many blocks are near the car, a test drive stops. That place is marked in the builder. To get there takes six different blocks one after the
/// other, so here it is only said that it was so; that the simulation stops there is tested with it.
#[test]
#[ignore = "needs TMDS_ROM and a graphics card"]
fn where_a_test_drive_cannot_go_on() {
    let gpu = crate::test_gpu::gpu("where_a_test_drive_cannot_go_on");
    let mut s = Site::with(Window::new(gpu.as_ref(), DESKTOP));
    s.v.put_it_down();
    s.wait();
    s.press("Test drive");
    s.until_step(-100);
    s.v.builder.trial.as_mut().expect("a drive").refused_at = Some([256.0, 1.0, 512.0]);
    s.key(Key::Escape, Modifiers::NONE);
    s.frames(3);
    assert!(!s.drives());
    assert!(
        s.says("Too many blocks are close together here"),
        "{}",
        s.w.text
    );
    s.v.put_it_down();
    s.frames(3);
    assert!(!s.says("Too many blocks"), "until the next change");
}

/// The sign is at the block, and nowhere if that is out of sight.
#[test]
#[ignore = "needs TMDS_ROM and a graphics card"]
fn no_sign_where_no_block_is_seen() {
    let gpu = crate::test_gpu::gpu("no_sign_where_no_block_is_seen");
    let mut s = Site::with(Window::new(gpu.as_ref(), DESKTOP));
    s.wait();
    let green = |s: &Site| {
        let all = super::super::film_tests::read(
            gpu.as_ref().expect("a card"),
            s.w.shot.as_ref().expect("a picture"),
        );
        all.chunks(4)
            .filter(|p| p[0] == 90 && p[1] == 255 && p[2] == 130)
            .count()
    };
    assert!(green(&s) > 200, "{}", green(&s));
    s.work_mut().orbit.target = [620.0, 0.0, 40.0];
    s.work_mut().orbit.distance = 60.0;
    s.v.screen.render_needed = true;
    s.frames(3);
    assert_eq!(green(&s), 0);
}

/// The sound knows of a test drive, so that the editor's background goes on in it instead of the music; and it knows when that is over.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_sound_knows_of_the_test_drive() {
    let mut s = Site::new(DESKTOP);
    s.press("Sound");
    s.frames(2);
    assert!(!s.v.sound.is_test_drive());
    s.press("Test drive");
    s.frames(2);
    assert!(s.drives() && s.v.sound.is_test_drive());
    s.key(Key::Escape, Modifiers::NONE);
    s.frames(2);
    assert!(!s.drives() && !s.v.sound.is_test_drive());
    // Out of a test drive to a race: that has its music.
    s.press("Test drive");
    s.frames(2);
    let other = tmds_core::tracks::TrackSource::parse("sta/practice/1").expect("a race");
    s.v.open_track(other);
    s.frames(3);
    assert!(!s.v.sound.is_test_drive() && s.v.playback.has_race());
}

/// The original game has only so much memory. A track of too many kinds of blocks gets a quiet line, which goes with the reason for it; nobody is kept from
/// driving there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_that_is_too_much_for_the_original_game() {
    use tmds_core::build::{Block, Layout};
    let mut s = Site::new(DESKTOP);
    s.frames(2);
    assert!(!s.says(tmds_core::tracks::MEMORY_WARNING));
    // One of each kind, wherever there is room for it.
    let (all, env) = {
        let (w, env) = (s.work(), s.work().env());
        let rules = w.kit.rules();
        let mut layout: Layout = w.track.layout.clone();
        let mut all = Vec::new();
        for id in w.catalog().pieces.keys().copied() {
            let cells = rules.cells(&layout).expect("they stand there");
            let Ok((low, _)) = rules.rows(env, id) else {
                continue;
            };
            let places = (0..400u16).map(|i| Block {
                id,
                cell: [(i % 20) as u8, low, (i / 20) as u8],
                turn: 0,
                own: None,
            });
            let is_free = |b: &Block| rules.is_free(&layout, &cells, *b) == Ok(true);
            let found = places.into_iter().find(is_free);
            if let Some(b) = found.filter(|b| layout.put(*b).is_some()) {
                all.push(b);
            }
        }
        (all, env)
    };
    let name = |id| tmds_session::build::block_name(env, id);
    let one = |b: &Block| json!({ "block": name(b.id), "cell": b.cell, "rotation": b.turn });
    let blocks: Vec<_> = all.iter().map(one).collect();
    s.call("build.place", json!({ "blocks": blocks }));
    s.frames(3);
    assert!(
        s.says(tmds_core::tracks::MEMORY_WARNING),
        "{} blocks:\n{}",
        all.len(),
        s.w.text
    );
    let begun = std::time::Instant::now();
    let rom = std::rc::Rc::clone(s.v.rom.as_ref().expect("the game"));
    assert!(super::place::memory(s.work(), &rom).is_some());
    println!("{} blocks, worked out in {:?}", all.len(), begun.elapsed());
    s.press("Test drive");
    s.frames(2);
    assert!(s.drives());
    s.key(Key::Escape, Modifiers::NONE);
    s.frames(2);
    assert!(s.says(tmds_core::tracks::MEMORY_WARNING));
    s.call("edit.undo", json!({}));
    s.frames(3);
    assert!(!s.says(tmds_core::tracks::MEMORY_WARNING), "{}", s.w.text);
}

/// However many somebody has built, what comes below them can be reached.
#[test]
#[ignore = "needs TMDS_ROM"]
fn many_tracks_leave_room_for_those_of_a_save() {
    for size in [DESKTOP, PHONE] {
        let mut s = Site::new(size);
        for _ in 0..30 {
            s.call("build.new", json!({ "environment": "stadium" }));
        }
        s.call("build.close", json!({}));
        s.frames(3);
        if s.w.find("Add a save\u{2026}").is_none() && s.w.find("My track 3").is_none() {
            s.press("List");
            s.frames(3);
        }
        let row = s.w.find("My track 3").expect("a row").center();
        let button = |s: &Site| {
            s.w.find("Add a save\u{2026}")
                .is_some_and(|r| r.bottom() < size[1] as f32)
        };
        assert!(!button(&s), "too few for this test");
        for _ in 0..40 {
            s.frame(vec![
                Event::PointerMoved(row),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -120.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        s.frames(20);
        assert!(button(&s), "{size:?}:\n{}", s.w.text);
    }
}

/// Whoever has not driven a track to the finish has to do so in the game's own editor, which leaves less memory than a race does. With a time from here, in
/// one go, that is not needed; with another block it is needed again.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_that_is_too_much_for_the_games_editor() {
    use tmds_core::build::Block;
    const SAID: &str = "too much for the original game's editor: it can freeze in the test drive.";
    let mut s = whole(DESKTOP);
    assert!(!s.says(SAID));
    let env = s.work().env();
    // Other kinds beside the road, which stays as it is, until there are enough of them.
    // A checkpoint there would have to be driven through.
    let checkpoint = |n: &&super::names::Named| n.group != super::names::Group::Checkpoint;
    let ids = s.v.builder.names.iter().filter(checkpoint).map(|n| n.id);
    let mut ids: Vec<u8> = ids.collect();
    ids.sort_unstable();
    let road: Vec<u8> = s.blocks().iter().map(|b| b.1[0]).collect();

    for id in ids {
        if s.says(SAID) {
            break;
        }
        let found = {
            let w = s.work();
            let (rules, layout) = (w.kit.rules(), &w.track.layout);
            let cells = rules.cells(layout).expect("they stand there");
            let Ok((low, _)) = rules.rows(env, id) else {
                continue;
            };
            let mut places = (0..400u16).map(|i| Block {
                id,
                cell: [(i % 20) as u8, low, (i / 20) as u8],
                turn: 0,
                own: None,
            });
            let is_beside = |b: &Block| {
                let all = rules.footprint(env, *b).unwrap_or_default();
                all.iter()
                    .all(|c| road.iter().all(|x| x.abs_diff(c[0]) > 2))
            };
            let is_whole = |b: &Block| {
                let mut with = w.track.as_ref().clone();
                with.layout.put(*b).is_some() && w.kit.missing(&with).is_empty()
            };
            places.find(|b| {
                rules.is_free(layout, &cells, *b) == Ok(true) && is_beside(b) && is_whole(b)
            })
        };
        let Some(b) = found else { continue };
        let name = tmds_session::build::block_name(env, id);
        let block = json!({ "block": name, "cell": b.cell, "rotation": 0 });
        s.call("build.place", json!({ "blocks": [block] }));
        s.frames(2);
    }
    assert!(s.says(SAID), "{}", s.w.text);
    assert!(!s.says(tmds_core::tracks::MEMORY_WARNING));

    // To the finish with the gas held.
    let drive = |s: &mut Site, goes_back: bool| {
        s.press("Test drive");
        s.until_step(-120);
        s.down(Key::ArrowUp, true, false);
        if goes_back {
            // Farther than two seconds: going back to the start is a new drive.
            s.until_step(180);
            s.key(Key::B, Modifiers::NONE);
            s.down(Key::ArrowUp, false, false);
            s.down(Key::ArrowUp, true, false);
        }
        for _ in 0..5000 {
            if s.says("Drive again") {
                break;
            }
            s.frames(1);
        }
        assert!(s.says("Drive again"), "{}", s.w.text);
        s.down(Key::ArrowUp, false, false);
        s.key(Key::Escape, Modifiers::NONE);
        s.frames(2);
        assert!(s.says("best time"), "{}", s.w.text);
    };
    drive(&mut s, true);
    assert!(s.says("with going back") && s.says(SAID), "{}", s.w.text);
    drive(&mut s, false);
    assert!(!s.says(SAID), "{}", s.w.text);
    // Without one of its blocks it is another track, which nobody has driven; with it, it is this one again.
    let straight = s.blocks()[2];
    let at = json!({ "block": format!("sta/0x{:02x}", straight.0), "cell": straight.1 });
    s.call("build.remove", json!({ "blocks": [at] }));
    s.frames(2);
    assert!(s.says(SAID), "{}", s.w.text);
    s.call("edit.undo", json!({}));
    s.frames(2);
    assert!(!s.says(SAID), "{}", s.w.text);
}

/// What stands there is picked up by a second click, or by a button, goes along with the pointer, and is put down somewhere else in one step. Until then the
/// track has it.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_is_picked_up_and_moved() {
    let mut s = whole(DESKTOP);
    let before = s.blocks();
    let last = *before.last().expect("a finish");
    let on = |s: &Site, x: u8, z: u8| s.place([f32::from(x) * 32.0, 0.5, f32::from(z) * 32.0]);
    // By its upper edge: what is before it hides the rest.
    let grip = |s: &Site| {
        s.place([
            f32::from(last.1[0]) * 32.0,
            7.9,
            f32::from(last.1[2]) * 32.0,
        ])
    };
    let at = grip(&s);
    s.click(at);
    s.frames(2);
    assert!(s.says("Move") && s.says("Remove"), "{}", s.w.text);
    s.wait();
    s.click(at);
    s.frames(2);
    let moved = |s: &Site| s.work().hand.and_then(|h| h.from).map(|b| b.id);
    assert_eq!(moved(&s), Some(last.0));
    assert!(s.says("Esc: leave it where it was"), "{}", s.w.text);
    // It is seen where it was, once, and nothing would go for it.
    let seen = |s: &Site| {
        let seen = s.work().seen.as_ref().expect("somewhere");
        let gone = seen.result.as_ref().map(|r| r.1.len()).ok();
        ((seen.block.id, seen.block.cell, seen.block.turn), gone)
    };
    assert_eq!(seen(&s), (last, Some(0)));
    assert_eq!(s.work().without_the_moved().len(), before.len() - 1);
    // Along with the pointer.
    let (x, z) = (last.1[0] + 3, last.1[2] - 1);
    let there = on(&s, x, z);
    let by = there - on(&s, last.1[0], last.1[2]);
    s.frame(vec![Event::PointerMoved(at + by)]);
    s.frames(2);
    let ((id, cell, turn), gone) = seen(&s);
    assert_eq!((id, turn, gone), (last.0, last.2, Some(0)));
    assert_eq!(cell, [x, 0, z], "held where it was taken");
    assert_eq!(s.blocks(), before, "the track has it still");
    // Esc: it is where it was, and is chosen.
    s.key(Key::Escape, Modifiers::NONE);
    assert!(moved(&s).is_none() && s.blocks() == before);
    assert_eq!(s.work().chosen.map(|b| b.id), Some(last.0));
    // By the button, turned, and put there.
    s.press("Move");
    s.frames(1);
    s.key(Key::R, Modifiers::NONE);
    s.frame(vec![Event::PointerMoved(there)]);
    s.wait();
    let turned = seen(&s).0;
    assert_ne!(turned.2, last.2);
    s.click(there);
    s.frames(3);
    assert_eq!(s.blocks().len(), before.len());
    assert!(s.blocks().contains(&turned) && !s.blocks().contains(&last));
    // The hand is empty, and what was moved can be moved again.
    assert!(s.work().hand.is_none());
    assert_eq!(s.work().chosen.map(|b| b.cell), Some(turned.1));
    // One step.
    s.key(Key::Z, Modifiers::COMMAND);
    s.frames(2);
    assert_eq!(s.blocks(), before);

    // Put back where it was: nothing has happened, and there is no step.
    let can_undo = |s: &Site| s.w.host.shell().session().history().len();
    let steps = can_undo(&s);
    let at = grip(&s);
    s.wait();
    s.click(at);
    s.wait();
    s.click(at);
    s.wait();
    assert!(moved(&s).is_some());
    s.click(at);
    s.frames(3);
    assert!(moved(&s).is_none() && s.blocks() == before && can_undo(&s) == steps);
    // Over another block: that one goes, and it says so before. A checkpoint comes from there with undo.
    s.press("Move");
    s.frames(1);
    let second = before[2];
    let onto = on(&s, second.1[0], second.1[2]);
    s.frame(vec![Event::PointerMoved(onto)]);
    s.frames(2);
    assert_eq!(seen(&s).1, Some(1), "{}", s.w.text);
    // Del takes away what is moved.
    s.key(Key::Delete, Modifiers::NONE);
    s.frames(2);
    assert_eq!(s.blocks(), before[..before.len() - 1]);
    // Undone while something is in the hand that is not there then.
    s.call("edit.undo", json!({}));
    s.frames(2);
    s.click(at);
    s.wait();
    s.click(at);
    s.frames(1);
    assert!(moved(&s).is_some());
    s.call(
        "build.remove",
        json!({ "blocks": [{ "block": format!("sta/0x{:02x}", last.0), "cell": last.1 }] }),
    );
    s.frames(2);
    assert!(s.work().hand.is_none_or(|h| h.from.is_none()));
    assert_eq!(s.w.problems, Vec::<String>::new());
}

/// The same with a finger: tap, *Move*, tap where, *Put it here*.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_is_moved_with_a_finger() {
    let mut s = whole(PHONE);
    let before = s.blocks();
    let last = *before.last().expect("a finish");
    let on = |s: &Site, x: u8, z: u8| s.place([f32::from(x) * 32.0, 0.5, f32::from(z) * 32.0]);
    let at = s.place([
        f32::from(last.1[0]) * 32.0,
        7.9,
        f32::from(last.1[2]) * 32.0,
    ]);
    s.tap(at);
    s.frames(2);
    s.tap_on("Move");
    s.frames(2);
    for text in ["Put it here", "Turn", "Higher", "Put back"] {
        assert!(s.says(text), "{text}:\n{}", s.w.text);
    }
    let there = on(&s, last.1[0] + 1, last.1[2]);
    s.tap(there);
    s.wait();
    assert_eq!(s.blocks(), before, "a tap only says where");
    s.tap_on("Put it here");
    s.frames(3);
    let now = [last.1[0] + 1, 0, last.1[2]];
    assert!(
        s.blocks().contains(&(last.0, now, last.2)),
        "{:?}",
        s.blocks()
    );
    assert_eq!(s.blocks().len(), before.len());
}

/// From the builder onto the track as onto any other, where drives are kept; and back.
#[test]
#[ignore = "needs TMDS_ROM"]
fn race_it_and_back() {
    let mut s = whole(DESKTOP);
    // Another one that is laid out just like it.
    s.press("More");
    s.press("Make a copy");
    s.frames(3);
    let number = s.work().number;
    assert_eq!(number, 2);
    if !s.says("Race it") {
        s.press("More");
    }
    s.press("Race it");
    s.frames(3);
    assert!(s.v.builder.work.is_none() && s.v.playback.has_race());
    assert_eq!(s.v.shown_built(), Some(2), "this one, and not its twin");
    for text in ["Drive", "My track (copy)", "Built here", "Build on it"] {
        assert!(s.says(text), "{text}:\n{}", s.w.text);
    }
    s.press("Build on it");
    s.frames(3);
    assert_eq!(s.work().number, 2);
    // Without a start there is no race.
    let start = start(&s);
    let block = json!({ "block": format!("sta/0x{:02x}", start.0), "cell": start.1 });
    s.call("build.remove", json!({ "blocks": [block] }));
    s.frames(2);
    s.press("More");
    s.press("Race it");
    s.frames(3);
    assert!(s.v.builder.work.is_some() && !s.v.playback.has_race());
}

/// The card after a test drive leads to the race as well, where drives stay with their ghosts. The best time of the test drive is not lost by that, and nothing drives any more.
#[test]
#[ignore = "needs TMDS_ROM and a graphics card"]
fn from_the_test_drive_to_a_race() {
    let gpu = crate::test_gpu::gpu("from_the_test_drive_to_a_race");
    for size in [DESKTOP, PHONE] {
        let mut s = Site::with(Window::new(gpu.as_ref(), size));
        for _ in 0..3 {
            s.v.builder.now += 1.0;
            s.v.put_it_down();
            s.frames(2);
        }
        s.press("Show finish blocks");
        s.v.put_it_down();
        s.wait();
        let number = s.work().number;
        s.down(Key::Enter, true, false);
        s.down(Key::Enter, false, false);
        s.until_step(-120);
        assert!(!s.says("Race it"), "{}", s.w.text);
        s.down(Key::ArrowUp, true, false);
        for _ in 0..5000 {
            if s.says("Drive again") {
                break;
            }
            s.frames(1);
        }
        s.down(Key::ArrowUp, false, false);
        s.wait();
        let at = s.w.find("Race it").expect("the way to a race");
        assert!(at.right() < size[0] as f32 && at.bottom() < size[1] as f32);
        s.press("Race it");
        s.frames(5);
        assert!(!s.drives() && !s.v.is_testing() && s.v.builder.work.is_none());
        assert!(s.v.playback.has_race(), "{}", s.w.text);
        assert_eq!(s.v.shown_built(), Some(number));
        assert!(s.says("Drive") && !s.says("Fits here"), "{}", s.w.text);
        let has_best = {
            let state = s.v.playback.state();
            let kit = state.building.kit().expect("a game");
            let track = state.doc.built(number).expect("the track");
            let record = state.building.record(number).expect("its record");
            record.best(kit.fingerprint(track)).is_some()
        };
        assert!(has_best, "its best time stays with the track");
        // Going there once is once: back in the builder it stays open.
        s.call("build.open", json!({ "track": format!("t{number}") }));
        s.frames(5);
        assert_eq!(s.work().number, number);
        assert_eq!(s.w.problems, Vec::<String>::new());
    }
}

/// Beside a track of the game is the button that makes a copy of it, and the way back from there leads to that track.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_of_the_game_is_built_on() {
    for (name, title) in [
        ("ral/practice/1", "Copy of Rally A2"),
        ("des/practice/2", "Copy of Desert A3"),
        ("pla/easy/0", "Copy of Platform B1"),
        ("puz/easy/0", "Copy of Puzzle B1"),
    ] {
        let w = Window::new(None, DESKTOP);
        let mut s = Site { v: rom_view(&w), w };
        s.v.select(name).expect("a track");
        s.frames(3);
        let there =
            s.v.opened
                .as_ref()
                .expect("a track")
                .track
                .table
                .pieces
                .len();
        // A puzzle is not solved by that.
        s.press(match name.starts_with("puz/") {
            true => "Copy as a track of your own",
            false => "Build on this track",
        });
        s.frames(3);
        assert!(s.says(title), "{}", s.w.text);
        assert_eq!(s.blocks().len(), there, "{name}");
        // A click chooses a block and builds none, and nothing is said against what the game has built.
        assert_eq!(
            s.work().hand.is_none(),
            s.work().missing.is_empty(),
            "{name}"
        );
        assert!(!s.says("Many blocks are close together"), "{name}");
        let steps = s.w.host.shell().session().history().len();
        assert_eq!(steps, 0);
        s.press("< Tracks");
        s.frames(3);
        let open = s.v.selected.map(|t| t.name());
        assert_eq!(open.as_deref(), Some(name));
        assert_eq!(s.w.problems, Vec::<String>::new());
    }
}

/// Onto the chosen block, at once and without a countdown; it says that nothing counts, and nothing does. Back leads to the same place.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_test_drive_from_here() {
    let mut s = whole(DESKTOP);
    // The straight before the finish.
    let third = s.blocks()[3];
    let grip = s.place([
        f32::from(third.1[0]) * 32.0,
        0.5,
        f32::from(third.1[2]) * 32.0,
    ]);
    s.click(grip);
    s.frames(2);
    assert_eq!(s.work().chosen.map(|b| b.cell), Some(third.1));
    let now = |s: &Site| {
        let (w, o) = (s.work(), &s.work().orbit);
        let view = (o.yaw, o.pitch, o.distance, o.target);
        (s.blocks(), w.hand, w.chosen, w.changes, view)
    };
    let before = now(&s);
    s.press("Drive from here");
    for _ in 0..200 {
        s.frames(1);
        let state = s.v.playback.state();
        if state.drive.wheel().is_some_and(|w| w.has_begun()) {
            break;
        }
    }
    let at = |s: &Site| {
        let state = s.v.playback.state();
        let w = state.drive.wheel().expect("at the wheel");
        assert!(w.is_from_here() && w.is_test() && w.countdown().is_none());
        (w.position(), w.step_now())
    };
    let (p, step) = at(&s);
    let there = [f32::from(third.1[0]) * 32.0, f32::from(third.1[2]) * 32.0];
    assert!((p[0] - there[0]).hypot(p[2] - there[1]) < 4.0, "{p:?}");
    assert!((0..30).contains(&step), "{step}");
    let says = "Just a try from here. Nothing counts: checkpoints, the finish.";
    assert!(s.says(says), "{}", s.w.text);
    // Away from whoever looks at it, so towards the finish, and through it.
    s.down(Key::ArrowUp, true, false);
    s.until_step(600);
    let finish = f32::from(s.blocks()[4].1[2]) * 32.0;
    assert!(at(&s).0[2] < finish, "{:?}", at(&s));
    assert!(!s.says("Drive again") && !s.says("Finish!"), "{}", s.w.text);
    // Y leads back here, not to the start.
    s.key(Key::R, Modifiers::NONE);
    s.frames(2);
    let (p, _) = at(&s);
    assert!((p[2] - there[1]).abs() < 8.0, "{p:?}");
    s.down(Key::ArrowUp, false, false);
    s.key(Key::Escape, Modifiers::NONE);
    s.frames(2);
    assert!(!s.drives());
    assert_eq!(now(&s), before);
    assert!(!s.says("best time"), "{}", s.w.text);
    // By the keyboard, from what is in the middle of the picture; and with nothing there it says so.
    s.key(Key::Escape, Modifiers::NONE);
    s.work_mut().orbit.target = [
        f32::from(third.1[0]) * 32.0,
        1.0,
        f32::from(third.1[2]) * 32.0,
    ];
    s.frames(1);
    s.key(Key::Enter, Modifiers::SHIFT);
    s.frames(3);
    assert!(s.drives(), "{}", s.w.text);
    s.until_step(1);
    at(&s);
    s.key(Key::Escape, Modifiers::NONE);
    s.frames(2);
    s.work_mut().orbit.target = [620.0, 0.0, 40.0];
    s.work_mut().orbit.distance = 60.0;
    s.frames(1);
    s.key(Key::Enter, Modifiers::SHIFT);
    s.frames(3);
    assert!(!s.drives() && s.says("There is no block in the middle of the picture."));
    // From the start it is a drive like always.
    s.key(Key::Enter, Modifiers::NONE);
    s.until_step(-100);
    let state = s.v.playback.state();
    assert!(!state.drive.wheel().expect("at the wheel").is_from_here());
}

/// On every block with a road in the game's 123 tracks, looked at from all four sides: the car stands on the road of that block, or it is said that it can't.
#[test]
#[ignore = "needs TMDS_ROM"]
fn from_here_is_on_the_road() {
    use tmds_core::build::{Block, Fits};
    let s = Site::new(DESKTOP);
    let kit = std::sync::Arc::clone(&s.work().kit);
    let rom = std::rc::Rc::clone(s.v.rom.as_ref().expect("the game"));
    let (mut all, mut nowhere, mut longest) = (0, std::collections::BTreeMap::new(), 0.0f64);
    rom.with_views(|_, vfs| {
        let cars = tmds_core::cars::CarLibrary::from_vfs(vfs).expect("cars");
        for of in tmds_core::tracks::TrackSource::with_track_table() {
            let track = kit.library().load(vfs, &of, Default::default());
            let track = track.expect("a track");
            let env = track.table.environment;
            // Two puzzles have no start before somebody puts one there.
            let Ok(world) = tmds_sim::World::load(vfs, kit.library(), &cars, &track) else {
                continue;
            };
            if kit.fits(env).is_none() {
                let fits = Fits::from_game(kit.library(), vfs, env);
                kit.set_fits(fits.expect("the game's"));
            }
            for p in &track.table.pieces {
                let b = Block {
                    id: p.id,
                    cell: p.cell,
                    turn: p.rotation,
                    own: None,
                };
                for ahead in [[0.1, -1.0], [-0.1, 1.0], [1.0, 0.1], [-1.0, -0.1]] {
                    let begun = std::time::Instant::now();
                    let places = super::hand::from_here(&kit, env, b, ahead);
                    let has_road = places.iter().any(|(_, high)| high.is_some());
                    let place = super::hand::stands_there(&world, b, &places);
                    longest = longest.max(begun.elapsed().as_secs_f64());
                    if has_road {
                        all += 1;
                        if place.is_none() {
                            // In the middle is a hole, a pillar, or nothing at all.
                            let info = &kit.library().catalog.env(env).pieces[&b.id];
                            let name = info.name2.clone().unwrap_or_default();
                            let has_none = ["Hole", "Pillar", "WoodCorner"];
                            assert!(has_none.iter().any(|w| name.contains(w)), "{name}");
                            *nowhere.entry(name).or_insert(0) += 1;
                        }
                    }
                }
            }
        }
    })
    .expect("the game");
    let none: i32 = nowhere.values().sum();
    println!("{none} of {all} nowhere, the longest took {longest:.4} s: {nowhere:?}");
    assert!(all > 20_000 && none * 15 < all, "{none} of {all}");
}

/// A start and two straights, nothing in the hand, and the last straight picked up by two clicks without moving the mouse.
fn picked_up_on_open_road(size: [u32; 2]) -> (Site, (u8, [u8; 3], u8)) {
    let mut s = Site::new(size);
    for _ in 0..2 {
        s.v.put_it_down();
        s.wait();
    }
    s.key(Key::Escape, Modifiers::NONE);
    let last = *s.blocks().last().expect("a straight");
    let at = near_edge(&s, last.1);
    s.click(at);
    s.wait();
    assert_eq!(s.work().chosen.map(|b| b.cell), Some(last.1));
    s.click(at);
    s.frames(3);
    assert!(s.work().hand.is_some_and(|h| h.from.is_some()));
    (s, last)
}

/// On the block, and not on the arrow at its far end.
fn near_edge(s: &Site, cell: [u8; 3]) -> egui::Pos2 {
    s.place([
        f32::from(cell[0]) * 32.0 + 13.0,
        7.9,
        f32::from(cell[2]) * 32.0 + 5.0,
    ])
}

fn seen_block(s: &Site) -> Option<(u8, [u8; 3], u8)> {
    s.work()
        .seen
        .as_ref()
        .map(|s| (s.block.id, s.block.cell, s.block.turn))
}

/// Where the road is still open the picked-up block stays where it is as well, and does not go on from its own end.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_picked_up_block_stays_where_it_is() {
    let (mut s, last) = picked_up_on_open_road(DESKTOP);
    let before = s.blocks();
    assert_eq!(seen_block(&s), Some(last));
    // One click more puts it back there.
    s.wait();
    let at = near_edge(&s, last.1);
    s.click(at);
    s.frames(3);
    assert_eq!(s.blocks(), before, "no gap");
}

/// The next end is no matter for a block that is being moved: neither its height nor the camera changes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_next_end_leaves_a_moved_block_alone() {
    let (mut s, last) = picked_up_on_open_road(DESKTOP);
    s.key(Key::PageUp, Modifiers::NONE);
    s.frames(2);
    let raised = seen_block(&s);
    assert_eq!(raised.map(|b| b.1[1]), Some(last.1[1] + 1));
    let target = s.work().orbit.target;
    s.key(Key::N, Modifiers::NONE);
    s.frames(20);
    assert_eq!(seen_block(&s), raised);
    assert_eq!(s.work().orbit.target, target);
}

/// Ctrl+Z, and the button, with a picked-up block in the hand: that is let go, and the step before it stays.
#[test]
#[ignore = "needs TMDS_ROM"]
fn undo_lets_go_of_a_moved_block_first() {
    for by_key in [true, false] {
        let (mut s, last) = picked_up_on_open_road(DESKTOP);
        let before = s.blocks();
        let undo = |s: &mut Site| match by_key {
            true => s.key(Key::Z, Modifiers::COMMAND),
            false => s.press("Undo"),
        };
        undo(&mut s);
        s.frames(3);
        assert_eq!(s.blocks(), before);
        assert!(s.work().hand.is_none());
        assert_eq!(s.work().chosen.map(|b| b.cell), Some(last.1));
        undo(&mut s);
        s.frames(3);
        assert_eq!(s.blocks().len(), before.len() - 1, "the next one is a step");
    }
}

/// While one is being moved, another one of its kind can be taken from the list; the moved one is where it was.
#[test]
#[ignore = "needs TMDS_ROM"]
fn another_one_of_the_kind_that_is_moved() {
    let (mut s, last) = picked_up_on_open_road(DESKTOP);
    let before = s.blocks();
    s.wait();
    s.press("Straight");
    s.frames(3);
    let hand = s.work().hand.expect("a new one");
    assert_eq!((hand.id, hand.from), (last.0, None));
    assert_eq!(s.blocks(), before);
}

/// Whoever takes a block out of a finished road, away or to somewhere else, is told that it is open now, and the green arrow is there. A tree beside it is no
/// such block.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_road_that_was_opened_says_so() {
    const OPEN: &str = "The road is open here now.";
    for moves in [false, true] {
        let mut s = whole(DESKTOP);
        s.key(Key::Escape, Modifiers::NONE);
        let b = s.work().track.layout.get(2).expect("a straight");
        s.work_mut().chosen = Some(b);
        s.frames(1);
        if moves {
            s.press("Move");
            s.frames(1);
            s.work_mut().over = Some([3, 3]);
            s.work_mut().rests_at = None;
            s.frames(1);
            s.v.builder.now += 1.0;
            s.v.put_it_down();
        } else {
            s.press("Remove");
        }
        s.frames(3);
        assert!(s.says(OPEN), "{moves}: {}", s.w.text);
        assert!(!s.says("All it needs is there"));
        let end = s.work().end.expect("a green arrow");
        let near = |a: u8, b: u8| a.abs_diff(b) <= 1;
        assert!(
            near(end.cell[0], b.cell[0]) && near(end.cell[2], b.cell[2]),
            "{end:?}"
        );
        s.call("edit.undo", json!({}));
        s.frames(3);
        assert!(!s.says(OPEN), "{}", s.w.text);
    }
}

/// Two of the game's tracks have a block on the ground that the editor only lets stand above it. Picked up it stays there all the same.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_that_only_the_game_puts_there_stays() {
    for name in ["sta/medium/1", "pla/practice/0"] {
        let w = Window::new(None, DESKTOP);
        let mut s = Site { v: rom_view(&w), w };
        s.v.select(name).expect("a track");
        s.frames(3);
        s.press("Build on this track");
        s.frames(3);
        let w = s.work();
        let is_low = |b: &tmds_core::build::Block| {
            let rows = w.kit.rules().rows(w.env(), b.id);
            rows.is_ok_and(|(low, _)| b.cell[1] < low)
        };
        let b = w.track.layout.blocks().map(|(_, b)| b).find(is_low);
        let b = b.expect("the block");
        let before = s.blocks();
        s.work_mut().pick_up(b, None);
        s.frames(3);
        assert_eq!(seen_block(&s), Some((b.id, b.cell, b.turn)), "{name}");
        assert!(s.work().seen.as_ref().is_some_and(|s| s.result.is_ok()));
        // Not higher by going down.
        s.key(Key::PageDown, Modifiers::NONE);
        s.frames(2);
        assert_eq!(seen_block(&s).map(|b| b.1), Some(b.cell), "{name}");
        s.v.builder.now += 1.0;
        s.v.put_it_down();
        s.frames(3);
        assert_eq!(s.blocks(), before, "{name}");
    }
}

/// *Build on this track* once more opens the copy that nobody has changed yet. One that somebody has changed or named stays theirs, and there is a new one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn an_unchanged_copy_is_opened_again() {
    // This one has a copy with other laps than the track.
    for name in ["sta/practice/0", "ral/hard/1", "puz/easy/0"] {
        let w = Window::new(None, DESKTOP);
        let mut s = Site { v: rom_view(&w), w };
        s.v.select(name).expect("a track");
        s.frames(3);
        let copy = |s: &mut Site| {
            s.press(match name.starts_with("puz/") {
                true => "Copy as a track of your own",
                false => "Build on this track",
            });
            s.frames(3);
            let number = s.work().number;
            {
                // That of a puzzle, too, is a race, and solves nothing.
                let state = s.v.playback.state();
                let kit = state.building.kit().expect("the game");
                let record = state.building.record(number).expect("its record");
                let track = state.doc.built(number).expect("a track");
                let packed = kit.packed(track, record).expect("packs");
                let kind = packed.identity().expect("a layout").kind;
                assert_eq!(kind, tmds_core::tracks::TrackKind::Race);
            }
            assert!(s.says("Copy of "), "{}", s.w.text);
            number
        };
        let leave = |s: &mut Site| {
            s.press("< Tracks");
            s.frames(3);
        };
        assert_eq!(copy(&mut s), 1);
        leave(&mut s);
        assert_eq!(copy(&mut s), 1, "{name}: the same");
        let b = s.blocks()[1];
        let at =
            json!({ "block": tmds_session::build::block_name(s.work().env(), b.0), "cell": b.1 });
        s.call("build.remove", json!({ "blocks": [at] }));
        s.frames(2);
        leave(&mut s);
        assert_eq!(copy(&mut s), 2, "{name}: it was changed");
        s.call("build.set", json!({ "name": "Copy of Stadium A1 fast" }));
        s.frames(2);
        leave(&mut s);
        assert_eq!(copy(&mut s), 3, "{name}: it has a name");
    }
}

/// The line of a drive from the middle is there for everybody: also for whoever knows the keys, and with thumbs. It says what leads back.
#[test]
#[ignore = "needs TMDS_ROM"]
fn from_here_is_said_to_everybody() {
    for (knows, by_touch) in [(false, false), (true, false), (false, true)] {
        let mut s = whole(DESKTOP);
        let b = s.work().track.layout.get(2).expect("a straight");
        s.v.now_knows_keys(knows);
        if by_touch {
            let at = s.middle();
            s.tap(at);
        }
        s.key(Key::Escape, Modifiers::NONE);
        s.work_mut().chosen = Some(b);
        s.frames(1);
        s.press("Drive from here");
        s.until_step(5);
        let text = &s.w.text;
        assert!(
            text.contains("Nothing counts: checkpoints, the finish."),
            "{knows} {by_touch}: {text}"
        );
        let back = if by_touch {
            "Restart: back here"
        } else {
            "R: back here"
        };
        assert!(text.contains(back), "{text}");
        assert_eq!(text.contains("accelerate"), !knows && !by_touch, "{text}");
    }
}
