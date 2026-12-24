//! The session as a whole: the clock, jobs, commands by name, and the registry. Undo by itself is tested in `history`.

use std::sync::Arc;

use serde_json::{Value as Json, json};
use tmds_core::ghosts::{Crossing, Ghost, Medal, RECORDS_PER_SECOND, SplitPoint, TICK, TrackRun};
use tmds_core::tracks::HudTime;

use crate::made_up::{Drive, Playback, SEEN, file, ghost, playback, unread_race};
use crate::*;

fn focus(p: &Playback) -> (GhostKey, Arc<Driver>) {
    let s = p.state();
    s.focus().map(|(k, d)| (k, Arc::clone(d))).expect("a ghost")
}

const GOLD: GhostKey = GhostKey::Medal(Medal::Gold);
const SCRIPT: Caller = Caller::Connection(1);

// --- the clock ----------------------------------------------------------------------------------------------

#[test]
fn the_clock_runs_as_the_games() {
    let mut p = playback();
    assert_eq!(p.state().end(), 349.0, "gold alone");
    assert!(!p.advance(1.0), "paused");
    p.toggle();
    for _ in 0..60 {
        p.advance(1.0 / RECORDS_PER_SECOND);
    }
    assert!((p.ticks() - 60.0).abs() < 1e-3, "{}", p.ticks());
    // Speeds, whatever the length of the frames.
    for (speed, _) in SPEEDS {
        p.seek(0.0);
        p.speed(speed);
        for dt in [0.004, 0.1, 0.016, 0.03] {
            p.advance(dt);
        }
        let expected = 0.15 * speed * RECORDS_PER_SECOND;
        assert!(
            (p.ticks() - expected).abs() < 1e-6,
            "{speed}: {}",
            p.ticks()
        );
    }
    // A hidden tab: the race goes on nearly where it was.
    p.speed(1.0);
    p.seek(0.0);
    p.advance(3600.0);
    assert!(p.ticks() < 16.0, "{}", p.ticks());
    // A record that is still on screen is nothing new, except in slow motion.
    p.seek(20.0);
    assert!(!p.advance(0.001) && p.ticks() > 20.0);
    p.speed(0.25);
    assert!(p.advance(0.001));
    // It stops at the end, and starts again from there.
    p.speed(4.0);
    p.seek(345.0);
    assert!(p.advance(0.2));
    assert_eq!((p.ticks(), p.playing()), (349.0, false));
    p.toggle();
    assert_eq!((p.ticks(), p.playing()), (0.0, true));
    // Held while the timeline is dragged.
    let held = Report { held: true, ..SEEN };
    assert!(!p.0.advance(0.1, held));
    assert_eq!(p.state().waiting(), Some("held"));
}

#[test]
fn stepping_and_seeking_stay_in_the_race() {
    let mut p = playback();
    p.play().expect("plays");
    p.step(3);
    assert_eq!((p.ticks(), p.playing()), (3.0, false));
    p.step(-10);
    assert_eq!(p.ticks(), 0.0, "steps stop at the start");
    for bad in [-5.0, 349.5, 1e300, f64::NAN, f64::NEG_INFINITY] {
        let e = p.try_run(PlaybackSeek::of(Moment::Step(bad)));
        let e = e.expect_err("no moment of this race");
        assert_eq!((e.kind, p.ticks()), (Kind::Invalid, 0.0), "{bad}");
        assert_eq!(e.message, "the step is from 0 to 349", "{bad}");
    }
    p.step(1000);
    assert_eq!(p.ticks(), 349.0, "and at the end");
    // A longer ghost makes the race longer, a shorter one ends it earlier.
    p.show([true, false, true]);
    assert_eq!(p.state().end(), 449.0);
    p.run(PlaybackSeek {
        at: Moment::RaceS(1.0),
    });
    assert_eq!(p.ticks(), 60.0);
    // Before they are decoded a moment can be asked for; it is kept.
    let mut q = Playback(Session::default());
    q.0.open_race(Some(unread_race()));
    q.run(PlaybackSeek {
        at: Moment::RaceS(12.5),
    });
    assert_eq!(q.ticks(), 753.0);
    let e = q.try_run(PlaybackSeek::of(Moment::Step(-1.0)));
    assert_eq!(e.map_err(|e| e.kind), Err(Kind::Invalid));
    let next = |q: &Playback| {
        let s = q.state();
        s.race.as_ref().expect("a race").waiting(&s.doc)[0]
    };
    assert_eq!(next(&q), GOLD);
    q.show([false, true, false]);
    assert_eq!(next(&q), GhostKey::Medal(Medal::Silver));
    q.play().expect("plays as soon as it can");
    assert!(!q.advance(0.1), "not before it is there");
    assert_eq!((q.playing(), q.ticks()), (true, 753.0));
}

#[test]
fn switching_all_ghosts_off_stops_the_clock_where_it_is() {
    let mut p = playback();
    p.seek(120.0);
    p.toggle();
    p.show([false; 3]);
    assert_eq!((p.ticks(), p.playing()), (120.0, false));
    p.seek(30.0);
    p.step(5);
    let e = p.play().expect_err("nobody drives");
    assert_eq!(e.kind, Kind::NotNow);
    assert!(!p.advance(0.1));
    assert_eq!(p.ticks(), 120.0, "nothing to go through");
    p.show([true, false, false]);
    assert_eq!(p.ticks(), 120.0, "it goes on from there");
    // A shorter race ends earlier.
    p.seek(440.0);
    p.show([false, false, true]);
    assert_eq!(p.ticks(), 349.0);
}

/// Who waits when nobody can see the race, and who does not; and a hidden window's rare turns make nothing slower.
#[test]
fn a_hidden_race_goes_on_unless_it_was_told_to_wait() {
    let hidden = Report::default();
    let unable = Report {
        picture: Some(Picture::Unable),
        ..Report::default()
    };
    let loading = Report {
        picture: Some(Picture::Loading),
        ..Report::default()
    };
    let mut p = playback();
    p.play().expect("the app's button: it waits");
    for (seen, why) in [(hidden, "hidden"), (unable, "no_picture")] {
        assert!(!p.0.advance(0.1, seen) && !p.0.is_running(seen));
        assert_eq!(p.state().waiting(), Some(why));
    }
    assert!(p.0.is_running(SEEN) && p.advance(0.1));
    p.run(PlaybackPlay::of());
    p.seek(0.0);
    for seen in [hidden, unable] {
        assert!(p.0.advance(0.8, seen), "a turn after 0.8 s");
    }
    assert!((p.ticks() - 1.6 * RECORDS_PER_SECOND).abs() < 1e-6);
    assert!(!p.0.advance(0.1, loading), "the track comes first");
}

/// Two of the game's recordings stop just before their own time, with the car across the line.
#[test]
fn a_recording_that_stops_past_the_line_has_finished() {
    let time = 360 * TICK as u32;
    let mut bytes = file(Drive::Straight, 300);
    bytes[4..8].copy_from_slice(&time.to_le_bytes());
    let ghost = || Ghost::decode(&bytes).expect("a ghost");
    assert!(!ghost().reaches_finish_time());
    let run = |point| TrackRun {
        crossings: vec![Crossing {
            point,
            record: 340,
            time_raw: Some(time),
        }],
    };
    let lap = SplitPoint::LapEnd { lap: 0 };
    for (point, home) in [(SplitPoint::Finish, true), (lap, false)] {
        let mut p = playback();
        let d = Arc::new(Driver::new(ghost(), Some(&run(point))));
        if let Some(e) = p.0.race_mut().and_then(|r| r.entry_mut(GOLD)) {
            e.recording = Recording::Ready(d);
        }
        p.seek(348.0);
        let live = |p: &Playback| focus(p).1.live(p.ticks());
        assert!(!live(&p).finished && !live(&p).ended);
        p.seek(349.0);
        let l = live(&p);
        assert_eq!((l.ended, l.finished), (true, home));
        assert_eq!(l.clock == HudTime::from_raw(time as i32), home);
        // A script is told what the bar shows.
        let is = call(&mut p.0, SCRIPT, "playback.get", json!({})).expect("answers");
        let raw = if home { time as i32 } else { 349 * TICK };
        assert_eq!(
            (&is["race_time_raw"], &is["finished"], &is["ended"]),
            (&json!(raw), &json!(home), &json!(true))
        );
        // Its mark is on the timeline, which ends with the recording.
        let d = focus(&p).1;
        let finish = d.splits.last().expect("the finish");
        assert_eq!(d.tick_of(finish), if home { 349.0 } else { 360.0 });
    }
}

