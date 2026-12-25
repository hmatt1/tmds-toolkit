//! One whole update of a race (`docs/formats/physics.md` 3, 8, 9): `updateRace` and the race state's few lines after it.

use tmds_core::ghosts::{CarSample, REFRESH_RATE, trigger_look_ahead};

use crate::buttons::Buttons;
use crate::car::CarModel;
use crate::map::{NO_PIECE, TrackMap};
use crate::math::{Frame, ONE, STEP_TIME, add, length, scale, sub, unit};
use crate::near::NearPieces;
use crate::physics::{StepValues, step_car};
use crate::state::{CarState, RaceState, State, TriggerState};
use crate::trace::{Detail, Stage, Trace};
use crate::{Rules, Stop, World, from_here};

/// The countdown: 3 seconds.
const COUNTDOWN: i32 = 3 * ONE;
/// The steps in which a car settles after a reset.
const SETTLING_STEPS: u8 = 16;

/// What an update did that a player hears or sees at once. It costs nothing, unlike a trace with details.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Events {
    /// X or Y put the car back.
    pub put_back: Option<PutBack>,
    /// The horn sounds: R was pressed, not only held, and X and Y are taken at this moment (not in the run-out).
    pub horn: bool,
    /// "Go": the pedals work from the next update on, and the clock is at 0.
    pub started: bool,
    /// The checkpoints that counted, as bits: bit `i` for [`TrackMap::triggers`]`[i]`. Almost always one at most.
    pub checkpoints: u64,
    /// Laps that ended, the last one not included: that is the finish.
    pub laps_ended: u8,
    /// The lap the car is in after this update, from 0.
    pub lap: i32,
    /// The race clock at which checkpoints, laps and the finish of this update count. Seconds x 4096.
    pub time: i32,
    /// The finish time in full, in the update that notes it.
    pub finish: Option<i32>,
    /// The engine, the speeds and crashes of this update's step.
    pub step: StepValues,
}

/// Where the car was put back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PutBack {
    /// A new attempt begins: the clock and the recording too.
    Start,
    /// The last checkpoint. The clock runs on.
    Checkpoint,
}

/// All a run needs besides its track, car, rules and buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RunStart {
    /// The buttons held in the update before the run's first one: X and Y count when they are *pressed*.
    pub before: Buttons,
    /// The piece last seen ahead of the car before the reset, or [`NO_PIECE`]. A restart does not clear it, and at a few places it leaves a
    /// piece out of the collision world (collision.md 7).
    pub piece_ahead: u8,
}

impl Default for RunStart {
    /// The defined start: nothing pressed, nothing seen.
    fn default() -> Self {
        Self {
            before: Buttons::NONE,
            piece_ahead: NO_PIECE,
        }
    }
}

impl World {
    /// The laps of a drive on this track. A puzzle always has one (`EditorTestDrive::startTestDrive`).
    pub fn laps(&self) -> i32 {
        match self.rules {
            Rules::Puzzle => 1,
            _ if self.from.is_some() => 1,
            _ => self.track.laps,
        }
    }

    /// The state before the first update of a run.
    pub fn start_run(&self, start: &RunStart) -> State {
        let mut state = self.start(start.before);
        state.buttons_before = start.before;
        state.near.current = start.piece_ahead;
        state
    }

    /// The defined start of a run (9.4): the car settled on the start piece, the countdown at 3 seconds, nothing pressed.
    /// `buttons`: those held while the car settles; only a start in mid-air reads them.
    pub fn start(&self, buttons: Buttons) -> State {
        self.start_traced(buttons, &mut ())
    }

    pub fn start_traced<T: Trace>(&self, buttons: Buttons, trace: &mut T) -> State {
        let mut race = RaceState::before_the_race(&self.track);
        race.from = self.from.map_or([0; 3], |p| p.point());
        let mut state = State {
            car: CarState::at_rest(&Frame::LEVEL),
            near: NearPieces::default(),
            race,
            buttons_before: Buttons::NONE,
            stopped: None,
        };
        // Five empty slots: this cannot fail.
        let _ = restart(self, &mut state, true, buttons, trace);
        state
    }
}

/// One update with these buttons held. After an error the state stays where the simulation stopped, and every further step
/// gives the same error.
///
/// The state has to belong to this world: one from [`World::start`] or [`World::from_words`], or one [`World::check`] accepts. With another
/// it can panic, or drive on wrongly.
pub fn step<T: Trace>(
    world: &World,
    state: &mut State,
    buttons: Buttons,
    trace: &mut T,
) -> Result<Events, Stop> {
    step_frames(world, state, buttons, 1, trace)
}

