//! Many cars learning one track on the processor: what [`crate::episode`] does for one, on many threads, and their ghosts
//! (`docs/studio/training.md` 4 and 6). Without Python, so that it can be tested without.

use std::sync::Arc;

use rayon::prelude::*;
use tmds_sim::driver::COUNTDOWN;
use tmds_sim::ghost::{About, write_ghost_of_program};
use tmds_sim::{Buttons, Drive, RunStart, State, step};

use crate::course::Course;
pub use crate::episode::{Car, End, Given, ROWS, Task, Told, at_the_go};
use crate::observe::{OBSERVATION, observe};

/// What an agent can do unless told otherwise: gas, nothing or brake, each with left, straight or right.
pub const ACTIONS: [Buttons; 9] = {
    const A: Buttons = Buttons::ACCELERATE;
    const B: Buttons = Buttons::BRAKE;
    const L: Buttons = Buttons::LEFT;
    const R: Buttons = Buttons::RIGHT;
    const fn both(a: Buttons, b: Buttons) -> Buttons {
        Buttons(a.0 | b.0)
    }
    [
        both(A, L),
        A,
        both(A, R),
        L,
        Buttons::NONE,
        R,
        both(B, L),
        B,
        both(B, R),
    ]
};
/// The fewest cars worth waking another thread for.
const AT_LEAST: usize = 4;

/// What a decision came to, one of each for every car.
pub struct Out<'a> {
    /// [`OBSERVATION`] numbers for each car.
    pub observations: &'a mut [f32],
    pub rewards: &'a mut [f32],
    pub ends: &'a mut [u8],
}

/// A number for everything that is in a car, to compare two of them that cannot lie side by side.
pub fn fingerprint(car: &Car) -> u64 {
    struct Hash(u64);
    impl std::fmt::Write for Hash {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            for b in text.bytes() {
                self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3);
            }
            Ok(())
        }
    }
    let mut hash = Hash(0xCBF2_9CE4_8422_2325);
    // The text has every field, private ones too, and floats so that each bit counts.
    let _ = std::fmt::Write::write_fmt(&mut hash, format_args!("{car:?}"));
    hash.0
}

/// Which episode of a car.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    /// The one it is in, as far as it is.
    Current,
    /// The one before.
    Ended,
    /// Of all that finished, the one with the best time.
    Fastest,
}

impl Which {
    /// By the name it has in Python.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "current" => Ok(Which::Current),
            "ended" => Ok(Which::Ended),
            "fastest" => Ok(Which::Fastest),
            _ => Err(format!("there is no episode {name:?}")),
        }
    }

    pub fn of(self, car: &Car) -> Result<Told, String> {
        let told = match self {
            Which::Current => car.current(),
            Which::Ended => *car.ended(),
            Which::Fastest => *car.fastest(),
        };
        if told.decisions == 0 {
            return Err(match self {
                Which::Current => "this car has not driven in its episode yet",
                Which::Ended => "this car has not ended an episode yet",
                Which::Fastest => "this car has not finished yet",
            }
            .into());
        }
        Ok(told)
    }
}

pub struct Cars {
    pub course: Arc<Course>,
    pub task: Task,
    pub list: Vec<Car>,
    /// The buttons of each car's episodes.
    held: Vec<[Vec<Buttons>; ROWS]>,
    start: State,
    threads: rayon::ThreadPool,
}

/// `threads`: 0 for as many as the computer has.
pub fn pool(threads: usize) -> Result<rayon::ThreadPool, String> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("tmds-{i}"))
        .build()
        .map_err(|e| e.to_string())
}

/// Runs `work`, which shares out `cars` cars in parts of at least `part`, among these threads. When there is nothing to share it is done
/// here: waking a thread takes longer than a few cars.
pub fn spread(threads: &rayon::ThreadPool, cars: usize, part: usize, work: impl FnOnce() + Send) {
    if cars < 2 * part {
        work();
    } else {
        threads.install(work);
    }
}

impl Cars {
    pub fn new(
        course: Arc<Course>,
        cars: usize,
        task: Task,
        threads: usize,
    ) -> Result<Self, String> {
        task.check()?;
        let start = at_the_go(&course.world).map_err(|e| e.to_string())?;
        let mut all = Self {
            course,
            task,
            list: vec![Car::new(&start); cars],
            held: vec![Default::default(); cars],
            start,
            threads: pool(threads)?,
        };
        all.seed(0);
        Ok(all)
    }

