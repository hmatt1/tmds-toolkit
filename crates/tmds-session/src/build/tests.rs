//! Building with made-up blocks. With the game's own: `tests/build_with_the_game.rs`.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value as Json, json};
use tmds_core::build::{Block, Layout};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{CustomSource, TrackSource};
use tmds_sim::Buttons;

use super::{Before, BuiltTrack, MAX_BEFORE, MAX_TIMES, Record, is_ours, read, write};
use crate::error::{Error, Kind};
use crate::history::Caller;
use crate::made_up;
use crate::session::Session;
use crate::{Command, EditRedo, EditUndo};

const PERSON: Caller = Caller::Person;
const PROGRAM: Caller = Caller::Connection(3);

/// A session with a made-up game that has these Stadium blocks, all of one cell: 0x01 and 0x02 on the ground and raised, 0x03 only on the
/// ground, 0x04 a start, 0x07 a finish, 0x17 a multilap start, 0x18 a checkpoint.
fn session() -> Session {
    let mut s = Session::default();
    s.set_blocks(Some(Arc::new(super::made_up::kit())));
    s.set_now(1000);
    s.set_chance(7);
    s
}

fn call(s: &mut Session, who: Caller, name: &str, params: Json) -> Result<Json, Error> {
    s.call(who, name, params)
}