#[test]
fn the_details_follow_the_clock() {
    let mut p = playback();
    let at = |p: &mut Playback, t: f64| {
        p.seek(t);
        focus(p).1.live(p.ticks())
    };
    let l = at(&mut p, 0.0);
    assert_eq!((l.kmh, l.lap, l.passed, l.finished), (0, (1, 2), 0, false));
    let l = at(&mut p, 74.0);
    // 0.5 u per record.
    assert_eq!((l.kmh, l.passed), (107, 0));
    assert_eq!(at(&mut p, 75.0).passed, 1);
    assert_eq!(
        (at(&mut p, 150.0).lap, at(&mut p, 150.0).passed),
        ((2, 2), 2)
    );
    let l = at(&mut p, 300.0);
    assert!(l.finished && !l.ended && l.passed == 4);
    // The clock stops at the finish while the car rolls on.
    assert_eq!(at(&mut p, 340.0).clock, l.clock);
    let l = at(&mut p, 349.0);
    assert_eq!((l.ended, l.kmh), (true, 0), "it stands");

    let (_, gold) = focus(&p);
    p.run(GhostsFollow::of(Medal::Silver));
    let (_, silver) = focus(&p);
    let names: Vec<String> = gold.splits.iter().map(|s| point_name(s.point)).collect();
    assert_eq!(
        names,
        ["Checkpoint 1", "End of lap 1", "Checkpoint 1", "Finish"]
    );
    // 15 ticks of 0x44 are 0.249 s, cut off.
    assert_eq!(gap(&gold.splits[0], &silver).as_deref(), Some("-0:00.24"));
    assert_eq!(gap(&silver.splits[0], &gold).as_deref(), Some("+0:00.24"));
}

#[test]
fn the_followed_ghost_is_one_that_is_shown() {
    let mut p = playback();
    p.follow(Medal::Bronze);
    assert_eq!(focus(&p).0, GhostKey::Medal(Medal::Bronze), "and is shown");
    p.show([false, false, true]);
    assert_eq!(focus(&p).0, GOLD, "bronze is off");
    p.show([true, false, true]);
    assert_eq!(focus(&p).0, GhostKey::Medal(Medal::Bronze), "still chosen");
    p.show([false; 3]);
    assert!(p.state().focus().is_none());
    assert!(p.play().is_err() && !p.playing(), "nobody drives");
    // One that cannot be read does not stand in the way.
    p.show([true; 3]);
    if let Some(e) = p.0.race_mut().and_then(|r| r.entry_mut(GOLD)) {
        e.recording = Recording::Failed("broken".into());
    }
    let s = p.state();
    assert!(s.is_ready());
    assert_eq!(s.race.as_ref().expect("a race").shown(&s.doc).count(), 2);
}

