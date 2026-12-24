//! Finished drives that are stored by themselves: every way out hands one over once, and all of them are held until they are written.

use std::sync::Arc;

use serde_json::{Value as Json, json};
use tmds_core::ghosts::Ghost;
use tmds_sim::ghost::{
    BY_HAND, Extra, FROM_ANOTHER, STEPPED, WAS_PAUSED, WENT_BACK, is_one_go, read_extra,
};

use crate::made_up::{self, SEEN};
use crate::*;

const ME: Caller = Caller::Person;
const SCRIPT: Caller = Caller::Connection(1);

fn call(s: &mut Session, name: &str, params: Json) -> Json {
    let r = s.call(ME, name, params.clone());
    r.unwrap_or_else(|e| panic!("{name} {params}: {e}"))
}

fn storing() -> Session {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    s.store_finished(true);
    s
}

fn turns(s: &mut Session, n: usize) {
    for _ in 0..n {
        s.advance(1.0 / 144.0, SEEN);
        s.start_jobs();
        while let Some(mut slice) = s.next_slice() {
            slice.go(|| true);
            s.give_back(slice);
        }
    }
}

fn finish_of(s: &Session) -> Option<i32> {
    s.state().drive.wheel().and_then(Wheel::finish_raw)
}

fn begin(s: &mut Session) {
    call(s, "drive.start", json!({}));
    turns(s, 10);
    call(s, "drive.pause", json!({}));
    call(s, "drive.restart", json!({}));
}

/// On to just behind the line: it still rolls.
fn over_the_line(s: &mut Session) -> i32 {
    call(s, "drive.resume", json!({}));
    made_up::on_to_the_line(s, i64::MIN) as i32
}

/// Another one, so many steps later than it could be.
fn finish(s: &mut Session, late: i32) -> i32 {
    if s.state().drive.wheel().is_none() {
        begin(s);
    }
    made_up::to_the_line(s, late.into()) as i32
}

/// On to this step with the gas held.
fn until(s: &mut Session, step: i64) {
    s.press(Buttons::ACCELERATE);
    for _ in 0..2000 {
        if s.state().drive.wheel().expect("somebody drives").step_now() >= step {
            return;
        }
        s.advance(1.0 / 60.0, SEEN);
    }
    panic!("never gets to {step}");
}

fn times(all: &[LastDrive]) -> Vec<i32> {
    all.iter().filter_map(|d| d.time_raw).collect()
}

/// What its file says of how it was driven.
fn driven(file: &[u8]) -> Option<u32> {
    let g = Ghost::decode(file).expect("a ghost");
    match read_extra(file, &g) {
        Extra::Good(b) => b.not_in_one_go(),
        _ => panic!("no buttons"),
    }
}

