//! What the sentences say is what the step was, case by case, on states made for it.

use tmds_core::hzc::SurfaceType;
use tmds_sim::math::ONE;
use tmds_sim::record::{Phase, StepRecord};
use tmds_sim::{Buttons, State, World, step};

use super::*;
use crate::made_up;

const GRASS: i32 = SurfaceType::Grass as i32;
const TRAP: i32 = SurfaceType::SpeedTrap as i32;

/// A car on the road at some speed, with the gas held.
fn on_the_road() -> (World, State) {
    let world = made_up::ground();
    let mut s = world.start(Buttons::NONE);
    for _ in 0..400 {
        step(&world, &mut s, Buttons::ACCELERATE, &mut ()).expect("drives");
    }
    assert!(s.car.on_ground && s.car.speed > 10 * ONE);
    (world, s)
}

fn record(world: &World, s: &State, b: Buttons) -> StepRecord {
    StepRecord::of(world, s, b).expect("a step")
}

fn said(world: &World, s: &State, b: Buttons) -> String {
    let seen = Seen {
        who: Who::Driver,
        step: 0,
        known: Known::Exact(Box::new(record(world, s, b))),
        world: None,
    };
    sentences(&seen).join(" ")
}

/// The road's state, changed.
fn with(change: impl FnOnce(&mut tmds_sim::CarState)) -> String {
    let (world, mut s) = on_the_road();
    change(&mut s.car);
    said(&world, &s, Buttons::NONE)
}

#[track_caller]
fn has(text: &str, part: &str) {
    assert!(text.contains(part), "{part:?} is not in {text:?}");
}

#[test]
fn the_engine_is_told_as_it_is() {
    has(&with(|_| {}), "The engine pulls in gear ");
    has(
        &with(|c| c.accelerator = 0),
        "The car rolls without gas, and the engine slows it a little.",
    );
    let both = with(|c| c.brake = ONE);
    has(&both, "Both pedals are held: the engine does not pull");
    assert!(!both.contains("without gas"), "{both}");
    let brakes = with(|c| (c.accelerator, c.brake) = (0, ONE));
    has(&brakes, "The brakes slow the car.");
    // Much too fast for its gear.
    let over = with(|c| {
        c.gear = 1;
        c.velocity = c.body.forward.map(|v| v * 60);
    });
    has(
        &over,
        "The engine turns too fast for gear 1, and slows the car.",
    );
    assert!(!over.contains("pulls"), "{over}");
    // Backwards the same words mean the same.
    let (world, s) = on_the_road();
    let reverse = |speed: i32, brake: i32| {
        let mut s = s;
        let c = &mut s.car;
        (c.gear, c.accelerator, c.brake) = (-1, 0, brake);
        c.velocity = c.body.forward.map(|v| v * -speed);
        c.speed = speed * ONE;
        let r = record(&world, &s, Buttons::NONE);
        let lines = [Phase::Engine, Phase::Push]
            .map(|p| phase_line(&r, p))
            .join(" ");
        (said(&world, &s, Buttons::NONE), lines)
    };
    let (text, lines) = reverse(3, ONE);
    has(&text, "The engine pulls in reverse gear.");
    has(&lines, "strong enough for ");
    has(&lines, "It pushes the car backwards.");
    assert!(
        !lines.contains("too fast") && !lines.contains("holds"),
        "{lines}"
    );
    let (text, lines) = reverse(60, ONE);
    has(
        &text,
        "The engine turns too fast for reverse gear, and slows the car.",
    );
    has(&lines, "too fast, so it brakes");
    has(&lines, "The engine holds the car back.");
    has(&reverse(3, 0).0, "The car rolls without gas");
    has(
        &with(|c| c.shift_pause = ONE / 4),
        "The gearbox has just changed up",
    );
    // In the pause without the accelerator it is no pause of the engine's.
    has(
        &with(|c| (c.shift_pause, c.accelerator) = (ONE / 4, 0)),
        "rolls without gas",
    );
}

#[test]
fn a_speed_trap_is_told_as_it_is() {
    let trap = |factor: i32, kept: i32| {
        with(|c| {
            c.wheels.iter_mut().for_each(|w| w.surface = TRAP);
            (c.on_trap, c.pull_factor, c.kept_drive) = (true, factor, kept);
        })
    };
    has(&trap(ONE, ONE), "The engine pulls in gear ");
    let gone = trap(20, ONE);
    has(&gone, "The speed trap has taken all of the engine's pull.");
    assert!(!gone.contains("The engine pulls"), "{gone}");
    has(
        &trap(ONE, 0),
        "The speed trap keeps the gas as it was when the car came onto it, and there was none.",
    );
}

