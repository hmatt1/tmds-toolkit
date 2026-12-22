//! Assembling a race car (`docs/formats/cars.md` §2.2-§2.5): a pose in, one world matrix per part out, with the
//! game's fixed-point rounding. A [`CarRig`] is made once per car; [`CarRig::assemble`] allocates nothing.

use super::CarError;
use super::figures::NotComputable;
use super::files::{Part, WheelId};
use super::params::CarParams;
use crate::pieces::Environment;
use crate::tracks::Start;
use crate::tracks::fx::{self, Mtx43};

/// One physics step in fx32 raw seconds; one step runs per frame.
pub const PHYSICS_STEP: i32 = 0x44;
/// `maxWheelSpin`: the most a wheel turns in a step (0.2 rad, fx32 raw).
pub const MAX_SPIN_STEP: i32 = 0x333;
/// Desert: how far a wheel on the rising side is lifted per radian of lean (1.2, fx32 raw).
pub const DESERT_WHEEL_LIFT: i32 = 0x1333;
/// The highest compression byte a recording holds (`CarRecording::writeFrame` caps there): it means "510 raw or
/// more", not 510. Every car of the ROM can be drawn with more.
pub const RECORDED_COMPRESSION_CAP: u8 = 0xFF;
/// The shadow's direction before normalising (`PlayerCar::PlayerCar`), fx32 raw.
pub const SHADOW_DIRECTION: [i32; 3] = [0x1000, -0x1B32, 0];
/// How far the shadow volume moves along it (fx32 raw u) ...
pub const SHADOW_DISTANCE: i32 = 0x11F;
/// ... and then down.
pub const SHADOW_DROP: i32 = 0x666;
/// Both together, with the game's rounding: a fixed **world** offset. It does not turn with the car.
pub const SHADOW_OFFSET: [i32; 3] = [146, -1885, 0];

/// A car's gravity (`CarPhysics::loadCarParams`): a code constant, not in `config/vehicles`. fx32 raw u/s²,
/// negative = down.
pub fn gravity(car: Environment) -> i32 {
    match car {
        Environment::Stadium => -0x29FFF,
        Environment::Desert => -0x257FF,
        Environment::Rally => -0x2CFFF,
    }
}

/// Where a pose comes from. The game places the wheels of the two differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PoseSource {
    /// `CarPhysics::updateWheels` (the player's car): compression is clamped to the visual travel, and the Desert
    /// car's wheels lean with the body.
    Physics,
    /// `GhostPlayer::update` (a recording): compression as recorded, not clamped, and **no Desert wheel lean**,
    /// while the body still leans.
    Recording,
}

/// Everything that changes from frame to frame. All fx32 raw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CarPose {
    /// The car's **world** matrix M without the lean: row 0 the car's left, row 1 up, row 2 forward, row 3 the
    /// position. For a car at rest on a start, [`RestPose::start_matrix`], not [`Start::matrix`].
    pub matrix: Mtx43,
    /// Lean about the car's forward axis (radians). **Positive raises the car's left side.** 0 for hot-seat ghosts
    /// and network cars.
    pub body_roll: i32,
    /// −0xFFF..0x1000, positive = left. The front wheels turn by half of it, in radians.
    pub steering: i32,
    /// Each wheel's turn (radians, 0..0x6488), by [`WheelId`]. Positive rolls forward.
    pub spin: [i32; 4],
    /// Suspension compression (u), by [`WheelId`]; more moves the wheel **up**.
    pub compression: [i32; 4],
}

impl CarPose {
    /// A frame of a recording (use [`PoseSource::Recording`]): `compression_bytes` are the packed bytes in wheel
    /// order, each half the drawn compression; `wheel_angle` is the one angle all four wheels share.
    ///
    /// A byte gives the compression to within 1 raw, except [`RECORDED_COMPRESSION_CAP`], which only says "at least
    /// 510 raw". The game replays that as 510, and so does this; do not take it for the real compression.
    ///
    /// The bytes are the wheels' own only if every recorded compression was ≥ 0: the writer does not mask a negative
    /// one, whose sign bits then overwrite the bytes of all higher wheels (`docs/formats/ghosts.md` §2.3). It cannot
    /// happen with the ROM's cars, whose least drawn compression is positive. The bytes do not show it, so a
    /// recording made with other parameters cannot be checked here.
    ///
    /// Recordings made without detail (hot seat) hold zeros, which would put the wheels into the ground: use
    /// [`RestPose::pose`] with their matrix instead (§6).
    pub fn recorded(
        matrix: Mtx43,
        body_roll: i32,
        steering: i32,
        wheel_angle: i32,
        compression_bytes: [u8; 4],
    ) -> Self {
        Self {
            matrix,
            body_roll,
            steering,
            spin: [wheel_angle; 4],
            compression: compression_bytes.map(|b| i32::from(b) * 2),
        }
    }
}