/// Commands reach every ghost of the list, not only the medals.
#[test]
fn commands_know_the_whole_list() {
    let mut p = made_up::crowd(3);
    let shown = |p: &Playback| {
        let list = &p.state().race.as_ref().expect("a race").ghosts;
        let on = list.iter().filter(|e| Race::is_on(&p.state().doc, e.key));
        on.map(|e| e.key.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(shown(&p), ["gold", "g1", "g2", "g3"]);
    let all = json!({ "ghosts": "all", "shown": true });
    call(&mut p.0, SCRIPT, "ghosts.set", all).expect("shows all");
    assert_eq!(shown(&p).len(), 6);
    call(&mut p.0, SCRIPT, "ghosts.follow", json!({ "ghost": "g2" })).expect("follows");
    assert_eq!(focus(&p).0, GhostKey::Number(2));
    let e = call(&mut p.0, SCRIPT, "ghosts.follow", json!({ "ghost": "g4" }));
    assert_eq!(e.map_err(|e| e.kind), Err(Kind::NotFound));
    let list = call(&mut p.0, SCRIPT, "ghosts.list", json!({})).expect("lists");
    assert_eq!(list["ghosts"][4]["ghost"], "g2");
}

#[test]
fn a_damaged_recording_is_explained() {
    let mut bytes = file(Drive::Straight, 600);
    // Junk in the middle of the stream.
    let at = bytes.len() / 2;
    bytes[at..at + 40].fill(0xFF);
    let g = Ghost::decode(&bytes).expect("a ghost");
    assert!(g.end().is_damaged());
    let d = Driver::new(g, None);
    assert_eq!(d.notes.len(), 1);
    for said in [
        "damaged in the game's own files",
        "in this viewer the car stops",
    ] {
        assert!(d.notes[0].contains(said), "{:?}", d.notes);
    }
    // Its clock may be ahead as well.
    let run = TrackRun {
        crossings: vec![Crossing {
            point: SplitPoint::LapEnd { lap: 0 },
            record: 100,
            time_raw: Some(160 * TICK as u32),
        }],
    };
    let notes = Driver::new(d.ghost, Some(&run)).notes;
    assert_eq!(notes.len(), 2);
    assert!(notes[1].contains("break 1.0 seconds before"), "{notes:?}");
    assert!(
        Driver::new(ghost(Drive::Straight, 60), None)
            .notes
            .is_empty()
    );
}

// --- two at once --------------------------------------------------------------------------------------------

fn call(s: &mut Session, who: Caller, name: &str, params: Json) -> Result<Json, Error> {
    s.call(who, name, params)
}

/// Condition 4 of the trial, with the commands themselves.
#[test]
fn undo_leaves_the_scripts_ghosts_alone() {
    let mut p = playback();
    p.show([true; 3]);
    p.run(GhostsSet {
        shown: false.into(),
        ..GhostsSet::of(Medal::Silver)
    });
    let bronze = json!({ "ghosts": "bronze", "shown": false });
    call(&mut p.0, SCRIPT, "ghosts.set", bronze).expect("hides bronze");
    p.run(EditUndo {});
    let on = |p: &Playback| Medal::ALL.map(|m| p.state().doc.medal_shown(m));
    assert_eq!(on(&p), [false, true, true], "silver is back, bronze stays");
    // The same ghost: a conflict, which says who.
    p.run(GhostsSet {
        shown: false.into(),
        ..GhostsSet::of(Medal::Silver)
    });
    let silver = json!({ "ghosts": ["silver"], "shown": true });
    call(&mut p.0, SCRIPT, "ghosts.set", silver).expect("shows silver");
    let e = p.try_run(EditUndo {}).expect_err("a conflict");
    assert_eq!(
        (e.kind, &e.data),
        (Kind::Conflict, &vec![("by", "c1".into())])
    );
    assert_eq!(on(&p), [false, true, true]);
}

// --- jobs ---------------------------------------------------------------------------------------------------

fn states(s: &Session) -> Vec<&'static str> {
    let race = s.state().race.as_ref().expect("a race");
    let state = |e: &Entry| match e.recording {
        Recording::Waiting => "waiting",
        Recording::Reading(_) => "reading",
        Recording::Ready(_) => "ready",
        Recording::Failed(_) => "failed",
    };
    race.ghosts.iter().map(state).collect()
}

pub fn started() -> (Session, Vec<Slice>) {
    let mut s = Session::default();
    s.open_race(Some(unread_race()));
    assert!(s.is_busy());
    s.start_jobs();
    while let Some(ask) = s.next_ask() {
        let finish = made_up::finish_of(ask.ghost.medal);
        s.answer(ask, Ok(file(Drive::Circle, finish)));
    }
    let slices = std::iter::from_fn(|| s.next_slice()).collect();
    (s, slices)
}

/// Whichever is done first, and however small the pieces are.
#[test]
fn results_take_effect_in_the_order_of_starting() {
    let (mut s, slices) = started();
    let ids: Vec<u32> = slices.iter().map(|w| w.job.0).collect();
    assert_eq!(ids, [1, 2, 3], "gold, which is shown, first");
    for (n, mut w) in slices.into_iter().enumerate().rev() {
        let mut pieces = 1;
        while !w.go(|| false) {
            pieces += 1;
        }
        assert!(pieces > 1, "decoding and checking");
        s.give_back(w);
        let want = if n == 0 { ["ready"; 3] } else { ["reading"; 3] };
        assert_eq!(states(&s), want);
        assert_eq!(s.is_busy(), n > 0);
    }
    assert_eq!(s.job(JobId(3)), Some(&JobState::Done));
    // The same as in one go.
    let (mut other, slices) = started();
    for mut w in slices {
        assert!(w.go(|| true));
        other.give_back(w);
    }
    let end = |s: &Session| s.state().end();
    assert_eq!((end(&s), end(&other)), (349.0, 349.0));
}

/// While a ghost is read a query says so and starts nothing; when its track is gone, the job ends in a conflict.
#[test]
fn what_a_job_was_for_can_be_gone() {
    let (mut s, mut slices) = started();
    let me = Caller::Connection(1);
    let gold = json!({ "ghost": "sta/practice/0:gold" });
    let e = call(&mut s, me, "ghosts.get", gold).expect_err("not yet");
    assert_eq!(
        (e.kind, &e.data),
        (Kind::NotReady, &vec![("job", "j1".into())])
    );
    let mut w = slices.remove(0);
    assert!(w.go(|| true));
    s.open_race(Some(unread_race()));
    let job = call(&mut s, me, "jobs.get", json!({ "job": "j1" })).expect("known");
    let message = "What this was for is no longer there: another track has been opened.";
    let error = json!({ "code": 1008, "message": message, "data": { "kind": "conflict" } });
    assert_eq!((&job["state"], &job["error"]), (&json!("failed"), &error));
    s.give_back(w);
    assert_eq!(
        states(&s),
        ["waiting"; 3],
        "the new race knows nothing of it"
    );
    s.start_jobs();
    assert_eq!(
        s.next_ask().map(|a| a.job),
        Some(JobId(4)),
        "never a number twice"
    );
}

/// Whoever works on a job can fail by a mistake of ours. That ends this job, and nothing waits for it.
#[test]
fn a_job_that_broke_ends_alone() {
    let (mut s, slices) = started();
    s.job_broke(slices[0].job);
    for mut w in slices.into_iter().skip(1) {
        w.go(|| true);
        s.give_back(w);
    }
    assert_eq!(states(&s), ["failed", "ready", "ready"]);
    assert!(!s.is_busy() && s.state().is_ready());
    let job = call(&mut s, SCRIPT, "jobs.get", json!({ "job": "j1" })).expect("known");
    assert_eq!(job["error"]["data"]["kind"], "internal");
}

/// The host comes again for what it has to do itself, not while somebody else works.
#[test]
fn the_host_is_wanted_only_for_its_own_work() {
    let mut s = Session::default();
    assert!(!s.has_work());
    s.open_race(Some(unread_race()));
    assert!(s.has_work(), "to be started");
    s.start_jobs();
    assert!(s.has_work(), "to be read");
    while let Some(ask) = s.next_ask() {
        s.answer(ask, Ok(file(Drive::Circle, 100)));
    }
    assert!(s.has_work(), "to be decoded");
    let slices: Vec<Slice> = std::iter::from_fn(|| s.next_slice()).collect();
    assert!(!s.has_work() && s.is_busy(), "somebody has them all");
    for mut w in slices {
        w.go(|| false);
        s.give_back(w);
        assert!(s.has_work(), "it came back unfinished");
        let mut w = s.next_slice().expect("the same one");
        w.go(|| true);
        s.give_back(w);
    }
    assert!(!s.has_work() && !s.is_busy());
}

#[test]
fn a_file_that_cannot_be_read_ends_its_job_alone() {
    let mut s = Session::default();
    s.open_race(Some(unread_race()));
    s.start_jobs();
    let mut n = 0;
    while let Some(ask) = s.next_ask() {
        n += 1;
        s.answer(
            ask,
            match n {
                1 => Err("gone".into()),
                2 => Ok(b"junk".to_vec()),
                _ => Ok(file(Drive::Circle, 100)),
            },
        );
    }
    while let Some(mut w) = s.next_slice() {
        w.go(|| true);
        s.give_back(w);
    }
    assert_eq!(states(&s), ["failed", "failed", "ready"]);
    assert!(
        s.state().is_ready() && s.state().focus().is_none(),
        "gold alone is on"
    );
}

// --- the registry -------------------------------------------------------------------------------------------

/// What a script sends for a ghost with a finish at step 200.
pub fn import(name: &str) -> Json {
    let bytes = made_up::to_base64(&file(Drive::Straight, 200));
    json!({ "from": { "bytes": bytes }, "name": name })
}

/// What the race display shows, for a script.
#[test]
fn a_script_is_told_what_the_bar_shows() {
    let mut p = playback();
    let mut at = |step: i32| {
        let to = json!({ "at": { "step": step } });
        call(&mut p.0, SCRIPT, "playback.seek", to).expect("goes there");
        call(&mut p.0, SCRIPT, "playback.get", json!({})).expect("answers")
    };
    let is = at(74);
    assert_eq!((&is["lap"], &is["laps"]), (&json!(1), &json!(2)));
    assert!(is["last_split"].is_null());
    let is = at(230);
    let split = json!({
        "place": { "kind": "checkpoint", "number": 1, "lap": 2 },
        "time_raw": 225 * TICK,
        "time_s": f64::from(225 * TICK) / 4096.0,
        // Silver's checkpoint is at 270, bronze's at 300.
        "gaps": [
            { "to": "silver", "gap_raw": -45 * TICK, "gap_s": f64::from(-45 * TICK) / 4096.0 },
            { "to": "bronze", "gap_raw": -75 * TICK, "gap_s": f64::from(-75 * TICK) / 4096.0 },
        ],
    });
    assert_eq!((&is["lap"], &is["last_split"]), (&json!(2), &split));
    let is = at(320);
    assert_eq!(is["race_time_raw"], 300 * TICK, "it stops at the finish");
    assert_eq!(
        (&is["finished"], &is["ended"]),
        (&json!(true), &json!(false))
    );
}

/// `play`, and at once `get`: nothing has been drawn, and no turn has gone by.
#[test]
fn what_it_waits_for_is_known_at_once() {
    let mut s = Session::default();
    s.open_race(Some(unread_race()));
    let wait = json!({ "when_hidden": "wait" });
    let waiting = |s: &mut Session| {
        let is = call(s, SCRIPT, "playback.get", json!({})).expect("answers");
        is["waiting"].clone()
    };
    call(&mut s, SCRIPT, "playback.play", wait.clone()).expect("plays when it can");
    assert_eq!(waiting(&mut s), "loading");
    s.open_race(Some(made_up::race()));
    s.advance(0.1, SEEN);
    call(&mut s, SCRIPT, "playback.play", wait.clone()).expect("plays");
    assert_eq!(waiting(&mut s), Json::Null);
    s.advance(0.1, Report::default());
    assert_eq!(waiting(&mut s), "hidden");
    call(&mut s, SCRIPT, "playback.pause", json!({})).expect("pauses");
    assert_eq!(waiting(&mut s), Json::Null, "paused is not waiting");
    call(&mut s, SCRIPT, "playback.play", wait).expect("plays");
    assert_eq!(waiting(&mut s), "hidden");
    call(&mut s, SCRIPT, "playback.play", json!({})).expect("plays");
    assert_eq!(waiting(&mut s), Json::Null, "it need not be seen");
}

// --- the project's own ghosts ---------------------------------------------------------------------------------

/// The ghosts of the open track by what they are called, with skin and offset.
fn listed(s: &mut Session) -> Vec<(String, String, u64, i64)> {
    let list = call(s, SCRIPT, "ghosts.list", json!({})).expect("lists");
    let text = |g: &Json, k: &str| g[k].as_str().expect("a text").to_owned();
    let number = |g: &Json, k: &str| g[k].as_i64().expect("a number");
    let all = list["ghosts"].as_array().expect("a list").iter().skip(3);
    all.map(|g| {
        let skin = number(g, "skin").unsigned_abs();
        (
            text(g, "ghost"),
            text(g, "name"),
            skin,
            number(g, "offset_steps"),
        )
    })
    .collect()
}

#[test]
fn a_ghost_comes_in_changes_goes_and_comes_back() {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    let other = Caller::Connection(2);
    let a = call(&mut s, SCRIPT, "ghosts.import", import("Anna")).expect("begins");
    let mut nameless = import("");
    nameless.as_object_mut().expect("an object").remove("name");
    let b = call(&mut s, other, "ghosts.import", nameless).expect("begins");
    assert_eq!(
        (&a["ghost"], &b["ghost"]),
        (&json!("g1"), &json!("g2")),
        "given at the start"
    );
    assert!(listed(&mut s).is_empty(), "nothing before it is read");
    let job = |s: &mut Session, j: &Json| {
        let job = json!({ "job": j["job"] });
        call(s, SCRIPT, "jobs.get", job).expect("known")
    };
    assert_eq!(job(&mut s, &a)["state"], "running");
    made_up::finish_jobs(&mut s);
    assert_eq!(
        (&job(&mut s, &a)["state"], &job(&mut s, &a)["ghost"]),
        (&json!("done"), &json!("g1"))
    );
    let row = |id: &str, name: &str, skin, offset| (id.to_owned(), name.to_owned(), skin, offset);
    assert_eq!(
        listed(&mut s),
        [row("g1", "Anna", 0, 0), row("g2", "g2", 0, 0)]
    );
    assert!(s.state().is_ready(), "it need not be read again");
    assert_eq!(s.history().len(), 2);

    // Several fields, or one for several ghosts, are one step.
    let steps = s.history().len();
    let set = json!({ "ghosts": "g1", "name": " Zo\u{eb}\n", "skin": 15, "offset_steps": -30 });
    call(&mut s, SCRIPT, "ghosts.set", set).expect("sets");
    let both = json!({ "ghosts": ["g1", "g2", "gold"], "skin": 7 });
    call(&mut s, SCRIPT, "ghosts.set", both).expect("sets");
    assert_eq!(s.history().len(), steps + 2);
    assert_eq!(
        listed(&mut s),
        [row("g1", "Zo\u{eb}", 7, -30), row("g2", "g2", 7, 0)]
    );
    let gold = |s: &Session| {
        let race = s.state().race.as_ref().expect("a race");
        race.entry(GOLD).expect("gold").skin
    };
    assert_eq!(gold(&s), 7);
    let usual = made_up::race().entry(GOLD).expect("gold").skin;
    call(&mut s, SCRIPT, "edit.undo", json!({})).expect("undoes");
    assert_eq!(
        (gold(&s), listed(&mut s)[0].2),
        (usual, 15),
        "the game's rule again"
    );
    // `null` is the default, and the name is then the number.
    let reset = json!({ "ghosts": "g1", "name": null, "skin": null, "offset_steps": null });
    call(&mut s, SCRIPT, "ghosts.set", reset).expect("resets");
    assert_eq!(listed(&mut s)[0], row("g1", "g1", 0, 0));
    call(&mut s, SCRIPT, "edit.undo", json!({})).expect("undoes");
    assert_eq!(listed(&mut s)[0], row("g1", "Zo\u{eb}", 15, -30));

    // Removed, it takes along what the other one has done to it, and brings it back.
    call(
        &mut s,
        other,
        "ghosts.set",
        json!({ "ghosts": "g1", "shown": false }),
    )
    .expect("hides");
    call(&mut s, SCRIPT, "ghosts.follow", json!({ "ghost": "g1" })).expect("follows, and shows");
    call(&mut s, SCRIPT, "ghosts.remove", json!({ "ghosts": "g1" })).expect("removes");
    assert_eq!(listed(&mut s), [row("g2", "g2", 0, 0)]);
    assert_eq!(
        s.state().focus().map(|f| f.0),
        Some(GOLD),
        "somebody else is followed"
    );
    let e = call(&mut s, other, "edit.undo", json!({})).expect_err("it is gone");
    assert_eq!(e.kind, Kind::Conflict);
    call(&mut s, SCRIPT, "edit.undo", json!({})).expect("undoes");
    assert!(
        !s.state().is_ready(),
        "it is read from the project's own copy"
    );
    made_up::finish_jobs(&mut s);
    assert_eq!(listed(&mut s)[0], row("g1", "Zo\u{eb}", 15, -30));
    assert_eq!(s.state().focus().map(|f| f.0), Some(GhostKey::Number(1)));

    // All of it undone by whoever has done it. The next one gets a number nobody has had.
    for (who, n) in [(SCRIPT, 1), (other, 1), (SCRIPT, 2), (other, 1)] {
        for _ in 0..n {
            call(&mut s, who, "edit.undo", json!({})).expect("undoes");
        }
    }
    assert!(listed(&mut s).is_empty() && s.history().is_empty());
    let next = call(&mut s, SCRIPT, "ghosts.import", import("New")).expect("begins");
    assert_eq!(next["ghost"], "g3");
}

#[test]
fn a_ghost_stays_with_its_track() {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    let j = call(&mut s, SCRIPT, "ghosts.import", import("Anna")).expect("begins");
    // Another track is opened before it is read. It was meant for the first one, and still is.
    let other = tmds_core::tracks::TrackSource::parse("des/easy/1").expect("a race");
    let desert = tmds_core::pieces::Environment::Desert;
    let elsewhere = || Race::new(other, desert, Default::default(), None).expect("a race");
    s.open_race(Some(elsewhere()));
    made_up::finish_jobs(&mut s);
    let is = call(&mut s, SCRIPT, "jobs.get", json!({ "job": j["job"] })).expect("known");
    assert_eq!((&is["state"], &is["ghost"]), (&json!("done"), &json!("g1")));
    assert!(listed(&mut s).is_empty() && s.state().doc.has(1));
    // By its number it can be changed from there, not followed.
    let name = json!({ "ghosts": "g1", "name": "Berta" });
    call(&mut s, SCRIPT, "ghosts.set", name).expect("renames");
    let e = call(&mut s, SCRIPT, "ghosts.follow", json!({ "ghost": "g1" })).expect_err("not here");
    assert_eq!(
        (e.kind, e.data.last()),
        (Kind::NotNow, Some(&("track", json!("sta/practice/0"))))
    );
    // A medal's skin and offset are those of one track.
    let gold = json!({ "ghosts": "gold", "skin": 3, "offset_steps": 10 });
    call(&mut s, SCRIPT, "ghosts.set", gold).expect("sets");
    let of_gold = |s: &Session| {
        let race = s.state().race.as_ref().expect("a race");
        let e = race.entry(GOLD).expect("gold");
        (e.skin, e.offset)
    };
    assert_eq!(of_gold(&s), (3, 10));
    s.open_race(Some(unread_race()));
    assert_eq!(of_gold(&s).1, 0);
    assert_eq!(listed(&mut s)[0].1, "Berta");
    made_up::finish_jobs(&mut s);
    s.open_race(Some(elsewhere()));
    assert_eq!(of_gold(&s), (3, 10));

    // With the game everything goes, also what is still on its way.
    let j = call(&mut s, SCRIPT, "ghosts.import", import("Late")).expect("begins");
    s.close_game();
    made_up::finish_jobs(&mut s);
    let is = call(&mut s, SCRIPT, "jobs.get", json!({ "job": j["job"] })).expect("known");
    assert_eq!(is["error"]["data"]["kind"], "conflict");
    assert_eq!(s.state().doc, Document::default());
}

/// Nothing is taken that is no ghost, is too large, or for which there is no place; and nothing of it is repeated.
#[test]
fn what_cannot_be_imported_says_why() {
    let mut s = Session::default();
    let start = |s: &mut Session, params: Json| call(s, SCRIPT, "ghosts.import", params);
    let kind = |r: Result<Json, Error>| r.map(|_| ()).map_err(|e| e.kind);
    assert_eq!(
        kind(start(&mut s, import("x"))),
        Err(Kind::NotNow),
        "no track"
    );
    s.open_race(Some(made_up::race()));
    let with = |k: &str, v: Json| {
        let mut p = import("x");
        p[k] = v;
        p
    };
    for (params, want) in [
        (with("track", json!("des/easy/1")), Kind::NotNow),
        (with("track", json!("nowhere")), Kind::Invalid),
        (with("name", json!("x".repeat(65))), Kind::Invalid),
        (with("name", json!("\u{202e}")), Kind::Invalid),
        (
            with("from", json!({ "path": "C:/PRIVATE" })),
            Kind::Unavailable,
        ),
        (with("from", json!({ "bytes": "PRIVATE!" })), Kind::Invalid),
        (
            with("from", json!({ "bytes": "AAAA".repeat(1_500_000) })),
            Kind::TooLarge,
        ),
    ] {
        let e = start(&mut s, params).expect_err("refused");
        assert_eq!(e.kind, want, "{e}");
        assert!(!e.message.contains("PRIVATE"), "{e}");
    }
    let j = start(&mut s, with("track", json!("sta/practice/0"))).expect("the open one");
    let junk = start(&mut s, with("from", json!({ "bytes": "UFJJVkFURQ==" }))).expect("begins");
    made_up::finish_jobs(&mut s);
    let mut job =
        |j: &Json| call(&mut s, SCRIPT, "jobs.get", json!({ "job": j["job"] })).expect("known");
    assert_eq!(job(&j)["state"], "done");
    let e = &job(&junk)["error"];
    assert_eq!(
        (&e["code"], &e["data"]["kind"]),
        (&json!(1005), &json!("refused_file"))
    );
    assert!(!e.to_string().contains("PRIVATE") && job(&junk)["ghost"].is_null());

    for (params, want) in [
        (
            json!({ "ghosts": "gold", "name": "x" }),
            "a medal keeps its name",
        ),
        (
            json!({ "ghosts": "g1", "skin": 16 }),
            "skin is from 0 to 15",
        ),
        (
            json!({ "ghosts": "g1", "offset_steps": 108_001 }),
            "offset_steps is from -108000 to 108000",
        ),
    ] {
        let before = s.state().doc.clone();
        let e = call(&mut s, SCRIPT, "ghosts.set", params).expect_err(want);
        assert_eq!((e.kind, e.message.as_str()), (Kind::Invalid, want));
        assert_eq!(s.state().doc, before);
    }
    let all = json!({ "ghosts": "all" });
    let e = call(&mut s, SCRIPT, "ghosts.remove", all).expect_err("medals are in it");
    assert!(
        e.message
            .starts_with("a medal cannot be removed, only hidden"),
        "{e}"
    );
    assert!(s.state().doc.has(1), "all or none");

    // Full: with those that are on their way.
    let bytes = file(Drive::Straight, 10);
    let one = Ghost::decode(&bytes).expect("a ghost");
    let track = unread_race().source;
    s.put_ghosts(vec![GhostFile::new(track, &bytes, &one); MAX_GHOSTS - 2]);
    call(&mut s, SCRIPT, "ghosts.import", import("last")).expect("the last one");
    let e = call(&mut s, SCRIPT, "ghosts.import", import("more")).expect_err("full");
    assert_eq!(
        (e.kind, &e.data[1]),
        (Kind::TooLarge, &("limit", json!(2000)))
    );
}

/// A ghost that starts later or earlier: the clock is everybody's, the steps are its own.
#[test]
fn offsets_move_a_ghost_in_time() {
    let mut p = playback();
    call(&mut p.0, SCRIPT, "ghosts.import", import("Anna")).expect("begins");
    made_up::finish_jobs(&mut p.0);
    let offset = |p: &mut Playback, n: i32| {
        let set = json!({ "ghosts": "g1", "offset_steps": n });
        call(&mut p.0, SCRIPT, "ghosts.set", set).expect("sets");
    };
    let own = GhostKey::Number(1);
    let ends = |p: &Playback| (p.state().start(), p.state().end());
    // It has 250 records, gold 350.
    assert_eq!(ends(&p), (0.0, 349.0));
    offset(&mut p, 200);
    assert_eq!(ends(&p), (0.0, 449.0), "later, and the race is longer");
    p.seek(275.0);
    assert_eq!(
        (p.state().own_ticks(own), p.state().own_ticks(GOLD)),
        (75.0, 275.0)
    );
    p.run(GhostsFollow::of(own));
    let here = p.state().focus_position().expect("there");
    offset(&mut p, -60);
    assert_eq!(ends(&p), (-60.0, 349.0));
    p.seek(15.0);
    assert_eq!(
        p.state().focus_position(),
        Some(here),
        "the same step of its own"
    );
    let is = |p: &mut Playback| call(&mut p.0, SCRIPT, "playback.get", json!({})).expect("answers");
    let now = is(&mut p);
    assert_eq!(
        (&now["first_step"], &now["step"]),
        (&json!(-60.0), &json!(15.0))
    );
    assert_eq!(now["race_time_raw"], 75 * TICK, "its own time");
    // Before 0 the others stand at their start, and nobody has started for the lamp.
    p.seek(-60.0);
    assert_eq!(p.state().start_lamp(), StartLamp::Red);
    let e = p.try_run(PlaybackSeek::of(Moment::Step(-61.0)));
    assert_eq!(
        e.map_err(|e| e.message),
        Err("the step is from -60 to 349".into())
    );
    p.play().expect("plays");
    for _ in 0..60 {
        p.advance(1.0 / RECORDS_PER_SECOND);
    }
    assert!(p.ticks().abs() < 1e-3, "{}", p.ticks());
    // Played to the end, it begins again at its first step.
    p.seek(349.0);
    p.play().expect("plays");
    assert_eq!(p.ticks(), -60.0);
    // Without it nothing is before 0, and the clock is on the timeline again.
    call(&mut p.0, SCRIPT, "ghosts.remove", json!({ "ghosts": "g1" })).expect("removes");
    assert_eq!((ends(&p), p.ticks()), ((0.0, 349.0), 0.0));
}

/// The game is opened again: everything is as at the start, and nothing of before can be undone.
#[test]
fn another_game_starts_afresh() {
    let shell = Shell::default();
    let studio = shell.studio();
    let kept = std::rc::Rc::new(());
    let gone = std::rc::Rc::downgrade(&kept);
    let reader: Reader = Box::new(move |_| {
        let _whole_game = &kept;
        Err("not read".into())
    });
    studio.bring_race(Some(made_up::race()), Some(reader));
    studio.send(PlaybackSet {
        speed: Some(0.5),
        smooth: None,
        countdown: None,
    });
    studio.send(GhostsFollow::of(Medal::Bronze));
    studio.send(PlaybackPlay {
        go_behind: true,
        ..PlaybackPlay::of()
    });
    assert!(shell.apply() && shell.take_problems().is_empty());
    assert!(studio.read().doc.medal_shown(Medal::Bronze));
    studio.send(PlaybackPause {});
    shell.close_game();
    assert!(gone.upgrade().is_none(), "the old game is let go");
    assert!(!shell.apply(), "nor is anything left to do for it");
    let s = studio.read();
    assert!(s.race.is_none());
    let t = &s.stage.transport;
    assert_eq!((t.playing, s.stage.followed), (false, GOLD));
    // What the person has chosen for themselves is no matter of the game.
    assert!(t.speed == 0.5 && s.doc.medal_shown(Medal::Bronze));
    assert_eq!(t.went_behind, 1, "a number that only grows");
    drop(s);
    assert!(shell.session().history().is_empty());
}

#[test]
fn calls_from_outside_are_checked() {
    let mut p = playback();
    let who = Caller::Connection(1);
    let mut kind = |name: &str, params: Json| {
        let e = call(&mut p.0, who, name, params).expect_err(name);
        // What was sent is not repeated.
        assert!(!e.message.contains("PRIVATE"), "{e}");
        e.kind
    };
    assert_eq!(kind("ghosts.explode", json!({})), Kind::NoSuchCommand);
    for (name, bad) in [
        ("ghosts.set", json!({})),
        ("ghosts.set", json!({ "ghosts": "PRIVATE" })),
        ("ghosts.set", json!({ "ghosts": [] })),
        (
            "ghosts.set",
            json!({ "ghosts": "gold", "shown": "PRIVATE" }),
        ),
        ("ghosts.set", json!({ "ghosts": "gold", "visible": true })),
        ("playback.seek", json!({ "at": 5 })),
        ("playback.seek", json!({ "at": { "step": "PRIVATE" } })),
        ("playback.set", json!({ "speed": 0 })),
        ("playback.set", json!({ "speed": 1e9 })),
        ("playback.seek", json!({ "at": { "race_s": 1e9 } })),
        ("camera.set", json!({ "of": "behind", "distance": 8.1 })),
        ("camera.set", json!({ "of": "behind", "pitch_deg": -90 })),
        ("camera.set", json!({ "mode": "behind" })),
        ("camera.choose", json!({ "camera": "near", "loops": true })),
        ("camera.choose", json!({ "jumps": null })),
        ("playback.play", json!({ "when_hidden": "PRIVATE" })),
        ("playback.play", json!([1])),
        ("jobs.get", json!({ "job": 7 })),
    ] {
        assert_eq!(kind(name, bad.clone()), Kind::Invalid, "{name} {bad}");
    }
    assert_eq!(kind("jobs.get", json!({ "job": "j99" })), Kind::NotFound);
    assert_eq!(kind("ghosts.get", json!({ "ghost": "g5" })), Kind::NotFound);
    let far = json!({ "ghosts": "sta/easy/0:gold", "shown": false });
    assert_eq!(
        kind("ghosts.set", far),
        Kind::NotNow,
        "not the open track's"
    );
    // Outside its limits: the error names them, and nothing changes.
    let far = json!({ "of": "behind", "yaw_deg": 5, "distance": 9 });
    let e = call(&mut p.0, who, "camera.set", far).expect_err("too far");
    assert_eq!(e.message, "distance is from 0.5 to 8");
    assert_eq!(e.data, [("min", json!(0.5)), ("max", json!(8.0))]);
    assert_eq!(p.state().stage.behind, Behind::default());
    // `null` is the default, and no parameters at all are an empty object.
    p.show([false, true, false]);
    let all = json!({ "ghosts": "all", "shown": null });
    call(&mut p.0, who, "ghosts.set", all).expect("resets");
    let on = Medal::ALL.map(|m| p.state().doc.medal_shown(m));
    assert_eq!(on, [false, false, true]);
    call(&mut p.0, who, "playback.get", Json::Null).expect("answers");
}

/// The studio's two ends: what is sent waits until it is applied, and an error reaches the shell.
#[test]
fn a_view_sends_and_the_shell_applies() {
    let shell = Shell::default();
    let studio = shell.studio();
    studio.bring_race(Some(made_up::race()), None);
    assert_eq!(shell.take_report().picture, Some(Picture::Loading));
    assert_eq!(shell.take_report(), Report::default(), "told once");
    studio.send(PlaybackSeek {
        at: Moment::Step(30.0),
    });
    let ticks = || studio.read().stage.transport.ticks();
    assert_eq!(ticks(), 0.0);
    let key = studio.read().picture_key();
    assert_eq!((shell.apply(), ticks()), (true, 30.0));
    assert_ne!(studio.read().picture_key(), key);
    assert!(!shell.apply());
    studio.send(PlaybackSet {
        speed: Some(100.0),
        smooth: None,
        countdown: None,
    });
    studio.send(PlaybackStep { steps: 1 });
    assert_eq!((studio.apply_before_the_picture(), ticks()), (true, 31.0));
    let problems = shell.take_problems();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].kind, Kind::Invalid);
}

