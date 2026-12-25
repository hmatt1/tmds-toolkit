//! Beginning again, through the real UI: R from anywhere, the short countdown with its switch, and which try it is.

use tmds_session::{Best, Retries, Score};

use super::*;

/// Behind a restart with the short countdown, a few pictures later.
const SHORT: std::ops::Range<i64> = -60..-50;

impl Hall {
    fn source(&self) -> tmds_core::tracks::TrackSource {
        let s = self.v.playback.state();
        s.race.as_ref().expect("a race").source
    }

    /// As if the host had said how many tries there were.
    fn has_tried(&mut self, before: i64) {
        let source = self.source();
        self.w
            .host
            .shell()
            .session()
            .set_tries_before(source, before);
    }

    /// Where a line is that begins so.
    fn line(&self, begins: &str) -> Option<eframe::egui::Rect> {
        let mut all = self.w.places.iter();
        all.find(|(t, _)| t.lines().any(|l| l.starts_with(begins)))
            .map(|(_, r)| *r)
    }

    fn is_driving(&self) -> bool {
        self.v.playback.state().drive.is_on()
    }

    fn leaves(&mut self) {
        self.click("Stop");
        self.frames(2);
        self.click("Leave");
        self.frames(3);
        assert!(!self.is_driving());
    }
}

/// While somebody watches a race, R begins a drive: with the whole countdown the first time on a track, and after that with its last second.
#[test]
fn it_begins_a_drive_while_somebody_watches() {
    let mut h = Hall::made_up();
    h.tap(Key::R);
    h.wait("the keys", |h| h.w.text.contains("How to drive"));
    h.down(Key::ArrowUp);
    h.wait("the start", Hall::has_begun);
    assert!(h.step() < -170, "the first time there is all of it");
    h.until(30);
    h.up(Key::ArrowUp);
    h.leaves();
    // While it plays as well. The gas that is held before there is a car counts for all of the countdown.
    h.tap(Key::Space);
    h.frames(5);
    assert!(h.v.playback.playing());
    h.frame(vec![key(Key::R, true), key(Key::ArrowUp, true)]);
    h.wait("the start", Hall::has_begun);
    h.frames(2);
    assert!(SHORT.contains(&h.step()), "{}", h.step());
    let first = h.wheel(|w| w.drive().buttons()[0]);
    assert_eq!(first, Buttons::ACCELERATE);
    assert!(h.wheel(|w| w.held()).has(Buttons::ACCELERATE));
    // The R that is still down restarts nothing.
    h.until(20);
    assert_eq!(h.wheel(|w| w.drive().attempts().len()), 1);
    h.up(Key::R);
    h.up(Key::ArrowUp);
    h.leaves();
    // The button has all of it.
    h.click("Drive");
    h.wait("the start", Hall::has_begun);
    assert!(h.step() < -170);
    h.leaves();
    // Another key can do it.
    h.call_person(
        "drive.set_keys",
        json!({ "does": "restart", "keys": ["T"] }),
    );
    h.tap(Key::R);
    h.frames(10);
    assert!(!h.is_driving());
    h.tap(Key::T);
    h.wait("the start", Hall::has_begun);
    h.no_problems();
}

/// Not while a text is typed, with a run open in the editor, while somebody chooses what is to be in a video, or for a key of the browser.
#[test]
fn it_does_not_begin_where_r_means_something_else() {
    let mut h = Hall::made_up();
    let mut text = String::new();
    let v = &mut h.v;
    for i in 0..6 {
        let typed = vec![key(Key::R, true), Event::Text("r".into())];
        let events = if i == 3 { typed } else { Vec::new() };
        h.w.frame(events, |u| {
            u.text_edit_singleline(&mut text).request_focus();
            ui(v, u);
        });
    }
    assert_eq!((text.as_str(), h.is_driving()), ("r", false));
    h.up(Key::R);
    h.frames(3);
    let mut e = key(Key::R, true);
    if let Event::Key { modifiers, .. } = &mut e {
        *modifiers = Modifiers::CTRL;
    }
    h.frame(vec![e]);
    h.up(Key::R);
    h.frames(5);
    assert!(!h.is_driving(), "Ctrl+R loads the page again");
    h.click("Save as video\u{2026}");
    assert!(h.v.has_film_card());
    h.tap(Key::R);
    h.frames(5);
    assert!(!h.is_driving());
    h.click("Save as video\u{2026}");
    assert!(!h.v.has_film_card());
    // With a list open, whatever is in it.
    h.click("1x");
    h.frames(2);
    assert!(eframe::egui::Popup::is_any_open(&h.w.ctx), "{}", h.w.text);
    h.tap(Key::R);
    h.frames(5);
    assert!(!h.is_driving());
    h.tap(Key::Escape);
    h.frames(2);
    // A run.
    h.drive();
    h.until(60);
    h.up(Key::ArrowUp);
    h.click("Stop");
    h.frames(2);
    h.click("Keep it");
    h.wait("the check", Hall::is_checked);
    h.call_person("runs.add", json!({ "of": "g1" }));
    h.frames(5);
    h.call_person("timeline.open", json!({ "ghost": "g2" }));
    h.frames(3);
    assert!(h.v.is_editing());
    h.tap(Key::R);
    h.frames(10);
    assert!(!h.is_driving());
    h.no_problems();
}

