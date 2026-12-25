//! Beginning again: the short countdown, which gives the same drive as the long one, and what counts as a try.

use serde_json::{Value as Json, json};
use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource};

use crate::drive::file_of;
use crate::made_up::{self, SEEN};
use crate::race::Ground;
use crate::*;

const ME: Caller = Caller::Person;
const SCRIPT: Caller = Caller::Connection(1);
const A: Buttons = Buttons::ACCELERATE;
const B: Buttons = Buttons::BRAKE;
const L: Buttons = Buttons::LEFT;
const R: Buttons = Buttons::RIGHT;
const X: Buttons = Buttons::RESPAWN;
const HORN: Buttons = Buttons::HORN;
const NONE: Buttons = Buttons::NONE;

fn call(s: &mut Session, name: &str, params: Json) -> Json {
    let r = s.call(ME, name, params.clone());
    r.unwrap_or_else(|e| panic!("{name} {params}: {e}"))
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

fn on(race: Race) -> Session {
    let mut s = Session::default();
    let source = race.source;
    s.open_race(Some(race));
    s.set_tries_before(source, 0);
    s
}

fn at_the_wheel(race: Race) -> Session {
    let mut s = on(race);
    call(&mut s, "drive.start", json!({}));
    turns(&mut s, 5);
    s
}

fn wheel(s: &Session) -> &Wheel {
    s.state().drive.wheel().expect("somebody drives")
}

/// On to this step in real time.
fn until(s: &mut Session, step: i64) {
    for _ in 0..200_000 {
        if wheel(s).step_now() >= step || wheel(s).status() != Status::Driving {
            return;
        }
        s.advance(1.0 / 60.0, SEEN);
    }
    panic!("never gets to {step}");
}

/// As the key does it.
fn again(s: &mut Session, short: bool) {
    call(s, "drive.restart", json!({ "short": short }));
    call(s, "drive.resume", json!({}));
}

/// One drive with the short countdown and one with the long one, with these buttons held when R is pressed: the same to the last bit. In the long one whoever
/// drives steers only from the last second on, which anybody can do. `lets_go`: they stop steering at this step.
fn both_are_the_same(race: &Race, held: Buttons, lets_go: Option<i64>, end: i64, what: &str) {
    let steers = Buttons(held.0 & (L | R).0);
    let drive = |short: bool| {
        let mut s = at_the_wheel(race.clone());
        until(&mut s, -100);
        s.press(held);
        until(&mut s, 30);
        if !short {
            s.release(steers);
        }
        again(&mut s, short);
        until(&mut s, -61);
        if !short {
            s.press(steers);
        }
        if let Some(step) = lets_go {
            until(&mut s, step);
            s.release(steers);
        }
        until(&mut s, end);
        s
    };
    let (short, long) = (drive(true), drive(false));
    let (a, b) = (wheel(&short), wheel(&long));
    let what = format!("{what}, {held:?}");
    assert_eq!(a.step_now(), b.step_now(), "{what}");
    assert_eq!(a.drive().buttons(), b.drive().buttons(), "{what}");
    let driven = a.drive().progress().driven;
    assert!(driven > 181, "{what}: it has started");
    for update in 0..=driven {
        let at = |w: &Wheel| w.drive().state_at(update);
        assert!(at(a).is_some() && at(a) == at(b), "{what}: update {update}");
    }
    assert!(a.drive().marks() == b.drive().marks(), "{what}");
    // The cameras and the way behind the car as well.
    assert_eq!(a.places(), b.places(), "{what}");
    assert_eq!(a.distance(), b.distance(), "{what}");
    for camera in [CarCamera::Near, CarCamera::Far, CarCamera::Bumper] {
        let seen = |w: &Wheel| w.seen(camera, false);
        assert!(seen(a) == seen(b), "{what}: {camera:?}");
    }
    let file = |w: &Wheel| file_of(w, None).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert!(file(a) == file(b), "{what}: a ghost says which it was");
}

#[test]
fn a_short_countdown_gives_the_same_drive() {
    for held in [NONE, A, B, L, A | L, A | R, B | R, A | HORN, A | L | HORN] {
        for lets_go in [None, Some(-48), Some(-20)] {
            both_are_the_same(&made_up::race(), held, lets_go, 200, "made up");
        }
    }
    // Its buttons give the ghost again, whatever the countdown was.
    let mut s = at_the_wheel(made_up::race());
    s.press(A | R);
    until(&mut s, 30);
    again(&mut s, true);
    until(&mut s, 200);
    call(&mut s, "drive.stop", json!({ "keep": true }));
    turns(&mut s, 200);
    assert_eq!(s.state().checks.get(&1), Some(&Check::Same));
}

/// The same on every track of the game that can be driven.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_short_countdown_gives_the_same_drive_on_every_track() {
    let path = std::env::var_os("TMDS_ROM").expect("TMDS_ROM is not set");
    let data = std::fs::read(path).expect("the ROM");
    let rom = tmds_core::rom::Rom::open(&data).expect("the ROM");
    let vfs = tmds_core::vfs::Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("the tracks");
    let cars = tmds_core::cars::CarLibrary::from_vfs(&vfs).expect("the cars");
    let mut all = TrackSource::with_track_table();
    all.retain(can_drive);
    // 90 races, 15 platform tracks and 15 puzzles.
    assert_eq!(all.len(), 120);
    for source in all {
        let track = library.load(&vfs, &source, PlaceOptions::default());
        let track = track.expect("the track");
        let world = World::load(&vfs, &library, &cars, &track).expect("a world");
        let env = world.car.car;
        let cameras = Cameras::from_vfs(&vfs, *library.chase1_params(env), env);
        let cameras = cameras.expect("the numbers");
        let mut race = Race::new(source, env, cameras.near, None).expect("a race");
        race.grounds[0] = Ground::Ready(world);
        race.cameras = cameras;
        for held in [NONE, A, A | L, A | R, B | L] {
            both_are_the_same(&race, held, None, 180, &source.name());
            if held.has(L | R) {
                both_are_the_same(&race, held, Some(-48), 180, &source.name());
            }
        }
    }
}

