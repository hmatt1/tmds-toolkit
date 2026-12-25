//! A [`State`] as a fixed list of numbers: to save it, to send it, and to compare drives across versions and computers.
//!
//! The list is written out here by hand, in an order that never changes (`docs/formats/studio-ghost.md` 2.5). What nothing will
//! read any more is 0 in it, so two states with the same list drive on the same way.

use crate::map::{NO_PIECE, TrackMap};
use crate::math::{Frame, Vec3};
use crate::near::{NearPieces, Shape};
use crate::state::{AirTurn, CarState, RaceState, State, TriggerState, Wheel};
use crate::{Buttons, Stop, World};

/// The version of the simulation's **numbers**. It goes up when the same start and buttons give another state, and only then: a
/// drive recorded with another version may differ when it is driven again.
pub const SIM_VERSION: u16 = 1;

/// Words of a car.
pub const CAR_WORDS: usize = 80;
/// Words of a race before its triggers.
pub const RACE_WORDS: usize = 29;

/// Why a list of numbers, or a state, does not fit a world: the first thing found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadState(pub &'static str);

impl std::fmt::Display for BadState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "this state does not belong to this track and car: {}",
            self.0
        )
    }
}

impl std::error::Error for BadState {}

fn put_frame(v: &mut Vec<i32>, f: &Frame) {
    for row in [f.left, f.up, f.forward, f.position] {
        v.extend(row);
    }
}

impl CarState {
    /// The car's 80 words.
    pub fn to_words(&self) -> [i32; CAR_WORDS] {
        let mut v = Vec::with_capacity(CAR_WORDS);
        put_frame(&mut v, &self.body);
        for vector in [self.velocity, self.spin, self.push] {
            v.extend(vector);
        }
        v.extend([self.speed, self.row_to_repair.into(), self.on_ground.into()]);
        for w in &self.wheels {
            // Only a wheel that touches has a ground.
            let ground = if w.touches { w.ground } else { [0; 3] };
            v.push(w.touches.into());
            v.extend(ground);
            v.extend([w.compression, w.surface]);
        }
        v.extend(self.ground_direction);
        // The floor is found anew whenever the car turns over, and the kept drive on the next trap.
        let floor = if self.upside_down {
            self.floor_under_roof
        } else {
            0
        };
        let kept = if self.on_trap { self.kept_drive } else { 0 };
        v.extend([
            self.steps_on_ground,
            self.steps_in_air,
            self.upside_down.into(),
            floor,
            self.resting_on_roof.into(),
            self.steps_on_half_loop,
            self.accelerator,
            self.brake,
            self.wanted_steering,
            self.steering,
            self.slowed_steering,
            self.steering_spring_speed,
            self.drive,
            self.lost_grip,
            self.slide_energy,
            self.pull_factor,
            self.on_trap.into(),
            kept,
            self.gear,
            self.shift_pause,
            self.direction_hold_time,
        ]);
        let a = if self.air_turn.active {
            self.air_turn
        } else {
            AirTurn::default()
        };
        v.extend([a.active.into(), a.left.into(), a.right.into(), a.step]);
        v.extend(a.start_velocity);
        v.push(self.lean);
        let mut out = [0; CAR_WORDS];
        out.copy_from_slice(&v);
        out
    }

    fn from_words(r: &mut Words<'_>) -> Result<Self, BadState> {
        Ok(Self {
            body: r.frame()?,
            velocity: r.vector()?,
            spin: r.vector()?,
            push: r.vector()?,
            speed: r.next()?,
            row_to_repair: r.small()?,
            on_ground: r.yes_or_no()?,
            wheels: {
                let mut wheels = [Wheel::default(); 4];
                for w in &mut wheels {
                    *w = Wheel {
                        touches: r.yes_or_no()?,
                        ground: r.vector()?,
                        compression: r.next()?,
                        surface: r.next()?,
                    };
                }
                wheels
            },
            ground_direction: r.vector()?,
            steps_on_ground: r.next()?,
            steps_in_air: r.next()?,
            upside_down: r.yes_or_no()?,
            floor_under_roof: r.next()?,
            resting_on_roof: r.yes_or_no()?,
            steps_on_half_loop: r.next()?,
            accelerator: r.next()?,
            brake: r.next()?,
            wanted_steering: r.next()?,
            steering: r.next()?,
            slowed_steering: r.next()?,
            steering_spring_speed: r.next()?,
            drive: r.next()?,
            lost_grip: r.next()?,
            slide_energy: r.next()?,
            pull_factor: r.next()?,
            on_trap: r.yes_or_no()?,
            kept_drive: r.next()?,
            gear: r.next()?,
            shift_pause: r.next()?,
            direction_hold_time: r.next()?,
            air_turn: AirTurn {
                active: r.yes_or_no()?,
                left: r.yes_or_no()?,
                right: r.yes_or_no()?,
                step: r.next()?,
                start_velocity: r.vector()?,
            },
            lean: r.next()?,
        })
    }
}

