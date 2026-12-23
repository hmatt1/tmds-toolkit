//! Driving by commands and by keys, on the made-up course of `tmds-sim`: what is driven, kept, checked and taken over.

use serde_json::{Value as Json, json};
use tmds_core::ghosts::{Ghost, Medal};
use tmds_sim::ghost::{Extra, Verdict, read_extra};

use crate::made_up::{self, SEEN, finish_jobs, to_base64};
use crate::*;

const ME: Caller = Caller::Person;
const SCRIPT: Caller = Caller::Connection(1);
const A: Buttons = Buttons::ACCELERATE;
/// Shorter than an update.
const FRAME: f64 = 1.0 / 144.0;

fn session() -> Session {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    s
}

fn call(s: &mut Session, who: Caller, name: &str, params: Json) -> Json {
    let r = s.call(who, name, params.clone());
    r.unwrap_or_else(|e| panic!("{name} {params}: {e}"))
}

fn refused(s: &mut Session, who: Caller, name: &str, params: Json) -> Error {
    s.call(who, name, params).expect_err("refused")
}

fn get(s: &mut Session) -> Json {
    call(s, SCRIPT, "drive.get", json!({}))
}

fn wheel(s: &Session) -> &Wheel {
    s.state().drive.wheel().expect("somebody drives")
}

/// Frames of the person's window until the drive is at this step.
fn until(s: &mut Session, step: i64) {
    for _ in 0..200_000 {
        if wheel(s).step_now() >= step {
            return;
        }
        s.advance(FRAME, SEEN);
    }
    panic!("never gets to {step}: {}", get(s));
}

/// The person at the wheel, some steps after the start.
fn driving() -> Session {
    let mut s = session();
    call(&mut s, ME, "drive.start", json!({}));
    s.advance(FRAME, SEEN);
    s.press(A);
    until(&mut s, 20);
    s
}

/// The verdict on a file's own buttons, as `tmds ghosts check` comes to it.
fn verdict(bytes: &[u8]) -> Verdict {
    let g = Ghost::decode(bytes).expect("a ghost");
    let Extra::Good(b) = read_extra(bytes, &g) else {
        panic!("no buttons");
    };
    let mut d = b.drive(made_up::ground()).expect("fits");
    d.advance(usize::MAX);
    b.compare(&d, &g, bytes)
}

/// A whole evening by commands alone, in exact steps: started, held, driven to the finish, kept, checked, exported and brought back.
#[test]
fn a_script_drives_to_the_finish() {
    let mut s = session();
    let is = call(&mut s, SCRIPT, "drive.start", json!({ "skin": 5 }));
    assert_eq!(
        call(&mut s, SCRIPT, "jobs.get", json!({ "job": is["job"] }))["state"],
        "done"
    );
    let now = get(&mut s);
    assert_eq!(
        (&now["state"], &now["step"], &now["who"]),
        (&json!("waiting"), &json!(-181), &json!("c1"))
    );
    call(&mut s, SCRIPT, "drive.hold", json!({ "accelerate": true }));
    // Its clock is everybody's: the ghosts are at the same step.
    let at = call(&mut s, SCRIPT, "playback.step", json!({ "steps": 281 }));
    assert_eq!(at["step"], 100.0);
    let clock = call(&mut s, SCRIPT, "playback.get", json!({}));
    assert_eq!(
        (&clock["step"], &clock["playing"], &clock["first_step"]),
        (&json!(100.0), &json!(false), &json!(0.0))
    );
    let now = get(&mut s);
    assert_eq!(now["state"], "paused");
    assert!(now["kmh"].as_i64() > Some(10), "{now}");
    while get(&mut s)["state"] != "over" {
        call(&mut s, SCRIPT, "playback.step", json!({ "steps": 50 }));
    }
    let now = get(&mut s);
    let finish = now["finish_time_raw"].as_i64().expect("a time");
    assert_eq!(now["race_time_raw"], json!(finish), "the clock stops");
    let events = now["events"].as_array().expect("a list");
    let kinds: Vec<&str> = events.iter().filter_map(|e| e["event"].as_str()).collect();
    assert_eq!(kinds.first(), Some(&"started"));
    let last = events.last().expect("the finish");
    assert_eq!(
        (&last["at"], &last["time_raw"]),
        (&json!({ "kind": "finish" }), &json!(finish))
    );

    let kept = call(
        &mut s,
        SCRIPT,
        "drive.stop",
        json!({ "keep": true, "name": "Mine" }),
    );
    assert_eq!(kept["ghost"], "g1");
    assert_eq!(get(&mut s)["kept"], "g1");
    let list = call(&mut s, SCRIPT, "ghosts.list", json!({}));
    let own = &list["ghosts"][3];
    assert_eq!(
        (&own["name"], &own["skin"], &own["time_raw"]),
        (&json!("Mine"), &json!(5), &json!(finish))
    );
    // Its buttons are driven again.
    finish_jobs(&mut s);
    let buttons = |s: &mut Session, g: &str| {
        let is = call(s, SCRIPT, "ghosts.get", json!({ "ghost": g }));
        is["buttons"]["state"].clone()
    };
    assert_eq!(buttons(&mut s, "g1"), "same");
    assert_eq!(buttons(&mut s, "gold"), "medal");

    // As a file, with the paint it wears by then, and back again.
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g1", "skin": 9 }),
    );
    let to = json!({ "ghost": "g1", "to": "return" });
    let file = call(&mut s, SCRIPT, "ghosts.export", to);
    assert_eq!(file["buttons"], true);
    let from = json!({ "from": { "bytes": file["bytes"] } });
    call(&mut s, SCRIPT, "ghosts.import", from);
    finish_jobs(&mut s);
    assert_eq!(buttons(&mut s, "g2"), "same");
    let list = call(&mut s, SCRIPT, "ghosts.list", json!({}));
    assert_eq!(list["ghosts"][4]["skin"], 9);
    // Undone like any edit.
    let undone = call(&mut s, SCRIPT, "edit.undo", json!({}));
    assert_eq!(undone["undone"], "Import g2");
    let kept: Vec<String> = s.take_kept().iter().map(|k| k.0.to_string()).collect();
    assert_eq!(kept, ["g1"], "for a host that can store it");
    assert!(s.take_kept().is_empty());
}

