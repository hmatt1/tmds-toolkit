//! A step's record tells the truth: it ends where the step ends, each equation gives the simulation's own number again from its inputs alone, and
//! together they lead to the whole car. In made-up drives and moments here; in the drives of the real game in `tmds-session`
//! (`record_vs_game.rs`).

mod made_up;

use std::collections::BTreeSet;

use made_up::{SCENES, course, moments, single_steps_seen};
use tmds_core::pieces::Environment;
use tmds_sim::record::{Phase, Rule, Source, StepRecord};
use tmds_sim::{Buttons, State, World, step};

/// Everything that has to hold for any step. The rules that were at work go into `seen`.
fn check(world: &World, before: &State, buttons: Buttons, seen: &mut BTreeSet<Rule>) {
    let mut after = *before;
    let plain = step(world, &mut after, buttons, &mut ());
    let record = StepRecord::of(world, before, buttons);
    let r = match (plain, record) {
        (Ok(events), Ok(r)) => {
            assert_eq!(r.events, events);
            r
        }
        (plain, record) => {
            assert_eq!(plain.err(), record.err());
            return;
        }
    };
    assert_eq!(r.after, after);
    assert_eq!(*r.car_after(Phase::Result), after.car);
    let all = r.equations(world);
    let mut phase = Phase::Input;
    for (i, e) in all.iter().enumerate() {
        assert_eq!(e.recompute(), e.result, "{e:#?}\n{buttons:?} {before:#?}");
        assert!(e.rule.phase() >= phase, "{:?} comes too late", e.rule);
        phase = e.rule.phase();
        for input in &e.inputs {
            if let Source::Equation(from) = input.from {
                assert!(from < i);
                assert_eq!(all[from].result, input.value, "{e:#?}");
            }
        }
        for name in e.formula().split('{').skip(1) {
            let name = name.split('}').next().unwrap();
            let is_there = e.inputs.iter().any(|i| i.name == name);
            // Without a hit after a jump there may be nothing to add up.
            assert!(is_there, "{:?}: {name} is missing", e.rule);
        }
        seen.insert(e.rule);
    }
    assert_eq!(r.unexplained(world), [], "{buttons:?} {before:#?}");
}

#[test]
fn every_equation_of_the_made_up_drives_gives_the_games_number() {
    let mut seen = BTreeSet::new();
    for e in Environment::ALL {
        let world = course(e);
        for scene in SCENES {
            moments(&world, scene, |s, b| check(&world, s, b, &mut seen));
        }
    }
    assert!(seen.len() > 80, "{} rules", seen.len());
}

/// Moments often exactly at a limit of the rules.
#[test]
fn every_equation_of_the_made_up_moments_gives_the_games_number() {
    let mut seen = BTreeSet::new();
    for e in Environment::ALL {
        let world = course(e);
        single_steps_seen(&world, 7, 4000, |s, b| check(&world, s, b, &mut seen));
    }
    // Spring steering is a switch that no car of the game has on; it has its own test.
    let missing: Vec<_> = Rule::ALL.iter().filter(|r| !seen.contains(r)).collect();
    assert_eq!(
        missing,
        [&Rule::SteeringSpringSpeed, &Rule::SpringSteering],
        "never at work"
    );
}

#[test]
fn spring_steering_too() {
    let mut world = course(Environment::Rally);
    let car = world.car.modified(|c| {
        c.params.use_spring_steering = true;
        c.params.numbers.steer_spring = 90 << 12;
        c.params.numbers.steer_friction = 12 << 12;
    });
    world.car = std::sync::Arc::new(car.unwrap());
    let mut seen = BTreeSet::new();
    single_steps_seen(&world, 3, 500, |s, b| check(&world, s, b, &mut seen));
    assert!(seen.contains(&Rule::SpringSteering) && !seen.contains(&Rule::Steering));
}

/// X and Y put the car back within the update. What is explained is the step after that, not the 16 in which the car settles.
#[test]
fn a_step_with_a_reset_begins_at_the_new_place() {
    let world = course(Environment::Stadium);
    let mut seen = BTreeSet::new();
    let mut s = world.start(Buttons::NONE);
    for i in 0..400 {
        let b = if i == 300 {
            Buttons::RESTART
        } else {
            Buttons::ACCELERATE
        };
        check(&world, &s, b, &mut seen);
        if i == 300 {
            let r = StepRecord::of(&world, &s, b).unwrap();
            assert_ne!(r.start.car.body, r.before.car.body);
            assert_eq!(r.rays.len(), 8, "of one step only");
        }
        step(&world, &mut s, b, &mut ()).unwrap();
    }
}
