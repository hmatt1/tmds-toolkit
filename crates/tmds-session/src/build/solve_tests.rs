//! Solving a made-up puzzle ([`super::made_up`]): start at x 8, checkpoint at x 9, finish at x 8; to build with are three blocks 1 and one block 2. The rules
//! themselves are compared with the game's in tmds-oracle (`puzzle_vs_game.rs`), the 15 puzzles are in `tests/build_with_the_game.rs`.

use std::sync::Arc;

use serde_json::{Value as Json, json};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{CustomSource, TrackKind, TrackSource};

use super::{BlockKit, BuiltTrack, Record, medal_of, read};
use crate::error::{Error, Kind};
use crate::history::Caller;
use crate::made_up;
use crate::session::Session;

const PERSON: Caller = Caller::Person;
const PROGRAM: Caller = Caller::Connection(3);

fn session() -> Session {
    let mut s = Session::default();
    s.set_blocks(Some(Arc::new(super::made_up::kit())));
    s.set_now(1000);
    s.set_chance(7);
    s
}

fn ok(s: &mut Session, name: &str, params: Json) -> Json {
    let r = s.call(PERSON, name, params);
    r.unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// What is wrong with a call, by its `why`.
fn no(s: &mut Session, name: &str, params: Json) -> Json {
    let e = s.call(PERSON, name, params).expect_err(name);
    assert_eq!(e.kind, Kind::Invalid, "{name}: {e}");
    let why = e.data.into_iter().find(|(k, _)| *k == "why");
    why.expect("it says why").1
}

fn block(id: u8, x: i32, z: i32) -> Json {
    json!({ "block": format!("sta/0x{id:02x}"), "cell": [x, 0, z] })
}

fn place(s: &mut Session, all: &[Json]) -> Json {
    ok(s, "build.place", json!({ "blocks": all }))
}

/// The puzzle in the builder, as `t1`.
fn solving() -> Session {
    let mut s = session();
    let made = ok(
        &mut s,
        "build.solve",
        json!({ "puzzle": "puz/easy/0", "open": true }),
    );
    assert_eq!(made, json!({ "track": "t1", "is_new": true }));
    s
}

fn is(s: &Session, n: u32) -> (&Arc<BlockKit>, &Arc<BuiltTrack>, &Record) {
    let state = s.state();
    let (track, record) = (state.doc.built(n), state.building.record(n));
    let kit = state.building.kit().expect("blocks");
    (kit, track.expect("a track"), record.expect("its record"))
}

/// How many of block 1 and of block 2 are left, and all blocks on the field.
fn left(s: &mut Session) -> (u64, u64, u64) {
    let got = ok(s, "build.get", json!({}));
    let of = |i: usize| {
        let left = &got["puzzle"]["to_build_with"][i]["left"];
        left.as_u64().expect("a number")
    };
    (of(0), of(1), got["blocks"].as_u64().expect("a number"))
}

fn file(s: &Session, n: u32) -> Json {
    serde_json::from_slice(&s.track_file(n).expect("a file")).expect("json")
}

fn bring(s: &mut Session, file: &Json) -> Result<u32, Error> {
    s.bring_track(&serde_json::to_vec(file).expect("json"))
}

#[test]
fn there_is_one_solution_to_go_on_with() {
    let mut s = solving();
    let got = ok(&mut s, "build.get", json!({ "names": true }));
    assert_eq!(got["name"], "Puzzle B1, my solution");
    assert_eq!(got["solves"], "puz/easy/0");
    assert_eq!(
        (&got["laps"], &got["missing"], &got["blocks"]),
        (&json!(1), &json!([]), &json!(3))
    );
    let puzzle = json!({
        "track": "puz/easy/0", "given": 3, "medal": null,
        "to_build_with": [
            { "block": "sta/0x01", "left": 3, "of": 3 },
            { "block": "sta/0x02", "left": 1, "of": 1 },
        ],
    });
    assert_eq!(got["puzzle"], puzzle);
    ok(&mut s, "build.close", json!({}));
    let again = json!({ "puzzle": "Puzzle B1", "open": true });
    let there = json!({ "track": "t1", "is_new": false });
    assert_eq!(ok(&mut s, "build.solve", again), there);
    assert_eq!(s.state().building.open(), Some(1));
    // By the name of a solution as well, for whoever drives on one.
    let (kit, t, record) = is(&s, 1);
    assert_eq!(kit.source(t, record).name(), "puz/easy/0", "nothing placed");
    place(&mut s, &[block(1, 8, 16)]);
    let (kit, t, record) = is(&s, 1);
    let name = kit.source(t, record).name();
    assert!(name.starts_with("puz/easy/0/") && name.len() == 51);
    let by_name = json!({ "puzzle": name });
    assert_eq!(ok(&mut s, "build.solve", by_name), there);
    // A program has its own, and leaves the person's alone.
    let theirs = s.call(PROGRAM, "build.solve", json!({ "puzzle": "puz/easy/0" }));
    assert_eq!(theirs.unwrap(), json!({ "track": "t2", "is_new": true }));
    let theirs = s.call(PROGRAM, "build.solve", json!({ "puzzle": "puz/easy/0" }));
    assert_eq!(theirs.unwrap(), json!({ "track": "t2", "is_new": false }));
    let mine = json!({ "puzzle": "puz/easy/0" });
    assert_eq!(ok(&mut s, "build.solve", mine), there, "not the program's");
    for (bad, kind) in [
        ("sta/easy/0", Kind::NotFound),
        ("puz/easy/1", Kind::NotFound),
        ("puz/easy/9", Kind::Invalid),
    ] {
        let e = s.call(PERSON, "build.solve", json!({ "puzzle": bad }));
        assert_eq!(e.unwrap_err().kind, kind, "{bad}");
    }
    let list = ok(&mut s, "build.list", json!({}));
    assert_eq!(list["tracks"][1]["solves"], "puz/easy/0");
    ok(&mut s, "build.new", json!({ "environment": "stadium" }));
    let list = ok(&mut s, "build.list", json!({}));
    assert_eq!(list["tracks"][2].get("solves"), None);
}

#[test]
fn a_solution_keeps_the_rules_of_its_puzzle() {
    let mut s = solving();
    let mut put = |b: Json| {
        no(
            &mut s,
            "build.place",
            json!({ "blocks": [b], "replace": true }),
        )
    };
    assert_eq!(put(block(1, 8, 17)), "on_given");
    assert_eq!(put(block(3, 1, 1)), "not_in_stock");
    let given = block(0x18, 9, 12);
    let moved = json!({ "block": given, "cell": [1, 0, 1] });
    assert_eq!(no(&mut s, "build.move", moved), "given");
    let turned = json!({ "block": given, "rotation": 1 });
    assert_eq!(no(&mut s, "build.move", turned), "given");
    let gone = json!({ "blocks": [given] });
    assert_eq!(no(&mut s, "build.remove", gone), "given");
    assert_eq!(no(&mut s, "build.set", json!({ "laps": 3 })), "puzzle");
    assert_eq!(left(&mut s), (3, 1, 3));
    assert!(s.history().is_empty(), "nothing has happened");

    place(&mut s, &[1, 2, 3].map(|x| block(1, x, 1)));
    assert_eq!(left(&mut s), (0, 1, 6));
    let mut put = |b: Json| {
        no(
            &mut s,
            "build.place",
            json!({ "blocks": [b], "replace": true }),
        )
    };
    assert_eq!(put(block(1, 4, 1)), "used_up");
    // As with the game's bar, which gives none at 0: also not for the place of one of its kind.
    assert_eq!(put(block(1, 3, 1)), "used_up");
    let onto = json!({ "block": block(1, 1, 1), "cell": [8, 0, 5], "replace": true });
    assert_eq!(no(&mut s, "build.move", onto), "on_given");
    // Another one takes its place, and it can be used again.
    let over = json!({ "blocks": [block(2, 1, 1)], "replace": true });
    ok(&mut s, "build.place", over);
    assert_eq!(left(&mut s), (1, 0, 6));
    // Moving and turning cost nothing.
    let moved = json!({ "block": block(1, 2, 1), "cell": [5, 0, 5], "rotation": 2 });
    ok(&mut s, "build.move", moved);
    assert_eq!(left(&mut s), (1, 0, 6));
    ok(
        &mut s,
        "build.remove",
        json!({ "blocks": [block(2, 1, 1)] }),
    );
    assert_eq!(left(&mut s), (1, 1, 5));

    // All of one's own go in one step, and undo brings them back.
    ok(&mut s, "build.clear", json!({}));
    assert_eq!(left(&mut s), (3, 1, 3));
    for want in [(1, 1, 5), (1, 0, 6), (1, 0, 6), (0, 1, 6), (3, 1, 3)] {
        ok(&mut s, "edit.undo", json!({}));
        assert_eq!(left(&mut s), want);
    }
    for want in [(0, 1, 6), (1, 0, 6), (1, 0, 6), (1, 1, 5), (3, 1, 3)] {
        ok(&mut s, "edit.redo", json!({}));
        assert_eq!(left(&mut s), want);
    }
    // All or none.
    let some = [block(1, 1, 1), block(1, 2, 1), block(1, 9, 12)];
    assert_eq!(
        no(&mut s, "build.place", json!({ "blocks": some })),
        "on_given"
    );
    assert_eq!(left(&mut s), (3, 1, 3));
}

/// On a track of one's own nothing of that holds, and all blocks go.
#[test]
fn a_track_of_ones_own_can_be_cleared_as_well() {
    let mut s = session();
    let new = json!({ "environment": "stadium", "open": true });
    ok(&mut s, "build.new", new);
    place(&mut s, &[1, 2, 3, 4].map(|x| block(1, x, 1)));
    ok(&mut s, "build.clear", json!({}));
    let got = ok(&mut s, "build.get", json!({}));
    assert_eq!((&got["blocks"], got.get("puzzle")), (&json!(0), None));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(ok(&mut s, "build.get", json!({}))["blocks"], 5);
}

#[test]
fn what_fits_is_what_is_left() {
    let mut s = solving();
    let offered = |s: &mut Session| {
        let end = json!({ "cell": [8, 0, 17], "side": "-z" });
        let fits = ok(s, "build.fits", json!({ "end": end }));
        let all = fits["fits"].as_array().expect("a list");
        let mut all: Vec<Json> = all.iter().map(|f| f["block"].clone()).collect();
        all.sort_by_key(Json::to_string);
        assert_eq!(fits["total"], all.len());
        all
    };
    assert_eq!(offered(&mut s), ["sta/0x01", "sta/0x02"]);
    place(&mut s, &[block(2, 1, 1)]);
    assert_eq!(offered(&mut s), ["sta/0x01"]);
    place(&mut s, &[1, 2, 3].map(|x| block(1, x, 2)));
    assert_eq!(offered(&mut s), [] as [&str; 0]);
}

#[test]
fn its_file_says_what_it_solves() {
    let mut s = solving();
    place(&mut s, &[block(1, 8, 16), block(2, 8, 15)]);
    let f = file(&s, 1);
    for (field, want) in [
        ("needs", json!(2)),
        ("version", json!(2)),
        ("kind", json!("puzzle")),
        ("solves", json!("puz/easy/0")),
        ("laps", json!(1)),
        ("goals", Json::Null),
        ("time_of_day", json!("sunset")),
    ] {
        assert_eq!(f[field], want, "{field}");
    }
    let bytes = s.track_to_store(1).expect("it can be read again");
    let mut other = session();
    let n = other.bring_track(&bytes).expect("ours");
    assert_eq!(is(&other, n).1, is(&s, 1).1);
    assert_eq!(is(&other, n).2.kind(), TrackKind::Puzzle);
    assert_eq!(is(&other, n).2.no_solution(), None);
    assert!(other.is_as_in(n, &bytes));
    // All others are as they were, and an older version reads them.
    ok(&mut s, "build.new", json!({ "environment": "stadium" }));
    let race = file(&s, 2);
    assert_eq!((&race["needs"], &race["version"]), (&json!(1), &json!(1)));
    // A newer one is not read by guessing.
    let mut newer = f.clone();
    newer["needs"] = 5.into();
    let e = bring(&mut other, &newer).unwrap_err();
    assert_eq!(e.data, [("why", json!("newer"))]);
    // Laps that somebody has written there mean nothing.
    let mut laps = f;
    laps["laps"] = 7.into();
    let n = bring(&mut other, &laps).expect("ours");
    assert_eq!(is(&other, n).1.laps, 1);
}

/// It is not refused: it is a track of one's own, and says why.
#[test]
fn a_file_that_breaks_a_rule_is_no_solution() {
    let mut s = solving();
    place(&mut s, &[block(1, 8, 16)]);
    let good = file(&s, 1);
    let with = |f: &dyn Fn(&mut Json)| {
        let mut bad = good.clone();
        f(&mut bad);
        bad
    };
    let push = |b: &mut Json, id: &str, x: i32| {
        let all = b["blocks"].as_array_mut().expect("a list");
        all.push(json!([id, x, 0, 1, 0]));
    };
    let cases = [
        (
            with(&|b| (1..4).for_each(|x| push(b, "sta/0x01", x))),
            "Puzzle B1 gives no more blocks sta/0x01",
        ),
        (
            with(&|b| push(b, "sta/0x03", 1)),
            "Puzzle B1 has no block sta/0x03 to build with",
        ),
        (
            with(&|b| b["blocks"][1][4] = 2.into()),
            "this block belongs to the puzzle: it stays where it is",
        ),
        (
            with(&|b| b["blocks"][3] = json!(["sta/0x01", 9, 0, 12, 0])),
            "it can't stand on a block that belongs to the puzzle",
        ),
        (
            with(&|b| b["solves"] = "puz/hard/0".into()),
            "the open game has no such puzzle: they are puz/practice/0 to puz/extreme/2",
        ),
        (
            with(&|b| b["solves"] = Json::Null),
            "it does not say which puzzle it is for",
        ),
    ];
    for (bad, why) in cases {
        let mut s = session();
        let n = bring(&mut s, &bad).unwrap_or_else(|e| panic!("{why}: {e}"));
        let record = is(&s, n).2;
        assert_eq!(record.no_solution(), Some(why));
        assert_eq!((record.kind(), record.solves()), (TrackKind::Race, None));
        // Its file is as it is: whoever stores tracks does not take it for a changed one.
        assert!(s.is_as_in(n, &serde_json::to_vec(&bad).unwrap()), "{why}");
        ok(&mut s, "build.open", json!({ "track": "t1" }));
        let got = ok(&mut s, "build.get", json!({}));
        assert_eq!(got["no_solution"], why);
        assert_eq!(got.get("puzzle"), None);
        // One goes on with it by the rules of every other track, and an older version can read it.
        place(&mut s, &[block(3, 5, 5)]);
        let now = file(&s, n);
        assert_eq!((&now["kind"], &now["needs"]), (&json!("race"), &json!(1)));
        assert_eq!(now.get("solves"), None);
    }
}

/// An earlier state out of a file that has been changed by hand is no way around the rules.
#[test]
fn nobody_goes_back_to_what_is_no_solution() {
    let mut s = solving();
    place(&mut s, &[block(1, 8, 16)]);
    let mut f = file(&s, 1);
    let all = f["blocks"].as_array().expect("a list").clone();
    f["before"] = json!([
        { "when": 5, "laps": 1, "blocks": all[..3] },
        { "when": 6, "laps": 1, "blocks": all[1..] },
    ]);
    let n = bring(&mut s, &f).expect("the track itself is good");
    let back = |when: u32| json!({ "when": when, "track": format!("t{n}") });
    assert_eq!(no(&mut s, "build.go_back", back(6)), "given");
    assert_eq!(is(&s, n).1.layout.len(), 4);
    ok(&mut s, "build.go_back", back(5));
    assert_eq!(is(&s, n).1.layout.len(), 3);
}

#[test]
fn a_copy_is_another_solution_and_a_free_one_is_a_race() {
    let mut s = solving();
    place(&mut s, &[block(1, 8, 16)]);
    ok(&mut s, "build.copy", json!({ "track": "t1" }));
    let of = TrackSource::parse("puz/easy/0");
    assert_eq!(is(&s, 2).2.solves(), of);
    assert_eq!(is(&s, 1).1.layout, is(&s, 2).1.layout);
    // The one that was changed last is gone on with.
    let solve = json!({ "puzzle": "puz/easy/0" });
    assert_eq!(ok(&mut s, "build.solve", solve)["track"], "t2");
    // Its blocks are the same as those of a race, and still that is another track.
    let (kit, t, record) = is(&s, 1);
    let print = kit.fingerprint(t);
    let as_race = TrackSource::custom(CustomSource::Layout(print), Environment::Stadium, false);
    assert_ne!(kit.source(t, record), as_race);
    assert_eq!(kit.source(t, &Record::default()), as_race);
    let name = kit.source(t, record).name();
    let found = s.own_track(&name, PERSON).expect("it names one");
    assert_eq!(found.expect("it is built here").packed.pieces.len(), 4);
    let race = s.own_track(&as_race.name(), PERSON).expect("it names one");
    assert_eq!(race.unwrap_err().kind, Kind::NotFound);
}

/// The made-up road, as if it were what the solution looks like.
fn open_the_road(s: &mut Session, source: TrackSource) {
    let mut race = made_up::race();
    race.source = source;
    s.open_race(Some(race));
}

fn to_the_finish(s: &mut Session) -> u32 {
    if !s.state().drive.is_on() {
        ok(s, "drive.start", json!({}));
    }
    s.let_go(false);
    for _ in 0..20_000 {
        let wheel = s.state().drive.wheel();
        if let Some(w) = wheel.filter(|w| w.status() == crate::Status::Over) {
            return w.finish_raw().expect("a time").unsigned_abs();
        }
        if wheel.is_some_and(|w| w.step_now() == 0) {
            s.press(crate::Buttons::ACCELERATE);
        }
        s.advance(1.0 / 60.0, made_up::SEEN);
        s.start_jobs();
    }
    panic!("never over");
}

#[test]
fn a_drive_on_it_leaves_its_time_with_the_solution() {
    let mut s = solving();
    // Nothing placed: that is the puzzle itself, and a solution as well.
    for blocks in [vec![], vec![block(1, 8, 16)]] {
        if !blocks.is_empty() {
            place(&mut s, &blocks);
        }
        let (kit, t, record) = is(&s, 1);
        let (source, print) = (kit.source(t, record), kit.fingerprint(t));
        open_the_road(&mut s, source);
        let time = to_the_finish(&mut s);
        assert!(s.state().drive.wheel().is_some_and(crate::Wheel::is_test));
        ok(&mut s, "drive.stop", json!({}));
        assert_eq!(s.state().held(), (None, None), "nobody is asked about it");
        let (kit, _, record) = is(&s, 1);
        let best = record.best(print).expect("a time");
        assert_eq!((best.time_raw, best.kind), (time, TrackKind::Puzzle));
        let puzzle = kit.puzzle(source).expect("the puzzle");
        let medal = medal_of(puzzle, best);
        let got = ok(&mut s, "build.get", json!({}));
        assert_eq!(got["best_s"], json!(f64::from(time) / 4096.0));
        assert_eq!(got["puzzle"]["medal"], json!(medal));
    }
    let f = file(&s, 1);
    assert_eq!(f["times"][1]["kind"], "puzzle");
    let (_, record) = read(&serde_json::to_vec(&f).unwrap()).expect("ours");
    assert_eq!(record.times, is(&s, 1).2.times);

    // Raced, with the builder closed: the time stays with the solution as well, if it is the best there.
    let (kit, t, record) = is(&s, 1);
    let (print, source) = (kit.fingerprint(t), kit.source(t, record));
    s.state_mut()
        .building
        .records
        .get_mut(&1)
        .expect("t1")
        .times
        .pop();
    assert!(is(&s, 1).2.best(print).is_none());
    ok(&mut s, "build.close", json!({}));
    open_the_road(&mut s, source);
    let time = to_the_finish(&mut s);
    assert!(!s.state().drive.wheel().is_some_and(crate::Wheel::is_test));
    ok(&mut s, "drive.stop", json!({}));
    assert_eq!(is(&s, 1).2.best(print).map(|b| b.time_raw), Some(time));
    ok(&mut s, "build.open", json!({ "track": "t1" }));

    // A race with the same blocks is another track: a drive there is one like any other.
    let as_race = TrackSource::custom(CustomSource::Layout(print), Environment::Stadium, false);
    open_the_road(&mut s, as_race);
    to_the_finish(&mut s);
    assert!(!s.state().drive.wheel().is_some_and(crate::Wheel::is_test));
    assert_eq!(is(&s, 1).2.times.len(), 2);
}

/// Where finished drives are stored by themselves, so is that of a solution, by the solution's name. In all else it is a test drive: it is no
/// try, and without the storing nobody is asked about it.
#[test]
fn a_finish_on_it_is_stored_like_any_other() {
    let mut s = solving();
    s.store_finished(true);
    for (n, blocks) in [vec![], vec![block(1, 8, 16)]].iter().enumerate() {
        if !blocks.is_empty() {
            place(&mut s, blocks);
        }
        let (kit, t, record) = is(&s, 1);
        let (source, print) = (kit.source(t, record), kit.fingerprint(t));
        assert_eq!(source.layout.is_some(), n > 0);
        open_the_road(&mut s, source);
        let time = to_the_finish(&mut s);
        let w = s.state().drive.wheel().expect("at the wheel");
        assert!(w.is_test() && !w.is_a_try() && s.state().stores_this_drive());
        assert!(s.state().at_finish().is_some());
        ok(&mut s, "drive.stop", json!({}));
        let all = s.take_finished();
        assert_eq!(all.len(), 1, "once");
        assert_eq!(
            (all[0].track, all[0].time_raw.map(i32::unsigned_abs)),
            (source, Some(time))
        );
        s.finished_is_safe(all[0].id());
        let best = is(&s, 1).2.best(print).expect("a time");
        assert_eq!(best.time_raw, time, "the time stays there as well");
    }
    assert!(s.state().tries_here().is_empty());

    // By any way out, and nothing before the line.
    ok(&mut s, "drive.start", json!({}));
    ok(&mut s, "drive.stop", json!({}));
    assert!(s.take_finished().is_empty());
    ok(&mut s, "drive.start", json!({}));
    s.let_go(false);
    while s
        .state()
        .drive
        .wheel()
        .is_none_or(|w| w.finish_raw().is_none())
    {
        s.press(crate::Buttons::ACCELERATE);
        s.advance(1.0 / 60.0, made_up::SEEN);
        s.start_jobs();
    }
    ok(&mut s, "drive.stop", json!({}));
    assert_eq!(s.take_finished().len(), 1, "it still rolled");

    // The switch is off.
    s.want_finished_stored(false);
    to_the_finish(&mut s);
    assert!(!s.state().stores_this_drive());
    assert!(
        s.state().at_finish().is_none() && !s.state().unsaved().iter().any(|t| t.contains("last"))
    );
    ok(&mut s, "drive.stop", json!({}));
    assert_eq!(
        (s.take_finished().len(), s.state().held()),
        (0, (None, None))
    );
}

/// By the time alone, which has to be less than the goal, and only if it was driven in one go.
#[test]
fn a_medal_is_won_as_in_the_game() {
    let mut s = solving();
    let print = [7; 20];
    let mut won = |time_raw: u32, not_in_one_go: u32| {
        let new = super::Finished {
            time_raw,
            retries: 3,
            not_in_one_go,
            drive: None,
        };
        let record = s.state_mut().building.records.get_mut(&1).expect("t1");
        record.times.clear();
        assert!(record.add_time(print, &new, &[]));
        let (kit, _, record) = is(&s, 1);
        let puzzle = kit.puzzle_of(record).expect("there").expect("a puzzle");
        medal_of(puzzle, record.best(print).expect("a time"))
    };
    let second = 1 << 12;
    assert_eq!(won(10 * second - 1, 0), Some("gold"));
    assert_eq!(won(10 * second, 0), Some("silver"));
    assert_eq!(won(20 * second, 0), Some("bronze"));
    assert_eq!(won(30 * second, 0), None);
    assert_eq!(won(second, tmds_sim::ghost::WENT_BACK), None);
}
