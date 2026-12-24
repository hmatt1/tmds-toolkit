//! What is heard in a race, step by step: which recordings, how loud, how high, and from which side, as the game decides it
//! (`docs/formats/race-sound.md`). No sound is made here; the numbers are what the game hands to its sound library.
//!
//! - [`Moment`]: what a car does in one step that can be heard. From its buttons it is exact ([`Doing`]); from a plain recording it is
//!   worked out ([`Guess`]). [`Motion`] has all of a ghost's.
//! - [`Ears`]: the game's rules (`CarAudio`, `WorldSounds`, `SoundSystem`), led from step to step. The same steps give the same sounds.
//!
//! All numbers are whole, in the game's own units.

use tmds_core::cars::CarParams;
use tmds_core::ghosts::{Ghost, REFRESH_RATE};
use tmds_core::pieces::Environment;
use tmds_core::sound::{EngineSounds, SideTables, race_music};
use tmds_sim::math::{ONE, Vec3, add, div, dot, length, mul, scale, sub, unit};
use tmds_sim::trace::VelocityCause;
use tmds_sim::{
    Buttons, CarState, Detail, Events, Frame, PutBack, RunStart, State, Stop, Trace, World, step,
};

use crate::listener::heard_from;
use crate::looks::Looks;

/// A step of the race clock.
const TICK: i32 = 0x44;
/// The updates of a run before its step 0.
pub const COUNTDOWN: usize = 181;
/// The edges of the world, in x and z (`physics.md` 7.6).
const WORLD_LOW: i32 = -0x2_FFFF;
const WORLD_HIGH: i32 = 0x29_0000;
/// Surfaces of the road (`hzc.md` 5).
const TARMAC: i32 = 0;
const SPEED_BOOST: i32 = 7;
const LOOP: i32 = 9;

// ---- the recordings ----

/// One of the game's recordings that a race uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sound {
    /// The engine's layers: 0 idle, 1 low, 2 medium.
    Engine(Environment, u8),
    SkidTarmac,
    SkidOther,
    /// 0 to 2 metal, 3 wood. The game picks one by chance, whatever was hit.
    Crash(u8),
    /// 0 to 7.
    Horn(u8),
    Checkpoint(Environment),
    Boost(Environment),
    /// 3, 2, 1.
    Beep,
    Go,
    /// The environment's piece. It is no recording, but played from its notes.
    Music(Environment),
    /// What the game plays instead while somebody builds a track, and in a test drive there.
    Background(Environment),
    Build(BuildSound),
}

/// What the game's track editor says with a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BuildSound {
    /// A block is put down. The game has it for undo and redo as well.
    Place,
    Delete,
    Rotate,
    NotPossible,
}

impl BuildSound {
    pub const ALL: [Self; 4] = [Self::Place, Self::Delete, Self::Rotate, Self::NotPossible];
}

impl Sound {
    /// Its name in [`tmds_core::sound::SoundLibrary`].
    pub fn id(self) -> String {
        let env = |e: Environment| e.name().to_ascii_lowercase();
        match self {
            Sound::Engine(e, layer) => {
                let layer = ["idle", "low", "med"][usize::from(layer.min(2))];
                format!("car_{}/car_{layer}", env(e))
            }
            Sound::SkidTarmac => "driving/skid_tarmac".into(),
            Sound::SkidOther => "driving/skid_dirt".into(),
            Sound::Crash(n @ 0..=2) => format!("driving/collision_metal_{}", n + 1),
            Sound::Crash(_) => "driving/collision_wood_1".into(),
            Sound::Horn(n) => format!("horn_{:02}/horn", n % 8),
            Sound::Checkpoint(e) => format!("{}/checkpoint", env(e)),
            Sound::Boost(e) => format!("{}/speedboost", env(e)),
            Sound::Beep => "driving/countdown_1".into(),
            Sound::Go => "driving/countdown_2".into(),
            Sound::Music(e) => race_music(e),
            Sound::Background(e) => format!("amb_{}/ambient", env(e)),
            Sound::Build(BuildSound::Place) => "editor/editor_stamp".into(),
            Sound::Build(BuildSound::Delete) => "editor/editor_delete".into(),
            Sound::Build(BuildSound::Rotate) => "editor/editor_rotate".into(),
            Sound::Build(BuildSound::NotPossible) => "menu/menu_error".into(),
        }
    }

    /// Whether it goes on until it is stopped.
    pub fn is_loop(self) -> bool {
        matches!(
            self,
            Sound::Engine(..)
                | Sound::SkidTarmac
                | Sound::SkidOther
                | Sound::Music(_)
                | Sound::Background(_)
        )
    }

    /// Every recording that a race in this environment can use, with this horn.
    pub fn of_a_race(car: Environment, horn: u8) -> Vec<Sound> {
        let mut all: Vec<Sound> = (0..3).map(|l| Sound::Engine(car, l)).collect();
        all.extend([Sound::SkidTarmac, Sound::SkidOther]);
        all.extend((0..4).map(Sound::Crash));
        all.extend([Sound::Horn(horn), Sound::Checkpoint(car), Sound::Boost(car)]);
        all.extend([Sound::Beep, Sound::Go]);
        all
    }

    /// What there is besides while somebody builds in this environment.
    pub fn of_building(env: Environment) -> Vec<Sound> {
        let own = BuildSound::ALL.map(Sound::Build);
        own.into_iter().chain([Sound::Background(env)]).collect()
    }
}

// ---- what a car does ----

/// A crash, as loud as the game makes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crash {
    /// 32 to 127.
    pub volume: u8,
    /// Where it is heard, from the car: five times as far as the place that was hit.
    pub offset: Vec3,
    /// Along the edge of the world. It always is the first crash sound.
    pub at_edge: bool,
}

/// What can be heard of a car in one step, and where the game's camera would be led.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub frame: Frame,
    /// How it moved in this step, u/s x 4096.
    pub velocity: Vec3,
    pub speed: i32,
    /// Of the gearbox, x 4096.
    pub rpm: i32,
    /// -1 is reverse.
    pub gear: i32,
    /// It slides fast enough to squeal, with a wheel on the ground.
    pub slides: bool,
    /// Under the rear wheels: whether one is on tarmac, and whether one is on anything else, the air included.
    pub on_tarmac: bool,
    pub off_tarmac: bool,
    pub in_air: bool,
    pub on_loop: bool,
    pub crash: Option<Crash>,
    /// It gets onto a boost pad.
    pub boost: bool,
    pub checkpoint: bool,
    /// The horn's button is pressed.
    pub horn: bool,
    pub put_back: Option<PutBack>,
    /// The countdown says 3, 2, 1, or go.
    pub beep: bool,
    pub go: bool,
    pub finish: bool,
    /// Along the car and across it, u/s x 4096: what its tyres go by.
    pub forward_speed: i32,
    pub side_speed: i32,
    /// Which wheels are on the ground: front left, front right, rear left, rear right.
    pub touches: [bool; 4],
    /// The button that would slow it is held, whether the car goes by it or not: the brake, or the accelerator in reverse gear.
    pub brakes: bool,
    pub reverses: bool,
}

