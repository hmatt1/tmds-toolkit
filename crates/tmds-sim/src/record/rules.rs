//! Every rule of a step as a line of a table: what goes in, the formula to read, one sentence for people, and the calculation.
//!
//! The calculation repeats what `physics.rs` does, on purpose: an equation is worked out from its inputs alone, and the tests compare the
//! result with the number the simulation had. The formula is what people see, and it is checked by itself: a test reads its text, works it out in
//! plain numbers and compares that, too, for every case, and with every input changed once.

use tmds_core::ghosts::REFRESH_RATE;

use super::{Equation, Input, Phase, Value};
use crate::car::fraction_between;
use crate::math::{
    Frame, ONE, STEP_TIME, Vec3, add, cross, div, dot, dot_wide, length, mul, neg, scale, sub,
    unit, without_part_along,
};

/// What a number means, for its unit's sign and for whoever reads a value from outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unit {
    /// A plain factor or a part of something.
    Factor,
    Count,
    /// The number of a surface, -1 for none.
    Surface,
    YesOrNo,
    Metre,
    MetrePerSecond,
    MetrePerSecond2,
    Radian,
    RadianPerSecond,
    RadianPerSecond2,
    Second,
    PerSecond,
    PerSecond2,
    Rpm,
    /// How much a car turns per second for each m/s it drives, per second.
    RadianPerMetreSecond,
    PerMetre2Second2,
    /// m/s for each 1024 revolutions a minute.
    MetrePerSecondPer1024Rpm,
    /// m/s² times the unit above.
    Torque,
    /// A number of the game's own that has no unit people know.
    Game,
}

impl Unit {
    /// As a word, for commands.
    pub fn name(self) -> &'static str {
        match self {
            Unit::Factor => "factor",
            Unit::Count => "count",
            Unit::Surface => "surface",
            Unit::YesOrNo => "yes_or_no",
            Unit::Metre => "m",
            Unit::MetrePerSecond => "m_per_s",
            Unit::MetrePerSecond2 => "m_per_s2",
            Unit::Radian => "rad",
            Unit::RadianPerSecond => "rad_per_s",
            Unit::RadianPerSecond2 => "rad_per_s2",
            Unit::Second => "s",
            Unit::PerSecond => "per_s",
            Unit::PerSecond2 => "per_s2",
            Unit::Rpm => "rpm",
            Unit::RadianPerMetreSecond => "rad_per_m_s",
            Unit::PerMetre2Second2 => "per_m2_s2",
            Unit::MetrePerSecondPer1024Rpm => "m_per_s_per_1024_rpm",
            Unit::Torque => "m2_per_s3_per_1024_rpm",
            Unit::Game => "game_unit",
        }
    }

    /// Behind a number, for people. Empty where a number stands alone.
    pub fn sign(self) -> &'static str {
        match self {
            Unit::Factor | Unit::Count | Unit::Surface | Unit::YesOrNo | Unit::Game => "",
            Unit::Metre => "m",
            Unit::MetrePerSecond => "m/s",
            Unit::MetrePerSecond2 => "m/s²",
            Unit::Radian => "rad",
            Unit::RadianPerSecond => "rad/s",
            Unit::RadianPerSecond2 => "rad/s²",
            Unit::Second => "s",
            Unit::PerSecond => "per s",
            Unit::PerSecond2 => "per s²",
            Unit::Rpm => "rpm",
            Unit::RadianPerMetreSecond => "rad per m·s",
            Unit::PerMetre2Second2 => "per m²·s²",
            Unit::MetrePerSecondPer1024Rpm => "m/s per 1024 rpm",
            Unit::Torque => "",
        }
    }
}

/// The unit of a quantity and what people call it. All names an input or a result can have.
const QUANTITIES: &[(&str, Unit, &str)] = &[
    ("accelerator", Unit::Factor, "accelerator"),
    (
        "air_brake",
        Unit::MetrePerSecond,
        "slowing in the air with the brake",
    ),
    (
        "air_drag",
        Unit::MetrePerSecond,
        "slowing in the air without the accelerator",
    ),
    (
        "air_step",
        Unit::RadianPerSecond,
        "next push of the turning in the air",
    ),
    (
        "air_turn_decay",
        Unit::Factor,
        "what is left of it each time",
    ),
    (
        "approach",
        Unit::MetrePerSecond,
        "speed into what was hit (0 or less)",
    ),
    ("body_roll_max", Unit::Radian, "most lean"),
    (
        "body_roll_multiplier",
        Unit::Game,
        "how strongly the body leans",
    ),
    ("bounce", Unit::MetrePerSecond, "bounce of a corner"),
    ("brake", Unit::Factor, "brake"),
    (
        "brake_friction",
        Unit::MetrePerSecond2,
        "slowing at full brake",
    ),
    ("braking", Unit::Factor, "how far the brakes are on"),
    ("clock", Unit::Second, "race clock"),
    ("coasting", Unit::MetrePerSecond2, "slowing without gas"),
    (
        "collision_elasticity",
        Unit::Factor,
        "how much bounces back",
    ),
    ("compression", Unit::Metre, "spring pressed by"),
    ("corner_place", Unit::Metre, "corner in the car"),
    (
        "corner_push",
        Unit::MetrePerSecond,
        "push away from what was hit",
    ),
    ("corner_spin", Unit::RadianPerSecond, "turn from the hit"),
    (
        "corner_velocity",
        Unit::MetrePerSecond,
        "movement of the corner",
    ),
    ("counted", Unit::Surface, "surface under most wheels"),
    ("counting_down", Unit::YesOrNo, "the countdown runs"),
    ("damping", Unit::MetrePerSecond2, "damping of up and down"),
    ("distance", Unit::Metre, "distance along the ray"),
    ("downshift_rpm", Unit::Rpm, "changes down below"),
    ("drag", Unit::PerSecond, "drag of the surface"),
    (
        "drift_energy_decay",
        Unit::Factor,
        "what is left of the stored slide each step",
    ),
    (
        "drift_forward_multiplier",
        Unit::Game,
        "how much of the stored slide comes back",
    ),
    ("drive", Unit::Factor, "what the engine is asked for"),
    (
        "falling_rpm_friction",
        Unit::MetrePerSecond2,
        "slowing without gas, in gear",
    ),
    (
        "floor_under_roof",
        Unit::Metre,
        "height at which the roof rests",
    ),
    ("forward", Unit::Factor, "direction forward"),
    (
        "forward_limit",
        Unit::MetrePerSecond,
        "most speed taken away along the car in this step",
    ),
    ("forward_speed", Unit::MetrePerSecond, "speed forward"),
    (
        "full_engine_braking_rpm",
        Unit::Rpm,
        "engine brakes fully from",
    ),
    ("gas", Unit::Factor, "gas"),
    ("gear", Unit::Count, "gear"),
    ("gear_torque", Unit::Torque, "strength of the gear"),
    (
        "gear_up_shift_delay",
        Unit::Second,
        "pause after changing up",
    ),
    ("gears", Unit::Count, "gears of the car"),
    ("gravity", Unit::MetrePerSecond2, "gravity"),
    (
        "ground",
        Unit::Factor,
        "direction of the ground under a wheel",
    ),
    ("ground_direction", Unit::Factor, "direction of the ground"),
    (
        "half_first_gear_speed",
        Unit::MetrePerSecond,
        "half the first gear's speed",
    ),
    ("held", Unit::YesOrNo, "button held"),
    ("held_brake", Unit::YesOrNo, "brake held"),
    ("held_left", Unit::YesOrNo, "left held"),
    ("held_right", Unit::YesOrNo, "right held"),
    ("hit_point", Unit::Metre, "point that was hit"),
    ("hits", Unit::Count, "corners that hit something"),
    (
        "hold_time",
        Unit::Second,
        "time the other direction was asked for",
    ),
    ("is_desert", Unit::YesOrNo, "the Desert car"),
    ("is_rally", Unit::YesOrNo, "the Rally car"),
    ("kept_drive", Unit::Factor, "gas the speed trap keeps"),
    ("lean", Unit::Radian, "lean of the drawn body"),
    ("left", Unit::Factor, "direction to the car's left"),
    (
        "lever",
        Unit::Metre,
        "from the middle of the car to the corner",
    ),
    ("loop_normal", Unit::Factor, "direction of the loop's track"),
    ("lost_grip", Unit::Factor, "grip lost by braking in a turn"),
    ("moving", Unit::MetrePerSecond, "movement in this step"),
    ("normal", Unit::Factor, "direction of what was hit"),
    (
        "nose_drop",
        Unit::RadianPerSecond2,
        "pull on the nose in the air",
    ),
    (
        "nose_turning",
        Unit::RadianPerSecond2,
        "turning by the falling nose",
    ),
    (
        "old_forward",
        Unit::Factor,
        "direction forward before the step",
    ),
    (
        "old_left",
        Unit::Factor,
        "direction to the left before the step",
    ),
    ("old_position", Unit::Metre, "place before the step"),
    (
        "old_shown_position",
        Unit::Metre,
        "place in the last picture",
    ),
    ("old_spin", Unit::RadianPerSecond, "turning before the step"),
    ("old_up", Unit::Factor, "direction up before the step"),
    (
        "old_velocity",
        Unit::MetrePerSecond,
        "velocity before the step",
    ),
    ("on_boost", Unit::YesOrNo, "on a boost"),
    ("on_ground", Unit::YesOrNo, "a wheel touches the ground"),
    ("on_half_loop", Unit::YesOrNo, "on a half loop"),
    ("on_loop", Unit::YesOrNo, "on a loop"),
    ("on_trap", Unit::YesOrNo, "caught by a speed trap"),
    (
        "over_rpm_torque",
        Unit::Torque,
        "engine brake above its highest revolutions",
    ),
    (
        "pedals_work",
        Unit::YesOrNo,
        "the race has begun and is not over",
    ),
    ("position", Unit::Metre, "place"),
    (
        "power_slide_decrement",
        Unit::Factor,
        "grip that comes back each step",
    ),
    (
        "power_slide_increment",
        Unit::Factor,
        "grip that is lost each step",
    ),
    ("pull", Unit::MetrePerSecond2, "pull of the engine"),
    ("pull_factor", Unit::Factor, "factor on the engine's pull"),
    ("push", Unit::MetrePerSecond, "push of walls"),
    ("radius", Unit::Metre, "wheel radius"),
    (
        "ratio",
        Unit::MetrePerSecondPer1024Rpm,
        "speed per 1024 revolutions",
    ),
    ("ray_direction", Unit::Factor, "direction of the ray"),
    ("ray_length", Unit::Metre, "length of the ray"),
    ("ray_start", Unit::Metre, "start of the ray"),
    ("resting_on_roof", Unit::YesOrNo, "lies on its roof"),
    ("road_direction", Unit::Factor, "direction of the road"),
    ("roof_hit", Unit::YesOrNo, "the roof is near something"),
    ("rpm", Unit::Rpm, "engine speed"),
    ("rpm_auto_upshift", Unit::Rpm, "changes up above"),
    ("rpm_max", Unit::Rpm, "no pull from"),
    ("rpm_min", Unit::Rpm, "lowest engine speed"),
    ("shift_pause", Unit::Second, "pause without pull"),
    ("shown_speed", Unit::MetrePerSecond, "speed on the display"),
    (
        "side_friction",
        Unit::MetrePerSecond2,
        "grip of the surface",
    ),
    (
        "side_limit",
        Unit::MetrePerSecond,
        "most side speed the grip takes in this step",
    ),
    ("side_speed", Unit::MetrePerSecond, "speed to the side"),
    ("slide_energy", Unit::Metre, "stored slide"),
    (
        "slowed_steering",
        Unit::Factor,
        "steering as the brakes feel it",
    ),
    ("speed", Unit::MetrePerSecond, "speed"),
    ("speed_boost_torque", Unit::Factor, "factor of a boost"),
    ("speed_fraction", Unit::Factor, "part of the top speed"),
    (
        "speed_trap_torque",
        Unit::Factor,
        "what a speed trap leaves each step",
    ),
    ("spin", Unit::RadianPerSecond, "turning"),
    (
        "spin_change",
        Unit::RadianPerSecond,
        "change of the turning",
    ),
    ("spring_force", Unit::MetrePerSecond2, "push of a spring"),
    (
        "spring_turning",
        Unit::RadianPerSecond2,
        "turning by a spring",
    ),
    ("springs", Unit::Count, "wheels on the ground"),
    ("start_rpm", Unit::Rpm, "full pull from"),
    (
        "steer_brake_friction",
        Unit::MetrePerSecond2,
        "slowing by steering",
    ),
    (
        "steer_brake_friction_high",
        Unit::MetrePerSecond,
        "full from",
    ),
    (
        "steer_brake_friction_low",
        Unit::MetrePerSecond,
        "begins at",
    ),
    ("steer_brake_ramp", Unit::Factor, "how fast it follows"),
    (
        "steer_effect_speed_fraction_1",
        Unit::Factor,
        "slow steering up to",
    ),
    (
        "steer_effect_speed_fraction_2",
        Unit::Factor,
        "fast steering from",
    ),
    (
        "steer_friction",
        Unit::PerSecond,
        "damping of the steering spring",
    ),
    ("steer_rate", Unit::PerSecond, "how fast the wheels turn"),
    (
        "steer_speed_multiplier",
        Unit::Factor,
        "factor without the accelerator",
    ),
    ("steer_spring", Unit::PerSecond2, "steering spring"),
    (
        "steer_when_fast",
        Unit::RadianPerMetreSecond,
        "turning when fast",
    ),
    (
        "steer_when_slow",
        Unit::RadianPerMetreSecond,
        "turning when slow",
    ),
    ("steering", Unit::Factor, "steering"),
    (
        "steering_spring_speed",
        Unit::PerSecond,
        "speed of the steering",
    ),
    ("step_time", Unit::Second, "length of a step"),
    ("steps_in_air", Unit::Count, "steps in the air"),
    ("steps_on_ground", Unit::Count, "steps on the ground"),
    ("steps_on_half_loop", Unit::Count, "steps on a half loop"),
    ("still", Unit::YesOrNo, "does not move"),
    ("strength", Unit::Game, "strength of the bounce"),
    ("surface", Unit::Surface, "surface under a wheel"),
    (
        "suspension_force_pitch",
        Unit::PerMetre2Second2,
        "turning by springs, front to back",
    ),
    (
        "suspension_force_roll",
        Unit::PerMetre2Second2,
        "turning by springs, side to side",
    ),
    (
        "suspension_force_xz",
        Unit::PerSecond2,
        "strength of the springs on slopes",
    ),
    (
        "suspension_force_y",
        Unit::PerSecond2,
        "strength of the springs",
    ),
    (
        "suspension_friction",
        Unit::PerSecond,
        "damping of the springs",
    ),
    (
        "tilting_friction",
        Unit::PerSecond,
        "how fast tilting dies out",
    ),
    ("top_speed", Unit::MetrePerSecond, "top speed"),
    ("torque", Unit::Torque, "strength of the engine now"),
    ("touches", Unit::YesOrNo, "the wheel touches"),
    ("triangle_corner", Unit::Metre, "triangle's corner"),
    ("triangle_cross", Unit::Game, "triangle's direction"),
    ("turn", Unit::RadianPerSecond, "turning by steering"),
    ("turn_angle", Unit::Radian, "angle of this step's turn"),
    (
        "turning_friction",
        Unit::PerSecond,
        "how fast turning dies out",
    ),
    (
        "turning_slowed",
        Unit::RadianPerSecond2,
        "friction against turning",
    ),
    (
        "turning_strength",
        Unit::RadianPerMetreSecond,
        "how strongly steering turns the car",
    ),
    ("up", Unit::Factor, "direction up"),
    ("upside_down", Unit::YesOrNo, "upside down over something"),
    ("velocity", Unit::MetrePerSecond, "velocity"),
    (
        "velocity_change",
        Unit::MetrePerSecond,
        "change of the velocity",
    ),
    (
        "wanted_steering",
        Unit::Factor,
        "steering that is asked for",
    ),
    ("wheel_place", Unit::Metre, "wheel in the car"),
    ("wheel_travel", Unit::Metre, "travel of the springs"),
];

