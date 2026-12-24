//! How fast many cars are, without Python:
//! `cargo run --release -p tmds-py --example training_speed -- [track]`, with `TMDS_ROM` for a track of the game.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use tmds_py::cars::{ACTIONS, Asked, Cars, Out, Picked, pool, spread};
use tmds_py::course::MADE_UP;
use tmds_py::kit::{Group, Kit, entry};
use tmds_py::setup::{Setup, Start};
use tmds_sim::{Buttons, CARS_A_THREAD, Events, Worlds, step_batch};

const UPDATES: u32 = 4;

/// Updates a second of all cars together: the best of ten tries, because other programs only ever make it slower.
fn rate(cars: usize, updates: u32, mut once: impl FnMut()) -> f64 {
    let mut tries = [0.0; 10];
    for t in &mut tries {
        let begin = Instant::now();
        let mut n = 0;
        while begin.elapsed() < Duration::from_millis(150) {
            for _ in 0..8 {
                once();
            }
            n += 8;
        }
        *t = f64::from(n * updates) * cars as f64 / begin.elapsed().as_secs_f64();
    }
    tries.into_iter().fold(0.0, f64::max) / 1e6
}

/// Parts with their usual settings.
fn parts(group: Group, names: &[&'static str]) -> Vec<Picked> {
    let usual = |name| {
        let settings = entry(group, name).map_or(&[][..], |e| e.settings);
        settings.iter().map(|s| s.1).collect()
    };
    let part = |name: &&'static str| Picked {
        name: (*name).into(),
        settings: usual(name),
    };
    names.iter().map(part).collect()
}

fn main() -> Result<(), String> {
    let track = std::env::args().nth(1).unwrap_or_else(|| MADE_UP.into());
    let rom = std::env::var_os("TMDS_ROM").map(PathBuf::from);
    // As `tmds/Beginner-v1`.
    let asked = Asked {
        actions: ACTIONS.to_vec(),
        steps: UPDATES,
        vary_s: 3.0,
        look_ahead_s: 7.0,
        distances: 1,
        keep_s: 0.0,
        sees: parts(Group::Sees, &["car", "compass", "lidar"]),
        critic: vec![],
        pays: parts(Group::Pays, &["closer", "finish"]),
        ends: parts(Group::Ends, &["stuck", "time_limit"]),
    };
    let setup = || Setup::new(&track, rom.clone(), &asked, &Start::Countdown);
    let world = setup()?.course.world.clone();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    println!("{track}; millions of updates a second; {cores} threads there are");
    println!(
        "  cars  threads  step_batch  with what is seen and paid, {UPDATES} updates in a decision"
    );
    for cars in [1, 256, 4096] {
        for threads in [1, 8, 16, cores] {
            if cars == 1 && threads > 1 {
                continue;
            }
            // Gas, and a little steering.
            let action = |i: usize, k: usize| ((i * 7 + k / 8) % 3) as i64;
            let mut states = vec![world.start(Buttons::NONE); cars];
            let mut results = vec![Ok(Events::default()); cars];
            let pool = pool(threads)?;
            let mut k = 0;
            let mut held = vec![Buttons::NONE; cars];
            let mut plain = || {
                k += 1;
                for (i, h) in held.iter_mut().enumerate() {
                    *h = ACTIONS[action(i, k / 4) as usize];
                }
                spread(&pool, cars, CARS_A_THREAD, || {
                    step_batch(Worlds::one(&world), &mut states, &held, &mut results);
                });
            };
            for _ in 0..200 {
                plain();
            }
            let steps = rate(cars, 1, plain);

            let mut all = Cars::new(setup()?, cars, threads)?;
            let kit = &all.setup.kit;
            let mut seen = vec![0.0; cars * Kit::width(&kit.sees)];
            let mut paid = vec![0.0; cars * kit.pays.len()];
            let mut ends = vec![0; cars];
            all.reset(&vec![true; cars], &mut seen, &mut [])?;
            let mut actions = vec![0; cars];
            let mut skip = vec![false; cars];
            let mut k = 0;
            let whole = rate(cars, UPDATES, || {
                k += 1;
                for (i, a) in actions.iter_mut().enumerate() {
                    *a = action(i, k);
                }
                let out = Out {
                    seen: &mut seen,
                    critic: &mut [],
                    paid: &mut paid,
                    ends: &mut ends,
                };
                // Nothing in it can fail once the track is there.
                let _ = all.decide(&actions, &skip, out);
                for (s, e) in skip.iter_mut().zip(&ends) {
                    *s = *e != 0;
                }
            });
            println!("{cars:>6} {threads:>8} {steps:>11.2} {whole:>12.2}");
        }
    }
    Ok(())
}