fn ok(s: &mut Session, who: Caller, name: &str, params: Json) -> Json {
    call(s, who, name, params).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn block(id: u8, x: i32, y: i32, z: i32) -> Json {
    json!({ "block": format!("sta/0x{id:02x}"), "cell": [x, y, z] })
}

fn put(s: &mut Session, who: Caller, id: u8, x: i32, z: i32) {
    let params = json!({ "blocks": [block(id, x, 0, z)], "track": "t1" });
    ok(s, who, "build.place", params);
}

/// Id and x of every block, in their order.
fn blocks(s: &Session, n: u32) -> Vec<(u8, u8)> {
    let t = s.state().doc.built(n).expect("a track");
    t.layout.blocks().map(|(_, b)| (b.id, b.cell[0])).collect()
}

/// A track of the person's in the builder, with its start at x 8.
fn with_a_track() -> Session {
    let mut s = session();
    let made = ok(
        &mut s,
        PERSON,
        "build.new",
        json!({ "environment": "stadium", "open": true }),
    );
    assert_eq!(made["track"], "t1");
    s
}

fn undo(s: &mut Session, who: Caller) -> Result<Json, Error> {
    call(s, who, "edit.undo", Json::Null)
}

#[test]
fn a_new_track_has_a_start_and_undo_leaves_it() {
    let mut s = with_a_track();
    assert_eq!(blocks(&s, 1), [(4, 8)]);
    assert_eq!(s.state().building.open(), Some(1));
    assert!(s.history().is_empty());
    assert_eq!(undo(&mut s, PERSON).unwrap()["undone"], Json::Null);
    assert_eq!(blocks(&s, 1), [(4, 8)]);
    let got = ok(&mut s, PERSON, "build.get", Json::Null);
    assert_eq!(got.get("name"), None, "it can be personal");
    let got = ok(&mut s, PERSON, "build.get", json!({ "names": true }));
    assert_eq!(got["name"], "My track");
    assert_eq!(got["missing"], json!(["finish"]));
    assert_eq!(
        (&got["laps"], &got["most_blocks"]),
        (&json!(1), &json!(126))
    );
    let next = json!({ "environment": "stadium" });
    assert_eq!(ok(&mut s, PERSON, "build.new", next)["track"], "t2");
    let list = ok(&mut s, PERSON, "build.list", Json::Null);
    assert_eq!(list["tracks"][1].get("name"), None);
    let list = ok(&mut s, PERSON, "build.list", json!({ "names": true }));
    assert_eq!(list["tracks"][1]["name"], "My track 2");
    assert_eq!(list["tracks"][0]["open"], true);
}

#[test]
fn everything_can_be_taken_back_and_done_again() {
    let mut s = with_a_track();
    let mut states = vec![s.state().doc.built(1).cloned()];
    let steps = [
        (
            "build.place",
            json!({ "blocks": [block(2, 8, 0, 16), block(1, 8, 0, 15)] }),
        ),
        (
            "build.move",
            json!({ "block": block(1, 8, 0, 15), "rotation": 2 }),
        ),
        (
            "build.place",
            json!({ "blocks": [block(7, 8, 0, 16)], "replace": true }),
        ),
        ("build.set", json!({ "name": "Night ride", "laps": 5 })),
        ("build.remove", json!({ "blocks": [block(4, 8, 0, 17)] })),
    ];
    for (name, params) in steps {
        ok(&mut s, PERSON, name, params);
        states.push(s.state().doc.built(1).cloned());
    }
    for was in states.iter().rev().skip(1) {
        undo(&mut s, PERSON).unwrap();
        assert_eq!(s.state().doc.built(1).cloned(), *was);
    }
    for will in states.iter().skip(1) {
        ok(&mut s, PERSON, "edit.redo", Json::Null);
        assert_eq!(s.state().doc.built(1).cloned(), *will);
    }
}

#[test]
fn a_block_says_why_it_cannot_be_there() {
    let mut s = with_a_track();
    let mut why = |blocks: Json, replace: bool| {
        let params = json!({ "blocks": blocks, "replace": replace });
        let e = call(&mut s, PERSON, "build.place", params).unwrap_err();
        let data: BTreeMap<_, _> = e.data.into_iter().collect();
        (e.kind, data.get("why").cloned(), data.get("by").cloned())
    };
    let invalid = |w: &str| (Kind::Invalid, Some(json!(w)), None);
    assert_eq!(
        why(json!([block(3, 1, 1, 1)]), false),
        invalid("only_ground")
    );
    let other = json!([{ "block": "des/0x01", "cell": [1, 0, 1] }]);
    assert_eq!(why(other, false), invalid("environment"));
    let there = json!([{ "block": "sta/0x04", "cell": [8, 0, 17], "rotation": 0 }]);
    let occupied = (Kind::Occupied, None, Some(there));
    assert_eq!(why(json!([block(1, 8, 0, 17)]), false), occupied);
    assert_eq!(why(json!([block(99, 1, 0, 1)]), false).0, Kind::NotFound);
    for bad in [
        json!([]),
        json!([block(1, 20, 0, 0)]),
        json!([block(1, -1, 0, 0)]),
        json!([{ "block": "sta/7", "cell": [1, 0, 1] }]),
        json!([{ "block": "sta/0x07", "cell": [1, 0, 1], "rotation": 4 }]),
        json!([{ "block": "sta/0x07", "cell": [1, 0] }]),
    ] {
        assert_eq!(why(bad, true).0, Kind::Invalid);
    }
    // All or none.
    let half = json!([block(1, 1, 0, 1), block(3, 2, 1, 2)]);
    assert_eq!(why(half, false).0, Kind::Invalid);
    assert_eq!(blocks(&s, 1), [(4, 8)]);

    let all: Vec<Json> = (0..125).map(|i| block(1, i % 20, 0, i / 20)).collect();
    let all = json!({ "blocks": all });
    let put = ok(&mut s, PERSON, "build.place", all);
    assert_eq!(put["replaced"], json!([]));
    assert_eq!(blocks(&s, 1).len(), 126);
    let one_more = json!({ "blocks": [block(1, 0, 5, 0)] });
    let e = call(&mut s, PERSON, "build.place", one_more).unwrap_err();
    assert_eq!(e.kind, Kind::TooLarge);
}

#[test]
fn a_block_is_meant_by_what_it_is_and_its_cell() {
    let mut s = with_a_track();
    put(&mut s, PERSON, 1, 3, 3);
    for (name, field) in [("build.remove", "blocks"), ("build.move", "block")] {
        let gone = block(2, 3, 0, 3);
        let mut params = json!({ "rotation": 1 });
        if field == "blocks" {
            params = json!({ "blocks": [gone] });
        } else {
            params[field] = gone;
        }
        let e = call(&mut s, PERSON, name, params).unwrap_err();
        assert_eq!(e.kind, Kind::NotFound, "{name}");
    }
    let onto = json!({ "block": block(1, 3, 0, 3), "cell": [8, 0, 17] });
    let e = call(&mut s, PERSON, "build.move", onto).unwrap_err();
    assert_eq!(e.kind, Kind::Occupied);
    assert_eq!(blocks(&s, 1), [(4, 8), (1, 3)]);
}

/// The person's undo goes back to a state, whatever a program has done since, and redo brings all of it back.
#[test]
fn undo_is_never_stuck_because_of_a_program() {
    let mut s = with_a_track();
    put(&mut s, PERSON, 1, 1, 1);
    s.let_into_track(1, PROGRAM);
    put(&mut s, PROGRAM, 2, 2, 1);
    put(&mut s, PROGRAM, 3, 3, 1);
    let all = blocks(&s, 1);

    let undone = undo(&mut s, PERSON).unwrap();
    assert_eq!(undone["also"], json!({ "blocks": 2, "by": ["c3"] }));
    assert_eq!(blocks(&s, 1), [(4, 8)]);
    let also = s.take_also_undone().expect("something to say");
    assert_eq!((also.blocks, s.take_also_undone()), (2, None));
    // The program has nothing left to undo: it is gone already.
    assert_eq!(undo(&mut s, PROGRAM).unwrap()["undone"], Json::Null);

    ok(&mut s, PERSON, "edit.redo", Json::Null);
    assert_eq!(blocks(&s, 1), all);
    // And back once more, all in one.
    undo(&mut s, PERSON).unwrap();
    assert_eq!(blocks(&s, 1), [(4, 8)]);
    ok(&mut s, PERSON, "edit.redo", Json::Null);

    // The other way round it is a conflict: nobody takes back the person's work.
    put(&mut s, PROGRAM, 2, 4, 1);
    put(&mut s, PERSON, 1, 5, 1);
    assert_eq!(undo(&mut s, PROGRAM).unwrap_err().kind, Kind::Conflict);
    // The person's own steps on top of the program's go one by one.
    let undone = undo(&mut s, PERSON).unwrap();
    assert_eq!(undone.get("also"), None);
    assert_eq!(blocks(&s, 1).last(), Some(&(2, 4)));
    assert!(undo(&mut s, PROGRAM).is_ok(), "now it is the last one");
    assert_eq!(blocks(&s, 1), all);
}

/// The person, two programs, undo and redo by all of them in any order: the person can always go back to the beginning, and what the
/// history says it holds is what it holds.
#[test]
fn whatever_happens_the_person_gets_back_to_the_beginning() {
    let mut seed = 0x1234_5678_9abc_def1u64;
    let mut below = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for _ in 0..60 {
        let mut s = with_a_track();
        let other = Caller::Connection(4);
        s.let_into_track(1, PROGRAM);
        s.let_into_track(1, other);
        let first = s.state().doc.built(1).cloned();
        let mut taken_back = 0;
        for _ in 0..40 {
            let who = [PERSON, PROGRAM, other][below(3) as usize];
            match below(5) {
                0 => {
                    let undone = undo(&mut s, who);
                    assert!(who != PERSON || undone.is_ok(), "{undone:?}");
                    let also = undone.is_ok_and(|u| u.get("also").is_some());
                    taken_back += usize::from(also);
                }
                1 => drop(call(&mut s, who, "edit.redo", Json::Null)),
                _ => {
                    let cell = [below(6) as i32, 0, below(6) as i32];
                    let b = json!({ "block": "sta/0x01", "cell": cell });
                    let params = json!({ "blocks": [b], "replace": true, "track": "t1" });
                    ok(&mut s, who, "build.place", params);
                }
            }
            assert!(s.history().adds_up());
        }
        let mine = |s: &Session| s.history().words().any(|(who, _)| who == PERSON);
        let had_any = mine(&s);
        while mine(&s) {
            undo(&mut s, PERSON).expect("never stuck");
        }
        let theirs = s.history().len();
        if had_any && theirs == 0 {
            assert_eq!(s.state().doc.built(1).cloned(), first);
        }
        let _ = taken_back;
    }
}

#[test]
fn a_program_works_on_what_it_has_made() {
    let mut s = with_a_track();
    let params = json!({ "blocks": [block(1, 1, 0, 1)], "track": "t1" });
    let e = call(&mut s, PROGRAM, "build.place", params.clone()).unwrap_err();
    assert_eq!(e.kind, Kind::NotAllowed);
    assert_eq!(e.data, [("why", json!("persons_track"))]);

    let copy = ok(&mut s, PROGRAM, "build.copy", json!({ "track": "t1" }));
    assert_eq!(copy["track"], "t2");
    assert_eq!(s.state().building.open(), Some(1), "nothing jumps");
    let mut own = params.clone();
    own["track"] = "last".into();
    ok(&mut s, PROGRAM, "build.place", own);
    assert_eq!((blocks(&s, 1).len(), blocks(&s, 2).len()), (1, 2));
    // Another one's track is not theirs.
    let mut other = params.clone();
    other["track"] = "t2".into();
    let e = call(&mut s, Caller::Connection(9), "build.place", other.clone()).unwrap_err();
    assert_eq!(e.kind, Kind::NotAllowed);
    ok(
        &mut s,
        PERSON,
        "build.remove",
        json!({ "blocks": [block(1, 1, 0, 1)], "track": "t2" }),
    );

    s.let_into_track(1, PROGRAM);
    ok(&mut s, PROGRAM, "build.place", params);
    let got = ok(&mut s, PROGRAM, "build.get", json!({ "track": "t1" }));
    assert_eq!(
        got["before"],
        json!([{ "when": 1000, "blocks": 1 }]),
        "as it was then"
    );
}

#[test]
fn a_state_is_kept_before_the_first_change_of_a_visit() {
    let mut s = with_a_track();
    put(&mut s, PERSON, 1, 1, 1);
    let got = ok(&mut s, PERSON, "build.get", Json::Null);
    assert_eq!(
        got["before"],
        json!([]),
        "there was nothing before this visit"
    );
    let mut file = s.track_file(1).expect("a file");

    for visit in 1..=MAX_BEFORE as u64 + 2 {
        let mut s = session();
        s.set_now(visit * 10_000);
        assert_eq!(s.bring_track(&file).expect("ours"), 1);
        assert!(s.history().is_empty());
        assert_eq!(s.track_file(1).as_ref(), Some(&file), "only looked at");
        ok(
            &mut s,
            PERSON,
            "build.set",
            json!({ "track": "t1", "name": format!("Visit {visit}") }),
        );
        put(&mut s, PERSON, 2, 1, 1 + visit as i32);
        put(&mut s, PERSON, 2, 2, 1 + visit as i32);
        file = s.track_file(1).expect("a file");
        let got = ok(&mut s, PERSON, "build.get", json!({ "track": "t1" }));
        let kept = got["before"].as_array().expect("a list").clone();
        assert_eq!(kept.len(), (visit as usize).min(MAX_BEFORE));
        let last = &kept[kept.len() - 1];
        assert_eq!(last["when"], visit * 10_000);
        assert_eq!(
            last["blocks"],
            2 * visit,
            "without what this visit has done"
        );
    }

    let mut s = session();
    s.set_now(999_999);
    s.bring_track(&file).expect("ours");
    let now = blocks(&s, 1);
    let e = call(
        &mut s,
        PERSON,
        "build.go_back",
        json!({ "when": 5, "track": "t1" }),
    );
    assert_eq!(e.unwrap_err().kind, Kind::NotFound);
    ok(
        &mut s,
        PERSON,
        "build.go_back",
        json!({ "when": 30_000, "track": "t1" }),
    );
    assert_eq!(blocks(&s, 1).len(), 6);
    undo(&mut s, PERSON).unwrap();
    assert_eq!(blocks(&s, 1), now);
}

#[test]
fn a_file_keeps_everything() {
    let mut s = with_a_track();
    put(&mut s, PERSON, 7, 8, 5);
    assert!(s.add_track_time(1, 4096 * 50, 0));
    assert!(!s.add_track_time(1, 4096 * 60, 0), "slower");
    assert!(s.add_track_time(1, 4096 * 40, 0));
    let mut json: Json = serde_json::from_slice(&s.track_file(1).unwrap()).unwrap();
    assert_eq!(
        json["blocks"],
        json!([["sta/0x04", 8, 0, 17, 0], ["sta/0x07", 8, 0, 5, 0]])
    );
    assert_eq!(json["times"].as_array().map(Vec::len), Some(1));
    for (field, usual) in [
        ("format", json!("tmds-track")),
        ("needs", json!(1)),
        ("environment", json!("stadium")),
        ("kind", json!("race")),
        ("time_of_day", json!("day")),
        ("difficulty", json!("easy")),
        ("author", Json::Null),
        ("source", Json::Null),
        ("goals", Json::Null),
    ] {
        assert_eq!(json[field], usual, "{field}");
    }
    assert_eq!(json["id"].as_str().map(str::len), Some(16));

    // What a newer version has written stays, wherever it is.
    json["version"] = 7.into();
    json["weather"] = json!({ "rain": 0.5 });
    json["author"] = "Anna".into();
    json["times"][0]["car"] = "desert".into();
    let bytes = serde_json::to_vec(&json).unwrap();
    assert!(is_ours(&bytes));
    let mut s = session();
    s.bring_track(&bytes).unwrap();
    put(&mut s, PERSON, 1, 2, 2);
    let again: Json = serde_json::from_slice(&s.track_file(1).unwrap()).unwrap();
    for field in ["weather", "author", "times", "id", "name"] {
        assert_eq!(again[field], json[field], "{field}");
    }
    assert_eq!(again["blocks"].as_array().map(Vec::len), Some(3));
    // The time is another layout's now, and undo finds it again.
    let best =
        |s: &mut Session| ok(s, PERSON, "build.get", json!({ "track": "t1" }))["best_s"].clone();
    assert_eq!(best(&mut s), Json::Null);
    undo(&mut s, PERSON).unwrap();
    assert_eq!(best(&mut s), json!(40.0));
}

#[test]
fn a_file_from_a_stranger_is_refused_or_put_right() {
    let s = with_a_track();
    let good: Json = serde_json::from_slice(&s.track_file(1).unwrap()).unwrap();
    let why = |change: &dyn Fn(&mut Json)| {
        let mut j = good.clone();
        change(&mut j);
        let e = session().bring_track(&serde_json::to_vec(&j).unwrap());
        let e = e.expect_err("refused");
        let why = e.data.iter().find(|(k, _)| *k == "why");
        (
            e.kind,
            why.and_then(|(_, w)| w.as_str()).unwrap_or("").to_owned(),
        )
    };
    let refused = |w: &str| (Kind::RefusedFile, w.to_owned());
    assert_eq!(
        why(&|j| j["format"] = "tmds-project".into()),
        refused("not_recognised")
    );
    // The form for others is never stored, and is said to be what it is.
    assert_eq!(why(&|j| j["needs"] = 3.into()), refused("shared"));
    assert_eq!(why(&|j| j["needs"] = 5.into()), refused("newer"));
    assert_eq!(why(&|j| j["needs"] = Json::Null), refused("damaged"));
    assert_eq!(why(&|j| j["laps"] = 300.into()), refused("damaged"));
    assert_eq!(
        why(&|j| j["environment"] = "moon".into()),
        refused("damaged")
    );
    for bad in [
        json!([["sta/0x04", 8, 0, 20, 0]]),
        json!([["sta/0x04", 8, 0, 17, 4]]),
        json!([["des/0x04", 8, 0, 17, 0]]),
        json!([["my/road", 8, 0, 17, 0]]),
        json!([["sta/0x63", 8, 0, 17, 0]]),
        json!(vec![json!(["sta/0x01", 1, 0, 1, 0]); 127]),
    ] {
        assert_eq!(why(&|j| j["blocks"] = bad.clone()), refused("block"));
    }
    let e = session().bring_track(&vec![b'{'; super::MAX_TRACK_FILE + 1]);
    assert_eq!(e.unwrap_err().kind, Kind::TooLarge);
    for bytes in [
        &b""[..],
        b"{",
        b"[]",
        b"\xff\xfe",
        b"null",
        b"{\"format\":7}",
    ] {
        assert!(!is_ours(bytes));
        assert!(read(bytes).is_err());
    }

    // What is only odd is put right, and what is beside the blocks is no reason to refuse them.
    let mut odd = good.clone();
    odd["name"] = "\u{202e}  A\u{7}b \n".into();
    odd["times"] = json!([{ "layout": "xyz", "kind": "race", "time_raw": 5 }, { "layout": "00".repeat(20), "kind": "swim", "time_raw": 5 }]);
    odd["before"] = json!([{ "when": 5, "laps": 1, "blocks": [["my/road", 1, 0, 1, 0]] }]);
    odd["id"] = "not hex".into();
    let (track, record) = read(&serde_json::to_vec(&odd).unwrap()).unwrap();
    assert_eq!((&*track.name, record.id), ("Ab", None));
    assert_eq!((record.times.len(), record.before.len()), (0, 0));
    odd["name"] = "x".repeat(5000).into();
    let (track, _) = read(&serde_json::to_vec(&odd).unwrap()).unwrap();
    assert_eq!(track.name.chars().count(), 64);
    odd["name"] = "".into();
    let (track, _) = read(&serde_json::to_vec(&odd).unwrap()).unwrap();
    assert_eq!(&*track.name, "Track");
}

/// Files cut off anywhere, and with any byte changed, never do any harm.
#[test]
fn damaged_files_are_only_refused() {
    let mut s = with_a_track();
    put(&mut s, PERSON, 7, 8, 5);
    s.add_track_time(1, 1234, 0);
    let file = s.track_file(1).unwrap();
    for end in 0..file.len() {
        assert!(read(&file[..end]).is_err(), "{end}");
    }
    for at in 0..file.len() {
        for flip in [1, 2, 4, 32, 128] {
            let mut bad = file.clone();
            bad[at] ^= flip;
            if let Ok((t, r)) = read(&bad) {
                let written = write(&t, &r);
                let (track, record) = read(&written).expect("what was read can be written");
                assert_eq!(track, t);
                assert_eq!(write(&track, &record), written);
            }
        }
    }
}

#[test]
fn the_longest_track_fits_its_limit() {
    let blocks: Vec<Block> = (0..126)
        .map(|i| Block {
            id: 0x7f,
            cell: [19, i / 7, 10 + i % 7],
            turn: 3,
            own: None,
        })
        .collect();
    let layout = Layout::from_blocks(Environment::Stadium, &blocks).unwrap();
    let track = BuiltTrack {
        name: "\u{1f3ce}".repeat(64).into(),
        layout: layout.clone(),
        laps: 50,
    };
    let mut record = Record::default();
    for i in 0..2 * MAX_TIMES as u32 {
        let mut print = [0; 20];
        print[..4].copy_from_slice(&i.to_le_bytes());
        assert!(record.add_time(print, &finished(u32::MAX, 0, None), &[]));
    }
    assert_eq!(record.times.len(), MAX_TIMES);
    for when in 0..2 * MAX_BEFORE as u64 {
        let other = BuiltTrack {
            laps: 40 + when as u8,
            ..track.clone()
        };
        record.keep_state(&other, when, &no_drives());
    }
    assert_eq!(record.before.len(), MAX_BEFORE);
    let file = write(&track, &record);
    println!("{} bytes", file.len());
    assert!(file.len() < super::MAX_TRACK_FILE / 4, "{}", file.len());
    let (t, r) = read(&file).unwrap();
    let states: Vec<&Before> = r.before.iter().collect();
    assert_eq!((t, states.len()), (track, MAX_BEFORE));
}

#[test]
fn another_window_costs_nobody_their_work() {
    let mut s = with_a_track();
    put(&mut s, PERSON, 1, 1, 1);
    let old_id = s.state().building.record(1).and_then(|r| r.id);
    let new = s.split_track(1, "My track (other window)").unwrap();
    assert_eq!((new, s.state().building.open()), (2, Some(2)));
    assert_eq!(blocks(&s, 2), blocks(&s, 1));
    assert_ne!(s.state().building.record(2).and_then(|r| r.id), old_id);
    s.drop_track(1);
    assert!(s.state().doc.built(1).is_none());
    assert!(s.history().is_empty());
    assert_eq!(undo(&mut s, PERSON).unwrap()["undone"], Json::Null);
    assert_eq!(blocks(&s, 2).len(), 2);
}

#[test]
fn without_a_game_nothing_is_built() {
    let mut s = Session::default();
    let new = json!({ "environment": "stadium" });
    let e = call(&mut s, PERSON, "build.new", new).unwrap_err();
    assert_eq!(e.kind, Kind::NotNow);
    let mut s = with_a_track();
    s.close_game();
    assert_eq!(s.state().doc.all_built().count(), 0);
    let e = call(&mut s, PERSON, "build.get", Json::Null).unwrap_err();
    assert_eq!(e.kind, Kind::NotNow);
}

/// A trial changes nothing, and a view's commands are the same as a program's.
#[test]
fn trying_and_sending() {
    let mut s = with_a_track();
    let options = crate::Options {
        dry_run: true,
        ..crate::Options::default()
    };
    let params = json!({ "blocks": [block(1, 1, 0, 1)] });
    let crate::Answer::Now(Ok(a)) = s.call_from_outside(PERSON, "build.place", params, &options)
    else {
        panic!("at once");
    };
    assert_eq!((&a["would_change"], blocks(&s, 1).len()), (&json!(true), 1));
    let b = super::NewBlock::of(
        Environment::Stadium,
        Block {
            id: 1,
            cell: [1, 0, 1],
            turn: 1,
            own: None,
        },
    );
    let place: Command = crate::BuildPlace::of(vec![b]).into();
    s.run(PERSON, place).unwrap();
    assert_eq!(blocks(&s, 1).len(), 2);
    s.run(PERSON, EditUndo {}.into()).unwrap();
    s.run(PERSON, EditRedo {}.into()).unwrap();
    assert_eq!(blocks(&s, 1).len(), 2);
}

/// The number of blocks of every state that somebody can go back to.
fn states(s: &Session, n: u32) -> Vec<usize> {
    let r = s.state().building.record(n).expect("a track");
    r.before.iter().map(|b| b.layout.len()).collect()
}

/// *Go back to how it was before* loses nothing: what was there until now can be gone back to as well.
#[test]
fn going_back_keeps_what_was_built_since() {
    let mut s = with_a_track();
    let file = s.track_file(1).unwrap();
    // Another visit.
    let mut s = {
        s.close_game();
        let mut s = session();
        assert_eq!(s.bring_track(&file).unwrap(), 1);
        s
    };
    put(&mut s, PERSON, 1, 8, 11);
    put(&mut s, PERSON, 2, 8, 10);
    assert_eq!(states(&s, 1), [1]);
    s.set_now(2000);
    ok(
        &mut s,
        PERSON,
        "build.go_back",
        json!({ "when": 1000, "track": "t1" }),
    );
    assert_eq!((blocks(&s, 1).len(), states(&s, 1)), (1, vec![1, 3]));
    // And back again, which brings nothing new on the list.
    ok(
        &mut s,
        PERSON,
        "build.go_back",
        json!({ "when": 2000, "track": "t1" }),
    );
    assert_eq!((blocks(&s, 1).len(), states(&s, 1)), (3, vec![1, 3]));
    let mut other = session();
    other.bring_track(&s.track_file(1).unwrap()).unwrap();
    assert_eq!(states(&other, 1), [1, 3], "also in its file");
}

/// Many short visits of one day do not push out how the track was before.
#[test]
fn short_visits_leave_the_good_states() {
    const DAY: u64 = 86_400;
    let mut s = with_a_track();
    let state = |s: &mut Session, z: i32, when: u64| {
        put(s, PERSON, 1, 8, z);
        s.keep_track_state(1, when);
    };
    state(&mut s, 11, DAY);
    // The same again is no other state.
    s.keep_track_state(1, DAY + 5);
    assert_eq!(states(&s, 1), [2]);
    for (i, z) in (0..8).rev().enumerate() {
        state(&mut s, z, 5 * DAY + 60 * i as u64);
    }
    let left = states(&s, 1);
    assert_eq!(
        (left.len(), left[0], left[1]),
        (MAX_BEFORE, 2, 3),
        "{left:?}"
    );
    assert_eq!(left[4], 10, "and the newest");
    // Each with a day of its own: the oldest goes.
    let mut s = with_a_track();
    for z in 0..7 {
        state(&mut s, z, DAY * (1 + z as u64));
    }
    assert_eq!(states(&s, 1), [4, 5, 6, 7, 8]);
}

/// Another window stores the track again and again while this one builds on it: that is one visit still.
#[test]
fn a_track_that_comes_anew_does_not_begin_another_visit() {
    let s = with_a_track();
    let file = s.track_file(1).unwrap();
    let mut s = session();
    s.bring_track(&file).unwrap();
    for z in [11, 10, 9] {
        put(&mut s, PERSON, 1, 8, z);
        let file = s.track_file(1).unwrap();
        s.renew_track(1, &file).unwrap();
    }
    assert_eq!(states(&s, 1), [1]);
}

#[test]
fn what_nobody_can_read_yet_is_written_back() {
    let mut s = with_a_track();
    let mut json: Json = serde_json::from_slice(&s.track_file(1).unwrap()).unwrap();
    let time = json!({ "layout": "ab", "kind": "puzzle", "coins": 3 });
    let state = json!({ "when": 5, "laps": 2, "blocks": [["my/own", 1, 2, 3, 0]] });
    json["times"] = json!([time]);
    json["before"] = json!([state]);
    let bytes = serde_json::to_vec(&json).unwrap();
    s.bring_track(&bytes).unwrap();
    let again: Json = serde_json::from_slice(&s.track_to_store(2).unwrap()).unwrap();
    assert_eq!((&again["times"][0], &again["before"][0]), (&time, &state));
    assert_eq!(s.track_of_file(&bytes), Some(1), "both are the same track");
}

/// Nothing is stored that could not be opened again.
#[test]
fn a_file_is_read_before_it_is_stored() {
    let mut s = with_a_track();
    let mut json: Json = serde_json::from_slice(&s.track_file(1).unwrap()).unwrap();
    json["from_later"] = "x".repeat(super::file::BESIDES - 900).into();
    s.bring_track(&serde_json::to_vec(&json).unwrap()).unwrap();
    for z in 0..6 {
        let blocks = json!([block(1, 8, 0, z)]);
        ok(
            &mut s,
            PERSON,
            "build.place",
            json!({ "blocks": blocks, "track": "t2" }),
        );
        s.keep_track_state(2, 86_400 * z as u64);
    }
    // There is room for the track, and for as many states as fit.
    let (bytes, left_out) = s.track_with_left_out(2).unwrap();
    assert!(
        bytes.len() <= super::file::BESIDES,
        "older versions read no more"
    );
    let (track, record) = read(&bytes).unwrap();
    assert_eq!(track.layout.len(), 7);
    assert!(record.before.len() < states(&s, 2).len());
    assert_eq!(left_out.states, states(&s, 2).len() - record.before.len());
    // With more, there is none: nothing is written over the good file.
    let mut all = Vec::new();
    for x in 0..20 {
        all.extend((0..5).map(|z| block(1, x, 0, z)));
    }
    let much = json!({ "blocks": all, "track": "t2", "replace": true });
    ok(&mut s, PERSON, "build.place", much);
    assert_eq!(s.track_to_store(2).unwrap_err().kind, Kind::TooLarge);
}

/// What two windows have made of one track is never turned away, however many there are.
#[test]
fn a_full_project_loses_nothing() {
    let mut s = with_a_track();
    for _ in 1..super::MAX_TRACKS {
        ok(
            &mut s,
            PERSON,
            "build.new",
            json!({ "environment": "stadium" }),
        );
    }
    let e = call(
        &mut s,
        PERSON,
        "build.new",
        json!({ "environment": "stadium" }),
    );
    assert_eq!(e.unwrap_err().kind, Kind::TooLarge);
    assert!(s.split_track(1, "Mine (other window)").is_ok());
    let file = s.track_file(1).unwrap();
    assert!(s.bring_track(&file).is_ok());
}

/// The made-up road, as if it were what the track in the builder looks like.
fn open_the_road(s: &mut Session) -> [u8; 20] {
    let track = s.state().doc.built(1).expect("a track").clone();
    let print = s
        .state()
        .building
        .kit()
        .expect("blocks")
        .fingerprint(&track);
    let source = TrackSource::custom(CustomSource::Layout(print), Environment::Stadium, false);
    let mut race = made_up::race();
    race.source = source;
    s.open_race(Some(race));
    print
}

/// Gets to the wheel and drives to the finish with the gas held. The time.
fn to_the_finish(s: &mut Session, waits: usize) -> u32 {
    if !s.state().drive.is_on() {
        ok(s, PERSON, "drive.start", json!({}));
    }
    let frame = |s: &mut Session| {
        s.advance(1.0 / 60.0, made_up::SEEN);
        s.start_jobs();
    };
    let wheel = |s: &Session| s.state().drive.wheel().map(|w| (w.step_now(), w.status()));
    s.let_go(false);
    while wheel(s).is_none_or(|(step, _)| step < waits as i64) {
        frame(s);
    }
    s.press(crate::Buttons::ACCELERATE);
    for _ in 0..20_000 {
        if wheel(s).is_some_and(|w| w.1 == crate::Status::Over) {
            let w = s.state().drive.wheel().expect("at the wheel");
            return w.finish_raw().expect("a time").unsigned_abs();
        }
        frame(s);
    }
    panic!("never over");
}

/// The same where finished drives are stored by themselves: these are none.
#[test]
fn of_test_drives_only_the_best_time_stays() {
    for stores in [false, true] {
        only_the_best_time_stays(stores);
    }
}

fn only_the_best_time_stays(stores: bool) {
    let mut s = with_a_track();
    s.store_finished(stores);
    put(&mut s, PERSON, 7, 8, 5);
    let steps = s.history().len();
    let print = open_the_road(&mut s);
    let best = |s: &Session| {
        let r = s.state().building.record(1).expect("a track");
        r.best(print).cloned()
    };
    let is_nowhere = |s: &mut Session| {
        // As when the window goes.
        s.hand_over();
        assert!(s.take_finished().is_empty() && s.finished_not_written().next().is_none());
        assert!(s.state().at_finish().is_none() && s.state().handed_last().is_none());
        assert_eq!(s.state().held(), (None, None));
        assert!(!s.has_unsaved(), "{:?}", s.unsaved());
        assert_eq!(s.state().doc.own_ghosts().count(), 0);
        assert_eq!(s.history().len(), steps, "nothing to undo");
    };
    // Late off the start, then better, then worse again: at the finish the time is there, and nobody is asked about anything.
    let slow = to_the_finish(&mut s, 60);
    assert!(s.state().drive.wheel().is_some_and(crate::Wheel::is_test));
    assert_eq!(best(&s).map(|b| b.time_raw), Some(slow));
    is_nowhere(&mut s);
    ok(&mut s, PERSON, "drive.restart", json!({}));
    ok(&mut s, PERSON, "drive.resume", json!({}));
    let fast = to_the_finish(&mut s, 0);
    assert!(fast < slow, "{fast} {slow}");
    assert_eq!(best(&s).map(|b| b.time_raw), Some(fast));
    // Somebody goes back, and does better from there: that is no better time than one in one go.
    ok(&mut s, PERSON, "drive.back", json!({ "steps": 200 }));
    is_nowhere(&mut s);
    to_the_finish(&mut s, 0);
    assert_eq!(
        best(&s).map(|b| (b.time_raw, b.is_one_go())),
        Some((fast, true))
    );
    ok(&mut s, PERSON, "drive.restart", json!({}));
    ok(&mut s, PERSON, "drive.resume", json!({}));
    to_the_finish(&mut s, 90);
    assert_eq!(best(&s).map(|b| b.time_raw), Some(fast));
    ok(&mut s, PERSON, "drive.stop", json!({}));
    is_nowhere(&mut s);
    s.open_race(None);
    is_nowhere(&mut s);

    // Its buttons give the same drive again, also out of the file.
    let file = s.track_file(1).expect("a file");
    let (_, record) = read(&file).expect("ours");
    assert_eq!(record.times.len(), 1);
    let drive = record.times[0].drive().expect("its buttons");
    let mut again = drive.again(made_up::ground()).expect("fits");
    again.advance(usize::MAX);
    assert_eq!(again.finish_time().map(i32::unsigned_abs), Some(fast));
    println!("{} bytes", drive.json().to_string().len());

    // It belongs to this layout, and is there again with it.
    put(&mut s, PERSON, 1, 2, 2);
    let now = |s: &mut Session| ok(s, PERSON, "build.get", json!({}))["best_s"].clone();
    assert_eq!(now(&mut s), Json::Null);
    undo(&mut s, PERSON).unwrap();
    assert_eq!(now(&mut s), json!(f64::from(fast) / 4096.0));
}

/// A program that drives there, and a drive on any other track, are drives like all.
#[test]
fn only_the_person_tests_the_track_in_the_builder() {
    let mut s = with_a_track();
    open_the_road(&mut s);
    // Not under the person's hands, unless they have let it into this track.
    let e = call(&mut s, PROGRAM, "drive.start", json!({})).unwrap_err();
    assert_eq!((e.kind, e.why()), (Kind::Busy, Some("building")));
    s.let_into_track(1, PROGRAM);
    ok(&mut s, PROGRAM, "drive.start", json!({}));
    crate::made_up::finish_jobs(&mut s);
    assert!(!s.state().drive.wheel().expect("at the wheel").is_test());
    ok(&mut s, PROGRAM, "drive.stop", json!({}));
    // Another layout than the one in the builder by now.
    put(&mut s, PERSON, 7, 8, 5);
    to_the_finish(&mut s, 0);
    assert!(!s.state().drive.wheel().expect("at the wheel").is_test());
    ok(&mut s, PERSON, "drive.stop", json!({}));
    assert!(s.state().held().0.is_some(), "it is held as always");
    // Where they are stored by themselves, it is stored, with the track that it is on.
    s.store_finished(true);
    to_the_finish(&mut s, 0);
    s.hand_over();
    let on = s.state().race.as_ref().map(|r| r.source);
    let stored = s.take_finished();
    assert_eq!(
        stored.iter().map(|d| Some(d.track)).collect::<Vec<_>>(),
        [on]
    );
    assert!(on.is_some_and(|t| t.layout.is_some()));
    ok(&mut s, PERSON, "drive.stop", json!({}));
    assert!(
        s.state()
            .building
            .record(1)
            .expect("a track")
            .times
            .is_empty()
    );
}

/// A track that would be too large keeps its times and its earlier states, and gives up how the times were driven.
#[test]
fn drives_go_before_earlier_states() {
    let s = with_a_track();
    let track = s.state().doc.built(1).expect("a track").clone();
    let mut record = Record::default();
    record.keep_state(&track, 5, &no_drives());
    let nervous: Vec<Buttons> = (0..9000).map(|i| Buttons(1 + i % 2)).collect();
    let drive = super::TestDrive {
        sim: 1,
        skin: 0,
        balloon: 0,
        start: Default::default(),
        buttons: nervous,
    };
    for i in 0..8 {
        assert!(record.add_time([i; 20], &finished(1000, 0, Some(&drive)), &[]));
    }
    assert!(write(&track, &record).len() > super::file::BESIDES);
    let stored = super::write_to_store(&track, &record, &[]);
    let (file, left_out) = stored.expect("without some");
    let (_, less) = read(&file).expect("ours");
    assert_eq!((less.times.len(), less.before.len()), (8, 1));
    let has: Vec<bool> = less.times.iter().map(|t| t.drive().is_some()).collect();
    assert!(!has[0] && has[7], "the oldest went first: {has:?}");
    let gone = has.iter().filter(|h| !**h).count();
    assert_eq!(
        (left_out.drives, left_out.times, left_out.states),
        (gone, 0, 0)
    );
    // What nobody can read is no drive, and stays in the file as it was.
    let mut odd: Json = serde_json::from_slice(&file).unwrap();
    for bad in [
        json!(7),
        json!({ "buttons": [[48, 5]], "sim": 1, "skin": 0, "balloon": 0, "before": 0, "ahead": 255 }),
        json!({ "buttons": [[1, 4_000_000_000_u32]], "sim": 1, "skin": 0, "balloon": 0, "before": 0, "ahead": 255 }),
    ] {
        odd["times"][7]["drive"] = bad.clone();
        let (track, record) = read(&serde_json::to_vec(&odd).unwrap()).expect("ours");
        assert_eq!(record.times[7].drive(), None, "{bad}");
        let again: Json = serde_json::from_slice(&write(&track, &record)).unwrap();
        assert_eq!(again["times"][7]["drive"], bad);
    }
}

/// Nobody has driven anywhere.
fn no_drives() -> super::DrivenOn<'static> {
    static NONE: std::collections::BTreeSet<[u8; 20]> = std::collections::BTreeSet::new();
    super::DrivenOn::new(None, &NONE, std::iter::empty())
}

