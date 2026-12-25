//! The sound of the race through the real UI, on made-up ghosts, recordings and a made-up course: what the device is told, and when it is
//! silent. Nobody hears anything: the device only takes notes.

use std::cell::RefCell;
use std::rc::Rc;

use eframe::egui::{self, Event, Key, Modifiers};
use tmds_core::pieces::Environment;
use tmds_session::heard::{BuildSound, Sound};
use tmds_session::{
    Effect, EffectChange, EffectsSet, ForWhom, PlaybackSet, Preset, SeenPreset, SoundSet,
};
use web_time::Duration;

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
        // The device goes on for as long as the picture is there.
        self.told.borrow_mut().run(1.0);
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

    /// Opens and closes the card, with the arrow beside the switch.
    fn card(&mut self) {
        let at = self.w.sound_arrow().expect("the arrow");
        let v = &mut self.v;
        self.w.click_at(at, |u| ui(v, u));
    }

    /// Another speed, out of the list.
    fn speed(&mut self, now: &str, to: &str) {
        self.click(now);
        self.click(to);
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
    h.click("Sound");
    assert!(h.told.borrow().is_open && !h.told.borrow().driving);
    let steps = h.steps_in(60);
    assert!((58..=61).contains(&steps), "one for each step: {steps}");
    let last = h.told.borrow().steps.last().cloned().expect("steps");
    let has = |is: fn(Sound) -> bool| last.iter().any(|h| is(h.sound));
    assert!(has(|s| matches!(s, Sound::Engine(..))), "an engine");
    assert!(has(|s| matches!(s, Sound::Music(_))), "and the music");

    // A pause, another speed, a jump.
    let silences = |h: &Hall| h.told.borrow().silences;
    let before = silences(&h);
    h.click("Pause");
    assert_eq!((h.steps_in(20), silences(&h)), (0, before + 1));
    h.click("Play");
    assert!(h.steps_in(5) > 0);
    h.speed("1x", "2x");
    h.frames(2);
    assert_eq!((h.steps_in(5), silences(&h)), (0, before + 2));
    h.speed("2x", "1x");
    h.frames(2);
    assert!(h.steps_in(5) > 0);
    h.v.playback.seek(20.0);
    h.frames(4);
    assert_eq!(silences(&h), before + 3);

    // The horn.
    assert_eq!(h.started(|s| matches!(s, Sound::Horn(_))), 0);
    h.card();
    h.frames(8);
    h.click("Sound the horn");
    h.click("Close");
    h.frames(3);
    assert_eq!(h.started(|s| matches!(s, Sound::Horn(_))), 1);

    // Another view, and back.
    h.v.hide();
    assert!(!h.told.borrow().is_open);
    h.frames(3);
    assert!(h.told.borrow().is_open);
    // Switched off.
    h.click("Sound");
    assert!(!h.told.borrow().is_open);
    assert_eq!(h.steps_in(10), 0);
    assert!(h.w.problems.is_empty(), "{:?}", h.w.problems);
}

/// The sound is on from the last visit: nothing is opened or said before somebody has clicked or pressed a key, wherever that was, and then it is
/// heard without another click.
#[test]
fn a_remembered_sound_waits_for_a_click() {
    let on = |h: &Hall| {
        let set = SoundSet {
            on: true.into(),
            ..SoundSet::of()
        };
        let mut s = h.w.host.shell().session();
        s.run(tmds_session::Caller::Start, set.into()).expect("on");
    };
    for key in [false, true] {
        let mut h = Hall::new([1700, 800]);
        on(&h);
        h.told.borrow_mut().waits_for = Some("Click anywhere.");
        // Somebody else lets it play, or it goes on from before.
        h.v.playback.play();
        assert_eq!(h.steps_in(20), 0);
        assert!(!h.told.borrow().is_open && h.told.borrow().opened == 0);
        assert!(!h.w.text.contains("Click anywhere."), "{}", h.w.text);
        // Moving the mouse is no click.
        h.frame(vec![Event::PointerMoved(egui::pos2(300.0, 300.0))]);
        assert_eq!(h.steps_in(5), 0);
        if key {
            h.key(Key::A, true);
            h.key(Key::A, false);
        } else {
            h.w.click_at(egui::pos2(850.0, 300.0), |u| ui(&mut h.v, u));
        }
        h.told.borrow_mut().waits_for = None;
        assert!(h.steps_in(20) > 10, "key: {key}");
        assert_eq!(h.told.borrow().opened, 1);
    }
}

