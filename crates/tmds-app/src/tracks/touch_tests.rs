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
        self.tap_at(at.center());
    }

    fn tap_at(&mut self, at: Pos2) {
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
        let mut layout = Layout::of(all);
        if self.v.playback.gas_by_itself.get() {
            layout.has_gas_by_itself(true);
        }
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
        assert!(!is_used(&p.w.ctx) && has_the_window(&p.w.ctx).is_none());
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
        assert!(p.w.find("Stop").is_none() && has_the_window(&p.w.ctx) == Some(false));
        let restart = p.w.find("Restart");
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
        // A bar comes with the card, and the buttons stay where they were.
        for said in ["Stop", "Restart", "Back 2 s", "Gas"] {
            assert!(p.w.find(said).is_some(), "{size:?}: {said}: {}", p.w.text);
        }
        for said in ["Keys", "Physics"] {
            assert!(p.w.find(said).is_none(), "{size:?}: {said}");
        }
        assert_eq!(p.w.find("Restart"), restart);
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
        // Watching again, and all of the driving is gone.
        assert!(
            p.w.find("Play").is_some() && p.w.find("Gas").is_none(),
            "{}",
            p.w.text
        );
        assert!(!p.v.is_driving() && has_the_window(&p.w.ctx).is_none());
    }
}

/// *Gas by itself*, from the start over the finish: the drive has the game's own buttons, so a ghost of it gives exactly this drive. And one can stand still,
/// which the brake alone does not allow, since it goes backwards then.
#[test]
fn a_whole_race_with_the_gas_by_itself() {
    const GAS: Buttons = Buttons::ACCELERATE;
    for size in [UPRIGHT, LYING] {
        let mut p = Phone::new(size);
        p.v.playback.gas_by_itself.set(true);
        p.drive();
        assert!(p.w.find("Gas").is_none(), "{}", p.w.text);
        let [left, right] = [false, true].map(|right| p.at(Part::Side { right }));
        let brake = p.at(Part::SideBrake { right: true });
        // Nobody has touched anything since *Drive*.
        p.wait("the way", |p| p.wheel(|w| w.kmh()) > 60);
        assert_eq!(p.held(), GAS);
        p.frame(vec![touch(2, TouchPhase::Start, left)]);
        assert_eq!(p.held(), GAS | Buttons::LEFT);
        p.frames(4);
        p.frame(vec![touch(3, TouchPhase::Start, right)]);
        assert_eq!(p.held(), Buttons::LEFT, "the second one lets go");
        p.frame(Vec::new());
        assert!(p.w.find("No gas").is_some());
        p.frame(vec![touch(2, TouchPhase::End, left)]);
        assert_eq!(p.held(), GAS | Buttons::RIGHT);
        p.frames(4);
        // Stands still, for as long as somebody likes.
        p.frame(vec![touch(3, TouchPhase::Move, brake)]);
        assert_eq!(p.held(), Buttons::BRAKE);
        p.wait("standing", |p| p.wheel(|w| w.kmh()) == 0);
        p.frame(vec![
            touch(3, TouchPhase::Move, right),
            touch(4, TouchPhase::Start, left),
        ]);
        p.frames(30);
        let there = p.wheel(Wheel::position);
        p.frames(120);
        let now = p.wheel(Wheel::position);
        let far = (0..3)
            .map(|k| (there[k] - now[k]).abs())
            .fold(0.0, f32::max);
        assert!(far < 0.5, "{size:?}: {far}");
        // A pause is not ended by a gas that nobody has pressed.
        p.frame(vec![
            touch(3, TouchPhase::End, right),
            touch(4, TouchPhase::End, left),
        ]);
        p.tap_a_button(Does::Pause);
        p.frames(30);
        assert_eq!(p.status(), Status::Paused);
        assert!(
            p.w.find("Steer or brake to go on.").is_some(),
            "{}",
            p.w.text
        );
        p.frame(vec![touch(5, TouchPhase::Start, left)]);
        p.frame(vec![touch(5, TouchPhase::End, left)]);
        assert_eq!((p.status(), p.held()), (Status::Driving, GAS));
        p.wait("the finish", |p| p.wheel(Wheel::finish_raw).is_some());
        p.frames(2);
        assert_eq!(p.held(), Buttons::NONE, "nothing is held behind the line");
        p.wait("the end", |p| p.wheel(Wheel::status) == Status::Over);
        p.frames(2);
        p.tap("Keep it");
        p.wait("the check", |p| {
            let s = p.v.playback.state();
            matches!(s.checks.get(&1), Some(c) if !matches!(c, Check::Checking(_)))
        });
        let check = p.v.playback.state().checks.get(&1).cloned();
        assert_eq!(check, Some(Check::Same), "{size:?}");
    }
}