fn finished(
    time_raw: u32,
    not_in_one_go: u32,
    drive: Option<&super::TestDrive>,
) -> super::Finished<'_> {
    super::Finished {
        time_raw,
        retries: 0,
        not_in_one_go,
        drive,
    }
}

/// Without a time in one go one with going back is shown, and says so, also out of the file. The first one in one go takes its place, however slow.
#[test]
fn a_time_in_one_go_comes_first() {
    let mut s = with_a_track();
    put(&mut s, PERSON, 7, 8, 5);
    let print = open_the_road(&mut s);
    let get = |s: &mut Session| {
        let is = ok(s, PERSON, "build.get", json!({ "track": "t1" }));
        (
            is["best_s"].as_f64().map(|t| t > 0.0),
            is["best_in_one_go"].clone(),
        )
    };
    assert_eq!(get(&mut s), (None, Json::Null));
    to_the_finish(&mut s, 0);
    let first = s
        .state()
        .building
        .record(1)
        .expect("a track")
        .best(print)
        .expect("a time")
        .time_raw;
    // As if that had been the first one.
    s.state_mut()
        .building
        .records
        .get_mut(&1)
        .expect("a track")
        .times
        .clear();
    ok(&mut s, PERSON, "drive.back", json!({ "steps": 200 }));
    to_the_finish(&mut s, 0);
    assert_eq!(get(&mut s), (Some(true), json!(false)));
    let file = s.track_file(1).expect("a file");
    let (_, record) = read(&file).expect("ours");
    assert!(!record.times[0].is_one_go());
    // Back into the countdown is another beginning.
    ok(&mut s, PERSON, "drive.back", json!({ "steps": 100_000 }));
    to_the_finish(&mut s, 80);
    assert_eq!(get(&mut s), (Some(true), json!(true)));
    let now = s
        .state()
        .building
        .record(1)
        .expect("a track")
        .best(print)
        .expect("a time")
        .time_raw;
    assert!(now > first, "{now} {first}");
    // A bit that nobody knows here is not in one go, nor is anything that is no number.
    for (how, is_one_go) in [
        (json!(0), true),
        (json!(8), true),
        (json!(9), false),
        (json!(64), false),
        (json!("no"), false),
    ] {
        let mut odd: Json = serde_json::from_slice(&file).unwrap();
        odd["times"][0]["not_in_one_go"] = how.clone();
        let (_, record) = read(&serde_json::to_vec(&odd).unwrap()).unwrap();
        assert_eq!(record.times[0].is_one_go(), is_one_go, "{how}");
    }
}

