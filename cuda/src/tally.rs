//! Which branches the compared steps went through, seen by a trace on the CPU's side. A `match` over the simulation's own details, so
//! nothing here decides a result.

use cpu_sim::trace::{Detail, SpinCause, Stage, VelocityCause};
use cpu_sim::{CarState, Frame, Target, Trace};

const NAMES: [&str; 66] = [
    // The causes of changes of velocity and spin, in the order of their enums.
    "engine pulls",
    "side grip",
    "braking",
    "drag",
    "gravity",
    "slide energy given back",
    "roof on the floor",
    "lifted out of the ground",
    "world's edge",
    "air brake",
    "air drag",
    "held in a loop",
    "stopped by a wall",
    "bounced off a wall",
    "Desert's hop",
    "slowed by a wall",
    "suspension (velocity)",
    "speed limit in a loop",
    "steering turns",
    "roof slows the spin",
    "turned in the air",
    "spun by a corner in the air",
    "suspension (spin)",
    "limit of the spin",
    // Others.
    "on a boost",
    "on a trap",
    "on a loop",
    "on a half loop",
    "off any surface",
    "gear up",
    "gear down",
    "forward to reverse or back",
    "in reverse",
    "standing still",
    "hits on the ground plane",
    "hits on a mesh",
    "hits behind the ray's start",
    "hits on a mesh another piece holds",
    "corner hits",
    "put back to the start",
    "put back to a checkpoint",
    "checkpoints",
    "laps",
    "countdowns ended",
    "finishes",
    "0 wheels touch",
    "1 wheel touches",
    "2 wheels touch",
    "3 wheels touch",
    "4 wheels touch",
    "upside down",
    "more than 8 steps in the air",
    "the car's own steps",
    "stopped at a sixth near piece",
    "race over",
    "surface 0 counted",
    "surface 1 counted",
    "surface 2 counted",
    "surface 3 counted",
    "surface 4 counted",
    "surface 5 counted",
    "surface 6 counted",
    "surface 7 counted",
    "surface 8 counted",
    "surface 9 counted",
    "surface 10 or 11 counted",
];
pub const SIXTH: usize = 53;
pub const OVER: usize = 54;

pub struct Tally(pub [u64; NAMES.len()]);

impl Default for Tally {
    fn default() -> Self {
        Self([0; NAMES.len()])
    }
}

impl Tally {
    pub fn add(&mut self, other: &Tally) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a += b;
        }
    }
    pub fn print(&self) {
        let all: Vec<String> = NAMES
            .iter()
            .zip(self.0)
            .map(|(name, n)| format!("{name} {n}"))
            .collect();
        println!("  reached: {}", all.join(", "));
        let missing: Vec<&str> = NAMES
            .iter()
            .zip(self.0)
            .filter(|(_, n)| *n == 0)
            .map(|(name, _)| *name)
            .collect();
        println!("  not reached: {missing:?}");
    }
}

impl Trace for Tally {
    const DETAILS: bool = true;

    fn car_stage(&mut self, stage: Stage, car: &CarState, _: &Frame) {
        if stage == Stage::UpdateContacts {
            self.0[45 + car.wheels.iter().filter(|w| w.touches).count()] += 1;
            self.0[50] += u64::from(car.upside_down);
            self.0[51] += u64::from(car.steps_in_air > 8);
            self.0[52] += 1;
        }
    }

    fn detail(&mut self, detail: &Detail<'_>) {
        let mut n = |at: usize, yes: bool| self.0[at] += u64::from(yes);
        match *detail {
            Detail::Velocity { cause, change } => {
                const _: () = assert!(VelocityCause::LoopLimit as usize == 17);
                n(cause as usize, change != [0; 3]);
            }
            Detail::Spin { cause, change } => {
                const _: () = assert!(SpinCause::Limit as usize == 5);
                n(18 + cause as usize, change != [0; 3]);
            }
            Detail::Surface {
                counted,
                on_boost,
                on_trap,
                on_loop,
                on_half_loop,
                ..
            } => {
                n(24, on_boost);
                n(25, on_trap);
                n(26, on_loop);
                n(27, on_half_loop);
                n(28, counted < 0);
                if counted >= 0 {
                    n(55 + counted.min(10) as usize, true);
                }
            }
            Detail::Engine(e) => {
                n(29, e.gear_after > e.gear);
                n(30, e.gear_after < e.gear);
                n(31, e.gear != e.gear_before);
                n(32, e.gear == -1);
            }
            Detail::Move { still, .. } => n(33, still),
            Detail::Hit { hit, .. } => {
                n(36, hit.distance < 0);
                match hit.target {
                    Target::Ground => n(34, true),
                    Target::Mesh {
                        body, placed_as, ..
                    } => {
                        n(35, true);
                        n(37, body != placed_as);
                    }
                }
            }
            Detail::Corner(_) => n(38, true),
            Detail::PutBack { to_start } => n(if to_start { 39 } else { 40 }, true),
            Detail::Checkpoint { .. } => n(41, true),
            Detail::Lap { .. } => n(42, true),
            Detail::Started => n(43, true),
            Detail::Finished { .. } => n(44, true),
            _ => {}
        }
    }
}
