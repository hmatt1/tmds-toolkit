//! One car learning a track: its try, what it is paid and when it ends (`docs/studio/training-environment.md`), as plain numbers without a
//! pointer. The threads of the processor ([`crate::cars`]) and the kernels for a graphics card (`cuda/`) both run this very code.

use tmds_core::ghosts::speed_between;
use tmds_sim::driver::COUNTDOWN;
use tmds_sim::math::kmh;
use tmds_sim::{Buttons, Events, PutBack, State, Stop, World, step};

use crate::kit::{End, Kit, PRESSED, STRETCH, Term, UPDATES_PER_S};
use crate::tree::{Tree, V3, add, length, minus, plain};
use crate::way::{NO_POINT, Way};

/// Faster than this no car is: more metres at once are a respawn, a fall or a jump in the distances.
const FASTEST_M_PER_S: f32 = 150.0;

/// How a try began. It is kept, because it decides what may become of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Began {
    /// At the real start, after the countdown.
    Countdown = 0,
    /// At a moment of a run that has its buttons.
    Run = 1,
    /// Put on the road, as no drive has led there: it can never become a ghost.
    Placed = 2,
}

/// What is the same for all cars and never changes.
#[derive(Clone, Copy)]
pub struct Given<'a> {
    pub world: &'a World,
    pub kit: &'a Kit,
    pub way: &'a Way,
    pub tree: &'a Tree,
    /// Every try begins like this.
    pub first: &'a Car,
    /// Then these are held, one for each update, a little otherwise each time.
    pub lead: &'a [Buttons],
}

/// The rows of buttons that belong to a car: for the try it is in, the one before, and its fastest.
pub const ROWS: usize = 3;

/// Buttons, and for how many updates they were held.
pub fn entry(held: Buttons, updates: u32) -> u32 {
    held.0 as u32 | updates << 16
}

/// The buttons of a row, one for each update.
pub fn updates(row: &[u32]) -> Vec<Buttons> {
    row.iter()
        .flat_map(|e| std::iter::repeat_n(Buttons(*e as u16), (e >> 16) as usize))
        .collect()
}

/// Where the buttons of a car's tries are written, as [`entry`] makes them.
pub trait Rows {
    /// A row is written from its begin on, without a gap; its last entry may be written again. What was behind it is gone.
    fn write(&mut self, row: usize, at: usize, entry: u32);
}

impl Rows for [Vec<u32>; ROWS] {
    fn write(&mut self, row: usize, at: usize, entry: u32) {
        self[row].truncate(at);
        self[row].push(entry);
    }
}

/// How a try went. Its buttons are in a row of the car.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Told {
    pub row: u32,
    /// Entries in the row. 0: there is no such try yet.
    pub entries: u32,
    /// Updates driven. One that could not be driven has its buttons in the row, but does not count.
    pub updates: u32,
    pub end: End,
    /// Seconds x 4096, when it finished.
    pub finish_time: Option<i32>,
    /// The state after the last update.
    pub last: State,
}

/// A car with its try.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Car {
    pub state: State,
    /// How far it still is to drive to the finish, all laps.
    pub to_finish_m: f32,
    /// What the last decision has made good.
    pub gained_m: f32,
    /// Where `to_finish_m` would be if only what has been paid had been driven: behind it while more is lost or won than a car can drive.
    settled_m: f32,
    /// The last point of the way that it was at. In the air it stays.
    pub(crate) road: u32,
    /// Whether the last decision had a crash in it that is paid for.
    pub crashed: bool,
    /// Checkpoints and laps that counted in the last decision, each only once in a try: a restart does not make them new.
    pub counted: u32,
    /// The farthest lap of this try, and the checkpoints that counted in it, as bits.
    far_lap: i32,
    got: u64,
    /// Metres driven in the last decision. Being put back is no driving.
    pub driven_m: f32,
    /// Whether the agent has gone back to where the race begins, with a restart or a respawn before the first checkpoint: from there on all
    /// tries are alike again, however differently they began.
    pub back_at_start: bool,
    /// Where it was shown one update before.
    pub(crate) was: [i32; 3],
    /// The step of the race: updates since the "go", negative in the countdown.
    pub step: i32,
    /// Updates of this try, and the clocks of the ends: when it last came closer, was on the track, and was not on its roof.
    pub(crate) updates: u32,
    pub(crate) closer_at: u32,
    pub(crate) track_at: u32,
    pub(crate) upright_at: u32,
    /// The least that was left so far.
    least_m: f32,
    /// Updates that the last decision took: fewer when the try ended in it.
    pub took: u32,
    /// Decisions of the agent in this try.
    pub decisions: u32,
    /// The last actions, the newest first; 255 for none.
    pub pressed: [u8; PRESSED],
    pub finish_time: Option<i32>,
    pub began: Began,
    pub random: u64,
    end: End,
    entries: u32,
    last_entry: u32,
    row: u32,
    ended: Told,
    fastest: Told,
}