/// The game is closed: its view goes, and with it the sound.
#[test]
fn a_closed_game_is_silent() {
    let mut h = Hall::new([1700, 800]);
    h.click("Sound");
    h.click("Play");
    assert!(h.steps_in(5) > 0);
    let told = Rc::clone(&h.told);
    drop(h.v);
    assert!(!told.borrow().is_open);
}

/// Headphones are pulled out and put back in: each time there is another device. Only when it does not end is it said, and tried no more.
#[test]
fn a_device_that_is_lost_is_replaced() {
    let mut h = Hall::new([1700, 800]);
    h.click("Sound");
    h.click("Play");
    assert!(h.steps_in(5) > 0);
    let lose = |h: &mut Hall| {
        h.told.borrow_mut().is_open = false;
        h.told.borrow_mut().error = Some("The sound stopped: gone.".into());
    };
    for n in 2..=4 {
        lose(&mut h);
        assert!(h.steps_in(5) > 0, "the next one");
        assert_eq!(h.told.borrow().opened, n);
    }
    // Between two devices there can be none for a moment.
    lose(&mut h);
    h.told.borrow_mut().fault = Some("No device.".into());
    h.v.sound.wait(Duration::from_secs(20));
    lose(&mut h);
    assert_eq!(h.steps_in(3), 0);
    assert!(!h.w.text.contains("No device."), "not yet");
    h.told.borrow_mut().fault = None;
    h.v.sound.wait(Duration::from_millis(600));
    assert!(h.steps_in(5) > 0, "there it is");
    h.card();
    assert!(!h.w.text.contains("gone"));
    // It does not end.
    for _ in 0..5 {
        lose(&mut h);
        h.frames(3);
    }
    let gone = "The sound stopped: gone.";
    assert!(h.w.text.contains(gone), "{}", h.w.text);
    // Also for whoever has not opened the card.
    h.click("Close");
    h.frames(2);
    assert!(h.w.text.contains(gone));
    h.card();
    h.frames(3);
    assert_eq!(h.steps_in(5), 0);
    // A browser that waits for a click is no fault.
    h.click("Sound");
    h.frames(3);
    h.told.borrow_mut().waits_for = Some("Click anywhere.");
    h.click("Sound");
    h.frames(2);
    let says = &h.w.text;
    assert!(
        says.contains("Click anywhere.") && !says.contains("try again"),
        "{says}"
    );
}

/// While nothing is heard for long the device is let go, and the next sound brings it back.
#[test]
fn a_long_pause_lets_the_device_go() {
    let mut h = Hall::new([1700, 800]);
    h.click("Sound");
    h.click("Play");
    h.frames(5);
    h.click("Pause");
    h.frames(3);
    assert!(h.told.borrow().is_open, "not at once");
    h.v.sound.wait(Duration::from_secs(9));
    h.frames(2);
    assert!(h.told.borrow().is_open);
    h.v.sound.wait(Duration::from_secs(2));
    h.frames(2);
    assert!(!h.told.borrow().is_open);
    h.frames(5);
    assert_eq!(h.told.borrow().opened, 1);
    h.click("Play");
    assert!(h.steps_in(5) > 0);
    assert_eq!(h.told.borrow().opened, 2);
}