impl Moment {
    /// A car that only stands there.
    pub fn standing(frame: Frame) -> Self {
        Self {
            frame,
            velocity: [0; 3],
            speed: 0,
            rpm: 0,
            gear: 1,
            slides: false,
            on_tarmac: true,
            off_tarmac: false,
            in_air: false,
            on_loop: false,
            crash: None,
            boost: false,
            checkpoint: false,
            horn: false,
            put_back: None,
            beep: false,
            go: false,
            finish: false,
            forward_speed: 0,
            side_speed: 0,
            touches: [true; 4],
            brakes: false,
            reverses: false,
        }
    }
}

impl Moment {
    /// What a recording tells of a step without any working out: where the car is, and how fast. Before its first record it stands
    /// there, and after its last one, too. `start`: where the track puts a car before that; in its first record it has moved from there.
    pub fn of_record(ghost: &Ghost, record: i64, start: Option<&Frame>) -> Self {
        let all = ghost.records();
        let at = |i: usize| all.get(i).map_or(Frame::LEVEL, |r| Frame::from(r.matrix()));
        let last = all.len().saturating_sub(1);
        let Ok(i) = usize::try_from(record) else {
            return Self::standing(at(0));
        };
        let mut m = Self::standing(at(i.min(last)));
        let before = match i.checked_sub(1) {
            Some(b) => at(b).position,
            None => start.map_or(m.frame.position, |s| s.position),
        };
        if i > last {
            return m;
        }
        if i > 0 && ghost.is_jump(i) {
            m.put_back = Some(PutBack::Checkpoint);
        } else {
            m.velocity = scale(sub(m.frame.position, before), REFRESH_RATE);
            m.speed = length(m.velocity);
        }
        m
    }
}

/// How sure the sounds of a ghost are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worth {
    /// From its buttons: what the game would play.
    Exact,
    /// From where it was: skids, crashes and boosts are good guesses, the revolutions follow from the speed.
    WorkedOut,
}

/// A ghost as heard.
#[derive(Clone, Debug)]
pub struct Motion {
    pub car: Environment,
    pub worth: Worth,
    /// Where the car is put at the start.
    pub start: Frame,
    /// The record of its ghost that the first moment belongs to: below 0 with a countdown.
    pub first: i64,
    pub moments: Vec<Moment>,
    /// Its lamps, smoke and view after each of them.
    pub looks: Looks,
}

/// What of a step only a trace tells.
#[derive(Default)]
struct Watch {
    corners: i32,
    normals: Vec3,
    /// Of the last corner.
    point: Vec3,
    at_edge: bool,
    shown: (Vec3, i32),
}

impl Trace for Watch {
    const DETAILS: bool = true;
    fn detail(&mut self, d: &Detail<'_>) {
        match d {
            // Another step of the car: only the last one of an update counts, after those in which it settles.
            Detail::Surface { .. } => {
                (self.corners, self.normals, self.at_edge) = (0, [0; 3], false);
            }
            Detail::Corner(c) => {
                self.corners += 1;
                self.normals = add(self.normals, c.hit.normal);
                self.point = c.hit.point;
            }
            Detail::Velocity {
                cause: VelocityCause::WorldEdge,
                ..
            } => self.at_edge = true,
            Detail::Shown { velocity, speed } => self.shown = (*velocity, *speed),
            _ => {}
        }
    }
}

/// `LocalPlayer::update`'s part of the crashes: at most two a second.
#[derive(Clone, Debug, Default)]
struct Crashes {
    /// `collisionSoundDelay`.
    wait: i32,
}

impl Crashes {
    /// `before`: the car's place and speed as shown in the step before.
    fn step(&mut self, car: &CarState, w: &Watch, before: (Vec3, i32)) -> Option<Crash> {
        let mut out = None;
        if w.at_edge && car.speed > 0x2000 && self.wait <= 0 {
            if length(sub(before.0, car.body.position)) > 50 {
                out = Some(Crash {
                    volume: 127,
                    offset: [0; 3],
                    at_edge: true,
                });
            }
        } else if w.corners > 0 && self.wait <= 0 {
            let normal = unit(w.normals.map(|n| n / w.corners));
            let head_on = dot(normal, unit(car.velocity)).wrapping_abs();
            out = Some(Crash {
                volume: crash_volume(before.1, head_on),
                offset: scale(sub(w.point, car.body.position), 0x5000),
                at_edge: false,
            });
        }
        if out.is_some() {
            self.wait = 0x800;
        }
        if self.wait > 0 {
            self.wait -= TICK;
        }
        out
    }
}

/// `carAudioPlayCollision`: louder with the speed and the steeper it is, but never quiet.
fn crash_volume(speed: i32, head_on: i32) -> u8 {
    let share = |v: i32| mul(v, 0x3F_8000) >> 12;
    let v = share(head_on) * share(mul(speed, 51)) / 127;
    v.clamp(32, 127) as u8
}

/// `RaceState::updateCountdown`: a beep for each second that begins.
#[derive(Clone, Debug, Default)]
struct Countdown {
    second: Option<i32>,
}

impl Countdown {
    /// 2: from 3 s down to 2, and so on.
    fn second(clock: i32) -> i32 {
        (clock - 1).max(0) >> 12
    }

    fn step(&mut self, clock: i32) -> bool {
        let second = Self::second(clock);
        self.second.replace(second) != Some(second)
    }
}

/// Where a race begins.
pub(crate) fn start_of(world: &World) -> Frame {
    let piece = &world.track.pieces[usize::from(world.track.start)];
    piece.respawn.unwrap_or(Frame::LEVEL)
}

fn surface_under(car: &CarState, surface: i32) -> bool {
    car.wheels.iter().any(|w| w.surface == surface)
}

fn rear(car: &CarState) -> (bool, bool) {
    let [_, _, a, b] = &car.wheels;
    let on = |s: i32| s == TARMAC;
    (
        on(a.surface) || on(b.surface),
        !on(a.surface) || !on(b.surface),
    )
}

/// What can be seen of the car after an update with these buttons that left it so. `before`: the state before it.
pub(crate) fn seen(
    world: &World,
    before: &State,
    after: &State,
    events: &Events,
    held: Buttons,
) -> Moment {
    let car = &after.car;
    let v = &events.step;
    Moment {
        forward_speed: v.forward_speed,
        side_speed: v.side_speed,
        touches: car.wheels.map(|w| w.touches),
        // `LocalPlayer::update` goes by the buttons themselves: also before "go" and after the finish, when the car does not.
        brakes: held.has(if car.gear < 0 {
            Buttons::ACCELERATE
        } else {
            Buttons::BRAKE
        }),
        reverses: car.gear < 0,
        boost: events.put_back.is_none()
            && surface_under(&before.car, SPEED_BOOST)
            && before.car.pull_factor != world.car.numbers.speed_boost_torque,
        put_back: events.put_back,
        ..Moment::standing(car.body)
    }
}