/// Where everything of a car lies in memory. The processor and a graphics card compute it for themselves, and it has to be equal: Rust gives
/// no promise about it.
pub const LAYOUT: [usize; 22] = {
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
        offset_of!(Car, to_finish_m),
        offset_of!(Car, was),
        offset_of!(Car, updates),
        offset_of!(Car, took),
        offset_of!(Car, pressed),
        offset_of!(Car, finish_time),
        offset_of!(Car, began),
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
pub fn mix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The next place that the race counts: the trigger, and what is left behind it, all laps.
pub fn next(world: &World, way: &Way, state: &State) -> (u32, f32) {
    let triggers = state.race.triggers(&world.track);
    let last = way.order.len() - 1;
    let mut k = 0;
    // Checkpoints may be driven in any order: the first of our order that still counts.
    while k < last && !triggers[way.order[k] as usize].armed {
        k += 1;
    }
    let laps = (state.race.laps_left - 1).max(0) as f32;
    (way.order[k], way.rest[k] + laps * way.lap_m)
}

impl Car {
    /// Before its first try, which [`Car::begin`] starts from `start`.
    pub fn new(
        world: &World,
        way: &Way,
        tree: &Tree,
        start: &State,
        step: i32,
        began: Began,
    ) -> Self {
        let none = Told {
            row: 0,
            entries: 0,
            updates: 0,
            end: End::None,
            finish_time: None,
            last: *start,
        };
        let mut car = Self {
            state: *start,
            to_finish_m: 0.0,
            gained_m: 0.0,
            settled_m: 0.0,
            road: NO_POINT,
            crashed: false,
            counted: 0,
            far_lap: 0,
            got: 0,
            driven_m: 0.0,
            back_at_start: false,
            was: start.race.shown.position,
            step,
            updates: 0,
            closer_at: 0,
            track_at: 0,
            upright_at: 0,
            least_m: 0.0,
            took: 0,
            decisions: 0,
            pressed: [255; PRESSED],
            finish_time: None,
            began,
            random: 0,
            end: End::None,
            entries: 0,
            last_entry: 0,
            row: 0,
            ended: none,
            fastest: none,
        };
        car.look(world, way, tree);
        car.count_from_here(world);
        (car.least_m, car.settled_m) = (car.to_finish_m, car.to_finish_m);
        car
    }

    /// The same car, from the "go" on driven with these buttons of a whole run, countdown included: where a try within that run begins.
    pub fn driven(
        mut self,
        world: &World,
        way: &Way,
        tree: &Tree,
        buttons: &[Buttons],
    ) -> Result<Self, String> {
        for &held in &buttons[COUNTDOWN.min(buttons.len())..] {
            let was = self.state.race.shown.position;
            let events = step(world, &mut self.state, held, &mut ()).map_err(|e| e.to_string())?;
            self.was = shown_before(world, was, &self.state, events.put_back);
            self.step += 1;
            if let Some(PutBack::Start) = events.put_back {
                self.step = 1 - COUNTDOWN as i32;
            }
            self.look(world, way, tree);
        }
        self.began = Began::Run;
        self.count_from_here(world);
        (self.least_m, self.settled_m) = (self.to_finish_m, self.to_finish_m);
        Ok(self)
    }

    /// The chance of car `i`: the same however many there are.
    pub fn seed(&mut self, seed: u64, i: usize) {
        self.random = mix(seed.wrapping_add(i as u64));
    }

    /// What has counted up to here is not paid any more.
    fn count_from_here(&mut self, world: &World) {
        self.far_lap = world.laps().wrapping_sub(self.state.race.laps_left);
        self.got = 0;
        let triggers = self.state.race.triggers(&world.track);
        let mut i = 0;
        while i < triggers.len() {
            if !triggers[i].armed {
                self.got |= 1 << i;
            }
            i += 1;
        }
    }

    /// What of `closer` is still open.
    pub fn unsettled_m(&self) -> f32 {
        self.settled_m - self.to_finish_m
    }

    /// Another chance, for a copy: else its next try would begin like its original's.
    pub fn stir(&mut self, i: usize) {
        self.random = self
            .random
            .wrapping_add((i as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03));
    }

    /// The try it is in, as far as it is.
    pub fn current(&self) -> Told {
        Told {
            row: self.row,
            entries: self.entries,
            updates: self.updates,
            end: self.end,
            finish_time: self.finish_time,
            last: self.state,
        }
    }

    /// The try before the one it is in.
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

    pub fn place(&self) -> V3 {
        plain(self.state.car.body.position)
    }

    /// One decision, what it is paid for each term, and how it ends; with `begin` a new try instead, without pay and end. The action has to
    /// exist.
    pub fn turn(
        &mut self,
        given: Given<'_>,
        rows: &mut impl Rows,
        begin: bool,
        action: usize,
        paid: &mut [f32],
    ) -> End {
        let mut i = 0;
        while i < paid.len() {
            paid[i] = 0.0;
            i += 1;
        }
        if begin {
            self.begin(given, rows);
            return End::None;
        }
        let again = self.has_nothing_left();
        let before = self.to_finish_m;
        let how = self.decide(given, rows, action);
        if again {
            // Somebody goes on with a car that has finished: nothing is paid twice.
            return how;
        }
        let mut i = 0;
        while i < given.kit.pays.len() {
            let pay = given.kit.pays[i];
            let of = match pay.what {
                Term::Closer if pay.set != 0.0 => before - given.kit.gamma * self.to_finish_m,
                Term::Closer => self.gained_m,
                Term::Finish => f32::from(u8::from(how == End::Finished)),
                Term::Checkpoint => self.counted as f32,
                Term::Time => given.kit.decision_s(),
                Term::Speed => self.driven_m,
                Term::Crash => f32::from(u8::from(self.crashed)),
            };
            paid[i] = pay.weight * of;
            i += 1;
        }
        if how == End::Finished
            && self.finish_time.unwrap_or(i32::MAX) < self.fastest.finish_time.unwrap_or(i32::MAX)
        {
            self.fastest = self.current();
        }
        how
    }

    /// A new try: the lead, then buttons at random for a moment, which are the same for every agent.
    pub fn begin(&mut self, given: Given<'_>, rows: &mut impl Rows) {
        // Chance alone may end a try. After a few of those the agent has it from the start.
        let mut tries = 0;
        while tries < 8 {
            if self.entries > 0 && tries == 0 {
                self.ended = self.current();
            }
            let (ended, fastest, random) = (self.ended, self.fastest, self.random);
            *self = *given.first;
            (self.ended, self.fastest, self.random) = (ended, fastest, random);
            self.row = self.free_row();
            let by_chance = tries < 7;
            let mut end = self.drive_the_lead(given, rows, by_chance);
            let stretches = if by_chance && given.kit.vary > 0 {
                1 + self.chance(given.kit.vary)
            } else {
                0
            };
            let mut k = 0;
            while k < stretches && end == End::None {
                let action = self.chance(given.kit.opening.len() as u32) as usize;
                let mut n = 0;
                while n < STRETCH && end == End::None {
                    end = self.update(given, rows, given.kit.opening[action]);
                    n += 1;
                }
                self.end = end;
                self.look(given.world, given.way, given.tree);
                k += 1;
            }
            // The agent's own begins here.
            self.gained_m = 0.0;
            (self.crashed, self.counted, self.driven_m) = (false, 0, 0.0);
            (self.took, self.decisions, self.back_at_start) = (0, 0, false);
            self.count_from_here(given.world);
            self.pressed = [255; PRESSED];
            (self.least_m, self.settled_m) = (self.to_finish_m, self.to_finish_m);
            (self.closer_at, self.track_at, self.upright_at) =
                (self.updates, self.updates, self.updates);
            if end == End::None {
                return;
            }
            tries += 1;
        }
    }

    /// The buttons that lead from [`Given::first`] to where the agent takes over. With chance two stretches of them are held otherwise.
    fn drive_the_lead(&mut self, given: Given<'_>, rows: &mut impl Rows, by_chance: bool) -> End {
        let n = given.lead.len();
        if n == 0 {
            return End::None;
        }
        let mut other = [(0usize, 0usize, Buttons::NONE); 2];
        if by_chance {
            let mut k = 0;
            while k < 2 {
                let from = self.chance(n as u32) as usize;
                let to = from + self.chance(20) as usize;
                let action = self.chance(given.kit.opening.len() as u32) as usize;
                other[k] = (from, to, given.kit.opening[action]);
                k += 1;
            }
        }
        let mut i = 0;
        while i < n {
            let mut held = given.lead[i];
            let mut k = 0;
            while k < 2 {
                if other[k].0 <= i && i < other[k].1 {
                    held = other[k].2;
                }
                k += 1;
            }
            let end = self.update(given, rows, held);
            if end != End::None {
                self.end = end;
                return end;
            }
            i += 1;
            // On the way, too: it may end in the middle of a jump, where nobody knows how far it is, and then the last known distance counts.
            if i % STRETCH as usize == 0 || i == n {
                self.look(given.world, given.way, given.tree);
            }
        }
        End::None
    }

    /// One whose buttons nobody needs any more.
    fn free_row(&self) -> u32 {
        let mut row = 0;
        while self.ended.entries > 0 && self.ended.row == row
            || self.fastest.entries > 0 && self.fastest.row == row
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

    /// How far it is to the finish from here. Where nobody knows, it stays what it was.
    pub(crate) fn look(&mut self, world: &World, way: &Way, tree: &Tree) {
        let (goal, rest) = next(world, way, &self.state);
        let place = self.place();
        let mut far = way.to(goal, place);
        let at = way.at(place);
        if at != NO_POINT {
            self.road = at;
        }
        if far.is_none()
            && let Some(hit) = tree.hit(place, [0.0, -1.0, 0.0], 100.0)
        {
            // In the air: from the place below.
            far = way.to(goal, add(place, [0.0, -hit.far_m, 0.0]));
        }
        if let Some(far) = far {
            self.to_finish_m = far + rest;
        }
    }

    /// One update with these buttons, and what it brings.
    fn update(&mut self, given: Given<'_>, rows: &mut impl Rows, held: Buttons) -> End {
        let long = self.last_entry >> 16;
        if self.entries > 0 && self.last_entry as u16 == held.0 && long < 0xFFFF {
            self.last_entry = entry(held, long + 1);
        } else {
            self.last_entry = entry(held, 1);
            self.entries += 1;
        }
        rows.write(
            self.row as usize,
            self.entries as usize - 1,
            self.last_entry,
        );
        let (was, from) = (self.state.race.shown.position, self.place());
        match step(given.world, &mut self.state, held, &mut ()) {
            Ok(events) => {
                self.was = shown_before(given.world, was, &self.state, events.put_back);
                self.step += 1;
                self.updates += 1;
                if events.put_back.is_none() {
                    self.driven_m += length(minus(self.place(), from));
                }
                self.count(given.kit, &events);
                if let Some(time) = events.finish {
                    self.finish_time = Some(time);
                    return End::Finished;
                }
                End::None
            }
            Err(Stop::SixthNearPiece { .. } | Stop::RaceOver | Stop::Longest) => End::Refused,
        }
    }

    /// Holds an action's buttons for as long as a decision lasts.
    fn decide(&mut self, given: Given<'_>, rows: &mut impl Rows, action: usize) -> End {
        self.gained_m = 0.0;
        (self.crashed, self.counted, self.took, self.driven_m) = (false, 0, 0, 0.0);
        if self.has_nothing_left() {
            return self.end;
        }
        let kit = given.kit;
        let mut k = PRESSED - 1;
        while k > 0 {
            self.pressed[k] = self.pressed[k - 1];
            k -= 1;
        }
        self.pressed[0] = action as u8;
        self.decisions += 1;
        let from = self.updates;
        let mut end = End::None;
        let mut k = 0;
        while k < kit.steps && end == End::None {
            end = self.update(given, rows, kit.actions[action]);
            k += 1;
        }
        self.took = self.updates - from;
        if end == End::Finished {
            self.to_finish_m = 0.0;
        } else {
            self.look(given.world, given.way, given.tree);
        }
        if end == End::None {
            end = self.closes(given);
        }
        // What is over the limit is settled in the next decisions. When there are none any more, a loss is settled at once: dropped, it would pay
        // to lose much and drive it again. What was won too fast is only paid in full at the finish, where there is no doubt about it.
        let most = FASTEST_M_PER_S * kit.steps as f32 / UPDATES_PER_S;
        self.gained_m = self.unsettled_m();
        if end != End::Finished {
            self.gained_m = self.gained_m.min(most);
        }
        if end == End::None {
            self.gained_m = self.gained_m.max(-most);
        }
        self.settled_m -= self.gained_m;
        self.end = end;
        end
    }

    /// The first of the ends that somebody has picked.
    fn closes(&mut self, given: Given<'_>) -> End {
        if given.way.is_on_track(self.place()) {
            self.track_at = self.updates;
        }
        if !self.state.car.upside_down {
            self.upright_at = self.updates;
        }
        let mut found = End::None;
        let mut i = 0;
        while i < given.kit.ends.len() {
            let close = given.kit.ends[i];
            let since = match close.what {
                End::Stuck => {
                    if self.to_finish_m <= self.least_m - close.metres {
                        (self.least_m, self.closer_at) = (self.to_finish_m, self.updates);
                    }
                    self.closer_at
                }
                End::OffTrack => self.track_at,
                End::UpsideDown => self.upright_at,
                _ => 0,
            };
            if found == End::None && self.updates - since >= close.updates {
                found = close.what;
            }
            i += 1;
        }
        found
    }

    /// What the race has counted in an update.
    fn count(&mut self, kit: &Kit, events: &Events) {
        if let Some(PutBack::Start) = events.put_back {
            // A restart, or a respawn before the first checkpoint: the game makes no difference.
            self.step = 1 - COUNTDOWN as i32;
            self.back_at_start = true;
        }
        // Checkpoints count for the lap before the line, if both are in one update.
        let lap = events.lap - i32::from(events.laps_ended);
        if lap > self.far_lap {
            (self.far_lap, self.got) = (lap, 0);
        }
        if lap == self.far_lap {
            self.counted += (events.checkpoints & !self.got).count_ones();
            self.got |= events.checkpoints;
        }
        if events.lap > self.far_lap {
            self.counted += u32::from(events.laps_ended);
            (self.far_lap, self.got) = (events.lap, 0);
        }
        if events.step.corner_hits > 0 {
            let hard = plain([events.step.hardest_hit, 0, 0])[0];
            let mut i = 0;
            while i < kit.pays.len() {
                if kit.pays[i].what == Term::Crash && hard > kit.pays[i].set {
                    self.crashed = true;
                }
                i += 1;
            }
        }
    }
}

/// The countdown is over, and nothing was pressed.
pub fn at_the_go(world: &World) -> Result<State, Stop> {
    let mut start = world.start(Buttons::NONE);
    for _ in 0..COUNTDOWN {
        step(world, &mut start, Buttons::NONE, &mut ())?;
    }
    Ok(start)
}
