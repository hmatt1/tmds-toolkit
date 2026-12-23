//! How often a sixth near piece ends a drive (`docs/formats/collision.md` 3.4), counted with `tmds-sim` alone: it needs the ROM, but no
//! decompilation. The numbers are published in that document.
//!
//! `TMDS_SIM_DRIVES`: drives per race and driver, 100 when it is not set.

mod common;
#[path = "common/sim.rs"]
mod sim;

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use sim::*;
use tmds_sim::{Buttons, Stop, step};

/// A drive ends after 90 seconds, at its end, or at a sixth piece.
const UPDATES: u32 = 5400;

#[derive(Default, Clone, Copy)]
struct Tally {
    drives: u64,
    updates: u64,
    finished: u64,
    sixth: u64,
}

fn drive(course: &Course, line: &[[i32; 3]], careful: bool, seed: u64, t: &mut Tally) {
    let mut driver = Driver::new(seed, if careful { line.to_vec() } else { Vec::new() });
    driver.wild_one_in = 40;
    driver.respawn_one_in = if careful { 0 } else { 1500 };
    let mut s = course.world.start(Buttons::NONE);
    t.drives += 1;
    for _ in 0..UPDATES {
        let b = Buttons::from_pad(driver.next(&s), s.buttons_before);
        match step(&course.world, &mut s, b, &mut ()) {
            Ok(_) => t.updates += 1,
            Err(Stop::SixthNearPiece { .. }) => {
                t.sixth += 1;
                return;
            }
            Err(_) => {
                t.finished += 1;
                return;
            }
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn how_often_a_sixth_piece_ends_a_drive() {
    let drives: u64 = std::env::var("TMDS_SIM_DRIVES")
        .map_or(100, |v| v.parse().expect("TMDS_SIM_DRIVES is a number"));
    let all = races();
    let lines: Vec<_> = all.iter().map(medal_line).collect();
    let results = Mutex::new(vec![[Tally::default(); 2]; all.len()]);
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(course) = all.get(i) else {
                        return;
                    };
                    let mut t = [Tally::default(); 2];
                    for (k, t) in t.iter_mut().enumerate() {
                        for d in 0..drives {
                            drive(course, &lines[i], k == 0, 1 + d + 1_000_000 * i as u64, t);
                        }
                    }
                    results.lock().unwrap()[i] = t;
                }
            });
        }
    });
    let results = results.into_inner().unwrap();
    for (k, name) in ["along the gold medal's line", "random buttons"]
        .iter()
        .enumerate()
    {
        let sum = results.iter().fold(Tally::default(), |a, t| Tally {
            drives: a.drives + t[k].drives,
            updates: a.updates + t[k].updates,
            finished: a.finished + t[k].finished,
            sixth: a.sixth + t[k].sixth,
        });
        eprintln!(
            "{name}: {} drives, {} updates ({} hours), {} finished, {} ended by a sixth piece",
            sum.drives,
            sum.updates,
            sum.updates / 60 / 3600,
            sum.finished,
            sum.sixth
        );
        for (course, t) in all.iter().zip(&results) {
            if t[k].sixth > 0 {
                eprintln!("  {}: {} of {}", course.name, t[k].sixth, t[k].drives);
            }
        }
        assert!(sum.updates > 100 * sum.drives);
    }
}