/// The unit of a quantity, and what people call it.
pub fn quantity(name: &str) -> (Unit, &'static str) {
    match QUANTITIES.binary_search_by(|q| q.0.cmp(name)) {
        Ok(i) => (QUANTITIES[i].1, QUANTITIES[i].2),
        Err(_) => (Unit::Game, ""),
    }
}

/// The inputs of an equation, by name. What is missing counts as 0.
pub(super) struct Args<'a>(pub &'a [Input]);

impl Args<'_> {
    fn get(&self, name: &str) -> Option<Value> {
        self.0.iter().find(|i| i.name == name).map(|i| i.value)
    }
    fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
    fn n(&self, name: &str) -> i32 {
        match self.get(name) {
            Some(Value::Number(n) | Value::Count(n)) => n,
            _ => 0,
        }
    }
    fn v(&self, name: &str) -> Vec3 {
        match self.get(name) {
            Some(Value::Vector(v)) => v,
            _ => [0; 3],
        }
    }
    fn is(&self, name: &str) -> bool {
        self.get(name) == Some(Value::Flag(true))
    }
    fn all<'s>(&'s self, name: &'s str) -> impl Iterator<Item = Value> + 's {
        self.0
            .iter()
            .filter(move |i| i.name == name)
            .map(|i| i.value)
    }
    /// The sum of all vectors of that name.
    fn sum(&self, name: &str) -> Vec3 {
        self.all(name).fold([0; 3], |sum, v| match v {
            Value::Vector(v) => add(sum, v),
            _ => sum,
        })
    }
    fn any(&self, name: &str, value: Value) -> bool {
        self.all(name).any(|v| v == value)
    }
    /// The car's directions and place, now or before the step.
    fn body(&self, old: bool) -> Frame {
        let [left, up, forward, position] = if old {
            ["old_left", "old_up", "old_forward", "old_position"]
        } else {
            ["left", "up", "forward", "position"]
        };
        Frame {
            left: self.v(left),
            up: self.v(up),
            forward: self.v(forward),
            position: self.v(position),
        }
    }
    /// Gravity, brakes and springs work for one step.
    fn dt(&self) -> i32 {
        self.n("step_time")
    }
}