/// After a crash in a bend the key is still down. What is left of that at the go is what is left if somebody steers for that moment after a whole countdown
/// has begun, and not two seconds of it.
#[test]
fn a_bend_is_not_taken_along() {
    let left = |held: Buttons| {
        let mut s = at_the_wheel(made_up::race());
        s.press(A | held);
        until(&mut s, 100);
        again(&mut s, true);
        until(&mut s, -61);
        let buttons = wheel(&s).drive().buttons();
        assert_eq!(buttons[..120], [A; 120], "only the pedals");
        until(&mut s, -49);
        assert!(
            wheel(&s).drive().buttons()[120..]
                .iter()
                .all(|b| b.has(held))
        );
        s.release(held);
        until(&mut s, 0);
        wheel(&s).drive().state().car.slowed_steering.abs()
    };
    // Of 4096. With the two seconds in it, it was 1582 with the numbers of the game.
    for held in [L, R] {
        let left = left(held);
        assert!((1..250).contains(&left), "{left}");
    }
    // Both at once steer nowhere, as after every start.
    let mut s = at_the_wheel(made_up::race());
    s.press(L | R);
    again(&mut s, true);
    until(&mut s, -50);
    assert!(
        !wheel(&s).drive().buttons()[121..]
            .iter()
            .any(|b| b.has(L | R))
    );
}

/// With the first picture it says 1, and that beeps. A second later the clock runs.
#[test]
fn it_begins_with_the_last_second() {
    let mut s = at_the_wheel(made_up::race());
    until(&mut s, 50);
    again(&mut s, true);
    let heard = |s: &Session| {
        let (_, _, all) = wheel(s).heard(None);
        all.map(|(m, _)| m.beep).collect::<Vec<_>>()
    };
    s.advance(1.0 / 240.0, SEEN);
    assert_eq!(wheel(&s).step_now(), -60);
    assert_eq!(s.state().start_sign(), Some(StartSign::One));
    assert_eq!(s.state().start_lamp(), StartLamp::Amber);
    assert_eq!(heard(&s), [true]);
    let mut time = 0.0;
    while wheel(&s).step_now() < 0 {
        s.advance(1.0 / 240.0, SEEN);
        time += 1.0 / 240.0;
    }
    assert!((0.98..1.02).contains(&time), "{time} s");
    // Only if it is asked for: a program has all of it.
    again(&mut s, false);
    s.advance(1.0 / 240.0, SEEN);
    assert_eq!(wheel(&s).step_now(), -181);
}