/// From the race to the samples: whatever somebody presses, nothing jumps, and what was heard before a jump is over.
#[test]
fn nothing_clicks_when_somebody_jumps() {
    let mut h = Hall::new([1700, 800]);
    h.click("Sound");
    h.click("Play");
    h.frames(30);
    h.told.borrow_mut().samples.clear();
    for i in 0..12 {
        match i % 4 {
            0 => h.click("Restart"),
            1 => h.v.playback.seek(150.0 + i as f64),
            2 => {
                h.click("Pause");
                h.frames(3);
                h.click("Play");
            }
            _ => {
                h.speed("1x", "2x");
                h.speed("2x", "1x");
            }
        }
        h.frames(20 + i);
    }
    let told = h.told.borrow();
    let all = &told.samples;
    let loudest = all.iter().fold(0.0f32, |a, s| a.max(s.abs()));
    assert!(loudest > 0.02, "{loudest}");
    // Waves of 100 Hz, up to four times as high in pitch and a few at once, and a fade.
    let turn = std::f32::consts::TAU / Told::RATE as f32;
    let allowed = loudest * (100.0 * 4.0 * turn + 1.0 / (0.010 * Told::RATE as f32));
    let jump = |w: &[f32]| (w[1] - w[0]).abs();
    let roughest = all.windows(2).map(jump).fold(0.0, f32::max);
    assert!(roughest < allowed, "{roughest} of {allowed}");
}

/// Whoever wonders why nothing is heard is told, over the picture.
#[test]
fn silence_has_a_reason() {
    let mut h = Hall::new([1700, 800]);
    let speed = "There is sound only at 1x speed.";
    h.click("Play");
    h.speed("1x", "2x");
    h.frames(2);
    assert!(!h.w.text.contains(speed), "the sound is off");
    h.click("Sound");
    h.frames(2);
    assert!(h.w.text.contains(speed), "{}", h.w.text);
    h.speed("2x", "1x");
    h.frames(2);
    assert!(!h.w.text.contains(speed));
    let volume = |h: &mut Hall, volume: f64| {
        h.v.playback.run(SoundSet {
            volume: volume.into(),
            ..SoundSet::of()
        });
        h.frames(2);
    };
    volume(&mut h, 0.0);
    assert!(h.w.text.contains("The volume is at 0."));
    volume(&mut h, 0.5);
    assert!(!h.w.text.contains("The volume is at 0."));
    for e in Effect::ALL.into_iter().filter(|e| e.is_sound()) {
        let off = EffectChange {
            on: Some(false),
            ..EffectChange::default()
        };
        h.v.playback.run(EffectsSet::one(e, off));
    }
    h.frames(2);
    assert!(h.w.text.contains("Every sound is switched off."));
    h.click("Pause");
    h.frames(2);
    assert!(!h.w.text.contains("switched off"), "that is no wonder");
}