/// The physics have changed since: the old time stays only if its buttons still give it.
#[test]
fn a_time_of_other_physics_has_to_be_driven_again() {
    for still in [true, false] {
        let mut s = with_a_track();
        put(&mut s, PERSON, 7, 8, 5);
        let print = open_the_road(&mut s);
        let fast = to_the_finish(&mut s, 0);
        ok(&mut s, PERSON, "drive.stop", json!({}));
        {
            let r = s.state_mut().building.records.get_mut(&1).expect("a track");
            let t = &mut r.times[0];
            t.more["drive"]["sim"] = 0.into();
            if !still {
                // Then one was as fast as nobody is now.
                t.time_raw -= 4096;
            }
        }
        let slow = to_the_finish(&mut s, 60);
        let now = s
            .state()
            .building
            .record(1)
            .expect("a track")
            .best(print)
            .expect("a time")
            .time_raw;
        assert_eq!(now, if still { fast } else { slow });
    }
}

/// Of many layouts the oldest times go, but never that of the present one, nor of a state to which somebody can go back.
#[test]
fn the_times_of_good_states_stay() {
    let mut s = with_a_track();
    put(&mut s, PERSON, 7, 8, 5);
    assert!(s.add_track_time(1, 4096 * 40, 0));
    s.keep_track_state(1, 100_000);
    let good = s
        .state()
        .building
        .kit()
        .expect("blocks")
        .fingerprint(s.state().doc.built(1).expect("a track"));
    for i in 0..MAX_TIMES as i32 + 10 {
        ok(
            &mut s,
            PERSON,
            "build.place",
            json!({ "blocks": [block(1, i % 7, 0, i / 7)], "track": "t1" }),
        );
        assert!(s.add_track_time(1, 4096 * 50, 0));
    }
    let record = s.state().building.record(1).expect("a track");
    assert!(record.before.iter().any(|b| b.layout.len() == 2));
    assert_eq!(record.times.len(), MAX_TIMES);
    assert!(record.best(good).is_some(), "the good state has its time");
}