/// Drives a car by its buttons, update by update, and tells what can be heard of it.
#[derive(Clone, Debug, Default)]
pub struct Doing {
    crashes: Crashes,
    countdown: Countdown,
    /// As shown in the update before.
    speed: i32,
}

impl Doing {
    /// In the middle of a drive: a second of the countdown that has begun already gives no beep.
    pub fn from_here(state: &State) -> Self {
        let race = &state.race;
        let second = race.counting_down.then(|| Countdown::second(race.clock));
        Self {
            countdown: Countdown { second },
            ..Self::default()
        }
    }

    /// One update with these buttons, from [`World::start_run`] or [`Doing::from_here`] on.
    ///
    /// # Errors
    /// The simulation's: the drive cannot go on.
    pub fn step(&mut self, world: &World, state: &mut State, b: Buttons) -> Result<Moment, Stop> {
        let before = *state;
        let mut w = Watch::default();
        let events = step(world, state, b, &mut w)?;
        let mut from = (before.race.shown.position, self.speed);
        if events.put_back.is_some() {
            // `Player::reset` and `LocalPlayer::reset`.
            self.crashes.wait = 0;
            let piece = &world.track.pieces[usize::from(state.race.respawn_piece)];
            from = (piece.respawn.unwrap_or(Frame::LEVEL).position, 0);
            if events.put_back == Some(PutBack::Start) {
                self.countdown = Countdown::default();
            }
        }
        self.speed = w.shown.1;
        let car = &state.car;
        let (on_tarmac, off_tarmac) = rear(car);
        let v = &events.step;
        let still_same = events.put_back.is_none();
        Ok(Moment {
            velocity: w.shown.0,
            speed: self.speed,
            rpm: v.rpm,
            gear: car.gear,
            slides: squeals(v.side_speed) && car.on_ground,
            on_tarmac,
            off_tarmac,
            in_air: car.steps_in_air != 0,
            on_loop: still_same && surface_under(&before.car, LOOP),
            crash: self.crashes.step(car, &w, from),
            // The finish is no checkpoint, and `laps_ended` leaves the last lap out.
            checkpoint: events.checkpoints != 0 || events.laps_ended != 0,
            horn: events.horn,
            beep: state.race.waiting_for_start && self.countdown.step(state.race.clock),
            go: events.started,
            finish: events.finish.is_some(),
            ..seen(world, &before, state, &events, b)
        })
    }
}

/// Works out of a recording what can be heard, record by record.
pub struct Guess {
    start: Option<Frame>,
    feel: Option<Feel>,
    speed: i32,
}

impl Guess {
    /// `world`: its track, to know what the wheels stood on; without it only the engine is known.
    pub fn new(world: Option<&World>) -> Self {
        Self {
            start: world.map(start_of),
            feel: world.map(Feel::new),
            speed: 0,
        }
    }

    /// Of the next record. Checkpoints are not among it: the ghost's times tell them.
    pub fn step(&mut self, ghost: &Ghost, record: usize) -> Moment {
        let mut m = Moment::of_record(ghost, record as i64, self.start.as_ref());
        if let Some(feel) = &mut self.feel {
            let steering = ghost
                .records()
                .get(record)
                .map_or(0, |r| r.state().steering_raw());
            feel.step(&mut m, self.speed, steering);
        }
        self.speed = m.speed;
        m
    }

    /// All of it, once every record has had its turn.
    pub fn finish(&self, car: Environment, mut moments: Vec<Moment>) -> Motion {
        // The pedal that a step is slowed by was read in the one before it.
        // Nobody taps it for a single step: two of three have to say so.
        let all: Vec<bool> = moments.iter().map(|m| m.brakes).collect();
        for (i, m) in moments.iter_mut().enumerate() {
            let near = [i, i + 1, i + 2].map(|k| all.get(k).is_some_and(|b| *b));
            m.brakes = near.into_iter().filter(|b| *b).count() > 1;
        }
        let first = moments.first().map_or(Frame::LEVEL, |m| m.frame);
        Motion {
            car,
            worth: Worth::WorkedOut,
            start: self.start.unwrap_or(first),
            first: 0,
            looks: Looks::of(car, &moments),
            moments,
        }
    }
}

impl Motion {
    /// Exactly what the car did with these buttons, from the reset on. It ends where the drive does.
    pub fn from_buttons(world: &World, start: &RunStart, buttons: &[Buttons]) -> Self {
        let mut state = world.start_run(start);
        let mut doing = Doing::default();
        let all = buttons.iter();
        let moments = all.map_while(|b| doing.step(world, &mut state, *b).ok());
        Self::exact(world, moments.collect())
    }

    /// Of every update of a drive.
    pub fn exact(world: &World, moments: Vec<Moment>) -> Self {
        let go = moments.iter().rposition(|m| m.go);
        Self {
            car: world.car.car,
            worth: Worth::Exact,
            start: start_of(world),
            // Record 0 is written in the update after the "go", but before the car moves: it holds the car as the "go" has left it. In a puzzle that is the
            // update of the "go" itself, so it holds the car of the one before (`Drive::first_record_update`).
            first: -go.map_or(COUNTDOWN as i64 - 1, |i| {
                i as i64 - i64::from(world.rules == tmds_sim::Rules::Puzzle)
            }),
            looks: Looks::of(world.car.car, &moments),
            moments,
        }
    }

    /// As good as a recording allows; see [`Guess`].
    pub fn from_recording(ghost: &Ghost, car: Environment, world: Option<&World>) -> Self {
        let mut guess = Guess::new(world);
        let records = 0..ghost.records().len();
        let moments = records.map(|i| guess.step(ghost, i)).collect();
        guess.finish(car, moments)
    }

    /// What it does in a step of its own; `None` before its first and after its last one.
    pub fn at(&self, step: i64) -> Option<&Moment> {
        self.moments.get(usize::try_from(step - self.first).ok()?)
    }
}

/// The side speed above which tyres are heard, u/s x 4096. To the other side it is one less, which nobody hears.
const SQUEALS: i32 = 0x1666;

/// Slower than this backwards, u/s x 4096, a car may only be shaking.
const BACKWARDS: i32 = 0x1000;

/// Whether a car that has moved by `moved` was slowed by its brake. `foreseen`: without a pedal, and with the brake. A guess, and not a good one
/// (`docs/formats/car-effects.md` 5): with gas and brake together a car hardly gets slower.
fn is_nearer_to_the_brake(moved: Vec3, [without, with]: [Vec3; 2]) -> bool {
    /// The least difference the brake has to make, u/s x 4096: more than a recording cuts off.
    const TELLS: i64 = 200;
    let axis = sub(with, without).map(i64::from);
    let far: i64 = axis.iter().map(|v| v * v).sum();
    let along = |k: usize| i64::from(moved[k] - without[k]) * axis[k];
    let part: i64 = (0..3).map(along).sum();
    far > TELLS * TELLS && part * 2 > far
}

fn squeals(side_speed: i32) -> bool {
    !(1 - SQUEALS..=SQUEALS).contains(&side_speed)
}

