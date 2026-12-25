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

/// The person gets to the wheel, and the race begins.
fn start(s: &mut Session, params: Json) {
    call(s, ME, "drive.start", params);
    for _ in 0..10 {
        // The host's turn: time, then work.
        s.advance(FRAME, SEEN);
        s.start_jobs();
        if s.state().drive.wheel().is_some_and(Wheel::has_begun) {
            return;
        }
    }
    panic!("it never begins: {}", get(s));
}

/// The person at the wheel, some steps after the start.
fn driving() -> Session {
    let mut s = session();
    start(&mut s, json!({}));
    s.press(A);
    until(&mut s, 20);
    s
}

/// With the gas held to the end.
fn to_the_finish(s: &mut Session) -> i32 {
    s.press(A);
    for _ in 0..20_000 {
        if wheel(s).status() == Status::Over {
            return wheel(s).finish_raw().expect("a time");
        }
        s.advance(FRAME, SEEN);
    }
    panic!("never over: {}", get(s));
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
        (&json!("paused"), &json!(-181), &json!("c1"))
    );
    call(&mut s, SCRIPT, "drive.hold", json!({ "accelerate": true }));
    // Its clock is everybody's: the ghosts are at the same step.
    let at = call(&mut s, SCRIPT, "drive.step", json!({ "steps": 281 }));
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
        call(&mut s, SCRIPT, "drive.step", json!({ "steps": 50 }));
    }
    let now = get(&mut s);
    let finish = now["finish_time_raw"].as_i64().expect("a time");
    assert_eq!(now["race_time_raw"], json!(finish), "the clock stops");
    let events = now["events"].as_array().expect("a list");
    let kinds: Vec<&str> = events.iter().filter_map(|e| e["event"].as_str()).collect();
    assert_eq!(kinds.first(), Some(&"started"));
    let last = events.last().expect("the finish");
    assert_eq!(
        (&last["place"], &last["time_raw"]),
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
        (&own["name"], &own["skin"], &own["finish_time_raw"]),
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
    assert_eq!(file["has_buttons"], true);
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
        start(&mut s, json!({ "skin": 1 }));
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
        // Exactly as far as the others, and all of them by going back, which their files say.
        let over = wheel(&s).step_now() - 259;
        call(&mut s, ME, "drive.pause", json!({}));
        call(&mut s, ME, "drive.back", json!({ "steps": over }));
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
    // Somebody is in the middle of it: a page asks before it is left. Not in the countdown, where nothing is lost.
    let mut s = driving();
    call(&mut s, ME, "drive.restart", json!({}));
    call(&mut s, ME, "drive.resume", json!({}));
    assert!(!s.state().is_on_the_way());
    until(&mut s, 5);
    assert!(s.state().is_on_the_way());
    s.let_go(true);
    assert!(s.state().is_on_the_way(), "also while it is paused");
    // Whoever drives by commands needs no picture.
    let mut s = session();
    call(&mut s, SCRIPT, "drive.start", json!({}));
    call(&mut s, SCRIPT, "drive.resume", json!({}));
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
        (
            w.step_now(),
            w.seen(CarCamera::Near, false),
            w.kmh(),
            w.position(),
            car,
        )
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
        ("drive.step", json!({ "steps": 1 })),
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
    start(&mut s, json!({}));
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
    for _ in 0..3 {
        studio.session().advance(FRAME, SEEN);
        studio.session().start_jobs();
        studio.answer_asks(|| true);
    }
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
    start(&mut s, json!({}));
    until(&mut s, -100);
    let e = refused(&mut s, ME, "drive.stop", json!({ "keep": true }));
    assert_eq!(e.kind, Kind::NotNow, "{e}");
    assert!(s.state().drive.is_on(), "it goes on");
    until(&mut s, 30);
    // Given up in the middle: a ghost without a time.
    let kept = call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    assert_eq!(kept["ghost"], "g1", "no number was lost");
    let is = call(&mut s, ME, "ghosts.get", json!({ "ghost": "g1" }));
    assert!(is["finish_time_raw"].is_null());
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
    for _ in 0..2 {
        s.advance(FRAME, SEEN);
    }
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

/// Whatever takes a finished drive away, it can still be kept.
#[test]
fn a_finished_drive_is_never_lost() {
    type Take = fn(&mut Session);
    let take_away: [(&str, Take); 5] = [
        ("restart", |s| drop(call(s, ME, "drive.restart", json!({})))),
        ("back", |s| {
            drop(call(s, ME, "drive.back", json!({ "steps": 400 })))
        }),
        ("start", |s| drop(call(s, ME, "drive.start", json!({})))),
        ("track", |s| s.open_race(Some(made_up::race()))),
        ("leave", |s| drop(call(s, ME, "drive.stop", json!({})))),
    ];
    for (what, take_away) in take_away {
        let mut s = session();
        s.set_today(Some(20_000));
        start(&mut s, json!({}));
        let time = to_the_finish(&mut s);
        assert_eq!(s.state().unsaved(), ["your last drive"], "{what}");
        let file = crate::drive::file_of(wheel(&s), Some(20_000)).expect("a file");
        take_away(&mut s);
        let last = s
            .state()
            .last
            .clone()
            .unwrap_or_else(|| panic!("{what}: lost"));
        assert_eq!(
            (last.time_raw, last.declined),
            (Some(time), what == "leave")
        );
        // Who has left it on purpose is not warned.
        let names = if what == "leave" { 0 } else { 1 };
        assert_eq!(s.state().unsaved().len(), names, "{what}");
        assert_eq!(get(&mut s)["last"]["finish_time_raw"], time);
        let kept = call(&mut s, ME, "drive.keep_last", json!({}));
        assert_eq!(kept["ghost"], "g1", "{what}");
        assert!(s.state().last.is_none());
        let again = s.state().file_of(1).expect("kept");
        assert!(again == file, "{what}: the same file");
        assert_eq!(
            (verdict(&again), s.state().day_of(1)),
            (Verdict::Same, Some(20_000))
        );
        assert_eq!(s.state().unsaved(), ["Drive 1"]);
        let e = refused(&mut s, ME, "drive.keep_last", json!({}));
        assert_eq!(e.kind, Kind::NotNow);
    }
    // One that is kept already is not offered again, and neither is one without a finish.
    let mut s = driving();
    call(&mut s, ME, "drive.restart", json!({}));
    assert!(s.state().last.is_none());
    to_the_finish(&mut s);
    call(&mut s, ME, "drive.restart", json!({ "keep": true }));
    assert!(s.state().last.is_none() && s.state().doc.has(1));
}

/// The last undo of a kept drive can be taken back.
#[test]
fn an_undone_drive_comes_back() {
    let mut s = driving();
    call(
        &mut s,
        ME,
        "drive.stop",
        json!({ "keep": true, "name": "Mine" }),
    );
    finish_jobs(&mut s);
    let file = s.state().file_of(1);
    call(&mut s, ME, "edit.undo", json!({}));
    assert!(!s.state().doc.has(1));
    assert_eq!(s.state().unsaved(), ["Mine"], "it is nowhere else");
    call(&mut s, ME, "drive.bring_back", json!({}));
    assert_eq!(s.state().doc.name(GhostKey::Number(1)), Some("Mine"));
    assert_eq!(s.state().file_of(1), file);
    assert_eq!(
        s.state().checks.get(&1),
        Some(&Check::Same),
        "known already"
    );
    let e = refused(&mut s, ME, "drive.bring_back", json!({}));
    assert_eq!(e.kind, Kind::NotNow);
    // And once more.
    call(&mut s, ME, "edit.undo", json!({}));
    assert_eq!(s.state().undone.len(), 1);
    // The host has the same one after all: then nobody has to bring it back.
    let file = file.expect("a file");
    s.bring_ghost("Mine", &file).expect("fits");
    assert!(s.state().undone.is_empty() && !s.has_unsaved());
}

/// Each of several undone drives can come back, from any track and after the game was closed, and is spoken of until somebody lets it go.
#[test]
fn no_undone_drive_is_forgotten() {
    let mut s = driving();
    for n in 1..=3 {
        until(&mut s, 25 + n);
        call(&mut s, ME, "drive.restart", json!({ "keep": true }));
        until(&mut s, 5);
        // As if a host had stored them.
        s.set_stored(n as u32, Stored::Kept, true);
    }
    call(&mut s, ME, "drive.stop", json!({ "keep": false }));
    let files = [1, 2, 3].map(|n| s.state().file_of(n));
    assert!(!s.has_unsaved());
    for _ in 0..3 {
        call(&mut s, ME, "edit.undo", json!({}));
    }
    let all = ["Drive 3", "Drive 2", "Drive 1"];
    assert_eq!(
        (s.state().unsaved(), s.has_unsaved()),
        (all.map(String::from).to_vec(), true)
    );
    s.close_game();
    assert_eq!(s.unsaved(), all, "and without a game");
    s.bring_drives_back();
    s.open_race(Some(made_up::race()));
    s.mark_saved(2);
    assert_eq!(s.unsaved(), ["Drive 3", "Drive 1"], "one is a file");
    for n in 1..=3 {
        let back = call(&mut s, ME, "drive.bring_back", json!({}));
        assert_eq!(back["ghost"], format!("g{n}"), "the last one first");
    }
    assert_eq!([1, 2, 3].map(|n| s.state().file_of(n)), files);
    let e = refused(&mut s, ME, "drive.bring_back", json!({}));
    assert_eq!(e.kind, Kind::NotNow);
    call(&mut s, ME, "edit.undo", json!({}));
    assert_eq!(s.state().undone.len(), 1);
    s.let_undone_go();
    assert_eq!(s.unsaved(), ["Drive 1"], "that one is there");
}

/// A drive in the host's recycle bin is not lost, so nobody is asked about it; deleted there, nothing brings it back.
#[test]
fn a_binned_drive_is_safe_until_it_is_deleted() {
    let mut s = driving();
    until(&mut s, 25);
    call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    call(
        &mut s,
        SCRIPT,
        "ghosts.set",
        json!({ "ghosts": "g1", "skin": 2 }),
    );
    assert_eq!(s.hands(1).moved, Some(ME));
    call(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "g1" }));
    assert_eq!(s.hands(1).moved, Some(SCRIPT));
    call(&mut s, SCRIPT, "edit.undo", json!({}));
    call(&mut s, SCRIPT, "edit.undo", json!({}));
    // On the track it stays, whatever happens in the storage.
    s.is_gone_for_good(1);
    call(&mut s, ME, "edit.undo", json!({}));
    assert_eq!((s.hands(1).moved, s.state().undone.len()), (Some(ME), 1));
    assert_eq!(s.unsaved(), ["Drive 1"]);
    s.set_safe([1].into(), [].into());
    assert!(s.unsaved().is_empty() && !s.has_unsaved() && s.state().is_binned(1));
    // It could not be moved there: still in the library, it is not lost either.
    s.set_safe([].into(), [1].into());
    assert!(s.unsaved().is_empty() && !s.has_unsaved());
    assert!(s.state().is_still_kept(1) && !s.state().is_binned(1));
    s.set_safe([].into(), [].into());
    assert_eq!(s.unsaved(), ["Drive 1"]);
    s.is_gone_for_good(1);
    assert!(s.state().undone.is_empty() && !s.state().can_redo);
    let redone = call(&mut s, ME, "edit.redo", json!({}));
    assert_eq!(
        (redone["redone"].clone(), s.state().doc.has(1)),
        (Json::Null, false)
    );
}