/// The same fingers at the same steps give the same ghost, however many pictures there are in a second.
#[test]
fn the_rate_of_pictures_changes_nothing() {
    let steps = [
        (-60, Buttons::LEFT, true),
        (-20, A, true),
        (-3, Buttons::LEFT, false),
        (90, Buttons::RIGHT, true),
        (97, Buttons::RIGHT, false),
        (150, Buttons::BRAKE, true),
        (171, Buttons::BRAKE, false),
        (200, Buttons::RESPAWN, true),
        (203, Buttons::RESPAWN, false),
    ];
    let drive = |rate: f64| {
        let mut s = session();
        call(&mut s, ME, "drive.start", json!({ "skin": 1 }));
        s.advance(1.0 / rate, SEEN);
        s.advance(1.0 / rate, SEEN);
        let mut next = steps.iter().peekable();
        let mut pictures = 0;
        while wheel(&s).step_now() < 260 || next.peek().is_some() {
            let here = wheel(&s).step_now();
            while let Some((_, b, down)) = next.next_if(|(at, ..)| *at <= here) {
                if *down { s.press(*b) } else { s.release(*b) }
            }
            // A finger does not wait for a picture: up to the next one that moves, time goes by in pieces.
            let to_go = next.peek().map_or(i64::MAX, |(at, ..)| at - here);
            let pieces = if to_go < 4 { 16.0 } else { 1.0 };
            s.advance(1.0 / rate / pieces, SEEN);
            pictures += 1;
            assert!(pictures < 20_000, "{rate}");
        }
        // Exactly as far as the others.
        let over = wheel(&s).step_now() - 260;
        call(&mut s, ME, "drive.pause", json!({}));
        if over > 0 {
            call(&mut s, ME, "drive.back", json!({ "steps": over }));
        }
        call(&mut s, ME, "drive.stop", json!({ "keep": true }));
        s.state().file_of(1).expect("kept")
    };
    let sixty = drive(60.0);
    assert_eq!(verdict(&sixty), Verdict::Same);
    for rate in [30.0, 144.0, 47.3] {
        assert!(drive(rate) == sixty, "{rate} pictures a second");
    }
}

