//! The lab on made-up drives.

use serde_json::{Value as Json, json};
use tmds_sim::math::{sub, to_f64};
use tmds_sim::record::Phase;

use super::*;
use crate::made_up::{self, finish_jobs};
use crate::{Caller, Session};

const ME: Caller = Caller::Connection(1);

fn call(s: &mut Session, name: &str, params: Json) -> Json {
    let r = s.call(ME, name, params);
    r.unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// At the wheel for so many steps, with gas and some steering.
fn driving(steps: i32) -> Session {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    call(&mut s, "drive.start", json!({}));
    finish_jobs(&mut s);
    call(&mut s, "drive.hold", json!({ "accelerate": true }));
    call(&mut s, "drive.step", json!({ "steps": steps.min(260) }));
    call(&mut s, "drive.hold", json!({ "left": true }));
    call(
        &mut s,
        "drive.step",
        json!({ "steps": (steps - 260).max(0) }),
    );
    s
}

/// The same as a ghost with buttons that were tried.
fn a_ghost(steps: i32) -> Session {
    let mut s = driving(steps);
    call(&mut s, "drive.stop", json!({ "keep": true }));
    finish_jobs(&mut s);
    call(&mut s, "ghosts.follow", json!({ "ghost": "g1" }));
    s
}

#[test]
fn a_ghost_with_buttons_is_explained_as_whoever_drove_it() {
    let s = driving(420);
    let wheel = s.state().look_into().expect("a step");
    assert_eq!((wheel.who, wheel.step), (Who::Driver, 420 - 181));
    let drive = s.state().drive.wheel().expect("somebody drives");
    let there = drive.drive().state().car;
    let r = wheel.record().expect("exact");
    assert_eq!(r.after.car, there);

    let mut g = a_ghost(420);
    for step in [200, 30, 199, 201, 0, -100] {
        // Forward and back, from one drive that is kept.
        let who = Who::Ghost(GhostKey::Number(1));
        let ghost = g.state().look_into_step(who, Some(step)).expect("a step");
        let wheel = s
            .state()
            .look_into_step(Who::Driver, Some(step))
            .expect("a step");
        let (a, b) = (ghost.record().unwrap(), wheel.record().unwrap());
        assert_eq!((a.after, a.start), (b.after, b.start), "{step}");
        // What the picture shows then.
        if step >= 0 {
            call(&mut g, "playback.seek", json!({ "at": { "step": step } }));
            let shown = g.state().focus_position().expect("a car");
            let place = a.after.race.shown.position.map(|v| to_f64(v) as f32);
            for k in 0..3 {
                assert!(
                    (shown[k] - place[k]).abs() < 0.02,
                    "{step}: {shown:?} {place:?}"
                );
            }
        }
    }
    // Before the first step nothing has happened, and after the last one nothing any more.
    let at = |step| {
        let who = Who::Ghost(GhostKey::Number(1));
        g.state().look_into_step(who, Some(step)).err()
    };
    assert_eq!(at(-181).expect("nothing").kind, Kind::NotNow);
    assert_eq!(at(5000).expect("nothing").kind, Kind::NotFound);
}

/// A medal: its place is known, its wheels are felt, and nothing else is claimed.
#[test]
fn of_a_ghost_without_buttons_only_little_is_known() {
    let mut s = Session::default();
    let mut race = made_up::race();
    race.grounds[0] = Ground::Unknown;
    s.open_race(Some(race));
    call(&mut s, "playback.seek", json!({ "at": { "step": 100 } }));
    let before = call(&mut s, "physics.get_step", json!({}));
    assert_eq!(before["how"], "estimated");
    assert_eq!(before["why"], "medal");
    assert_eq!(before["wheels"], json!([]), "the track is not read");
    // The open lab has it read.
    call(&mut s, "physics.open", json!({}));
    assert!(s.has_work());
    finish_jobs(&mut s);
    let r = call(&mut s, "physics.get_step", json!({}));
    assert_eq!(r["wheels"].as_array().expect("wheels").len(), 4);
    for unknown in [
        "gear",
        "rpm",
        "grip",
        "forces",
        "crash",
        "accelerator",
        "brake",
    ] {
        assert!(r[unknown].is_null(), "{unknown}");
    }
    // It goes round with 0.5 u a step, which is 30 u/s, and looks where it goes.
    assert!((r["forward_speed_m_per_s"].as_f64().unwrap() - 30.0).abs() < 0.3);
    assert!(r["side_speed_m_per_s"].as_f64().unwrap().abs() < 0.6);
    let e = call(&mut s, "physics.explain", json!({}));
    assert_eq!(e["stages"], json!([]));
    let all = e["sentences"].as_array().expect("sentences");
    assert!(all[1].as_str().unwrap().contains("unknown"), "{all:?}");
}

/// Every wheel of a recording that stands where a real drive was is felt as that drive felt it.
#[test]
fn what_is_estimated_is_near_what_was() {
    let s = driving(420);
    let r = s.state().look_into().expect("a step");
    let (r, world) = (r.record().unwrap(), r.world.clone().unwrap());
    let felt = feel(&world, &r.near, &r.car_after(Phase::Contacts).body);
    for (ours, game) in felt.iter().zip(&r.rays) {
        assert_eq!(ours.ray, game.ray);
        assert_eq!(ours.hit, game.hit);
    }
    assert_eq!(felt.len(), 4);
}

#[test]
fn stages_go_through_steps_and_come_back() {
    let mut s = a_ghost(420);
    call(&mut s, "playback.seek", json!({ "at": { "step": 100 } }));
    assert_eq!(s.state().lab_phase(), None);
    let step = |s: &mut Session, n: i32| {
        let r = call(s, "physics.step_stages", json!({ "stages": n }));
        let phase = s.state().lab_phase().map(Phase::name);
        assert_eq!(r["stage"], json!(phase));
        (r["step"].as_f64().unwrap() as i64, phase.unwrap())
    };
    assert_eq!(step(&mut s, 0), (100, "result"));
    assert_eq!(step(&mut s, 1), (101, "input"));
    assert_eq!(step(&mut s, 4), (101, "grip"));
    assert_eq!(step(&mut s, -5), (100, "result"));
    assert_eq!(step(&mut s, -1), (100, "springs"));
    assert_eq!(step(&mut s, 21), (102, "result"));
    // The end stops it.
    assert_eq!(step(&mut s, 90_000).1, "result");
    assert_eq!(step(&mut s, -90_000), (0, "input"));
    // Every other way of moving looks at whole steps again.
    call(&mut s, "playback.step", json!({ "steps": 1 }));
    assert_eq!(s.state().lab_phase(), None);
    step(&mut s, -3);
    call(&mut s, "playback.step", json!({ "steps": 0 }));
    assert_eq!(s.state().lab_phase(), None);
    // While it plays, too.
    step(&mut s, -3);
    call(&mut s, "playback.play", json!({}));
    assert_eq!(s.state().lab_phase(), None);
}

/// The steps of one's own drive have stages, too; what is beyond its end nobody has driven (`look_tests.rs`).
#[test]
fn whoever_drives_has_stages_too() {
    let mut s = driving(300);
    let shown = |s: &Session| s.state().drive.wheel().expect("drives").step_shown();
    let was = shown(&s);
    let r = call(&mut s, "physics.step_stages", json!({ "stages": 3 }));
    assert_eq!((r["stage"].clone(), shown(&s)), (json!("result"), was));
    let r = call(&mut s, "physics.step_stages", json!({ "stages": -11 }));
    assert_eq!((r["stage"].clone(), shown(&s)), (json!("springs"), was - 1));
    // Nobody else moves it.
    let e = s.call(
        Caller::Person,
        "physics.step_stages",
        json!({ "stages": 1 }),
    );
    assert_eq!(e.expect_err("not theirs").kind, Kind::Busy);
}

/// All arrows together are what the step did to the velocity, but for the rounding of each.
#[test]
fn the_arrows_add_up() {
    let s = driving(420);
    for step in 0..230 {
        let seen = s.state().look_into_step(Who::Driver, Some(step)).unwrap();
        let r = seen.record().unwrap();
        let sum = forces(r, None).iter().fold([0.0; 3], |sum, p| {
            [0, 1, 2].map(|k| sum[k] + p.acceleration[k])
        });
        let whole = sub(r.after.car.velocity, r.car_before().velocity);
        for k in 0..3 {
            let off = (sum[k] - words::acceleration(whole[k])).abs();
            assert!(off < 0.05, "{step}: {sum:?}, {whole:?}");
        }
    }
}

/// The sentences are about what happened, and only then.
#[test]
fn sentences_fit_their_step() {
    let s = driving(900);
    let end = s.state().drive.wheel().unwrap().step_now();
    let mut found = [0; 5];
    for step in -180..=end {
        let seen = s.state().look_into_step(Who::Driver, Some(step)).unwrap();
        let r = seen.record().unwrap();
        let all = sentences(&seen);
        assert!((1..=4).contains(&all.len()), "{step}: {all:?}");
        let has = |what: &str| all.iter().any(|t| t.starts_with(what));
        let f = r.friction;
        let slides = f.is_some_and(|f| f.side_speed.abs() > f.side_limit);
        // The first four win, and a slide is among them unless more has happened.
        if has("The car slides") {
            assert!(slides, "{step}");
        }
        assert_eq!(
            has("The car hits something"),
            !r.corners.is_empty(),
            "{step}"
        );
        for (n, what) in [
            "The countdown is still",
            "Go!",
            "The engine pulls",
            "The car hits something",
            "The last wheel leaves",
        ]
        .into_iter()
        .enumerate()
        {
            found[n] += i32::from(has(what));
        }
        for text in Phase::ALL.map(|p| phase_line(r, p)) {
            assert!(text.ends_with('.'), "{step}: {text}");
            assert!(!text.contains("NaN") && !text.contains("newton"), "{text}");
        }
        for e in r.equations(seen.world.as_ref().unwrap()) {
            let t = text_of(&e);
            for one in [&t.title, &t.formula, &t.numbers, &t.result] {
                assert!(!one.is_empty() && !one.contains('{'), "{t:?}");
            }
        }
    }
    assert!(found.iter().all(|n| *n > 0), "{found:?}");
    assert_eq!(found[1], 1);
    // The speed that is told is the one on the display.
    let last = s.state().look_into().unwrap();
    let r = last.record().unwrap();
    let line = phase_line(r, Phase::Result);
    let kmh = tmds_sim::math::kmh(r.shown_speed);
    assert!(line.starts_with(&format!("{kmh} km/h")), "{line}");
}

#[test]
fn overlays_are_kept_and_put_back() {
    let mut s = Session::default();
    s.open_race(Some(made_up::race()));
    call(
        &mut s,
        "physics.set_overlays",
        json!({ "collision": true, "forces": false, "hit_lines": true }),
    );
    call(&mut s, "physics.open", json!({}));
    s.close_game();
    let lab = s.state().stage.lab;
    assert!(lab.overlays.collision && !lab.overlays.forces && lab.overlays.hit_lines);
    call(
        &mut s,
        "physics.set_overlays",
        json!({ "collision": null, "forces": null, "hit_lines": null }),
    );
    assert_eq!(s.state().stage.lab.overlays, Overlays::default());
    assert_eq!(
        s.call(ME, "physics.open", json!({}))
            .expect_err("no track")
            .kind,
        Kind::NotNow
    );
    assert_eq!(
        s.call(ME, "physics.explain", json!({ "stage": "nose" }))
            .expect_err("none")
            .kind,
        Kind::Invalid
    );
}

/// A run is explained with the buttons it has now, and a ghost with an offset by its own steps.
#[test]
fn runs_and_offsets_are_followed() {
    let mut s = a_ghost(420);
    call(
        &mut s,
        "ghosts.set",
        json!({ "ghosts": "g1", "offset_steps": 30 }),
    );
    call(&mut s, "playback.seek", json!({ "at": { "step": 100 } }));
    let own = call(&mut s, "physics.get_step", json!({}));
    assert_eq!(
        (own["ghost"].clone(), own["step"].clone()),
        (json!("g1"), json!(70))
    );
    let same = json!({ "at": { "of": { "ghost": "g1", "step": 70 } } });
    assert_eq!(call(&mut s, "physics.get_step", same), own);
    call(&mut s, "runs.add", json!({ "of": "g1" }));
    finish_jobs(&mut s);
    let run = |s: &mut Session| {
        let at = json!({ "of": { "ghost": "g2", "step": 70 } });
        call(s, "physics.get_step", json!({ "ghost": "g2", "at": at }))
    };
    let before = run(&mut s);
    assert_eq!(before["position_m"], own["position_m"]);
    assert_eq!(before["accelerator"], true);
    let none = json!({ "run": "g2", "from_step": 40, "to_step": 100, "presses": [] });
    call(&mut s, "runs.set_presses", none);
    finish_jobs(&mut s);
    let after = run(&mut s);
    assert_eq!(after["accelerator"], false);
    assert_ne!(after["position_m"], before["position_m"]);
}