/// One case of a rule. Both texts are in the notation of [`Equation::formula`], so that a test can read them and work them out.
struct Case {
    applies: fn(&Args<'_>) -> bool,
    formula: &'static str,
    why: &'static str,
}

struct Spec {
    name: &'static str,
    phase: Phase,
    out: &'static str,
    inputs: &'static [&'static str],
    about: &'static str,
    /// The first one that applies, and the last one always does.
    cases: &'static [Case],
    compute: fn(&Args<'_>) -> Value,
}

macro_rules! rules {
    ($($rule:ident $name:literal $phase:ident -> $out:literal [$($input:literal)*] $about:literal
        { $($f:ident: $when:expr => $formula:literal, $why:literal;)* } |$c:ident| $kind:ident $compute:expr;)*) => {
        /// A rule of the game: one kind of [`Equation`].
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Rule { $(#[doc = $about] $rule,)* }

        impl Rule {
            pub const ALL: &'static [Rule] = &[$(Rule::$rule,)*];
        }

        static SPECS: &[Spec] = &[$(Spec {
            name: $name,
            phase: Phase::$phase,
            out: $out,
            inputs: &[$($input,)*],
            about: $about,
            cases: &[$(Case { applies: |$f: &Args<'_>| $when, formula: $formula, why: $why },)*],
            compute: |$c: &Args<'_>| Value::$kind($compute),
        },)*];
    };
}

/// The change that stops `speed`, but at most `limit`.
fn stopping(speed: i32, limit: i32) -> i32 {
    if speed < limit.wrapping_neg() {
        limit
    } else if speed < limit {
        speed.wrapping_neg()
    } else {
        limit.wrapping_neg()
    }
}

/// `v * k - v`: what it takes to leave that part of `v`.
fn down_to(v: Vec3, k: i32) -> Vec3 {
    sub(scale(v, k), v)
}

/// One part of a frame turned about an axis.
fn turned(a: &Args<'_>, name: &str) -> Vec3 {
    Frame::turn_about(unit(a.v("spin")), a.n("turn_angle")).turn(a.v(name))
}

/// The slowing of the spin about the car's own axes.
fn slowing(a: &Args<'_>) -> Vec3 {
    let body = Frame {
        position: [0; 3],
        ..a.body(false)
    };
    let spin = body.undone().place(a.v("spin"));
    let tilting = a.n("tilting_friction");
    [
        mul(spin[0], tilting).wrapping_neg(),
        mul(spin[1], a.n("turning_friction")).wrapping_neg(),
        mul(spin[2], tilting).wrapping_neg(),
    ]
}

fn clamped_compression(compression: i32, travel: i32) -> i32 {
    let c = compression.min(travel / 2);
    c.max(travel.wrapping_neg() / 2)
}

/// Where the pieces of the ray's way to a triangle's plane are, as `rays.rs` has them.
fn triangle_distance(a: &Args<'_>) -> i32 {
    let facing = dot_wide(a.v("ray_direction"), a.v("triangle_cross")).wrapping_neg();
    let from = sub(a.v("ray_start"), a.v("triangle_corner"));
    if facing <= 0 {
        return 0;
    }
    (dot_wide(from, a.v("triangle_cross")).wrapping_mul((1i64 << 56) / facing) >> 44) as i32
}

/// The way of a ray to the endless ground.
fn ground_distance(a: &Args<'_>) -> i32 {
    let start = a.v("ray_start");
    let end = add(start, scale(a.v("ray_direction"), a.n("ray_length")));
    let along = div(start[1].wrapping_neg(), end[1].wrapping_sub(start[1]));
    length(scale(sub(end, start), along))
}

/// The part of a slide that goes into the store: what straight wheels leave of it is not collected.
fn stored_slide(a: &Args<'_>) -> i32 {
    let steering = a.n("steering").wrapping_abs();
    let energy = a.n("slide_energy");
    if ONE.wrapping_sub(steering) < 0xE66 {
        let slid = mul(a.n("side_speed"), a.dt()).wrapping_abs();
        energy.wrapping_add(mul(slid, steering))
    } else {
        energy
    }
}

/// How the car asks for the other direction: it is slow and brakes.
fn asks_for_other_direction(a: &Args<'_>) -> bool {
    let steep = ONE.wrapping_sub(a.v("up")[1].wrapping_abs());
    let slow = mul(steep, 10 * ONE).wrapping_add(205);
    a.n("forward_speed").wrapping_abs() < slow && a.n("braking") > 0
}

fn longest(v: Vec3, most: i32) -> Vec3 {
    sub(scale(unit(v), most), v)
}

fn loop_limit(a: &Args<'_>) -> i32 {
    if a.is("is_desert") {
        48 * ONE
    } else {
        64 * ONE
    }
}

/// Changes up, which also starts the pause.
fn changes_up(a: &Args<'_>) -> bool {
    a.n("gear") > 0 && a.n("rpm") > a.n("rpm_auto_upshift") && a.n("gear") < a.n("gears")
}

/// Where the move of the step takes the car.
fn new_place(a: &Args<'_>) -> Vec3 {
    add(a.v("position"), scale(a.v("moving"), a.dt()))
}

fn on_the_roof(a: &Args<'_>) -> bool {
    a.v("up")[1] < 0 && a.is("upside_down")
}

fn beyond_the_world(p: Vec3) -> bool {
    p[0].min(p[2]) < POSITIONS_LOW || p[0].max(p[2]) > POSITIONS_HIGH
}

/// Where a wheel's ray starts, if that is above the ground.
fn ray_from(a: &Args<'_>) -> Vec3 {
    let up = a.v("up");
    let bottom = sub(
        a.body(false).place(a.v("wheel_place")),
        scale(up, a.n("radius")),
    );
    add(bottom, scale(up, 0x1800))
}

const POSITIONS_LOW: i32 = -0x2_FFFF;
const POSITIONS_HIGH: i32 = 0x29_0000;

rules! {
    // ---- What the wheels stand on ----
    CountedSurface "counted_surface" Surface -> "counted" ["surface"]
        "The surface under most of the wheels gives the numbers for grip, drag and steering. Of equally many, the one with the lowest number wins."
        {
            _a: true => "the most common of {surface}", "";
        }
        |a| Count {
            let mut on = [0u8; 13];
            for v in a.all("surface") {
                if let Value::Count(s) = v
                    && let Some(n) = usize::try_from(s.wrapping_add(1)).ok().and_then(|i| on.get_mut(i))
                {
                    *n += 1;
                }
            }
            let (mut counted, mut most) = (-1, 0);
            for (s, &n) in (-1..).zip(&on) {
                if n > most {
                    (counted, most) = (s, n);
                }
            }
            counted
        };
    OnBoost "on_boost" Surface -> "on_boost" ["surface"]
        "One wheel on a boost is enough."
        {
            _a: true => "one of {surface} is a boost", "";
        }
        |a| Flag a.any("surface", Value::Count(7));
    OnLoop "on_loop" Surface -> "on_loop" ["surface"]
        "One wheel on a loop's track is enough. In a loop the car is held to the track and feels no walls."
        {
            _a: true => "one of {surface} is a loop", "";
        }
        |a| Flag a.any("surface", Value::Count(9));
    OnHalfLoop "on_half_loop" Surface -> "on_half_loop" ["surface"]
        "One wheel on a half loop's track is enough."
        {
            _a: true => "one of {surface} is a half loop", "";
        }
        |a| Flag a.any("surface", Value::Count(10));
    OnTrap "on_trap" Surface -> "on_trap" ["surface" "on_trap" "on_boost"]
        "A speed trap keeps its hold on the car after the car has left it. Only a boost, a checkpoint or a restart ends it."
        {
            a: a.is("on_boost") => "no", "because a boost ends it";
            _a: true => "{on_trap} or one of {surface} is a speed trap", "";
        }
        |a| Flag (a.is("on_trap") || a.any("surface", Value::Count(8))) && !a.is("on_boost");
    KeepsDrive "keeps_drive" Surface -> "kept_drive" ["drive"]
        "When a car touches a speed trap, the gas stays as it was at that moment."
        {
            _a: true => "{drive}", "";
        }
        |a| Number a.n("drive");
    PullFactor "pull_factor" Surface -> "pull_factor" ["on_boost" "on_trap" "pull_factor" "speed_boost_torque"]
        "A boost multiplies the engine's pull. A speed trap takes more of it away with every step."
        {
            a: a.is("on_boost") => "{speed_boost_torque}", "because the car is on a boost";
            a: a.is("on_trap") => "{pull_factor}", "because the speed trap goes on from there";
            _a: true => "1", "because nothing special is under the wheels";
        }
        |a| Number if a.is("on_boost") {
            a.n("speed_boost_torque")
        } else if a.is("on_trap") {
            a.n("pull_factor")
        } else {
            ONE
        };
    StepsOnHalfLoop "steps_on_half_loop" Surface -> "steps_on_half_loop" ["on_half_loop" "steps_on_half_loop"]
        "After 6 steps on a half loop the car feels no walls."
        {
            a: a.is("on_half_loop") => "{steps_on_half_loop} + 1", "";
            _a: true => "0", "because the car has left the half loop";
        }
        |a| Count if a.is("on_half_loop") { a.n("steps_on_half_loop").wrapping_add(1) } else { 0 };

    // ---- Steering and engine ----
    Steering "steering" Engine -> "steering" ["steering" "wanted_steering" "steer_rate" "step_time"]
        "The front wheels turn towards where the driver steers, at a fixed rate."
        {
            a: a.n("wanted_steering") > a.n("steering") => "{steering} + {steer_rate} × {step_time}, at most {wanted_steering}", "because {wanted_steering} is above {steering}";
            a: a.n("wanted_steering") < a.n("steering") => "{steering} − {steer_rate} × {step_time}, at least {wanted_steering}", "because {wanted_steering} is below {steering}";
            _a: true => "{steering}", "because the wheels point where they should";
        }
        |a| Number {
            let (now, wanted) = (a.n("steering"), a.n("wanted_steering"));
            let way = mul(a.n("steer_rate"), a.dt());
            let to = if wanted > now {
                now.wrapping_add(way).min(wanted)
            } else if wanted < now {
                now.wrapping_sub(way).max(wanted)
            } else {
                now
            };
            to.clamp(-0xFFF, ONE)
        };
    SteeringSpringSpeed "steering_spring_speed" Engine -> "steering_spring_speed"
        ["steering_spring_speed" "wanted_steering" "steering" "steer_spring" "steer_friction" "step_time"]
        "A spring pulls the front wheels towards where the driver steers. No car of the game has this."
        {
            _a: true => "{steering_spring_speed} + (({wanted_steering} − {steering}) × {steer_spring} − {steering_spring_speed} × {steer_friction}) × {step_time}", "";
        }
        |a| Number {
            let speed = a.n("steering_spring_speed");
            let pull = mul(a.n("wanted_steering").wrapping_sub(a.n("steering")), a.n("steer_spring"));
            let slowed = mul(speed, a.n("steer_friction"));
            speed.wrapping_add(mul(pull.wrapping_sub(slowed), a.dt()))
        };
    SpringSteering "spring_steering" Engine -> "steering" ["steering" "steering_spring_speed" "step_time"]
        "The front wheels move with the speed the spring gave them. No car of the game has this."
        {
            _a: true => "{steering} + {steering_spring_speed} × {step_time}, between −1 and 1", "";
        }
        |a| Number a.n("steering").wrapping_add(mul(a.n("steering_spring_speed"), a.dt())).clamp(-0xFFF, ONE);
    ForwardSpeed "forward_speed" Engine -> "forward_speed" ["forward" "velocity"]
        "How much of the movement goes where the car points."
        {
            _a: true => "{forward} · {velocity}", "";
        }
        |a| Number dot(a.v("forward"), a.v("velocity"));
    SideSpeed "side_speed" Engine -> "side_speed" ["left" "velocity"]
        "How much of the movement goes across the car, to its left above 0. This is what the grip has to stop."
        {
            _a: true => "{left} · {velocity}", "";
        }
        |a| Number dot(a.v("left"), a.v("velocity"));
    TrapPull "trap_pull" Engine -> "pull_factor" ["pull_factor" "speed_trap_torque"]
        "A speed trap leaves a little less of the engine's pull with every step."
        {
            a: mul(a.n("pull_factor"), a.n("speed_trap_torque")) < 32 => "0", "because {pull_factor} × {speed_trap_torque} is below 0.0078, hardly anything";
            _a: true => "{pull_factor} × {speed_trap_torque}", "";
        }
        |a| Number {
            let left = mul(a.n("pull_factor"), a.n("speed_trap_torque"));
            if left < 32 { 0 } else { left }
        };
    Drive "drive" Engine -> "drive" ["on_boost" "on_trap" "kept_drive" "accelerator" "brake" "forward_speed" "speed" "half_first_gear_speed"]
        "What the engine is asked for: forward above 0, braking or backwards below."
        {
            a: a.is("on_boost") => "1", "because a boost counts as the accelerator, fully pressed";
            a: a.is("on_trap") && a.n("forward_speed") > 0x19A && a.n("brake") > 0 => "−{brake}", "because {brake} is above 0 and {forward_speed} is above 0.1, which works on a speed trap, too";
            a: a.is("on_trap") => "{kept_drive}", "because a speed trap keeps the gas as it was";
            a: a.n("accelerator") > 0 && a.n("brake") > 0 && a.n("speed") < a.n("half_first_gear_speed") => "1", "because both pedals are held, and {speed} is below {half_first_gear_speed}";
            a: a.n("accelerator") > 0 && a.n("brake") > 0 => "0", "because both pedals are held, and {speed} is not below {half_first_gear_speed}";
            a: a.n("accelerator") > 0 => "{accelerator}", "";
            _a: true => "−{brake}", "because the accelerator is not held";
        }
        |a| Number if a.is("on_boost") {
            ONE
        } else if a.is("on_trap") {
            if a.n("forward_speed") > 0x19A && a.n("brake") > 0 {
                a.n("brake").wrapping_neg()
            } else {
                a.n("kept_drive")
            }
        } else if a.n("accelerator") > 0 && a.n("brake") > 0 {
            if a.n("speed") < a.n("half_first_gear_speed") { ONE } else { 0 }
        } else if a.n("accelerator") > 0 {
            a.n("accelerator")
        } else {
            a.n("brake").wrapping_neg()
        };
    Gas "gas" Engine -> "gas" ["drive" "gear" "shift_pause"]
        "The engine only pulls in the direction of its gear, and not in the short pause after changing up."
        {
            a: a.n("shift_pause") > 0 => "0", "because the pause after changing up is not over: {shift_pause} is above 0";
            a: a.n("drive") >= 0 && a.n("gear") > 0 => "{drive}", "because {gear} is above 0";
            a: a.n("drive") <= 0 && a.n("gear") < 0 => "−{drive}", "because {gear} is below 0";
            _a: true => "0", "because the engine is asked for the other direction than its gear's";
        }
        |a| Number {
            let (drive, gear) = (a.n("drive"), a.n("gear"));
            if a.n("shift_pause") > 0 {
                0
            } else if drive >= 0 && gear > 0 {
                drive
            } else if drive <= 0 && gear < 0 {
                drive.wrapping_neg()
            } else {
                0
            }
        };
    Braking "braking" Engine -> "braking" ["drive" "gear" "forward_speed"]
        "The brakes work when the driver asks for the other direction than the car rolls, or than its gear."
        {
            a: a.n("gear") > 0 && a.n("drive") < 0 => "−{drive}", "because {drive} is below 0 and {gear} is above 0";
            a: a.n("gear") > 0 && a.n("drive") > 0 && a.n("forward_speed") <= 0 => "{drive}", "because the car does not roll forward: {forward_speed} is not above 0";
            a: a.n("gear") > 0 => "0", "because nothing asks for the other direction";
            a: a.n("drive") > 0 => "{drive}", "because {drive} is above 0 and {gear} is below 1";
            a: a.n("drive") < 0 && a.n("forward_speed") >= 0 => "−{drive}", "because the car does not roll backwards: {forward_speed} is not below 0";
            _a: true => "0", "because nothing asks for the other direction";
        }
        |a| Number {
            let (drive, speed) = (a.n("drive"), a.n("forward_speed"));
            if a.n("gear") > 0 {
                if drive < 0 {
                    drive.wrapping_neg()
                } else if drive > 0 && speed <= 0 {
                    drive
                } else {
                    0
                }
            } else if drive > 0 {
                drive
            } else if drive < 0 && speed >= 0 {
                drive.wrapping_neg()
            } else {
                0
            }
        };
    OtherDirection "other_direction" Engine -> "gear" ["gear" "hold_time" "up" "forward_speed" "braking" "step_time"]
        "A nearly standing car that was asked for the other direction for 0.05 s changes between the first gear and reverse. On a slope it may be faster."
        {
            a: asks_for_other_direction(a) && a.n("hold_time").wrapping_add(a.dt()) > 205 && a.n("gear") == -1 => "1", "because {hold_time} + {step_time} is above 0.05, {braking} is above 0, |{forward_speed}| is below (1 − |the height of {up}|) × 10 + 0.05";
            a: asks_for_other_direction(a) && a.n("hold_time").wrapping_add(a.dt()) > 205 => "−1", "because {hold_time} + {step_time} is above 0.05, {braking} is above 0, |{forward_speed}| is below (1 − |the height of {up}|) × 10 + 0.05";
            _a: true => "{gear}", "";
        }
        |a| Count if asks_for_other_direction(a) && a.n("hold_time").wrapping_add(a.dt()) > 205 {
            if a.n("gear") == -1 { 1 } else { -1 }
        } else {
            a.n("gear")
        };
    DirectionHoldTime "direction_hold_time" Engine -> "hold_time" ["hold_time" "up" "forward_speed" "braking" "step_time"]
        "How long a nearly standing car has been asked for the other direction. The game does not start again from 0 when the button is let go."
        {
            a: !asks_for_other_direction(a) => "{hold_time}", "because the car does not brake while it nearly stands";
            a: a.n("hold_time").wrapping_add(a.dt()) > 205 => "0", "because {hold_time} + {step_time} is above 0.05: the gear changes";
            _a: true => "{hold_time} + {step_time}", "because {braking} is above 0, |{forward_speed}| is below (1 − |the height of {up}|) × 10 + 0.05";
        }
        |a| Number {
            let time = a.n("hold_time");
            if asks_for_other_direction(a) {
                let time = time.wrapping_add(a.dt());
                if time > 205 { 0 } else { time }
            } else {
                time
            }
        };
    Rpm "rpm" Engine -> "rpm" ["forward_speed" "ratio" "rpm_min"]
        "The engine turns as fast as the wheels make it in this gear, but never slower than when idling."
        {
            _a: true => "{forward_speed} / {ratio} × 1024, at least {rpm_min}", "";
        }
        |a| Number div(a.n("forward_speed"), a.n("ratio")).wrapping_shl(10).max(a.n("rpm_min"));
    Torque "torque" Engine -> "torque"
        ["rpm" "gear" "gear_torque" "start_rpm" "rpm_auto_upshift" "rpm_max" "full_engine_braking_rpm" "over_rpm_torque"]
        "How strong the engine is at this speed: it grows up to full strength, stays there, and fades above the revolutions at which it changes up."
        {
            a: a.n("gear") == 0 => "0", "because there is no gear in";
            a: a.n("rpm") < a.n("start_rpm") => "{gear_torque} × ({rpm} / {start_rpm})", "because {rpm} is below {start_rpm}";
            a: a.n("rpm") < a.n("rpm_auto_upshift") => "{gear_torque}", "because {rpm} is below {rpm_auto_upshift}: full strength";
            a: a.n("rpm") < a.n("rpm_max") => "{gear_torque} − {gear_torque} × (({rpm} − {rpm_auto_upshift}) / ({rpm_max} − {rpm_auto_upshift}))", "because {rpm} is not below {rpm_auto_upshift}: it fades";
            a: a.n("rpm") < a.n("full_engine_braking_rpm") => "{over_rpm_torque} × (({rpm} − {rpm_max}) / ({full_engine_braking_rpm} − {rpm_max}))", "because {rpm} is not below {rpm_max}: the engine brakes";
            _a: true => "{over_rpm_torque}", "because {rpm} is not below {full_engine_braking_rpm}: the engine brakes fully";
        }
        |a| Number {
            let (rpm, full, up, most) = (a.n("rpm"), a.n("gear_torque"), a.n("rpm_auto_upshift"), a.n("rpm_max"));
            let over = |low: i32, high: i32| div(rpm.wrapping_sub(low), high.wrapping_sub(low));
            if a.n("gear") == 0 {
                0
            } else if rpm < a.n("start_rpm") {
                mul(full, div(rpm, a.n("start_rpm")))
            } else if rpm < up {
                full
            } else if rpm < most {
                full.wrapping_add(mul(full.wrapping_neg(), over(up, most)))
            } else if rpm < a.n("full_engine_braking_rpm") {
                mul(a.n("over_rpm_torque"), over(most, a.n("full_engine_braking_rpm")))
            } else {
                a.n("over_rpm_torque")
            }
        };
    Pull "pull" Engine -> "pull" ["torque" "gas" "ratio"]
        "The acceleration the engine has to give in this gear: the lower the gear, the more."
        {
            a: a.n("torque") < 0 => "{torque} / {ratio}", "because {torque} is below 0: an engine that brakes needs no gas";
            _a: true => "{torque} × {gas} / {ratio}", "";
        }
        |a| Number {
            let counts = if a.n("torque") < 0 { ONE } else { a.n("gas").max(0) };
            div(mul(a.n("torque"), counts), a.n("ratio"))
        };
    Coasting "coasting" Engine -> "coasting" ["gas" "ratio" "falling_rpm_friction"]
        "Without gas the engine slows the car down."
        {
            a: a.n("gas") != 0 => "0", "because there is gas";
            a: a.n("ratio") == 0 => "0", "because there is no gear in";
            _a: true => "{falling_rpm_friction}", "because there is no gas";
        }
        |a| Number if a.n("gas") == 0 && a.n("ratio") != 0 { a.n("falling_rpm_friction") } else { 0 };
    ShiftPause "shift_pause" Engine -> "shift_pause" ["shift_pause" "step_time" "gear" "gears" "rpm" "rpm_auto_upshift" "gear_up_shift_delay"]
        "After changing up the engine does not pull for a moment."
        {
            a: changes_up(a) => "{gear_up_shift_delay}", "because it changes up now: {rpm} is above {rpm_auto_upshift}, {gear} is above 0, {gear} is below {gears}";
            _a: true => "{shift_pause} − {step_time}, at least 0", "";
        }
        |a| Number if changes_up(a) {
            a.n("gear_up_shift_delay")
        } else if a.n("shift_pause") > 0 {
            a.n("shift_pause").wrapping_sub(a.dt()).max(0)
        } else {
            a.n("shift_pause")
        };
    NextGear "next_gear" Engine -> "gear" ["gear" "gears" "rpm" "rpm_auto_upshift" "downshift_rpm"]
        "The gearbox changes by itself: up when the engine turns too fast, down when it turns too slowly. It counts from the next step on."
        {
            a: changes_up(a) => "{gear} + 1", "because {rpm} is above {rpm_auto_upshift}, {gear} is above 0, {gear} is below {gears}";
            a: a.n("gear") > 1 && a.has("downshift_rpm") && a.n("rpm") < a.n("downshift_rpm") => "{gear} − 1", "because {rpm} is below {downshift_rpm}, {gear} is above 1";
            _a: true => "{gear}", "";
        }
        |a| Count {
            let gear = a.n("gear");
            if changes_up(a) {
                gear.wrapping_add(1)
            } else if gear > 1 && a.has("downshift_rpm") && a.n("rpm") < a.n("downshift_rpm") {
                gear.wrapping_sub(1)
            } else {
                gear
            }
        };

    // ---- The engine pushes ----
    RoadDirection "road_direction" Push -> "road_direction" ["ground"]
        "The mean direction of the ground under the wheels that touch it, straight away from the road."
        {
            _a: true => "the direction of {ground}", "";
        }
        |a| Vector unit(a.sum("ground"));
    EnginePush "engine_push" Push -> "velocity_change" ["forward" "road_direction" "pull_factor" "pull" "step_time"]
        "The engine pushes the car forward, along the road and not into it. That takes one wheel on the ground."
        {
            _a: true => "({forward} − {road_direction} × ({road_direction} · {forward})) × ({pull_factor} × {pull} × {step_time})", "";
        }
        |a| Vector {
            let along = without_part_along(a.v("forward"), a.v("road_direction"));
            scale(along, mul(mul(a.n("pull_factor"), a.n("pull")), a.dt()))
        };
    LostGrip "lost_grip" Push -> "lost_grip" ["lost_grip" "brake" "gear" "wanted_steering" "power_slide_increment" "power_slide_decrement"]
        "Braking while steering loosens the grip, step by step, up to 97.5 %. That is how a drift begins. Without it the grip comes back."
        {
            a: a.n("brake") != 0 && a.n("gear") != -1 && a.n("wanted_steering").wrapping_abs() > ONE / 2 => "{lost_grip} + {power_slide_increment}, at most 0.975", "because the brake is held in a turn, and not in reverse gear: |{wanted_steering}| is above 0.5, {brake} is above 0";
            a: a.n("lost_grip") > 0 => "{lost_grip} − {power_slide_decrement}, at least 0", "because the car does not brake in a turn now";
            _a: true => "{lost_grip}", "";
        }
        |a| Number {
            let lost = a.n("lost_grip");
            if a.n("brake") != 0 && a.n("gear") != -1 && a.n("wanted_steering").wrapping_abs() > ONE / 2 {
                lost.wrapping_add(a.n("power_slide_increment")).min(0xF9A)
            } else if lost > 0 {
                lost.wrapping_sub(a.n("power_slide_decrement")).max(0)
            } else {
                lost
            }
        };

    // ---- Grip, brakes, gravity ----
    SideLimit "side_limit" Grip -> "side_limit" ["speed" "side_friction" "lost_grip" "step_time"]
        "The grip there is: the most side speed it can take away in this step. The game reckons with one grip for the whole car, not one for each wheel."
        {
            a: a.n("speed") < 0x2000 => "500 × {step_time}", "because {speed} is below 2: so slow nothing slides";
            _a: true => "{side_friction} × (1 − {lost_grip}) × {step_time}", "";
        }
        |a| Number {
            let grip = if a.n("speed") < 0x2000 {
                500 * ONE
            } else {
                mul(a.n("side_friction"), ONE.wrapping_sub(a.n("lost_grip")))
            };
            mul(grip, a.dt())
        };
    SideGrip "side_grip" Grip -> "velocity_change" ["left" "side_speed" "side_limit"]
        "The grip stops the car from going sideways. If more is needed than there is, the rest of the side speed stays: the car slides."
        {
            a: a.n("side_speed") < a.n("side_limit").wrapping_neg() => "{left} × {side_limit}", "because {side_speed} is below −{side_limit}: the rest of the side speed stays";
            a: a.n("side_speed") < a.n("side_limit") => "{left} × (−{side_speed})", "because |{side_speed}| is not above {side_limit}: all of it is stopped";
            _a: true => "{left} × (−{side_limit})", "because {side_speed} is not below {side_limit}: the rest of the side speed stays";
        }
        |a| Vector scale(a.v("left"), stopping(a.n("side_speed"), a.n("side_limit")));
    ForwardLimit "forward_limit" Grip -> "forward_limit"
        ["braking" "brake_friction" "coasting" "shift_pause" "accelerator" "slowed_steering" "steer_brake_friction" "speed"
         "steer_brake_friction_low" "steer_brake_friction_high" "step_time"]
        "What slows the car along its way: the brakes, the engine without gas, and turned front wheels. In the pause after changing up the engine does not."
        {
            a: a.n("shift_pause") == 0 || a.n("accelerator") == 0 => "({braking} × {brake_friction} + {coasting} + |{slowed_steering}| × {steer_brake_friction} × how far {speed} is from {steer_brake_friction_low} to {steer_brake_friction_high}) × {step_time}", "";
            _a: true => "({braking} × {brake_friction} + |{slowed_steering}| × {steer_brake_friction} × how far {speed} is from {steer_brake_friction_low} to {steer_brake_friction_high}) × {step_time}", "because in the pause after changing up the engine does not slow the car: {shift_pause} is above 0";
        }
        |a| Number {
            let mut friction = if a.n("braking") > 0 { mul(a.n("braking"), a.n("brake_friction")) } else { 0 };
            if a.n("shift_pause") == 0 || a.n("accelerator") == 0 {
                friction = friction.wrapping_add(a.n("coasting"));
            }
            let steering = mul(a.n("slowed_steering").wrapping_abs(), a.n("steer_brake_friction"));
            let part = fraction_between(a.n("speed"), a.n("steer_brake_friction_low"), a.n("steer_brake_friction_high"));
            mul(friction.wrapping_add(mul(steering, part)), a.dt())
        };
    Slowing "slowing" Grip -> "velocity_change" ["forward" "forward_speed" "forward_limit"]
        "Brakes and engine slow the car, but never turn its movement round."
        {
            a: a.n("forward_speed") < a.n("forward_limit").wrapping_neg() => "{forward} × {forward_limit}", "because the car goes backwards: {forward_speed} is below −{forward_limit}";
            a: a.n("forward_speed") < a.n("forward_limit") => "{forward} × (−{forward_speed})", "because |{forward_speed}| is not above {forward_limit}: it is stopped along its way";
            _a: true => "{forward} × (−{forward_limit})", "";
        }
        |a| Vector scale(a.v("forward"), stopping(a.n("forward_speed"), a.n("forward_limit")));
    Drag "drag" Grip -> "velocity_change" ["velocity" "drag" "step_time"]
        "The surface slows the car a little, the more the faster it is. On grass and sand much more."
        {
            _a: true => "−{velocity} × ({drag} × {step_time})", "";
        }
        |a| Vector neg(scale(a.v("velocity"), mul(a.n("drag"), a.dt())));
    PushFades "push_fades" Grip -> "push" ["push"]
        "What is left of a wall's push fades by 5 % with every step."
        {
            _a: true => "{push} × 0.95", "";
        }
        |a| Vector scale(a.v("push"), 0xF33);
    KeptDirection "kept_direction" Grip -> "ground_direction" ["ground_direction"]
        "No wheel touches the ground, so the last direction of it stays."
        {
            _a: true => "the direction of {ground_direction}", "";
        }
        |a| Vector unit(a.v("ground_direction"));
    StepsOnGround "steps_on_ground" Grip -> "steps_on_ground" ["steps_on_ground"]
        "How long a wheel has been on the ground."
        {
            _a: true => "{steps_on_ground} + 1", "";
        }
        |a| Count a.n("steps_on_ground").wrapping_add(1);
    StepsInAir "steps_in_air" Grip -> "steps_in_air" ["steps_in_air"]
        "How long no wheel has touched the ground. After 4 steps the nose drops, after 8 the driver can turn the car."
        {
            _a: true => "{steps_in_air} + 1", "";
        }
        |a| Count a.n("steps_in_air").wrapping_add(1);
    Gravity "gravity" Grip -> "velocity_change" ["gravity" "step_time"]
        "Gravity pulls the car down, about four times as strongly as on earth."
        {
            _a: true => "(0, {gravity} × {step_time}, 0)", "";
        }
        |a| Vector [0, mul(a.n("gravity"), a.dt()), 0];
    LoopGravity "loop_gravity" Grip -> "velocity_change" ["gravity" "ground_direction" "speed" "step_time"]
        "In a loop the game turns gravity towards the track, the faster the car the more. So a fast car is held to the track."
        {
            _a: true => "g = (0, {gravity}, 0); (g + ({ground_direction} × {gravity} × 0.75 − g) × how far {speed} is from 2 to 22) × {step_time}", "";
        }
        |a| Vector {
            let g = a.n("gravity");
            let [x, y, z] = scale(scale(a.v("ground_direction"), g), 0xC00);
            let lean = fraction_between(a.n("speed"), 0x2000, 0x16000);
            let part = |v: i32| lean.wrapping_mul(v) >> 12;
            scale([part(x), g.wrapping_add(part(y.wrapping_sub(g))), part(z)], a.dt())
        };

    // ---- Turning and moving ----
    SpeedFraction "speed_fraction" Move -> "speed_fraction" ["forward_speed" "top_speed" "accelerator" "steer_speed_multiplier"]
        "How fast the car is, compared with its top speed: that decides how well it steers."
        {
            a: a.n("accelerator") == 0 => "{forward_speed} / {top_speed} × {steer_speed_multiplier}", "because the accelerator is not held";
            _a: true => "{forward_speed} / {top_speed}", "";
        }
        |a| Number {
            let part = div(a.n("forward_speed"), a.n("top_speed"));
            if a.n("accelerator") == 0 { mul(part, a.n("steer_speed_multiplier")) } else { part }
        };
    TurningStrength "turning_strength" Move -> "turning_strength"
        ["speed_fraction" "steer_effect_speed_fraction_1" "steer_effect_speed_fraction_2" "steer_when_slow" "steer_when_fast"]
        "A slow car turns sharply for each metre it drives, a fast one less."
        {
            _a: true => "t = how far {speed_fraction} is from {steer_effect_speed_fraction_1} to {steer_effect_speed_fraction_2}; {steer_when_slow} + ({steer_when_fast} − {steer_when_slow}) × (1 − (1 − t)²)", "";
        }
        |a| Number {
            let (first, second) = (a.n("steer_effect_speed_fraction_1"), a.n("steer_effect_speed_fraction_2"));
            let t = div(a.n("speed_fraction").wrapping_sub(first), second.wrapping_sub(first)).clamp(0, ONE);
            let (slow, fast) = (a.n("steer_when_slow"), a.n("steer_when_fast"));
            slow.wrapping_add(mul(fast.wrapping_sub(slow), ONE - mul(ONE - t, ONE - t)))
        };
    Turn "turn" Move -> "turn" ["steering" "turning_strength" "forward_speed" "step_time"]
        "How much turning the front wheels add. A car that stands does not turn, and one that rolls backwards turns the other way."
        {
            _a: true => "{steering} × {turning_strength} × {forward_speed} × {step_time}", "";
        }
        |a| Number mul(mul(mul(a.n("steering"), a.n("turning_strength")), a.n("forward_speed")), a.dt());
    SteeringTurn "steering_turn" Move -> "spin_change" ["up" "turn"]
        "The front wheels turn the car about its own upright axis."
        {
            _a: true => "−{up} × {turn}", "";
        }
        |a| Vector neg(scale(a.v("up"), a.n("turn")));
    SlideBoost "slide_boost" Move -> "velocity_change"
        ["forward" "slide_energy" "side_speed" "steering" "step_time" "drift_forward_multiplier" "accelerator"]
        "A slide gives something back, but only with the accelerator: what it has stored pushes the car forward, most of all when the front wheels are straight again."
        {
            a: a.n("accelerator") <= 0x19A => "(0, 0, 0)", "because the accelerator is not held";
            a: ONE.wrapping_sub(a.n("steering").wrapping_abs()) < 0xE66 => "e = {slide_energy} + |{side_speed} × {step_time}| × |{steering}|; {forward} × (e × {drift_forward_multiplier} × (1 − |{steering}|))", "because |{steering}| is above 0.1, {accelerator} is above 0.1";
            _a: true => "{forward} × ({slide_energy} × {drift_forward_multiplier} × (1 − |{steering}|))", "because the front wheels are nearly straight, {accelerator} is above 0.1";
        }
        |a| Vector if a.n("accelerator") <= 0x19A {
            [0; 3]
        } else {
            let straight = ONE.wrapping_sub(a.n("steering").wrapping_abs());
            scale(a.v("forward"), mul(mul(stored_slide(a), a.n("drift_forward_multiplier")), straight))
        };
    SlideEnergy "slide_energy" Move -> "slide_energy" ["slide_energy" "side_speed" "steering" "step_time" "drift_energy_decay"]
        "Sliding with turned front wheels stores something that comes back as speed. Part of it is lost with every step."
        {
            a: ONE.wrapping_sub(a.n("steering").wrapping_abs()) < 0xE66 => "({slide_energy} + |{side_speed} × {step_time}| × |{steering}|) × {drift_energy_decay}", "because |{steering}| is above 0.1";
            _a: true => "{slide_energy} × {drift_energy_decay}", "because the front wheels are nearly straight";
        }
        |a| Number mul(stored_slide(a), a.n("drift_energy_decay"));
    Still "still" Move -> "still" ["velocity" "push" "resting_on_roof" "accelerator"]
        "A car on its roof, or one that hardly moves without the accelerator, stands still."
        {
            a: a.is("resting_on_roof") => "yes", "because it lies on its roof";
            _a: true => "{accelerator} is 0 and |{velocity} + {push}|² is below 0.1", "";
        }
        |a| Flag {
            let moving = add(a.v("velocity"), a.v("push"));
            a.is("resting_on_roof") || (a.n("accelerator") == 0 && dot(moving, moving) < 0x19A)
        };
    Moving "moving" Move -> "moving" ["velocity" "push" "still"]
        "The car moves with its velocity, and with what is left of a wall's push."
        {
            a: a.is("still") => "(0, 0, 0)", "because it stands still";
            _a: true => "{velocity} + {push}", "";
        }
        |a| Vector if a.is("still") { [0; 3] } else { add(a.v("velocity"), a.v("push")) };
    TurnAngle "turn_angle" Move -> "turn_angle" ["spin" "still" "step_time"]
        "How far the car turns in this step."
        {
            a: a.is("still") => "0", "because it stands still";
            _a: true => "−|{spin}| × {step_time}", "";
        }
        |a| Number if a.is("still") { 0 } else { mul(length(a.v("spin")).wrapping_neg(), a.dt()) };
    TurnedLeft "turned_left" Move -> "left" ["left" "spin" "turn_angle"]
        "The car's directions are turned about the axis of its turning."
        {
            _a: true => "{left} turned by {turn_angle} about {spin}", "";
        }
        |a| Vector turned(a, "left");
    TurnedUp "turned_up" Move -> "up" ["up" "spin" "turn_angle"]
        "The car's directions are turned about the axis of its turning."
        {
            _a: true => "{up} turned by {turn_angle} about {spin}", "";
        }
        |a| Vector turned(a, "up");
    TurnedForward "turned_forward" Move -> "forward" ["forward" "spin" "turn_angle"]
        "The car's directions are turned about the axis of its turning."
        {
            _a: true => "{forward} turned by {turn_angle} about {spin}", "";
        }
        |a| Vector turned(a, "forward");
    Position "position" Move -> "position" ["position" "moving" "step_time" "up" "upside_down" "floor_under_roof"]
        "The new place. The game keeps a car out of the ground, and inside the world."
        {
            a: on_the_roof(a) && new_place(a)[1] < a.n("floor_under_roof") => "p = {position} + {moving} × {step_time}; the level part of p + (0, {floor_under_roof}, 0), x and z between −48 and 656", "because the roof rests there";
            a: !on_the_roof(a) && new_place(a)[1] < -0xCCC => "p = {position} + {moving} × {step_time}; the level part of p + (0, −0.5, 0), x and z between −48 and 656", "because it would be more than 0.8 m below the ground";
            a: beyond_the_world(new_place(a)) => "p = {position} + {moving} × {step_time}; p, x and z between −48 and 656", "because the world ends there";
            _a: true => "{position} + {moving} × {step_time}", "";
        }
        |a| Vector {
            let mut p = new_place(a);
            if on_the_roof(a) {
                if p[1] < a.n("floor_under_roof") {
                    p[1] = a.n("floor_under_roof");
                }
            } else if p[1] < -0xCCC {
                p[1] = -0x7FF;
            }
            for axis in [0, 2] {
                p[axis] = p[axis].clamp(POSITIONS_LOW, POSITIONS_HIGH);
            }
            p
        };
    RoofFloor "roof_floor" Move -> "velocity_change" ["velocity"]
        "A car that lands on its roof keeps 35 % of its speed, and none of it downwards."
        {
            _a: true => "the level part of {velocity} × 0.35 − {velocity}", "";
        }
        |a| Vector {
            let v = a.v("velocity");
            sub([mul(v[0], 0x59A), 0, mul(v[2], 0x59A)], v)
        };
    RoofFloorTurn "roof_floor_turn" Move -> "spin_change" ["spin"]
        "A car that lands on its roof keeps 45 % of its turning."
        {
            _a: true => "−{spin} × 0.55", "";
        }
        |a| Vector down_to(a.v("spin"), 0x733);
    RoofFloorPush "roof_floor_push" Move -> "push" ["push"]
        "A car that lands on its roof keeps 45 % of a wall's push."
        {
            _a: true => "{push} × 0.45", "";
        }
        |a| Vector scale(a.v("push"), 0x733);
    LiftedOut "lifted_out" Move -> "velocity_change" ["velocity"]
        "A car that has sunk into the ground is lifted out of it, and falls no further."
        {
            _a: true => "−the height part of {velocity}", "";
        }
        |a| Vector [0, a.v("velocity")[1].wrapping_neg(), 0];
    WorldEdge "world_edge" Move -> "velocity_change" ["velocity"]
        "At the edge of the world a car loses 3 % of its speed with every step."
        {
            _a: true => "−{velocity} × 0.03", "";
        }
        |a| Vector down_to(a.v("velocity"), 0xF85);
    Speed "speed" Move -> "speed" ["velocity"]
        "The speed that all rules use until the next move."
        {
            _a: true => "|{velocity}|", "";
        }
        |a| Number length(a.v("velocity"));
    SlowedSteering "slowed_steering" Move -> "slowed_steering" ["slowed_steering" "steering" "steer_brake_ramp"]
        "Turned front wheels slow the car, but only little by little."
        {
            _a: true => "{slowed_steering} + ({steering} − {slowed_steering}) × {steer_brake_ramp}", "";
        }
        |a| Number {
            let slowed = a.n("slowed_steering");
            slowed.wrapping_add(mul(a.n("steering").wrapping_sub(slowed), a.n("steer_brake_ramp")))
        };

    // ---- In the air ----
    AirTurn "air_turn" Air -> "spin_change" ["air_step" "held_left"]
        "After 8 steps in the air the driver can turn the car a little. Only the side that was pressed first counts until it lands."
        {
            a: a.is("held_left") => "(0, −{air_step}, 0)", "because left is held";
            _a: true => "(0, {air_step}, 0)", "because right is held";
        }
        |a| Vector [0, if a.is("held_left") { a.n("air_step").wrapping_neg() } else { a.n("air_step") }, 0];
    AirTurnFades "air_turn_fades" Air -> "air_step" ["air_step" "air_turn_decay"]
        "Every step of turning in the air adds less than the one before."
        {
            _a: true => "{air_step} × {air_turn_decay}", "";
        }
        |a| Number mul(a.n("air_step"), a.n("air_turn_decay"));
    AirBrake "air_brake" Air -> "velocity_change" ["forward" "air_brake"]
        "The brake slows the car in the air too, as long as that does not turn its movement round."
        {
            _a: true => "−{forward} × {air_brake}", "";
        }
        |a| Vector neg(scale(a.v("forward"), a.n("air_brake")));
    AirDrag "air_drag" Air -> "velocity_change" ["forward" "air_drag"]
        "Without the accelerator the car gets slower in a long jump."
        {
            _a: true => "−{forward} × {air_drag}", "";
        }
        |a| Vector neg(scale(a.v("forward"), a.n("air_drag")));

    // ---- Wheels and walls ----
    WheelRay "wheel_ray" Contacts -> "ray_start" ["wheel_place" "radius" "left" "up" "forward" "position"]
        "Each wheel feels for the road with a ray that starts 1.5 m above its lowest point and goes down to 1.2 m below it."
        {
            a: ray_from(a)[1] < 20 => "s = {position} + {wheel_place} in the car's directions + {up} × (1.5 − {radius}); the level part of s + (0, 0.005, 0)", "because it would start below the ground";
            _a: true => "{position} + {wheel_place} in the car's directions + {up} × (1.5 − {radius})", "";
        }
        |a| Vector {
            let mut start = ray_from(a);
            start[1] = start[1].max(20);
            start
        };
    HitTriangle "hit_triangle" Contacts -> "distance"
        ["ray_start" "ray_direction" "triangle_corner" "triangle_cross"]
        "Where the ray goes through the triangle, measured from the ray's start. If there are several, the game takes the first one in its own order, which need not be the nearest."
        {
            _a: true => "(({ray_start} − {triangle_corner}) · {triangle_cross}) / (−({ray_direction} · {triangle_cross}))", "";
        }
        |a| Number triangle_distance(a);
    HitGround "hit_ground" Contacts -> "distance" ["ray_start" "ray_direction" "ray_length"]
        "The ground at height 0 goes on for ever. A ray that starts above it and ends below it hits it, but only if it has hit nothing else: the ground comes last."
        {
            _a: true => "e = {ray_direction} × {ray_length}; |e × (the height of {ray_start} / the height of e)|", "";
        }
        |a| Number ground_distance(a);
    WheelTouches "wheel_touches" Contacts -> "touches" ["distance"]
        "A wheel touches when its lowest point is on the road or below it."
        {
            a: a.has("distance") => "{distance} is below 1.5", "";
            _a: true => "no", "because nothing is within reach";
        }
        |a| Flag a.has("distance") && 0x1800i32.wrapping_sub(a.n("distance")) > 0;
    SpringPressed "spring_pressed" Contacts -> "compression" ["distance" "wheel_travel" "radius"]
        "How far the road presses the spring in. It cannot go further than half its travel either way."
        {
            a: a.has("distance") => "1.5 − {distance}, between −{wheel_travel} / 2 and {wheel_travel} / 2", "";
            _a: true => "{radius} − 1.2, between −{wheel_travel} / 2 and {wheel_travel} / 2", "because nothing is within reach: it hangs down";
        }
        |a| Number {
            let pressed = if a.has("distance") {
                0x1800i32.wrapping_sub(a.n("distance"))
            } else {
                a.n("radius").wrapping_sub(0x1332)
            };
            clamped_compression(pressed, a.n("wheel_travel"))
        };
    OnGround "on_ground" Contacts -> "on_ground" ["touches"]
        "One wheel on the ground is enough for full grip, brakes and steering in the next step."
        {
            _a: true => "one of {touches} is yes", "";
        }
        |a| Flag a.any("touches", Value::Flag(true));
    Lever "lever" Contacts -> "lever" ["corner_place" "left" "up" "forward"]
        "From the middle of the car to the corner that hit something."
        {
            _a: true => "{corner_place} in the car's directions", "";
        }
        |a| Vector a.body(false).turn(a.v("corner_place"));
    CornerVelocity "corner_velocity" Contacts -> "corner_velocity"
        ["lever" "position" "corner_place" "old_left" "old_up" "old_forward" "old_position"]
        "How fast the corner itself moved in this step, with the car's turning in it."
        {
            _a: true => "({position} + {lever} − {old_position} − {corner_place} in the car's old directions) × 60.235", "";
        }
        |a| Vector {
            let now = add(a.v("position"), a.v("lever"));
            scale(sub(now, a.body(true).place(a.v("corner_place"))), div(ONE, STEP_TIME))
        };
    Approach "approach" Contacts -> "approach" ["corner_velocity" "normal"]
        "How fast the corner went into what it hit."
        {
            _a: true => "{corner_velocity} · {normal}, at most 0", "";
        }
        |a| Number dot(a.v("corner_velocity"), a.v("normal")).min(0);
    BounceStrength "bounce_strength" Contacts -> "strength" ["approach" "collision_elasticity" "lever" "normal"]
        "How strongly the car bounces off. A corner far from the middle bounces less, because the car could turn away."
        {
            _a: true => "−(1 + {collision_elasticity}) × {approach} / (0.1 + |{lever} crossed with {normal}|² / 2)", "";
        }
        |a| Number {
            let arm = cross(a.v("lever"), a.v("normal"));
            let resistance = div(ONE, 10 * ONE).wrapping_add(div(dot(arm, arm), 0x1FFE));
            div(mul(a.n("collision_elasticity").wrapping_add(ONE).wrapping_neg(), a.n("approach")), resistance)
        };
    CornerBounce "corner_bounce" Contacts -> "bounce" ["normal" "strength"]
        "The change of velocity this corner asks for. Upwards the game reckons differently than to the sides."
        {
            _a: true => "n = {normal} × {strength}; (the level part of n + the height part of n × (1 + the height of {normal})) × 0.1", "";
        }
        |a| Vector {
            let (n, strength) = (a.v("normal"), a.n("strength"));
            let impulse = [
                mul(n[0], strength),
                mul(mul(n[1].wrapping_add(ONE), strength), n[1]),
                mul(n[2], strength),
            ];
            scale(impulse, div(ONE, 10 * ONE))
        };
    CornerTurn "corner_turn" Contacts -> "corner_spin" ["lever" "normal" "distance" "is_rally"]
        "A corner that hits something after a long jump turns the car. On the ground it does not. The game turns the Rally car the other way round than the others."
        {
            a: a.is("is_rally") => "b = the direction of −{lever}; c = (the level part of b + the height part of b × 0.2) crossed with {normal} × (((3 − {distance}) / 2, at least 0) × 60); the level part of c × |the height of {normal} × 0.1| + the height part of c", "because the Rally car turns that way round";
            _a: true => "b = the direction of −{lever}; c = (the level part of b + the height part of b × 0.2) crossed with {normal} × (((3 − {distance}) / 2, at least 0) × 60); the level part of c × |the height of {normal} × 0.1| − the height part of c", "because the Stadium and the Desert car turn that way round";
        }
        |a| Vector {
            let normal = a.v("normal");
            let mut back = neg(unit(a.v("lever")));
            back[1] = mul(back[1], 0x333);
            let deep = (0x3000i32.wrapping_sub(a.n("distance")) / 2).max(0);
            let mut spin = scale(cross(back, normal), mul(deep, 60 * ONE));
            let flat = mul(normal[1], 0x19A).wrapping_abs();
            spin[0] = mul(spin[0], flat);
            spin[2] = mul(spin[2], flat);
            if !a.is("is_rally") {
                spin[1] = spin[1].wrapping_neg();
            }
            spin
        };
    CornerPush "corner_push" Contacts -> "corner_push" ["normal" "lever" "distance"]
        "What was hit pushes the car away for a moment, so that it does not stay inside."
        {
            _a: true => "the level part of (the direction of ({normal} − {lever} × 0.75)) × ({distance} × 4.25)", "";
        }
        |a| Vector {
            let away = unit(sub(a.v("normal"), scale(a.v("lever"), 0xC00)));
            scale([away[0], 0, away[2]], mul(a.n("distance"), 0x4400))
        };
    PushAdded "push_added" Contacts -> "push" ["push" "corner_push"]
        "The pushes of all corners come together."
        {
            _a: true => "{push} + {corner_push}", "";
        }
        |a| Vector add(a.v("push"), a.sum("corner_push"));
    UpsideDown "upside_down" Contacts -> "upside_down" ["up" "roof_hit"]
        "The car is on its head, and there is something within 2 m of its roof."
        {
            _a: true => "{roof_hit} and the height of {up} is below 0", "";
        }
        |a| Flag a.v("up")[1] < 0 && a.is("roof_hit");
    FloorUnderRoof "floor_under_roof" Contacts -> "floor_under_roof" ["hit_point"]
        "The height at which a car on its roof is stopped, from the next step on."
        {
            _a: true => "the height of {hit_point} + 1", "";
        }
        |a| Number a.v("hit_point")[1].wrapping_add(ONE);
    LoopHold "loop_hold" Contacts -> "velocity_change" ["loop_normal" "distance" "speed"]
        "In a loop the car is held to the track."
        {
            _a: true => "−{loop_normal} × |{distance}| × (how far {speed} is from 1 to 6 × 2)", "";
        }
        |a| Vector {
            let hold = mul(fraction_between(a.n("speed"), ONE, 0x6000), 0x2000);
            scale(scale(neg(a.v("loop_normal")), a.n("distance").wrapping_abs()), hold)
        };
    WallStop "wall_stop" Contacts -> "velocity_change" ["velocity" "normal" "hits"]
        "The part of the movement that goes into what was hit is taken away."
        {
            _a: true => "n = {normal} / {hits}; −n × (n · {velocity})", "";
        }
        |a| Vector {
            let hits = a.n("hits").max(1);
            let normal = a.sum("normal").map(|c| c.wrapping_div(hits));
            sub(without_part_along(a.v("velocity"), normal), a.v("velocity"))
        };
    WallBounce "wall_bounce" Contacts -> "velocity_change" ["bounce" "hits"]
        "The car bounces off, with the mean of what its corners ask for."
        {
            _a: true => "{bounce} × (1 / {hits})", "";
        }
        |a| Vector scale(a.sum("bounce"), div(ONE, a.n("hits") << 12));
    WallTurn "wall_turn" Contacts -> "spin_change" ["corner_spin" "hits"]
        "A hit after a long jump turns the car."
        {
            a: a.has("corner_spin") => "{corner_spin} × (1 / {hits})", "";
            _a: true => "(0, 0, 0)", "because the car was not in the air for more than 8 steps";
        }
        |a| Vector scale(a.sum("corner_spin"), div(ONE, a.n("hits") << 12));
    DesertHop "desert_hop" Contacts -> "velocity_change" ["bounce"]
        "Only the Desert car, and only in its first 16 steps on the ground: a corner that touches gently rising ground makes it hop, with 15 m/s."
        {
            _a: true => "the direction of {bounce} × 15", "";
        }
        |a| Vector scale(unit(a.sum("bounce")), 15 * ONE);
    WallDamping "wall_damping" Contacts -> "velocity_change" ["velocity" "is_desert"]
        "A crash costs 6.5 % of the speed that is left, but not of the Desert car's speed up or down."
        {
            a: a.is("is_desert") => "−the level part of {velocity} × 0.065", "because the Desert car keeps its speed up and down";
            _a: true => "−{velocity} × 0.065", "";
        }
        |a| Vector {
            let mut change = down_to(a.v("velocity"), 0xEF6);
            if a.is("is_desert") {
                change[1] = 0;
            }
            change
        };
    CrashDriveLoss "crash_drive_loss" Contacts -> "kept_drive" ["kept_drive"]
        "A crash takes a quarter off the gas that a speed trap keeps."
        {
            _a: true => "{kept_drive} − 0.25, at least 0", "";
        }
        |a| Number a.n("kept_drive").wrapping_sub(0x400).max(0);

    // ---- Springs ----
    SpringForce "spring_force" Springs -> "spring_force" ["ground" "compression" "suspension_force_y" "suspension_force_xz"]
        "A pressed spring pushes the car away from the road, the harder the further it is pressed."
        {
            _a: true => "p = {ground} × {compression}; the height part of p × {suspension_force_y} + the level part of p × {suspension_force_xz}", "";
        }
        |a| Vector {
            let press = scale(a.v("ground"), a.n("compression"));
            let sides = a.n("suspension_force_xz");
            [mul(press[0], sides), mul(press[1], a.n("suspension_force_y")), mul(press[2], sides)]
        };
    SpringTurning "spring_turning" Springs -> "spring_turning"
        ["ground" "compression" "wheel_place" "suspension_force_roll" "suspension_force_pitch" "left" "up" "forward"]
        "A spring lifts its own corner of the car, and so levels it."
        {
            _a: true => "({ground} × {compression}) crossed with (({wheel_place} stretched by ({suspension_force_roll}, 1, {suspension_force_pitch})) in the car's directions)", "";
        }
        |a| Vector {
            let place = a.v("wheel_place");
            let lever = a.body(false).turn([
                mul(place[0], a.n("suspension_force_roll")),
                place[1],
                mul(place[2], a.n("suspension_force_pitch")),
            ]);
            cross(scale(a.v("ground"), a.n("compression")), lever)
        };
    TurningSlowed "turning_slowed" Springs -> "turning_slowed" ["spin" "left" "up" "forward" "turning_friction" "tilting_friction"]
        "Turning dies out by itself. So the car stops turning when the front wheels are straight."
        {
            _a: true => "s = {spin} as seen from the car; −(the level part of s × {tilting_friction} + the height part of s × {turning_friction}) in the car's directions", "";
        }
        |a| Vector a.body(false).turn(slowing(a));
    Lean "lean" Springs -> "lean"
        ["lean" "speed" "body_roll_multiplier" "body_roll_max" "spin" "left" "up" "forward" "turning_friction"]
        "The body leans outwards in a turn, less if the car is tilted. That is only drawn: it changes nothing in the drive."
        {
            a: a.v("up")[1] < 0x9C3 => "s = the height of ({spin} as seen from the car) × {turning_friction}; ({lean} − {speed} × {body_roll_multiplier} × s / 128) × 0.9 × 0.8, between −{body_roll_max} and {body_roll_max}", "because the car is tilted: the height of {up} is below 0.61";
            _a: true => "s = the height of ({spin} as seen from the car) × {turning_friction}; ({lean} − {speed} × {body_roll_multiplier} × s / 128) × 0.8, between −{body_roll_max} and {body_roll_max}", "";
        }
        |a| Number {
            let more = mul(mul(a.n("speed"), a.n("body_roll_multiplier")), slowing(a)[1]) >> 7;
            let mut lean = a.n("lean").wrapping_add(more);
            if a.v("up")[1] < 0x9C3 {
                lean = mul(lean, 0xE66);
            }
            lean = mul(lean, 0xCCD);
            let most = a.n("body_roll_max");
            if lean > most {
                most
            } else if lean < most.wrapping_neg() {
                most.wrapping_neg()
            } else {
                lean
            }
        };
    NoseDrops "nose_drops" Springs -> "nose_turning" ["left" "up" "nose_drop"]
        "After 4 steps in the air the nose drops."
        {
            a: a.v("up")[1] >= 0xF29 => "−{left} × {nose_drop}", "";
            a: a.v("up")[1] > 0 => "−{left} × ({nose_drop} × (the height of {up} / 4))", "because the car is tilted: the height of {up} is below 0.95";
            _a: true => "(0, 0, 0)", "because the car is upside down";
        }
        |a| Vector {
            let (up, drop) = (a.v("up")[1], a.n("nose_drop"));
            let pull = if up >= 0xF29 {
                drop
            } else if up > 0 {
                mul(drop, up >> 2)
            } else {
                0
            };
            neg(scale(a.v("left"), pull))
        };
    SpringDamping "spring_damping" Springs -> "damping" ["velocity" "up" "suspension_friction" "springs"]
        "Every wheel on the ground damps going up and down, so that the car does not bob."
        {
            _a: true => "−{up} × (({velocity} · {up}) × ({suspension_friction} × {springs}))", "";
        }
        |a| Vector {
            let rising = dot(a.v("velocity"), a.v("up"));
            neg(scale(a.v("up"), mul(rising, a.n("suspension_friction").wrapping_mul(a.n("springs")))))
        };
    Springs "springs" Springs -> "velocity_change" ["spring_force" "damping" "step_time"]
        "All springs together carry the car."
        {
            a: a.has("spring_force") => "({spring_force} + {damping}) × {step_time}", "";
            _a: true => "(0, 0, 0)", "because no wheel is on the ground";
        }
        |a| Vector scale(add(a.sum("spring_force"), a.v("damping")), a.dt());
    SpringsTurn "springs_turn" Springs -> "spin_change" ["spring_turning" "nose_turning" "turning_slowed" "step_time"]
        "Springs, friction and the falling nose together change how the car turns."
        {
            a: a.has("spring_turning") => "({spring_turning} + {turning_slowed}) × {step_time}", "";
            a: a.has("nose_turning") => "({nose_turning} + {turning_slowed}) × {step_time}", "";
            _a: true => "{turning_slowed} × {step_time}", "";
        }
        |a| Vector scale(add(add(a.sum("spring_turning"), a.v("nose_turning")), a.v("turning_slowed")), a.dt());
    LoopLimit "loop_limit" Springs -> "velocity_change" ["velocity" "is_desert"]
        "In a loop no car is faster than this."
        {
            a: a.is("is_desert") => "the direction of {velocity} × 48 − {velocity}", "because the Desert car may go 48 m/s";
            _a: true => "the direction of {velocity} × 64 − {velocity}", "";
        }
        |a| Vector longest(a.v("velocity"), loop_limit(a));
    SpinLimit "spin_limit" Springs -> "spin_change" ["spin"]
        "No car turns faster than 15 radians a second, more than two whole turns."
        {
            _a: true => "the direction of {spin} × 15 − {spin}", "";
        }
        |a| Vector longest(a.v("spin"), 15 * ONE);

    // ---- The result ----
    RepairForward "repair_forward" Result -> "forward" ["forward"]
        "The car's three directions wear out by rounding. In every step the game mends one of them."
        {
            _a: true => "the direction of {forward}", "";
        }
        |a| Vector unit(a.v("forward"));
    RepairLeftAngle "repair_left_angle" Result -> "left" ["up" "forward"]
        "The car's three directions wear out by rounding. In every step the game mends one of them."
        {
            _a: true => "{up} crossed with {forward}", "";
        }
        |a| Vector cross(a.v("up"), a.v("forward"));
    RepairLeft "repair_left" Result -> "left" ["left"]
        "The car's three directions wear out by rounding. In every step the game mends one of them."
        {
            _a: true => "the direction of {left}", "";
        }
        |a| Vector unit(a.v("left"));
    RepairUp "repair_up" Result -> "up" ["forward" "left"]
        "The car's three directions wear out by rounding. In every step the game mends one of them."
        {
            _a: true => "{forward} crossed with {left}", "";
        }
        |a| Vector cross(a.v("forward"), a.v("left"));
    NewVelocity "new_velocity" Result -> "velocity" ["old_velocity" "velocity_change"]
        "Everything that changed the velocity in this step, added up."
        {
            _a: true => "{old_velocity} + {velocity_change}", "";
        }
        |a| Vector add(a.v("old_velocity"), a.sum("velocity_change"));
    NewSpin "new_spin" Result -> "spin" ["old_spin" "spin_change"]
        "Everything that changed the turning in this step, added up."
        {
            _a: true => "{old_spin} + {spin_change}", "";
        }
        |a| Vector add(a.v("old_spin"), a.sum("spin_change"));
    ShownSpeed "shown_speed" Result -> "shown_speed" ["position" "old_shown_position"]
        "The display shows how far the car came since the last picture, with a wall's push in it. What a hit does to its speed shows only in the next step. Times 3.6 that is km/h."
        {
            _a: true => "|({position} − {old_shown_position}) × 59.826|", "";
        }
        |a| Number length(scale(sub(a.v("position"), a.v("old_shown_position")), REFRESH_RATE));
    Clock "clock" Result -> "clock" ["clock" "counting_down" "step_time"]
        "The race clock counts steps, not seconds."
        {
            a: a.is("counting_down") => "{clock} − {step_time}, at least 0", "because it counts down";
            _a: true => "{clock} + {step_time}", "";
        }
        |a| Number if a.is("counting_down") {
            a.n("clock").wrapping_sub(a.dt()).max(0)
        } else {
            a.n("clock").wrapping_add(a.dt())
        };
    NextAccelerator "next_accelerator" Result -> "accelerator" ["held" "pedals_work"]
        "What the driver holds now acts in the next step."
        {
            a: !a.is("pedals_work") => "0", "because the race has not begun, or is over";
            a: a.is("held") => "1", "because it is held";
            _a: true => "0", "because it is not held";
        }
        |a| Number if a.is("held") && a.is("pedals_work") { ONE } else { 0 };
    NextBrake "next_brake" Result -> "brake" ["held_brake" "pedals_work"]
        "What the driver holds now acts in the next step."
        {
            a: !a.is("pedals_work") => "0", "because the race has not begun, or is over";
            a: a.is("held_brake") => "1", "because it is held";
            _a: true => "0", "because it is not held";
        }
        |a| Number if a.is("held_brake") && a.is("pedals_work") { ONE } else { 0 };
    NextSteering "next_steering" Result -> "wanted_steering" ["held_left" "held_right"]
        "What the driver holds now acts in the next step."
        {
            a: a.is("held_left") => "1", "because left is held";
            a: a.is("held_right") => "−1", "because right is held";
            _a: true => "0", "because nothing is held";
        }
        |a| Number if a.is("held_left") {
            ONE
        } else if a.is("held_right") {
            -ONE
        } else {
            0
        };
}

impl Rule {
    fn spec(self) -> &'static Spec {
        // The enum and the table come from the same lines.
        &SPECS[self as usize]
    }

    /// For commands: lower case, with `_`. Never changes, so graphs and lessons can name a value with it.
    pub fn name(self) -> &'static str {
        self.spec().name
    }

    /// The stage it belongs to.
    pub fn phase(self) -> Phase {
        self.spec().phase
    }

    /// The name of what it gives. Its unit: [`quantity`].
    pub fn result_name(self) -> &'static str {
        self.spec().out
    }

    /// What the rule does, in plain words.
    pub fn about(self) -> &'static str {
        self.spec().about
    }

    /// The names of what can go in.
    pub fn input_names(self) -> &'static [&'static str] {
        self.spec().inputs
    }
}

impl Rule {
    /// The formulas of all its cases.
    pub fn cases(self) -> impl ExactSizeIterator<Item = &'static str> {
        self.spec().cases.iter().map(|c| c.formula)
    }
}