/// What a key does in the frame it goes down in is driven in that frame, not one later.
#[test]
fn a_key_counts_at_once() {
    let mut s = driving();
    let last = |s: &Session| *wheel(s).drive().buttons().last().expect("driven");
    let before = wheel(&s).step_now();
    s.press(Buttons::LEFT);
    assert!(s.advance(1.0 / 59.0, SEEN), "an update is due");
    assert_eq!(wheel(&s).step_now(), before + 1);
    assert_eq!(last(&s), A | Buttons::LEFT);
    // A tap between two pictures counts for one update.
    s.release(Buttons::LEFT);
    s.press(Buttons::RIGHT);
    s.release(Buttons::RIGHT);
    s.advance(1.0 / 59.0, SEEN);
    assert_eq!(last(&s), A | Buttons::RIGHT);
    until(&mut s, before + 3);
    assert_eq!(last(&s), A);
}

/// Nobody looks, or the keyboard is elsewhere: nothing sticks, no time goes by, and a pedal goes on.
#[test]
fn it_waits_while_nobody_can_drive() {
    let unable = Report {
        picture: Some(Picture::Unable),
        ..SEEN
    };
    let hidden = Report::default();
    for (what, seen, seconds) in [
        ("another view", hidden, FRAME),
        ("no picture, a lost device", unable, FRAME),
        ("the computer slept", SEEN, 60.0),
    ] {
        let mut s = driving();
        let at = wheel(&s).step_now();
        assert!(!s.advance(seconds, seen) && !s.is_running(SEEN), "{what}");
        assert_eq!(
            (wheel(&s).step_now(), wheel(&s).status()),
            (at, Status::Paused)
        );
        for _ in 0..100 {
            s.advance(FRAME, SEEN);
        }
        assert_eq!(wheel(&s).step_now(), at, "{what}: waits for a finger");
        s.press(Buttons::LEFT);
        until(&mut s, at + 5);
        // The gas was let go with everything else.
        let held = *wheel(&s).drive().buttons().last().expect("driven");
        assert_eq!(held, Buttons::LEFT, "{what}");
    }
    let mut s = driving();
    s.let_go(false);
    until(&mut s, 40);
    let held = *wheel(&s).drive().buttons().last().expect("driven");
    assert_eq!(held, Buttons::NONE, "typing somewhere: it rolls on");
    s.let_go(true);
    assert_eq!(wheel(&s).status(), Status::Paused);
    // Whoever drives by commands needs no picture.
    let mut s = session();
    call(&mut s, SCRIPT, "drive.start", json!({}));
    for _ in 0..200 {
        s.advance(FRAME, hidden);
    }
    assert!(wheel(&s).step_now() > -181 + 50);
    s.press(A);
    s.advance(FRAME, hidden);
    let held = *wheel(&s).drive().buttons().last().expect("driven");
    assert_eq!(held, Buttons::NONE, "the person's keys are not a script's");
}

#[test]
fn pausing_going_back_and_beginning_anew() {
    let mut s = driving();
    until(&mut s, 200);
    // Going back gives the same picture as before: car, camera and speed.
    let look = |s: &Session| {
        let w = wheel(s);
        let car = w.car(&made_up::rig()).expect("a car");
        (w.step_now(), w.view(), w.kmh(), w.position(), car)
    };
    let mut seen = std::collections::BTreeMap::new();
    while wheel(&s).step_now() < 260 {
        seen.insert(wheel(&s).step_now(), look(&s));
        s.advance(FRAME, SEEN);
    }
    call(&mut s, ME, "drive.pause", json!({}));
    let here = wheel(&s).step_now();
    call(&mut s, ME, "drive.back", json!({ "steps": 50 }));
    assert_eq!(wheel(&s).step_now(), here - 50);
    assert!(look(&s) == seen[&(here - 50)]);
    assert_eq!(wheel(&s).status(), Status::Paused, "it still waits");
    call(&mut s, ME, "drive.resume", json!({}));
    // The time of the pause is nobody's.
    assert!(!s.advance(0.5, SEEN));
    until(&mut s, here);
    assert!(look(&s) == look(&s) && wheel(&s).step_now() == here);
    // Farther back than there is.
    call(&mut s, ME, "drive.back", json!({ "steps": 100_000 }));
    assert_eq!(wheel(&s).step_now(), -181);
    assert_eq!(wheel(&s).countdown(), Some(3));
    let e = refused(&mut s, ME, "drive.back", json!({ "steps": 0 }));
    assert_eq!(e.kind, Kind::Invalid);

    until(&mut s, 100);
    call(&mut s, ME, "drive.restart", json!({}));
    assert_eq!((wheel(&s).step_now(), wheel(&s).kmh()), (-181, 0));
    s.advance(FRAME, SEEN);
    until(&mut s, -1);
    assert_eq!(wheel(&s).countdown(), Some(1));
    until(&mut s, 1);
    assert_eq!(wheel(&s).countdown(), None);
    // The gas has been held all the time.
    until(&mut s, 60);
    assert!(wheel(&s).kmh() > 5);
}

