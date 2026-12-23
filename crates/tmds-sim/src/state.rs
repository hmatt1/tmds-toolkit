//! Everything that can influence what happens next (`docs/formats/physics.md` 4). Plain numbers without pointers: copying a
//! [`State`] saves it, and assigning the copy restores it.
//!
//! What a step works out and uses only within itself is not here; a [`crate::Trace`] shows it.

use std::hash::{Hash, Hasher};

use crate::Stop;
use crate::buttons::Buttons;
use crate::map::{MAX_TRIGGERS, TrackMap};
use crate::math::{Frame, ONE, Vec3};
use crate::near::NearPieces;

/// A wheel and the ground under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Wheel {
    pub touches: bool,
    /// The direction of the ground when the ray last hit something.
    pub ground: Vec3,
    /// How far the spring is pressed, in u. The step works it out anew, but a ghost records the last one.
    pub compression: i32,
    /// The surface the ray hit in the last step. In the air 0, tarmac.
    pub surface: i32,
}

/// Turning in the air (after more than 8 steps without ground). Only the first side held counts until the car lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct AirTurn {
    pub active: bool,
    pub left: bool,
    pub right: bool,
    /// What the next step with the button held adds to the spin.
    pub step: i32,
    /// The velocity when it began. Slowing down in the air never turns the car's movement round.
    pub start_velocity: Vec3,
}

/// The car: its motion, its contact with the ground, its driver's wishes and its engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CarState {
    // ---- motion (4.1) ----
    pub body: Frame,
    /// In u/s.
    pub velocity: Vec3,
    /// How fast the car turns about the world's axes, in rad/s.
    pub spin: Vec3,
    /// Walls push the car away with this extra velocity, which fades by 5 % per step.
    pub push: Vec3,
    /// The length of the velocity after the last move. Rules that ask for the speed use this one.
    pub speed: i32,
    /// Which part of the body's frame is repaired next (0..3): each step mends one rounding error.
    pub row_to_repair: u8,

    // ---- wheels and ground (4.2) ----
    pub on_ground: bool,
    pub wheels: [Wheel; 4],
    /// The mean direction of the ground under the wheels. Kept in the air.
    pub ground_direction: Vec3,
    pub steps_on_ground: i32,
    pub steps_in_air: i32,
    pub upside_down: bool,
    /// The height at which a car on its roof is stopped.
    pub floor_under_roof: i32,
    pub resting_on_roof: bool,
    pub steps_on_half_loop: i32,

    // ---- driver and engine (4.3) ----
    /// 0 to 1.0. What the driver held one update ago, as is the brake and the wanted steering.
    pub accelerator: i32,
    pub brake: i32,
    /// 1.0 left, 0, or -1.0 right.
    pub wanted_steering: i32,
    /// Where the steering is: it follows the wanted one.
    pub steering: i32,
    /// The steering as the brakes feel it: it follows slowly.
    pub slowed_steering: i32,
    /// Only for spring steering, which no car of the game has.
    pub steering_spring_speed: i32,
    /// What the engine is asked for: forward above 0, backwards or braking below.
    pub drive: i32,
    /// The part of the grip lost by braking in a turn.
    pub lost_grip: i32,
    /// Collected while sliding, given back as speed when the steering is straightened.
    pub slide_energy: i32,
    /// The engine's pull is multiplied by this: 1.0, more on a boost, less and less on a speed trap.
    pub pull_factor: i32,
    pub on_trap: bool,
    /// The drive when the car touched the trap. The trap holds it.
    pub kept_drive: i32,
    /// -1 is reverse, 1 the first gear.
    pub gear: i32,
    /// Seconds without pull after changing up.
    pub shift_pause: i32,
    /// How long the car has been asked to change between forward and reverse. Not cleared when the button is let go.
    pub direction_hold_time: i32,
    pub air_turn: AirTurn,
    /// The drawn body's lean in a turn, in radians. A ghost records it.
    pub lean: i32,
}

impl CarState {
    /// `CarPhysics::reset`, then `setMatrix` (9.1): a car at rest at `place`, before the 16 steps in which it settles.
    pub fn at_rest(place: &Frame) -> Self {
        Self {
            body: *place,
            velocity: [0; 3],
            spin: [0; 3],
            push: [0; 3],
            speed: 0,
            row_to_repair: 0,
            // `setMatrix` says so, wherever the car is.
            on_ground: true,
            wheels: [Wheel::default(); 4],
            ground_direction: [0, ONE, 0],
            steps_on_ground: 0,
            steps_in_air: 0,
            upside_down: false,
            floor_under_roof: 0,
            resting_on_roof: false,
            steps_on_half_loop: 0,
            accelerator: 0,
            brake: 0,
            wanted_steering: 0,
            steering: 0,
            slowed_steering: 0,
            steering_spring_speed: 0,
            // The game leaves the old drive, but the first step sets it before anything reads it.
            drive: 0,
            lost_grip: 0,
            slide_energy: 0,
            pull_factor: ONE,
            on_trap: false,
            kept_drive: 0,
            gear: 1,
            shift_pause: 0,
            direction_hold_time: 0,
            // The game leaves the old sides and velocity too; they are set when the turning begins.
            air_turn: AirTurn::default(),
            lean: 0,
        }
    }
}