/// Each way out, at once behind the line and after it has rolled out, with a run at the wheel and without: one drive, once, whole, and no edit.
#[test]
fn every_way_out_stores_it_once() {
    type Way = fn(&mut Session);
    let ways: [(&str, Way); 12] = [
        ("restart", |s| drop(call(s, "drive.restart", json!({})))),
        ("back", |s| {
            drop(call(s, "drive.back", json!({ "steps": 300 })));
        }),
        ("steps back", |s| {
            drop(call(s, "drive.step", json!({ "steps": -300 })));
        }),
        ("the lab", |s| {
            call(s, "physics.step", json!({ "steps": -300 }));
            drop(call(s, "drive.from_here", json!({})));
        }),
        ("leave", |s| drop(call(s, "drive.stop", json!({})))),
        ("drive", |s| drop(call(s, "drive.start", json!({})))),
        ("take over", |s| {
            drop(call(
                s,
                "drive.take_over",
                json!({ "ghost": "g1", "at": { "step": 20 } }),
            ));
        }),
        ("a track", |s| s.open_race(Some(made_up::race()))),
        ("the game", Session::close_game),
        ("a hidden window", Session::hand_over),
        ("a program", |s| {
            // It may not take the wheel, but the person can hand it over by leaving.
            assert!(s.call(SCRIPT, "drive.start", json!({})).is_err());
            call(s, "drive.stop", json!({}));
            drop(s.call(SCRIPT, "drive.start", json!({})));
        }),
        ("nothing", |s| {
            call(s, "drive.resume", json!({}));
            for _ in 0..400 {
                s.advance(1.0 / 60.0, SEEN);
            }
        }),
    ];
    for with_run in [false, true] {
        for rolls_out in [false, true] {
            for (what, way) in &ways {
                let what = format!("{what}, run {with_run}, rolls out {rolls_out}");
                let mut s = storing();
                begin(&mut s);
                call(&mut s, "drive.hold", json!({ "accelerate": true }));
                call(&mut s, "drive.step", json!({ "steps": 300 }));
                call(&mut s, "drive.stop", json!({ "keep": true }));
                turns(&mut s, 5);
                if with_run {
                    call(&mut s, "runs.add", json!({ "of": "g1" }));
                    turns(&mut s, 5);
                    let from = json!({ "ghost": "g2", "at": { "step": 60 } });
                    call(&mut s, "drive.take_over", from);
                    turns(&mut s, 5);
                } else {
                    begin(&mut s);
                }
                let steps = s.history().len();
                let time = over_the_line(&mut s);
                if rolls_out {
                    call(&mut s, "drive.step", json!({ "steps": 200 }));
                    turns(&mut s, 1);
                }
                assert!(s.state().has_unsaved(), "{what}: it is only here");
                way(&mut s);
                turns(&mut s, 3);
                let all = s.take_finished();
                assert_eq!(times(&all), [time], "{what}");
                assert!(s.state().last.is_none(), "{what}: not offered as well");
                // With the game its steps are gone.
                let is_open = s.state().race.is_some();
                assert_eq!(
                    s.history().len(),
                    if is_open { steps } else { 0 },
                    "{what}: no step"
                );
                // Whatever comes after it, it is not told again, and held until it is written.
                call_if_can(&mut s, "drive.stop");
                turns(&mut s, 3);
                assert!(s.take_finished().is_empty(), "{what}: twice");
                assert_eq!(s.finished_not_written().count(), 1, "{what}");
                s.finished_is_safe(all[0].id());
                assert_eq!(s.finished_not_written().count(), 0, "{what}");
            }
        }
    }
}

fn call_if_can(s: &mut Session, name: &str) {
    drop(s.call(ME, name, json!({})));
}

/// What goes into a run is the run's. The drive is stored besides, at whatever moment that is.
#[test]
fn a_drive_into_a_run_is_stored_as_well() {
    for rolls_out in [false, true] {
        let mut s = storing();
        begin(&mut s);
        call(&mut s, "drive.hold", json!({ "accelerate": true }));
        call(&mut s, "drive.step", json!({ "steps": 300 }));
        call(&mut s, "drive.stop", json!({ "keep": true }));
        turns(&mut s, 5);
        call(&mut s, "runs.add", json!({ "of": "g1" }));
        turns(&mut s, 5);
        let from = json!({ "ghost": "g2", "at": { "step": 60 } });
        call(&mut s, "drive.take_over", from);
        turns(&mut s, 5);
        let time = over_the_line(&mut s);
        if rolls_out {
            call(&mut s, "drive.step", json!({ "steps": 200 }));
            turns(&mut s, 1);
        }
        let kept = call(&mut s, "drive.stop", json!({ "keep": true }));
        assert_eq!(kept["ghost"], "g2");
        let all = s.take_finished();
        assert_eq!(times(&all), [time]);
        assert_eq!(driven(all[0].file()), Some(FROM_ANOTHER));
        assert_eq!(s.state().doc.own_ghosts().count(), 1, "no ghost of its own");
    }
}