/// Puts the car of a recording onto its track and lets the physics move it by one step: what its wheels and corners meet then is what they
/// met in the recording, near enough.
struct Feel {
    world: World,
    state: State,
    crashes: Crashes,
    was_on_boost: bool,
    /// Its side speed after the record before, which is what the physics goes by in this one.
    side: i32,
    /// How it would have moved until now without a pedal since the record before, and with the brake.
    foreseen: Option<[Vec3; 2]>,
}

impl Feel {
    fn new(world: &World) -> Self {
        Self {
            world: world.clone(),
            state: world.start(Buttons::NONE),
            crashes: Crashes::default(),
            was_on_boost: false,
            side: 0,
            foreseen: None,
        }
    }

    /// Where the next step would take the car, as a speed: without a pedal, and with the brake.
    fn foresee(&self, m: &Moment, push: Vec3, steering: i32) -> Option<[Vec3; 2]> {
        let after = |brake: i32| {
            let mut s = self.state;
            s.car.body = m.frame;
            s.car.velocity = sub(m.velocity, push);
            s.car.speed = length(s.car.velocity);
            (s.car.steering, s.car.wanted_steering) = (steering, steering);
            (s.car.accelerator, s.car.brake) = (0, brake);
            s.race.shown = m.frame;
            step(&self.world, &mut s, Buttons::NONE, &mut ()).ok()?;
            Some(scale(
                sub(s.car.body.position, m.frame.position),
                REFRESH_RATE,
            ))
        };
        Some([after(0)?, after(ONE)?])
    }

    fn step(&mut self, m: &mut Moment, last_speed: i32, steering: i32) {
        let jump = m.put_back.is_some();
        let steps_in_air = self.state.car.steps_in_air;
        // One step back: the step then ends where the recording is, and its corners touch what they touched there.
        let mut from = m.frame;
        from.position = sub(from.position, scale(m.velocity, TICK));
        let mut car = CarState::at_rest(&from);
        // It moved by its speed and by what is left of the push that a wall or a landing gave it. Only the first counts for the tyres.
        let push = if jump { [0; 3] } else { self.state.car.push };
        car.push = push;
        car.velocity = sub(m.velocity, push);
        car.speed = length(car.velocity);
        car.on_ground = steps_in_air == 0;
        car.steps_in_air = steps_in_air;
        self.state.car = car;
        self.state.stopped = None;
        // Neither lines nor the end of the race: only the road matters.
        let race = &mut self.state.race;
        race.started = true;
        race.waiting_for_start = false;
        race.counting_down = false;
        race.clock = 0;
        race.over = false;
        race.finished = false;
        race.finish_noted = false;
        race.shown = m.frame;
        race.shown.position = sub(m.frame.position, scale(m.velocity, TICK));
        let mut w = Watch::default();
        let Ok(_) = step(&self.world, &mut self.state, Buttons::NONE, &mut w) else {
            // Six pieces are near: nothing is known here.
            self.state.near = self.world.start(Buttons::NONE).near;
            self.foreseen = None;
            return;
        };
        // The game has put it back onto the edge already, so here it never gets beyond it.
        w.at_edge |= [0, 2]
            .iter()
            .any(|&k| matches!(m.frame.position[k], WORLD_LOW | WORLD_HIGH));
        let car = &self.state.car;
        (m.on_tarmac, m.off_tarmac) = rear(car);
        // A car that only touches with a corner, or falls, does not squeal.
        // The push is an estimate, so it is a slide only if it is one with it and without it.
        let whole = dot(m.velocity, m.frame.left);
        let own = dot(sub(m.velocity, push), m.frame.left);
        let side = if (whole < 0) == (own < 0) {
            if whole.abs() < own.abs() { whole } else { own }
        } else {
            0
        };
        m.slides = squeals(self.side) && car.on_ground;
        m.side_speed = self.side;
        self.side = side;
        m.forward_speed = dot(m.velocity, m.frame.forward);
        m.touches = car.wheels.map(|w| w.touches);
        m.reverses = car.on_ground && m.forward_speed < -BACKWARDS;
        let foreseen = self.foreseen.take().filter(|_| !jump);
        m.brakes =
            m.forward_speed > 0 && foreseen.is_some_and(|f| is_nearer_to_the_brake(m.velocity, f));
        let stands_free = car.on_ground && w.corners == 0;
        if stands_free && m.forward_speed > ONE {
            self.foreseen = self.foresee(m, push, steering);
        }
        m.in_air = !car.on_ground;
        let on_boost = surface_under(car, SPEED_BOOST);
        m.boost = on_boost && !self.was_on_boost && !jump;
        self.was_on_boost = on_boost;
        m.on_loop = surface_under(car, LOOP);
        let crash = self.crashes.step(car, &w, (from.position, last_speed));
        m.crash = crash.filter(|_| !jump);
    }
}

// ---- what is heard of them ----

/// Steps that the DS's sound driver takes to begin a recording and to say that it is over. The logs allow 3.003 to 3.996.
const UNTIL_OVER: f64 = 3.5;

/// What the game's own files say about the sounds of a race.
#[derive(Clone, Debug)]
pub struct Rules {
    pub engine: EngineSounds,
    pub side: SideTables,
    /// The top speeds of the forward gears, u/s x 4096.
    pub gear_speeds: [i32; 6],
    /// How many steps each recording that does not repeat lasts.
    pub lengths: Vec<(Sound, u32)>,
}

impl Rules {
    pub fn new(engine: EngineSounds, side: SideTables, car: &CarParams) -> Self {
        Self {
            engine,
            side,
            gear_speeds: std::array::from_fn(|i| car.gears.get(i).map_or(0, |g| g.speed)),
            lengths: Vec::new(),
        }
    }

    /// Without it a recording is taken to last one second.
    #[must_use]
    pub fn with_length(mut self, sound: Sound, seconds: f64) -> Self {
        let steps = (seconds * tmds_core::ghosts::RECORDS_PER_SECOND + UNTIL_OVER).ceil();
        self.lengths.push((sound, steps as u32));
        self
    }

    fn length(&self, sound: Sound) -> u32 {
        let known = self.lengths.iter().find(|(s, _)| *s == sound);
        known.map_or(60, |(_, steps)| *steps)
    }
}

/// Which sounds of a car are wanted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// The three layers of its engine, by revolutions and gear, as for the player's own car.
    pub engine: bool,
    /// The simple engine the game gives to the nearest other car.
    pub near_engine: bool,
    pub skid: bool,
    pub crash: bool,
    pub horn: bool,
    pub checkpoint: bool,
    pub boost: bool,
}

impl Wanted {
    pub const ALL: Self = Self {
        engine: true,
        near_engine: false,
        skid: true,
        crash: true,
        horn: true,
        checkpoint: true,
        boost: true,
    };
}