    /// Chance for each car: that of car `i` is the same however many there are.
    pub fn seed(&mut self, seed: u64) {
        for (i, car) in self.list.iter_mut().enumerate() {
            car.seed(seed, i);
        }
    }

    /// One decision of every car, but those of `skip` begin a new episode instead: reward 0, no end. `actions` were checked.
    pub fn decide(&mut self, actions: &[i64], skip: &[bool], out: Out<'_>) {
        let given = Given {
            world: &self.course.world,
            line: &self.course.line,
            task: &self.task,
            start: &self.start,
        };
        let (list, held) = (&mut self.list, &mut self.held);
        spread(&self.threads, list.len(), AT_LEAST, || {
            list.par_iter_mut()
                .zip(held)
                .zip(out.observations.par_chunks_exact_mut(OBSERVATION))
                .zip(out.rewards)
                .zip(out.ends)
                .enumerate()
                .with_min_len(AT_LEAST)
                .for_each(|(i, ((((car, held), observation), reward), end))| {
                    let (gained, how) = car.turn(given, held, skip[i], actions[i] as usize);
                    (*reward, *end) = (gained, how as u8);
                    observe(given.line, car, observation);
                });
        });
    }

    /// A new episode for the cars of `which`. The others stay as they are. Then the observations of all.
    pub fn reset(&mut self, which: &[bool], observations: &mut [f32]) {
        let given = Given {
            world: &self.course.world,
            line: &self.course.line,
            task: &self.task,
            start: &self.start,
        };
        let (list, held) = (&mut self.list, &mut self.held);
        spread(&self.threads, list.len(), AT_LEAST, || {
            list.par_iter_mut()
                .zip(held)
                .zip(observations.par_chunks_exact_mut(OBSERVATION))
                .zip(which)
                .with_min_len(AT_LEAST)
                .for_each(|(((car, held), observation), which)| {
                    if *which {
                        car.begin(given, held);
                    }
                    observe(given.line, car, observation);
                });
        });
    }

    /// How an episode of a car went, and its buttons, one for each decision.
    pub fn episode(&self, car: usize, which: Which) -> Result<(Told, &[Buttons]), String> {
        let told = which.of(self.list.get(car).ok_or("there is no such car")?)?;
        let row = &self.held[car][told.row as usize];
        Ok((told, &row[..told.decisions as usize]))
    }

    /// An episode as a ghost file.
    pub fn ghost(&self, car: usize, which: Which, about: &About) -> Result<Vec<u8>, String> {
        let (told, buttons) = self.episode(car, which)?;
        self.course.ghost(self.task.updates, &told, buttons, about)
    }
}

impl Course {
    /// An episode as a ghost file, when its buttons, driven again, lead to the state it ended in. `updates`: of a decision.
    pub fn ghost(
        &self,
        updates: u32,
        told: &Told,
        buttons: &[Buttons],
        about: &About,
    ) -> Result<Vec<u8>, String> {
        let mut drive = self.drive(updates, buttons)?;
        if !self.is_same(&drive, COUNTDOWN + told.updates as usize, &told.last) {
            return Err(
                "the drive is not the same when it is driven again: a mistake in this program"
                    .into(),
            );
        }
        if told.end == End::Finished {
            // Until the race is over, as in the game.
            drive
                .extend(&[Buttons::NONE; 100])
                .map_err(|e| e.to_string())?;
            drive.advance(usize::MAX);
        }
        write_ghost_of_program(&drive, about).map_err(|e| e.to_string())
    }

    /// Whether a drive has this state after so many updates.
    fn is_same(&self, drive: &Drive, updates: usize, last: &State) -> bool {
        let Some(mut state) = drive.state_at(updates) else {
            return false;
        };
        if last.stopped.is_some() {
            // The update that could not be driven is not in the drive.
            let buttons = drive.buttons().get(updates).copied().unwrap_or_default();
            let _ = step(&self.world, &mut state, buttons, &mut ());
        }
        state == *last
    }

    /// The buttons of an episode, driven again from before the countdown.
    fn drive(&self, updates: u32, decisions: &[Buttons]) -> Result<Drive, String> {
        let mut drive = Drive::new(self.world.clone(), RunStart::default());
        let mut all = vec![Buttons::NONE; COUNTDOWN];
        for &b in decisions {
            all.extend(std::iter::repeat_n(b, updates as usize));
        }
        drive.extend(&all).map_err(|e| e.to_string())?;
        drive.advance(usize::MAX);
        Ok(drive)
    }
}