#[test]
fn the_grip_that_braking_took_is_told_as_it_is() {
    let slide = |lost: i32, brake: i32, wanted: i32| {
        with(|c| {
            for k in 0..3 {
                c.velocity[k] += c.body.left[k] * 20;
            }
            (c.lost_grip, c.brake, c.wanted_steering) = (lost, brake, wanted);
        })
    };
    let half = ONE / 2;
    has(
        &slide(half, 0, 0),
        "Braking in the turn before still costs 4",
    );
    has(&slide(half, 0, 0), "% of the grip; it is coming back.");
    has(
        &slide(half, ONE, ONE),
        "% of the grip, and more with every step.",
    );
    let least = slide(20, 0, 0);
    has(&least, "The car slides sideways");
    assert!(!least.contains('%'), "not 0 %: {least}");
}

#[test]
fn the_front_wheels_are_told_as_they_are() {
    let wheels = |is: i32, wanted: i32, backwards: bool| {
        with(|c| {
            (c.steering, c.wanted_steering) = (is, wanted);
            if backwards {
                (c.velocity, c.gear) = (c.body.forward.map(|v| v * -8), -1);
            }
        })
    };
    has(
        &wheels(ONE / 2, ONE, false),
        "The front wheels turn it to the left, and the grip is enough for it.",
    );
    has(
        &wheels(ONE / 2, -ONE, false),
        "The front wheels still point left and turn it that way; they are on their way to the right.",
    );
    has(
        &wheels(-ONE / 2, 0, false),
        "still point right and turn it that way; they are on their way back to straight ahead.",
    );
    has(
        &wheels(ONE / 2, ONE, true),
        "The front wheels point left, which backwards turns the car to the right.",
    );
}

#[test]
fn what_acts_is_told_as_it_is() {
    let (world, s) = on_the_road();
    let line = |s: &State, b: Buttons| phase_line(&record(&world, s, b), Phase::Input);
    has(
        &line(&s, Buttons::NONE),
        "Accelerator: that acts in this step.",
    );
    let mut free = s;
    free.car.accelerator = 0;
    has(
        &line(&free, Buttons::ACCELERATE),
        "Nothing: that acts in this step.",
    );
    // X or Y.
    has(
        &line(&s, Buttons::RESTART),
        "The car has just been put back, so nothing acts yet.",
    );
    // Before the start and after the finish the pedals do nothing, but the wheels turn.
    let mut early = world.start(Buttons::NONE);
    step(&world, &mut early, Buttons::LEFT, &mut ()).expect("counts down");
    has(
        &line(&early, Buttons::ACCELERATE),
        "The countdown is running: the pedals do nothing yet. The front wheels turn: steering left.",
    );
    let mut done = s;
    (done.race.finish_time, done.car.accelerator) = (30 * ONE, 0);
    has(
        &line(&done, Buttons::ACCELERATE),
        "The race is over: the pedals do nothing any more.",
    );
    // In a long jump the buttons act at once.
    let mut high = s;
    high.car.body.position[1] += 30 * ONE;
    high.car.on_ground = false;
    high.car.steps_in_air = 20;
    high.car.wheels.iter_mut().for_each(|w| w.touches = false);
    let jump = line(&high, Buttons::LEFT | Buttons::BRAKE);
    has(
        &jump,
        "Brake, left. In a long jump what is held in this very step acts at once.",
    );
}

#[test]
fn the_surface_is_told_as_it_is() {
    let (world, s) = on_the_road();
    let line = |s: &State| phase_line(&record(&world, s, Buttons::NONE), Phase::Surface);
    has(
        &line(&s),
        "4 wheels touch the ground. Grip, drag and steering are those of ",
    );
    // One wheel on grass, three over nothing: the game takes those for tarmac.
    let mut edge = s;
    for (i, w) in edge.car.wheels.iter_mut().enumerate() {
        (w.touches, w.surface) = (i == 0, if i == 0 { GRASS } else { 0 });
    }
    assert_eq!(
        line(&edge),
        "1 wheel touches the ground. Grip, drag and steering are those of tarmac, which the game takes for wheels with nothing below them."
    );
    edge.car.wheels.iter_mut().for_each(|w| w.touches = false);
    assert_eq!(line(&edge), "No wheel touches the ground.");
}