/// Closing the game takes the ghosts, but not the drives for good.
#[test]
fn kept_drives_outlive_their_game() {
    let mut s = driving();
    call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    call(
        &mut s,
        ME,
        "ghosts.set",
        json!({ "ghosts": "g1", "name": "Mine", "skin": 7 }),
    );
    let file = s.state().file_of(1);
    // Closed twice, as when another one is shown.
    s.close_game();
    s.close_game();
    assert!(!s.state().doc.has(1));
    assert_eq!(s.drive_names(), ["Mine"]);
    // The state knows nothing of those that wait.
    assert!(s.state().unsaved().is_empty());
    assert_eq!((s.unsaved(), s.has_unsaved()), (vec!["Mine".into()], true));
    s.bring_drives_back();
    s.open_race(Some(made_up::race()));
    assert_eq!(
        (s.drive_names(), s.state().file_of(1)),
        (vec!["Mine".to_owned()], file)
    );
    assert_eq!(s.state().unsaved(), ["Mine"]);
    let undone = call(&mut s, ME, "edit.undo", json!({}));
    assert!(undone["undone"].is_null(), "it is how things begin");
    // As a file it is nobody's worry any more.
    s.mark_saved(1);
    assert!(s.state().unsaved().is_empty());
    s.close_game();
    s.forget_drives();
    s.bring_drives_back();
    assert!(s.drive_names().is_empty() && !s.state().doc.has(1));
}