/// [`step`] for an update that stands for `frames` pictures of the screen (1 to 4), as after a slow one: for following a trace of
/// the real game. In a single race only the run-out after the finish counts them (8.3); car and clock move by one step.
pub fn step_frames<T: Trace>(
    world: &World,
    state: &mut State,
    buttons: Buttons,
    frames: u8,
    trace: &mut T,
) -> Result<Events, Stop> {
    if let Some(stop) = state.stopped {
        return Err(stop);
    }
    let result = update(world, state, buttons, frames, trace);
    if let Err(stop) = result {
        state.stopped = Some(stop);
    }
    result
}

fn update<T: Trace>(
    world: &World,
    state: &mut State,
    buttons: Buttons,
    frames: u8,
    trace: &mut T,
) -> Result<Events, Stop> {
    if state.race.over {
        return Err(Stop::RaceOver);
    }
    // A puzzle's test drive does W9 and W10 first (`PuzzleTestDrive::update`), the others last.
    let puzzle = world.rules == Rules::Puzzle;
    let mut events = Events::default();
    if puzzle {
        events.started = count_down(state, trace);
        events.finish = finish(world.rules, state, frames, trace);
    }
    update_race(world, state, buttons, &mut events, trace)?;
    if !puzzle {
        events.started = count_down(state, trace);
        events.finish = finish(world.rules, state, frames, trace);
    }
    events.lap = world.laps().wrapping_sub(state.race.laps_left);
    Ok(events)
}

/// W1 to W8, `updateRace`.
fn update_race<T: Trace>(
    world: &World,
    state: &mut State,
    buttons: Buttons,
    events: &mut Events,
    trace: &mut T,
) -> Result<(), Stop> {
    let (track, car) = (&*world.track, &*world.car);
    let before = std::mem::replace(&mut state.buttons_before, buttons);
    // W1.
    if state.race.restart_allowed {
        events.horn = buttons.pressed(before, Buttons::HORN);
        events.put_back = restart_keys(world, state, buttons, before, trace)?;
    }
    trace.stage(Stage::RestartKeys, state);
    // W3: the place of the last update, and the lean, steering and springs of the last step.
    // The track editor records nothing. Here a whole test drive can become the author's ghost, but one from the middle never any.
    if state.race.started && world.from.is_none() {
        trace.record(&sample(car, state));
    }
    trace.stage(Stage::StepRecording, state);
    // W4.
    events.step = step_car(car, track, &state.near, &mut state.car, buttons, trace);
    // W5.
    apply_controls(state, buttons);
    let moved = sub(state.car.body.position, state.race.shown.position);
    let velocity = scale(moved, REFRESH_RATE);
    state.race.shown = state.car.body;
    if T::DETAILS {
        let speed = length(velocity);
        trace.detail(&Detail::Shown { velocity, speed });
    }
    trace.stage(Stage::PlayerUpdate, state);
    // W6.
    state
        .near
        .update(track, state.race.shown.position, velocity)?;
    trace.stage(Stage::RaceTrackUpdate, state);
    // W7.
    let ahead = scale(unit(velocity), trigger_look_ahead(track.environment));
    let point = add(state.race.shown.position, ahead);
    events.time = state.race.clock;
    for i in 0..track.triggers.len() {
        if enters(track, &mut state.race, i, point) {
            pass(world, state, i, events, trace);
        }
    }
    trace.stage(Stage::TriggerListUpdate, state);
    // W8.
    let race = &mut state.race;
    if race.clock_runs {
        race.clock = if race.counting_down {
            race.clock.wrapping_sub(STEP_TIME).max(0)
        } else {
            race.clock.wrapping_add(STEP_TIME)
        };
    }
    trace.stage(Stage::RaceHudUpdate, state);
    Ok(())
}

/// W9, `updateCountdown`. Whether the race starts.
fn count_down<T: Trace>(state: &mut State, trace: &mut T) -> bool {
    let race = &mut state.race;
    let mut started = false;
    if race.waiting_for_start {
        race.clock_runs = true;
        if race.clock == 0 {
            race.waiting_for_start = false;
            race.counting_down = false;
            race.started = true;
            started = true;
            if T::DETAILS {
                trace.detail(&Detail::Started);
            }
        }
    }
    trace.stage(Stage::UpdateCountdown, state);
    started
}

