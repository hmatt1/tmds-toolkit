//! Many cars learning one track on the processor: what [`crate::episode`] does for one, on many threads. Without Python, so that it can be
//! tested without.

use rayon::prelude::*;
use tmds_sim::Buttons;
use tmds_sim::ghost::About;
use tmds_sim::pack::{Common, Row, Training};

use crate::episode::updates;
pub use crate::episode::{Began, Car, Given, ROWS, Told};
use crate::keep::{Keeper, drive_on};
pub use crate::kit::ACTIONS;
use crate::kit::Kit;
pub use crate::kit::{Asked, End, Picked};
use crate::observe::observe;
use crate::setup::Setup;

/// The fewest cars worth waking another thread for.
const AT_LEAST: usize = 4;

/// What a decision came to, for every car.
pub struct Out<'a> {
    /// As many numbers for each car as [`Kit::width`] of `sees` says, and of `critic`.
    pub seen: &'a mut [f32],
    pub critic: &'a mut [f32],
    /// One for each of [`Kit::pays`] and each car.
    pub paid: &'a mut [f32],
    pub ends: &'a mut [u8],
}

/// A number for everything that is in a car or a state, to compare two of them that cannot lie side by side.
pub fn fingerprint(whole: &impl std::fmt::Debug) -> u64 {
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
    let _ = std::fmt::Write::write_fmt(&mut hash, format_args!("{whole:?}"));
    hash.0
}

/// Which try of a car.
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
            _ => Err(format!("there is no try {name:?}")),
        }
    }

    pub fn of(self, car: &Car) -> Result<Told, String> {
        let told = match self {
            Which::Current => car.current(),
            Which::Ended => *car.ended(),
            Which::Fastest => *car.fastest(),
        };
        if told.entries == 0 {
            return Err(match self {
                Which::Current => "this car has not driven in its try yet",
                Which::Ended => "this car has not ended a try yet",
                Which::Fastest => "this car has not finished yet",
            }
            .into());
        }
        Ok(told)
    }
}

/// What the car itself does not know of a try that has ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ended {
    pub car: usize,
    pub which: Which,
    /// Decisions of the whole training up to here.
    pub decisions: u64,
    pub points: f32,
    pub to_finish_m: f32,
    /// As in `infos["end"]`: it may be an end of the user's own.
    pub end: u8,
}

/// A car with everything that belongs to it, the buttons that led there included.
#[derive(Debug, Clone, PartialEq)]
pub struct Moment(Car, [Vec<u32>; ROWS]);