/// The switch is on the card with the keys, it counts at once for the key, the button and the pad, and it stays.
#[test]
fn the_countdown_can_be_whole() {
    const SWITCH: &str = "A short countdown after a restart";
    let mut h = Hall::made_up();
    h.drive();
    h.until(30);
    h.click("Keys");
    h.frames(2);
    h.click(SWITCH);
    assert!(!h.v.playback.state().wants_short_countdown());
    let whole = |h: &mut Hall, what: &str| {
        h.frames(2);
        assert!(h.step() < -170, "{what}: {}", h.step());
        h.until(20);
    };
    h.tap(Key::R);
    whole(&mut h, "the key");
    h.click("Restart");
    whole(&mut h, "the button");
    h.w.host.pads.made_up = Some(Pad::default());
    h.frames(2);
    h.w.host.pads.made_up = Some(Pad {
        right_shoulder: true,
        ..Pad::default()
    });
    whole(&mut h, "the pad");
    h.w.host.pads.made_up = None;
    h.frames(2);
    h.click("Keys");
    h.frames(2);
    h.click(SWITCH);
    h.tap(Key::R);
    h.frames(2);
    assert!(SHORT.contains(&h.step()));
    h.no_problems();
}

/// Beside the clock: which try, and what there is to beat. At a new start how far the last one has got, for a moment.
#[test]
fn it_says_which_try_it_is() {
    let mut h = Hall::made_up();
    h.v.playback.open(Some(made_up::laps_race()));
    h.drive();
    h.frames(2);
    assert!(h.line("Try").is_none(), "the host has not said yet");
    // The first one needs no number, and there is no try 0, whatever another window has forgotten.
    for before in [0, -3] {
        h.has_tried(before);
        h.frames(2);
        assert!(h.line("Try").is_none(), "{}", h.w.text);
    }
    h.has_tried(35);
    h.frames(2);
    h.says("Try 36");
    assert!(!h.w.text.contains("best"), "there is none");
    let passed = |h: &Hall| h.wheel(|w| w.drive().state().race.checkpoints_passed);
    h.wait("a checkpoint", |h| passed(h) > 0);
    let score = Score {
        time_raw: 17 * 4096 + 2376,
        retries: Retries::DontCount,
    };
    let best = Best { score, ghost: None };
    let source = h.source();
    h.w.host.shell().session().set_best(source, Some(best));
    h.tap(Key::R);
    h.frames(2);
    h.says("Try 36: to checkpoint 1 of 2\nTry 37 \u{b7} best 0:17.58");
    let at = h.line("Try 36").expect("there");
    assert!(at.left() < 30.0, "beside the clock: {at:?}");
    // It is above it, whatever the width, and in the window.
    for size in [[1000, 700], [390, 844], [844, 390], [1280, 800]] {
        h.w.size = size;
        h.frames(3);
        // In a narrow picture it is shorter.
        let at = h.line("Try 36").or(h.line("Checkpoint 1 of 2"));
        let at = at.expect("there");
        let clock = h.w.places.iter().find(|(t, _)| t.trim() == "0:00.00");
        let clock = clock.expect("the clock").1;
        assert!(
            at.bottom() <= clock.top() + 2.0,
            "{size:?} {at:?} {clock:?}"
        );
        assert!(at.left() >= 0.0 && at.right() <= size[0] as f32, "{size:?}");
        assert!(at.top() >= 0.0, "{size:?}");
        // Nothing moves up in the time that this takes.
        h.tap(Key::R);
        h.frames(1);
    }
    h.until(125);
    assert!(h.line("Try 36").is_none(), "{}", h.w.text);
    h.says("Try 37");
    // One that goes on from another drive is none.
    h.click("Stop");
    h.frames(2);
    h.click("Keep it");
    h.wait("the check", Hall::is_checked);
    let from = json!({ "ghost": "g1", "at": { "step": 30 } });
    h.call_person("drive.take_over", from);
    h.wait("the wheel", |h| {
        h.v.playback.state().drive.wheel().is_some()
    });
    h.frames(3);
    assert!(h.line("Try").is_none(), "{}", h.w.text);
    h.no_problems();
}