/// `CarWheel::spin`: a wheel's angle (fx32 raw radians) after one step at `speed` (raw u/s) with `radius` (raw u):
/// `angle + clamp(speed · step / radius, ±0.2)`, modulo 2π. From about 4 u/s on, the game's wheels all turn at the
/// same rate, slower than the road.
pub fn spin_step(angle: i32, speed: i32, radius: i32) -> i32 {
    let turn = fx::div(fx::mul(speed, PHYSICS_STEP), radius).unwrap_or(0);
    let a = angle.wrapping_add(turn.clamp(-MAX_SPIN_STEP, MAX_SPIN_STEP));
    // A constant, non-zero divisor.
    let r = fx::mod_s32(a.wrapping_abs(), fx::TWO_PI).unwrap_or(0);
    if a < 0 { fx::TWO_PI.wrapping_sub(r) } else { r }
}

fn sin_cos(what: &'static str, raw: i32) -> Result<(i32, i32), CarError> {
    fx::sin_cos_folded(raw).ok_or(CarError::Angle { what, raw })
}

/// The body's world matrix (`playerCarUpdate`): M, with its 3×3 part leaned about its own forward row when
/// `body_roll` is not 0. The position does not change. For every level of detail.
pub fn body_matrix(matrix: &Mtx43, body_roll: i32) -> Result<Mtx43, CarError> {
    if body_roll == 0 {
        return Ok(*matrix);
    }
    let (s, c) = sin_cos("body roll", body_roll)?;
    Ok(matrix.concat33(&Mtx43::rot_axis(matrix.m[2], s, c)))
}

/// The shadow volume's world matrix: M **without** the lean, moved by [`SHADOW_OFFSET`] in world space.
pub fn shadow_matrix(matrix: &Mtx43) -> Mtx43 {
    let mut m = *matrix;
    m.m[3] = fx::add3(m.m[3], SHADOW_OFFSET);
    m
}

/// What assembling needs of a car, fx32 raw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarRig {
    pub car: Environment,
    /// Wheel centres in car space (+X left) by [`WheelId`], the right ones already mirrored.
    pub wheels: [[i32; 3]; 4],
    pub radius: [i32; 4],
    pub visual_min: i32,
    pub visual_max: i32,
}

/// A wheel's matrices and how they came about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WheelPart {
    /// The compression drawn (fx32 raw u): clamped for [`PoseSource::Physics`].
    pub visual_compression: i32,
    /// The wheel's centre in the world (fx32 raw), before the Desert lift.
    pub centre: [i32; 3],
    /// H: the car's axes at the wheel, after the Desert lean.
    pub frame: Mtx43,
    /// The wheel's world matrix.
    pub wheel: Mtx43,
    /// The hub's: steers and moves with the wheel but does not spin. Only the Stadium car has hub models.
    pub hub: Mtx43,
}

/// All parts of a car in world space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CarParts {
    pub body: Mtx43,
    /// By [`WheelId`].
    pub wheels: [WheelPart; 4],
    pub shadow: Mtx43,
}

impl CarParts {
    /// The world matrix of a part.
    pub fn matrix(&self, part: Part) -> &Mtx43 {
        match part {
            Part::Body => &self.body,
            Part::Wheel(w) => &self.wheels[w.index()].wheel,
            Part::Hub(w) => &self.wheels[w.index()].hub,
            Part::Shadow => &self.shadow,
        }
    }
}

impl CarRig {
    pub fn new(car: Environment, p: &CarParams) -> Self {
        let mirror = |v: [i32; 3]| [v[0].wrapping_neg(), v[1], v[2]];
        let n = &p.numbers;
        Self {
            car,
            wheels: [
                p.front_wheel,
                mirror(p.front_wheel),
                p.rear_wheel,
                mirror(p.rear_wheel),
            ],
            radius: [n.front_radius, n.front_radius, n.rear_radius, n.rear_radius],
            visual_min: n.wheel_travel_visual_min,
            visual_max: n.wheel_travel_visual_max,
        }
    }