/// What a drag sends in every frame is one undo step, whatever other commands go with it. What the app was started with is none.
#[test]
fn a_drag_is_one_step_and_the_start_is_none() {
    let shell = Shell::default();
    let studio = shell.studio();
    studio.bring_race(Some(made_up::race()), None);
    let steps = || shell.session().history().len();
    let shown = |on: bool| GhostsSet {
        shown: on.into(),
        ..GhostsSet::of(Medal::Silver)
    };
    studio.send_at_start(shown(true));
    studio.send_at_start(GhostsFollow::of(Medal::Bronze));
    shell.apply();
    assert!(studio.read().doc.medal_shown(Medal::Bronze));
    assert_eq!(steps(), 0);
    for (drag, frames) in [(1, 7), (2, 5)] {
        studio.begin_drag();
        for i in 0..frames {
            studio.send_drag(shown((i + drag) % 2 == 0));
            studio.send_drag(PlaybackSeek::of(Moment::Step(f64::from(i))));
            shell.apply();
        }
        assert_eq!(steps(), drag as usize);
    }
    for left in [1, 0] {
        studio.send(EditUndo {});
        shell.apply();
        assert_eq!(steps(), left);
    }
    assert!(
        studio.read().doc.medal_shown(Medal::Silver),
        "as at the start"
    );
    assert!(shell.take_problems().is_empty());
}