/// W10: the finish time, which it returns in the update that notes it, and the run-out (8.3).
fn finish<T: Trace>(rules: Rules, state: &mut State, frames: u8, trace: &mut T) -> Option<i32> {
    let race = &mut state.race;
    let mut time = None;
    if race.finished {
        if !race.finish_noted {
            race.finish_time = race.clock & !0x1F;
            race.finish_noted = true;
            time = Some(race.clock);
            if T::DETAILS {
                trace.detail(&Detail::Finished { time: race.clock });
            }
        }
        race.restart_allowed = false;
        race.run_out = race.run_out.wrapping_sub(frames.into());
        if race.run_out <= 0 {
            race.over = true;
            // Each kind of race leaves its own way.
            if rules == Rules::Race {
                race.restart_allowed = true;
            }
            if rules != Rules::TestDrive {
                race.finished = false;
            }
        }
    }
    trace.stage(Stage::Finish, state);
    time
}

/// What `CarRecording::writeFrame` reads (4.4).
fn sample(car: &CarModel, state: &State) -> CarSample {
    let n = &car.numbers;
    let drawn = |c: i32| {
        // In this order, as in the game.
        if c < n.wheel_travel_visual_min {
            n.wheel_travel_visual_min
        } else {
            c.min(n.wheel_travel_visual_max)
        }
    };
    CarSample {
        matrix: state.race.shown.into(),
        steering: state.car.steering,
        body_roll: state.car.lean,
        compression: state.car.wheels.map(|w| drawn(w.compression)),
    }
}

/// `applyControls` (5.2): what the driver holds now is what the next step uses.
fn apply_controls(state: &mut State, buttons: Buttons) {
    let pedals = state.race.started && state.race.finish_time == 0;
    let pedal = |b| if pedals && buttons.has(b) { ONE } else { 0 };
    state.car.accelerator = pedal(Buttons::ACCELERATE);
    state.car.brake = pedal(Buttons::BRAKE);
    state.car.wanted_steering = if buttons.has(Buttons::LEFT) {
        ONE
    } else if buttons.has(Buttons::RIGHT) {
        -ONE
    } else {
        0
    };
}

/// W1 (9.3).
fn restart_keys<T: Trace>(
    world: &World,
    state: &mut State,
    buttons: Buttons,
    before: Buttons,
    trace: &mut T,
) -> Result<Option<PutBack>, Stop> {
    let mut put_back = None;
    if buttons.pressed(before, Buttons::RESPAWN) {
        let race = &mut state.race;
        race.respawn_count = if race.checkpoints_passed != 0 {
            race.respawn_count.wrapping_add(1)
        } else {
            0
        };
        let last = world
            .track
            .pieces
            .get(usize::from(race.last_checkpoint_piece));
        let to_start = race.checkpoints_passed == 1 && last.is_some_and(|p| p.is_ring);
        if to_start {
            race.respawn_count = 0;
        }
        state.near.clear(&world.track);
        put_back = Some(restart(world, state, to_start, buttons, trace)?);
    }
    if buttons.pressed(before, Buttons::RESTART) {
        state.race.respawn_count = 0;
        state.near.clear(&world.track);
        put_back = Some(restart(world, state, true, buttons, trace)?);
    }
    Ok(put_back)
}

/// `RaceState::restart` (9.3), with the car's reset (9.1).
fn restart<T: Trace>(
    world: &World,
    state: &mut State,
    to_start: bool,
    buttons: Buttons,
    trace: &mut T,
) -> Result<PutBack, Stop> {
    let track = &*world.track;
    let to_start = to_start || state.race.checkpoints_passed == 0 || state.race.finished;
    if to_start {
        trace.record_begins();
        let race = &mut state.race;
        race.waiting_for_start = true;
        race.clock = COUNTDOWN;
        race.counting_down = true;
        race.clock_runs = true;
        race.checkpoints_passed = 0;
        race.laps_left = world.laps();
        // The game leaves the old one, and does not read it before the next checkpoint.
        race.last_checkpoint_piece = track.start;
        race.skip_first_crossing = true;
        race.respawn_piece = track.start;
        for (t, trigger) in race.triggers.iter_mut().zip(&track.triggers) {
            *t = TriggerState {
                side: 0,
                inside: false,
                armed: trigger.is_checkpoint(),
            };
        }
    }
    state.race.finished = false;
    if T::DETAILS {
        trace.detail(&Detail::PutBack { to_start });
    }
    let piece = state.race.respawn_piece;
    let (cell, place) = {
        let p = &track.pieces[usize::from(piece)];
        (p.cell, p.respawn.unwrap_or(Frame::LEVEL))
    };
    state.near.bring_in(track, piece, cell)?;
    put_car(world, state, &place, !to_start, buttons, trace);
    if let Some(from) = world.from {
        let place = from_here::find(track, &mut state.near, &mut state.race.from, from.turn)?;
        // The clock counts down, and nothing comes of it.
        state.race.waiting_for_start = false;
        put_car(world, state, &place, true, buttons, trace);
    }
    Ok(if to_start {
        PutBack::Start
    } else {
        PutBack::Checkpoint
    })
}

