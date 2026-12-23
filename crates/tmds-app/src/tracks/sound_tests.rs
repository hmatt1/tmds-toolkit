//! The sound of the race through the real UI, on made-up ghosts, recordings and a made-up course: what the device is told, and when it is
//! silent. Nobody hears anything: the device only takes notes.

use std::cell::RefCell;
use std::rc::Rc;

use eframe::egui::{self, Event, Key, Modifiers};
use tmds_session::heard::Sound;
use tmds_session::{Effect, ForWhom, PlaybackSet, Preset};

use super::TracksView;
use super::camera::Mode;
use super::ghost_tests::view;
use crate::sounds::output::tests::{Fake, Told};
use crate::sounds::race::RaceSound;
use crate::test_ui::{Patience, Window};
use crate::viewers::SourceView as _;

/// The race's part of the view, as `ui` has it.
fn ui(v: &mut TracksView, ui: &mut egui::Ui) {
    if v.drive_ui(ui) {
        return;
    }
    v.screen.load(super::LOAD_BUDGET);
    v.ghost_frame(ui);
    let rect = ui.available_rect_before_wrap();
    v.viewport(ui);
    v.sound_over(ui, rect);
}

struct Hall {
    w: Window,
    v: TracksView,
    told: Rc<RefCell<Told>>,
}

impl Hall {
    fn new(size: [u32; 2]) -> Self {
        let w = Window::new(None, size);
        let mut v = view(&w);
        let told = Rc::new(RefCell::new(Told::default()));
        v.sound = RaceSound::made_up(Box::new(Fake(Rc::clone(&told))));
        let mut h = Self { w, v, told };
        h.frames(20);
        h
    }

    fn frame(&mut self, events: Vec<Event>) {
        let v = &mut self.v;
        self.w.frame(events, |u| ui(v, u));
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(Vec::new());
        }
    }

    /// Clicks on what says exactly this; the last one, if there are several.
    fn click(&mut self, text: &str) {
        let mut all = self.w.places.iter().rev();
        let at = all.find(|(t, _)| t.trim() == text).map(|(_, r)| r.center());
        let at = at.unwrap_or_else(|| panic!("no {text} to click on:\n{}", self.w.text));
        let v = &mut self.v;
        self.w.click_at(at, |u| ui(v, u));
    }

    fn key(&mut self, key: Key, pressed: bool) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
    }

    /// The steps that the device was told while so many frames went by.
    fn steps_in(&mut self, frames: usize) -> usize {
        let before = self.told.borrow().steps.len();
        self.frames(frames);
        self.told.borrow().steps.len() - before
    }

    fn started(&self, is: impl Fn(Sound) -> bool) -> usize {
        let told = self.told.borrow();
        let plays = told.steps.iter().flatten().filter(|h| is(h.sound));
        let plays: std::collections::HashSet<u32> = plays.map(|h| h.play).collect();
        plays.len()
    }
}

#[test]
fn sound_while_a_race_is_watched() {
    let mut h = Hall::new([1700, 800]);
    h.click("Play");
    assert_eq!(h.steps_in(10), 0, "off at first");
    assert_eq!(h.told.borrow().opened, 0, "and no device is touched");
    h.click("Sound off");
    assert!(h.told.borrow().is_open && !h.told.borrow().driving);
    let steps = h.steps_in(60);
    assert!((58..=61).contains(&steps), "one for each step: {steps}");
    let last = h.told.borrow().steps.last().cloned();
    assert!(!last.expect("steps").is_empty(), "an engine");

    // A pause, another speed, a jump.
    let silences = |h: &Hall| h.told.borrow().silences;
    let before = silences(&h);
    h.click("Pause");
    assert_eq!((h.steps_in(20), silences(&h)), (0, before + 1));
    h.click("Play");
    assert!(h.steps_in(5) > 0);
    h.click("2x");
    h.frames(2);
    assert_eq!((h.steps_in(5), silences(&h)), (0, before + 2));
    h.click("1x");
    h.frames(2);
    assert!(h.steps_in(5) > 0);
    h.v.playback.seek(20.0);
    h.frames(4);
    assert_eq!(silences(&h), before + 3);

    // The horn.
    assert_eq!(h.started(|s| matches!(s, Sound::Horn(_))), 0);
    h.click("Horn");
    h.frames(3);
    assert_eq!(h.started(|s| matches!(s, Sound::Horn(_))), 1);

    // Another view, and back.
    h.v.hide();
    assert!(!h.told.borrow().is_open);
    h.frames(3);
    assert!(h.told.borrow().is_open);
    // Switched off.
    h.click("Sound on");
    assert!(!h.told.borrow().is_open);
    assert_eq!(h.steps_in(10), 0);
    assert!(h.w.problems.is_empty(), "{:?}", h.w.problems);
}

