//! A race driven with two thumbs, through the real UI and a made-up clock, on a made-up course without a ROM. The places and the fingers alone are tested in
//! `crate::touch`, a real browser's touches in `tests/browser/touch.py`.

use eframe::egui::{self, Event, Pos2, TouchDeviceId, TouchId, TouchPhase, pos2, vec2};
use tmds_session::{Buttons, Check, Does, Status, Wheel};

use super::TracksView;
use super::ghost_tests::view;
use crate::test_ui::{Patience, Window};
use crate::touch::{Layout, Part, has_the_window, is_used};

const UPRIGHT: [u32; 2] = [390, 844];
const LYING: [u32; 2] = [844, 390];

struct Phone {
    w: Window,
    v: TracksView,
}

fn touch(id: u64, phase: TouchPhase, pos: Pos2) -> Event {
    Event::Touch {
        device_id: TouchDeviceId(0),
        id: TouchId(id),
        phase,
        pos,
        force: None,
    }
}

impl Phone {
    fn new(size: [u32; 2]) -> Self {
        let w = Window::new(None, size);
        let v = view(&w);
        let mut p = Self { w, v };
        p.frames(20);
        p
    }

    fn frame(&mut self, events: Vec<Event>) {
        let v = &mut self.v;
        self.w.frame(events, |ui| {
            if !v.drive_ui(ui) {
                v.screen.load(super::LOAD_BUDGET);
                v.ghost_frame(ui);
                v.viewport(ui);
            }
        });
    }

    fn frames(&mut self, n: usize) {
        (0..n).for_each(|_| self.frame(Vec::new()));
    }

    fn wait(&mut self, what: &str, is_so: impl Fn(&Self) -> bool) {
        let patience = Patience::new();
        while !is_so(self) {
            self.frame(Vec::new());
            patience.check(what);
        }
    }

    /// As a browser tells it: a touch, and a click made of it.
    fn tap(&mut self, text: &str) {
        let at = self.w.find(text);
        let at = at.unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text));
        let at = at.center();
        let click = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![click(true), touch(99, TouchPhase::Start, at)]);
        self.frame(vec![click(false), touch(99, TouchPhase::End, at)]);
        self.frame(vec![Event::PointerGone]);
        self.frames(2);
    }

    /// The middle of a field in this window. A panel has a margin of 8 points.
    fn at(&self, part: Part) -> Pos2 {
        let [w, h] = self.w.size.map(|v| v as f32);
        let all = egui::Rect::from_min_max(pos2(8.0, 8.0), pos2(w - 8.0, h - 8.0));
        let layout = Layout::of(all);
        let mut parts = layout.parts.iter();
        parts.find(|(p, _)| *p == part).expect("there").1.center()
    }

    fn wheel<T>(&self, f: impl Fn(&Wheel) -> T) -> T {
        let s = self.v.playback.state();
        f(s.drive.wheel().expect("somebody drives"))
    }

    fn held(&self) -> Buttons {
        self.wheel(Wheel::held)
    }

    fn drive(&mut self) {
        self.tap("Drive");
        self.wait("the start", |p| {
            let s = p.v.playback.state();
            s.drive.wheel().is_some_and(Wheel::has_begun)
        });
    }
}

/// From the button *Drive* over the finish to a ghost whose buttons give exactly this drive, with both thumbs.
#[test]
fn a_whole_race_with_two_thumbs() {
    for size in [UPRIGHT, LYING] {
        let mut p = Phone::new(size);
        assert!(!is_used(&p.w.ctx) && !has_the_window(&p.w.ctx));
        p.drive();
        // No list of keys, which a phone doesn't have, and no bar.
        assert!(!p.w.text.contains("How to drive"), "{}", p.w.text);
        for said in [
            "Gas",
            "Brake",
            "Pause",
            "Restart",
            "To the start",
            "Back 2 s",
            "Camera",
        ] {
            assert!(p.w.find(said).is_some(), "{size:?}: {said}: {}", p.w.text);
        }
        assert!(p.w.find("Stop").is_none() && has_the_window(&p.w.ctx));
        let [gas, brake, steer] = [Part::Gas, Part::Brake, Part::Steer].map(|x| p.at(x));
        let (left, right) = (steer - vec2(40.0, 0.0), steer + vec2(40.0, 0.0));

        p.frame(vec![touch(1, TouchPhase::Start, gas)]);
        assert_eq!(p.held(), Buttons::ACCELERATE);
        p.wait("the race", |p| p.wheel(Wheel::step_now) > 40);
        // The other thumb: left, over to right without being lifted, and up, a few times.
        for _ in 0..3 {
            p.frame(vec![touch(2, TouchPhase::Start, left)]);
            assert_eq!(p.held(), Buttons::ACCELERATE | Buttons::LEFT);
            p.frames(4);
            p.frame(vec![touch(2, TouchPhase::Move, right)]);
            assert_eq!(p.held(), Buttons::ACCELERATE | Buttons::RIGHT);
            p.frames(4);
            p.frame(vec![touch(2, TouchPhase::End, right)]);
            assert_eq!(p.held(), Buttons::ACCELERATE);
            p.frames(6);
        }
        p.frame(vec![touch(1, TouchPhase::Move, brake)]);
        assert_eq!(p.held(), Buttons::BRAKE);
        p.frames(3);
        p.frame(vec![touch(1, TouchPhase::Move, gas)]);
        p.wait("the finish", |p| p.wheel(Wheel::status) == Status::Over);
        p.frame(vec![touch(1, TouchPhase::End, gas)]);
        p.frames(2);
        // The bar is back with the card.
        assert!(p.w.find("Stop").is_some(), "{}", p.w.text);
        p.tap("Keep it");
        p.wait("the check", |p| {
            p.v.playback.state().checks.contains_key(&1)
        });
        p.wait("its end", |p| {
            !matches!(
                p.v.playback.state().checks.get(&1),
                Some(Check::Checking(_))
            )
        });
        let check = p.v.playback.state().checks.get(&1).cloned();
        assert_eq!(check, Some(Check::Same), "{size:?}");
        assert!(!has_the_window(&p.w.ctx) || !p.v.is_driving());
    }
}