/// From the middle of the track somebody drives at once, and nothing of it counts or stays, also if they drive through the finish: whoever asks for a time, a
/// ghost or what is not stored gets nothing.
#[test]
fn from_here_nothing_counts() {
    let get_there = |s: &mut Session| {
        for _ in 0..20 {
            s.advance(1.0 / 60.0, made_up::SEEN);
            s.start_jobs();
        }
    };
    for (who, in_the_builder) in [(PERSON, true), (PERSON, false), (PROGRAM, false)] {
        let mut s = with_a_track();
        s.store_finished(true);
        if in_the_builder {
            open_the_road(&mut s);
        } else {
            s.open_race(Some(made_up::race()));
            // Nobody else drives while the person is building.
            ok(&mut s, PERSON, "build.close", json!({}));
        }
        let steps = s.history().len();
        let from = json!({ "cell": [8, 0, 5], "rotation": 0 });
        ok(&mut s, who, "drive.start", json!({ "place": from }));
        get_there(&mut s);
        let at_first = {
            let w = s.state().drive.wheel().expect("at the wheel");
            assert!(w.is_from_here() && w.is_test());
            assert_eq!((w.countdown(), w.lead()), (None, 0));
            assert!(w.step_now() >= 0);
            w.position()
        };
        assert_eq!(s.state().start_sign(), None, "nobody counts down");
        ok(&mut s, who, "drive.hold", json!({ "accelerate": true }));
        let driven = ok(&mut s, who, "drive.step", json!({ "steps": 400 }));
        assert_eq!(driven["driven"], 400, "no finish ends it");
        let is = ok(&mut s, who, "drive.get", json!({}));
        assert_eq!(is["step"], driven["step"]);
        {
            let w = s.state().drive.wheel().expect("at the wheel");
            let [x, _, z] = w.position();
            assert!((x - at_first[0]).hypot(z - at_first[2]) > 20.0, "it drives");
            assert_eq!((w.finish_raw(), w.score(), w.retries()), (None, None, None));
            assert_eq!(w.last_split(), None);
        }
        // Back, and once more from the same place.
        ok(&mut s, who, "drive.back", json!({ "steps": 100_000 }));
        assert_eq!(s.state().drive.wheel().expect("there").step_now(), 0);
        ok(&mut s, who, "drive.step", json!({ "steps": 30 }));
        ok(&mut s, who, "drive.restart", json!({}));
        assert!(s.state().drive.wheel().expect("there").is_from_here());
        ok(&mut s, who, "drive.step", json!({ "steps": 200 }));
        let e = call(&mut s, who, "drive.stop", json!({ "keep": true })).unwrap_err();
        assert_eq!(e.kind, Kind::NotNow, "{e}");
        s.hand_over();
        ok(&mut s, who, "drive.stop", json!({}));
        assert!(s.take_finished().is_empty(), "nor is it stored by itself");
        assert_eq!(s.state().held(), (None, None));
        assert!(!s.has_unsaved());
        assert_eq!(s.history().len(), steps);
        let times = &s.state().building.record(1).expect("a track").times;
        assert!(times.is_empty(), "never a best time");
        // The next one from the start is one like always.
        ok(&mut s, who, "drive.start", json!({}));
        get_there(&mut s);
        let w = s.state().drive.wheel().expect("at the wheel");
        assert_eq!((w.is_from_here(), w.lead()), (false, crate::COUNTDOWN));
    }
    let mut s = with_a_track();
    s.open_race(Some(made_up::race()));
    for bad in [
        json!({ "cell": [20, 0, 0] }),
        json!({ "cell": [1, 0, 0], "rotation": 4 }),
        json!({ "rotation": 1 }),
    ] {
        assert!(call(&mut s, PERSON, "drive.start", json!({ "place": bad })).is_err());
        assert!(!s.state().drive.is_on());
    }
}