/// While somebody drives, the clock and the wheel are theirs. The person at the app can always stop it.
#[test]
fn others_wait_until_the_drive_is_over() {
    let mut s = driving();
    for (name, params) in [
        ("playback.seek", json!({ "at": { "step": 5 } })),
        ("playback.play", json!({})),
        ("playback.step", json!({ "steps": 1 })),
        ("drive.start", json!({})),
        ("drive.hold", json!({ "left": true })),
        ("drive.stop", json!({})),
        ("drive.restart", json!({})),
    ] {
        let before = wheel(&s).step_now();
        let e = refused(&mut s, SCRIPT, name, params);
        assert_eq!(
            (e.kind, e.data[0].1.as_str()),
            (Kind::Busy, Some("driving")),
            "{name}"
        );
        assert_eq!(wheel(&s).step_now(), before);
    }
    let e = refused(&mut s, ME, "playback.seek", json!({ "at": { "step": 5 } }));
    assert_eq!(e.kind, Kind::NotNow, "their own drive");
    // Everything else goes on.
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "silver", "shown": true }),
    );
    assert!(wheel(&s).step_now() > 0);
    call(&mut s, ME, "drive.stop", json!({}));
    call(
        &mut s,
        SCRIPT,
        "playback.seek",
        json!({ "at": { "step": 5 } }),
    );
    assert_eq!(get(&mut s)["state"], "nobody");
    for name in ["drive.stop", "drive.pause", "drive.resume", "drive.restart"] {
        let e = refused(&mut s, ME, name, json!({}));
        assert_eq!(e.kind, Kind::NotNow, "{name}");
    }
    call(&mut s, SCRIPT, "drive.start", json!({}));
    call(&mut s, ME, "drive.stop", json!({}));
    assert_eq!(get(&mut s)["state"], "nobody");
}

/// Another track or another game: the drive is gone, and nothing of it is left.
#[test]
fn a_drive_ends_with_its_track() {
    let mut s = driving();
    s.open_race(Some(made_up::race()));
    let clock = s.state().stage.transport.ticks();
    assert!(!s.state().drive.is_on() && clock == 0.0);
    s.press(A);
    call(&mut s, ME, "drive.start", json!({}));
    s.close_game();
    assert!(!s.state().drive.is_on());
    let e = refused(&mut s, ME, "drive.start", json!({}));
    assert_eq!((e.kind, &e.data[0].1), (Kind::NotNow, &json!("track")));
    // One that cannot be driven says why, and the person hears of it.
    let studio = Shell::default();
    let mut race = made_up::unread_race();
    race.grounds = Default::default();
    studio.studio().bring_race(Some(race), None);
    let is = call(&mut studio.session(), ME, "drive.start", json!({}));
    studio.answer_asks(|| true);
    let job = call(
        &mut studio.session(),
        ME,
        "jobs.get",
        json!({ "job": is["job"] }),
    );
    assert_eq!(job["state"], "failed");
    let said = studio.take_problems();
    assert!(
        said[0].message.starts_with("This track cannot be driven"),
        "{said:?}"
    );
}

/// Before the "go" there is nothing to keep, and trying costs nothing.
#[test]
fn what_cannot_be_kept_is_not_lost() {
    let mut s = session();
    call(&mut s, ME, "drive.start", json!({}));
    s.advance(FRAME, SEEN);
    until(&mut s, -100);
    let e = refused(&mut s, ME, "drive.stop", json!({ "keep": true }));
    assert_eq!(e.kind, Kind::NotNow, "{e}");
    assert!(s.state().drive.is_on(), "it goes on");
    until(&mut s, 30);
    // Given up in the middle: a ghost without a time.
    let kept = call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    assert_eq!(kept["ghost"], "g1", "no number was lost");
    let is = call(&mut s, ME, "ghosts.get", json!({ "ghost": "g1" }));
    assert!(is["time_raw"].is_null());
    let ended = s.state().ended.clone().expect("a drive");
    assert_eq!((ended.time_raw, ended.won), (None, None));
    assert_eq!(s.state().focus().map(|f| f.0), ended.ghost);
}