/// What a checkpoint or finish line knows of the car.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TriggerState {
    /// On which side of its plane the car was: -1, 0, 1.
    pub side: i8,
    /// The car went through in the last update.
    pub inside: bool,
    /// A checkpoint that still counts. Never set for a finish line.
    pub armed: bool,
}

const UNUSED_TRIGGER: TriggerState = TriggerState {
    side: 0,
    inside: false,
    armed: false,
};

/// The race around the car (4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RaceState {
    /// Where the car was last shown: ghosts record this place, and the movement since then is the speed on the display.
    pub shown: Frame,
    /// The countdown is over and the pedals work.
    pub started: bool,
    /// The race clock at the finish with its lowest five bits cleared, as the car gets it; 0 before. The pedals stop working
    /// when it is not 0.
    pub finish_time: i32,
    /// Seconds: down to 0 in the countdown, then up.
    pub clock: i32,
    pub counting_down: bool,
    pub clock_runs: bool,
    /// The last countdown has not reached 0 yet.
    pub waiting_for_start: bool,
    pub checkpoints_passed: u32,
    pub laps_left: i32,
    /// The first crossing of a line that ends laps only leaves the start.
    pub skip_first_crossing: bool,
    pub finished: bool,
    pub finish_noted: bool,
    /// Frames left until the race ends for good.
    pub run_out: i32,
    pub restart_allowed: bool,
    pub over: bool,
    /// The piece X puts the car back to.
    pub respawn_piece: u8,
    pub last_checkpoint_piece: u8,
    pub respawn_count: u32,
    pub(crate) triggers: [TriggerState; MAX_TRIGGERS],
}

impl RaceState {
    /// The checkpoints and finish lines, in the order of [`TrackMap::triggers`].
    pub fn triggers(&self, map: &TrackMap) -> &[TriggerState] {
        &self.triggers[..map.triggers.len()]
    }

    /// To set a state by hand.
    pub fn triggers_mut(&mut self, map: &TrackMap) -> &mut [TriggerState] {
        &mut self.triggers[..map.triggers.len()]
    }

    pub(crate) fn before_the_race(map: &TrackMap) -> Self {
        Self {
            shown: Frame::LEVEL,
            started: false,
            finish_time: 0,
            clock: 0,
            counting_down: false,
            clock_runs: false,
            waiting_for_start: true,
            checkpoints_passed: 0,
            laps_left: map.laps,
            skip_first_crossing: true,
            finished: false,
            finish_noted: false,
            run_out: 100,
            restart_allowed: true,
            over: false,
            respawn_piece: map.start,
            last_checkpoint_piece: map.start,
            respawn_count: 0,
            triggers: [UNUSED_TRIGGER; MAX_TRIGGERS],
        }
    }
}

/// A whole moment of a drive. The same [`crate::World`], state and buttons always give the same next state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct State {
    pub car: CarState,
    pub near: NearPieces,
    pub race: RaceState,
    /// The buttons of the last update, for "pressed just now".
    pub buttons_before: Buttons,
    /// Set when the simulation had to stop. No step goes on from such a state.
    pub stopped: Option<Stop>,
}

impl State {
    /// A number made from the whole state, the same on every computer. Two different states have the same one only by a chance
    /// of about 1 in 2^64, so it can check that a replay still follows its recording.
    pub fn hash64(&self) -> u64 {
        let mut h = StableHasher(0xCBF2_9CE4_8422_2325);
        self.hash(&mut h);
        h.finish()
    }
}

/// Hashes whole numbers independently of the computer: the standard library's default hasher may change, and `usize` has
/// another size on the web.
struct StableHasher(u64);

impl StableHasher {
    #[inline]
    fn word(&mut self, v: u64) {
        self.0 = (self.0 ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 ^= self.0 >> 29;
    }
}

impl Hasher for StableHasher {
    fn finish(&self) -> u64 {
        let mut h = self.0;
        h = (h ^ (h >> 32)).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        h ^ (h >> 32)
    }
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let mut b = [0; 8];
            b[..c.len()].copy_from_slice(c);
            self.word(u64::from_le_bytes(b));
        }
    }
    fn write_u8(&mut self, v: u8) {
        self.word(u64::from(v));
    }
    fn write_u16(&mut self, v: u16) {
        self.word(u64::from(v));
    }
    fn write_u32(&mut self, v: u32) {
        self.word(u64::from(v));
    }
    fn write_i8(&mut self, v: i8) {
        self.word(v as u64);
    }
    fn write_i32(&mut self, v: i32) {
        self.word(v as u64);
    }
    fn write_usize(&mut self, v: usize) {
        self.word(v as u64);
    }
    fn write_isize(&mut self, v: isize) {
        self.word(v as i64 as u64);
    }
}
