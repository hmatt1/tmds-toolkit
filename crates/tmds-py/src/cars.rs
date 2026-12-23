//! Many cars learning one track: their episodes, progress and rewards (`docs/studio/training.md` 4). Without Python, so that it can be
//! tested without.

use std::sync::Arc;

use rayon::prelude::*;
use tmds_core::ghosts::speed_between;
use tmds_sim::driver::COUNTDOWN;
use tmds_sim::ghost::{About, write_ghost_of_program};
use tmds_sim::math::kmh;
use tmds_sim::{Buttons, Drive, Events, PutBack, RunStart, State, Stop, World, step};

use crate::course::Course;
use crate::line::{Counts, plain};
use crate::observe::{OBSERVATION, observe};

/// Updates of the race in a second, about.
pub const UPDATES_PER_S: f32 = 59.826_17;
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
/// More new progress than this is not being stuck.
const NEW_M: f32 = 2.0;
/// The fewest cars worth waking another thread for.
const AT_LEAST: usize = 4;

/// Why an episode ended. The numbers are those of `infos["end"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum End {
    #[default]
    None = 0,
    Finished = 1,
    /// Too far from the line.
    Lost = 2,
    TimeLimit = 3,
    /// No new progress for too long.
    Stuck = 4,
    /// A sixth near piece: nobody knows what the real game does from here on.
    Refused = 5,
}

impl End {
    pub fn is_terminated(self) -> bool {
        matches!(self, End::Finished | End::Lost | End::Stuck)
    }
    pub fn is_truncated(self) -> bool {
        matches!(self, End::TimeLimit | End::Refused)
    }
}

/// The task's numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    /// What each action holds.
    pub actions: Vec<Buttons>,
    /// Updates that a decision lasts.
    pub updates: u32,
    pub time_limit_s: f32,
    pub stuck_s: f32,
    pub lost_m: f32,
    pub reward_per_m: f32,
    pub reward_finish: f32,
    /// Up to this many decisions at random before the agent takes over.
    pub random_start: u32,
}

/// What a decision came to, one of each for every car.
pub struct Out<'a> {
    /// [`OBSERVATION`] numbers for each car.
    pub observations: &'a mut [f32],
    pub rewards: &'a mut [f32],
    pub ends: &'a mut [u8],
}

/// An episode's buttons, one for each decision, and how it went.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Episode {
    pub buttons: Vec<Buttons>,
    /// Updates driven, and the state after the last one. The last decision may not have been driven to its end.
    pub updates: u32,
    pub last: Option<State>,
    pub end: End,
    /// Seconds x 4096, when it finished.
    pub finish_time: Option<i32>,
}

/// A car with its episode.
#[derive(Debug, Clone)]
pub struct Car {
    pub state: State,
    /// Where it is on the line, whatever the race has counted.
    pub at_m: f32,
    pub distance_m: f32,
    pub progress_m: f32,
    /// What the last decision has gained.
    pub gained_m: f32,
    /// Where it was shown one update before.
    was: [i32; 3],
    /// The step of the race: updates since the "go", negative in the countdown.
    pub step: i32,
    /// The sum of the episode's rewards, and its decisions.
    pub episode_reward: f32,
    pub episode_decisions: u32,
    pub finish_time: Option<i32>,
    /// The first place on the line that the race has not counted.
    next_gate: usize,
    lap: i32,
    /// The checkpoints counted in this lap, by bits.
    passed: u64,
    /// Updates of this episode, and the last of them with something new.
    updates: u32,
    best_m: f32,
    best_at: u32,
    random: u64,
    episode: Episode,
    ended: Episode,
}

pub struct Cars {
    pub course: Arc<Course>,
    pub task: Task,
    pub list: Vec<Car>,
    /// Every episode begins like this: the countdown is over, nothing was pressed.
    start: State,
    threads: rayon::ThreadPool,
}

/// Where a car was shown before an update, for its speed: `was`, but the place it was put back to in this update.
pub fn shown_before(
    world: &World,
    was: [i32; 3],
    now: &State,
    put_back: Option<PutBack>,
) -> [i32; 3] {
    let place = || {
        let piece = world
            .track
            .pieces
            .get(usize::from(now.race.respawn_piece))?;
        Some(piece.respawn?.position)
    };
    put_back.and_then(|_| place()).unwrap_or(was)
}

/// The game's speedometer goes by how far the car was moved, not by the speed its physics has (`docs/formats/physics.md` W5).
pub fn speedometer(was: [i32; 3], now: &State) -> i32 {
    kmh(speed_between(was, now.race.shown.position))
}