/// A car in this step.
#[derive(Clone, Copy, Debug)]
pub struct CarNow<'a> {
    /// Tells it from the others, for as long as it takes part.
    pub id: u32,
    pub moment: &'a Moment,
    /// The horn that goes with its skin.
    pub horn: u8,
    pub wanted: Wanted,
    /// Its revolutions and gear are not known: they are made up from its speed.
    pub rpm_from_speed: bool,
}

/// Everything of one step.
#[derive(Clone, Copy, Debug)]
pub struct Scene<'a> {
    /// Where the ears are: a camera's own matrix.
    pub camera: &'a Frame,
    /// The speed they move with. As in the game that is the speed of the followed car, 0 for a camera that stands.
    pub camera_speed: i32,
    /// The first one is the one that is followed: the player's, for the game.
    pub cars: &'a [CarNow<'a>],
    /// The countdown's sound in this step.
    pub countdown: Option<Sound>,
    /// Which crash it is, 0 to 3. The game rolls a die.
    pub die: u8,
    /// How many steps ago the cars began to fade away, 0 in the first one of them: only at the finish of a puzzle (`PuzzleTestDrive::update`).
    pub fades: Option<i64>,
}

/// A sound in a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    /// Counts what was started. The same number is the same sound going on.
    pub play: u32,
    pub sound: Sound,
    /// 0 to 126, as the game hands it to its library.
    pub volume: u8,
    /// -126 (left) to 126.
    pub pan: i8,
    /// In 64ths of a semitone.
    pub pitch: i16,
}

/// `SoundSystem`'s slot.
#[derive(Clone, Copy, Debug)]
struct Playing {
    heard: Heard,
    since: u32,
    /// Ends at this frame by itself.
    ends: Option<u32>,
    /// Told to stop too soon after its start.
    stopping: bool,
}

/// `SoundSystem`: what is given to the library.
#[derive(Clone, Debug, Default)]
struct System {
    frame: u32,
    plays: u32,
    playing: Vec<Playing>,
}

/// The game's volume setting is the full 127, which makes 126 of 127.
fn applied(volume: i32) -> u8 {
    ((volume.clamp(0, 127) * 127 + 0x40) >> 7) as u8
}

impl System {
    fn play(&mut self, sound: Sound, rules: &Rules) -> u32 {
        let play = self.plays;
        self.plays += 1;
        self.playing.push(Playing {
            heard: Heard {
                play,
                sound,
                volume: applied(127),
                pan: 0,
                pitch: 0,
            },
            since: self.frame,
            ends: (!sound.is_loop()).then(|| self.frame + rules.length(sound).max(1)),
            stopping: false,
        });
        play
    }

    fn get(&mut self, play: Option<u32>) -> Option<&mut Playing> {
        let play = play?;
        self.playing.iter_mut().find(|p| p.heard.play == play)
    }

    /// A sound is heard for eight frames at least.
    fn stop(&mut self, play: u32) {
        let now = self.frame;
        self.playing.retain_mut(|p| {
            if p.heard.play != play {
                return true;
            }
            p.stopping = now - p.since < 8;
            p.stopping
        });
    }

    fn end_frame(&mut self) {
        self.frame += 1;
        let now = self.frame;
        self.playing
            .retain(|p| p.ends.is_none_or(|e| now < e) && !(p.stopping && now - p.since >= 8));
    }
}

/// `WorldSounds`' slot: a sound with a place.
#[derive(Clone, Copy, Debug)]
struct Placed {
    id: u32,
    sound: Sound,
    at: Vec3,
    volume: i32,
    /// As heard, before the volume setting.
    heard: i32,
    pan: i32,
    play: Option<u32>,
    /// Not looked at yet.
    fresh: bool,
}

/// Nearer than this a sound has its full volume, from the other one on it is silent (u).
const NEAR: i32 = 5;
const FAR: i32 = 100;

#[derive(Clone, Debug, Default)]
struct Places {
    next: u32,
    count: i32,
    all: Vec<Placed>,
}

impl Places {
    fn put(&mut self, sound: Sound, volume: i32) -> u32 {
        self.next += 1;
        self.all.push(Placed {
            id: self.next,
            sound,
            at: [0; 3],
            volume,
            heard: 0,
            pan: 0,
            play: None,
            fresh: true,
        });
        self.next
    }

    fn get(&mut self, id: Option<u32>) -> Option<&mut Placed> {
        let id = id?;
        self.all.iter_mut().find(|p| p.id == id)
    }

    fn has(&self, id: Option<u32>) -> bool {
        id.is_some_and(|id| self.all.iter().any(|p| p.id == id))
    }

    fn stop(&mut self, id: Option<u32>, system: &mut System) {
        let Some(i) = self.all.iter().position(|p| Some(p.id) == id) else {
            return;
        };
        let p = self.all.remove(i);
        if system.get(p.play).is_some()
            && let Some(play) = p.play
        {
            system.stop(play);
            self.count -= 1;
        }
    }

    /// `WorldSounds::update`. `most`: how many may sound at once.
    fn update(&mut self, camera: &Frame, system: &mut System, rules: &Rules, most: Option<i32>) {
        let mut ended = Vec::new();
        for p in &mut self.all {
            let plays = system.get(p.play).is_some();
            if !p.sound.is_loop() && !p.fresh && !plays {
                ended.push(p.id);
                self.count -= 1;
                continue;
            }
            let (distance, side) = heard_from(camera, p.at);
            let slope = 0x4000_0000 / (FAR - NEAR);
            let drop = i64::from(p.volume) * i64::from(distance - NEAR);
            let volume = match distance {
                ..=NEAR => p.volume,
                FAR.. => 0,
                _ => p.volume - ((drop * i64::from(slope)) >> 30) as i32,
            };
            if distance >= FAR {
                if !p.sound.is_loop() {
                    ended.push(p.id);
                    if let Some(play) = p.play.filter(|_| plays) {
                        system.stop(play);
                        self.count -= 1;
                    }
                } else if let Some(play) = p.play.take().filter(|_| plays) {
                    system.stop(play);
                    p.heard = 0;
                    p.fresh = false;
                    self.count -= 1;
                }
                continue;
            }
            let k = (side.unsigned_abs() >> 1) as usize;
            let factor = i64::from(rules.side.volume[k.min(64)]);
            p.heard = (((i64::from(volume << 12) * factor + 0x800) >> 12) as i32) >> 12;
            let pan = i32::from(rules.side.pan[k.min(64)]) << 1;
            p.pan = if side >= 0 { pan } else { -pan };
            p.fresh = false;
        }
        self.all.retain(|p| !ended.contains(&p.id));
        // The loudest first, in case there are too many.
        self.all.sort_by_key(|p| -p.heard);
        for p in &mut self.all {
            if p.heard > 0
                && system.get(p.play).is_none()
                && most.is_none_or(|most| self.count < most)
            {
                if p.play.is_none() {
                    self.count += 1;
                }
                p.play = Some(system.play(p.sound, rules));
            }
            if let Some(s) = system.get(p.play) {
                s.heard.pan = p.pan as i8;
                s.heard.volume = applied(p.heard);
            }
        }
    }
}

