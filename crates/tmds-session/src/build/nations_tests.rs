//! Tracks of Nations Forever as tracks that are built here, with made-up files and the made-up blocks. With the game's own blocks: `tmds-core/src/nations_rom_tests.rs`.

use serde_json::json;

use super::super::made_up::gbx::{GROUND, Made, STRAIGHT};
use super::super::made_up::kit as made_up_kit;
use super::*;
use crate::history::Caller;
use crate::own::to_base64;
use crate::session::Session;

const PERSON: Caller = Caller::Person;

fn session() -> Session {
    let mut s = Session::default();
    s.set_blocks(Some(Arc::new(made_up_kit())));
    s.set_now(1000);
    s.set_chance(7);
    s
}

fn call(s: &mut Session, name: &str, params: Json) -> Result<Json, Error> {
    s.call(PERSON, name, params)
}

fn ok(s: &mut Session, name: &str, params: Json) -> Json {
    call(s, name, params).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn file(made: &Made) -> Json {
    json!({ "bytes": to_base64(&made.file()) })
}

type TheirBlock = (String, u8, [u8; 3], u32);

fn one(name: &str, cell: [u8; 3]) -> TheirBlock {
    let form = if name == "StadiumRoadMain" {
        STRAIGHT
    } else {
        0
    };
    let ground = if cell[1] == 1 { GROUND } else { 0 };
    (name.to_owned(), 0, cell, ground | form)
}

/// A start, and a road straight on from it: a letter for each block. `r` is road, `d` dirt, `t` a trench, `f` the finish, and nothing stands at `.`.
fn along(row: &str) -> Made {
    let all = row.chars().zip(5u8..).filter(|(c, _)| *c != '.');
    let block = |(c, z): (char, u8)| {
        let name = match c {
            's' => "StadiumRoadMainStartLine",
            'd' => "StadiumRoadDirt",
            't' => "StadiumTrenchMain",
            'f' => "StadiumRoadMainFinishLine",
            _ => "StadiumRoadMain",
        };
        one(name, [10, 1, z])
    };
    Made {
        blocks: all.map(block).collect(),
        ..Made::default()
    }
}

fn blocks(s: &mut Session, track: &str) -> Vec<(String, i64)> {
    let got = ok(s, "build.get", json!({ "track": track }));
    let list = got["list"].as_array().expect("a list").iter();
    let one = |b: &Json| {
        let name = b["block"].as_str().expect("a name").to_owned();
        (name, b["cell"][2].as_i64().expect("a number"))
    };
    list.map(one).collect()
}

/// The file has what fits and the gaps; the track in the project the same, without anything of the account.
#[test]
fn what_fits_is_opened_and_the_rest_is_a_gap() {
    let mut s = session();
    let made = along("srdrtrf");
    let p = ok(
        &mut s,
        "build.preview_nations",
        json!({ "from": file(&made) }),
    );
    assert_eq!(
        (&p["name"], &p["author"]),
        (&json!("Hills of $5"), &json!("Jo"))
    );
    assert_eq!(
        (&p["blocks"], &p["fit"], &p["has_room"]),
        (&json!(7), &json!(5), &json!(true))
    );
    let part = &p["parts"][0];
    assert_eq!(
        (&part["blocks"], &part["gaps"], &part["driven"]),
        (&json!(5), &json!(2), &json!(2))
    );
    assert_eq!(p["road"]["missing"], "StadiumRoadDirt");
    let made_of = ok(
        &mut s,
        "build.import_nations",
        json!({ "from": file(&made), "open": true }),
    );
    assert_eq!(
        (&made_of["track"], &made_of["gaps"]),
        (&json!("t1"), &json!(2))
    );
    assert_eq!(s.state().building.open(), Some(1));
    let names = ok(&mut s, "build.list", json!({ "names": true }));
    assert_eq!(names["tracks"][0]["name"], "Hills of $5");
    // The road is one, whichever way round it was named: the start is at one end, and the finish six squares on.
    let all = blocks(&mut s, "t1");
    let at = |name: &str| all.iter().find(|(n, _)| n == name).expect("there").1;
    assert_eq!((all.len(), at("sta/0x07") - at("sta/0x04")), (5, 6));
    let gaps = ok(&mut s, "build.gaps", json!({}));
    let z = |i: usize| gaps["gaps"][i]["cell"][2].as_i64().expect("a number") - at("sta/0x04");
    assert_eq!((z(0), z(1), &gaps["closed"]), (2, 4, &json!(0)));
    assert_eq!(gaps["gaps"][1]["kind"], "trench");

    // As the library has it: its author is named, and the account is not.
    let state = s.state();
    let (track, record) = (
        state.doc.built(1).expect("it"),
        state.building.record(1).expect("it"),
    );
    let stored = super::super::write(track, record);
    let text = String::from_utf8(stored.clone()).expect("text");
    assert!(
        !text.contains("the.account") && !text.contains("Somewhere"),
        "{text}"
    );
    let j: Json = serde_json::from_slice(&stored).expect("JSON");
    assert_eq!((&j["author"], &j["needs"]), (&json!("Jo"), &json!(1)));
    let (_, again) = super::super::read(&stored).expect("reads");
    assert_eq!(again.gaps(), record.gaps());
    // Opened again it is the same one.
    let twice = ok(
        &mut s,
        "build.import_nations",
        json!({ "from": file(&made) }),
    );
    assert_eq!(
        (&twice["track"], &twice["is_new"]),
        (&json!("t1"), &json!(false))
    );
}

/// Nothing is put in by itself, and what is put in undo takes out again: then the gap is open as before.
#[test]
fn a_gap_is_closed_when_somebody_says_so() {
    let mut s = session();
    let from = file(&along("srddtrf"));
    ok(
        &mut s,
        "build.import_nations",
        json!({ "from": from, "open": true }),
    );
    let open = |s: &mut Session| {
        let g = ok(s, "build.gaps", json!({}));
        (
            g["gaps"].as_array().expect("a list").len(),
            g["closed"].as_u64(),
        )
    };
    assert_eq!(open(&mut s), (3, Some(0)));
    let e = call(&mut s, "build.close_gaps", json!({ "blocks": [] })).expect_err("which?");
    assert_eq!(e.kind, Kind::Invalid);
    let e = call(
        &mut s,
        "build.close_gaps",
        json!({ "blocks": ["StadiumWater"] }),
    );
    assert_eq!(e.expect_err("not there").kind, Kind::NotFound);
    // Both of the dirt, in one step, and not the trench.
    let put = ok(
        &mut s,
        "build.close_gaps",
        json!({ "blocks": ["StadiumRoadDirt"] }),
    );
    assert_eq!(
        (put["put"].as_array().map(Vec::len), &put["open"]),
        (Some(2), &json!(0))
    );
    assert_eq!(open(&mut s), (1, Some(2)));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(open(&mut s), (3, Some(0)));
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(open(&mut s), (1, Some(2)));
    // By hand it is closed as well, and whoever takes that away has the gap back.
    let gaps = ok(&mut s, "build.gaps", json!({}));
    let (cell, near) = (
        gaps["gaps"][0]["cell"].clone(),
        gaps["gaps"][0]["nearest"].clone(),
    );
    let block = json!({ "block": near["block"], "cell": cell, "rotation": near["rotation"] });
    ok(&mut s, "build.place", json!({ "blocks": [block] }));
    assert_eq!(open(&mut s), (0, Some(3)));
    let there = json!({ "block": near["block"], "cell": cell });
    ok(&mut s, "build.remove", json!({ "blocks": [there] }));
    assert_eq!(open(&mut s), (1, Some(2)));
    // Only those that are meant.
    let mut s = session();
    let from = file(&along("srddrf"));
    ok(
        &mut s,
        "build.import_nations",
        json!({ "from": from, "open": true }),
    );
    let gaps = ok(&mut s, "build.gaps", json!({}));
    let last = json!({ "blocks": ["StadiumRoadDirt"], "cells": [gaps["gaps"][1]["cell"]] });
    ok(&mut s, "build.close_gaps", last);
    assert_eq!(open(&mut s), (1, Some(1)));
}

/// In the middle of a row of gaps no road ends. What is offered there names all that has to be closed with it, and just that works.
#[test]
fn the_middle_of_a_row_of_gaps() {
    let row = "srddtddtddrf";
    let opened = || {
        let mut s = session();
        let from = file(&along(row));
        ok(
            &mut s,
            "build.import_nations",
            json!({ "from": from, "open": true }),
        );
        s
    };
    let list = |s: &mut Session| {
        let g = ok(s, "build.gaps", json!({}));
        g["gaps"].as_array().expect("a list").clone()
    };
    let all = list(&mut opened());
    let with: Vec<usize> = all
        .iter()
        .map(|g| g["with"].as_array().expect("a list").len())
        .collect();
    // From both ends inwards.
    assert_eq!(with, [0, 1, 2, 3, 3, 2, 1, 0]);
    for (gap, others) in all.iter().zip(&with) {
        assert!(!gap["nearest"].is_null(), "{gap}");
        let mut s = opened();
        // Alone it can't be closed, unless a road ends there; and that is said without the name of a command.
        let alone = json!({ "blocks": [gap["block"]], "cells": [gap["cell"]] });
        match (call(&mut s, "build.close_gaps", alone), others) {
            (Ok(put), 0) => {
                assert_eq!(put["put"][0]["block"], gap["nearest"]["block"]);
                continue;
            }
            (Err(e), 1..) => {
                assert_eq!(e.why(), Some("nothing_goes_on"));
                assert!(!e.message.contains("build."), "{}", e.message);
            }
            (r, _) => panic!("{gap}: {r:?}"),
        }
        let mut cells = gap["with"].as_array().expect("a list").clone();
        cells.push(gap["cell"].clone());
        let these = json!({ "blocks": ["StadiumRoadDirt", "StadiumTrenchMain"], "cells": cells });
        let put = ok(&mut s, "build.close_gaps", these);
        let last = put["put"].as_array().expect("a list").iter();
        let mut last = last.filter(|p| p["cell"] == gap["cell"]);
        let last = last.next().expect("one goes there");
        assert_eq!(
            (&last["block"], &last["rotation"]),
            (&gap["nearest"]["block"], &gap["nearest"]["rotation"])
        );
        assert_eq!(put["open"], json!(0));
        assert_eq!(list(&mut s).len(), 8 - others - 1);
    }
    // All of one kind: the trenches between them stay, so two in the middle can't be reached.
    let mut s = opened();
    let state = s.state();
    let (track, record) = (
        state.doc.built(1).expect("it"),
        state.building.record(1).expect("it"),
    );
    let kit = made_up_kit();
    let gaps = kit.open_gaps(&track.layout, record);
    let would = kit.would_close(&track.layout, &gaps, |g| g.name == "StadiumRoadDirt");
    let put = ok(
        &mut s,
        "build.close_gaps",
        json!({ "blocks": ["StadiumRoadDirt"] }),
    );
    assert_eq!(
        (would, put["put"].as_array().map(Vec::len), &put["open"]),
        (4, Some(4), &json!(2))
    );
}

/// Where no road leads nothing is offered, and somebody who asks for it hears why.
#[test]
fn a_gap_beside_the_road_stays_open() {
    let mut s = session();
    let mut made = along("srrf");
    made.blocks.push(one("StadiumRoadDirt", [14, 1, 8]));
    ok(
        &mut s,
        "build.import_nations",
        json!({ "from": file(&made), "open": true }),
    );
    let gaps = ok(&mut s, "build.gaps", json!({}));
    assert_eq!(gaps["gaps"][0]["nearest"], Json::Null);
    let e = call(
        &mut s,
        "build.close_gaps",
        json!({ "blocks": ["StadiumRoadDirt"] }),
    );
    assert_eq!(
        e.expect_err("nothing goes on").why(),
        Some("nothing_goes_on")
    );
}

/// The building area is laid so that the gaps are in it, too, and not only the blocks.
#[test]
fn a_gap_far_from_the_road_is_in_sight() {
    // Ten blocks, and one that is missing eight squares behind them.
    let made = along("srrrrrrrrf.......d");
    let mut s = session();
    let r = ok(
        &mut s,
        "build.import_nations",
        json!({ "from": file(&made), "open": true }),
    );
    assert_eq!((&r["blocks"], &r["gaps"]), (&json!(10), &json!(1)));
}

/// What has no room comes in parts: the first is what can be driven from the start.
#[test]
fn a_track_that_is_too_large_comes_in_parts() {
    let mut s = session();
    // 27 squares, with a gap behind the first five.
    let row = format!("srrrrd{}f", "r".repeat(20));
    let made = along(&row);
    let p = ok(
        &mut s,
        "build.preview_nations",
        json!({ "from": file(&made) }),
    );
    assert_eq!(
        (&p["has_room"], &p["size"]),
        (&json!(false), &json!([1, 1, 27]))
    );
    let parts = p["parts"].as_array().expect("a list");
    let told = |i: usize| {
        let of = |k: &str| parts[i][k].as_u64().expect("a number");
        (of("blocks"), of("begins_after"), of("driven"), of("gaps"))
    };
    assert_eq!(
        (parts.len(), told(0), told(1)),
        (2, (19, 0, 5, 1), (7, 19, 7, 0))
    );
    assert_eq!(
        (&parts[0]["has_start"], &parts[0]["has_finish"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(p["in_no_part"], json!(0));
    // Three blocks far away are too few for a part of their own, and that is said.
    let mut far = along(&row);
    far.blocks
        .extend((0..3).map(|z| one("StadiumRoadMain", [31, 1, z])));
    let p = ok(
        &mut s,
        "build.preview_nations",
        json!({ "from": file(&far) }),
    );
    let blocks = p["parts"].as_array().expect("a list").iter();
    let in_parts: u64 = blocks
        .map(|b| b["blocks"].as_u64().expect("a number"))
        .sum();
    assert_eq!(p["driven_on"], json!(in_parts + 3));
    assert_eq!(p["in_no_part"], json!(3));
    assert_eq!(
        (&parts[1]["has_start"], &parts[1]["has_finish"]),
        (&json!(false), &json!(true))
    );
    let second = json!({ "from": file(&made), "part": 2 });
    ok(&mut s, "build.import_nations", second);
    let names = ok(&mut s, "build.list", json!({ "names": true }));
    assert_eq!(names["tracks"][0]["name"], "Hills of $5, part 2");
    for bad in [0, 3, -1] {
        let e = call(
            &mut s,
            "build.import_nations",
            json!({ "from": file(&made), "part": bad }),
        );
        assert_eq!(e.expect_err("no such part").kind, Kind::Invalid, "{bad}");
    }
    // More blocks than the game takes, all of them close together: eight rows of 17.
    let rows = (0..8u8)
        .flat_map(|x| (0..17u8).map(move |z| one("StadiumRoadMain", [2 * x, 1, z])))
        .collect();
    let mut many = Made {
        blocks: rows,
        ..Made::default()
    };
    many.blocks[0].0 = "StadiumRoadMainStartLine".into();
    let p = ok(
        &mut s,
        "build.preview_nations",
        json!({ "from": file(&many) }),
    );
    assert_eq!(
        (&p["parts"][0]["blocks"], &p["parts"][1]["blocks"]),
        (&json!(126), &json!(10))
    );
}

/// It is somebody's work: it stays here, and so do its copies, however they are made.
#[test]
fn it_is_not_shared() {
    let mut s = session();
    let from = file(&along("srdrrrrf"));
    ok(
        &mut s,
        "build.import_nations",
        json!({ "from": from, "open": true }),
    );
    ok(
        &mut s,
        "build.close_gaps",
        json!({ "blocks": ["StadiumRoadDirt"] }),
    );
    ok(&mut s, "build.copy", json!({ "track": "t1" }));
    let name = {
        let state = s.state();
        let of = state
            .doc
            .built(1)
            .zip(state.building.record(1))
            .expect("it");
        state
            .building
            .kit()
            .expect("a game")
            .source(of.0, of.1)
            .name()
    };
    ok(&mut s, "build.copy", json!({ "of": name }));
    for track in ["t1", "t2", "t3"] {
        let e = call(
            &mut s,
            "build.export",
            json!({ "track": track, "to": "return" }),
        );
        let e = e.expect_err("it stays");
        assert_eq!(e.why(), Some("converted"), "{track}");
        assert!(!e.message.contains("Jo") && !e.message.contains("Hills"));
    }
    // Nor is it another one once it came back as a file.
    let state = s.state();
    let of = state
        .doc
        .built(1)
        .zip(state.building.record(1))
        .expect("it");
    let mut stored: Json = serde_json::from_slice(&super::super::write(of.0, of.1)).expect("JSON");
    stored["source"]["mail"] = json!("jo@example.com");
    let bytes = stored.to_string();
    let mut other = session();
    let from = json!({ "from": { "bytes": to_base64(bytes.as_bytes()) }, "open": true });
    ok(&mut other, "build.import", from);
    let kept = other.state().building.record(1).expect("it");
    assert!(kept.is_converted() && kept.gaps() == of.1.gaps());
    let text = String::from_utf8(super::super::write(of.0, kept)).expect("text");
    assert!(
        text.contains("\"Jo\"") && !text.contains("example"),
        "{text}"
    );
    let e = call(&mut other, "build.export", json!({ "to": "return" }));
    assert_eq!(e.expect_err("it stays").why(), Some("converted"));
}

/// Why it is not opened, without a word out of the file.
#[test]
fn what_can_not_be_opened_says_why() {
    let mut s = session();
    let why = |s: &mut Session, made: &Made| {
        let one = call(s, "build.preview_nations", json!({ "from": file(made) }));
        let two = call(s, "build.import_nations", json!({ "from": file(made) }));
        let (one, two) = (one.expect_err("refused"), two.expect_err("refused"));
        assert_eq!((one.kind, one.why()), (two.kind, two.why()));
        assert!(!one.message.contains("Jo") && !one.message.contains("Hills"));
        one.why().unwrap_or_default().to_owned()
    };
    let of = |f: &dyn Fn(&mut Made)| {
        let mut m = Made::default();
        f(&mut m);
        m
    };
    assert_eq!(why(&mut s, &of(&|m| m.is_locked = true)), "locked");
    assert_eq!(
        why(&mut s, &of(&|m| m.environment = "Alpine".into())),
        "environment"
    );
    assert_eq!(why(&mut s, &of(&|m| m.blocks.clear())), "nothing_fits");
    let dirt = |m: &mut Made| {
        m.blocks
            .iter_mut()
            .for_each(|b| b.0 = "StadiumRoadDirt".into())
    };
    assert_eq!(why(&mut s, &of(&dirt)), "nothing_fits");
    let letter = json!({ "from": { "bytes": to_base64(b"Dear diary") } });
    let e = call(&mut s, "build.import_nations", letter).expect_err("no track");
    assert_eq!(
        (e.kind, e.why()),
        (Kind::RefusedFile, Some("not_recognised"))
    );
    let mut none = Session::default();
    let e = call(
        &mut none,
        "build.import_nations",
        json!({ "from": file(&Made::default()) }),
    );
    assert_eq!(e.expect_err("no game").why(), Some("no_game"));
    // Without a name, and with one that is only colours.
    for name in ["", "$f00$o"] {
        let m = of(&|m| (m.name, m.author) = (name.into(), None));
        let r = ok(
            &mut session(),
            "build.preview_nations",
            json!({ "from": file(&m) }),
        );
        assert_eq!((&r["name"], &r["author"]), (&Json::Null, &Json::Null));
        let mut s = session();
        ok(&mut s, "build.import_nations", json!({ "from": file(&m) }));
        assert_eq!(
            &*s.state().doc.built(1).expect("it").name,
            "Track from Nations Forever"
        );
    }
}

/// Such a file is somebody else's: whatever is written in it, and however it is broken, there is an answer, and no words of theirs where a block's name should be.
#[test]
fn a_strangers_file_does_no_harm() {
    let kit = made_up_kit();
    let mut made = along("srdrtrf");
    made.blocks[2].0 = "Stadium\u{202e}<b>Dear diary".into();
    let one = kit.look_at_nations(&made.file(), &[]).expect("reads");
    let told = serde_json::to_string(&one.told().expect("fits")).expect("JSON");
    assert!(
        told.contains("(another name)") && !told.contains("diary"),
        "{told}"
    );
    let track = kit.part_of_nations(&one, 0).expect("a track");
    let stored = String::from_utf8(track.to_file()).expect("text");
    assert!(
        stored.contains("(another name)") && !stored.contains("diary"),
        "{stored}"
    );
    // Any byte changed. Not packed, so that it gets as far as the blocks.
    made.is_packed = false;
    let good = made.file();
    for i in 0..good.len() {
        assert!(kit.look_at_nations(&good[..i], &[]).is_err() || i + 200 > good.len());
        for other in [0, 1, 0x7f, 0xff] {
            let mut bytes = good.clone();
            bytes[i] = other;
            if let Ok(one) = kit.look_at_nations(&bytes, &[]) {
                let parts = one.converted.as_ref().map_or(0, |c| c.parts.len());
                (0..parts).for_each(|n| drop(kit.part_of_nations(&one, n)));
            }
        }
    }
    // And the list of gaps in a file of ours.
    let good = json!({ "game": "tmnf", "missing": [["StadiumRoadDirt", "dirt"]], "gaps": [[0, 1, 2, 3, 4]] });
    let with = |k: &str, v: Json| {
        let mut j = good.clone();
        j[k] = v;
        read(&j).map(|g| g.len())
    };
    assert_eq!(read(&good).map(|g| g.len()), Some(1));
    assert_eq!(with("game", json!("tm2020")), None);
    assert_eq!(
        with(
            "gaps",
            json!([[1, 1, 2, 3, 4], [0, 20, 0, 0, 0], [0, 1, 1, 1, 0]])
        ),
        Some(1)
    );
    assert_eq!(with("gaps", json!("many")), None);
    assert_eq!(
        with("missing", json!([["StadiumRoadDirt", "mud"]])),
        Some(0)
    );
    assert_eq!(
        with("gaps", json!(vec![(0, 1, 2, 3, 4); 100_000])),
        Some(MAX_GAPS)
    );
}

/// Hundreds of blocks and of gaps: the file of the track stays small, and all is done at once.
#[test]
fn a_track_as_large_as_they_come() {
    let blocks = (0..4000u32)
        .map(|i| {
            let cell = [(i % 32) as u8, 1 + (i / 1024) as u8, (i / 32 % 32) as u8];
            one(
                if i % 3 == 0 {
                    "StadiumRoadDirt"
                } else {
                    "StadiumRoadMain"
                },
                cell,
            )
        })
        .collect();
    let made = Made {
        blocks,
        ..Made::default()
    };
    let kit = made_up_kit();
    let one = kit.look_at_nations(&made.file(), &[]).expect("reads");
    let parts = one.converted.as_ref().expect("fits").parts.len();
    assert!((2..=12).contains(&parts), "{parts}");
    for n in 0..parts {
        let track = kit.part_of_nations(&one, n).expect("a track");
        assert!(track.to_file().len() < 32 << 10);
        assert!(track.track.layout.len() <= MOST_BLOCKS);
    }
}