/// Not for a visitor, though: it is done the next time, for which another frame is asked.
#[test]
#[cfg(not(debug_assertions))]
fn applying_while_somebody_reads_is_put_off() {
    let shell = Shell::default();
    let studio = shell.studio();
    studio.bring_race(Some(made_up::race()), None);
    studio.send(PlaybackSet {
        speed: Some(2.0),
        smooth: None,
        countdown: None,
    });
    let reads = studio.read();
    assert!(shell.apply(), "another frame");
    assert_eq!(reads.stage.transport.speed, 1.0);
    drop(reads);
    assert!(shell.apply() && studio.read().stage.transport.speed == 2.0);
    assert!(!shell.apply());
}

#[test]
#[should_panic(expected = "while somebody reads the state")]
#[cfg(debug_assertions)]
fn applying_while_somebody_reads_is_a_bug() {
    let shell = Shell::default();
    let studio = shell.studio();
    studio.send(PlaybackPause {});
    let _reads = studio.read();
    shell.apply();
}

// --- found in the review of the first own ghosts ----------------------------------------------------------------

/// The error of a call that must not work.
fn refused(s: &mut Session, name: &str, params: Json) -> Error {
    call(s, SCRIPT, name, params).expect_err("refused")
}

fn with_race() -> Session {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    s
}