/// `CarAudioVoice`: one sound of a car.
#[derive(Clone, Copy, Debug, Default)]
struct Voice {
    at: Option<u32>,
    volume: i32,
    offset: Vec3,
}

impl Voice {
    fn start(&mut self, sound: Sound, places: &mut Places) {
        self.at = Some(places.put(sound, self.volume));
    }

    fn stop(&mut self, places: &mut Places, system: &mut System) {
        places.stop(self.at, system);
        self.at = None;
    }

    fn set_volume(&self, volume: i32, places: &mut Places) {
        if let Some(p) = places.get(self.at) {
            p.volume = volume.clamp(0, 127);
        }
    }

    fn set_pitch(&self, pitch: i32, places: &mut Places, system: &mut System) {
        let play = places.get(self.at).and_then(|p| p.play);
        if let Some(s) = system.get(play) {
            s.heard.pitch = pitch.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
        }
    }

    fn follow(&self, car: Vec3, places: &mut Places) {
        if let Some(p) = places.get(self.at) {
            p.at = add(car, self.offset);
        }
    }
}

/// Revolutions and gear that are made up from a speed (`carAudioUpdateRpm`).
#[derive(Clone, Copy, Debug, Default)]
struct FromSpeed {
    smoothed: i32,
    rpm: i32,
    gear: i32,
}

impl FromSpeed {
    fn step(&mut self, speed: i32, gears: &[i32; 6]) {
        self.smoothed += mul(speed - self.smoothed, 41);
        let s = self.smoothed;
        if s < 0x19A {
            (self.gear, self.rpm) = (0, 7000);
        } else {
            let gear = gears.iter().position(|g| s < *g).unwrap_or(5);
            let high = gears[gear];
            let low = if gear == 0 { 0 } else { gears[gear - 1] };
            let part = if high == low {
                0
            } else {
                div(s - low, high - low)
            };
            let target = (mul(part, 2000 << 12) + (7000 << 12)) >> 12;
            self.gear = gear as i32 + 1;
            // It falls more slowly than it rises, but for the first gear.
            let share = if gear > 0 && target <= self.rpm {
                0x333
            } else {
                0x800
            };
            self.rpm += mul(target - self.rpm, share);
        }
        self.rpm = if self.rpm < 800 { 800 } else { self.rpm - 800 };
    }
}

/// The sounds of one car, as the game has them for the player's own (`CarAudio`).
#[derive(Clone, Debug, Default)]
struct Room {
    id: u32,
    /// `PlayerCar::rpm`, which follows the gearbox.
    rpm: i32,
    from_speed: FromSpeed,
    engine: [Voice; 3],
    skids: [Voice; 2],
    crashes: [Voice; 4],
    horn: Voice,
}

/// The one other car that is heard.
#[derive(Clone, Debug)]
struct Other {
    from_speed: FromSpeed,
    idling: bool,
    rev_volume: i32,
    /// Idle and driving.
    voices: [Voice; 2],
}

impl Default for Other {
    fn default() -> Self {
        Self {
            from_speed: FromSpeed::default(),
            idling: true,
            rev_volume: 0,
            voices: [Voice::default(); 2],
        }
    }
}

/// The volume every car sound is capped at (`CarAudio::volume`). The game fades it where a race begins or is left, which nobody hears here, and at the finish of
/// a puzzle.
const FULL: i32 = 127;

/// That volume after so many steps of `carAudioFadeOut(30)`, the first one being 0: silence after 32.
fn faded(steps: Option<i64>) -> i32 {
    const FRAMES: i64 = 30;
    let full = i64::from(FULL);
    let gone = steps.map_or(0, |n| n.clamp(-1, full) + 1) * (full / FRAMES);
    (full - gone).max(0) as i32
}
/// What a skid gains and loses per step.
const SKID_STEP: i32 = 18;

/// See the module's text.
#[derive(Clone, Debug)]
pub struct Ears {
    rules: Rules,
    car: Environment,
    system: System,
    places: Places,
    rooms: Vec<Room>,
    other: Other,
    /// How many sounds with a place there can be at once: 8 in the game, `None` without a limit.
    pub most: Option<i32>,
}

impl Ears {
    pub fn new(rules: Rules, car: Environment) -> Self {
        Self {
            rules,
            car,
            system: System::default(),
            places: Places::default(),
            rooms: Vec::new(),
            other: Other::default(),
            most: Some(8),
        }
    }

    /// Forgets everything that sounds: another moment, or another race.
    pub fn silence(&mut self) {
        self.system.playing.clear();
        self.places.all.clear();
        self.places.count = 0;
        self.rooms.clear();
        self.other = Other::default();
    }

    /// Forgets the sounds that end by themselves: they began before anybody listened.
    pub fn forget_what_ends(&mut self) {
        self.system.playing.retain(|p| p.heard.sound.is_loop());
        self.places.all.retain(|p| p.sound.is_loop());
        self.places.count = self.places.all.iter().filter(|p| p.play.is_some()).count() as i32;
    }

    /// One step later. What is heard then; what was heard before and is not in it has ended.
    pub fn step(&mut self, scene: &Scene<'_>) -> Vec<Heard> {
        for c in scene.cars {
            if !self.rooms.iter().any(|r| r.id == c.id) {
                self.rooms.push(Room {
                    id: c.id,
                    // It stood with its engine running before.
                    rpm: c.moment.rpm,
                    ..Room::default()
                });
            }
        }
        // The cars are first, and then the volume falls (`carAudioUpdate`).
        let (before, now) = (faded(scene.fades.map(|n| n - 1)), faded(scene.fades));
        let mut rooms = std::mem::take(&mut self.rooms);
        rooms.retain_mut(|r| {
            let there = scene.cars.iter().any(|c| c.id == r.id);
            if !there {
                r.stop_all(&mut self.places, &mut self.system);
            }
            there
        });
        // In the game's order: the keys, the physics, the cars, the lines, the engines, the countdown.
        for (i, c) in scene.cars.iter().enumerate() {
            if let Some(r) = rooms.iter_mut().find(|r| r.id == c.id) {
                self.actions(r, c, scene.die, i == 0, before);
            }
        }
        self.nearest(scene, now);
        for c in scene.cars {
            if let Some(r) = rooms.iter_mut().find(|r| r.id == c.id) {
                self.own_engine(r, c, now);
            }
        }
        self.rooms = rooms;
        if let Some(sound) = scene.countdown {
            self.system.play(sound, &self.rules);
        }
        self.places
            .update(scene.camera, &mut self.system, &self.rules, self.most);
        self.system.end_frame();
        self.system.playing.iter().map(|p| p.heard).collect()
    }

