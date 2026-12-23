//! One car learning a track: its episode, progress, reward and end (`docs/studio/training.md` 4), as plain numbers without a pointer. The
//! threads of the processor ([`crate::cars`]) and the kernels for a graphics card (`experiments/gpu-sim`) both run this very code.

use tmds_core::ghosts::speed_between;
use tmds_sim::driver::COUNTDOWN;
use tmds_sim::math::kmh;
use tmds_sim::{Buttons, Events, PutBack, State, Stop, World, step};

use crate::line::{Counts, Line, plain};

/// Updates of the race in a second, about.
pub const UPDATES_PER_S: f32 = 59.826_17;
/// More new progress than this is not being stuck.
const NEW_M: f32 = 2.0;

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

impl Task {
    pub fn check(&self) -> Result<(), String> {
        if self.actions.is_empty() || self.updates == 0 {
            return Err("there must be an action, and a decision must last an update".into());
        }
        if !self.actions.iter().all(|b| b.is_possible()) {
            return Err("an action holds buttons that cannot be held together".into());
        }
        Ok(())
    }
}

/// What is the same for all cars and never changes.
#[derive(Debug, Clone, Copy)]
pub struct Given<'a> {
    pub world: &'a World,
    pub line: &'a Line,
    pub task: &'a Task,
    /// Every episode begins like this: [`at_the_go`].
    pub start: &'a State,
}

/// The countdown is over, and nothing was pressed.
pub fn at_the_go(world: &World) -> Result<State, Stop> {
    let mut start = world.start(Buttons::NONE);
    for _ in 0..COUNTDOWN {
        step(world, &mut start, Buttons::NONE, &mut ())?;
    }
    Ok(start)
}

/// The rows of buttons that belong to a car: for the episode it is in, the one before, and its fastest.
pub const ROWS: usize = 3;

/// Where the buttons of a car's episodes are written, one for each decision.
pub trait Rows {
    /// A row is written from its begin on, without a gap. What was in it before is gone.
    fn write(&mut self, row: usize, at: usize, held: Buttons);
}

impl Rows for [Vec<Buttons>; ROWS] {
    fn write(&mut self, row: usize, at: usize, held: Buttons) {
        self[row].truncate(at);
        self[row].push(held);
    }
}

/// How an episode went. Its buttons are in a row of the car.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Told {
    pub row: u32,
    /// All of them, those at random included. 0: there is no such episode yet.
    pub decisions: u32,
    /// Updates driven. The last decision may not have been driven to its end.
    pub updates: u32,
    pub end: End,
    /// Seconds x 4096, when it finished.
    pub finish_time: Option<i32>,
    /// The state after the last update.
    pub last: State,
}

/// A car with its episode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Car {
    pub state: State,
    /// Where it is on the line, whatever the race has counted.
    pub at_m: f32,
    pub distance_m: f32,
    pub progress_m: f32,
    /// What the last decision has gained.
    pub gained_m: f32,
    /// Where it was shown one update before.
    pub(crate) was: [i32; 3],
    /// The step of the race: updates since the "go", negative in the countdown.
    pub step: i32,
    /// The sum of the episode's rewards, and its decisions, those of the agent only.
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
    end: End,
    decisions: u32,
    row: u32,
    ended: Told,
    fastest: Told,
}

/// Where everything of a car lies in memory. The processor and a graphics card compute it for themselves, and it has to be equal: Rust gives
/// no promise about it.
pub const LAYOUT: [usize; 20] = {
    use std::mem::offset_of;
    [
        size_of::<Car>(),
        size_of::<Told>(),
        size_of::<State>(),
        offset_of!(Car, state.car.body.position),
        offset_of!(Car, state.car.velocity),
        offset_of!(Car, state.near),
        offset_of!(Car, state.race.shown),
        offset_of!(Car, state.race.respawn_count),
        offset_of!(Car, state.buttons_before),
        offset_of!(Car, state.stopped),
        offset_of!(Car, progress_m),
        offset_of!(Car, was),
        offset_of!(Car, finish_time),
        offset_of!(Car, next_gate),
        offset_of!(Car, passed),
        offset_of!(Car, random),
        offset_of!(Car, end),
        offset_of!(Car, ended.last),
        offset_of!(Car, ended.finish_time),
        offset_of!(Car, fastest.row),
    ]
};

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

impl Car {
    /// Before its first episode, which [`Car::begin`] starts.
    pub fn new(start: &State) -> Self {
        let none = Told {
            row: 0,
            decisions: 0,
            updates: 0,
            end: End::None,
            finish_time: None,
            last: *start,
        };
        Self {
            state: *start,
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
            end: End::None,
            decisions: 0,
            row: 0,
            ended: none,
            fastest: none,
        }
    }

    /// The chance of car `i`: the same however many there are.
    pub fn seed(&mut self, seed: u64, i: usize) {
        self.random = mix(seed.wrapping_add(i as u64));
    }

