//! How fast many cars are, without Python:
//! `cargo run --release -p tmds-py --example training_speed -- [track]`, with `TMDS_ROM` for a track of the game.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tmds_py::cars::{ACTIONS, Cars, Out, Task, pool, spread};
use tmds_py::course::{Course, LineFrom, MADE_UP};
use tmds_py::observe::OBSERVATION;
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

fn main() -> Result<(), String> {
    let track = std::env::args().nth(1).unwrap_or_else(|| MADE_UP.into());
    let rom = std::env::var_os("TMDS_ROM").and_then(|p| std::fs::read(p).ok());
    let course = Arc::new(Course::load(&track, rom.as_deref(), &LineFrom::Medal(2))?);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    println!("{track}; millions of updates a second; {cores} threads there are");
    println!(
        "  cars  threads  step_batch  with observation and reward, {UPDATES} updates in a decision"
    );
    for cars in [1, 256, 4096] {
        for threads in [1, 8, 16, cores] {
            if cars == 1 && threads > 1 {
                continue;
            }
            // Gas, and a little steering.
            let action = |i: usize, k: usize| ((i * 7 + k / 8) % 3) as i64;
            let mut states = vec![course.world.start(Buttons::NONE); cars];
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
                    step_batch(Worlds::one(&course.world), &mut states, &held, &mut results);
                });
            };
            for _ in 0..200 {
                plain();
            }
            let steps = rate(cars, 1, plain);

            let task = Task {
                actions: ACTIONS.to_vec(),
                updates: UPDATES,
                time_limit_s: course.seconds * 2.5 + 10.0,
                stuck_s: 5.0,
                lost_m: 40.0,
                reward_per_m: 0.1,
                reward_finish: 10.0,
                random_start: 50,
            };
            let mut all = Cars::new(Arc::clone(&course), cars, task, threads)?;
            let mut observations = vec![0.0; cars * OBSERVATION];
            let (mut rewards, mut ends) = (vec![0.0; cars], vec![0; cars]);
            all.reset(&vec![true; cars], &mut observations);
            let mut actions = vec![0; cars];
            let mut skip = vec![false; cars];
            let mut k = 0;
            let whole = rate(cars, UPDATES, || {
                k += 1;
                for (i, a) in actions.iter_mut().enumerate() {
                    *a = action(i, k);
                }
                let out = Out {
                    observations: &mut observations,
                    rewards: &mut rewards,
                    ends: &mut ends,
                };
                all.decide(&actions, &skip, out);
                for (s, e) in skip.iter_mut().zip(&ends) {
                    *s = *e != 0;
                }
            });
            println!("{cars:>6} {threads:>8} {steps:>11.2} {whole:>12.2}");
        }
    }
    Ok(())
}