/// A host with a storage: what it has stored is nobody's worry, and what it brings is how things are.
#[test]
fn a_host_that_stores_drives() {
    let mut s = driving();
    s.drives_are_named(6);
    call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    let kept = s.take_kept();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        s.state().unsaved(),
        ["Drive 7"],
        "until the host has done it"
    );
    s.set_stored(1, Stored::Waits, true);
    assert_eq!(s.state().unsaved(), ["Drive 7"]);
    s.set_stored(1, Stored::Kept, true);
    assert_eq!(
        (s.state().unsaved().len(), s.state().stored(1)),
        (0, Some(Stored::Kept))
    );
    s.set_stored(1, Stored::Open { can: true }, true);
    assert_eq!(s.state().unsaved(), ["Drive 7"], "not any more");
    // One that somebody has as a file is not lost with the project.
    s.set_stored(1, Stored::Open { can: true }, false);
    assert!(s.state().unsaved().is_empty());
    s.set_stored(1, Stored::Open { can: true }, true);
    s.mark_saved(1);
    s.set_stored(1, Stored::Open { can: false }, true);
    assert!(s.state().unsaved().is_empty(), "it stays saved");

    // What is stored does not wait for the next game: the host brings it.
    s.set_stored(1, Stored::Kept, true);
    let file = s.state().file_of(1).expect("a file");
    s.close_game();
    assert!(s.drive_names().is_empty());
    let e = s.bring_ghost("Mine", &file).expect_err("no race is open");
    assert_eq!(e.kind, Kind::NotNow);
    s.open_race(Some(made_up::race()));
    assert!(s.bring_ghost("Mine", &file[..40]).is_err());
    let n = s.bring_ghost("Mine", &file).expect("fits");
    assert!(n > 1, "a number is never used twice");
    assert_eq!(s.state().doc.name(GhostKey::Number(n)), Some("Mine"));
    assert_eq!(s.state().file_of(n), Some(file.clone()));
    assert!(s.take_kept().is_empty() && s.state().unsaved().is_empty());
    let undone = call(&mut s, ME, "edit.undo", json!({}));
    assert!(undone["undone"].is_null() && s.state().doc.has(n));
    finish_jobs(&mut s);
    assert_eq!(s.state().checks.get(&n), Some(&Check::Same));
}

/// More than a few would fill the track.
#[test]
fn only_the_newest_kept_drives_stay_shown() {
    let mut s = driving();
    for n in 0..7 {
        until(&mut s, 25 + n);
        call(&mut s, ME, "drive.restart", json!({ "keep": true }));
        until(&mut s, 5);
    }
    let shown: Vec<u32> = (1..=7).filter(|n| s.state().doc.shown(*n)).collect();
    assert_eq!(shown, [3, 4, 5, 6, 7]);
    // One step for both.
    call(&mut s, ME, "edit.undo", json!({}));
    assert!(s.state().doc.shown(2) && !s.state().doc.has(7));
}