/// Takes numbers off the front of a list.
struct Words<'a>(&'a [i32]);

impl Words<'_> {
    fn next(&mut self) -> Result<i32, BadState> {
        let (first, rest) = self.0.split_first().ok_or(BadState("too few numbers"))?;
        self.0 = rest;
        Ok(*first)
    }
    fn vector(&mut self) -> Result<Vec3, BadState> {
        Ok([self.next()?, self.next()?, self.next()?])
    }
    fn frame(&mut self) -> Result<Frame, BadState> {
        Ok(Frame {
            left: self.vector()?,
            up: self.vector()?,
            forward: self.vector()?,
            position: self.vector()?,
        })
    }
    fn yes_or_no(&mut self) -> Result<bool, BadState> {
        match self.next()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(BadState("a truth value is neither 0 nor 1")),
        }
    }
    fn small<T: TryFrom<i32>>(&mut self) -> Result<T, BadState> {
        T::try_from(self.next()?).map_err(|_| BadState("a number is out of its range"))
    }
}

impl World {
    /// The state as numbers. [`World::from_words`] turns them back into a state that drives on in the same way.
    pub fn to_words(&self, s: &State) -> Vec<i32> {
        let track = &*self.track;
        let mut v = Vec::with_capacity(CAR_WORDS + RACE_WORDS + 3 * track.triggers.len() + 24);
        v.extend(s.car.to_words());
        let r = &s.race;
        put_frame(&mut v, &r.shown);
        // Only read to tell a ring that was the only checkpoint.
        let last = if r.checkpoints_passed == 1 {
            r.last_checkpoint_piece
        } else {
            0
        };
        v.extend([
            r.started.into(),
            r.finish_time,
            r.clock,
            r.counting_down.into(),
            r.clock_runs.into(),
            r.waiting_for_start.into(),
            r.checkpoints_passed as i32,
            r.laps_left,
            r.skip_first_crossing.into(),
            r.finished.into(),
            r.finish_noted.into(),
            r.run_out,
            r.restart_allowed.into(),
            r.respawn_piece.into(),
            last.into(),
            r.respawn_count as i32,
            r.over.into(),
        ]);
        for t in r.triggers(track) {
            v.extend::<[i32; 3]>([t.side.into(), t.inside.into(), t.armed.into()]);
        }
        v.extend(s.near.slots.map(i32::from));
        v.push(s.near.current.into());
        v.push(s.near.shapes().len() as i32);
        for shape in s.near.shapes() {
            v.extend::<[i32; 2]>([shape.body.into(), shape.placed_as.into()]);
        }
        v.push(s.buttons_before.0.into());
        v.push(match s.stopped {
            None => 0,
            Some(Stop::SixthNearPiece { piece }) => 1 + i32::from(piece),
            Some(Stop::RaceOver) => 1000,
            Some(Stop::Longest) => 1001,
        });
        v
    }

    /// The opposite of [`World::to_words`], checked with [`World::check`].
    pub fn from_words(&self, words: &[i32]) -> Result<State, BadState> {
        let track = &*self.track;
        let mut r = Words(words);
        let car = CarState::from_words(&mut r)?;
        let mut race = RaceState::before_the_race(track);
        race.from = self.from.map_or([0; 3], |p| p.point());
        race.shown = r.frame()?;
        race.started = r.yes_or_no()?;
        race.finish_time = r.next()?;
        race.clock = r.next()?;
        race.counting_down = r.yes_or_no()?;
        race.clock_runs = r.yes_or_no()?;
        race.waiting_for_start = r.yes_or_no()?;
        race.checkpoints_passed = r.next()? as u32;
        race.laps_left = r.next()?;
        race.skip_first_crossing = r.yes_or_no()?;
        race.finished = r.yes_or_no()?;
        race.finish_noted = r.yes_or_no()?;
        race.run_out = r.next()?;
        race.restart_allowed = r.yes_or_no()?;
        race.respawn_piece = r.small()?;
        race.last_checkpoint_piece = r.small()?;
        race.respawn_count = r.next()? as u32;
        race.over = r.yes_or_no()?;
        for t in race.triggers_mut(track) {
            *t = TriggerState {
                side: r.small()?,
                inside: r.yes_or_no()?,
                armed: r.yes_or_no()?,
            };
        }
        let mut slots = [NO_PIECE; 5];
        for s in &mut slots {
            *s = r.small()?;
        }
        let current = r.small()?;
        let count: u8 = r.small()?;
        let mut shapes = Vec::new();
        for _ in 0..count {
            shapes.push(Shape {
                body: r.small()?,
                placed_as: r.small()?,
            });
        }
        let near = NearPieces::from_parts(slots, current, &shapes)
            .ok_or(BadState("too many shapes near the car"))?;
        let buttons_before = Buttons(r.small()?);
        let stopped = match r.next()? {
            0 => None,
            1000 => Some(Stop::RaceOver),
            1001 => Some(Stop::Longest),
            p => Some(Stop::SixthNearPiece {
                piece: u8::try_from(p.wrapping_sub(1))
                    .map_err(|_| BadState("the reason of its end"))?,
            }),
        };
        if !r.0.is_empty() {
            return Err(BadState("too many numbers"));
        }
        let state = State {
            car,
            near,
            race,
            buttons_before,
            stopped,
        };
        self.check(&state)?;
        Ok(state)
    }