/// The card has everything in it, also on a phone, and none of its texts lies outside of it.
#[test]
fn the_card_works_in_small_windows_too() {
    // On a phone it scrolls. As high as this all of it is seen.
    for size in [[1700, 900], [390, 1400]] {
        let mut h = Hall::new(size);
        h.card();
        // It is higher than it is at first taken to be, and moves to the middle again.
        h.frames(8);
        for said in [
            "As in the game",
            "Everything",
            "Signals only",
            "Music",
            "Engine",
            "estimated",
            "Begin with the countdown",
        ] {
            assert!(h.w.find(said).is_some(), "{size:?} {said}:\n{}", h.w.text);
        }
        // What is seen has a side of its own, with its own presets.
        assert!(h.w.find("Tyre smoke").is_none());
        h.click("See");
        h.frames(8);
        for e in Effect::sights() {
            let title = e.title();
            assert!(h.w.find(title).is_some(), "{size:?} {title}:\n{}", h.w.text);
        }
        assert!(h.w.text.contains("the rest this app adds."), "{}", h.w.text);
        assert!(h.w.find("Engine").is_none() && h.w.find("partly ours").is_some());
        h.click("Nothing extra");
        h.frames(3);
        let now = |h: &Hall| h.v.playback.state().doc.seen_preset();
        assert_eq!(now(&h), Some(SeenPreset::Nothing));
        assert!(h.w.text.contains("in this app's own words"), "{}", h.w.text);
        h.click("As in the game");
        h.frames(3);
        assert_eq!(now(&h), Some(SeenPreset::AsInTheGame));
        h.click("Hear");
        h.frames(8);
        h.click("Signals only");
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
        assert!(!h.w.text.contains("horn"), "that is in the card");
        // Its own button stays where it is when it is pressed.
        h.card();
        h.frames(3);
        let last = |h: &Hall, t: &str| h.w.places.iter().rfind(|(p, _)| p == t).map(|p| p.1.min);
        let before = last(&h, "Sound").expect("the button");
        h.click("Sound");
        h.frames(3);
        let after = last(&h, "Sound").expect("the button");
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
    h.click("Sound");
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
    h.click("Sound");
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
    h.card();
    h.frames(2);
    assert!(h.w.text.contains("My car"), "{}", h.w.text);
    assert_eq!(h.steps_in(5), 0);
    // The device stays, however long they wait: the car can go on at any moment.
    let opened = h.told.borrow().opened;
    h.v.sound.wait(Duration::from_secs(60));
    h.frames(3);
    h.v.sound.wait(Duration::from_secs(60));
    h.frames(3);
    assert!(h.told.borrow().is_open);
    assert_eq!(h.told.borrow().opened, opened);
    // A beep tells how loud it will be, and only one, however long the slider rests.
    let before = h.started(|s| s == Sound::Beep);
    assert_eq!(before, 3);
    h.told.borrow_mut().steps.clear();
    h.v.playback.run(SoundSet {
        volume: 0.4.into(),
        ..SoundSet::of()
    });
    let patience = Patience::new();
    while h.told.borrow().steps.len() < 24 {
        h.frame(Vec::new());
        patience.check("the beep");
    }
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(h.steps_in(5), 0);
    assert_eq!(h.started(|s| s == Sound::Beep), 1);
    assert!((h.told.borrow().volume - 0.16).abs() < 1e-6);
    h.click("Close");
    h.key(Key::ArrowUp, false);
    h.key(Key::ArrowUp, true);
    h.frames(2);
    assert!(h.steps_in(10) > 5);
    assert!(h.w.problems.is_empty(), "{:?}", h.w.problems);
}

/// Whether music sounds in each hundredth of a second of these samples, once it has begun.
pub fn never_stops(samples: &[f32]) -> bool {
    let top = |s: &[f32]| s.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    let all = top(samples);
    let begun = samples.iter().position(|s| s.abs() > 0.9 * all);
    let samples = &samples[begun.unwrap_or(0)..];
    all > 0.01
        && samples
            .as_chunks::<480>()
            .0
            .iter()
            .all(|c| top(c) > 0.8 * all)
}

/// As in the game, the music does not stop for whoever goes back to a checkpoint or begins again, neither at the wheel nor while a race is watched.
#[test]
fn the_music_goes_on_when_somebody_begins_again() {
    let mut h = Hall::new([1280, 800]);
    h.v.playback.run(EffectsSet {
        preset: Some(Preset::Quiet),
        ..EffectsSet::of()
    });
    for (e, on) in [
        (Effect::Music, true),
        (Effect::CountdownBeeps, false),
        (Effect::Checkpoint, false),
    ] {
        let to = EffectChange {
            on: Some(on),
            ..EffectChange::default()
        };
        h.v.playback.run(EffectsSet::one(e, to));
    }
    h.click("Sound");
    h.click("Play");
    h.frames(30);
    h.click("Restart");
    h.frames(30);
    {
        let told = h.told.borrow();
        assert_eq!(told.silences, 0);
        assert!(never_stops(&told.samples), "watched");
    }
    h.click("Drive");
    let patience = Patience::new();
    while !h.w.text.contains("How to drive") {
        h.frame(Vec::new());
        patience.check("the keys");
    }
    h.key(Key::ArrowUp, true);
    let now = |h: &Hall| {
        let s = h.v.playback.state();
        let w = s.drive.wheel().filter(|w| w.has_begun());
        w.map(|w| (w.step_now(), w.kmh()))
    };
    while now(&h).is_none_or(|n| n.0 < 60) {
        h.frame(Vec::new());
        patience.check("the start");
    }
    let silences = h.told.borrow().silences;
    h.told.borrow_mut().samples.clear();
    h.frames(20);
    let before = now(&h).expect("drives").1;
    h.key(Key::Backspace, true);
    h.frames(3);
    let stands = now(&h).expect("drives").1;
    assert!(stands < before / 2, "it went back: {stands} after {before}");
    h.key(Key::Backspace, false);
    h.frames(20);
    h.key(Key::R, true);
    h.key(Key::R, false);
    h.frames(40);
    assert!(now(&h).expect("drives").0 < 0, "from the countdown");
    let told = h.told.borrow();
    assert_eq!(told.silences, silences);
    assert!(never_stops(&told.samples), "at the wheel");
}

/// Finish, R while the car still rolls, and that again and again: the music does not stop for a moment. Behind the finish it stands with the race, and the next
/// start has it again, once. So has whoever watches the drive then.
#[test]
fn the_music_goes_on_while_somebody_hunts() {
    let mut h = Hall::new([1280, 800]);
    h.only(Effect::Music);
    h.w.host.shell().session().store_finished(true);
    h.click("Sound");
    h.click("Drive");
    let patience = Patience::new();
    while !h.w.text.contains("How to drive") {
        h.frame(Vec::new());
        patience.check("the keys");
    }
    h.key(Key::ArrowUp, true);
    let wheel = |h: &Hall| {
        let s = h.v.playback.state();
        let w = s.drive.wheel().filter(|w| w.has_begun());
        w.map(|w| (w.finish_raw().is_some(), w.is_running()))
    };
    let until = |h: &mut Hall, want: (bool, bool), what: &str| {
        while wheel(h) != Some(want) {
            h.frame(Vec::new());
            patience.check(what);
        }
    };
    until(&mut h, (false, true), "the start");
    h.frames(20);
    h.told.borrow_mut().steps.clear();
    let silences = h.told.borrow().silences;
    for _ in 0..3 {
        until(&mut h, (true, true), "the finish");
        // The made-up piece itself begins anew in the middle of the race, with an edge.
        h.told.borrow_mut().samples.clear();
        h.frames(10);
        for _ in 0..3 {
            h.key(Key::R, true);
            h.key(Key::R, false);
            h.frames(5);
        }
        h.frames(40);
        assert_eq!(wheel(&h), Some((false, true)), "anew");
        assert!(never_stops(&h.told.borrow().samples), "again and again");
    }
    let once = |h: &Hall| {
        let told = h.told.borrow();
        let is_music =
            |s: &Vec<tmds_session::heard::Heard>| s.len() == 1 && s[0].sound == Sound::Music(ENV);
        !told.steps.is_empty() && told.steps.iter().all(is_music)
    };
    assert_eq!(h.told.borrow().silences, silences);
    assert!(once(&h));
    // The car has rolled out.
    until(&mut h, (true, false), "the end");
    h.frames(3);
    assert_eq!(h.told.borrow().silences, silences + 1);
    assert_eq!(h.steps_in(20), 0);
    h.key(Key::R, true);
    h.key(Key::R, false);
    assert!(h.steps_in(20) > 15, "it is there again");
    until(&mut h, (true, false), "the end");
    h.frames(40);
    h.click("Watch it");
    h.frames(20);
    assert!(!h.v.is_driving());
    // What the app does with the wish.
    h.click("Play");
    h.told.borrow_mut().samples.clear();
    h.told.borrow_mut().steps.clear();
    h.frames(60);
    assert!(once(&h) && never_stops(&h.told.borrow().samples));
}

const ENV: Environment = Environment::Stadium;
const BACKGROUND: Sound = Sound::Background(ENV);

impl Hall {
    /// Somebody builds for so many frames, while a sixtieth of a second goes by in each.
    fn build(&mut self, frames: usize) -> Duration {
        let mut next = Duration::MAX;
        for _ in 0..frames {
            self.v.sound.wait(Duration::from_micros(16_715));
            let v = &mut self.v;
            next = self.w.frame(Vec::new(), |ui| {
                v.builder_sound_turn(ui.ctx(), ENV);
            });
            self.told.borrow_mut().run(1.0);
        }
        next
    }

    /// Of the steps that the device was told, in how many this one is.
    fn steps_with(&self, sound: Sound) -> usize {
        let told = self.told.borrow();
        let is_in = |s: &&Vec<tmds_session::heard::Heard>| s.iter().any(|h| h.sound == sound);
        told.steps.iter().filter(is_in).count()
    }

    fn only(&mut self, e: Effect) {
        for other in Effect::sounds() {
            let to = EffectChange {
                on: Some(other == e),
                ..EffectChange::default()
            };
            self.v.playback.run(EffectsSet::one(other, to));
        }
    }
}

/// While somebody builds there is the background sound without a break, and a sound for what they do.
#[test]
fn building_can_be_heard() {
    let mut h = Hall::new([1280, 800]);
    h.v.sound.play(BuildSound::Place);
    assert_eq!(h.build(3), Duration::MAX, "off at first");
    assert_eq!(h.told.borrow().opened, 0);
    // The button is the race's here.
    h.frames(1);
    h.click("Sound");
    let next = h.build(120);
    assert!(next <= Duration::from_millis(33), "{next:?}");
    {
        let told = h.told.borrow();
        assert!(
            (118..150).contains(&told.steps.len()),
            "{}",
            told.steps.len()
        );
        assert!(
            told.steps
                .iter()
                .all(|s| s.len() == 1 && s[0].sound == BACKGROUND)
        );
        assert_eq!((told.opened, told.silences), (1, 0));
        assert!(never_stops(&told.samples), "it goes round without a gap");
    }
    assert_eq!(
        h.started(|s| matches!(s, Sound::Build(_))),
        0,
        "nothing of before"
    );

    // Each once, also the same one twice, and to its end: a tenth of a second here.
    for s in BuildSound::ALL {
        h.v.sound.play(s);
        h.build(4);
        h.v.sound.play(s);
        h.build(20);
        let started = h.started(|x| x == Sound::Build(s));
        assert_eq!(started, 2, "{s:?}");
        let steps = h.steps_with(Sound::Build(s));
        assert!((8..=16).contains(&steps), "{s:?}: {steps}");
        assert_eq!(h.steps_with(BACKGROUND), h.told.borrow().steps.len());
    }
    // However often somebody clicks.
    (0..100).for_each(|_| h.v.sound.play(BuildSound::Place));
    h.build(1);
    let most = h.told.borrow().steps.iter().map(Vec::len).max();
    assert_eq!(most, Some(9));
    h.build(20);

    // Nobody was there for a while: nothing of that comes afterwards.
    let before = h.told.borrow().steps.len();
    h.v.sound.wait(Duration::from_secs(60));
    h.build(1);
    assert!(h.told.borrow().steps.len() - before < 8);
    assert!(h.w.problems.is_empty(), "{:?}", h.w.problems);
}

/// The background sound goes with the switch for the music, and so it is off with "Signals only". What somebody does is heard all the same.
#[test]
fn building_without_the_background() {
    let mut h = Hall::new([1280, 800]);
    h.click("Sound");
    h.build(10);
    h.v.playback.run(EffectsSet {
        preset: Some(Preset::Quiet),
        ..EffectsSet::of()
    });
    h.told.borrow_mut().steps.clear();
    h.build(10);
    assert_eq!(h.told.borrow().steps.len(), 0);
    assert_eq!(h.told.borrow().silences, 1);
    h.v.sound.play(BuildSound::Rotate);
    h.build(20);
    assert_eq!(h.started(|s| s == Sound::Build(BuildSound::Rotate)), 1);
    assert_eq!(h.steps_with(BACKGROUND), 0);
    // The device goes, and comes back for the next one.
    h.v.sound.wait(Duration::from_secs(11));
    h.build(1);
    assert!(!h.told.borrow().is_open);
    h.v.sound.play(BuildSound::NotPossible);
    h.build(20);
    assert_eq!(h.told.borrow().opened, 2);
    assert_eq!(h.started(|s| s == Sound::Build(BuildSound::NotPossible)), 1);
    // Switched off all of it is silent, and nothing waits for the next time.
    h.v.playback.run(SoundSet {
        on: false.into(),
        ..SoundSet::of()
    });
    h.v.sound.play(BuildSound::Delete);
    h.build(3);
    assert!(!h.told.borrow().is_open);
    h.v.playback.run(SoundSet {
        on: true.into(),
        ..SoundSet::of()
    });
    h.build(10);
    assert_eq!(h.started(|s| s == Sound::Build(BuildSound::Delete)), 0);
}

/// From building to a test drive, through its pause, and back: the background sound does not stop for a moment, and there is no music. After that a race
/// has its music again.
#[test]
fn a_test_drive_has_the_background_sound() {
    let mut h = Hall::new([1280, 800]);
    h.only(Effect::Music);
    h.click("Sound");
    h.told.borrow_mut().steps.clear();
    h.told.borrow_mut().samples.clear();
    h.v.sound.over();
    h.build(30);
    let silences = h.told.borrow().silences;
    let opened = h.told.borrow().opened;
    h.v.sound.test_drive();
    // While the drive is on its way to its start, time goes by here as well.
    let frames = |h: &mut Hall, n: usize| {
        for _ in 0..n {
            h.v.sound.wait(Duration::from_micros(16_715));
            h.frame(Vec::new());
        }
    };
    frames(&mut h, 1);
    h.click("Drive");
    let patience = Patience::new();
    while !h.w.text.contains("How to drive") {
        frames(&mut h, 1);
        patience.check("the keys");
    }
    h.key(Key::ArrowUp, true);
    let step = |h: &Hall| {
        let s = h.v.playback.state();
        let w = s.drive.wheel().filter(|w| w.has_begun());
        w.map(|w| w.step_now())
    };
    while step(&h).is_none_or(|s| s < 30) {
        frames(&mut h, 1);
        patience.check("the start");
    }
    h.key(Key::P, true);
    h.key(Key::P, false);
    let at = step(&h);
    frames(&mut h, 60);
    assert_eq!(step(&h), at, "it is paused");
    h.build(30);
    {
        let told = h.told.borrow();
        assert_eq!((told.silences, told.opened), (silences, opened));
        assert!(
            told.steps
                .iter()
                .all(|s| s.len() == 1 && s[0].sound == BACKGROUND)
        );
        assert!(never_stops(&told.samples));
    }
    // It is over, and a race is only a race.
    h.v.sound.over();
    assert!(!h.told.borrow().is_open);
    h.told.borrow_mut().steps.clear();
    h.frames(1);
    h.v.playback.run(tmds_session::DriveResume {});
    h.frames(20);
    let all = h.told.borrow().steps.len();
    assert!(all > 5, "{all}");
    assert_eq!(h.steps_with(Sound::Music(ENV)), all);
}

/// Seen from above the whole track, the ears are with the car: up there nothing would be heard.
#[test]
fn every_camera_hears_something() {
    for mode in [Mode::Overview, Mode::Follow, Mode::Above] {
        let mut h = Hall::new([1700, 800]);
        h.v.set_mode(mode);
        h.v.camera_chosen = true;
        h.click("Sound");
        h.click("Play");
        h.frames(30);
        let told = h.told.borrow();
        let loudest = told.steps.iter().flatten().map(|s| s.volume).max();
        assert!(loudest > Some(30), "{mode:?}: {loudest:?}");
    }
}