/// From every state: driving, in the countdown, paused, behind the line, over.
#[test]
fn it_begins_shortly_from_everywhere() {
    let mut s = at_the_wheel(made_up::race());
    let goes = |s: &mut Session, what: &str| {
        again(s, true);
        s.advance(1.0 / 60.0, SEEN);
        assert_eq!(wheel(s).step_now(), -60, "{what}");
        assert_eq!(wheel(s).status(), Status::Driving, "{what}");
        assert_eq!(wheel(s).not_in_one_go, 0, "{what}");
        until(s, 10);
        assert_eq!(wheel(s).step_now(), 10, "{what}");
    };
    goes(&mut s, "driving");
    again(&mut s, true);
    until(&mut s, -30);
    goes(&mut s, "in the countdown");
    call(&mut s, "drive.pause", json!({}));
    goes(&mut s, "paused");
    call(&mut s, "physics.step", json!({ "steps": -5 }));
    goes(&mut s, "looking back");
    call(&mut s, "drive.back", json!({ "steps": 5 }));
    goes(&mut s, "went back");
    made_up::to_the_line(&mut s, 0);
    goes(&mut s, "behind the line");
    made_up::to_the_line(&mut s, 0);
    for _ in 0..600 {
        s.advance(1.0 / 60.0, SEEN);
    }
    assert_eq!(wheel(&s).status(), Status::Over);
    goes(&mut s, "over");
    // Paused at once: it waits before that second, and goes on with it.
    call(&mut s, "drive.restart", json!({ "short": true }));
    call(&mut s, "drive.pause", json!({}));
    s.advance(1.0, SEEN);
    assert_eq!(wheel(&s).step_now(), -61);
    call(&mut s, "drive.resume", json!({}));
    s.advance(1.0 / 60.0, SEEN);
    assert_eq!(wheel(&s).step_now(), -60);
}

/// Whoever gets to the wheel can have it, too. The buttons are those that are held when the race begins.
#[test]
fn a_drive_can_begin_shortly() {
    let mut s = on(made_up::race());
    call(&mut s, "drive.start", json!({ "short": true }));
    for _ in 0..10 {
        s.press(A | HORN);
        turns(&mut s, 1);
        if wheel_begins(&s) {
            break;
        }
    }
    s.advance(1.0 / 60.0, SEEN);
    assert!((-60..-55).contains(&wheel(&s).step_now()));
    let buttons = wheel(&s).drive().buttons();
    assert_eq!(buttons[..120], [A; 120], "no horn that nobody hears");
    // Once: the next one is as it is asked for.
    again(&mut s, false);
    s.advance(1.0 / 60.0, SEEN);
    assert_eq!(wheel(&s).step_now(), -181);
}

/// Whoever has paused it before it has begun finds it waiting before the last second, and no horn in the two that they have not heard.
#[test]
fn a_short_start_can_wait() {
    let mut s = on(made_up::race());
    call(&mut s, "drive.start", json!({ "short": true }));
    for _ in 0..50 {
        if s.state().drive.wheel().is_some() {
            break;
        }
        s.start_jobs();
        while let Some(mut slice) = s.next_slice() {
            slice.go(|| true);
            s.give_back(slice);
        }
        let not_yet = Report {
            ready_to_drive: false,
            ..SEEN
        };
        s.advance(1.0 / 60.0, not_yet);
    }
    assert!(!wheel(&s).has_begun());
    s.press(A | HORN);
    call(&mut s, "drive.pause", json!({}));
    turns(&mut s, 3);
    assert_eq!(wheel(&s).status(), Status::Paused);
    assert_eq!(wheel(&s).step_now(), -61);
    assert_eq!(wheel(&s).drive().buttons(), [A; 120]);
}

/// A program that asks for it has it as well, and waits before that second as it would before all three.
#[test]
fn a_program_can_begin_shortly() {
    let mut s = on(made_up::race());
    for short in [false, true] {
        let params = json!({ "short": short });
        s.call(SCRIPT, "drive.start", params).expect("starts");
        turns(&mut s, 5);
        let waits_at = if short { -61 } else { -181 };
        assert_eq!(wheel(&s).step_now(), waits_at);
        assert_eq!(wheel(&s).status(), Status::Paused);
        let steps = json!({ "steps": 1 });
        s.call(SCRIPT, "drive.step", steps).expect("steps");
        assert_eq!(wheel(&s).step_now(), waits_at + 1);
        s.call(SCRIPT, "drive.stop", json!({})).expect("stops");
    }
}

fn wheel_begins(s: &Session) -> bool {
    s.state().drive.wheel().is_some_and(Wheel::has_begun)
}

