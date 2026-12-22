//! The gearbox's fixed-point gears and the friendly figures (`docs/formats/cars.md` §5.6). There is no "handling"
//! score on purpose: the code has no single number for it.

use super::assembly::PHYSICS_STEP;
use super::params::{CarParams, Gear, MAX_FORWARD_GEARS, SurfaceKind, Vehicles};
use crate::pieces::Environment;
use crate::tracks::fx;

/// The HUD measures real movement: a physics step advances 0x44/0x1000 s while the display runs at 59.83 frames per
/// second, so it reads 0.7 % lower than the figures here. Multiply by this to match it.
pub const HUD_SPEED_FACTOR: f64 = 0.9932;

/// The least speed (fx32 raw u/s) a physics step must gain for [`Figures::time_to`] to answer. The game rounds each
/// step's gain to a whole raw unit, so near the top speed the car stops gaining (below half a unit) a little short
/// of it; from 4 units up the rounding is at most an eighth.
pub const MIN_STEP_GAIN: i32 = 4;

/// Kilometres per hour of a speed in fx32 raw u/s, as the HUD converts it (1 u = 1 m).
pub fn kmh(raw: i32) -> f64 {
    fx::to_f64(raw) * 3.6
}

/// Why a figure cannot be given.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotComputable {
    /// The figures assume that nothing slows the car in proportion to its speed.
    #[error("NormalDrivingFriction is {raw} raw, not 0: the figures assume no drag")]
    Drag { raw: i32 },
    /// The figures use the car's own numbers, which hold on tarmac only while it has no entry.
    #[error("surfaceParams has a Tarmac entry: the figures assume the car's own numbers")]
    TarmacEntry,
    #[error("{0} forward gears, expected 1 to 6")]
    GearCount(usize),
    /// Forward gear `gear` (from 1).
    #[error("gear {gear}: {reason}")]
    Gear { gear: usize, reason: &'static str },
    #[error("engine speeds are not 0 < RpmMin < RpmAutoUpshift ≤ RpmMax")]
    Rpm,
    #[error("{key} is {raw} raw: {reason}")]
    Value {
        key: &'static str,
        raw: i32,
        reason: &'static str,
    },
    #[error(
        "no time to {0}: it is negative, not reached, or so near the top speed that the game's rounding decides"
    )]
    Speed(String),
}

/// `GearboxGear` after `gearboxSetGears`, fx32 raw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GearboxGear {
    /// Speed ÷ (rpm at the top of the gear `>> 10`).
    pub ratio: i32,
    /// Engine speed at the previous gear's top speed; 0 in first.
    pub start_rpm: i32,
    pub torque: i32,
    /// `start_rpm` − 500; `None` in first gear and reverse, where the game does not set it.
    pub downshift_rpm: Option<i32>,
}

/// The gearbox as `gearboxSetGears` builds it, with the game's rounding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gearbox {
    pub gears: Vec<GearboxGear>,
    pub reverse: GearboxGear,
    pub rpm_auto_upshift: i32,
    pub rpm_max: i32,
    pub rpm_full_engine_braking: i32,
    pub torque_engine_braking: i32,
}

/// `fixedDiv` (`ov002_gearbox.cpp`): 0 for a zero denominator.
fn fixed_div(a: i32, b: i32) -> i32 {
    fx::div(a, b).unwrap_or(0)
}

/// `setupGear`.
fn setup_gear(index: usize, g: Gear, prev: i32, rpm: i32) -> GearboxGear {
    let ratio = fixed_div(g.speed, rpm >> 10);
    let start_rpm = if prev > 0 {
        fixed_div(prev, ratio).wrapping_shl(10)
    } else {
        0
    };
    let fraction = fixed_div(rpm.wrapping_sub(start_rpm), rpm);
    let torque = fixed_div(fx::mul(fx::mul(g.speed, ratio), fraction), g.seconds);
    GearboxGear {
        ratio,
        start_rpm,
        torque,
        downshift_rpm: (index > 0).then(|| start_rpm.wrapping_sub(500 << 12)),
    }
}

impl Gearbox {
    /// `gearboxSetGears`. Fails for no forward gears or more than six (the game would read or write out of bounds).
    pub fn new(p: &CarParams) -> Result<Self, NotComputable> {
        let count = p.gears.len();
        if !(1..=MAX_FORWARD_GEARS).contains(&count) {
            return Err(NotComputable::GearCount(count));
        }
        let n = &p.numbers;
        let mut prev = 0;
        let mut gears = Vec::with_capacity(count);
        for (i, &g) in p.gears.iter().enumerate() {
            // The last gear's ratio is set so that the engine reaches RpmMax, where the pull is 0, at top speed.
            let rpm = if i + 1 == count {
                n.rpm_max
            } else {
                n.rpm_auto_upshift
            };
            gears.push(setup_gear(i, g, prev, rpm));
            prev = g.speed;
        }
        Ok(Self {
            gears,
            reverse: setup_gear(0, p.reverse, 0, n.rpm_max),
            rpm_auto_upshift: n.rpm_auto_upshift,
            rpm_max: n.rpm_max,
            rpm_full_engine_braking: n.rpm_full_engine_braking,
            torque_engine_braking: n.torque_engine_braking,
        })
    }

