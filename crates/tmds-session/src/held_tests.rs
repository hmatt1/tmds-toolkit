//! Which finished drives are held: of each track the last and the fastest. None that nobody has decided about goes without a word.

use serde_json::{Value as Json, json};
use tmds_core::tracks::TrackSource;

use crate::*;

const ME: Caller = Caller::Person;

fn call(s: &mut Session, name: &str, params: Json) -> Json {
    let r = s.call(ME, name, params);
    r.unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn on(s: &mut Session, track: &str) {
    let mut race = made_up::race();
    race.source = TrackSource::parse(track).expect("a race");
    s.open_race(Some(race));
}

fn session() -> Session {
    let mut s = Session::default();
    on(&mut s, "sta/practice/0");
    s
}

/// The person finishes, so many steps later than they could. The time.
fn finish(s: &mut Session, late: i32) -> i32 {
    if s.state().drive.wheel().is_none() {
        call(s, "drive.start", json!({}));
        for _ in 0..10 {
            s.advance(1.0 / 144.0, made_up::SEEN);
            s.start_jobs();
        }
        call(s, "drive.pause", json!({}));
    }
    call(s, "drive.restart", json!({}));
    call(s, "drive.hold", json!({ "accelerate": false }));
    call(s, "drive.step", json!({ "steps": 181 + late }));
    call(s, "drive.hold", json!({ "accelerate": true }));
    for _ in 0..200 {
        call(s, "drive.step", json!({ "steps": 50 }));
        if let Some(time) = s.state().drive.wheel().and_then(Wheel::finish_raw) {
            return time;
        }
    }
    panic!("never");
}

fn held(s: &Session) -> (Option<i32>, Option<i32>) {
    let (last, fastest) = s.state().held();
    let time = |d: Option<&LastDrive>| d.and_then(|d| d.time_raw);
    (time(last), time(fastest))
}

#[test]
fn the_last_and_the_fastest_are_held() {
    let mut s = session();
    let fast = finish(&mut s, 0);
    let middle = finish(&mut s, 60);
    assert_eq!(held(&s), (Some(fast), None));
    // The one at the wheel counts as the last already.
    let names = ["your last drive", "your fastest drive on Stadium A1"];
    assert_eq!(s.state().unsaved(), names);
    let slow = finish(&mut s, 120);
    assert!(fast < middle && middle < slow);
    assert_eq!(held(&s), (Some(middle), Some(fast)));
    // Whatever takes the next one away.
    call(&mut s, "physics.step", json!({ "steps": -900 }));
    call(&mut s, "drive.from_here", json!({}));
    assert_eq!(held(&s), (Some(slow), Some(fast)));
    assert_eq!(s.state().unsaved(), names);
    let is = call(&mut s, "drive.get", json!({}));
    assert_eq!(
        (
            &is["last"]["finish_time_raw"],
            &is["fastest"]["finish_time_raw"]
        ),
        (&json!(slow), &json!(fast))
    );
    // Each can be kept, and the other one stays.
    call(
        &mut s,
        "drive.keep_last",
        json!({ "fastest": true, "name": "Best" }),
    );
    assert_eq!(
        s.state().doc.file(1).expect("kept").time_raw(),
        Some(fast as u32)
    );
    assert_eq!(held(&s), (Some(slow), None));
    call(&mut s, "drive.keep_last", json!({ "name": "Last" }));
    assert_eq!(
        s.state().doc.file(2).expect("kept").time_raw(),
        Some(slow as u32)
    );
    assert_eq!(
        (held(&s), s.state().unsaved()),
        ((None, None), vec!["Best".into(), "Last".into()])
    );
    assert!(
        s.call(ME, "drive.keep_last", json!({ "fastest": true }))
            .is_err()
    );
}

/// A faster one makes the slower one before it no loss: it is neither.
#[test]
fn a_better_one_takes_both_places() {
    let mut s = session();
    finish(&mut s, 60);
    let best = finish(&mut s, 0);
    assert_eq!(s.state().unsaved(), ["your last drive"]);
    call(&mut s, "drive.restart", json!({}));
    assert_eq!(held(&s), (Some(best), None));
    // One that is only as fast does not.
    finish(&mut s, 0);
    call(&mut s, "drive.step", json!({ "steps": -900 }));
    assert_eq!(held(&s), (Some(best), Some(best)));
    assert_eq!(
        s.state().unsaved(),
        ["your last drive", "your fastest drive on Stadium A1"]
    );
}

/// Another track's drives take nobody's place, and are offered where they belong.
#[test]
fn each_track_has_its_own() {
    let mut s = session();
    let first = finish(&mut s, 30);
    on(&mut s, "sta/easy/2");
    let there = finish(&mut s, 0);
    call(&mut s, "drive.restart", json!({}));
    assert_eq!(held(&s), (Some(there), None));
    assert_eq!(
        s.state().unsaved(),
        ["your last drive", "your last drive on Stadium A1"]
    );
    on(&mut s, "sta/practice/0");
    assert_eq!(held(&s), (Some(first), None));
    call(&mut s, "drive.keep_last", json!({}));
    assert_eq!(
        s.state().doc.file(1).expect("kept").time_raw(),
        Some(first as u32)
    );
    assert_eq!(held(&s), (Some(there), None), "wherever it is");
    s.forget_drives();
    assert_eq!((held(&s), s.state().has_unsaved()), ((None, None), false));
}

/// The newest finish is always the last one, also if it was left on purpose, and the fastest stays beside it. Nobody is asked about one that was left.
#[test]
fn the_newest_is_the_last_also_after_leaving_it() {
    let mut s = session();
    let best = finish(&mut s, 0);
    let slow = finish(&mut s, 120);
    let middle = finish(&mut s, 60);
    assert!(best < middle && middle < slow);
    call(&mut s, "drive.stop", json!({}));
    assert_eq!(held(&s), (Some(middle), Some(best)));
    // The question calls it what the button does.
    let fastest = ["your fastest drive on Stadium A1"];
    assert_eq!(s.state().unsaved(), fastest);
    call(&mut s, "drive.keep_last", json!({}));
    let kept = s.state().doc.file(1).expect("kept").time_raw();
    assert_eq!((kept, held(&s)), (Some(middle as u32), (Some(best), None)));
    // The newest is the fastest as well: it is both.
    let mut s = session();
    finish(&mut s, 60);
    let best = finish(&mut s, 0);
    call(&mut s, "drive.stop", json!({}));
    assert_eq!(
        (held(&s), s.state().has_unsaved()),
        ((Some(best), None), false)
    );
    // It stays the fastest after others, whether those are left or not.
    let next = finish(&mut s, 90);
    call(&mut s, "drive.restart", json!({}));
    assert_eq!(held(&s), (Some(next), Some(best)));
    assert_eq!(s.state().unsaved(), ["your last drive"]);
    let left = finish(&mut s, 120);
    call(&mut s, "drive.stop", json!({}));
    assert_eq!(held(&s), (Some(left), Some(best)));
    assert!(!s.state().has_unsaved());
    call(&mut s, "drive.keep_last", json!({ "fastest": true }));
    let kept = s.state().doc.file(1).expect("kept").time_raw();
    assert_eq!((kept, held(&s)), (Some(best as u32), (Some(left), None)));
}

/// Only as fast as the best is not better: the earlier one stays the best, and both are held.
#[test]
fn of_two_as_fast_the_earlier_is_the_best() {
    let mut s = session();
    let best = finish(&mut s, 0);
    call(&mut s, "drive.restart", json!({}));
    let id = s.state().held().0.expect("held").id();
    finish(&mut s, 60);
    call(&mut s, "drive.restart", json!({}));
    assert_eq!(finish(&mut s, 0), best);
    call(&mut s, "drive.restart", json!({}));
    assert_eq!(held(&s), (Some(best), Some(best)));
    let (last, fastest) = s.state().held();
    assert_eq!(fastest.expect("held").id(), id);
    assert!(last.expect("held").id() > id);
}

/// Whoever does not want to hear of one any more has said nothing about a later one: none gets the number of one that is gone.
#[test]
fn no_two_held_drives_have_one_number() {
    let mut s = session();
    let mut before = 0;
    for late in [0, 60, 90, 60, 90, 60, 90, 60] {
        finish(&mut s, late);
        call(&mut s, "drive.restart", json!({}));
        let (last, _) = s.state().held();
        let id = last.expect("held").id();
        assert!(id > before, "{id} after {before}");
        before = id;
    }
    s.forget_drives();
    finish(&mut s, 0);
    call(&mut s, "drive.restart", json!({}));
    assert!(s.state().held().0.expect("held").id() > before);
}
