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
    // The same time twice is one of them.
    finish(&mut s, 0);
    call(&mut s, "drive.step", json!({ "steps": -900 }));
    assert_eq!(held(&s), (Some(best), None));
    assert_eq!(s.state().unsaved(), ["your last drive"]);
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

/// Leaving one on purpose is a decision about that one only, and it can still be kept.
#[test]
fn what_is_left_on_purpose_replaces_nothing() {
    let mut s = session();
    let open = finish(&mut s, 0);
    let slow = finish(&mut s, 60);
    call(&mut s, "drive.stop", json!({}));
    assert_eq!(held(&s), (Some(slow), Some(open)));
    // The question calls it what the button does.
    let fastest = ["your fastest drive on Stadium A1"];
    assert_eq!(s.state().unsaved(), fastest);
    // The best drive of all is there, whoever waits.
    let mut s = session();
    let open = finish(&mut s, 60);
    let best = finish(&mut s, 0);
    call(&mut s, "drive.stop", json!({}));
    assert_eq!(held(&s), (Some(open), Some(best)));
    assert_eq!(s.state().unsaved(), ["your last drive"]);
    // It stays the best one after others, and of those the last one stays.
    let next = finish(&mut s, 90);
    call(&mut s, "drive.restart", json!({}));
    assert_eq!(held(&s), (Some(next), Some(best)));
    // One that is left is neither.
    finish(&mut s, 120);
    call(&mut s, "drive.stop", json!({}));
    assert_eq!(held(&s), (Some(next), Some(best)));
    assert_eq!(s.state().unsaved(), ["your last drive"]);
    call(&mut s, "drive.keep_last", json!({ "fastest": true }));
    let kept = s.state().doc.file(1).expect("kept").time_raw();
    assert_eq!((kept, held(&s)), (Some(best as u32), (Some(next), None)));
    // Alone it can still be kept, but nobody is asked about it.
    let mut s = session();
    let left = finish(&mut s, 0);
    call(&mut s, "drive.stop", json!({}));
    assert_eq!(
        (held(&s), s.state().has_unsaved()),
        ((Some(left), None), false)
    );
}