/// A state that a drive was made on is kept when the track changes, wherever that drive is, and goes last. Blocks that were only moved are worth it as well.
#[test]
fn a_state_with_a_drive_stays() {
    const DAY: u64 = 86_400;
    let mut s = with_a_track();
    let print = |s: &Session| {
        let kit = s.state().building.kit().expect("blocks");
        kit.fingerprint(s.state().doc.built(1).expect("a track"))
    };
    put(&mut s, PERSON, 1, 8, 16);
    assert_eq!(states(&s, 1), [0; 0], "nobody has driven there");
    let driven = print(&s);
    s.set_driven([driven].into());
    let there = json!({ "block": block(1, 8, 0, 16), "cell": [3, 0, 3] });
    ok(&mut s, PERSON, "build.move", there);
    assert_eq!(states(&s, 1), [2]);
    let is_there = |s: &Session| {
        let state = s.state();
        let kit = state.building.kit().expect("blocks");
        let record = state.building.record(1).expect("its record");
        kit.at_hand(state.doc.built(1).expect("a track"), record)
            .contains(&driven)
    };
    // Back, and away again: it is there once.
    undo(&mut s, PERSON).unwrap();
    ok(&mut s, PERSON, "edit.redo", Json::Null);
    assert_eq!(states(&s, 1), [2]);
    // Ten more visits, each on a day of its own. All others go before it.
    for z in 0..10 {
        put(&mut s, PERSON, 1, 5, z);
        s.keep_track_state(1, DAY * (1 + z as u64));
    }
    assert_eq!(states(&s, 1), [2, 9, 10, 11, 12]);
    assert!(is_there(&s));
    let file = s.track_file(1).unwrap();
    let mut other = session();
    other.bring_track(&file).unwrap();
    assert!(is_there(&other));
    // If all have a drive, the oldest goes; and the newest never, also if it has none.
    let mut all = std::collections::BTreeSet::from([driven]);
    for z in 10..15 {
        all.insert(print(&s));
        s.set_driven(all.clone());
        s.set_now(DAY * (20 + z as u64));
        put(&mut s, PERSON, 1, 5, z);
    }
    assert_eq!(states(&s, 1), [12, 13, 14, 15, 16]);
    put(&mut s, PERSON, 1, 6, 1);
    s.keep_track_state(1, DAY * 40);
    assert_eq!(states(&s, 1), [13, 14, 15, 16, 18]);
}