/// splitmix64.
fn mix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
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
        if task.actions.is_empty() || task.updates == 0 {
            return Err("there must be an action, and a decision must last an update".into());
        }
        if !task.actions.iter().all(|b| b.is_possible()) {
            return Err("an action holds buttons that cannot be held together".into());
        }
        let world = &course.world;
        let mut start = world.start(Buttons::NONE);
        for _ in 0..COUNTDOWN {
            step(world, &mut start, Buttons::NONE, &mut ()).map_err(|e| e.to_string())?;
        }
        let car = Car {
            state: start,
            at_m: 0.0,
            distance_m: 0.0,
            progress_m: 0.0,
            gained_m: 0.0,
            was: start.race.shown.position,
            step: 0,
            episode_reward: 0.0,
            episode_decisions: 0,
            finish_time: None,
            next_gate: 0,
            lap: 0,
            passed: 0,
            updates: 0,
            best_m: 0.0,
            best_at: 0,
            random: 0,
            episode: Episode::default(),
            ended: Episode::default(),
        };
        let mut all = Self {
            course,
            task,
            list: vec![car; cars],
            start,
            threads: pool(threads)?,
        };
        all.seed(0);
        Ok(all)
    }

    /// Chance for each car: that of car `i` is the same however many there are.
    pub fn seed(&mut self, seed: u64) {
        for (i, car) in self.list.iter_mut().enumerate() {
            car.random = mix(seed.wrapping_add(i as u64));
        }
    }

    /// One decision of every car, but those of `skip` begin a new episode instead: reward 0, no end. `actions` were checked.
    pub fn decide(&mut self, actions: &[i64], skip: &[bool], out: Out<'_>) {
        let (course, task, start) = (&*self.course, &self.task, &self.start);
        let list = &mut self.list;
        spread(&self.threads, list.len(), AT_LEAST, || {
            list.par_iter_mut()
                .zip(out.observations.par_chunks_exact_mut(OBSERVATION))
                .zip(out.rewards)
                .zip(out.ends)
                .enumerate()
                .with_min_len(AT_LEAST)
                .for_each(|(i, (((car, observation), reward), end))| {
                    if skip[i] {
                        car.begin(course, task, start);
                        (*reward, *end) = (0.0, End::None as u8);
                    } else {
                        let again = car.has_nothing_left();
                        let how = car.decide(course, task, task.actions[actions[i] as usize]);
                        *reward = car.gained_m * task.reward_per_m;
                        // Once, also when somebody goes on with a car that has finished.
                        if how == End::Finished && !again {
                            *reward += task.reward_finish;
                        }
                        car.episode_reward += *reward;
                        *end = how as u8;
                    }
                    observe(course, car, observation);
                });
        });
    }

    /// A new episode for the cars of `which`, and their first observations. The others stay as they are.
    pub fn reset(&mut self, which: &[bool], observations: &mut [f32]) {
        let (course, task, start) = (&*self.course, &self.task, &self.start);
        let list = &mut self.list;
        spread(&self.threads, list.len(), AT_LEAST, || {
            list.par_iter_mut()
                .zip(observations.par_chunks_exact_mut(OBSERVATION))
                .zip(which)
                .with_min_len(AT_LEAST)
                .for_each(|((car, observation), which)| {
                    if *which {
                        car.begin(course, task, start);
                        observe(course, car, observation);
                    }
                });
        });
    }

    /// The episode before the one a car is in, or that one as far as it is (`current`), as a ghost file.
    pub fn ghost(&self, car: usize, current: bool, about: &About) -> Result<Vec<u8>, String> {
        let car = self.list.get(car).ok_or("there is no such car")?;
        let e = if current { &car.episode } else { &car.ended };
        if e.buttons.is_empty() {
            return Err("this car has not ended an episode yet".into());
        }
        let (updates, last) = if current {
            (car.updates, car.state)
        } else {
            (e.updates, e.last.ok_or("this episode has no end")?)
        };
        let mut drive = self.drive(&e.buttons)?;
        if !self.is_same(&drive, COUNTDOWN + updates as usize, &last) {
            return Err(
                "the drive is not the same when it is driven again: a mistake in this program"
                    .into(),
            );
        }
        if e.end == End::Finished {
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
            let _ = step(&self.course.world, &mut state, buttons, &mut ());
        }
        state == *last
    }

    /// The buttons of an episode, driven again from before the countdown.
    pub fn drive(&self, decisions: &[Buttons]) -> Result<Drive, String> {
        let mut drive = Drive::new(self.course.world.clone(), RunStart::default());
        let mut all = vec![Buttons::NONE; COUNTDOWN];
        for &b in decisions {
            all.extend(std::iter::repeat_n(b, self.task.updates as usize));
        }
        drive.extend(&all).map_err(|e| e.to_string())?;
        drive.advance(usize::MAX);
        Ok(drive)
    }
}

impl Car {
    /// The one before the one it is in.
    pub fn last_episode(&self) -> &Episode {
        &self.ended
    }

    pub fn current_episode(&self) -> &Episode {
        &self.episode
    }

    /// It has finished or cannot go on, and nobody has reset it.
    fn has_nothing_left(&self) -> bool {
        matches!(self.episode.end, End::Finished | End::Refused)
    }

    /// What the speedometer shows.
    pub fn kmh(&self) -> i32 {
        speedometer(self.was, &self.state)
    }