/// Somebody who thinks between two calls loses nothing: the clock runs when it is told to.
#[test]
fn a_programs_drive_waits_for_it() {
    let think = |s: &mut Session| {
        for _ in 0..300 {
            s.advance(FRAME, Report::default());
        }
    };
    let mut s = session();
    call(&mut s, SCRIPT, "drive.start", json!({}));
    think(&mut s);
    assert_eq!(
        (wheel(&s).step_now(), &get(&mut s)["state"]),
        (-181, &json!("paused"))
    );
    call(&mut s, SCRIPT, "drive.hold", json!({ "accelerate": true }));
    think(&mut s);
    call(&mut s, SCRIPT, "drive.step", json!({ "steps": 200 }));
    call(&mut s, SCRIPT, "drive.restart", json!({}));
    think(&mut s);
    assert_eq!(wheel(&s).step_now(), -181, "a restart starts no clock");
    call(&mut s, SCRIPT, "drive.resume", json!({}));
    think(&mut s);
    let there = wheel(&s).step_now();
    assert!(there > -100);
    call(&mut s, SCRIPT, "drive.restart", json!({}));
    think(&mut s);
    assert!(wheel(&s).step_now() > -100, "nor does it stop one");
    // Its program goes, and so does it.
    s.caller_left(Caller::Connection(2));
    assert!(s.state().drive.is_on());
    s.caller_left(SCRIPT);
    assert!(!s.state().drive.is_on());

    // The person has paused before the picture was there.
    let is = call(&mut s, ME, "drive.start", json!({}));
    for (name, params) in [
        ("drive.pause", json!({})),
        ("drive.step", json!({ "steps": 1 })),
    ] {
        let e = refused(&mut s, ME, name, params);
        assert_eq!(
            (e.kind, &e.data[0].1),
            (Kind::NotReady, &is["job"]),
            "{name}"
        );
    }
    let unready = Report {
        ready_to_drive: false,
        ..SEEN
    };
    for _ in 0..3 {
        s.advance(FRAME, unready);
        s.start_jobs();
    }
    call(&mut s, ME, "drive.pause", json!({}));
    for _ in 0..50 {
        s.advance(FRAME, SEEN);
    }
    assert_eq!(
        (wheel(&s).step_now(), wheel(&s).status()),
        (-181, Status::Paused)
    );
    s.press(A);
    until(&mut s, -170);
}

/// A step that ends early says how far it got, and why.
#[test]
fn a_step_tells_how_far_it_got() {
    let mut s = session();
    call(&mut s, SCRIPT, "drive.start", json!({}));
    call(
        &mut s,
        SCRIPT,
        "drive.hold",
        json!({ "accelerate": true, "up": true }),
    );
    let on = call(&mut s, SCRIPT, "drive.step", json!({ "steps": 10_000 }));
    assert_eq!(on["state"], "over");
    let driven = on["driven"].as_i64().expect("a number");
    assert_eq!(on["step"], (driven - 181) as f64);
    let back = call(&mut s, SCRIPT, "drive.step", json!({ "steps": -10_000 }));
    assert_eq!(
        (&back["driven"], &back["state"]),
        (&json!(-driven), &json!("paused"))
    );
    let mut s = Session::default();
    s.open_race(Some(made_up::crowded_race()));
    call(&mut s, SCRIPT, "drive.start", json!({}));
    call(&mut s, SCRIPT, "drive.hold", json!({ "accelerate": true }));
    let on = call(&mut s, SCRIPT, "drive.step", json!({ "steps": 10_000 }));
    assert_eq!(on["state"], "refused");
    assert!(get(&mut s)["refused_piece"].is_u64());
}

/// After the last lap the game arms its checkpoints again. A car that rolls through one after the finish has no split for it.
#[test]
fn nothing_counts_after_the_finish() {
    let mut s = Session::default();
    s.open_race(Some(made_up::laps_race()));
    call(&mut s, SCRIPT, "drive.start", json!({}));
    let drive = |s: &mut Session, gas: bool, done: &dyn Fn(&Wheel) -> bool| {
        let held = json!({ "accelerate": gas, "brake": !gas });
        call(s, SCRIPT, "drive.hold", held);
        for _ in 0..5000 {
            if done(wheel(s)) {
                return;
            }
            call(s, SCRIPT, "drive.step", json!({ "steps": 1 }));
        }
        panic!("never gets there: {}", get(s));
    };
    // Through all of it, and backwards again.
    drive(&mut s, true, &|w| w.position()[2] > 8.0 * 32.0);
    drive(&mut s, false, &|w| w.status() == Status::Over);
    let marks = wheel(&s).drive().marks();
    let finish = marks.iter().position(|m| m.events.finish.is_some());
    let after = &marks[finish.expect("finished") + 1..];
    assert!(
        after.iter().any(|m| m.events.checkpoints != 0),
        "it rolls through one"
    );
    let now = get(&mut s);
    let events = now["events"].as_array().expect("a list");
    let told: Vec<&Json> = events.iter().filter(|e| e["event"] == "split").collect();
    assert_eq!(
        (told.len(), &told[2]["place"]),
        (3, &json!({ "kind": "finish" })),
        "{now}"
    );
    assert_eq!(now["last_split"]["place"], json!({ "kind": "finish" }));
}

