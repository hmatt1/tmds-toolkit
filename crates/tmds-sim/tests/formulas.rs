//! What people read is what the game reckons: the formula of every case of every rule, read as text and worked out in plain numbers, gives the
//! simulation's result, and goes along with it when one input after the other is changed. In made-up drives and moments here; in the drives of the real
//! game in `tmds-session` (`record_vs_game.rs`).

mod made_up;
mod shown;

use made_up::{SCENES, course, moments, single_steps_seen};
use shown::{NOTHING, Proof, compare_with, worked_out};
use tmds_core::pieces::Environment;
use tmds_sim::record::{Rule, StepRecord};
use tmds_sim::{Buttons, State, World};

fn look(world: &World, before: &State, buttons: Buttons, proof: &mut Proof) {
    let Ok(r) = StepRecord::of(world, before, buttons) else {
        return;
    };
    for e in r.equations(world) {
        proof.check(&e);
        proof.change_inputs(&e);
    }
}

#[test]
fn the_formulas_that_people_read_give_the_games_numbers() {
    let mut proof = Proof::default();
    for e in Environment::ALL {
        let world = course(e);
        for scene in SCENES {
            moments(&world, scene, |s, b| look(&world, s, b, &mut proof));
        }
        single_steps_seen(&world, 7, 4000, |s, b| look(&world, s, b, &mut proof));
    }
    // No car of the game steers by a spring.
    let mut world = course(Environment::Rally);
    let car = world.car.modified(|c| {
        c.params.use_spring_steering = true;
        c.params.numbers.steer_spring = 90 << 12;
        c.params.numbers.steer_friction = 12 << 12;
    });
    world.car = std::sync::Arc::new(car.unwrap());
    single_steps_seen(&world, 3, 500, |s, b| look(&world, s, b, &mut proof));

    proof.print();
    assert!(proof.wrong.is_empty(), "{}", proof.wrong.join("\n"));
    // The game reckons with these cases, but where nothing changes the record has no equation. A changed input leads to each of them.
    let never: Vec<Rule> = proof.never().iter().map(|at| at.0).collect();
    let stays = [
        Rule::OtherDirection,
        Rule::DirectionHoldTime,
        Rule::Torque,
        Rule::NextGear,
        Rule::LostGrip,
        Rule::SlideBoost,
    ];
    assert_eq!(never, stays);
    assert!(proof.never().iter().all(|at| proof.reached.contains(at)));
    // The made-up cars steer the same without the accelerator, their wheels are at the height of their middle, and the spring of a wheel in the air is
    // always at its end. The first two are otherwise in the game's cars.
    let idle = [
        (Rule::SpeedFraction, "accelerator"),
        (Rule::SpringPressed, "radius"),
        (Rule::SpringTurning, "up"),
    ];
    assert_eq!(proof.idle(), idle);
    assert_eq!(proof.always_zero(), NOTHING);
    // The drag of one step is hardly more than the rounding.
    assert!(proof.blunt(0.02).iter().all(|at| at.0 == Rule::Drag));
}

/// Formulas that were shown once and left something out. The reader has to notice.
#[test]
fn a_formula_that_leaves_something_out_is_found() {
    let mut found = [0; 3];
    let mut look = |world: &World, s: &State, b: Buttons| {
        let Ok(r) = StepRecord::of(world, s, b) else {
            return;
        };
        for e in r.equations(world) {
            let (i, text) = match e.rule {
                Rule::Lean if e.formula().contains("0.9") => (0, e.formula().replace(" × 0.9", "")),
                Rule::CornerTurn => (1, e.formula().replace("−{lever}", "{lever}")),
                Rule::SlideBoost => (2, e.formula().replace(" × (1 − |{steering}|)", "")),
                _ => continue,
            };
            assert_ne!(text, e.formula());
            let is_off = |text: &str| {
                let v = worked_out(text, &e).ok()?;
                let (off, may, _) = compare_with(&v, e.result).unwrap()?;
                Some(off > may)
            };
            assert_ne!(is_off(e.formula()), Some(true));
            found[i] += usize::from(is_off(&text) == Some(true));
        }
    };
    for e in Environment::ALL {
        let world = course(e);
        single_steps_seen(&world, 7, 1000, |s, b| look(&world, s, b));
    }
    assert!(found.iter().all(|n| *n > 20), "{found:?}");
}
