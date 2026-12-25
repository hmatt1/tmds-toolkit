//! Changing blocks of a made-up game: each has one cell, with a road along z. With the game's own: `tests/own_blocks_with_the_game.rs`.

use std::sync::Arc;

use serde_json::{Value as Json, json};
use tmds_core::blocks::lift::{HIGHEST, LOWEST};
use tmds_core::blocks::{BlockName, Ground};

use super::Pull;
use crate::error::{Error, Kind};
use crate::history::Caller;
use crate::made_up;
use crate::session::Session;

const PERSON: Caller = Caller::Person;
const PROGRAM: Caller = Caller::Connection(3);

fn session() -> Session {
    let mut s = Session::default();
    s.set_blocks(Some(Arc::new(crate::build::made_up::kit())));
    s
}

fn ok(s: &mut Session, who: Caller, name: &str, params: Json) -> Json {
    let r = s.call(who, name, params);
    r.unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

fn why(s: &mut Session, who: Caller, name: &str, params: Json) -> String {
    let e: Error = s.call(who, name, params).expect_err("refused");
    e.why().unwrap_or(e.kind.name()).to_owned()
}

/// The plain road of the person in the editor.
fn with_a_block() -> Session {
    let mut s = session();
    let from = json!({ "of": "sta/0x02", "open": true });
    let made = ok(&mut s, PERSON, "own.new", from);
    assert_eq!(made["block"], "b1");
    s
}

/// The heights along the road, in the middle of it.
fn along(s: &Session) -> Vec<i16> {
    let b = s.state().doc.own_block(1).expect("a block");
    (0..9).map(|j| b.heights[4 * 9 + j]).collect()
}

/// Whoever has changed a block for a place on their track goes on there: undo takes back what was done to the track, and not each point that was pulled.
#[test]
fn undo_goes_on_with_the_track() {
    let mut s = session();
    let new = json!({ "environment": "stadium", "open": true });
    ok(&mut s, PERSON, "build.new", new);
    let at = json!({ "block": "sta/0x01", "cell": [8, 0, 16] });
    ok(&mut s, PERSON, "build.place", json!({ "blocks": [at] }));
    let from = json!({ "of": "sta/0x01", "open": true });
    ok(&mut s, PERSON, "own.new", from);
    for kind in ["hill", "table", "hill"] {
        ok(&mut s, PERSON, "own.shape", json!({ "kind": kind }));
    }
    ok(&mut s, PERSON, "own.close", json!({}));
    let own = crate::build::made_up::hill("Hill", tmds_core::pieces::Environment::Stadium, 1, 100);
    let wear = json!({ "blocks": [at], "own": own.json() });
    let (number, _) = s.state().doc.own_blocks().last().expect("a block");
    s.settle_block(number);
    ok(&mut s, PERSON, "build.wear", wear);
    let blocks = |s: &Session| s.state().doc.built(1).expect("a track").layout.len();
    let before = blocks(&s);
    for left in [before, before - 1] {
        assert!(s.state().building.can_undo());
        ok(&mut s, PERSON, "edit.undo", json!({}));
        assert_eq!(blocks(&s), left);
    }
    // The block is as it was left, and can be changed again.
    let high = |s: &Session| {
        let block = s.state().doc.own_block(number).expect("a block");
        block.heights.iter().max().copied()
    };
    assert_eq!(high(&s), Some(100));
    let it = json!({ "block": format!("b{number}") });
    ok(&mut s, PERSON, "own.open", it);
    assert!(!s.state().building.blocks.can_undo());
    ok(&mut s, PERSON, "own.shape", json!({ "kind": "flat" }));
    ok(&mut s, PERSON, "edit.undo", json!({}));
    assert_eq!(high(&s), Some(100));
}

#[test]
fn a_hill_and_back() {
    let mut s = with_a_block();
    assert!(s.history().is_empty(), "that is no step");
    let is = ok(&mut s, PERSON, "own.get", json!({}));
    assert_eq!((&is["of"], &is["way"]), (&json!("sta/0x02"), &json!(2)));
    assert_eq!(is["shape"]["kind"], "flat");
    assert_eq!((&is["name"], &is["points"]), (&Json::Null, &json!([9, 9])));
    // Both ends of the road, all nine points of each.
    let shut = is["shut"].as_array().unwrap();
    assert_eq!(shut.len(), 18);
    assert!(shut.iter().all(|p| p[1] == 0 || p[1] == 8));

    ok(&mut s, PERSON, "own.shape", json!({ "kind": "hill" }));
    assert_eq!(along(&s), [0, 16, 50, 84, 100, 84, 50, 16, 0]);
    let is = ok(&mut s, PERSON, "own.get", json!({ "names": true }));
    let hill = json!({ "kind": "hill", "height_m": 1.0, "length_m": 32, "turn": 2 });
    assert_eq!((&is["shape"], &is["name"]), (&hill, &json!("My block")));
    let steep = json!({ "kind": "hill", "height_m": 3, "length_m": 16 });
    ok(&mut s, PERSON, "own.shape", steep);
    assert_eq!(along(&s), [0, 0, 0, 150, 300, 150, 0, 0, 0]);
    assert!(s.state().building.blocks.can_undo());

    ok(&mut s, PERSON, "edit.undo", json!({}));
    assert_eq!(along(&s)[4], 100);
    ok(&mut s, PERSON, "edit.undo", json!({}));
    assert_eq!(along(&s), [0; 9]);
    let blocks = &s.state().building.blocks;
    assert!(!blocks.can_undo() && blocks.can_redo());
    ok(&mut s, PERSON, "edit.redo", json!({}));
    assert_eq!(along(&s)[4], 100);
    // The same once more is no step.
    let steps = s.history().len();
    ok(&mut s, PERSON, "own.shape", json!({ "kind": "hill" }));
    assert_eq!(s.history().len(), steps);
}

/// Paint is one step for each click, lies beside the heights, and goes again without a trace.
#[test]
fn fields_are_painted() {
    let mut s = with_a_block();
    let fresh = s.state().doc.own_block(1).unwrap().clone();
    let grass = json!({ "ground": "grass", "fields": [[0, 7], [3, 3]] });
    ok(&mut s, PERSON, "own.ground", grass);
    let block = |s: &Session| s.state().doc.own_block(1).unwrap().clone();
    let b = block(&s);
    assert!(b.is_painted() && !b.is_level());
    let painted: Vec<usize> = (0..64).filter(|n| b.grounds[*n].is_some()).collect();
    assert_eq!(painted, [7, 27]);
    let is = ok(&mut s, PERSON, "own.get", json!({}));
    assert_eq!(is["grounds"][3][3], "grass");
    assert_eq!(is["grounds"][3][4], Json::Null);
    // The shape changes, and the paint stays; the other way round as well.
    ok(&mut s, PERSON, "own.shape", json!({ "kind": "hill" }));
    ok(&mut s, PERSON, "own.ground", json!({ "ground": "boost" }));
    let b = block(&s);
    assert!(b.grounds.iter().all(|g| *g == Some(Ground::Boost)));
    assert_eq!(along(&s)[4], 100);
    let recipe = b.recipe();
    assert_eq!(
        recipe.grounds.map(|(rule, all)| (rule, all.len())),
        Some((1, 64))
    );
    for _ in 0..3 {
        ok(&mut s, PERSON, "edit.undo", json!({}));
    }
    assert_eq!(block(&s), fresh);
    ok(&mut s, PERSON, "own.ground", json!({ "ground": "grass" }));
    ok(
        &mut s,
        PERSON,
        "own.ground",
        json!({ "ground": "as_it_was" }),
    );
    assert_eq!(block(&s), fresh);
    assert_eq!(block(&s).recipe().grounds, None);
    let is = ok(&mut s, PERSON, "own.get", json!({}));
    assert_eq!(is["grounds"], Json::Null);
    let beyond = json!({ "ground": "grass", "fields": [[8, 0]] });
    let e = s
        .call(PERSON, "own.ground", beyond)
        .expect_err("no such field");
    assert!(e.message.contains("[7, 7]"), "{e:?}");
}

#[test]
fn a_pulled_point_takes_its_neighbours_along() {
    let mut s = with_a_block();
    let one = json!({ "points": [[4, 4]], "by_m": 1 });
    ok(&mut s, PERSON, "own.lift", one);
    // 16 m wide: half as high one point further on, and nothing at the second.
    assert_eq!(along(&s), [0, 0, 0, 50, 100, 50, 0, 0, 0]);
    let across = s.state().doc.own_block(1).unwrap().heights[3 * 9 + 3];
    assert_eq!(across, 25);
    // The point alone.
    let alone = json!({ "points": [[4, 4]], "to_m": 2, "width_m": 8 });
    ok(&mut s, PERSON, "own.lift", alone);
    assert_eq!(along(&s), [0, 0, 0, 50, 200, 50, 0, 0, 0]);
    // Up to the end, which stays.
    let near = json!({ "points": [[4, 7]], "by_m": 2, "width_m": 32 });
    ok(&mut s, PERSON, "own.lift", near);
    assert_eq!((along(&s)[7], along(&s)[8]), (200, 0));
    // Two of them are no higher between them than one.
    ok(&mut s, PERSON, "own.shape", json!({ "kind": "flat" }));
    let two = json!({ "points": [[4, 3], [4, 5]], "by_m": 1 });
    ok(&mut s, PERSON, "own.lift", two);
    assert_eq!(along(&s), [0, 0, 50, 100, 50, 100, 50, 0, 0]);
    // All at once, as `own.get` has them.
    let is = ok(&mut s, PERSON, "own.get", json!({}));
    let rows = is["heights_cm"].as_array().unwrap();
    let all: Vec<Json> = rows
        .iter()
        .flat_map(|r| r.as_array().unwrap().clone())
        .collect();
    ok(&mut s, PERSON, "own.shape", json!({ "kind": "flat" }));
    ok(&mut s, PERSON, "own.lift", json!({ "heights_cm": all }));
    assert_eq!(along(&s), [0, 0, 50, 100, 50, 100, 50, 0, 0]);
}

/// Pulled up and down again by the same, everything is where it was; and nothing leaves its limits.
#[test]
fn pulling_is_even() {
    let s = with_a_block();
    let kit = Arc::clone(s.state().building.kit().unwrap());
    let base = BlockName::parse("sta/0x02").unwrap();
    let flat = kit.to_change(base, "x".into()).unwrap();
    let ends = kit.ends_of(&flat).unwrap();
    for width in [8, 16, 24, 32, 64] {
        for by in [10, 50, 335, HIGHEST.into()] {
            let mut b = flat.clone();
            b.heights = b
                .pulled(&[4 * 9 + 4], Pull::By(by), width, &ends, LOWEST)
                .into();
            assert_eq!(i32::from(b.heights[40]), by, "{width}");
            let highest = b.heights.iter().max();
            assert_eq!(highest, Some(&(by as i16)), "nothing is higher");
            let back = b.pulled(&[40], Pull::By(-by), width, &ends, LOWEST);
            assert_eq!(back, *flat.heights, "{width} {by}");
            let far = b.pulled(&[40], Pull::By(1600), width, &ends, LOWEST);
            assert!(far.iter().all(|h| (0..=HIGHEST).contains(h)));
            let low = flat.pulled(&[40], Pull::By(-by), width, &ends, 0);
            assert_eq!(low, *flat.heights);
        }
    }
}

#[test]
fn what_is_refused() {
    let mut s = with_a_block();
    let mut lift = |params: Json| why(&mut s, PERSON, "own.lift", params);
    assert_eq!(
        lift(json!({ "points": [[4, 0]], "by_m": 1 })),
        "end_is_shut"
    );
    let mut ends = vec![0; 81];
    ends[0] = 100;
    assert_eq!(lift(json!({ "heights_cm": ends })), "end_is_shut");
    for wrong in [
        json!({ "points": [[4, 9]], "by_m": 1 }),
        json!({ "points": [], "by_m": 1 }),
        json!({ "points": [[4, 4]] }),
        json!({ "points": [[4, 4]], "by_m": 1, "to_m": 1 }),
        json!({ "points": [[4, 4]], "to_m": 11.5 }),
        json!({ "points": [[4, 4]], "to_m": -6 }),
        json!({ "points": [[4, 4]], "by_m": 1, "width_m": 4 }),
        json!({ "heights_cm": [1, 2] }),
        json!({}),
    ] {
        let e = s
            .call(PERSON, "own.lift", wrong.clone())
            .expect_err("wrong");
        assert_eq!(e.kind, Kind::Invalid, "{wrong}: {e}");
    }
    for wrong in [
        json!({ "kind": "hill", "height_m": 12 }),
        json!({ "kind": "hill", "length_m": 12 }),
        json!({ "kind": "hill", "length_m": 40 }),
        json!({ "kind": "hill", "turn": 4 }),
        json!({ "kind": "loop" }),
    ] {
        let e = s
            .call(PERSON, "own.shape", wrong.clone())
            .expect_err("wrong");
        assert_eq!(e.kind, Kind::Invalid, "{wrong}: {e}");
    }
    assert!(s.history().is_empty());
    // This one has a form for one level up, and block 3 has none.
    ok(&mut s, PERSON, "own.shape", json!({ "kind": "dip" }));
    assert_eq!(along(&s)[4], -100);
    let ground = json!({ "of": "sta/0x03", "open": true });
    ok(&mut s, PERSON, "own.new", ground);
    let dip = json!({ "kind": "dip" });
    assert_eq!(why(&mut s, PERSON, "own.shape", dip), "below_the_ground");
    let down = json!({ "points": [[4, 4]], "by_m": -1 });
    assert_eq!(why(&mut s, PERSON, "own.lift", down), "below_the_ground");
    assert_eq!(
        ok(&mut s, PERSON, "own.get", json!({}))["can_dip"],
        json!(false)
    );

    for from in ["sta/0x55", "hill", "sta/0x2"] {
        let e = s
            .call(PERSON, "own.new", json!({ "of": from }))
            .unwrap_err();
        assert!(matches!(e.kind, Kind::Invalid | Kind::NotFound), "{from}");
    }
    let e = Session::default().call(PERSON, "own.new", json!({ "of": "sta/0x02" }));
    assert_eq!(e.unwrap_err().why(), Some("no_game"));
    // The app's own blocks come without the trial cars, which are the view's there.
    let library = Arc::clone(s.state().building.kit().unwrap().library());
    s.set_blocks(Some(Arc::new(crate::build::BlockKit::new(library))));
    assert_eq!(why(&mut s, PERSON, "own.try", json!({})), "no_trial");
    // Nor is it known there where a road ends, before the view has worked that out.
    let e = s.call(PERSON, "own.shape", json!({ "kind": "hill" }));
    assert_eq!(e.unwrap_err().kind, Kind::NotReady);
}

#[test]
fn whose_a_block_is() {
    let mut s = with_a_block();
    let hill = |b: &str| json!({ "kind": "hill", "block": b });
    assert_eq!(
        why(&mut s, PROGRAM, "own.shape", hill("b1")),
        "persons_block"
    );
    let made = ok(&mut s, PROGRAM, "own.new", json!({ "of": "des/0x01" }));
    assert_eq!(made["block"], "b2");
    ok(&mut s, PROGRAM, "own.shape", hill("last"));
    ok(&mut s, PERSON, "own.shape", hill("b2"));
    ok(&mut s, PERSON, "own.shape", hill("b1"));
    // Who undoes what: the person their own last step, and that was in the block that is open.
    assert_eq!(s.block_of_last_step(), Some(1));
    ok(&mut s, PERSON, "edit.undo", json!({}));
    assert_eq!(along(&s), [0; 9]);

    ok(
        &mut s,
        PERSON,
        "own.set",
        json!({ "name": " Small hill ", "block": "b1" }),
    );
    let is = ok(
        &mut s,
        PERSON,
        "own.get",
        json!({ "block": "b1", "names": true }),
    );
    assert_eq!(is["name"], "Small hill");
    ok(&mut s, PERSON, "own.close", json!({}));
    assert_eq!(why(&mut s, PERSON, "own.get", json!({})), "no_block");
    ok(&mut s, PERSON, "own.open", json!({ "block": "b2" }));
    assert_eq!(s.state().building.blocks.open(), Some(2));
    // With the game they are gone.
    s.close_game();
    assert_eq!(s.state().doc.own_blocks().count(), 0);
    assert_eq!(s.state().building.blocks.open(), None);
}

/// With the wheel taken from a car that has gathered speed: it waits there, a restart leads back there, and nothing counts.
#[test]
fn a_drive_can_begin_at_full_speed() {
    let there = |s: &mut Session| {
        for _ in 0..20 {
            s.advance(1.0 / 60.0, made_up::SEEN);
            s.start_jobs();
            while let Some(mut slice) = s.next_slice() {
                slice.go(|| true);
                s.give_back(slice);
            }
        }
    };
    for who in [PERSON, PROGRAM] {
        let mut s = session();
        s.store_finished(true);
        s.open_race(Some(made_up::race()));
        let start = json!({ "run_up_steps": 400 });
        ok(&mut s, who, "drive.start", start);
        there(&mut s);
        let at_first = {
            let w = s.state().drive.wheel().expect("at the wheel");
            assert!(w.is_test() && w.has_begun() && !w.is_running());
            assert_eq!(w.step_now(), 400 - crate::COUNTDOWN);
            assert!(!w.has_been_driven());
            w.drive().state().car
        };
        assert!(at_first.speed > 10 * 4096, "it is fast already");
        if who == PERSON {
            // The next key makes it go on.
            s.press(crate::Buttons::ACCELERATE);
            there(&mut s);
            assert!(s.state().drive.wheel().unwrap().step_now() > 400 - crate::COUNTDOWN);
        }
        ok(&mut s, who, "drive.step", json!({ "steps": 100 }));
        ok(&mut s, who, "drive.restart", json!({}));
        let w = s.state().drive.wheel().unwrap();
        assert_eq!(w.step_now(), 400 - crate::COUNTDOWN);
        assert!(w.drive().state().car == at_first && !w.is_running());
        ok(&mut s, who, "drive.step", json!({ "steps": 10_000 }));
        s.hand_over();
        ok(&mut s, who, "drive.stop", json!({}));
        assert!(s.take_finished().is_empty(), "nothing is stored by itself");
        assert_eq!(s.state().held(), (None, None));
    }
    let mut s = session();
    s.open_race(Some(made_up::race()));
    let both = json!({ "run_up_steps": 5, "place": { "cell": [1, 0, 0] } });
    for wrong in [both, json!({ "run_up_steps": 0 })] {
        assert!(s.call(PERSON, "drive.start", wrong).is_err());
        assert!(!s.state().drive.is_on());
    }
}