    /// `most`: what a car's sound is capped at.
    fn actions(&mut self, r: &mut Room, c: &CarNow<'_>, die: u8, is_first: bool, most: i32) {
        let (places, system) = (&mut self.places, &mut self.system);
        let (m, w) = (c.moment, c.wanted);
        if m.put_back.is_some() {
            // `carAudioReset`.
            r.stop_all(places, system);
            if is_first {
                for v in &mut self.other.voices {
                    v.stop(places, system);
                }
                self.other = Other::default();
                // The other car idles at once, however fast it is, and the sound of that then fades.
                self.other.voices[0].start(Sound::Engine(self.car, 0), places);
            }
        }
        if m.horn && w.horn && !places.has(r.horn.at) {
            r.horn.volume = most;
            r.horn.start(Sound::Horn(c.horn), places);
        }
        if m.boost && w.boost {
            system.play(Sound::Boost(self.car), &self.rules);
        }
        // `LocalPlayer::update`: falling faster than rising.
        let share = if r.rpm > m.rpm { 0x4CD } else { 0x19A };
        r.rpm += mul(m.rpm - r.rpm, share);
        let slides = m.slides && w.skid;
        r.skid(0, slides && m.on_tarmac, most, places, system);
        r.skid(1, slides && m.off_tarmac, most >> 2, places, system);
        if let Some(crash) = m.crash.filter(|_| w.crash) {
            let which = if crash.at_edge { 0 } else { die & 3 };
            let v = &mut r.crashes[usize::from(which)];
            if !places.has(v.at) {
                v.volume = i32::from(crash.volume).min(most);
                v.start(Sound::Crash(which), places);
                v.offset = crash.offset;
            }
        }
        if m.checkpoint && w.checkpoint {
            system.play(Sound::Checkpoint(self.car), &self.rules);
        }
    }

    /// `carAudioUpdate`'s part of the other cars, `carAudioUpdateCar`.
    fn nearest(&mut self, scene: &Scene<'_>, most: i32) {
        let ears = scene.camera.position;
        let squared = |c: &CarNow<'_>| -> i64 {
            let d = sub(c.moment.frame.position, ears);
            d.iter()
                .map(|&v| (i64::from(v) * i64::from(v) + 0x800) >> 12)
                .sum()
        };
        let there = scene.cars.iter().filter(|c| c.wanted.near_engine);
        let nearest = there.min_by_key(|c| (squared(c), c.id));
        let (places, system, o) = (&mut self.places, &mut self.system, &mut self.other);
        let Some(c) = nearest else {
            for v in &mut o.voices {
                v.stop(places, system);
            }
            *o = Other::default();
            return;
        };
        let at = c.moment.frame.position;
        o.from_speed.step(c.moment.speed, &self.rules.gear_speeds);
        o.idling = o.from_speed.gear == 0;
        let doppler = doppler(c.moment, ears, scene.camera_speed);
        let [idle, driving] = &mut o.voices;
        if o.idling {
            if o.rev_volume == 0 {
                driving.stop(places, system);
            }
            if !places.has(idle.at) {
                idle.start(Sound::Engine(self.car, 0), places);
                // Of the other sound, as in the game: the one that is meant does not play yet.
                driving.set_pitch(doppler, places, system);
            }
            o.rev_volume = (o.rev_volume - 1).max(0);
        } else {
            let pitch = (o.from_speed.rpm * 800 / 8200 - 500).min(300);
            if places.has(driving.at) {
                driving.set_pitch(pitch + doppler, places, system);
            } else {
                driving.start(Sound::Engine(self.car, 2), places);
            }
            o.rev_volume = (o.rev_volume + 1).min(most);
        }
        idle.follow(at, places);
        driving.follow(at, places);
        // One that comes to rest while all fade: in the game no puzzle has another car.
        driving.set_volume(o.rev_volume.min(most), places);
        if places.has(idle.at) {
            idle.set_volume(most - o.rev_volume / 2, places);
            idle.set_pitch(doppler, places, system);
            if o.rev_volume == most {
                idle.stop(places, system);
            }
        }
    }

    /// `carAudioUpdateEngine`, and the places of the car's other sounds.
    fn own_engine(&mut self, r: &mut Room, c: &CarNow<'_>, most: i32) {
        let (places, system) = (&mut self.places, &mut self.system);
        let m = c.moment;
        // A little in front of the car's middle.
        let at = add(m.frame.position, scale(m.frame.forward, 0x19A));
        let (rpm, gear) = if c.rpm_from_speed {
            r.from_speed.step(m.speed, &self.rules.gear_speeds);
            (r.from_speed.rpm, r.from_speed.gear)
        } else {
            (r.rpm >> 12, m.gear)
        };
        let e = &self.rules.engine;
        let gear = usize::try_from(gear).map_or(e.reverse, |g| g.saturating_sub(1).min(5));
        let rpm = rpm.min(e.max_rpm);
        for (i, v) in r.engine.iter_mut().enumerate() {
            let range = &e.gears[gear][i];
            if !c.wanted.engine || rpm > range.release || rpm < range.start {
                v.volume = 0;
                v.stop(places, system);
                continue;
            }
            if !places.has(v.at) {
                v.start(Sound::Engine(self.car, i as u8), places);
            }
            let share = |part: i32, of: i32| range.max_volume * part / of.max(1);
            v.volume = if rpm < range.sustain {
                share(rpm - range.start, range.sustain - range.start)
            } else if rpm > range.decay {
                share(range.release - rpm, range.release - range.decay)
            } else {
                range.max_volume
            };
            v.volume = v.volume.min(most);
            v.set_volume(v.volume, places);
            v.set_pitch(v.volume * 3, places, system);
            v.follow(at, places);
        }
        for v in r.skids.iter().chain(&r.crashes).chain([&r.horn]) {
            if v.volume >= most {
                v.set_volume(most, places);
            }
            v.follow(at, places);
        }
    }
}

impl Room {
    fn stop_all(&mut self, places: &mut Places, system: &mut System) {
        // Not the horn: `carAudioStopAll` forgets it.
        for v in self
            .skids
            .iter_mut()
            .chain(&mut self.crashes)
            .chain(&mut self.engine)
        {
            v.stop(places, system);
        }
    }

    /// `carAudioUpdateSkids`, for one of the two.
    fn skid(&mut self, i: usize, on: bool, most: i32, places: &mut Places, system: &mut System) {
        let v = &mut self.skids[i];
        if on {
            v.volume = (v.volume + SKID_STEP).min(most);
            if places.has(v.at) {
                v.set_volume(v.volume, places);
            } else {
                v.volume = 0;
                let sound = [Sound::SkidTarmac, Sound::SkidOther][i];
                v.start(sound, places);
            }
        } else if places.has(v.at) {
            v.volume -= SKID_STEP;
            if v.volume <= 0 {
                v.stop(places, system);
                v.volume = 0;
            } else {
                v.set_volume(v.volume, places);
            }
        }
    }
}

/// `carAudioUpdateDoppler`: how much higher a car sounds that comes nearer, in 64ths of a semitone.
fn doppler(m: &Moment, ears: Vec3, speed_of_ears: i32) -> i32 {
    const SOUND: i32 = 0x15_7000;
    let towards = unit(sub(ears, m.frame.position));
    let approach = mul(m.speed - speed_of_ears, dot(m.frame.forward, towards));
    let ratio = if approach == SOUND {
        0
    } else {
        div(SOUND, SOUND - approach)
    };
    (ratio - ONE) >> 2
}