/// Pictures between the updates: the car glides, one update later, and the drive is the same.
#[test]
fn a_smooth_picture_changes_no_drive() {
    let drive = |smooth: bool| {
        let mut s = session();
        call(&mut s, ME, "playback.set", json!({ "smooth": smooth }));
        start(&mut s, json!({ "skin": 1 }));
        s.press(A);
        until(&mut s, 60);
        let mut seen = Vec::new();
        for _ in 0..48 {
            s.advance(FRAME, SEEN);
            let w = wheel(&s);
            seen.push((
                w.position()[2],
                w.seen(CarCamera::Near, false).view.eye[2],
                s.state().stage.transport.moment(),
            ));
            assert!(w.car(&made_up::rig()).is_some());
        }
        until(&mut s, 100);
        call(&mut s, ME, "drive.pause", json!({}));
        let over = wheel(&s).step_now() - 100;
        if over > 0 {
            call(&mut s, ME, "drive.back", json!({ "steps": over }));
        }
        assert_eq!(
            s.state().stage.transport.ticks(),
            100.0,
            "a pause shows the last one"
        );
        call(&mut s, ME, "drive.stop", json!({ "keep": true }));
        (seen, s.state().file_of(1))
    };
    let ((steps, a), (glides, b)) = (drive(false), drive(true));
    assert!(a == b);
    let standing = |all: &[(f32, f32, f64)]| all.windows(2).filter(|w| w[0].0 == w[1].0).count();
    assert!(standing(&steps) > 20, "2.4 pictures for each update");
    assert_eq!(standing(&glides), 0);
    // How far it goes from picture to picture is nearly the same each time, for the car, the camera and the clock.
    let ways = |k: fn(&(f32, f32, f64)) -> f64| {
        let all = glides.windows(2).map(|w| (k(&w[1]) - k(&w[0])).abs());
        all.fold((f64::MAX, 0.0f64), |(lo, hi), d| (lo.min(d), hi.max(d)))
    };
    for (what, k) in [
        ("car", (|p| f64::from(p.0)) as fn(&(f32, f32, f64)) -> f64),
        ("camera", |p| f64::from(p.1)),
        ("clock", |p| p.2),
    ] {
        let (lo, hi) = ways(k);
        assert!(lo > 0.0 && hi < lo * 2.0, "{what}: {lo} to {hi}");
    }
    // At most one update behind.
    for ((_, _, now), (_, _, late)) in steps.iter().zip(&glides) {
        assert!((0.0..=1.0).contains(&(now - late)), "{now} {late}");
    }
}

/// Seen from each camera the car never trembles: where the camera is, seen from the car, hardly changes from picture to picture while both move.
#[test]
fn every_camera_glides_with_the_car_that_is_driven() {
    let mut s = session();
    call(&mut s, ME, "playback.set", json!({ "smooth": true }));
    start(&mut s, json!({}));
    s.press(A | Buttons::LEFT);
    until(&mut s, 60);
    for camera in CarCamera::ALL {
        let mut before: Option<([f32; 3], [f32; 3])> = None;
        for _ in 0..60 {
            s.advance(FRAME, SEEN);
            let w = wheel(&s);
            let (car, eye) = (w.position(), w.seen(camera, false).view.eye);
            let from: [f32; 3] = std::array::from_fn(|k| eye[k] - car[k]);
            if let Some((c, f)) = before.replace((car, from)) {
                let far = |a: [f32; 3], b: [f32; 3]| {
                    let sum: f32 = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum();
                    sum.sqrt()
                };
                let (moved, trembled) = (far(car, c), far(from, f));
                assert!(moved > 0.01, "it drives: {moved}");
                assert!(trembled < moved * 0.6, "{camera:?}: {trembled} of {moved}");
            }
        }
    }
}

/// In the physics lab nobody looks from the bumper. So "next" leaves it out there, and nobody is on it when the lab is closed.
#[test]
fn the_next_camera_in_the_lab_is_never_the_bumper() {
    use CarCamera::{Bumper, Far, Near};
    let mut s = driving();
    until(&mut s, 60);
    let next = |s: &mut Session| {
        let before = s.state().driver_sees().expect("a car");
        call(s, ME, "camera.choose", json!({ "camera": "next" }));
        assert_ne!(s.state().driver_sees(), Some(before), "it does something");
        s.state().stage.cameras.camera
    };
    call(&mut s, ME, "physics.open", json!({}));
    assert_eq!([(); 3].map(|()| next(&mut s)), [Far, Near, Far]);
    call(&mut s, ME, "physics.close", json!({}));
    assert_eq!([(); 3].map(|()| next(&mut s)), [Near, Bumper, Far]);
    // Chosen before, it stays chosen until somebody asks for the next one.
    call(&mut s, ME, "camera.choose", json!({ "camera": "bumper" }));
    call(&mut s, ME, "physics.open", json!({}));
    assert_eq!(s.state().stage.cameras.camera, Bumper);
    assert_eq!(next(&mut s), Far);
}

