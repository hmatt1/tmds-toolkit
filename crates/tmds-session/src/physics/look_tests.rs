//! Looking back into one's own drive never changes it: the picture and the lab show an earlier moment, and the drive waits at its end.

use serde_json::{Value as Json, json};
use tmds_sim::record::Phase;

use super::Who;
use crate::made_up::{self, SEEN};
use crate::*;

const ME: Caller = Caller::Person;
const FRAME: f64 = 1.0 / 144.0;

fn call(s: &mut Session, name: &str, params: Json) -> Json {
    let r = s.call(ME, name, params);
    r.unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn wheel(s: &Session) -> &Wheel {
    s.state().drive.wheel().expect("somebody drives")
}

fn until(s: &mut Session, there: impl Fn(&Wheel) -> bool) {
    for _ in 0..200_000 {
        if there(wheel(s)) {
            return;
        }
        s.advance(FRAME, SEEN);
    }
    panic!("never");
}

/// The person at the wheel, with the gas held, so far.
fn driving(there: impl Fn(&Wheel) -> bool) -> Session {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    call(&mut s, "drive.start", json!({}));
    for _ in 0..10 {
        s.advance(FRAME, SEEN);
        s.start_jobs();
    }
    s.press(Buttons::ACCELERATE);
    until(&mut s, there);
    s
}

/// Everything there is of the drive itself.
fn whole(s: &Session) -> (Vec<u8>, usize, tmds_sim::State) {
    let w = wheel(s);
    let file = crate::drive::file_of(w, Some(20_000)).expect("a file");
    (file, w.drive().progress().driven, *w.drive().state())
}

#[test]
fn looking_back_changes_nothing() {
    let mut s = driving(|w| w.step_now() >= 300);
    call(&mut s, "drive.pause", json!({}));
    let (was, end) = (whole(&s), wheel(&s).step_now());
    // What the picture showed at each moment, from the drive as it was then.
    let r = call(&mut s, "physics.step", json!({ "steps": -100 }));
    assert_eq!(r["step"], (end - 100) as f64);
    assert_eq!(r["waits_at_step"], end);
    let w = wheel(&s);
    assert_eq!((w.step_shown(), w.step_now()), (end - 100, end));
    assert_eq!(w.looks_back(), Some(100));
    assert!(whole(&s) == was);
    let there = w.drive().state_at(was.1 - 100).expect("a state");
    let place = there.race.shown.position.map(|v| v as f32 / 4096.0);
    assert_eq!(w.position(), place);
    assert_eq!(w.kmh(), {
        let seen = s.state().look_into().expect("a step");
        tmds_sim::math::kmh(seen.record().expect("exact").shown_speed)
    });
    // The ghosts are at that step, too, and so is the clock.
    assert_eq!(s.state().stage.transport.ticks(), (end - 100) as f64);
    assert_eq!(w.clock().to_string(), {
        let race = s.state().race_display(None).expect("it is on");
        tmds_core::tracks::HudTime::from_raw(race.clock.expect("runs")).to_string()
    });
    let now = call(&mut s, "drive.get", json!({}));
    assert_eq!(
        (&now["step"], &now["waits_at_step"]),
        (&json!(end - 100), &json!(end))
    );
    // Part by part, too, and only through what was driven.
    let r = call(&mut s, "physics.step_stages", json!({ "stages": -3 }));
    assert_eq!(
        (&r["stage"], &r["waits_at_step"]),
        (&json!("air"), &json!(end))
    );
    let r = call(&mut s, "physics.step_stages", json!({ "stages": 90_000 }));
    assert_eq!(
        (&r["step"], &r["stage"]),
        (&json!(end as f64), &json!("result"))
    );
    call(&mut s, "physics.step", json!({ "steps": 5 }));
    assert_eq!(
        (wheel(&s).step_shown(), wheel(&s).looks_back()),
        (end, None)
    );
    // Back to the first step there is.
    call(&mut s, "physics.step", json!({ "steps": -90_000 }));
    assert_eq!(wheel(&s).step_shown(), -180);
    assert_eq!(wheel(&s).countdown(), Some(3));
    assert!(s.state().look_into().is_ok());
    call(&mut s, "physics.step_stages", json!({ "stages": -90_000 }));
    assert_eq!(
        (wheel(&s).step_shown(), s.state().lab_phase()),
        (-180, Some(Phase::Input))
    );
    assert!(whole(&s) == was);
    // The closed lab shows the end again.
    call(&mut s, "physics.close", json!({}));
    assert_eq!(wheel(&s).step_shown(), end);
    assert!(whole(&s) == was);
}

/// The same drive, looked back into or not, goes on in the same way.
#[test]
fn the_drive_goes_on_from_its_end() {
    let go_on = |look: bool, key: bool| {
        let mut s = driving(|w| w.step_now() >= 250);
        call(&mut s, "drive.pause", json!({}));
        let end = wheel(&s).step_now();
        if look {
            call(&mut s, "physics.step", json!({ "steps": -77 }));
            call(&mut s, "physics.step_stages", json!({ "stages": -4 }));
        }
        if key {
            s.press(Buttons::LEFT);
        } else {
            call(&mut s, "drive.resume", json!({}));
        }
        assert_eq!(wheel(&s).step_shown(), end);
        s.advance(FRAME, SEEN);
        until(&mut s, |w| w.step_now() >= 320);
        assert_eq!(s.state().lab_phase(), None);
        (whole(&s), wheel(&s).position(), wheel(&s).looks().len())
    };
    for key in [false, true] {
        assert!(go_on(true, key) == go_on(false, key), "{key}");
    }
    // A program's exact steps count from the end as well.
    let mut s = driving(|w| w.step_now() >= 250);
    call(&mut s, "drive.pause", json!({}));
    let end = wheel(&s).step_now();
    call(&mut s, "physics.step", json!({ "steps": -50 }));
    let r = call(&mut s, "drive.step", json!({ "steps": 10 }));
    assert_eq!((&r["step"], &r["driven"]), (&json!(end + 10), &json!(10)));
}

/// The finish is there, and stays there.
#[test]
fn a_finished_drive_stays_whole() {
    let mut s = driving(|w| w.status() == Status::Over);
    let (was, time) = (whole(&s), wheel(&s).finish_raw());
    assert!(time.is_some() && s.state().last.is_none());
    for steps in [-1, -400, 200, -90_000] {
        call(&mut s, "physics.step", json!({ "steps": steps }));
        assert!(whole(&s) == was, "{steps}");
        assert_eq!(wheel(&s).finish_raw(), time);
        assert!(s.state().last.is_none(), "it is still at the wheel");
        assert_eq!(s.state().unsaved(), ["your last drive"]);
    }
    // Before the finish the picture knows nothing of it.
    assert_eq!(
        (wheel(&s).finish_shown(), wheel(&s).last_split()),
        (None, None)
    );
    assert_eq!(wheel(&s).status(), Status::Over);
    assert!(!wheel(&s).fades() && s.state().white() == 0);
    // Kept meanwhile, it is all of it.
    call(&mut s, "drive.stop", json!({ "keep": true }));
    let file = s.state().doc.file(1).expect("kept");
    assert_eq!(file.time_raw(), time.map(|t| t as u32));
}

/// The one button that cuts.
#[test]
fn only_from_here_cuts_and_a_finish_is_held() {
    let mut s = driving(|w| w.status() == Status::Over);
    let (_, driven, _) = whole(&s);
    let (time, end) = (wheel(&s).finish_raw(), wheel(&s).step_now());
    let e = s.call(ME, "drive.from_here", json!({}));
    assert_eq!(e.expect_err("the end").kind, Kind::NotNow);
    call(&mut s, "physics.step", json!({ "steps": -600 }));
    let there = *wheel(&s)
        .drive()
        .state_at(driven - 600)
        .as_ref()
        .expect("a state");
    call(&mut s, "drive.from_here", json!({}));
    let w = wheel(&s);
    assert_eq!((w.step_now(), w.step_shown()), (end - 600, end - 600));
    assert_eq!((w.finish_raw(), w.status()), (None, Status::Paused));
    assert_eq!(w.drive().state().car, there.car);
    let last = s.state().last.as_ref().expect("held");
    assert_eq!(last.time_raw, time);
    call(&mut s, "drive.resume", json!({}));
    until(&mut s, |w| w.step_now() > end - 590);
    call(&mut s, "drive.keep_last", json!({}));
    assert_eq!(
        s.state().doc.file(1).expect("kept").time_raw(),
        time.map(|t| t as u32)
    );
}

/// `drive.step` takes steps away, but not a finish.
#[test]
fn steps_that_are_taken_back_hold_a_finish() {
    let mut s = driving(|w| w.status() == Status::Over);
    let time = wheel(&s).finish_raw();
    // Only the run-out: the finish is still in it.
    call(&mut s, "drive.step", json!({ "steps": -3 }));
    assert!(s.state().last.is_none() && wheel(&s).finish_raw() == time);
    call(&mut s, "drive.step", json!({ "steps": -900 }));
    assert_eq!(wheel(&s).finish_raw(), None);
    assert_eq!(s.state().last.as_ref().expect("held").time_raw, time);
    // Time that goes by drives on, from the end as well.
    let end = wheel(&s).step_now();
    call(&mut s, "physics.step", json!({ "steps": -20 }));
    let r = call(&mut s, "playback.advance", json!({ "steps": 30 }));
    assert_eq!(r["step"], (end + 30) as f64);
    assert!(wheel(&s).looks_back().is_none());
}

#[test]
fn others_and_nobody_are_told() {
    let mut s = driving(|w| w.step_now() >= 20);
    for (name, params) in [
        ("physics.step", json!({ "steps": -1 })),
        ("physics.step_stages", json!({ "stages": -1 })),
        ("drive.from_here", json!({})),
    ] {
        let e = s.call(Caller::Connection(4), name, params);
        assert_eq!(e.expect_err("not theirs").kind, Kind::Busy, "{name}");
    }
    assert!(wheel(&s).is_running() && wheel(&s).looks_back().is_none());
    // Asking about a step moves nothing.
    let seen = s.state().look_into_step(Who::Driver, Some(3));
    assert_eq!(seen.expect("a step").step, 3);
    assert!(wheel(&s).is_running());
    // Without a drive it is the race that moves.
    call(&mut s, "drive.stop", json!({}));
    call(&mut s, "playback.seek", json!({ "at": { "step": 50 } }));
    let r = call(&mut s, "physics.step", json!({ "steps": -10 }));
    assert_eq!(r, json!({ "step": 40.0 }));
}