    /// `gearboxGetTorque` for gear −1 (reverse), 0 (neutral) or 1.. (forward) and an fx32 raw engine speed. `None`
    /// for a gear that does not exist.
    pub fn torque(&self, gear: i32, rpm: i32) -> Option<i32> {
        let g = match gear {
            0 => return Some(0),
            -1 => &self.reverse,
            n => self.gears.get(usize::try_from(n).ok()?.checked_sub(1)?)?,
        };
        Some(if rpm < g.start_rpm {
            fx::mul(g.torque, fixed_div(rpm, g.start_rpm))
        } else if rpm < self.rpm_auto_upshift {
            g.torque
        } else if rpm < self.rpm_max {
            let over = rpm.wrapping_sub(self.rpm_auto_upshift);
            let span = self.rpm_max.wrapping_sub(self.rpm_auto_upshift);
            g.torque
                .wrapping_add(fx::mul(g.torque.wrapping_neg(), fixed_div(over, span)))
        } else if rpm < self.rpm_full_engine_braking {
            let over = rpm.wrapping_sub(self.rpm_max);
            let span = self.rpm_full_engine_braking.wrapping_sub(self.rpm_max);
            fx::mul(self.torque_engine_braking, fixed_div(over, span))
        } else {
            self.torque_engine_braking
        })
    }

    /// `Gearbox::getTopSpeed` (fx32 raw u/s): what the steering compares speeds with. Rounding makes it differ a
    /// little from the last gear's own speed.
    pub fn top_speed(&self) -> i32 {
        self.gears
            .last()
            .map_or(0, |g| fx::mul(self.rpm_max >> 10, g.ratio))
    }
}

/// One forward gear for people.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GearFigure {
    /// From 1.
    pub number: usize,
    /// The inputs.
    pub gear: Gear,
    /// The speed the gear starts pulling from: the previous gear's (fx32 raw u/s).
    pub from_speed: i32,
    /// (v_n − v_(n−1)) / t_n in u/s². Constant within the gear, except at the end of the last one
    /// ([`Figures::fade_speed`]).
    pub acceleration: f64,
}

/// The figures the code supports (§5.6), for flat tarmac, no boost, no steering. [`Figures::new`] checks what they
/// assume. They do not hold on grass, gravel or sand, except [`Figures::grip_by_surface`].
#[derive(Debug, Clone, PartialEq)]
pub struct Figures {
    pub car: Environment,
    pub gears: Vec<GearFigure>,
    /// The last gear's speed (fx32 raw u/s): approached, never quite reached; downhill can exceed it.
    pub top_speed: i32,
    /// u/s: above this speed the last gear's pull falls in a straight line to 0 at [`Figures::top_speed`].
    pub fade_speed: f64,
    /// `GearUpShiftDelay` (fx32 raw s): no pull for this long after each shift.
    pub shift_delay: i32,
    /// `BrakeFriction + FallingRpmFriction` (fx32 raw u/s²): both apply at full brake.
    pub braking: i32,
    /// `BrakeFriction` (fx32 raw u/s²).
    pub brake_friction: i32,
    /// `FallingRpmFriction` (fx32 raw u/s²): slowing off the accelerator.
    pub coasting: i32,
    /// `SideFriction` (fx32 raw u/s²), at 2 u/s and above; below that, grip is practically unlimited.
    pub grip: i32,
    /// The same on each [`SurfaceKind`], in [`SurfaceKind::ALL`]'s order.
    pub grip_by_surface: [i32; 7],
}