/// One after the other without a pause, and nobody takes them: all are there, in order.
#[test]
fn all_are_held_until_they_are_written() {
    let mut s = storing();
    let mut want = Vec::new();
    for n in 0..30 {
        want.push(finish(&mut s, (n * 7) % 40));
        call(&mut s, "drive.restart", json!({}));
    }
    assert_eq!(s.state().unsaved(), ["30 finished drives"]);
    let some = s.take_finished();
    assert_eq!(times(&some), want);
    // Whoever has been told names them. They stay for a window that goes suddenly.
    assert!(!s.state().has_unsaved());
    s.finished_is_safe(some[3].id());
    want.push(finish(&mut s, 5));
    s.hand_over();
    s.hand_over();
    assert_eq!(times(&s.take_finished()), [want[30]]);
    want.remove(3);
    let left: Vec<LastDrive> = s.finished_not_written().cloned().collect();
    assert_eq!(times(&left), want);
    s.forget_drives();
    assert_eq!(s.finished_not_written().count(), 0);
}

/// Nobody's but the person's, none without a finish, none that is kept; and without a host that stores, or with the switch off, everything is as it was.
#[test]
fn only_what_the_person_has_finished() {
    let mut s = storing();
    call_as(&mut s, SCRIPT, "drive.start", json!({}));
    turns(&mut s, 3);
    let hold = json!({ "accelerate": true });
    call_as(&mut s, SCRIPT, "drive.hold", hold);
    for _ in 0..60 {
        call_as(&mut s, SCRIPT, "drive.step", json!({ "steps": 50 }));
    }
    assert!(finish_of(&s).is_some());
    turns(&mut s, 3);
    call_as(&mut s, SCRIPT, "drive.stop", json!({}));
    begin(&mut s);
    call(&mut s, "drive.step", json!({ "steps": 300 }));
    call(&mut s, "drive.stop", json!({}));
    finish(&mut s, 0);
    call(&mut s, "drive.stop", json!({ "keep": true }));
    assert!(s.take_finished().is_empty());
    for off in [false, true] {
        let mut s = storing();
        if off {
            s.want_finished_stored(false);
        } else {
            s.store_finished(false);
        }
        let time = finish(&mut s, 0);
        call(&mut s, "drive.step", json!({ "steps": 200 }));
        turns(&mut s, 3);
        assert_eq!(s.state().unsaved(), ["your last drive"]);
        assert!(s.state().at_finish().is_none());
        call(&mut s, "drive.restart", json!({}));
        assert!(s.take_finished().is_empty());
        let held = s.state().held().0.and_then(|d| d.time_raw);
        assert_eq!(held, Some(time), "as it was");
    }
}