    /// The part matrices of a pose (§2.2, §2.3, §2.5; for a recording §6). The only error is an angle of
    /// `i32::MIN`.
    pub fn assemble(&self, pose: &CarPose, source: PoseSource) -> Result<CarParts, CarError> {
        let m = &pose.matrix;
        let (s, c) = sin_cos("steering", fx::mul(pose.steering, 0x800))?;
        let steer = Mtx43::rot_y(s, c);
        // Only the wheels on the side that rises follow the body, and only on the Desert car.
        let roll = pose.body_roll;
        let lean = if self.car == Environment::Desert && source == PoseSource::Physics && roll != 0
        {
            let (s, c) = sin_cos("body roll", roll)?;
            let lift = fx::mul(roll.wrapping_abs(), DESERT_WHEEL_LIFT);
            Some((
                roll > 0,
                fx::scale3(m.m[1], lift),
                Mtx43::rot_axis(m.m[2], s, c),
            ))
        } else {
            None
        };
        let mut wheels = [WheelPart::default(); 4];
        for w in WheelId::ALL {
            let i = w.index();
            let compression = match source {
                PoseSource::Physics => self.clamp_visual(pose.compression[i]),
                PoseSource::Recording => pose.compression[i],
            };
            let [x, y, z] = self.wheels[i];
            let centre = m.mul_vec43([x, y.wrapping_add(compression), z]);
            let mut frame = *m;
            frame.m[3] = centre;
            if let Some((left, lift, tilt)) = &lean
                && w.is_left() == *left
            {
                frame.m[3] = fx::add3(centre, *lift);
                frame = frame.concat33(tilt);
            }
            let (s, c) = sin_cos("wheel spin", pose.spin[i])?;
            let spin = Mtx43::rot_x(s, c);
            let (wheel, hub) = if w.is_front() {
                (
                    spin.concat43(&steer).concat43(&frame),
                    steer.concat43(&frame),
                )
            } else {
                (spin.concat43(&frame), frame)
            };
            wheels[i] = WheelPart {
                visual_compression: compression,
                centre,
                frame,
                wheel,
                hub,
            };
        }
        Ok(CarParts {
            body: body_matrix(m, roll)?,
            wheels,
            shadow: shadow_matrix(m),
        })
    }

    /// `CarWheel::getVisualCompression`. (The game's comparison order, so that crossed limits do not panic.)
    fn clamp_visual(&self, v: i32) -> i32 {
        if v < self.visual_min {
            self.visual_min
        } else if v < self.visual_max {
            v
        } else {
            self.visual_max
        }
    }
}

/// A still car on level ground, by the balance of springs and gravity (§2.4). The game's own steps freeze a little
/// off this (at most about 0.01 u). fx32 raw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestPose {
    pub car: Environment,
    /// Compression of each front wheel (u).
    pub front: i32,
    /// Compression of each rear wheel (u).
    pub rear: i32,
    /// Height of the car's origin above the ground (u); negative on the ROM's cars.
    pub origin_height: i32,
    /// The nose's rise per u of length (the sine of the pitch). Less than 0.4° on the ROM's cars:
    /// [`RestPose::level_matrix`] ignores it.
    pub pitch: i32,
}

/// `round(n / d)`, halves away from zero, saturated to an fx32; `d` > 0.
fn div_round(n: i128, d: i128) -> i32 {
    let q = (n.abs() * 2 + d) / (2 * d) * n.signum();
    q.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32
}