/// The game is closed: its view goes, and with it the sound.
#[test]
fn a_closed_game_is_silent() {
    let mut h = Hall::new([1700, 800]);
    h.click("Sound off");
    h.click("Play");
    assert!(h.steps_in(5) > 0);
    let told = Rc::clone(&h.told);
    drop(h.v);
    assert!(!told.borrow().is_open);
}

#[test]
fn a_device_that_is_lost_is_replaced_once() {
    let mut h = Hall::new([1700, 800]);
    h.click("Sound off");
    h.click("Play");
    assert!(h.steps_in(5) > 0);
    h.told.borrow_mut().error = Some("The sound stopped: gone.".into());
    assert!(h.steps_in(5) > 0, "the next one");
    assert_eq!(h.told.borrow().opened, 2);
    h.click("Volume");
    assert!(!h.w.text.contains("gone"));
    // That one is gone as well, right away.
    h.told.borrow_mut().error = Some("The sound stopped: gone.".into());
    h.frames(3);
    assert!(
        h.w.text.contains("The sound stopped: gone."),
        "{}",
        h.w.text
    );
    // Also for whoever has not opened the card.
    h.click("Close");
    h.frames(2);
    assert!(h.w.text.contains("The sound stopped: gone."));
    h.click("Volume");
    h.frames(3);
    assert_eq!(h.steps_in(5), 0);
    // A browser that waits for a click is no fault.
    h.click("Sound on");
    h.frames(3);
    h.told.borrow_mut().waits_for = Some("Click anywhere.");
    h.click("Sound off");
    h.frames(2);
    let says = &h.w.text;
    assert!(
        says.contains("Click anywhere.") && !says.contains("try again"),
        "{says}"
    );
}

/// The card has everything in it, also on a phone, and none of its texts lies outside of it.
#[test]
fn the_card_works_in_small_windows_too() {
    for size in [[1700, 900], [390, 760]] {
        let mut h = Hall::new(size);
        h.click("Volume");
        h.frames(3);
        for said in [
            "As in the game",
            "Everything",
            "Quiet",
            "Engine",
            "worked out",
        ] {
            assert!(h.w.find(said).is_some(), "{size:?} {said}:\n{}", h.w.text);
        }
        assert!(h.w.text.contains("music is missing"), "{}", h.w.text);
        h.click("Quiet");
        h.frames(2);
        assert_eq!(h.v.playback.state().doc.preset(), Some(Preset::Quiet));
        h.click("Everything");
        h.frames(2);
        // Its first pair of buttons belongs to the first effect.
        let at = h.w.places.iter().find(|(t, _)| t.trim() == "Followed");
        let at = at.expect("a choice").1.center();
        let v = &mut h.v;
        h.w.click_at(at, |u| ui(v, u));
        h.frames(2);
        let whose = h.v.playback.state().doc.effect(Effect::Engine).whose;
        assert_eq!(whose, ForWhom::Followed);
        let window =
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
        let card = h.w.find("Close").expect("the way out");
        assert!(window.contains_rect(card), "{size:?}");
        h.click("Close");
        h.frames(2);
        assert!(!h.w.text.contains("As in the game"));
        assert!(h.w.problems.is_empty(), "{:?}", h.w.problems);
        // The horn is in the bar where there is room, else in the card.
        assert_eq!(
            h.w.text.lines().filter(|l| *l == "Horn").count(),
            usize::from(size[0] > 640)
        );
        // Its own button stays where it is when it is pressed.
        h.click("Volume");
        h.frames(3);
        let last = |h: &Hall, t: &str| h.w.places.iter().rfind(|(p, _)| p == t).map(|p| p.1.min);
        let before = last(&h, "Sound off").expect("the button");
        h.click("Sound off");
        h.frames(3);
        let after = last(&h, "Sound on").expect("the button");
        assert!(
            (before.y - after.y).abs() < 1.0,
            "{size:?}: {before} {after}"
        );
    }
}