/// Pause, a call that comes in, going on, back and restart.
#[test]
fn what_else_there_is_while_driving() {
    let mut p = Phone::new(LYING);
    p.drive();
    let gas = p.at(Part::Gas);
    p.frame(vec![touch(1, TouchPhase::Start, gas)]);
    p.wait("some way", |p| p.wheel(Wheel::step_now) > 200);
    // The system takes the finger away, and the page loses the focus: nobody drives, and the race waits.
    p.w.unfocused = true;
    p.frame(vec![touch(1, TouchPhase::Cancel, gas)]);
    p.frames(3);
    assert_eq!(
        (p.held(), p.wheel(Wheel::status)),
        (Buttons::NONE, Status::Paused)
    );
    let step = p.wheel(Wheel::step_now);
    p.frames(10);
    assert_eq!(p.wheel(Wheel::step_now), step);
    assert!(p.w.find("Stop").is_some(), "{}", p.w.text);
    // Back in the page, which has no focus before a finger is lifted. A thumb on the gas is enough.
    p.frame(vec![touch(2, TouchPhase::Start, gas)]);
    assert_eq!(
        (p.held(), p.wheel(Wheel::status)),
        (Buttons::ACCELERATE, Status::Driving)
    );
    p.frames(5);
    assert!(p.wheel(Wheel::step_now) > step);
    p.w.unfocused = false;

    let tap = |p: &mut Phone, d: Does| {
        let at = p.at(Part::Button(d));
        p.frame(vec![
            touch(5, TouchPhase::Start, at),
            touch(5, TouchPhase::End, at),
        ]);
    };
    let step = p.wheel(Wheel::step_now);
    tap(&mut p, Does::Back);
    assert!(p.wheel(Wheel::step_now) < step - 100);
    assert_eq!(p.wheel(Wheel::status), Status::Paused);
    // Another thumb on the steering lets it go on, and the gas has been held all the while.
    let left = p.at(Part::Steer) - vec2(40.0, 0.0);
    p.frame(vec![touch(3, TouchPhase::Start, left)]);
    p.frame(Vec::new());
    assert_eq!(p.held(), Buttons::ACCELERATE | Buttons::LEFT);
    assert_eq!(p.wheel(Wheel::status), Status::Driving);
    tap(&mut p, Does::Restart);
    assert!(p.wheel(Wheel::step_now) < -170, "from the countdown");
    p.frame(vec![touch(3, TouchPhase::End, left)]);
    p.frames(3);
    tap(&mut p, Does::Pause);
    assert_eq!(p.wheel(Wheel::status), Status::Paused);
}

/// Whoever has never touched sees nothing of it, and a key takes it away again.
#[test]
fn it_comes_with_a_finger_and_goes_with_a_key() {
    let mut p = Phone::new([1280, 800]);
    let key = |pressed| Event::Key {
        key: egui::Key::ArrowUp,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let at = p.w.find("Drive").expect("the button").center();
    let v = &mut p.v;
    p.w.click_at(at, |ui| {
        if !v.drive_ui(ui) {
            v.ghost_frame(ui);
            v.viewport(ui);
        }
    });
    p.wait("the keys", |p| p.w.text.contains("How to drive"));
    assert!(p.w.find("Gas").is_none() && !has_the_window(&p.w.ctx));
    p.frame(vec![key(true)]);
    p.wait("the race", |p| p.wheel(Wheel::step_now) > -100);
    assert!(p.w.find("Pause").is_some() && p.w.find("Gas").is_none());
    // A finger, anywhere on a screen that can be touched.
    let middle = pos2(640.0, 300.0);
    p.frame(vec![
        touch(1, TouchPhase::Start, middle),
        touch(1, TouchPhase::End, middle),
    ]);
    p.frames(2);
    assert!(p.w.find("Gas").is_some(), "{}", p.w.text);
    assert_eq!(p.held(), Buttons::ACCELERATE, "the key is still down");
    p.frame(vec![key(false)]);
    p.frame(vec![key(true)]);
    p.frames(2);
    assert!(p.w.find("Gas").is_none() && !has_the_window(&p.w.ctx));
}