pub struct Cars {
    pub setup: Setup,
    pub list: Vec<Car>,
    /// The buttons of each car's tries.
    held: Vec<[Vec<u32>; ROWS]>,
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

/// The rows of all cars, also when they have no numbers.
fn rows(all: &mut [f32], width: usize, cars: usize) -> Vec<&mut [f32]> {
    if width == 0 {
        return (0..cars).map(|_| <&mut [f32]>::default()).collect();
    }
    all.chunks_exact_mut(width).collect()
}

impl Cars {
    pub fn new(setup: Setup, cars: usize, threads: usize) -> Result<Self, String> {
        let mut all = Self {
            list: vec![setup.first; cars],
            held: vec![Default::default(); cars],
            threads: pool(threads)?,
            setup,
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

    /// One decision of every car, but those of `begin` begin a new try instead: no pay, no end. `actions` were checked.
    pub fn decide(&mut self, actions: &[i64], begin: &[bool], out: Out<'_>) -> Result<(), String> {
        let (given, kit, n) = (self.setup.given()?, &self.setup.kit, self.list.len());
        let seen = rows(out.seen, Kit::width(&kit.sees), n);
        let critic = rows(out.critic, Kit::width(&kit.critic), n);
        let paid = rows(out.paid, kit.pays.len(), n);
        let (list, held) = (&mut self.list, &mut self.held);
        spread(&self.threads, n, AT_LEAST, || {
            list.par_iter_mut()
                .zip(held)
                .zip((seen, critic))
                .zip((paid, out.ends))
                .enumerate()
                .with_min_len(AT_LEAST)
                .for_each(|(i, (((car, held), (seen, critic)), (paid, end)))| {
                    *end = car.turn(given, held, begin[i], actions[i] as usize, paid) as u8;
                    observe(given, car, &kit.sees, seen);
                    observe(given, car, &kit.critic, critic);
                });
        });
        Ok(())
    }

    /// A new try for the cars of `which`, and what they see. The others stay as they are, and their rows too.
    pub fn reset(
        &mut self,
        which: &[bool],
        seen: &mut [f32],
        critic: &mut [f32],
    ) -> Result<(), String> {
        let (given, kit, n) = (self.setup.given()?, &self.setup.kit, self.list.len());
        let seen = rows(seen, Kit::width(&kit.sees), n);
        let critic = rows(critic, Kit::width(&kit.critic), n);
        let (list, held) = (&mut self.list, &mut self.held);
        spread(&self.threads, n, AT_LEAST, || {
            list.par_iter_mut()
                .zip(held)
                .zip((seen, critic))
                .zip(which)
                .with_min_len(AT_LEAST)
                .for_each(|(((car, held), (seen, critic)), which)| {
                    if *which {
                        car.begin(given, held);
                        observe(given, car, &kit.sees, seen);
                        observe(given, car, &kit.critic, critic);
                    }
                });
        });
        Ok(())
    }

    fn car(&self, car: usize) -> Result<&Car, String> {
        self.list
            .get(car)
            .ok_or_else(|| format!("there is no car {car}"))
    }

    /// How a try of a car went, and its buttons, one for each update.
    pub fn told(&self, car: usize, which: Which) -> Result<(Told, Vec<Buttons>), String> {
        let told = which.of(self.car(car)?)?;
        let row = &self.held[car][told.row as usize];
        Ok((told, updates(&row[..told.entries as usize])))
    }

    /// A try as a ghost file.
    pub fn ghost(&self, car: usize, which: Which, about: &About) -> Result<Vec<u8>, String> {
        let (told, buttons) = self.told(car, which)?;
        self.setup
            .ghost(self.list[car].began, &told, &buttons, about)
    }

    /// What the pack of a training with these cars begins with.
    pub fn common(&self, about: About, training: Training) -> Result<Common, String> {
        let (world, before) = (&self.setup.course.world, self.setup.before.clone());
        Common::of_training(world, before, about, training).map_err(|e| e.to_string())
    }

    /// Hands tries that have ended to a pack.
    pub fn keep(&self, keeper: &mut Keeper, ended: &[Ended]) -> Result<(), String> {
        let world = &self.setup.course.world;
        for e in ended {
            let told = e.which.of(self.car(e.car)?)?;
            let row = &self.held[e.car][told.row as usize][..told.entries as usize];
            let mut presses: Vec<_> = row.iter().map(|e| (Buttons(*e as u16), e >> 16)).collect();
            let state = match told.last.stopped {
                None => told.last,
                Some(_) => {
                    // The update that could not be driven is held as well, and is no part of the drive; the state is the one before it.
                    if let Some(last) = presses.last_mut() {
                        last.1 -= 1;
                    }
                    drive_on(world, self.setup.first.state, &presses).map_err(|e| e.to_string())?
                }
            };
            let row = Row {
                decisions: e.decisions,
                number: 0,
                updates: told.updates,
                finish_time: told.finish_time,
                to_finish_m: Some(e.to_finish_m).filter(|m| m.is_finite()),
                points: e.points,
                end: e.end,
                respawns: Row::respawns_of(&state),
                check: world.check_v1(&state),
            };
            keeper.add(row, presses).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Everything that belongs to a car, to go back to it at any time.
    pub fn moment(&self, car: usize) -> Result<Moment, String> {
        Ok(Moment(*self.car(car)?, self.held[car].clone()))
    }

    pub fn put(&mut self, car: usize, moment: &Moment) -> Result<(), String> {
        self.car(car)?;
        (self.list[car], self.held[car]) = (moment.0, moment.1.clone());
        Ok(())
    }
}