/// 3, 2, 1, go: signs and beeps, if somebody wants them.
#[test]
fn a_race_can_begin_with_its_countdown() {
    let mut h = Hall::new([1700, 800]);
    h.click("Sound off");
    let has = |h: &Hall, t: &str| h.w.text.lines().any(|l| l.trim() == t);
    h.frames(2);
    assert!(!has(&h, "3"));
    h.v.playback.run(PlaybackSet {
        countdown: Some(true),
        ..PlaybackSet::of()
    });
    h.frames(2);
    assert!(has(&h, "3"), "{}", h.w.text);
    h.click("Play");
    let mut signs = Vec::new();
    for _ in 0..260 {
        h.frame(Vec::new());
        for sign in ["3", "2", "1", "Go!"] {
            if has(&h, sign) && signs.last() != Some(&sign) {
                signs.push(sign);
            }
        }
    }
    assert_eq!(signs, ["3", "2", "1", "Go!"]);
    assert!(!has(&h, "Go!"), "only for a moment");
    assert_eq!(h.started(|s| s == Sound::Beep), 3);
    assert_eq!(h.started(|s| s == Sound::Go), 1);
}

/// Whoever drives hears the own car, with less delay, from the first beep to the pause.
#[test]
fn sound_while_somebody_drives() {
    let mut h = Hall::new([1280, 800]);
    h.click("Sound off");
    h.click("Drive");
    let patience = Patience::new();
    while !h.w.text.contains("How to drive") {
        h.frame(Vec::new());
        patience.check("the keys");
    }
    h.key(Key::ArrowUp, true);
    let step = |h: &Hall| {
        let s = h.v.playback.state();
        s.drive
            .wheel()
            .filter(|w| w.has_begun())
            .map(|w| w.step_now())
    };
    while step(&h).is_none_or(|s| s < 60) {
        h.frame(Vec::new());
        patience.check("the start");
    }
    assert!(h.told.borrow().driving);
    assert_eq!(h.started(|s| s == Sound::Beep), 3);
    assert_eq!(h.started(|s| s == Sound::Go), 1);
    assert!(h.started(|s| matches!(s, Sound::Engine(..))) > 0);
    let steps = h.steps_in(60);
    assert!((58..=61).contains(&steps), "{steps}");
    // Its horn has a key.
    h.key(Key::H, true);
    h.key(Key::H, false);
    h.frames(3);
    assert_eq!(h.started(|s| matches!(s, Sound::Horn(_))), 1);
    // The card stops the car, and is not in its way when it goes on.
    h.click("Volume");
    h.frames(2);
    assert!(h.w.text.contains("My car"), "{}", h.w.text);
    assert_eq!(h.steps_in(5), 0);
    h.click("Close");
    h.key(Key::ArrowUp, false);
    h.key(Key::ArrowUp, true);
    h.frames(2);
    assert!(h.steps_in(10) > 5);
    assert!(h.w.problems.is_empty(), "{:?}", h.w.problems);
}

/// Seen from above the whole track, the ears are with the car: up there nothing would be heard.
#[test]
fn every_camera_hears_something() {
    for mode in [Mode::Overview, Mode::Follow, Mode::Above] {
        let mut h = Hall::new([1700, 800]);
        h.v.set_mode(mode);
        h.v.camera_chosen = true;
        h.click("Sound off");
        h.click("Play");
        h.frames(30);
        let told = h.told.borrow();
        let loudest = told.steps.iter().flatten().map(|s| s.volume).max();
        assert!(loudest > Some(30), "{mode:?}: {loudest:?}");
    }
}