    fn begin(&mut self, course: &Course, task: &Task, start: &State) {
        // Chance alone may end an episode. After a few of those the agent has it from the start.
        for try_again in (0..8).rev() {
            if !self.episode.buttons.is_empty() && try_again == 7 {
                self.episode.updates = self.updates;
                self.episode.last = Some(self.state);
                std::mem::swap(&mut self.ended, &mut self.episode);
            }
            self.episode.buttons.clear();
            (self.episode.end, self.episode.finish_time) = (End::None, None);
            self.state = *start;
            self.was = start.race.shown.position;
            self.put_at_the_start();
            self.step = 0;
            self.updates = 0;
            self.best_at = 0;
            self.finish_time = None;
            self.gained_m = 0.0;
            (self.episode_reward, self.episode_decisions) = (0.0, 0);
            self.look(course);
            self.progress_m = self.at_m;
            let held = if try_again > 0 {
                self.chance(task.random_start + 1)
            } else {
                0
            };
            let mut end = End::None;
            for _ in 0..held {
                let action = task.actions[self.chance(task.actions.len() as u32) as usize];
                end = self.decide(course, task, action);
                if end != End::None {
                    break;
                }
            }
            self.gained_m = 0.0;
            self.episode_decisions = 0;
            if end == End::None {
                return;
            }
        }
    }

    fn chance(&mut self, of: u32) -> u32 {
        if of <= 1 {
            return 0;
        }
        self.random = self.random.wrapping_add(0x9E37_79B9_7F4A_7C15);
        (mix(self.random) >> 32) as u32 % of
    }

    fn put_at_the_start(&mut self) {
        (self.at_m, self.next_gate, self.lap, self.passed) = (0.0, 0, 0, 0);
        self.best_m = 0.0;
    }

    /// Where the car is on the line now.
    fn look(&mut self, course: &Course) {
        let place = plain(self.state.car.body.position);
        (self.at_m, self.distance_m) = course.line.nearest(place, self.at_m);
    }

    /// Holds these buttons for as long as a decision lasts.
    fn decide(&mut self, course: &Course, task: &Task, buttons: Buttons) -> End {
        if self.has_nothing_left() {
            self.gained_m = 0.0;
            return self.episode.end;
        }
        self.episode.buttons.push(buttons);
        self.episode_decisions += 1;
        let mut end = End::None;
        let before = self.progress_m;
        for _ in 0..task.updates {
            let was = self.state.race.shown.position;
            match step(&course.world, &mut self.state, buttons, &mut ()) {
                Ok(events) => {
                    self.was = shown_before(&course.world, was, &self.state, events.put_back);
                    self.step += 1;
                    self.updates += 1;
                    self.count(course, &events);
                    if let Some(time) = events.finish {
                        self.finish_time = Some(time);
                        end = End::Finished;
                        break;
                    }
                }
                Err(Stop::SixthNearPiece { .. } | Stop::RaceOver | Stop::Longest) => {
                    end = End::Refused;
                    break;
                }
            }
        }
        self.look(course);
        let gates = &course.line.gates;
        if self.next_gate > 0 {
            self.at_m = self.at_m.max(gates[self.next_gate - 1].at_m);
        }
        self.progress_m = match gates.get(self.next_gate) {
            _ if end == End::Finished => course.line.finish_m(),
            Some(next) => self.at_m.min(next.at_m),
            None => self.at_m,
        };
        self.gained_m = self.progress_m - before;
        if self.progress_m >= self.best_m + NEW_M {
            (self.best_m, self.best_at) = (self.progress_m, self.updates);
        }
        if end == End::None {
            let seconds = |updates: u32| updates as f32 / UPDATES_PER_S;
            end = if self.distance_m > task.lost_m {
                End::Lost
            } else if seconds(self.updates) >= task.time_limit_s {
                End::TimeLimit
            } else if seconds(self.updates - self.best_at) >= task.stuck_s {
                End::Stuck
            } else {
                End::None
            };
        }
        self.episode.end = end;
        self.episode.finish_time = self.finish_time;
        end
    }

    /// What the race has counted in an update.
    fn count(&mut self, course: &Course, events: &Events) {
        match events.put_back {
            Some(PutBack::Start) => {
                self.put_at_the_start();
                self.best_at = self.updates;
                self.step = 1 - COUNTDOWN as i32;
            }
            Some(PutBack::Checkpoint) => {
                self.at_m = self
                    .next_gate
                    .checked_sub(1)
                    .map_or(0.0, |i| course.line.gates[i].at_m);
                (self.best_m, self.best_at) = (self.at_m, self.updates);
            }
            None => {}
        }
        if events.laps_ended > 0 {
            self.lap = events.lap;
            self.passed = 0;
        } else {
            self.passed |= events.checkpoints;
        }
        while let Some(gate) = course.line.gates.get(self.next_gate) {
            let counted = gate.lap < self.lap
                || gate.lap == self.lap
                    && matches!(gate.what, Counts::Checkpoint(i) if self.passed & (1 << i) != 0);
            if !counted {
                break;
            }
            self.next_gate += 1;
        }
    }

    /// How far it is to the next place that the race will count.
    pub fn to_next_gate_m(&self, course: &Course) -> f32 {
        let gates = &course.line.gates;
        let next = gates.get(self.next_gate).or(gates.last());
        next.map_or(0.0, |g| (g.at_m - self.at_m).max(0.0))
    }
}