/// **To the byte:** these two files were written by the version before there were blocks of one's own in tracks (1225c28), out of made-up blocks. This one reads them, writes the same,
/// and builds the same again.
#[test]
fn files_from_before_are_written_the_same() {
    let race = include_bytes!("../../tests/data/before-own-blocks-race.tmdstrack");
    let solution = include_bytes!("../../tests/data/before-own-blocks-solution.tmdstrack");
    for old in [&race[..], &solution[..]] {
        let (track, record) = read(old).expect("ours");
        assert_eq!(write(&track, &record), old);
        let mut s = session();
        s.bring_track(old).unwrap();
        assert_eq!(
            s.track_with_left_out(1).unwrap(),
            (old.to_vec(), Default::default())
        );
    }
    // The same steps as there.
    let mut s = with_a_track();
    let blocks = [
        block(1, 8, 0, 16),
        block(2, 8, 1, 15),
        block(0x18, 8, 0, 14),
        block(7, 8, 0, 13),
    ];
    ok(&mut s, PERSON, "build.place", json!({ "blocks": blocks }));
    ok(
        &mut s,
        PERSON,
        "build.set",
        json!({ "name": "Night ride", "laps": 5 }),
    );
    s.keep_track_state(1, 86_400);
    let turn = json!({ "block": block(1, 8, 0, 16), "rotation": 2 });
    ok(&mut s, PERSON, "build.move", turn);
    s.keep_track_state(1, 172_800);
    ok(
        &mut s,
        PERSON,
        "build.remove",
        json!({ "blocks": [block(2, 8, 1, 15)] }),
    );
    let held = [(0, 170), (1, 900), (5, 40)];
    let held = held.into_iter().flat_map(|(b, n)| vec![Buttons(b); n]);
    let drive = super::TestDrive {
        sim: 1,
        skin: 3,
        balloon: 1,
        start: Default::default(),
        buttons: held.collect(),
    };
    let kit = Arc::clone(s.state().building.kit().expect("blocks"));
    let print = kit.fingerprint(s.state().doc.built(1).expect("a track"));
    let record = s
        .state_mut()
        .building
        .records
        .get_mut(&1)
        .expect("its record");
    record.add_time(print, &finished(171_622, 0, Some(&drive)), &[]);
    record.add_time([7; 20], &finished(5000, 1, None), &[]);
    assert_eq!(s.track_to_store(1).unwrap(), race);
    let solve = json!({ "puzzle": "puz/easy/0", "open": true });
    ok(&mut s, PERSON, "build.solve", solve);
    ok(
        &mut s,
        PERSON,
        "build.place",
        json!({ "blocks": [block(1, 8, 0, 16)] }),
    );
    assert_eq!(s.track_to_store(2).unwrap(), solution);
}