fn tries(s: &Session) -> u32 {
    let all = s.state().tries_here();
    all.values().sum()
}

/// A try begins when the clock does, and once.
#[test]
fn a_try_begins_with_the_clock() {
    let mut s = at_the_wheel(made_up::race());
    let now = |s: &Session| (tries(s), s.state().this_try());
    assert_eq!(now(&s), (0, Some(1)));
    assert!(!s.state().has_tried_here());
    until(&mut s, -10);
    again(&mut s, true);
    until(&mut s, -10);
    assert_eq!(now(&s), (0, Some(1)), "nobody has begun yet");
    s.press(A);
    until(&mut s, 5);
    assert_eq!(now(&s), (1, Some(1)));
    assert!(s.state().has_tried_here());
    // Back in time, also into the countdown.
    call(&mut s, "drive.back", json!({ "steps": 60 }));
    assert!(wheel(&s).step_now() < 0);
    call(&mut s, "drive.resume", json!({}));
    until(&mut s, 100);
    assert_eq!(now(&s), (1, Some(1)), "the same one goes on");
    // X before the first checkpoint is a new one, as soon as its clock runs.
    s.press(X);
    turns(&mut s, 5);
    s.release(X);
    assert!(wheel(&s).step_now() < 0);
    assert_eq!(now(&s), (1, Some(2)));
    until(&mut s, 5);
    assert_eq!(now(&s), (2, Some(2)));
    // Back over that X, into the first one.
    call(&mut s, "drive.back", json!({ "steps": 200 }));
    assert!(wheel(&s).step_now() > 0);
    call(&mut s, "drive.resume", json!({}));
    turns(&mut s, 5);
    assert_eq!(tries(&s), 2);
    // Behind the line it is still that one, and the next start is the next.
    made_up::to_the_line(&mut s, 0);
    assert_eq!(now(&s), (3, Some(3)));
    call(&mut s, "drive.restart", json!({}));
    assert_eq!(now(&s), (3, Some(4)));
}

/// What counts for nothing is no try: a program's drive, and one that goes on from another.
#[test]
fn not_everything_is_a_try() {
    let mut s = at_the_wheel(made_up::race());
    s.press(A);
    until(&mut s, 100);
    call(&mut s, "drive.stop", json!({ "keep": true }));
    turns(&mut s, 200);
    assert_eq!(tries(&s), 1);
    // Also from a moment before its start.
    for step in [-20, 50] {
        let from = json!({ "ghost": "g1", "at": { "step": step } });
        call(&mut s, "drive.take_over", from);
        turns(&mut s, 5);
        call(&mut s, "drive.resume", json!({}));
        until(&mut s, 80);
        assert_eq!((tries(&s), s.state().this_try()), (1, None), "from {step}");
    }
    // Begun again, it is a drive like any other.
    again(&mut s, true);
    assert_eq!(s.state().this_try(), Some(2));
    until(&mut s, 5);
    assert_eq!(tries(&s), 2);
    call(&mut s, "drive.stop", json!({}));
    s.call(SCRIPT, "drive.start", json!({})).expect("starts");
    turns(&mut s, 5);
    let steps = json!({ "steps": 300 });
    s.call(SCRIPT, "drive.step", steps).expect("steps");
    turns(&mut s, 2);
    assert_eq!((tries(&s), s.state().this_try()), (2, None));
}

/// The host has those of other visits, and nobody hears a number before it has said how many.
#[test]
fn tries_of_other_visits_are_added() {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    let source = made_up::race().source;
    call(&mut s, "drive.start", json!({}));
    turns(&mut s, 5);
    until(&mut s, 5);
    assert_eq!((tries(&s), s.state().this_try()), (1, None));
    s.set_tries_before(source, 136);
    assert_eq!(s.state().this_try(), Some(137));
    let other = TrackSource::parse("sta/practice/1").expect("a race");
    s.set_tries_before(other, 5);
    assert_eq!(s.state().this_try(), None);
    // Another window has forgotten those that this one had written: nobody is at try 0.
    s.set_tries_before(source, -1);
    assert_eq!(s.state().this_try(), Some(1));
    s.forget_drives();
    assert_eq!((tries(&s), s.state().this_try()), (0, None));
    // Of another visit, too: who knows the track does not wait three seconds.
    assert!(!s.state().has_tried_here());
    s.set_tries_before(source, 1);
    assert!(s.state().has_tried_here());
    // How somebody begins is theirs, and nothing of a track.
    s.want_short_countdown(false);
    s.forget_drives();
    assert!(!s.state().wants_short_countdown());
}