/// A phone that is too slow for all pixels: the picture gets fewer, and the drive is the same to the last byte. Whoever wants all of them keeps them.
#[test]
fn a_slow_phone_drives_the_same() {
    let drive = |fewer: bool| {
        let mut p = Phone::new(UPRIGHT);
        p.v.playback.fewer_pixels.set(fewer);
        p.drive();
        let [gas, steer] = [Part::Gas, Part::Steer].map(|x| p.at(x));
        // 25 pictures a second.
        p.w.seconds = 0.04;
        p.frame(vec![touch(1, TouchPhase::Start, gas)]);
        let mut least = 1.0f32;
        let patience = Patience::new();
        while p.wheel(Wheel::step_now) <= 60 {
            p.frame(Vec::new());
            least = least.min(p.v.screen.fewer.share());
            patience.check("the race");
        }
        for right in [1.0, -1.0, -1.0, 1.0] {
            let side = steer + vec2(40.0 * right, 0.0);
            p.frame(vec![touch(2, TouchPhase::Start, side)]);
            p.frame(vec![touch(2, TouchPhase::End, side)]);
        }
        let patience = Patience::new();
        while p.wheel(Wheel::finish_raw).is_none() {
            p.frame(Vec::new());
            least = least.min(p.v.screen.fewer.share());
            patience.check("the finish");
        }
        p.frame(vec![touch(1, TouchPhase::End, gas)]);
        p.wait("the end", |p| p.wheel(Wheel::status) == Status::Over);
        p.frames(2);
        p.tap("Keep it");
        p.wait("the check", |p| {
            let s = p.v.playback.state();
            matches!(s.checks.get(&1), Some(Check::Same))
        });
        let shell = p.w.host.shell();
        let params = serde_json::json!({ "ghost": "g1", "to": "return" });
        let file = shell
            .session()
            .call(tmds_session::Caller::Person, "ghosts.export", params);
        (file.expect("a file"), least)
    };
    let ((slow, fewer), (all, not)) = (drive(true), drive(false));
    assert!(fewer < 1.0 && not == 1.0, "{fewer} {not}");
    assert_eq!(slow, all);
}

/// The session says how long nothing moves: a moment before that nothing has, and then there is one step.
#[test]
fn the_next_step_comes_when_it_is_said() {
    let mut p = Phone::new(UPRIGHT);
    p.drive();
    p.wait("some way", |p| p.wheel(Wheel::step_now) > 10);
    let shell = p.w.host.shell();
    let seen = shell.report();
    let mut session = shell.session();
    let step = |s: &tmds_session::Session| s.state().drive.wheel().map(Wheel::step_now);
    for _ in 0..100 {
        let before = step(&session).expect("somebody drives");
        let rest = session.rests().expect("it runs").as_secs_f64();
        assert!(rest > 0.0 && rest < 0.0168, "{rest}");
        session.advance((rest - 1e-6).max(0.0), seen);
        assert_eq!(step(&session), Some(before));
        session.advance(2e-6, seen);
        assert_eq!(step(&session), Some(before + 1));
    }
}