/// `n` copies of a small ghost on a track.
fn copies(track: &str, n: usize) -> Vec<GhostFile> {
    let bytes = file(Drive::Straight, 10);
    let one = Ghost::decode(&bytes).expect("a ghost");
    let track = tmds_core::tracks::TrackSource::parse(track).expect("a track");
    vec![GhostFile::new(track, &bytes, &one); n]
}

/// While a ghost is on its way its number is known, and nobody is told that there is no such ghost.
#[test]
fn a_ghost_on_its_way_is_not_ready() {
    let mut s = with_race();
    let is = call(&mut s, SCRIPT, "ghosts.import", import("Anna")).expect("begins");
    for (name, params) in [
        ("ghosts.get", json!({ "ghost": "g1" })),
        ("ghosts.set", json!({ "ghosts": "g1", "skin": 3 })),
        ("ghosts.follow", json!({ "ghost": "g1" })),
        ("ghosts.remove", json!({ "ghosts": ["g1"] })),
    ] {
        let e = refused(&mut s, name, params);
        assert_eq!(
            (e.kind, &e.data),
            (Kind::NotReady, &vec![("job", is["job"].clone())])
        );
    }
    let e = refused(&mut s, "ghosts.get", json!({ "ghost": "g2" }));
    assert_eq!(e.kind, Kind::NotFound);
    made_up::finish_jobs(&mut s);
    call(&mut s, SCRIPT, "ghosts.get", json!({ "ghost": "g1" })).expect("there");
    // One that is refused in the end was never there.
    let junk = json!({ "from": { "bytes": "UFJJVkFURQ==" } });
    call(&mut s, SCRIPT, "ghosts.import", junk).expect("begins");
    made_up::finish_jobs(&mut s);
    let e = refused(&mut s, "ghosts.get", json!({ "ghost": "g2" }));
    assert_eq!(e.kind, Kind::NotFound);
}