impl RestPose {
    /// The closed form: c_f = p · z_r / L and c_r = p · z_f / L with p = g / (2k). It needs the axles on either side
    /// of the origin, a spring, and enough travel for the balance.
    pub fn closed_form(car: Environment, p: &CarParams) -> Result<Self, NotComputable> {
        let value = |key, raw, reason| Err(NotComputable::Value { key, raw, reason });
        let n = &p.numbers;
        let k = n.suspension_force_linear_y;
        if p.front_wheel[2] <= 0 {
            return value(
                "FrontWheel",
                p.front_wheel[2],
                "z is not ahead of the origin",
            );
        }
        if p.rear_wheel[2] >= 0 {
            return value("RearWheel", p.rear_wheel[2], "z is not behind the origin");
        }
        if k <= 0 {
            return value("SuspensionForceLinearY", k, "is not a spring");
        }
        let zf = i128::from(p.front_wheel[2]);
        let zr = -i128::from(p.rear_wheel[2]);
        let length = zf + zr;
        let g = -i128::from(gravity(car));
        let share = |z: i128| div_round(g * 4096 * z, 2 * i128::from(k) * length);
        let (front, rear) = (share(zr), share(zf));
        if front.max(rear) > n.wheel_travel_phys / 2 {
            return value(
                "WheelTravelPhys",
                n.wheel_travel_phys,
                "is too short for the springs to carry the car",
            );
        }
        // Each axle: origin height + (wheel centre − radius) + pitch · z = −compression.
        let drop = |c: i32, y: i32, r: i32| i128::from(c) + i128::from(y) - i128::from(r);
        let df = drop(front, p.front_wheel[1], n.front_radius);
        let dr = drop(rear, p.rear_wheel[1], n.rear_radius);
        Ok(Self {
            car,
            front,
            rear,
            origin_height: div_round(-(df * zr + dr * zf), length),
            pitch: div_round((dr - df) * 4096, length),
        })
    }

    /// Compressions by [`WheelId`].
    pub fn compression(&self) -> [i32; 4] {
        [self.front, self.front, self.rear, self.rear]
    }

    /// An unturned car (left +X, forward +Z), level, resting on the ground at `ground` (fx32 raw world point).
    pub fn level_matrix(&self, ground: [i32; 3]) -> Mtx43 {
        let mut m = Mtx43::IDENTITY;
        m.m[3] = ground;
        m.m[3][1] = ground[1].wrapping_add(self.origin_height);
        m
    }

    /// The matrix of a car at rest on a track's start: the start's rotation, the origin at the surface the start was
    /// dropped on plus [`RestPose::origin_height`]. `None` if there is no surface under the start.
    ///
    /// [`Start::matrix`] itself is **not** a resting place: its origin is 0xB8 raw below the surface whatever the
    /// car, and the game runs 16 physics steps from there before the player sees the car
    /// (`LocalPlayer::placeAtStart`). Ghosts and network cars do stand at it until they move.
    pub fn start_matrix(&self, start: &Start) -> Option<Mtx43> {
        let surface = start.drop.hit?.point;
        let mut m = start.matrix;
        m.m[3] = surface;
        m.m[3][1] = surface[1].wrapping_add(self.origin_height);
        Some(m)
    }

    /// The resting car at a matrix ([`RestPose::level_matrix`], [`RestPose::start_matrix`]): no lean, no steering,
    /// wheels unturned. Use [`PoseSource::Physics`].
    pub fn pose(&self, matrix: Mtx43) -> CarPose {
        CarPose {
            matrix,
            compression: self.compression(),
            ..CarPose::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_offset_is_the_games_arithmetic() {
        let d = fx::normalize(SHADOW_DIRECTION).unwrap();
        let mut o = fx::scale3(d, SHADOW_DISTANCE);
        o[1] -= SHADOW_DROP;
        assert_eq!(o, SHADOW_OFFSET);
    }

    #[test]
    fn spin_is_capped_and_wraps() {
        // 1 u/s on a wheel of radius 1: one step's 0x44.
        assert_eq!(spin_step(0, fx::ONE, fx::ONE), PHYSICS_STEP);
        assert_eq!(spin_step(0, i32::MAX, fx::ONE), MAX_SPIN_STEP);
        assert_eq!(
            spin_step(0, -100 << 12, fx::ONE),
            fx::TWO_PI - MAX_SPIN_STEP
        );
        assert_eq!(spin_step(fx::TWO_PI - 1, 100 << 12, 0x400), 0x332);
        assert_eq!(spin_step(7, 100 << 12, 0), 7);
        for a in [i32::MIN, -1, i32::MAX] {
            for v in [i32::MIN, 0, i32::MAX] {
                for r in [i32::MIN, -1, 0, 1, i32::MAX] {
                    spin_step(a, v, r);
                }
            }
        }
    }

    #[test]
    fn rounding_division() {
        assert_eq!(div_round(3, 2), 2);
        assert_eq!(div_round(-3, 2), -2);
        assert_eq!(div_round(1, 3), 0);
        assert_eq!(div_round(i128::from(i64::MAX), 1), i32::MAX);
    }
}