/// The quiet line about the keys is above it where it would lie over it.
#[test]
fn nothing_lies_over_the_tries() {
    let mut h = Hall::made_up();
    h.v.playback.open(Some(made_up::laps_race()));
    h.drive();
    h.has_tried(1233);
    // With a checkpoint it names two keys, and has no room beside the clock of a phone.
    h.wait("a checkpoint", |h| h.wheel(|w| w.last_split().is_some()));
    h.up(Key::ArrowUp);
    for size in [[1280, 800], [1000, 700], [390, 844], [844, 390]] {
        h.w.size = size;
        h.v.driving.hint.is_there_now();
        h.frame(Vec::new());
        h.v.driving.hint.is_there_now();
        h.frame(Vec::new());
        let hint = h.w.places.iter().find(|(t, _)| t.contains("R: restart"));
        let hint = hint.unwrap_or_else(|| panic!("{size:?}: {}", h.w.text)).1;
        let tries = h.line("Try 1234").expect("there");
        assert!(!hint.intersects(tries), "{size:?}: {hint:?} {tries:?}");
        assert!(size[0] != 390 || hint.bottom() <= tries.top());
    }
    h.no_problems();
}

/// How far the last one has got ends beside the car, at every width: whoever is about to start looks there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_line_leaves_the_car_free() {
    let mut h = rom_hall(None);
    h.select("sta/practice/0");
    h.drive();
    h.up(Key::ArrowUp);
    let finishes = crate::test_drive::to_the_line(&mut h.w.host.shell().session(), 1, 0);
    assert!(finishes);
    let score = h.wheel(|w| w.score()).expect("a finish");
    h.call_person("drive.stop", json!({ "keep": true }));
    h.wait("the check", Hall::is_checked);
    let (source, ghost) = (h.source(), Some(1));
    let best = Best { score, ghost };
    h.w.host.shell().session().set_best(source, Some(best));
    h.has_tried(1200);
    h.call_person("drive.start", json!({}));
    h.wait("the start", Hall::has_begun);
    // Behind the first checkpoint, a little later than the best.
    crate::test_drive::on_the_way(&mut h.w.host.shell().session(), 860);
    for (size, by_touch) in [
        ([1280, 800], false),
        ([1000, 700], false),
        ([390, 844], false),
        ([390, 844], true),
        ([844, 390], true),
    ] {
        h.w.size = size;
        crate::touch::set_used(&h.w.ctx, by_touch);
        h.call_person("drive.restart", json!({ "short": true }));
        h.call_person("drive.resume", json!({}));
        h.frames(6);
        let what = format!("{size:?}, by touch: {by_touch}");
        let line = h.line("Try 12").or(h.line("Checkpoint 1 of 2"));
        let line = line.unwrap_or_else(|| panic!("{what}: {}", h.w.text));
        assert!(
            h.w.text.contains("your best") || h.w.text.contains(" behind"),
            "{what}: {}",
            h.w.text
        );
        let id = h.v.view_id.expect("the picture");
        let picture = h.w.ctx.read_response(id).expect("there").rect;
        let camera = h.v.camera();
        // A box around the car: about 1.5 wide, 0.9 high and 2.6 long.
        let shown = h.wheel(|w| w.drive().state().race.shown);
        let at = |x: f32, y: f32, z: f32| -> [f32; 3] {
            std::array::from_fn(|k| {
                let raw = |v: [i32; 3]| v[k] as f32 / 4096.0;
                raw(shown.position)
                    + x * raw(shown.left)
                    + y * raw(shown.up)
                    + z * raw(shown.forward)
            })
        };
        let mut car = eframe::egui::Rect::NOTHING;
        for x in [-0.75, 0.75] {
            for y in [0.0, 0.9] {
                for z in [-1.3, 1.3] {
                    let corner = super::super::over::project(picture, &camera, at(x, y, z));
                    car.extend_with(
                        corner.unwrap_or_else(|| panic!("{what}: the car is in the picture")),
                    );
                }
            }
        }
        let ground = line.expand2(eframe::egui::vec2(8.0, 3.0));
        assert!(!ground.intersects(car), "{what}: {ground:?} {car:?}");
        assert!(picture.contains_rect(ground), "{what}: {ground:?}");
    }
    h.no_problems();
}