impl Equation {
    fn case(&self) -> &'static Case {
        let cases = self.rule.spec().cases;
        let a = Args(&self.inputs);
        let first = cases.iter().position(|c| (c.applies)(&a));
        // The last one applies always.
        &cases[first.unwrap_or(cases.len() - 1)]
    }

    /// The formula of the case that applied, to read, with the inputs' names in braces: `{side_speed}`. Several inputs of one name are meant added.
    ///
    /// It is written in a notation that a test reads and works out (`tests/shown` of this crate): `+ − × /`, `·` for the dot product, `|x|` for a size or a
    /// length, `²`; *the direction of*, *the height of*, *the height part of*, *the level part of* a vector; *how far* a *is from* b *to* c, from 0 to 1;
    /// *at least*, *at most*, *between*; *in the car's directions* and *as seen from the car*. Steps before the last one have a letter, as in `t = …; …`.
    pub fn formula(&self) -> &'static str {
        self.case().formula
    }

    /// Why it is this case, in the same notation, if there is something to say: `because {speed} is below 2: so slow nothing slides`.
    pub fn why(&self) -> &'static str {
        self.case().why
    }

    /// The result worked out again from the inputs alone, with the game's rounding.
    pub fn recompute(&self) -> Value {
        (self.rule.spec().compute)(&Args(&self.inputs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All names in the braces of a formula.
    fn names(formula: &str) -> impl Iterator<Item = &str> {
        formula
            .split('{')
            .skip(1)
            .filter_map(|p| p.split('}').next())
    }

    #[test]
    fn the_table_is_whole() {
        assert_eq!(Rule::ALL.len(), SPECS.len());
        for (i, &r) in Rule::ALL.iter().enumerate() {
            let s = r.spec();
            assert!(std::ptr::eq(s, &SPECS[i]));
            assert!(s.about.ends_with('.'), "{r:?}");
            for name in s.inputs.iter().chain([&s.out]) {
                assert!(!quantity(name).1.is_empty(), "{r:?}: {name}");
            }
            for c in s.cases {
                for name in names(c.formula).chain(names(c.why)) {
                    assert!(s.inputs.contains(&name), "{r:?}: {name}");
                }
            }
            assert!(!s.cases.is_empty());
        }
        let mut known: Vec<_> = Rule::ALL.iter().map(|r| r.name()).collect();
        known.sort_unstable();
        known.dedup();
        assert_eq!(known.len(), Rule::ALL.len(), "two rules have one name");
    }

    /// Every quantity is used, and they are in order.
    #[test]
    fn no_quantity_is_left_over() {
        assert!(QUANTITIES.is_sorted_by(|a, b| a.0 < b.0));
        let used = |name: &str| {
            SPECS
                .iter()
                .any(|s| s.out == name || s.inputs.contains(&name))
        };
        let left: Vec<_> = QUANTITIES.iter().filter(|q| !used(q.0)).collect();
        assert!(left.is_empty(), "{left:?}");
    }
}