/// Another camera is there at once, also while the car waits, and it is where it would have been all along. The drive does not notice.
#[test]
fn a_camera_can_be_changed_at_any_time() {
    let drive = |changes: bool| {
        let mut s = driving();
        for step in [40, 80, 120, 150] {
            until(&mut s, step);
            if changes {
                call(&mut s, ME, "camera.choose", json!({ "camera": "next" }));
            }
        }
        call(&mut s, ME, "drive.pause", json!({}));
        let over = wheel(&s).step_now() - 150;
        if over > 0 {
            call(&mut s, ME, "drive.back", json!({ "steps": over }));
        }
        s
    };
    let (mut a, b) = (drive(true), drive(false));
    assert_eq!(a.state().stage.cameras.camera, CarCamera::Bumper);
    assert_eq!(b.state().stage.cameras.camera, CarCamera::Near);
    let all = |s: &Session| CarCamera::ALL.map(|c| wheel(s).seen(c, false));
    assert_eq!(all(&a), all(&b));
    let [near, bumper, far] = all(&a);
    assert!(near != bumper && bumper != far && bumper.on_board && !far.on_board);
    // Going back needs no step either.
    call(&mut a, ME, "drive.back", json!({ "steps": 60 }));
    assert_ne!(all(&a), all(&b));
    // What it does by itself is for whoever drives, unless somebody says else.
    let is = call(
        &mut a,
        ME,
        "camera.choose",
        json!({ "when": "driving", "finish": false, "jumps": false }),
    );
    assert_eq!(
        (&is["driving"]["finish"], &is["watching"]["reversing"]),
        (&json!(false), &json!(true))
    );
    let is = call(
        &mut a,
        ME,
        "camera.choose",
        json!({ "when": "driving", "finish": null }),
    );
    assert_eq!(
        (&is["driving"]["finish"], &is["driving"]["jumps"]),
        (&json!(true), &json!(false))
    );
}

/// What was chosen holds from the first step on, also for the steps that a ghost was driven before somebody took it over.
#[test]
fn the_choice_holds_from_the_first_step_on() {
    let mut s = session();
    call(
        &mut s,
        ME,
        "camera.choose",
        json!({ "when": "driving", "jumps": false }),
    );
    call(&mut s, ME, "drive.start", json!({}));
    while s.state().drive.wheel().is_none() {
        s.advance(FRAME, SEEN);
        s.start_jobs();
    }
    let habits = wheel(&s).following.habits;
    assert_eq!(habits, s.state().stage.cameras.driving);
    assert!(!habits.jumps && habits.loops);
    // A program without a window goes step by step, and no time goes by between its calls.
    let set = json!({ "when": "driving", "jumps": true, "boosts": false });
    call(&mut s, ME, "camera.choose", set);
    call(&mut s, ME, "drive.step", json!({ "steps": 1 }));
    let habits = wheel(&s).following.habits;
    assert_eq!(habits, s.state().stage.cameras.driving);
    assert!(habits.jumps && !habits.boosts);
}

/// What is heard of a step comes with the cameras of that step.
#[test]
fn the_cameras_go_with_what_is_heard() {
    let mut s = driving();
    until(&mut s, 60);
    let mut after = None;
    let mut all = 0;
    for _ in 0..60 {
        s.advance(1.0 / 20.0, SEEN);
        let w = wheel(&s);
        let (now, _, new) = w.heard(after);
        let new: Vec<_> = new.collect();
        for (m, rig) in &new {
            let near = w.following.cameras.near;
            let far = rig
                .of(false)
                .shot(&w.following.cameras, CarCamera::Near)
                .matrix
                .position;
            let apart = tmds_sim::math::length(tmds_sim::math::sub(far, m.frame.position));
            assert!(apart < near.distance * 2, "{apart}");
        }
        let (m, rig) = new.last().expect("some");
        assert_eq!(rig.of(false), w.rig(false));
        // The last one is of the car as it stands there now.
        assert_eq!(m.frame.position, w.place(0).expect("here").at);
        all += new.len();
        after = Some(now);
    }
    assert!(all > 150, "{all}");
}

/// At the finish the camera stays, unless it is told not to.
#[test]
fn the_camera_stays_at_the_finish() {
    for stays in [true, false] {
        let mut s = session();
        call(
            &mut s,
            ME,
            "camera.choose",
            json!({ "when": "driving", "finish": stays }),
        );
        start(&mut s, json!({}));
        to_the_finish(&mut s);
        // The car has rolled out since.
        let w = wheel(&s);
        let (car, eye) = (w.position(), w.seen(CarCamera::Near, false).view.eye);
        let far = (0..3).map(|k| (car[k] - eye[k]).powi(2)).sum::<f32>();
        assert_eq!(far.sqrt() > 20.0, stays, "{}", far.sqrt());
    }
}