/// How far the last one has got, and how close to the best it was there.
#[test]
fn the_last_try_is_told_of() {
    let mut s = at_the_wheel(made_up::laps_race());
    s.press(A);
    // The first checkpoint comes before the line.
    let passes = |s: &mut Session| {
        for _ in 0..5000 {
            if wheel(s).last_split().is_some() {
                break;
            }
            s.advance(1.0 / 60.0, SEEN);
        }
        let step = wheel(s).step_now();
        until(s, step + 5);
        wheel(s).last_split().expect("a checkpoint").0.time_raw
    };
    let first = passes(&mut s);
    assert_eq!(s.state().last_try(), None, "there was none before");
    call(&mut s, "drive.stop", json!({ "keep": true }));
    turns(&mut s, 200);
    // As if that had been the best.
    let source = made_up::laps_race().source;
    let score = Score {
        time_raw: 90_000,
        retries: Retries::DontCount,
    };
    let ghost = Some(1);
    s.set_best(source, Some(Best { score, ghost }));
    call(&mut s, "drive.start", json!({}));
    turns(&mut s, 5);
    s.release(A);
    until(&mut s, 12);
    s.press(A);
    let later = passes(&mut s);
    assert!(later > first);
    again(&mut s, true);
    let last = LastTry {
        number: 2,
        lap: 1,
        laps: 1,
        passed: 1,
        of: 2,
        behind: Some((later - first) as i32),
    };
    assert_eq!(s.state().last_try(), Some(last));
    // Whoever begins once more before the clock runs still reads it.
    until(&mut s, -20);
    again(&mut s, true);
    until(&mut s, 5);
    assert_eq!(s.state().last_try(), Some(last));
    // X is the end of one, too, but it has got to no place.
    s.press(X);
    turns(&mut s, 5);
    s.release(X);
    assert_eq!(s.state().last_try(), None);
    // With going back nobody compares it.
    until(&mut s, 5);
    passes(&mut s);
    call(&mut s, "drive.back", json!({ "steps": 2 }));
    again(&mut s, true);
    let last = s.state().last_try().expect("it has got to the checkpoint");
    assert_eq!((last.number, last.passed, last.behind), (4, 1, None));
}

#[test]
fn how_far_and_how_close_in_words() {
    let last = LastTry {
        number: 36,
        lap: 1,
        laps: 1,
        passed: 2,
        of: 3,
        behind: Some(640),
    };
    let of = |behind| LastTry { behind, ..last };
    let laps = |passed| LastTry {
        lap: 2,
        laps: 3,
        passed,
        ..last
    };
    let all: [(LastTry, [&str; 2], [&str; 2]); 5] = [
        (
            last,
            ["Try 36: to checkpoint 2 of 3", "0:00.15 behind your best"],
            ["Checkpoint 2 of 3", "0:00.15 behind"],
        ),
        (
            of(Some(-640)),
            ["Try 36: to checkpoint 2 of 3", "0:00.15 ahead of your best"],
            ["Checkpoint 2 of 3", "0:00.15 ahead"],
        ),
        (
            of(Some(-40)),
            ["Try 36: to checkpoint 2 of 3", "as fast as your best"],
            ["Checkpoint 2 of 3", "as fast as your best"],
        ),
        (
            laps(2),
            [
                "Try 36: to checkpoint 2 of 3 in lap 2",
                "0:00.15 behind your best",
            ],
            ["Lap 2, 2 of 3", "0:00.15 behind"],
        ),
        (
            laps(0),
            ["Try 36: to the end of lap 1", "0:00.15 behind your best"],
            ["End of lap 1", "0:00.15 behind"],
        ),
    ];
    for (last, wide, narrow) in all {
        assert_eq!(
            (last.lines(false), last.lines(true)),
            (
                wide.map(str::to_owned).to_vec(),
                narrow.map(str::to_owned).to_vec()
            )
        );
    }
    assert_eq!(of(None).lines(true), ["Checkpoint 2 of 3"]);
}

/// Whoever has got to the finish has read more than that already.
#[test]
fn a_finished_try_is_not_told_of() {
    let mut s = at_the_wheel(made_up::race());
    made_up::to_the_line(&mut s, 0);
    again(&mut s, true);
    assert_eq!(s.state().last_try(), None);
}