/// Undo takes back what the caller did last, and that can be an import that is not done yet.
#[test]
fn undo_calls_off_an_import() {
    let mut s = with_race();
    let undo = |s: &mut Session, who| {
        let r = call(s, who, "edit.undo", json!({})).expect("undoes");
        r["undone"].clone()
    };
    let other = Caller::Connection(2);
    let silver = json!({ "ghosts": "silver", "shown": true });
    call(&mut s, SCRIPT, "ghosts.set", silver).expect("shows");
    let first = call(&mut s, SCRIPT, "ghosts.import", import("PRIVATE")).expect("begins");
    s.start_jobs();
    // A thread has it already.
    let mut slice = s.next_slice().expect("the import");
    assert!(!slice.go(|| false), "half done");
    assert_eq!(undo(&mut s, other), Json::Null, "it is not theirs");
    assert_eq!(undo(&mut s, SCRIPT), "Import g1");
    let is = call(&mut s, SCRIPT, "jobs.get", json!({ "job": first["job"] })).expect("known");
    assert_eq!(
        (&is["state"], &is["error"]["code"]),
        (&json!("failed"), &json!(1013))
    );
    s.give_back(slice);
    assert!(
        s.next_slice().is_none() && !s.is_busy(),
        "nobody goes on with it"
    );
    assert!(s.state().coming.is_empty() && !s.state().doc.has(1));
    // Then what was done before it.
    assert_eq!(undo(&mut s, SCRIPT), "Show silver");

    // An edit after it comes first, and once it is done it is a step like any other, called by its number.
    call(&mut s, SCRIPT, "ghosts.import", import("PRIVATE")).expect("begins");
    let bronze = json!({ "ghosts": "bronze", "shown": true });
    call(&mut s, SCRIPT, "ghosts.set", bronze).expect("shows");
    assert_eq!(undo(&mut s, SCRIPT), "Show bronze");
    made_up::finish_jobs(&mut s);
    call(
        &mut s,
        other,
        "ghosts.set",
        json!({ "ghosts": "g2", "skin": 1 }),
    )
    .expect("sets");
    let e = refused(&mut s, "edit.undo", json!({}));
    assert!(
        e.message.starts_with("\"Import g2\" cannot be undone") && !e.message.contains("PRIVATE"),
        "{e}"
    );
    undo(&mut s, other);
    assert_eq!(undo(&mut s, SCRIPT), "Import g2");
}

/// What became of an import can be asked for, however many recordings have been read since.
#[test]
fn reading_does_not_push_out_what_became_of_an_import() {
    let mut s = with_race();
    let is = call(&mut s, SCRIPT, "ghosts.import", import("Anna")).expect("begins");
    made_up::finish_jobs(&mut s);
    for _ in 0..100 {
        s.open_race(Some(unread_race()));
        s.start_jobs();
    }
    let job = |s: &mut Session, id: &Json| call(s, SCRIPT, "jobs.get", json!({ "job": id }));
    let job_is = job(&mut s, &is["job"]).expect("known");
    assert_eq!(job_is["ghost"], "g1");
    let old = job(&mut s, &json!("j2")).expect_err("forgotten");
    assert_eq!(old.kind, Kind::NotFound);
}

/// Bytes of files that wait to be read count like those that are there.
#[test]
fn files_on_their_way_count() {
    let mut s = with_race();
    let bytes = made_up::to_base64(&vec![0; 1 << 20]);
    let from = FileFrom(vec![0; 1 << 20].into());
    assert_eq!(bytes.len(), 1_398_104);
    let one = || GhostsImport::of(from.clone());
    let mut n = 0;
    let e = loop {
        match s.run(SCRIPT, one().into()) {
            Ok(()) => n += 1,
            Err(e) => break e,
        }
        assert!(n <= 1024, "never full");
    };
    // 1 GiB, and with other limits the web's.
    assert_eq!((n, e.kind), (1024, Kind::TooLarge));
    assert_eq!(e.data[0].1, "bytes of ghosts in a project");
}

/// 500 of the project's ghosts can be shown on one track; more can be there. Undo knows that, too.
#[test]
fn only_so_many_ghosts_can_be_shown() {
    let mut s = with_race();
    let here = "sta/practice/0";
    s.put_ghosts(copies(here, MAX_SHOWN + 1));
    s.put_ghosts(copies("des/easy/1", 5));
    let track = unread_race().source;
    let shown = |s: &Session| s.state().doc.shown_on(track);
    assert_eq!(shown(&s), MAX_SHOWN, "each track by itself");
    let over = format!("g{}", MAX_SHOWN + 1);
    let show = |who: &str, on: bool| json!({ "ghosts": who, "shown": on });
    let full = |e: Error| {
        let limit = json!(MAX_SHOWN);
        assert_eq!(
            (e.kind, &e.data[1]),
            (Kind::TooLarge, &("limit", limit)),
            "{e}"
        );
    };
    full(refused(&mut s, "ghosts.set", show("own", true)));
    // Following it would show it: neither happens.
    full(refused(&mut s, "ghosts.follow", json!({ "ghost": over })));
    assert_eq!(s.state().stage.followed, GOLD);
    // An import comes in all the same, hidden.
    call(&mut s, SCRIPT, "ghosts.import", import("one more")).expect("begins");
    s.start_jobs();
    made_up::finish_jobs(&mut s);
    let last = format!("g{}", MAX_SHOWN + 7);
    let is = call(&mut s, SCRIPT, "ghosts.get", json!({ "ghost": last })).expect("there");
    assert_eq!((&is["ghost"], shown(&s)), (&json!(last), MAX_SHOWN));
    // I hide one, somebody shows another: there is no room to undo that.
    call(&mut s, SCRIPT, "ghosts.set", show("g1", false)).expect("hides");
    let other = Caller::Connection(2);
    call(&mut s, other, "ghosts.set", show(&over, true)).expect("in its place");
    let before = s.state().doc.clone();
    full(refused(&mut s, "edit.undo", json!({})));
    assert_eq!(s.state().doc, before, "nothing changed");
    call(&mut s, other, "ghosts.set", show(&over, false)).expect("makes room");
    call(&mut s, SCRIPT, "edit.undo", json!({})).expect("undoes");
    assert_eq!(shown(&s), MAX_SHOWN);
}

/// 0 is how the game writes that nobody got to the finish. It is no time.
#[test]
fn a_ghost_without_a_finish_has_no_time() {
    let mut bytes = file(Drive::Straight, 200);
    bytes[4..8].fill(0);
    let sent = json!({ "from": { "bytes": made_up::to_base64(&bytes) } });
    let mut s = with_race();
    call(&mut s, SCRIPT, "ghosts.import", sent).expect("begins");
    made_up::finish_jobs(&mut s);
    let row = |s: &mut Session| {
        let list = call(s, SCRIPT, "ghosts.list", json!({ "all_tracks": true })).expect("lists");
        let all = list["ghosts"].as_array().expect("a list");
        all.last().expect("the import").clone()
    };
    let get = |s: &mut Session| call(s, SCRIPT, "ghosts.get", json!({ "ghost": "g1" }));
    let is = get(&mut s).expect("there");
    assert!(is["finish_time_raw"].is_null() && row(&mut s)["finish_time_raw"].is_null());
    assert_eq!(is["splits"].as_array().map(Vec::len), Some(3), "no finish");
    s.open_race(None);
    let is = get(&mut s).expect("elsewhere");
    assert!(is["finish_time_raw"].is_null() && row(&mut s)["finish_time_raw"].is_null());
    // Its clock runs to the end, though the car crosses the line.
    let run = TrackRun {
        crossings: vec![Crossing {
            point: SplitPoint::Finish,
            record: 200,
            time_raw: None,
        }],
    };
    let d = Driver::new(Ghost::decode(&bytes).expect("a ghost"), Some(&run));
    let l = d.live(249.0);
    assert_eq!((l.raw, l.finished, l.ended), (249 * TICK, false, true));
    assert!(d.notes.is_empty(), "{:?}", d.notes);
}