/// What can be taken over, and what became of a ghost that is gone.
#[test]
fn not_everything_can_be_taken_over() {
    let mut s = session();
    start(&mut s, json!({}));
    to_the_finish(&mut s);
    call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    finish_jobs(&mut s);
    let finish = s
        .state()
        .finish_step(GhostKey::Number(1))
        .expect("it finishes");
    let at = |step: f64| json!({ "ghost": "g1", "at": { "step": step } });
    for late in [finish, finish + 50.0] {
        let e = refused(&mut s, ME, "drive.take_over", at(late));
        assert_eq!(
            (e.kind, &e.data[1].1),
            (Kind::Invalid, &json!(finish - 1.0))
        );
    }
    let wait = |s: &mut Session| {
        for _ in 0..2 {
            s.advance(FRAME, SEEN);
        }
        finish_jobs(s);
    };
    call(&mut s, ME, "drive.take_over", at(finish - 1.0));
    wait(&mut s);
    assert_eq!(
        (wheel(&s).finish_raw(), wheel(&s).status()),
        (None, Status::Paused)
    );
    call(&mut s, ME, "drive.stop", json!({}));
    // Removed while it is being prepared.
    let is = call(&mut s, ME, "drive.take_over", at(100.0));
    // Not by somebody else.
    let e = refused(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "g1" }));
    assert_eq!(e.kind, Kind::Busy);
    call(&mut s, ME, "ghosts.remove", json!({ "ghosts": "g1" }));
    wait(&mut s);
    let job = call(&mut s, ME, "jobs.get", json!({ "job": is["job"] }));
    assert_eq!(
        (&job["state"], &job["error"]["data"]["kind"]),
        (&json!("failed"), &json!("conflict"))
    );
    assert!(!s.state().drive.is_on(), "no other drive instead");
}

/// Trying buttons can wait; somebody at the wheel cannot.
#[test]
fn checks_stand_back_while_somebody_drives() {
    let mut s = driving();
    until(&mut s, 200);
    call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    s.start_jobs();
    let mut check = s.next_slice().expect("the check");
    assert!(check.can_wait() && !check.go(|| false));
    start(&mut s, json!({}));
    s.give_back(check);
    s.start_jobs();
    assert!(s.next_slice().is_none() && !s.has_work() && s.is_busy());
    call(&mut s, ME, "drive.stop", json!({}));
    assert!(s.has_work());
    finish_jobs(&mut s);
    assert_eq!(s.state().checks.get(&1), Some(&Check::Same));
}

#[test]
fn what_is_told_of_buttons_and_paint() {
    let mut s = driving();
    s.press(Buttons::LEFT);
    until(&mut s, 60);
    s.release(Buttons::LEFT);
    until(&mut s, 100);
    call(&mut s, ME, "drive.stop", json!({ "keep": true }));
    let all = call(
        &mut s,
        SCRIPT,
        "ghosts.get_buttons",
        json!({ "ghost": "g1" }),
    );
    assert_eq!(all["first_step"], -181);
    let presses = all["presses"].as_array().expect("a list");
    let named = |n: &str| presses.iter().filter(|p| p["button"] == n).count();
    assert_eq!(
        (presses.len(), named("accelerate"), named("left")),
        (2, 1, 1)
    );
    let left = presses
        .iter()
        .find(|p| p["button"] == "left")
        .expect("held");
    let (from, to) = (&left["from_step"], &left["to_step"]);
    assert!(
        from.as_i64() >= Some(19) && to.as_i64() >= Some(59),
        "{left}"
    );
    let part = json!({ "ghost": "g1", "from_step": 30, "to_step": 40 });
    let part = call(&mut s, SCRIPT, "ghosts.get_buttons", part);
    assert_eq!(part["presses"][0]["from_step"], 30);
    assert_eq!(part["presses"][0]["to_step"], 40);
    let e = refused(
        &mut s,
        SCRIPT,
        "ghosts.get_buttons",
        json!({ "ghost": "gold" }),
    );
    assert_eq!(e.kind, Kind::NeedsButtons);
    let e = refused(
        &mut s,
        SCRIPT,
        "drive.set_keys",
        json!({ "does": "horn", "keys": ["Q"] }),
    );
    assert_eq!(e.kind, Kind::NotAllowed);
    // The paint in the file is the one it wears, also after it was put back.
    let paint = |s: &Session| {
        let file = s.state().file_of(1).expect("kept");
        match read_extra(&file, &Ghost::decode(&file).expect("a ghost")) {
            Extra::Good(b) => b.about.skin,
            _ => panic!("no block"),
        }
    };
    let worn = |s: &Session| {
        let race = s.state().race.as_ref().expect("a race");
        race.entry(GhostKey::Number(1)).expect("there").skin
    };
    for skin in [json!(9), json!(null), json!(4)] {
        call(
            &mut s,
            ME,
            "ghosts.set",
            json!({ "ghosts": "g1", "skin": skin }),
        );
        assert_eq!(paint(&s), Some(worn(&s)), "{skin}");
    }
}

/// The longest ghost fits into a call.
#[test]
fn a_call_has_room_for_the_largest_ghost() {
    let largest = to_base64(&vec![0; crate::own::MAX_FILE]);
    let call = json!({ "from": { "bytes": largest }, "name": "x".repeat(64) });
    assert!(call.to_string().len() + 1000 < MAX_CALL);
}