/// Keys and pads have a gas of their own, whatever is chosen for fingers.
#[test]
fn a_key_takes_the_gas_back() {
    let mut p = Phone::new(LYING);
    p.v.playback.gas_by_itself.set(true);
    p.drive();
    p.wait("some way", |p| p.wheel(Wheel::step_now) > 60);
    assert_eq!(p.held(), Buttons::ACCELERATE);
    let key = |pressed| Event::Key {
        key: egui::Key::ArrowLeft,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    p.frame(vec![key(true)]);
    p.frames(2);
    assert_eq!(p.held(), Buttons::LEFT);
    p.frame(vec![key(false)]);
    p.frames(2);
    assert_eq!(p.held(), Buttons::NONE);
}

impl Phone {
    /// Some way into the race, with a thumb (1) on the gas.
    fn on_the_way(size: [u32; 2]) -> Self {
        let mut p = Self::new(size);
        p.drive();
        p.frame(vec![touch(1, TouchPhase::Start, p.at(Part::Gas))]);
        p.wait("some way", |p| p.wheel(Wheel::step_now) > 200);
        p
    }

    fn tap_a_button(&mut self, d: Does) {
        let at = self.at(Part::Button(d));
        self.frame(vec![
            touch(5, TouchPhase::Start, at),
            touch(5, TouchPhase::End, at),
        ]);
    }

    fn status(&self) -> Status {
        self.wheel(Wheel::status)
    }
}

/// The system takes a finger away: it counts as lifted, and the race goes on.
#[test]
fn a_cancelled_finger_is_lifted() {
    let mut p = Phone::on_the_way(LYING);
    p.frame(vec![touch(1, TouchPhase::Cancel, p.at(Part::Gas))]);
    p.frames(3);
    assert_eq!((p.held(), p.status()), (Buttons::NONE, Status::Driving));
}

/// Another app comes to the front, and nobody ever tells what has become of the finger: nobody drives, and the race waits.
#[test]
fn a_finger_that_never_ends_does_not_hold_the_gas() {
    let mut p = Phone::on_the_way(LYING);
    p.w.unfocused = true;
    p.frames(3);
    assert_eq!((p.held(), p.status()), (Buttons::NONE, Status::Paused));
    let step = p.wheel(Wheel::step_now);
    p.frames(10);
    assert_eq!(p.wheel(Wheel::step_now), step);
    assert!(p.w.find("Resume").is_some(), "{}", p.w.text);
    // Back in the page, which has no focus before a finger is lifted. A thumb on the gas is enough, and it has another number now.
    p.frame(vec![touch(2, TouchPhase::Start, p.at(Part::Gas))]);
    assert_eq!(
        (p.held(), p.status()),
        (Buttons::ACCELERATE, Status::Driving)
    );
    p.frames(5);
    assert!(p.wheel(Wheel::step_now) > step);
    p.w.unfocused = false;
    p.frame(vec![touch(2, TouchPhase::End, p.at(Part::Gas))]);
    assert_eq!(p.held(), Buttons::NONE, "the first one has not come back");
}

/// Back, going on, restart, pause and resume, each by a tap, while a thumb stays on the gas.
#[test]
fn the_small_buttons() {
    let mut p = Phone::on_the_way(LYING);
    let step = p.wheel(Wheel::step_now);
    p.tap_a_button(Does::Back);
    assert!(p.wheel(Wheel::step_now) < step - 100);
    assert_eq!(p.status(), Status::Paused);
    // Another thumb on the steering lets it go on, and the gas has been held all the while.
    let left = p.at(Part::Steer) - vec2(40.0, 0.0);
    p.frame(vec![touch(3, TouchPhase::Start, left)]);
    p.frame(Vec::new());
    assert_eq!(p.held(), Buttons::ACCELERATE | Buttons::LEFT);
    assert_eq!(p.status(), Status::Driving);
    p.tap_a_button(Does::Restart);
    let step = p.wheel(Wheel::step_now);
    assert!((-61..-50).contains(&step), "the last second: {step}");
    // Both thumbs lie there: the gas counts for all three, the steering from the last one on.
    let (first, last) = p.wheel(|w| {
        let all = w.drive().buttons();
        (all[0], all[all.len() - 1])
    });
    assert_eq!(first, Buttons::ACCELERATE);
    assert_eq!(last, Buttons::ACCELERATE | Buttons::LEFT);
    p.frame(vec![touch(3, TouchPhase::End, left)]);
    p.frames(3);
    p.tap_a_button(Does::Pause);
    p.frames(2);
    assert_eq!(p.status(), Status::Paused);
    // In the same place.
    let resume = p.w.find("Resume").expect("it is there").center();
    assert!((resume - p.at(Part::Button(Does::Pause))).length() < 2.0);
    p.tap_a_button(Does::Pause);
    assert_eq!(p.status(), Status::Driving);
    // Also from a pause.
    p.wait("some way", |p| p.wheel(Wheel::step_now) > 30);
    p.tap_a_button(Does::Pause);
    p.frames(2);
    p.tap_a_button(Does::Restart);
    assert!((-61..-50).contains(&p.wheel(Wheel::step_now)));
    assert_eq!(p.status(), Status::Driving);
}

/// What the button says that opens it.
fn open_list(p: &Phone) -> String {
    let list = p.w.places.iter().find(|(t, _)| t.starts_with("Against: "));
    list.expect("the list").0.clone()
}

/// Whoever has no keys has no card with them: the switch for the short countdown is where the one for storing is, and in the window.
#[test]
fn a_thumb_chooses_the_countdown() {
    for size in [UPRIGHT, LYING] {
        let mut p = Phone::on_the_way(size);
        p.tap_a_button(Does::Pause);
        p.frame(vec![touch(1, TouchPhase::End, p.at(Part::Gas))]);
        p.frames(2);
        p.tap(&open_list(&p));
        p.frames(3);
        let switch = p.w.find("A short countdown after a restart");
        let switch = switch.unwrap_or_else(|| panic!("{size:?}: {}", p.w.text));
        assert!(switch.top() >= 0.0 && switch.bottom() <= size[1] as f32);
        p.tap_at(switch.center());
        p.frames(2);
        assert!(!p.v.playback.state().wants_short_countdown(), "{size:?}");
        // The list lies over the fields: nobody has meant those.
        assert_eq!((p.status(), p.held()), (Status::Paused, Buttons::NONE));
        for choice in ["Nobody", "Gold", "My best"] {
            if p.w
                .find("A new best is raced from the next start on.")
                .is_none()
            {
                p.tap(&open_list(&p));
                p.frames(2);
            }
            let all = p.w.places.iter();
            let mut all = all.filter(|(t, _)| t.starts_with(choice));
            let at = all.next().expect("in the list").1.center();
            let step = p.wheel(Wheel::step_now);
            p.tap_at(at);
            assert_eq!(p.wheel(Wheel::step_now), step, "{size:?}: {choice}");
            assert_eq!(p.status(), Status::Paused, "{size:?}: {choice}");
        }
        if p.w
            .find("A new best is raced from the next start on.")
            .is_some()
        {
            p.tap_at(pos2(size[0] as f32 / 2.0, 12.0));
            p.frames(2);
        }
        p.tap_a_button(Does::Restart);
        assert!(p.wheel(Wheel::step_now) < -170, "{size:?}");
    }
}

/// The card with the switch for the music opens for a thumb, also at the arrow's far edge, and does not switch the sound off by mistake.
#[test]
fn the_sound_card_is_within_reach() {
    for size in [[390, 844], [844, 390]] {
        let mut p = Phone::on_the_way(size);
        p.tap_a_button(Does::Pause);
        p.frame(vec![touch(1, TouchPhase::End, p.at(Part::Gas))]);
        p.frames(2);
        let sound = p.w.find("Sound").expect("the switch").center();
        // Half of the switch, and nearly all of the arrow.
        p.tap_at(sound + egui::vec2(28.0 + 1.0 + 40.0, 0.0));
        for said in ["What you hear and see", "Music", "Signals only"] {
            assert!(p.w.text.contains(said), "{said}: {}", p.w.text);
        }
        let is_on = p.v.playback.state().stage.sound.on;
        assert!(!is_on, "it was the arrow");
    }
}

/// *Stop* with a second finger, of which egui does not know: the first one is still on the gas. The card that comes then waits until both are lifted.
#[test]
fn stop_with_a_thumb_on_the_gas() {
    let mut p = Phone::on_the_way(UPRIGHT);
    p.tap_a_button(Does::Pause);
    p.frames(2);
    let stop = p.w.find("Stop").expect("the bar").center();
    p.frame(vec![touch(6, TouchPhase::Start, stop)]);
    p.frame(vec![touch(6, TouchPhase::End, stop)]);
    p.frames(2);
    assert!(
        p.w.find("Stopped before the finish").is_some(),
        "{}",
        p.w.text
    );
    p.tap("Keep it");
    assert!(
        p.v.is_driving(),
        "a finger was still down when the card came"
    );
    p.frame(vec![touch(1, TouchPhase::End, p.at(Part::Gas))]);
    p.tap("Keep it");
    assert!(!p.v.is_driving());
}

/// For a laptop whose screen can be touched. A finger that the system also calls a mouse does nothing twice.
#[test]
fn a_mouse_presses_the_small_buttons() {
    let mut p = Phone::on_the_way(LYING);
    let press = |p: &Phone, d| Event::PointerButton {
        pos: p.at(Part::Button(d)),
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    };
    let at = p.at(Part::Button(Does::Pause));
    p.frame(vec![
        touch(4, TouchPhase::Start, at),
        press(&p, Does::Pause),
    ]);
    assert_eq!(p.status(), Status::Paused);
    // As browsers do it: once more, after the finger.
    p.frame(vec![press(&p, Does::Pause)]);
    p.frame(vec![touch(4, TouchPhase::End, at)]);
    p.frame(vec![press(&p, Does::Pause)]);
    assert_eq!(p.status(), Status::Paused);
    p.frame(vec![touch(1, TouchPhase::End, p.at(Part::Gas))]);
    p.frames(70);
    p.frame(vec![press(&p, Does::Pause)]);
    assert_eq!(p.status(), Status::Driving);
}

/// Another app is over the page for a while, or the phone is turned: a thumb that has not been lifted holds nothing any more, and nothing is braked.
#[test]
fn turned_with_a_thumb_on_the_gas() {
    let mut p = Phone::on_the_way(LYING);
    let gas = p.at(Part::Gas);
    p.w.size = UPRIGHT;
    for by in 0..6 {
        let at = gas - vec2(0.0, 30.0 * by as f32);
        p.frame(vec![touch(1, TouchPhase::Move, at)]);
        assert_eq!(p.held(), Buttons::NONE, "{by}");
    }
    assert_eq!(p.status(), Status::Driving);
    p.frame(vec![touch(1, TouchPhase::End, gas)]);
    p.frame(vec![touch(2, TouchPhase::Start, p.at(Part::Gas))]);
    assert_eq!(p.held(), Buttons::ACCELERATE);
}

/// Whoever leaves with a finger on the screen is not waited for the next time.
#[test]
fn a_finger_is_not_down_for_ever() {
    let mut p = Phone::on_the_way(UPRIGHT);
    p.tap_a_button(Does::Pause);
    p.frames(2);
    // By a command, with the thumb still there. Nobody hears of its end.
    let stop = tmds_session::DriveStop::of();
    p.v.playback.studio.send(stop);
    p.frames(3);
    assert!(!p.v.is_driving());
    p.drive();
    p.tap_a_button(Does::Pause);
    p.frames(2);
    p.frame(vec![touch(
        8,
        TouchPhase::Start,
        p.w.find("Stop").expect("the bar").center(),
    )]);
    p.frame(vec![touch(8, TouchPhase::End, pos2(0.0, 0.0))]);
    p.frames(2);
    p.tap("Leave");
    assert!(!p.v.is_driving(), "{}", p.w.text);
}

/// Somebody stands after having driven: where a key would be named, the button is lit, and it is the way out.
#[test]
fn the_button_that_helps() {
    let mut p = Phone::on_the_way(UPRIGHT);
    let helps = |p: &Phone| p.v.driving.hint.is_there();
    assert!(!helps(&p));
    p.frame(vec![touch(1, TouchPhase::Move, p.at(Part::Brake))]);
    p.wait("standing", |p| p.wheel(|w| w.kmh()) == 0);
    p.frame(vec![touch(1, TouchPhase::End, p.at(Part::Brake))]);
    p.wait("the light", helps);
    p.tap_a_button(Does::Respawn);
    p.frames(2);
    assert!(!helps(&p));
}

/// Nothing can be drawn any more: that is said in the picture, and the race waits.
#[test]
fn the_graphics_card_is_lost() {
    let Some(gpu) = crate::test_gpu::gpu("the_graphics_card_is_lost") else {
        return;
    };
    let w = Window::new(Some(&gpu), LYING);
    let v = view(&w);
    let mut p = Phone { w, v };
    p.frames(20);
    p.drive();
    p.wait("some way", |p| p.wheel(Wheel::step_now) > 30);
    let words = "The graphics card has stopped";
    assert!(!p.w.text.contains(words));
    let health = &p.v.screen.gpu.as_ref().expect("a GPU").shared.health;
    health.simulate_loss();
    p.frames(3);
    assert!(p.w.text.contains(words), "{}", p.w.text);
    assert_eq!(p.status(), Status::Paused);
    assert!(p.w.find("Stop").is_some());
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
    assert!(p.w.find("Gas").is_none() && has_the_window(&p.w.ctx).is_none());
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
    assert!(p.w.find("Gas").is_none() && has_the_window(&p.w.ctx).is_none());
}

/// Behind the line, when the drive is stored by itself: the field where the thumb was on the gas drives again, and "Watch it" is where "Pause" was. Not at once.
#[test]
fn the_thumb_drives_again() {
    for size in [UPRIGHT, LYING] {
        let mut p = Phone::new(size);
        p.w.host.shell().session().store_finished(true);
        p.drive();
        let gas = p.at(Part::Gas);
        let pause = p.w.find("Pause").expect("there");
        p.frame(vec![touch(1, TouchPhase::Start, gas)]);
        p.wait("the finish", |p| p.wheel(Wheel::finish_raw).is_some());
        p.frame(vec![touch(1, TouchPhase::End, gas)]);
        // Whoever still means the gas has not asked for anything.
        for _ in 0..3 {
            p.frame(vec![touch(2, TouchPhase::Start, gas)]);
            p.frame(vec![touch(2, TouchPhase::End, gas)]);
        }
        assert!(p.wheel(Wheel::finish_raw).is_some(), "{size:?}");
        // Nor has a thumb that taps it once more a little later, or that is there when the second is over.
        p.frames(42);
        p.frame(vec![touch(5, TouchPhase::Start, gas)]);
        p.frame(vec![touch(5, TouchPhase::End, gas)]);
        p.frame(vec![touch(6, TouchPhase::Start, gas)]);
        p.frames(20);
        p.frame(vec![touch(6, TouchPhase::Move, gas + vec2(3.0, 3.0))]);
        assert!(p.w.find("Gas").is_none(), "it is the large one by now");
        p.frame(vec![touch(6, TouchPhase::End, gas)]);
        assert!(p.wheel(Wheel::finish_raw).is_some(), "{size:?}: not meant");
        let watch = p.w.find("Watch it").expect("there");
        let apart = (watch.center() - pause.center()).length();
        assert!(apart < 2.0, "{size:?}: {watch:?} {pause:?}");
        p.wait("the race is over", |p| {
            p.wheel(Wheel::status) == Status::Over
        });
        p.frames(40);
        assert!(p.w.find("Gas").is_none() && p.w.find("Pause").is_none());
        assert!(p.w.find("Keep it").is_none(), "nothing to be decided");
        // Both the small one and the large one.
        let restarts = p.w.places.iter().filter(|(t, _)| t == "Restart").count();
        assert_eq!(restarts, 2, "{}", p.w.text);
        p.frame(vec![touch(3, TouchPhase::Start, gas)]);
        p.frame(vec![touch(3, TouchPhase::End, gas)]);
        p.frames(3);
        assert!(p.wheel(Wheel::finish_raw).is_none() && p.wheel(Wheel::step_now) < 0);
        assert!(p.w.find("Gas").is_some() && p.w.find("Pause").is_some());
        // The next one need not wait until the car stands.
        p.frame(vec![touch(7, TouchPhase::Start, gas)]);
        p.wait("the finish", |p| p.wheel(Wheel::finish_raw).is_some());
        p.frame(vec![touch(7, TouchPhase::End, gas)]);
        p.frames(62);
        assert_eq!(p.wheel(Wheel::status), Status::Driving, "it still rolls");
        p.frame(vec![touch(8, TouchPhase::Start, gas)]);
        p.frame(vec![touch(8, TouchPhase::End, gas)]);
        p.frames(3);
        assert!(p.wheel(Wheel::finish_raw).is_none(), "{size:?}: anew");
        // And once more, to leave: "Stop" asks nothing.
        p.frame(vec![touch(4, TouchPhase::Start, gas)]);
        p.wait("the race is over", |p| {
            p.wheel(Wheel::status) == Status::Over
        });
        p.frame(vec![touch(4, TouchPhase::End, gas)]);
        p.frames(40);
        p.tap("Stop");
        p.frames(3);
        assert!(!p.v.is_driving(), "{size:?}");
    }
}

/// The button that helps is lit until the finish. Behind it *Restart* is what helps: nothing else is lit beside the large one, whatever was wrong before.
#[test]
fn nothing_is_lit_behind_the_finish() {
    let mut p = Phone::new(UPRIGHT);
    p.w.host.shell().session().store_finished(true);
    p.drive();
    let gas = p.at(Part::Gas);
    let checkpoint = p.at(Part::Button(Does::Respawn));
    let light = p.w.ctx.global_style().visuals.selection.bg_fill;
    let is_lit = |p: &Phone| {
        let mut there = p.w.grounds.iter();
        there.any(|(r, ground)| r.contains(checkpoint) && *ground == light)
    };
    p.frame(vec![touch(1, TouchPhase::Start, gas)]);
    p.wait("driving", |p| p.wheel(|w| w.kmh()) > 40);
    // As after a crash.
    p.v.driving.hint.is_there_now();
    p.frames(1);
    assert!(is_lit(&p), "underway");
    p.wait("the finish", |p| p.wheel(Wheel::finish_raw).is_some());
    p.v.driving.hint.is_there_now();
    p.frame(vec![touch(1, TouchPhase::End, gas)]);
    assert!(!is_lit(&p), "at the finish");
    p.wait("the race is over", |p| {
        p.wheel(Wheel::status) == Status::Over
    });
    p.frames(40);
    assert!(
        !is_lit(&p) && p.w.find("Gas").is_none(),
        "beside the large one"
    );
    // And not in the next try.
    p.frame(vec![touch(2, TouchPhase::Start, gas)]);
    p.frame(vec![touch(2, TouchPhase::End, gas)]);
    p.frames(3);
    assert!(!is_lit(&p) && p.w.find("Gas").is_some());
}