/// What acts at once and what waits.
#[test]
fn a_crash_is_told_as_it_is() {
    let world = made_up::ground();
    let mut s = world.start(Buttons::NONE);
    let (mut crashes, mut shares) = (0, 0);
    for i in 0..900 {
        let b = if i < 260 {
            Buttons::ACCELERATE
        } else {
            Buttons::ACCELERATE | Buttons::LEFT
        };
        let r = record(&world, &s, b);
        let line = phase_line(&r, Phase::Contacts);
        assert_eq!(
            line.contains("The crash acts at once."),
            !r.corners.is_empty(),
            "{line}"
        );
        has(&line, "Engine, grip and surface go by it in the next step.");
        let pushes = r.suspension.spring_force.iter().any(|f| *f != [0; 3]);
        assert!(!pushes || line.contains("The springs push where the wheels are now."));
        if !r.corners.is_empty() {
            crashes += 1;
            let text = said(&world, &s, b);
            has(&text, "straight into it at ");
            // What the rule of 6.5 % took is told as a part of the loss, and never as more than all of it.
            if let Some((_, rest)) = text.split_once("About ") {
                let part: f64 = rest.split(' ').next().unwrap().parse().unwrap();
                let speed = |p| to_kmh(length(r.car_after(p).velocity));
                let lost = speed(Phase::Air).round() - speed(Phase::Contacts).round();
                assert!(part >= 5.0 && part <= lost, "{part} of {lost}: {text}");
                shares += 1;
            }
            let now = to_kmh(length(r.after.car.velocity));
            let shown = tmds_sim::math::kmh(r.shown_speed);
            if (f64::from(shown) - now).abs() > 5.0 {
                has(
                    &text,
                    &format!("The display shows how far it came in this step: {shown}."),
                );
            }
            has(
                &phase_line(&r, Phase::Result),
                &format!("before the hit. Now it goes at {now:.0} km/h."),
            );
        }
        step(&world, &mut s, b, &mut ()).expect("drives");
    }
    assert!(crashes > 3 && shares > 0, "{crashes} {shares}");
}

fn to_kmh(speed: i32) -> f64 {
    tmds_sim::math::to_f64(speed) * 3.6
}

/// Of a recording that has ended nothing is made up, and which pieces it was near is worked out once.
#[test]
fn a_medal_that_has_ended_is_no_standing_car() {
    let mut s = crate::Session::default();
    s.open_race(Some(made_up::race()));
    let gold = Who::Ghost(tmds_core::ghosts::Medal::Gold.into());
    let look = |s: &crate::Session, step: i64| {
        let seen = s.state().look_into_step(gold, Some(step)).expect("a step");
        let Known::Estimated(e) = seen.known.clone() else {
            panic!("a medal has no buttons");
        };
        (*e, sentences(&seen).join(" "))
    };
    let (there, text) = look(&s, 200);
    assert!(there.kmh() > Some(20) && !there.has_ended && !text.contains("ended"));
    // From the first record to that one, once.
    let kept = s.state().kept_near.kept();
    assert_eq!(kept, 200 / KEPT_EVERY + 1);
    let near: Vec<_> = (100..=200).map(|r| look(&s, r).0.near).collect();
    assert_eq!(s.state().kept_near.kept(), kept);
    // The same as without anything kept.
    s.state_mut().kept_near = KeptNear::default();
    assert_eq!(look(&s, 137).0.near, near[37]);
    let (after, text) = look(&s, 5000);
    assert_eq!(
        (after.velocity, after.kmh(), after.side_speed()),
        (None, None, None)
    );
    assert!(after.has_ended);
    has(&text, "The recording has ended.");
    let params =
        serde_json::json!({ "ghost": "gold", "at": { "of": { "ghost": "gold", "step": 5000 } } });
    let is = s
        .call(crate::Caller::Person, "physics.get_step", params)
        .expect("a step");
    assert!(is["kmh"].is_null() && is["has_ended"] == true, "{is}");
    assert_eq!(look(&s, -20).0.kmh(), Some(0), "before the start it stands");
}

/// The numbers under a formula, worked out as they are written, give the result that is shown behind them.
#[test]
fn the_numbers_that_are_shown_give_the_result() {
    let (world, mut s) = on_the_road();
    let mut proof = [0; 2];
    for i in 0..300 {
        let b = match i / 60 {
            1 => Buttons::ACCELERATE | Buttons::LEFT,
            2 => Buttons::BRAKE | Buttons::RIGHT,
            _ => Buttons::ACCELERATE,
        };
        let r = record(&world, &s, b);
        for e in r.equations(&world) {
            let text = text_of(&e);
            assert!(
                !text.why.contains('{') && !text.numbers.contains("−−"),
                "{text:?}"
            );
            if matches!(e.result, tmds_sim::record::Value::Flag(_))
                || text.numbers.contains("most common")
            {
                continue;
            }
            match shown::with_rounded_numbers(&text.numbers, &e) {
                Ok(v) => {
                    let (off, may, _) = shown::compare_with(&v, e.result)
                        .expect("the same kind")
                        .expect("a number");
                    assert!(off <= may, "off by {off}, not within {may}: {text:?}");
                    proof[0] += 1;
                }
                Err(shown::Problem::Undefined) => proof[1] += 1,
                Err(e) => panic!("{e:?}: {text:?}"),
            }
        }
        step(&world, &mut s, b, &mut ()).expect("drives");
    }
    assert!(proof[0] > 10_000 && proof[1] < proof[0] / 20, "{proof:?}");
}