/// What is said about somebody's file is about that, not about the game's.
#[test]
fn a_brought_file_has_words_of_its_own() {
    let time = Some(200 * TICK as u32);
    let run = |crossings: &[(SplitPoint, usize, Option<u32>)]| TrackRun {
        crossings: crossings
            .iter()
            .map(|(point, record, time_raw)| Crossing {
                point: *point,
                record: *record,
                time_raw: *time_raw,
            })
            .collect(),
    };
    let checkpoint = SplitPoint::Checkpoint {
        lap: 0,
        checkpoint: 0,
    };
    let notes = |bytes: &[u8], run: &TrackRun, origin| {
        let g = Ghost::decode(bytes).expect("a ghost");
        Driver::from(g, Some(run), origin).notes.join(" ")
    };
    let whole = file(Drive::Straight, 200);
    let mut broken = whole.clone();
    let at = broken.len() / 2;
    broken[at..at + 40].fill(0xFF);
    let never = run(&[(checkpoint, 50, Some(50 * TICK as u32))]);
    let ahead = run(&[(SplitPoint::Finish, 100, time)]);
    let moved = run(&[
        (checkpoint, 10, Some(50 * TICK as u32)),
        (SplitPoint::Finish, 200, time),
    ]);
    for (bytes, run, both, only_game) in [
        (&broken, &never, "is damaged", "the game's own files"),
        (&whole, &ahead, "runs ahead of its car", "in the game"),
        (
            &whole,
            &moved,
            "The time of checkpoint 1",
            "was probably moved",
        ),
    ] {
        let (game, brought) = (
            notes(bytes, run, Origin::Game),
            notes(bytes, run, Origin::Brought),
        );
        assert!(game.contains(both) && game.contains(only_game), "{game}");
        assert!(
            brought.contains(both) && !brought.contains(only_game),
            "{brought}"
        );
    }
    // The same laps and checkpoints, but another track.
    let said = notes(&whole, &never, Origin::Brought);
    assert!(said.contains("never crosses this track's finish"), "{said}");
}

/// The timeline and a ghost's own time are two things as soon as it has an offset.
#[test]
fn a_moment_can_be_one_ghosts_own() {
    let mut s = with_race();
    call(&mut s, SCRIPT, "ghosts.import", import("Anna")).expect("begins");
    made_up::finish_jobs(&mut s);
    let set = json!({ "ghosts": "g1", "offset_steps": -30 });
    call(&mut s, SCRIPT, "ghosts.set", set).expect("sets");
    let mut at = |at: Json| {
        let r = call(&mut s, SCRIPT, "playback.seek", json!({ "at": at }));
        r.map(|r| r["step"].as_f64().expect("a step"))
    };
    assert_eq!(at(json!({ "race_s": 1 })), Ok(60.0));
    for own in [
        json!({ "ghost": "g1", "race_s": 1.0 }),
        json!({ "ghost": "g1", "step": 60 }),
    ] {
        assert_eq!(at(json!({ "of": own })), Ok(30.0));
    }
    assert_eq!(at(json!({ "of": { "ghost": "g1", "step": 0 } })), Ok(-30.0));
    assert_eq!(
        at(json!({ "of": { "ghost": "gold", "step": 60 } })),
        Ok(60.0)
    );
    let kind = |r: Result<f64, Error>| r.map_err(|e| e.kind);
    assert_eq!(
        kind(at(json!({ "of": { "ghost": "g1", "step": -1 } }))),
        Err(Kind::Invalid)
    );
    assert_eq!(
        kind(at(json!({ "of": { "ghost": "g7", "step": 1 } }))),
        Err(Kind::NotFound)
    );
}

/// Whole numbers may be written as `-60.0`, and an error says which field it is about.
#[test]
fn numbers_and_errors_name_what_they_are() {
    let mut p = playback();
    p.seek(100.0);
    call(&mut p.0, SCRIPT, "playback.step", json!({ "steps": -60.0 })).expect("steps");
    assert_eq!(p.ticks(), 40.0);
    let set = json!({ "ghosts": "gold", "skin": 3.0, "offset_steps": -5.0 });
    call(&mut p.0, SCRIPT, "ghosts.set", set).expect("sets");
    let mut said = |name: &str, params: Json| {
        let e = refused(&mut p.0, name, params);
        let field = e.data.iter().find(|(k, _)| *k == "field");
        let field = field.and_then(|(_, v)| v.as_str()).unwrap_or("").to_owned();
        assert!(
            e.kind == Kind::Invalid && !e.message.contains("PRIVATE"),
            "{e}"
        );
        (field, e.message)
    };
    for (name, params, field, message) in [
        (
            "playback.step",
            json!({ "steps": 0.5 }),
            "steps",
            "a whole number",
        ),
        (
            "playback.step",
            json!({ "steps": 1e10 }),
            "steps",
            "a whole number",
        ),
        (
            "ghosts.set",
            json!({ "ghosts": "gold", "skin": "PRIVATE" }),
            "skin",
            "a whole number",
        ),
        // The first one that is wrong, whatever else is right or missing.
        (
            "ghosts.set",
            json!({ "skin": true }),
            "skin",
            "a whole number",
        ),
        ("ghosts.set", json!({ "ghosts": 5 }), "ghosts", "wrong kind"),
        (
            "ghosts.set",
            json!({ "ghosts": "PRIVATE" }),
            "ghosts",
            "g12",
        ),
        (
            "playback.seek",
            json!({ "at": { "PRIVATE": 1 } }),
            "at",
            "expected one of",
        ),
        ("jobs.get", json!({ "job": "PRIVATE" }), "job", "like j7"),
        (
            "ghosts.set",
            json!({ "ghosts": "gold", "PRIVATE": 1 }),
            "",
            "unknown field",
        ),
        (
            "ghosts.set",
            json!({ "skin": 1 }),
            "",
            "missing field `ghosts`",
        ),
        ("playback.step", json!([5]), "", "an object"),
    ] {
        let (f, m) = said(name, params.clone());
        assert!(f == field && m.contains(message), "{params}: {f:?} {m:?}");
        assert!(field.is_empty() || m.starts_with(field), "{m}");
    }
}

/// Ghosts whose track is not open can be listed and looked at. Nothing is read for that.
#[test]
fn ghosts_of_other_tracks_can_be_asked_for() {
    let mut s = with_race();
    call(&mut s, SCRIPT, "ghosts.import", import("Anna")).expect("begins");
    made_up::finish_jobs(&mut s);
    s.put_ghosts(copies("des/easy/1", 1));
    let here = call(&mut s, SCRIPT, "ghosts.get", json!({ "ghost": "g1" })).expect("open");
    assert_eq!(here["notes"], json!([]));
    let names = |s: &mut Session, params: Json| {
        let list = call(s, SCRIPT, "ghosts.list", params).expect("lists");
        let all = list["ghosts"].as_array().expect("a list");
        let one = |g: &Json| format!("{} {} {}", g["ghost"], g["track"], g["state"]);
        all.iter()
            .map(one)
            .collect::<Vec<_>>()
            .join(", ")
            .replace('"', "")
    };
    let of_track = "gold sta/practice/0 ready, silver sta/practice/0 ready, bronze sta/practice/0 ready, g1 sta/practice/0 ready";
    assert_eq!(names(&mut s, json!({})), of_track);
    let all = json!({ "all_tracks": true });
    assert_eq!(
        names(&mut s, all.clone()),
        format!("{of_track}, g2 des/easy/1 elsewhere")
    );
    s.open_race(None);
    assert_eq!(
        names(&mut s, all),
        "g1 sta/practice/0 elsewhere, g2 des/easy/1 elsewhere"
    );
    let there = call(&mut s, SCRIPT, "ghosts.get", json!({ "ghost": "g1" })).expect("known");
    assert!(!s.is_busy() && there["notes"].is_null());
    for same in ["track", "time_raw", "last_step", "splits"] {
        assert_eq!(there[same], here[same], "{same}");
    }
    // All of the project's ghosts of the open track, and never more than that.
    let own = json!({ "ghosts": "own" });
    assert_eq!(
        refused(&mut s, "ghosts.remove", own.clone()).kind,
        Kind::NotNow
    );
    s.open_race(Some(made_up::race()));
    call(&mut s, SCRIPT, "ghosts.remove", own.clone()).expect("removes");
    assert!(!s.state().doc.has(1) && s.state().doc.has(2));
    call(&mut s, SCRIPT, "ghosts.remove", own).expect("nothing left to do");
    assert_eq!(
        s.history().words().last().map(|w| w.1),
        Some("Remove all of the project's")
    );
}