#[cfg(test)]
mod tests {
    use tmds_core::sound::EngineRange;

    use super::*;

    fn ears() -> Ears {
        let layer = EngineRange {
            max_volume: 100,
            start: 0,
            sustain: 0,
            decay: 20_000,
            release: 20_000,
        };
        let never = EngineRange {
            start: 30_000,
            ..layer
        };
        let engine = EngineSounds {
            max_rpm: 10_000,
            reverse: 0,
            gears: [[layer, never, never]; 6],
        };
        let rules = Rules {
            engine,
            side: SideTables::made_up(),
            gear_speeds: [10, 20, 30, 40, 50, 60].map(|v| v << 12),
            lengths: Vec::new(),
        };
        Ears::new(rules, Environment::Stadium)
    }

    /// The player at rest, and another car beside it with this speed.
    fn step(e: &mut Ears, own: &Moment, speed: i32) -> Vec<Heard> {
        step_fading(e, own, speed, None)
    }

    fn step_fading(e: &mut Ears, own: &Moment, speed: i32, fades: Option<i64>) -> Vec<Heard> {
        let mut other = Moment::standing(Frame {
            position: [3 << 12, 0, 8 << 12],
            ..Frame::LEVEL
        });
        other.speed = speed;
        let car = |id, moment, wanted| CarNow {
            id,
            moment,
            horn: 0,
            wanted,
            rpm_from_speed: false,
        };
        let near = Wanted {
            near_engine: true,
            ..Wanted::default()
        };
        e.step(&Scene {
            camera: &Frame::LEVEL,
            camera_speed: 0,
            cars: &[car(0, own, Wanted::ALL), car(1, &other, near)],
            countdown: None,
            die: 1,
            fades,
        })
    }

    /// At the finish of a puzzle every sound of a car goes down by 4 of 127 in each step and is gone after 32, whenever it began. Elsewhere none does.
    #[test]
    fn the_cars_fade_away_at_the_finish_of_a_puzzle() {
        assert_eq!([None, Some(-5), Some(-1)].map(faded), [127; 3]);
        let after = [0, 1, 30, 31, 32, i64::MAX].map(|n| faded(Some(n)));
        assert_eq!(after, [123, 119, 3, 0, 0, 0]);
        let loud = Moment {
            rpm: 5000 << 12,
            slides: true,
            horn: true,
            ..Moment::standing(Frame::LEVEL)
        };
        let crash = Moment {
            crash: Some(Crash {
                volume: 127,
                offset: [0; 3],
                at_edge: false,
            }),
            ..loud
        };
        for fades in [false, true] {
            let mut e = ears();
            for _ in 0..200 {
                step(&mut e, &loud, 100 << 12);
            }
            let mut last = 127;
            for n in 0..40 {
                // One that begins on the way is no louder than the others.
                let own = if n == 10 { &crash } else { &loud };
                let now = step_fading(&mut e, own, 100 << 12, fades.then_some(n));
                let loudest = now.iter().map(|h| i32::from(h.volume)).max();
                let loudest = loudest.expect("sounds");
                if fades {
                    let most = i32::from(applied(faded(Some(n))));
                    assert!(loudest <= last && loudest <= most, "{n}: {loudest}");
                    assert_eq!(loudest == 0, n >= 31, "{n}: {loudest}");
                } else {
                    assert!(loudest > 90, "{n}: {loudest}");
                }
                last = loudest;
            }
        }
    }

    fn engines(all: &[Heard], layer: u8, but: u32) -> Vec<Heard> {
        let is = |h: &&Heard| h.sound == Sound::Engine(Environment::Stadium, layer);
        all.iter()
            .filter(is)
            .filter(|h| h.play != but)
            .copied()
            .collect()
    }

    /// X and Y begin all sounds anew, that of the other car's idling engine at once and however fast it is. It then fades.
    #[test]
    fn after_a_reset_the_other_car_idles_for_a_moment() {
        let still = Moment::standing(Frame::LEVEL);
        let mut e = ears();
        let own = step(&mut e, &still, 0);
        let own = engines(&own, 0, u32::MAX)
            .last()
            .expect("the own engine")
            .play;
        for _ in 0..200 {
            step(&mut e, &still, 40 << 12);
        }
        let now = step(&mut e, &still, 40 << 12);
        assert!(engines(&now, 2, own).len() == 1 && engines(&now, 0, own).is_empty());
        let x = Moment {
            put_back: Some(PutBack::Checkpoint),
            ..still
        };
        let now = step(&mut e, &x, 40 << 12);
        let first = engines(&now, 0, u32::MAX);
        assert_eq!(first.len(), 2, "its idling, and the own engine anew");
        let mut volumes = Vec::new();
        for _ in 0..140 {
            let now = step(&mut e, &still, 40 << 12);
            volumes.push(engines(&now, 0, u32::MAX).len());
        }
        let until = volumes.iter().position(|n| *n == 1).expect("it ends");
        assert!((120..=130).contains(&until), "after two seconds: {until}");
    }

    /// In the game the horn's key is read after X and Y, and the car is driven after all three.
    #[test]
    fn a_horn_and_a_crash_in_the_step_of_a_reset_are_heard() {
        let mut e = ears();
        let crash = Some(Crash {
            volume: 100,
            offset: [0; 3],
            at_edge: false,
        });
        let first = Moment {
            crash,
            ..Moment::standing(Frame::LEVEL)
        };
        let before = step(&mut e, &first, 0);
        let is_crash = |h: &&Heard| h.sound == Sound::Crash(1);
        let old = before.iter().find(is_crash).expect("a crash").play;
        for _ in 0..10 {
            step(&mut e, &Moment::standing(Frame::LEVEL), 0);
        }
        let all_at_once = Moment {
            put_back: Some(PutBack::Start),
            horn: true,
            ..first
        };
        let now = step(&mut e, &all_at_once, 0);
        assert!(now.iter().any(|h| h.sound == Sound::Horn(0)));
        let new = now.iter().find(is_crash).expect("the new crash").play;
        assert_ne!(new, old);
        assert!(now.iter().all(|h| h.play != old), "the old one is over");
    }

    /// When a car stops, the game gives the idling engine's first pitch to the sound of driving, which is still fading.
    #[test]
    fn a_car_that_stops_takes_its_pitch_to_the_wrong_sound() {
        let still = Moment::standing(Frame::LEVEL);
        let mut e = ears();
        step(&mut e, &still, 0);
        for _ in 0..400 {
            step(&mut e, &still, 40 << 12);
        }
        let mut last = 0;
        for i in 0.. {
            assert!(i < 2000, "it never idles");
            let now = step(&mut e, &still, 0);
            let driving = engines(&now, 2, u32::MAX)[0];
            if engines(&now, 0, u32::MAX).len() == 2 {
                assert_ne!(last, 0);
                assert_eq!(driving.pitch, 0, "no Doppler effect at rest");
                return;
            }
            last = driving.pitch;
        }
    }
}