impl Figures {
    pub fn new(v: &Vehicles, car: Environment) -> Result<Self, NotComputable> {
        let p = v.car(car);
        let n = &p.numbers;
        if n.normal_driving_friction != 0 {
            return Err(NotComputable::Drag {
                raw: n.normal_driving_friction,
            });
        }
        if v.surfaces[SurfaceKind::Tarmac as usize].is_some() {
            return Err(NotComputable::TarmacEntry);
        }
        let gearbox = Gearbox::new(p)?;
        if !(0 < n.rpm_min
            && n.rpm_min < n.rpm_auto_upshift
            && n.rpm_auto_upshift <= n.rpm_max
            && n.rpm_auto_upshift >> 10 > 0)
        {
            return Err(NotComputable::Rpm);
        }
        for (key, raw) in [
            ("GearUpShiftDelay", n.gear_up_shift_delay),
            ("BrakeFriction", n.brake_friction),
            ("FallingRpmFriction", n.falling_rpm_friction),
            ("SideFriction", n.side_friction),
        ] {
            if raw < 0 {
                return Err(NotComputable::Value {
                    key,
                    raw,
                    reason: "is negative",
                });
            }
        }
        let mut prev = 0;
        let mut gears = Vec::with_capacity(p.gears.len());
        for (i, (&gear, fixed)) in p.gears.iter().zip(&gearbox.gears).enumerate() {
            let bad = |reason| NotComputable::Gear {
                gear: i + 1,
                reason,
            };
            if gear.speed <= prev {
                return Err(bad("is not faster than the one before"));
            }
            if gear.seconds <= 0 {
                return Err(bad("has no positive time"));
            }
            if fixed.ratio <= 0 {
                return Err(bad("is too slow for the game's fixed-point ratio"));
            }
            gears.push(GearFigure {
                number: i + 1,
                gear,
                from_speed: prev,
                acceleration: (fx::to_f64(gear.speed) - fx::to_f64(prev))
                    / fx::to_f64(gear.seconds),
            });
            prev = gear.speed;
        }
        let braking =
            n.brake_friction
                .checked_add(n.falling_rpm_friction)
                .ok_or(NotComputable::Value {
                    key: "BrakeFriction",
                    raw: n.brake_friction,
                    reason: "overflows with FallingRpmFriction",
                })?;
        Ok(Self {
            car,
            gears,
            top_speed: prev,
            fade_speed: fx::to_f64(prev) * f64::from(n.rpm_auto_upshift) / f64::from(n.rpm_max),
            shift_delay: n.gear_up_shift_delay,
            braking,
            brake_friction: n.brake_friction,
            coasting: n.falling_rpm_friction,
            grip: n.side_friction,
            grip_by_surface: SurfaceKind::ALL.map(|s| v.on_surface(car, s).side_friction),
        })
    }

    /// The highest speed (u/s) [`Figures::time_to`] answers for: where the pull still gains [`MIN_STEP_GAIN`] per
    /// physics step. On the ROM's cars more than 99.9 % of the top speed.
    pub fn time_limit(&self) -> f64 {
        // A gain of n raw per step is an acceleration of n / 0x44 u/s².
        let least = f64::from(MIN_STEP_GAIN) / f64::from(PHYSICS_STEP);
        let top = fx::to_f64(self.top_speed);
        let mut limit = 0.0;
        for (i, g) in self.gears.iter().enumerate() {
            limit = fx::to_f64(g.from_speed);
            if g.acceleration < least {
                return limit;
            }
            if i + 1 == self.gears.len() {
                limit = (top - (top - self.fade_speed) * least / g.acceleration).max(limit);
            }
        }
        limit
    }

    /// Seconds from standing to `speed` (u/s) at full throttle: each full gear's time and the shift delays, the
    /// last part in proportion. Where the last gear's pull fades (above [`Figures::fade_speed`]) the speed
    /// approaches the top speed exponentially.
    ///
    /// Speeds above [`Figures::time_limit`] are an error: the game's fixed-point steps never reach the top speed.
    pub fn time_to(&self, speed: f64) -> Result<f64, NotComputable> {
        let bad = || NotComputable::Speed(format!("{speed:.3} u/s"));
        let top = fx::to_f64(self.top_speed);
        if !(speed >= 0.0 && speed < top && speed <= self.time_limit()) {
            return Err(bad());
        }
        let mut t = 0.0;
        for (i, g) in self.gears.iter().enumerate() {
            let from = fx::to_f64(g.from_speed);
            let last = i + 1 == self.gears.len();
            if last || speed <= fx::to_f64(g.gear.speed) {
                // Full pull up to here; only the last gear fades. (With a last gear that starts inside the fade the
                // pull would start lower; the game's torque does too.)
                let full = if last { self.fade_speed.max(from) } else { top };
                t += (speed.min(full) - from) / g.acceleration;
                if speed > full {
                    // v' = a · (top − v) / (top − fade).
                    let span = top - self.fade_speed;
                    t += span / g.acceleration * ((top - full) / (top - speed)).ln();
                }
                return Ok(t);
            }
            t += fx::to_f64(g.gear.seconds) + fx::to_f64(self.shift_delay);
        }
        Err(bad())
    }
}