/// What the trail of the car that is driven is made of: where it is shown, each update once, and the same values as those of the ghost it becomes.
#[test]
fn a_drive_tells_the_way_it_has_come() {
    let mut s = session();
    call(&mut s, SCRIPT, "drive.start", json!({}));
    let hold = json!({ "accelerate": true, "left": true });
    call(&mut s, SCRIPT, "drive.hold", hold);
    call(&mut s, SCRIPT, "drive.step", json!({ "steps": 481 }));
    let all = |s: &Session, by| wheel(s).passed(0, by).collect::<Vec<Passed>>();
    let ways = LineBy::ALL.map(|by| all(&s, by));
    let last = wheel(&s).trail().last;
    let numbers: Vec<u64> = ways[0].iter().map(|p| p.number).collect();
    assert_eq!(numbers, (last - 481..=last).collect::<Vec<_>>());
    assert!(ways[0][0].is_put && ways[0][1..].iter().all(|p| !p.is_put));
    // Only what is new.
    let some: Vec<Passed> = wheel(&s).passed(last - 3, LineBy::Speed).collect();
    assert_eq!(some, ways[0][479..]);
    assert_eq!(wheel(&s).passed(last, LineBy::Speed).count(), 0);

    call(&mut s, SCRIPT, "drive.stop", json!({ "keep": true }));
    let race = s.state().race.as_ref().expect("a race");
    let d = race.driver(GhostKey::Number(1)).expect("kept");
    let n = d.ghost.records().len();
    assert!(n > 290, "{n}");
    for (by, way) in LineBy::ALL.into_iter().zip(&ways) {
        let values = d.values(by);
        // The ghost has not the last update. Nobody knew at the end how it would go on.
        let way = &way[way.len() - n - 1..];
        for i in 20..n - 20 {
            // A drive knows the speed's change until now, a ghost the one around each moment: the same six steps later.
            let late = if by == LineBy::Acceleration { 6 } else { 0 };
            let (a, b) = (way[i].value, values[i - late]);
            let near = match by {
                // A ghost's places are rounded.
                LineBy::Speed => 0.5,
                LineBy::Acceleration => 1.0,
                LineBy::Slide => 0.5,
                LineBy::Height => 0.01,
            };
            assert!((a - b).abs() <= near, "{by:?} at {i}: {a} for {b}");
        }
    }
    let most = ways[0].iter().map(|p| p.value).fold(0.0, f32::max);
    assert!(most > 50.0, "{most}");
    for s in d.path() {
        let p = &ways[0][ways[0].len() - n - 1 + s.steps[0]];
        assert!((0..3).all(|k| (p.at[k] - s.a[k]).abs() < 0.01), "{p:?}");
    }
}

/// After going back, a restart and a return to a checkpoint: nothing of before counts any more, or no way leads to where the car is put.
#[test]
fn a_drive_that_jumps_leaves_no_way_across() {
    let mut s = driving();
    until(&mut s, 200);
    let before = wheel(&s).trail();
    s.advance(FRAME * 3.0, SEEN);
    assert!(wheel(&s).trail().goes_on_from(&before));
    call(&mut s, ME, "drive.back", json!({ "steps": 60 }));
    let back = wheel(&s).trail();
    assert!(!back.goes_on_from(&before));
    call(&mut s, ME, "drive.resume", json!({}));
    until(&mut s, 200);
    // A return, which before the first checkpoint puts the car to the start.
    s.press(Buttons::RESPAWN);
    s.advance(FRAME * 6.0, SEEN);
    s.release(Buttons::RESPAWN);
    s.advance(FRAME * 60.0, SEEN);
    let way: Vec<Passed> = wheel(&s).passed(0, LineBy::Speed).collect();
    let far = |w: &[Passed]| {
        (0..3)
            .map(|k| (w[1].at[k] - w[0].at[k]).powi(2))
            .sum::<f32>()
    };
    let puts: Vec<usize> = (1..way.len()).filter(|i| way[*i].is_put).collect();
    assert_eq!(puts.len(), 1, "{puts:?}");
    assert!(far(&way[puts[0] - 1..]) > 25.0, "it is put far away");
    for (i, w) in way.windows(2).enumerate() {
        assert!(far(w) < 9.0 || w[1].is_put, "{i}: a streak");
    }
    let before = wheel(&s).trail();
    call(&mut s, ME, "drive.restart", json!({}));
    assert!(!wheel(&s).trail().goes_on_from(&before));
    assert!(wheel(&s).passed(0, LineBy::Speed).count() < 5);
    // Another drive is another one, even if it has got farther and all else is the same.
    let mut one = |step| {
        call(&mut s, ME, "drive.stop", json!({ "keep": false }));
        start(&mut s, json!({}));
        until(&mut s, step);
        wheel(&s).trail()
    };
    let (first, second) = (one(50), one(80));
    assert!(second.last > first.last && second.begun == first.begun);
    assert!(!second.goes_on_from(&first));
}

/// Between two updates the car is shown on the straight way from one place to the next: there the trail ends.
#[test]
fn the_way_leads_through_the_car_between_the_updates() {
    let mut s = driving();
    call(&mut s, ME, "playback.set", json!({ "smooth": true }));
    until(&mut s, 100);
    let mut between = 0;
    for _ in 0..200 {
        s.advance(FRAME, SEEN);
        let w = wheel(&s);
        let last: Vec<Passed> = w.passed(w.trail().last - 2, LineBy::Height).collect();
        let t = w.to_go() as f32;
        between += usize::from(t > 0.05 && t < 0.95);
        let car = w.position();
        for (k, car) in car.into_iter().enumerate() {
            let at = last[1].at[k] + (last[0].at[k] - last[1].at[k]) * t;
            let up = last[1].up[k] * LINE_HEIGHT;
            assert!((at - up - car).abs() < 0.02, "{k}: {at} for {car}");
        }
        // And the clock says so.
        let clock = s.state().stage.transport.moment();
        assert!((clock - (w.step_now() as f64 - w.to_go())).abs() < 1.0e-9);
    }
    assert!(between > 100, "{between}");
}