    /// The episode it is in, as far as it is.
    pub fn current(&self) -> Told {
        Told {
            row: self.row,
            decisions: self.decisions,
            updates: self.updates,
            end: self.end,
            finish_time: self.finish_time,
            last: self.state,
        }
    }

    /// The episode before the one it is in.
    pub fn ended(&self) -> &Told {
        &self.ended
    }

    /// Of all that finished, the one with the best time, the one it is in included.
    pub fn fastest(&self) -> &Told {
        &self.fastest
    }

    /// It has finished or cannot go on, and nobody has reset it.
    fn has_nothing_left(&self) -> bool {
        matches!(self.end, End::Finished | End::Refused)
    }

    /// What the speedometer shows.
    pub fn kmh(&self) -> i32 {
        speedometer(self.was, &self.state)
    }

    /// One decision, and its reward and end; with `begin` a new episode instead, reward 0 and no end. The action has to exist.
    pub fn turn(
        &mut self,
        given: Given<'_>,
        rows: &mut impl Rows,
        begin: bool,
        action: usize,
    ) -> (f32, End) {
        if begin {
            self.begin(given, rows);
            return (0.0, End::None);
        }
        let again = self.has_nothing_left();
        let how = self.decide(given, rows, given.task.actions[action]);
        let mut reward = self.gained_m * given.task.reward_per_m;
        // Once, also when somebody goes on with a car that has finished.
        if how == End::Finished && !again {
            reward += given.task.reward_finish;
            let best = self.fastest.finish_time.unwrap_or(i32::MAX);
            if self.finish_time.unwrap_or(i32::MAX) < best {
                self.fastest = self.current();
            }
        }
        self.episode_reward += reward;
        (reward, how)
    }

    /// A new episode, with its decisions at random.
    pub fn begin(&mut self, given: Given<'_>, rows: &mut impl Rows) {
        // Chance alone may end an episode. After a few of those the agent has it from the start.
        for try_again in (0..8).rev() {
            if self.decisions > 0 && try_again == 7 {
                self.ended = self.current();
            }
            self.row = self.free_row();
            self.decisions = 0;
            self.end = End::None;
            self.state = *given.start;
            self.was = given.start.race.shown.position;
            self.put_at_the_start();
            self.step = 0;
            self.updates = 0;
            self.best_at = 0;
            self.finish_time = None;
            self.gained_m = 0.0;
            (self.episode_reward, self.episode_decisions) = (0.0, 0);
            self.look(given.line);
            self.progress_m = self.at_m;
            let held = if try_again > 0 {
                self.chance(given.task.random_start + 1)
            } else {
                0
            };
            let mut end = End::None;
            for _ in 0..held {
                let action = self.chance(given.task.actions.len() as u32) as usize;
                end = self.decide(given, rows, given.task.actions[action]);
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

    /// One whose buttons nobody needs any more.
    fn free_row(&self) -> u32 {
        let mut row = 0;
        while [self.ended, self.fastest]
            .iter()
            .any(|told| told.decisions > 0 && told.row == row)
        {
            row += 1;
        }
        row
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
    fn look(&mut self, line: &Line) {
        let place = plain(self.state.car.body.position);
        (self.at_m, self.distance_m) = line.nearest(place, self.at_m);
    }

    /// Holds these buttons for as long as a decision lasts.
    fn decide(&mut self, given: Given<'_>, rows: &mut impl Rows, buttons: Buttons) -> End {
        if self.has_nothing_left() {
            self.gained_m = 0.0;
            return self.end;
        }
        let Given {
            world, line, task, ..
        } = given;
        rows.write(self.row as usize, self.decisions as usize, buttons);
        self.decisions += 1;
        self.episode_decisions += 1;
        let mut end = End::None;
        let before = self.progress_m;
        for _ in 0..task.updates {
            let was = self.state.race.shown.position;
            match step(world, &mut self.state, buttons, &mut ()) {
                Ok(events) => {
                    self.was = shown_before(world, was, &self.state, events.put_back);
                    self.step += 1;
                    self.updates += 1;
                    self.count(line, &events);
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
        self.look(line);
        let gates = &line.gates;
        if self.next_gate > 0 {
            self.at_m = self.at_m.max(gates[self.next_gate - 1].at_m);
        }
        self.progress_m = match gates.get(self.next_gate) {
            _ if end == End::Finished => line.finish_m(),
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
        self.end = end;
        end
    }

    /// What the race has counted in an update.
    fn count(&mut self, line: &Line, events: &Events) {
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
                    .map_or(0.0, |i| line.gates[i].at_m);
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
        while let Some(gate) = line.gates.get(self.next_gate) {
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
    pub fn to_next_gate_m(&self, line: &Line) -> f32 {
        let gates = &line.gates;
        let next = gates.get(self.next_gate).or(gates.last());
        next.map_or(0.0, |g| (g.at_m - self.at_m).max(0.0))
    }
}