/// A ghost's drive is somebody else's from any moment on, if its buttons give just that drive.
#[test]
fn a_ghost_can_be_taken_over() {
    let mut s = driving();
    until(&mut s, 300);
    call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    let at = |step: f64| json!({ "ghost": "g1", "at": { "step": step } });
    let e = refused(&mut s, ME, "drive.take_over", at(100.0));
    assert_eq!(e.kind, Kind::NotReady, "not checked yet");
    finish_jobs(&mut s);
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": "g1", "offset_steps": 40 }),
    );
    let gold = json!({ "ghost": "gold", "at": { "step": 10 } });
    let e = refused(&mut s, ME, "drive.take_over", gold);
    assert_eq!(
        (e.kind.name(), &e.data[1].1),
        ("needs_buttons", &json!("medal"))
    );
    assert_eq!(
        refused(&mut s, ME, "drive.take_over", at(5000.0)).kind,
        Kind::Invalid
    );

    call(
        &mut s,
        ME,
        "playback.seek",
        json!({ "at": { "step": 160 } }),
    );
    let there = s.state().focus_position().expect("the ghost");
    let is = call(&mut s, ME, "drive.take_over", at(160.0));
    assert_eq!(get(&mut s)["state"], "preparing");
    finish_jobs(&mut s);
    let job = call(&mut s, ME, "jobs.get", json!({ "job": is["job"] }));
    assert_eq!(job["state"], "done");
    let w = wheel(&s);
    // Its own step, 40 before the timeline's, and the car where the ghost was.
    assert_eq!((w.step_now(), w.status()), (120, Status::Paused));
    let apart = (0..3).map(|k| (w.position()[k] - there[k]).abs());
    assert!(
        apart.fold(0.0, f32::max) < 0.02,
        "{:?} {there:?}",
        w.position()
    );
    s.advance(FRAME, SEEN);
    assert_eq!(wheel(&s).step_now(), 120, "it waits");
    s.press(Buttons::BRAKE);
    until(&mut s, 200);
    let all = wheel(&s).drive().buttons();
    assert_eq!((all[181 + 119], all[181 + 121]), (A, Buttons::BRAKE));
    call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    let file = s.state().file_of(2).expect("kept");
    assert_eq!(verdict(&file), Verdict::Same);
}

/// Buttons that belong to another recording are not believed, and a file that only lost them is still a ghost.
#[test]
fn what_is_behind_the_records_is_looked_at() {
    let mut s = driving();
    until(&mut s, 200);
    call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    let good = s.state().file_of(1).expect("kept");
    let ghost = Ghost::decode(&good).expect("a ghost");
    let end = ghost.stream_offset() + ghost.stream_len();
    let mut damaged = good.clone();
    let last = damaged.len() - 1;
    damaged[last] ^= 1;
    let mut newer = good[..good.len() - 20].to_vec();
    newer[end + 8] = 9;
    let sum = tmds_core::rom::sha1(&newer);
    newer.extend(sum);
    let mut leftovers = good[..end].to_vec();
    leftovers.extend(b"PRIVATE");
    for (n, (file, state, kept)) in [
        (&damaged, "damaged", damaged.len()),
        (&newer, "newer", newer.len()),
        (&leftovers, "plain_file", end),
    ]
    .into_iter()
    .enumerate()
    {
        let from = json!({ "from": { "bytes": to_base64(file) } });
        call(&mut s, SCRIPT, "ghosts.import", from);
        finish_jobs(&mut s);
        let g = json!({ "ghost": format!("g{}", n + 2) });
        let is = call(&mut s, SCRIPT, "ghosts.get", g);
        assert_eq!(is["buttons"]["state"], state);
        assert_eq!(s.state().file_of(n as u32 + 2).map(|f| f.len()), Some(kept));
    }
    assert_eq!(s.state().file_of(2), Some(damaged), "every byte");
}

/// The rule is the game's: as fast as gold is not gold.
#[test]
fn a_medal_has_to_be_beaten() {
    let s = session();
    let race = s.state().race.as_ref().expect("a race");
    let of = |m: Medal| race.driver(m.into()).and_then(|d| d.time_raw());
    let gold = of(Medal::Gold).expect("a time") as i32;
    let bronze = of(Medal::Bronze).expect("a time") as i32;
    assert_eq!(race.grade(gold - 1), Some(Grade::Gold));
    assert_eq!(race.grade(gold), Some(Grade::Silver));
    assert_eq!(
        (race.grade(bronze - 1), race.grade(bronze)),
        (Some(Grade::Bronze), None)
    );
}