    /// Whether a state fits this track and car. A state of another world can name pieces that do not exist here, and then
    /// [`crate::step`] would panic or drive on wrongly. Every state that comes from [`World::start`] and [`crate::step`] in this
    /// world fits.
    pub fn check(&self, s: &State) -> Result<(), BadState> {
        let bad = |why| Err(BadState(why));
        let track: &TrackMap = &self.track;
        let piece = |p: u8| usize::from(p) < track.pieces.len();
        let piece_or_none = |p: u8| p == NO_PIECE || piece(p);
        if s.car.row_to_repair > 3 {
            return bad("the row to repair");
        }
        if self.car.gear(s.car.gear).is_none() {
            return bad("a gear the car does not have");
        }
        if s.car.wheels.iter().any(|w| !(-1..=11).contains(&w.surface)) {
            return bad("a surface that does not exist");
        }
        if !s.buttons_before.is_possible() {
            return bad("buttons that cannot be held together");
        }
        let r = &s.race;
        if !piece(r.respawn_piece) || !piece(r.last_checkpoint_piece) {
            return bad("a checkpoint piece that does not exist");
        }
        if track.pieces[usize::from(r.respawn_piece)].respawn.is_none() {
            return bad("a respawn at a piece without a place for it");
        }
        let (used, unused) = r.triggers.split_at(track.triggers.len());
        for (t, trigger) in used.iter().zip(&track.triggers) {
            if !(-1..=1).contains(&t.side) || t.armed && !trigger.is_checkpoint() {
                return bad("a checkpoint or finish line");
            }
        }
        if unused.iter().any(|t| *t != TriggerState::UNUSED) {
            return bad("more checkpoints than the track has");
        }
        let n = &s.near;
        if !n.slots.iter().all(|&p| piece_or_none(p)) || !piece_or_none(n.current) {
            return bad("a near piece that does not exist");
        }
        let near: Vec<u8> = n.slots.iter().copied().filter(|&p| p != NO_PIECE).collect();
        if (1..near.len()).any(|i| near[..i].contains(&near[i])) {
            return bad("a piece that is near twice");
        }
        let bodies: usize = near
            .iter()
            .map(|&p| track.pieces[usize::from(p)].bodies.len())
            .sum();
        if n.shapes().len() != bodies {
            return bad("shapes that do not belong to the near pieces");
        }
        for (i, shape) in n.shapes().iter().enumerate() {
            let (Some(body), Some(holder)) = (
                track.bodies.get(usize::from(shape.body)),
                track.bodies.get(usize::from(shape.placed_as)),
            ) else {
                return bad("a shape that does not exist");
            };
            if !near.contains(&body.piece) || body.mesh_name != holder.mesh_name {
                return bad("a shape in the wrong place");
            }
            for other in &n.shapes()[..i] {
                let same_mesh = track.bodies[usize::from(other.body)].mesh_name == body.mesh_name;
                if other.body == shape.body || same_mesh && other.placed_as != shape.placed_as {
                    return bad("two shapes that contradict each other");
                }
            }
        }
        match s.stopped {
            Some(Stop::SixthNearPiece { piece: p }) if !piece(p) => {
                bad("a stop at a piece that does not exist")
            }
            _ => Ok(()),
        }
    }

    /// A number made from all of [`World::to_words`], the same on every computer and in every version: the first 8 bytes of the
    /// SHA-1 over the words, little-endian. Ghost files hold it, so it never changes; another list of words would get another name.
    pub fn check_v1(&self, s: &State) -> u64 {
        let bytes: Vec<u8> = self
            .to_words(s)
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect();
        let sha1 = tmds_core::rom::sha1(&bytes);
        let mut first = [0; 8];
        first.copy_from_slice(&sha1[..8]);
        u64::from_le_bytes(first)
    }
}
