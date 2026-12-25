//! Blocks of one's own on a track that is built here, with made-up blocks. With the game's own: `tests/build_with_the_game.rs`.

use std::sync::Arc;

use serde_json::{Value as Json, json};
use tmds_core::build::Carried;
use tmds_core::ghosts::TrackLayout;
use tmds_core::pieces::Environment;
use tmds_core::tracks::{CustomSource, KindSums};

use super::made_up::hill;
use super::{GoesAlong, MAX_BEFORE, is_ours, name_of, read, write};
use crate::error::{Error, Kind};
use crate::history::Caller;
use crate::own::to_base64;
use crate::session::Session;

const PERSON: Caller = Caller::Person;
const STA: Environment = Environment::Stadium;

fn session() -> Session {
    let mut s = Session::default();
    s.set_blocks(Some(Arc::new(super::made_up::kit())));
    s.set_now(1000);
    s.set_chance(7);
    s
}

fn call(s: &mut Session, name: &str, params: Json) -> Result<Json, Error> {
    s.call(PERSON, name, params)
}

fn ok(s: &mut Session, name: &str, params: Json) -> Json {
    call(s, name, params).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn why(e: &Error) -> &str {
    e.why().unwrap_or_default()
}

fn at(id: u8, z: i32) -> Json {
    json!({ "block": format!("sta/0x{id:02x}"), "cell": [8, 0, z] })
}

/// A start, five roads (block 1) from z 16 on, a finish. In the builder.
fn with_a_road() -> Session {
    let mut s = session();
    let new = json!({ "environment": "stadium", "open": true });
    assert_eq!(ok(&mut s, "build.new", new)["track"], "t1");
    let mut all: Vec<Json> = (12..=16).rev().map(|z| at(1, z)).collect();
    all.push(at(7, 11));
    ok(&mut s, "build.place", json!({ "blocks": all }));
    s
}

fn wear(s: &mut Session, all: &[i32], own: &Arc<Carried>) {
    let blocks: Vec<Json> = all.iter().map(|z| at(1, *z)).collect();
    let params = json!({ "blocks": blocks, "own": own.json() });
    ok(s, "build.wear", params);
}

/// What stands along the road: the height of each hill, 0 for the game's block.
fn heights(layout: &tmds_core::build::Layout) -> Vec<i16> {
    let high = |own: &Arc<Carried>| own.recipe().heights[40];
    let of = |b: tmds_core::build::Block| layout.carried(b.own?).map(high);
    layout.blocks().map(|(_, b)| of(b).unwrap_or(0)).collect()
}

fn now(s: &Session) -> Vec<i16> {
    heights(&s.state().doc.built(1).expect("a track").layout)
}

fn json_of(bytes: &[u8]) -> Json {
    serde_json::from_slice(bytes).expect("JSON")
}

fn print(s: &Session, n: u32) -> [u8; 20] {
    let kit = s.state().building.kit().expect("blocks");
    kit.fingerprint(s.state().doc.built(n).expect("a track"))
}

#[test]
fn a_hill_stands_beside_the_games_block() {
    let mut s = with_a_road();
    let plain = print(&s, 1);
    let (low, high) = (hill("Low", STA, 1, 100), hill("High", STA, 1, 300));
    let mut states = vec![s.state().doc.clone()];
    wear(&mut s, &[15], &low);
    assert_eq!(now(&s), [0, 0, 100, 0, 0, 0, 0]);
    assert_ne!(print(&s, 1), plain);
    states.push(s.state().doc.clone());
    // One that is there already goes by its name.
    let got = ok(&mut s, "build.get", json!({ "names": true }));
    let own = got["own"][0]["own"].clone();
    assert_eq!(own, low.key().to_string());
    assert_eq!(
        got["own"][0],
        json!({ "own": own, "block": "sta/0x01", "count": 1, "name": "Low" })
    );
    assert_eq!(
        (&got["list"][2]["own"], got["list"][1].get("own")),
        (&own, None)
    );
    let mut more = at(1, 10);
    more["own"] = own;
    ok(&mut s, "build.place", json!({ "blocks": [more] }));
    states.push(s.state().doc.clone());
    wear(&mut s, &[12, 13], &high);
    assert_eq!(now(&s), [0, 0, 100, 0, 300, 300, 0, 100]);
    states.push(s.state().doc.clone());
    // Moved or turned it stays what it is.
    ok(
        &mut s,
        "build.move",
        json!({ "block": at(1, 15), "cell": [3, 0, 3], "rotation": 1 }),
    );
    assert_eq!(now(&s).iter().filter(|h| **h == 100).count(), 2);
    states.push(s.state().doc.clone());
    // The game's block again. The track lets go of what stands nowhere.
    let back = json!({ "blocks": [at(1, 12), at(1, 13)] });
    ok(&mut s, "build.wear", back);
    let track = s.state().doc.built(1).expect("a track");
    assert!(track.layout.carried(high.key()).is_none() && track.layout.own().len() == 1);
    for was in states.iter().rev() {
        ok(&mut s, "edit.undo", Json::Null);
        assert!(s.state().doc == *was);
    }
    assert_eq!(print(&s, 1), plain);
    let got = ok(&mut s, "build.get", json!({}));
    assert_eq!(got.get("own"), None);
}

#[test]
fn what_cannot_stand_there_is_refused() {
    let mut s = with_a_road();
    let was = s.state().doc.clone();
    let low = hill("Low", STA, 1, 100);
    let try_it = |s: &mut Session, name: &str, params: Json| {
        let e = call(s, name, params).expect_err("refused");
        assert!(s.state().doc == was, "{e}");
        (e.kind, why(&e).to_owned())
    };
    let own = low.json();
    let on_finish = json!({ "blocks": [at(1, 16), at(7, 11)], "own": own });
    let (_, w) = try_it(&mut s, "build.wear", on_finish);
    assert_eq!(w, "stands_for_another");
    let mut start = at(4, 5);
    start["own"] = own.clone();
    let (_, w) = try_it(&mut s, "build.place", json!({ "blocks": [start] }));
    assert_eq!(w, "stands_for_another");
    let unknown = json!({ "blocks": [at(1, 16)], "own": low.key().to_string() });
    assert_eq!(try_it(&mut s, "build.wear", unknown).0, Kind::NotFound);
    assert_eq!(
        try_it(&mut s, "build.wear", json!({ "blocks": [] })).0,
        Kind::Invalid
    );
    // The checksum says another shape than this game makes of it.
    let mut other = own.clone();
    other["ground"] = "12".repeat(20).into();
    let (_, w) = try_it(
        &mut s,
        "build.wear",
        json!({ "blocks": [at(1, 16)], "own": other }),
    );
    assert_eq!(w, "own_block");
    for bad in [
        json!(5),
        json!({}),
        json!("hill"),
        json!({ "stands_for": "sta/0x01" }),
    ] {
        let (kind, _) = try_it(
            &mut s,
            "build.wear",
            json!({ "blocks": [at(1, 16)], "own": bad }),
        );
        assert_eq!(kind, Kind::Invalid);
    }
    // 32 different ones, and no more.
    let mut s = session();
    ok(
        &mut s,
        "build.new",
        json!({ "environment": "stadium", "open": true }),
    );
    let block = |n: usize| {
        let own = hill("Hill", STA, 1, 100 + n as i16);
        json!({ "block": "sta/0x01", "cell": [n % 20, 0, n / 20], "own": own.json() })
    };
    let all: Vec<Json> = (0..32).map(block).collect();
    ok(&mut s, "build.place", json!({ "blocks": all }));
    let e = call(&mut s, "build.place", json!({ "blocks": [block(32)] })).expect_err("too many");
    assert_eq!((e.kind, why(&e)), (Kind::TooLarge, "own_blocks_full"));
    let instead = json!({ "blocks": [block(0)], "replace": true });
    ok(&mut s, "build.place", instead);
}

#[test]
fn a_puzzle_is_solved_with_the_games_blocks() {
    let mut s = session();
    ok(
        &mut s,
        "build.solve",
        json!({ "puzzle": "puz/easy/0", "open": true }),
    );
    let own = hill("Low", STA, 1, 100);
    let mut mine = json!({ "block": "sta/0x01", "cell": [8, 0, 16] });
    ok(&mut s, "build.place", json!({ "blocks": [mine] }));
    let e = call(
        &mut s,
        "build.wear",
        json!({ "blocks": [mine], "own": own.json() }),
    );
    assert_eq!(why(&e.expect_err("refused")), "own_blocks");
    mine["cell"] = json!([8, 0, 15]);
    mine["own"] = own.json().clone();
    let e = call(&mut s, "build.place", json!({ "blocks": [mine] }));
    assert_eq!(why(&e.expect_err("refused")), "own_blocks");
    // One that a file calls a solution is a track of one's own, with its hill.
    let mut file = json_of(&s.track_file(1).expect("a file"));
    file["needs"] = json!(4);
    file["own"] = json!([own.json()]);
    file["wears"] = json!([[3, 1, 0]]);
    let n = s.bring_track(file.to_string().as_bytes()).expect("a track");
    assert!(s.state().doc.built(n).is_some_and(|t| t.layout.has_own()));
    let record = s.state().building.record(n).expect("its record");
    assert!(record.solves().is_none() && record.no_solution().is_some());
}

/// **Without a block of one's own no file is written differently than before there were any.**
#[test]
fn a_track_of_the_games_blocks_is_written_as_ever() {
    let mut s = with_a_road();
    let before = s.track_file(1).expect("a file");
    let j = json_of(&before);
    assert_eq!((&j["version"], &j["needs"]), (&json!(1), &json!(1)));
    assert_eq!((j.get("own"), j.get("wears")), (None, None));
    wear(&mut s, &[14], &hill("Low", STA, 1, 100));
    assert_eq!(json_of(&s.track_file(1).expect("a file"))["needs"], 4);
    ok(&mut s, "edit.undo", Json::Null);
    let mut after = json_of(&s.track_file(1).expect("a file"));
    after["changed"] = j["changed"].clone();
    assert_eq!(after, j);
    // What somebody else has put there under these names is none of ours, and stays.
    let mut odd = j.clone();
    odd["own"] = json!("a word");
    odd["wears"] = json!([[0, 1, 0]]);
    odd["before"] =
        json!([{ "when": 5, "laps": 3, "blocks": [["sta/0x04", 8, 0, 17, 0]], "wears": 7 }]);
    let (track, record) = read(odd.to_string().as_bytes()).expect("ours");
    assert!(!track.layout.has_own());
    assert_eq!(json_of(&write(&track, &record)), odd);
}

/// The present state, two from before with others, and a time, in another window and after another version has looked at it.
#[test]
fn everything_comes_back_out_of_the_file() {
    let mut s = with_a_road();
    let (low, high) = (hill("Low", STA, 1, 100), hill("High", STA, 1, 300));
    wear(&mut s, &[16, 15, 13], &low);
    s.keep_track_state(1, 10);
    wear(&mut s, &[15], &high);
    s.keep_track_state(1, 20);
    s.add_track_time(1, 1234, 0);
    ok(
        &mut s,
        "build.wear",
        json!({ "blocks": [at(1, 16), at(1, 15), at(1, 13)] }),
    );
    let file = s.track_to_store(1).expect("a file");
    let j = json_of(&file);
    // Nothing of it is in the track any more, and still no older version may write over it.
    assert_eq!((&j["needs"], j.get("wears")), (&json!(4), None));
    assert_eq!(j["own"].as_array().map(Vec::len), Some(2));
    let states: Vec<&Json> = j["before"].as_array().expect("a list").iter().collect();
    let wears = |when: u64| {
        let mut all = states.iter().filter(|b| b["when"] == when);
        all.next().expect("a state")["wears"].clone()
    };
    assert_eq!(wears(10), json!([[1, 2, 0], [4, 1, 0]]));
    assert_eq!(wears(20), json!([[1, 1, 0], [2, 1, 1], [4, 1, 0]]));
    assert_eq!(
        j["blocks"][2],
        json!(["sta/0x01", 8, 0, 15, 0]),
        "the game's block"
    );
    assert!(is_ours(&file) && name_of(&file).as_deref() == Some("My track"));

    let mut other = session();
    other.bring_track(&file).expect("ours");
    assert!(other.is_as_in(1, &file));
    ok(
        &mut other,
        "build.go_back",
        json!({ "when": 20, "track": "t1" }),
    );
    assert_eq!(now(&other), [0, 100, 300, 0, 100, 0, 0]);
    let record = other.state().building.record(1).expect("its record");
    assert!(
        record.best(print(&other, 1)).is_some(),
        "the time was driven there"
    );
    let had = other.layouts_in(&file).expect("a track");
    assert!(had.contains(&print(&other, 1)));
    ok(
        &mut other,
        "build.go_back",
        json!({ "when": 10, "track": "t1" }),
    );
    assert_eq!(now(&other), [0, 100, 100, 0, 100, 0, 0]);
    let file = other.track_to_store(1).expect("a file");
    assert_eq!(json_of(&file)["wears"], json!([[1, 2, 0], [4, 1, 0]]));
}

/// A state that only a newer version can read names its blocks by their places in the list. They stay where they are.
#[test]
fn what_nobody_can_read_yet_keeps_its_blocks() {
    let mut s = with_a_road();
    let (low, high) = (hill("Low", STA, 1, 100), hill("High", STA, 1, 300));
    wear(&mut s, &[14], &high);
    let mut j = json_of(&s.track_file(1).expect("a file"));
    let newer = json!({ "stands_for": "sta/0x01", "of": "clay" });
    j["own"] = json!([low.json(), newer, high.json()]);
    j["wears"] = json!([[3, 1, 2]]);
    let state = |when: u64, wears: Json| json!({ "when": when, "laps": 2, "blocks": [["sta/0x01", 1, 0, 1, 0]], "wears": wears });
    j["before"] = json!([state(5, json!([[0, 1, 1]])), state(6, json!([[0, 1, 0]]))]);
    let mut s = session();
    s.bring_track(j.to_string().as_bytes()).expect("ours");
    assert_eq!(
        s.state().building.record(1).map(|r| r.before.len()),
        Some(1)
    );
    ok(
        &mut s,
        "build.wear",
        json!({ "blocks": [at(1, 16)], "own": hill("New", STA, 1, 200).json(), "track": "t1" }),
    );
    let again = json_of(&s.track_to_store(1).expect("a file"));
    assert_eq!(again["own"][1], newer);
    assert_eq!(
        (&again["own"][0], &again["own"][2]),
        (low.json(), high.json())
    );
    assert_eq!(again["wears"], json!([[1, 1, 3], [3, 1, 2]]));
    let states = again["before"].as_array().expect("a list");
    assert!(states.contains(&state(5, json!([[0, 1, 1]]))));
    // The track itself has it: that one is for a newer version.
    j["wears"] = json!([[3, 1, 1]]);
    let e = session()
        .bring_track(j.to_string().as_bytes())
        .expect_err("refused");
    assert_eq!((e.kind, why(&e)), (Kind::RefusedFile, "own_block"));
    j["own"][1] = low.json().clone();
    j["own"][1]["recipe"]["version"] = json!(2);
    let e = session()
        .bring_track(j.to_string().as_bytes())
        .expect_err("refused");
    assert_eq!(why(&e), "newer");
    // Rules that come later, and a base that is no block of the game.
    let fields = |rule: u32, one: Json| {
        let row = vec![one; 8];
        json!({ "rule": rule, "fields": vec![row; 8] })
    };
    for (field, v) in [
        ("rule", json!(2)),
        ("ground", fields(2, Json::Null)),
        ("holes", fields(2, json!(0))),
        ("base", json!("file")),
        ("bumps", json!([1])),
    ] {
        j["own"][1] = low.json().clone();
        j["own"][1]["recipe"][field] = v;
        let e = session().bring_track(j.to_string().as_bytes());
        assert_eq!(why(&e.expect_err("refused")), "newer", "{field}");
    }
}

#[test]
fn a_strange_list_is_refused() {
    let mut s = with_a_road();
    wear(&mut s, &[14, 13], &hill("Low", STA, 1, 100));
    let good = json_of(&s.track_file(1).expect("a file"));
    assert_eq!(good["wears"], json!([[3, 2, 0]]));
    let refused = |field: &str, v: Json| {
        let mut j = good.clone();
        j[field] = v;
        let e = session()
            .bring_track(j.to_string().as_bytes())
            .expect_err("refused");
        why(&e).to_owned()
    };
    for bad in [
        json!([[3, 2, 1]]),
        json!([[3, 0, 0]]),
        json!([[6, 2, 0]]),
        json!([[u64::MAX, 2, 0]]),
        json!([[3, 2, 0], [4, 1, 0]]),
        json!([[-1, 2, 0]]),
        json!([[3, 2]]),
        json!({}),
        // The start is no such road.
        json!([[0, 1, 0]]),
    ] {
        assert_eq!(refused("wears", bad.clone()), "damaged", "{bad}");
    }
    assert_eq!(refused("own", json!({})), "damaged");
    assert_eq!(refused("own", json!([])), "damaged");
    assert_eq!(refused("needs", json!(5)), "newer");
    let mut other = good["own"].clone();
    other[0]["ground"] = "12".repeat(20).into();
    assert_eq!(refused("own", other), "own_block");
    let mut other = good["own"].clone();
    other[0]["name"] = "two\nlines".into();
    assert_eq!(refused("own", other), "own_block");

    // Any byte of it can be wrong.
    let file = good.to_string().into_bytes();
    for at in 0..file.len() {
        for flip in [1, 4, 32, 128] {
            let mut bad = file.clone();
            bad[at] ^= flip;
            if let Ok((t, r)) = read(&bad) {
                let written = write(&t, &r);
                let (track, record) = read(&written).expect("what was read can be written");
                assert_eq!((&track, write(&track, &record)), (&t, written));
            }
        }
    }
}

#[test]
fn it_is_not_shared_yet() {
    let mut s = with_a_road();
    wear(&mut s, &[14], &hill("Low", STA, 1, 100));
    let e = s
        .share_track(1, &GoesAlong::default())
        .err()
        .expect("refused");
    assert_eq!(why(&e), "own_blocks");
    let e = call(&mut s, "build.export", json!({ "to": "return" })).expect_err("refused");
    assert_eq!(why(&e), "own_blocks");
    let state = s.state();
    let (kit, track) = (state.building.kit().expect("blocks"), state.doc.built(1));
    let record = state.building.record(1).expect("its record");
    let e = kit
        .packed(track.expect("a track"), record)
        .expect_err("refused");
    assert_eq!(why(&e), "own_blocks");
    // One that somebody has taken out of an exported library comes in, without what this version doesn't know.
    let mut j = json_of(&s.track_file(1).expect("a file"));
    j["own"][0]["mail"] = json!("jo@example.com");
    let mut other = session();
    let from = json!({ "from": { "bytes": to_base64(j.to_string().as_bytes()) } });
    assert_eq!(ok(&mut other, "build.import", from)["is_new"], true);
    assert_eq!(now(&other), [0, 0, 0, 100, 0, 0, 0]);
    let file = other.track_file(1).expect("a file");
    assert!(!String::from_utf8_lossy(&file).contains("example.com"));
    // Of a shared form with such blocks this version knows nothing.
    j["from"] = json!([]);
    let from = json!({ "from": { "bytes": to_base64(j.to_string().as_bytes()) } });
    let e = call(&mut other, "build.import", from).expect_err("refused");
    assert_eq!(why(&e), "newer");
}

#[test]
fn a_copy_and_a_race_have_them_as_well() {
    let mut s = with_a_road();
    wear(&mut s, &[14, 13], &hill("Low", STA, 1, 100));
    ok(&mut s, "build.copy", json!({ "track": "t1" }));
    assert_eq!(
        s.state().doc.built(2).map(|t| heights(&t.layout)),
        Some(now(&s))
    );
    let state = s.state();
    let (track, record) = (state.doc.built(1), state.building.record(1));
    let kit = state.building.kit().expect("blocks");
    let is = kit.source(track.expect("a track"), record.expect("its record"));
    assert_eq!(is.as_custom(), Some(CustomSource::Layout(print(&s, 1))));
    let own = s
        .own_track(&is.name(), PERSON)
        .expect("a name")
        .expect("there");
    assert!(!own.wears.is_empty());
    // By the name that it has when it is open, too.
    let copy = ok(&mut s, "build.copy", json!({ "of": is.name() }));
    assert_eq!(copy["track"], "t3");
    assert_eq!(
        s.state().doc.built(3).map(|t| heights(&t.layout)),
        Some(now(&s))
    );
    let layout = &s.state().doc.built(1).expect("a track").layout;
    let whole = TrackLayout::of_layout(layout, 1, &super::made_up::kit().library().catalog);
    assert_eq!(whole.own_kinds().len(), 1);
    assert_ne!(whole.own_kinds()[0].ground, KindSums::NONE);
}

/// Edits by chance, a third of them with hills: every state is there again after undo and redo, and in every file.
#[test]
fn whatever_happens_no_hill_is_lost() {
    let mut seed = 0x0511_2612_u64;
    let mut below = |n: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let own: Vec<Json> = (1..=4)
        .map(|n| {
            hill("Hill", STA, 1 + n % 2, 100 * i16::from(n))
                .json()
                .clone()
        })
        .collect();
    let mut s = session();
    ok(
        &mut s,
        "build.new",
        json!({ "environment": "stadium", "open": true }),
    );
    let mut states = vec![s.state().doc.built(1).cloned()];
    for _ in 0..300 {
        let own = match below(3) {
            0 => own[below(4) as usize].clone(),
            _ => Json::Null,
        };
        let cell = json!([below(5), 0, below(5)]);
        let block = format!("sta/0x{:02x}", 1 + below(2));
        let (name, params) = match below(6) {
            0..=2 => {
                let one = json!({ "block": block, "cell": cell, "own": own });
                ("build.place", json!({ "blocks": [one], "replace": true }))
            }
            3 => {
                let one = json!({ "block": block, "cell": cell });
                ("build.wear", json!({ "blocks": [one], "own": own }))
            }
            4 => {
                let one = json!({ "block": block, "cell": cell });
                let to = json!([below(5), 0, below(5)]);
                (
                    "build.move",
                    json!({ "block": one, "cell": to, "replace": true }),
                )
            }
            _ => (
                "build.remove",
                json!({ "blocks": [{ "block": block, "cell": cell }] }),
            ),
        };
        let _ = call(&mut s, name, params);
        let is = s.state().doc.built(1).cloned();
        if states.last() != Some(&is) {
            states.push(is);
        }
        let file = s.track_to_store(1).expect("a file");
        let (track, record) = read(&file).expect("ours");
        assert!(
            track
                .layout
                .has_same_blocks(&s.state().doc.built(1).expect("a track").layout)
        );
        assert!(record.before.len() <= MAX_BEFORE);
    }
    assert!(states.len() > 100, "{}", states.len());
    for was in states.iter().rev().skip(1) {
        ok(&mut s, "edit.undo", Json::Null);
        assert_eq!(s.state().doc.built(1).cloned(), *was);
        let own = was.as_ref().expect("a track");
        let kit = s.state().building.kit().expect("blocks");
        kit.check(&own.layout).expect("all of it is there");
    }
    for will in states.iter().skip(1) {
        ok(&mut s, "edit.redo", Json::Null);
        assert_eq!(s.state().doc.built(1).cloned(), *will);
    }
}

/// A hill that takes so many bytes in the file, by those that it is based on.
fn large(n: i16, len: usize) -> Json {
    let mut j = hill("Hill", STA, 1, 100 + n).json().clone();
    let before = |name: usize, author: Json| json!({ "id": "0707070707070707", "revision": 1, "name": "x".repeat(name), "author": author, "licence": null });
    let mut all = vec![before(1, Json::Null)];
    let mut with = |all: &Vec<Json>| {
        j["based_on"] = json!(all);
        (j.clone(), j.to_string().len() + 1)
    };
    while with(&all).1 + 120 < len {
        all.insert(0, before(1, Json::Null));
    }
    // With two texts of up to 64 letters any length comes out. The first one there is as long as two of its quotes.
    let missing = len - with(&all).1;
    let name = missing.min(60);
    let author = match missing - name {
        0 => Json::Null,
        more => json!("x".repeat(more + 2)),
    };
    all.pop();
    all.push(before(1 + name, author));
    let (j, is) = with(&all);
    assert_eq!(is, len);
    j
}

/// **Nothing ever goes for blocks of one's own.** The most of them that fit, in the track and in each of five states, always others, with fifty times: all of it is stored.
#[test]
fn there_is_room_for_everything() {
    let each = super::own::ROOM / 32;
    let mut s = session();
    ok(
        &mut s,
        "build.new",
        json!({ "environment": "stadium", "open": true }),
    );
    for state in 0..=MAX_BEFORE as i16 {
        let block = |n: i16| {
            let cell = json!([n % 20, 0, n / 20]);
            json!({ "block": "sta/0x01", "cell": cell, "own": large(32 * state + n, each) })
        };
        let all: Vec<Json> = (0..32).map(block).collect();
        ok(
            &mut s,
            "build.place",
            json!({ "blocks": all, "replace": true }),
        );
        if state < MAX_BEFORE as i16 {
            s.keep_track_state(1, 86_400 * state as u64);
        }
    }
    let record = s
        .state_mut()
        .building
        .records
        .get_mut(&1)
        .expect("its record");
    for n in 0..50 {
        let new = super::Finished {
            time_raw: 5000,
            retries: 0,
            not_in_one_go: 0,
            drive: None,
        };
        assert!(record.add_time([n; 20], &new, &[]));
    }
    let (file, left_out) = s.track_with_left_out(1).expect("a file");
    println!("{} KB of {}", file.len() >> 10, super::MAX_TRACK_FILE >> 10);
    assert_eq!(left_out, super::LeftOut::default());
    let j = json_of(&file);
    assert_eq!(j["own"].as_array().map(Vec::len), Some(32 * 6));
    let mut other = session();
    other.bring_track(&file).expect("ours");
    assert!(other.is_as_in(1, &file));
    // One byte more is refused, and nothing has changed.
    let was = s.state().doc.clone();
    let one = json!({ "block": "sta/0x01", "cell": [0, 0, 0], "own": large(900, each + 1) });
    let e = call(
        &mut s,
        "build.place",
        json!({ "blocks": [one], "replace": true }),
    );
    assert_eq!(e.expect_err("refused").kind, Kind::TooLarge);
    assert!(s.state().doc == was);
    let mut more = j.clone();
    more["own"]
        .as_array_mut()
        .expect("a list")
        .push(large(900, each + 1));
    more["wears"][0][2] = json!(192);
    let e = session()
        .bring_track(more.to_string().as_bytes())
        .expect_err("refused");
    assert_eq!(why(&e), "own_block");
}

/// A later version can have more room. What it writes is newer then, and not too large.
#[test]
fn a_larger_file_of_a_later_version_is_newer() {
    let s = with_a_road();
    let mut j = json_of(&s.track_file(1).expect("a file"));
    let mut refused = |needs: u32, room: usize, from: bool| {
        j["needs"] = json!(needs);
        j["much"] = json!("x".repeat(room));
        j["from"] = if from { json!([]) } else { Json::Null };
        let bytes = j.to_string().into_bytes();
        assert!(is_ours(&bytes) && super::is_a_track(&bytes));
        let e = session().bring_track(&bytes).expect_err("refused");
        let e = (e.kind, why(&e).to_owned());
        let shared = super::can_be_read(&bytes).expect_err("refused");
        (e, (shared.kind, why(&shared).to_owned()))
    };
    let newer = (Kind::RefusedFile, "newer".to_owned());
    let large = (Kind::TooLarge, String::new());
    let more = super::MAX_SHARED_FILE;
    assert_eq!(refused(5, more, false), (newer.clone(), newer.clone()));
    assert_eq!(refused(5, more, true), (newer.clone(), newer));
    assert_eq!(refused(4, more, false), (large.clone(), large.clone()));
    assert_eq!(refused(1, more, false), (large.clone(), large));
}