fn call_as(s: &mut Session, who: Caller, name: &str, params: Json) -> Json {
    s.call(who, name, params)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// What the line under the finish needs, for as long as that finish is at the wheel.
#[test]
fn the_finish_knows_what_has_become_of_it() {
    let mut s = storing();
    finish(&mut s, 0);
    assert!(s.state().at_finish().is_none(), "it still rolls");
    call(&mut s, "drive.step", json!({ "steps": 200 }));
    turns(&mut s, 1);
    let id = s.take_finished()[0].id();
    let at = |s: &Session| {
        let at = s.state().at_finish().expect("a finish");
        (at.name.as_deref().map(str::to_owned), at.fate)
    };
    assert_eq!(at(&s), (None, Fate::Waits));
    s.tell_finish(id + 1, "Drive 9", Fate::Stored);
    assert_eq!(at(&s), (None, Fate::Waits), "not this one");
    s.tell_finish(id, "Drive 1", Fate::Stored);
    assert_eq!(at(&s), (Some("Drive 1".into()), Fate::Stored));
    call(&mut s, "drive.restart", json!({}));
    assert!(s.state().at_finish().is_none());
    // The next one is another.
    finish(&mut s, 3);
    s.hand_over();
    assert_eq!(at(&s), (None, Fate::Waits));
    call(&mut s, "drive.back", json!({ "steps": 300 }));
    assert!(s.state().at_finish().is_none());
    // And back over the line once more: that is one more, with going back.
    over_the_line(&mut s);
    s.hand_over();
    let all = s.take_finished();
    assert_eq!(all.len(), 2);
    let how: Vec<_> = all.iter().map(|d| driven(d.file())).collect();
    assert_eq!(how, [Some(0), Some(WENT_BACK)]);
}

/// Part 3 of the block says how it was driven: in one go, with going back, on from another one, changed by hand. A restart begins anew.
#[test]
fn the_file_says_how_it_was_driven() {
    let mut s = storing();
    let one = |s: &mut Session, change: &dyn Fn(&mut Session)| {
        if s.state().drive.wheel().is_none() {
            begin(s);
        }
        call(s, "drive.restart", json!({}));
        call(s, "drive.resume", json!({}));
        until(s, 80);
        change(s);
        over_the_line(s);
        s.hand_over();
        driven(s.take_finished()[0].file())
    };
    let back = |n: i32| json!({ "steps": n });
    assert_eq!(one(&mut s, &|_| ()), Some(0));
    let went = one(&mut s, &|s| drop(call(s, "drive.back", back(20))));
    assert_eq!(went, Some(WENT_BACK));
    let went = one(&mut s, &|s| drop(call(s, "drive.step", back(-20))));
    assert_eq!(went, Some(WENT_BACK));
    // Back into the countdown: nothing of it has been driven yet.
    let all = one(&mut s, &|s| drop(call(s, "drive.back", back(200))));
    assert_eq!(all, Some(0));
    let anew = one(&mut s, &|s| {
        call(s, "drive.back", back(20));
        call(s, "drive.restart", json!({}));
    });
    assert_eq!(anew, Some(0));
    // X before the first checkpoint is the game's own way to begin again.
    let anew = one(&mut s, &|s| {
        call(s, "drive.back", back(20));
        call(s, "drive.resume", json!({}));
        s.press(Buttons::RESPAWN);
        for _ in 0..4 {
            s.advance(1.0 / 60.0, SEEN);
        }
        s.release(Buttons::RESPAWN);
    });
    assert_eq!(anew, Some(0));
    // A pause can be made in the game, too: that is said, and it is still one go. Step by step it is not.
    let paused = one(&mut s, &|s| drop(call(s, "drive.pause", json!({}))));
    assert_eq!(paused, Some(WAS_PAUSED));
    assert!(is_one_go(WAS_PAUSED) && is_one_go(0));
    let unseen = one(&mut s, &|s| {
        // Nobody can see the picture: it waits by itself.
        s.advance(1.0 / 60.0, Report::default());
    });
    assert_eq!(unseen, Some(WAS_PAUSED));
    let stepped = one(&mut s, &|s| {
        call(s, "drive.pause", json!({}));
        drop(call(s, "drive.step", json!({ "steps": 1 })));
    });
    assert_eq!(stepped, Some(WAS_PAUSED | STEPPED));
    for bits in [WENT_BACK, FROM_ANOTHER, BY_HAND, STEPPED, 32, u32::MAX] {
        assert!(!is_one_go(bits), "{bits}");
    }
    // A pause in the countdown is nothing.
    call(&mut s, "drive.restart", json!({}));
    call(&mut s, "drive.pause", json!({}));
    over_the_line(&mut s);
    s.hand_over();
    assert_eq!(driven(s.take_finished()[0].file()), Some(0));
    // Kept by hand it says the same; and what was taken over from it, or changed, says that.
    one(&mut s, &|s| drop(call(s, "drive.back", back(20))));
    call(&mut s, "drive.stop", json!({ "keep": true }));
    turns(&mut s, 5);
    let of = |s: &Session, n: u32| driven(&s.state().file_of(n).expect("a file"));
    assert_eq!(of(&s, 1), Some(WENT_BACK));
    let from = json!({ "ghost": "g1", "at": { "step": 60 } });
    call(&mut s, "drive.take_over", from);
    turns(&mut s, 5);
    over_the_line(&mut s);
    s.hand_over();
    let on = driven(s.take_finished()[0].file());
    assert_eq!(on, Some(WENT_BACK | FROM_ANOTHER));
    call(&mut s, "drive.stop", json!({}));
    call(&mut s, "runs.add", json!({ "of": "g1" }));
    turns(&mut s, 5);
    assert_eq!(of(&s, 2), Some(WENT_BACK), "a copy is as its original");
    let press = json!({ "run": "g2", "from_step": 30, "to_step": 40, "presses": [{ "button": "horn", "from_step": 30, "to_step": 40 }] });
    call(&mut s, "runs.set_presses", press);
    turns(&mut s, 5);
    assert_eq!(of(&s, 2), Some(WENT_BACK | BY_HAND));
    // Another paint leaves it as it is.
    call(&mut s, "ghosts.set", json!({ "ghosts": "g1", "skin": 7 }));
    assert_eq!(of(&s, 1), Some(WENT_BACK));
}

/// One that another window has left behind: only a whole ghost with a finish.
#[test]
fn a_drive_of_a_window_that_went_is_found() {
    let mut s = storing();
    let time = finish(&mut s, 0);
    s.hand_over();
    let one = s.take_finished().remove(0);
    let mut new = storing();
    let track = one.track;
    assert!(!new.found_finished(track, b"nothing"));
    assert!(!new.found_finished(track, &one.file()[..one.file().len() / 2]));
    assert!(new.found_finished(track, one.file()));
    // On a platform track its retries come along: they decide there what is better.
    let platform = tmds_core::tracks::TrackSource::parse("pla/practice/0").expect("a track");
    let mut other = storing();
    assert!(other.found_finished(platform, one.file()));
    let found = other.finished_not_written().next().expect("found");
    let retries = found.score().expect("a finish").retries;
    assert_eq!(retries, crate::Retries::Known(0));
    let found = new.take_finished();
    assert_eq!((times(&found), found[0].track), (vec![time], track));
    assert!(found[0].file() == one.file());
}

/// A ghost out of the storage goes back there without a step, but only one that nobody has anything to do with.
#[test]
fn a_ghost_goes_back_without_a_step() {
    let mut s = storing();
    finish(&mut s, 0);
    s.hand_over();
    let file = Arc::clone(s.take_finished()[0].file());
    call(&mut s, "drive.stop", json!({}));
    call(&mut s, "drive.start", json!({}));
    turns(&mut s, 5);
    call(&mut s, "drive.hold", json!({ "accelerate": true }));
    call(&mut s, "drive.pause", json!({}));
    call(&mut s, "drive.step", json!({ "steps": 300 }));
    call(&mut s, "drive.stop", json!({ "keep": true }));
    turns(&mut s, 5);
    let steps = s.history().len();
    let bring = |s: &mut Session| s.bring_ghost("Drive 7", &file).expect("comes");
    let n = bring(&mut s);
    assert!(s.send_back(n) && !s.state().doc.has(n));
    assert_eq!(s.history().len(), steps);
    assert!(s.state().undone.is_empty() && !s.send_back(n));
    assert!(!s.send_back(1), "that one was never brought");
    // Ctrl+Z takes back what the person did, and misses nothing.
    call(&mut s, "edit.undo", json!({}));
    assert!(!s.state().doc.has(1));
    type Do = fn(&mut Session, u32);
    let kept: [(&str, Do); 7] = [
        ("followed", |s, n| {
            drop(call(
                s,
                "ghosts.follow",
                json!({ "ghost": format!("g{n}") }),
            ));
        }),
        ("selected", |s, n| {
            drop(call(
                s,
                "ghosts.select",
                json!({ "ghosts": format!("g{n}") }),
            ));
        }),
        ("named", |s, n| {
            let set = json!({ "ghosts": format!("g{n}"), "name": "Mine" });
            drop(call(s, "ghosts.set", set));
        }),
        ("compared with", |s, n| {
            s.state_mut().compared = Some(GhostKey::Number(n));
        }),
        ("the best", |s, n| {
            let ghost = Some(n);
            let track = s.state().race.as_ref().expect("a race").source;
            let retries = crate::Retries::DontCount;
            let score = crate::Score {
                time_raw: 9,
                retries,
            };
            s.set_best(track, Some(Best { score, ghost }));
        }),
        ("named and undone", |s, n| {
            let set = json!({ "ghosts": format!("g{n}"), "name": "Mine" });
            call(s, "ghosts.set", set);
            drop(call(s, "edit.undo", json!({})));
        }),
        ("copied into a run", |s, n| {
            turns(s, 5);
            drop(call(s, "runs.add", json!({ "of": format!("g{n}") })));
        }),
    ];
    for (what, touch) in kept {
        let mut s = storing();
        let n = bring(&mut s);
        touch(&mut s, n);
        assert!(!s.send_back(n) && s.state().doc.has(n), "{what}");
    }
    // To have been switched on or off is no reason to stay, and undo does not stumble over it.
    let mut other = storing();
    let n = bring(&mut other);
    let set = json!({ "ghosts": format!("g{n}"), "shown": false });
    call(&mut other, "ghosts.set", set);
    assert!(other.send_back(n));
    assert!(call(&mut other, "edit.undo", json!({}))["undone"].is_null());
    // Not while somebody drives.
    let n = bring(&mut s);
    call(&mut s, "drive.start", json!({}));
    assert!(!s.send_back(n));
}

/// Whoever stands behind the line has done with it, whether they have paused, nobody can see it, or it has rolled out: it is on its way at once.
#[test]
fn a_pause_behind_the_line_hands_it_over() {
    type Stop = fn(&mut Session);
    let stops: [(&str, Stop); 3] = [
        ("a pause", |s| drop(call(s, "drive.pause", json!({})))),
        ("the keyboard is elsewhere", |s| s.let_go(true)),
        ("nobody sees it", |s| {
            s.advance(1.0 / 60.0, Report::default());
        }),
    ];
    for (what, stop) in stops {
        let mut s = storing();
        begin(&mut s);
        over_the_line(&mut s);
        s.advance(1.0 / 60.0, SEEN);
        assert!(s.take_finished().is_empty(), "it still rolls");
        stop(&mut s);
        s.advance(1.0 / 60.0, SEEN);
        assert_eq!(s.take_finished().len(), 1, "{what}");
        // It goes on rolling, and that is not another one.
        call(&mut s, "drive.resume", json!({}));
        for _ in 0..200 {
            s.advance(1.0 / 60.0, SEEN);
        }
        call(&mut s, "drive.restart", json!({}));
        assert!(s.take_finished().is_empty(), "{what}");
    }
}

/// The driver's car has the paint it had with the first drive, however many ghosts there are.
#[test]
fn the_paint_stays_the_same() {
    let mut s = storing();
    let paint = |s: &Session| s.state().drive.wheel().expect("somebody").skin;
    finish(&mut s, 0);
    let first = paint(&s);
    s.hand_over();
    let file = Arc::clone(s.take_finished()[0].file());
    for n in 0..6 {
        call(&mut s, "drive.stop", json!({}));
        let g = s.bring_ghost("Another", &file).expect("comes");
        let set = json!({ "ghosts": format!("g{g}"), "skin": n });
        call(&mut s, "ghosts.set", set);
        begin(&mut s);
        assert_eq!(paint(&s), first);
    }
}

/// Who has driven it counts, not who has kept it.
#[test]
fn a_programs_drive_stays_a_programs() {
    let mut s = storing();
    call_as(&mut s, SCRIPT, "drive.start", json!({}));
    turns(&mut s, 3);
    call_as(&mut s, SCRIPT, "drive.step", json!({ "steps": 300 }));
    assert!(!s.state().is_by_program(1));
    call(&mut s, "drive.stop", json!({ "keep": true }));
    assert!(s.state().is_by_program(1));
    begin(&mut s);
    call(&mut s, "drive.step", json!({ "steps": 300 }));
    call(&mut s, "drive.stop", json!({ "keep": true }));
    assert!(!s.state().is_by_program(2));
}