/// The car's reset at a place (9.1). `started`: the pedals work at once.
fn put_car<T: Trace>(
    world: &World,
    state: &mut State,
    place: &Frame,
    started: bool,
    buttons: Buttons,
    trace: &mut T,
) {
    let track = &*world.track;
    let race = &mut state.race;
    race.shown = *place;
    race.finish_time = 0;
    race.started = started;
    for (trigger, t) in track.triggers.iter().zip(&mut race.triggers) {
        t.side = trigger.side(place.position);
        t.inside = false;
    }
    let drive = state.car.drive;
    state.car = CarState::at_rest(place);
    state.car.drive = drive;
    for step in 0..SETTLING_STEPS {
        trace.settling(Some(step));
        step_car(
            &world.car,
            track,
            &state.near,
            &mut state.car,
            buttons,
            trace,
        );
    }
    trace.settling(None);
}

/// Whether the car just went through a checkpoint's or finish line's rectangle (`testPoint`).
fn enters(track: &TrackMap, race: &mut RaceState, i: usize, point: [i32; 3]) -> bool {
    let (trigger, t) = (&track.triggers[i], &mut race.triggers[i]);
    let side = trigger.side(point);
    let crossed = side != t.side && trigger.contains(point);
    t.side = side;
    let enters = crossed && !t.inside;
    t.inside = crossed;
    enters
}

/// W7 (8.1): the car went through trigger `i`.
fn pass<T: Trace>(world: &World, state: &mut State, i: usize, events: &mut Events, trace: &mut T) {
    let track = &*world.track;
    if world.from.is_some() {
        // `EditorTestDrive::onCheckpoint` and `onFinishLine` do nothing then; what the track itself notes nobody reads.
        if std::mem::take(&mut state.race.triggers[i].armed) {
            state.race.last_checkpoint_piece = track.triggers[i].piece;
        }
        return;
    }
    if !track.triggers[i].is_checkpoint() {
        cross_finish(track, state, events, trace);
    } else if std::mem::take(&mut state.race.triggers[i].armed) {
        events.checkpoints |= 1 << i;
        pass_checkpoint(track, state, track.triggers[i].piece, trace);
    }
}

/// `raceTrackOnCheckpoint`, `RaceState::onCheckpoint`, `localPlayerPassCheckpoint`.
fn pass_checkpoint<T: Trace>(track: &TrackMap, state: &mut State, piece: u8, trace: &mut T) {
    let race = &mut state.race;
    race.last_checkpoint_piece = piece;
    race.checkpoints_passed = race.checkpoints_passed.wrapping_add(1);
    if !track.pieces[usize::from(piece)].is_ring {
        race.respawn_piece = piece;
    }
    state.car.on_trap = false;
    if T::DETAILS {
        let time = race.clock;
        trace.detail(&Detail::Checkpoint { piece, time });
    }
}

/// `RaceState::onFinishLine`.
fn cross_finish<T: Trace>(track: &TrackMap, state: &mut State, events: &mut Events, trace: &mut T) {
    let race = &mut state.race;
    let finish = |race: &mut RaceState| {
        race.finished = true;
        race.clock_runs = false;
    };
    if !track.multilap {
        if race.checkpoints_passed == track.checkpoint_count {
            finish(race);
        }
        return;
    }
    if std::mem::take(&mut race.skip_first_crossing) {
        return;
    }
    if race.triggers(track).iter().any(|t| t.armed) {
        return;
    }
    race.laps_left = race.laps_left.wrapping_sub(1);
    if race.laps_left == 0 {
        finish(race);
    } else {
        events.laps_ended += 1;
        if T::DETAILS {
            let (left, time) = (race.laps_left, race.clock);
            trace.detail(&Detail::Lap { left, time });
        }
        pass_checkpoint(track, state, track.start, trace);
    }
    for (t, trigger) in state.race.triggers.iter_mut().zip(&track.triggers) {
        t.armed |= trigger.is_checkpoint();
    }
}
