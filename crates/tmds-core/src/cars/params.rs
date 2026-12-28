//! `Scripts/config/vehicles` (`docs/formats/cars.md` §5): the 60 keys of each car with unit, meaning and user, the
//! gears, and the surfaces. Values stay fx32 raw. Reading fails closed on a missing key or a wrong type, where the
//! game would read 0.

use super::CarError;
use crate::lua::{Evaluated, TableId, Value};
use crate::pieces::Environment;
use crate::pieces::lua_read::{Fields, key_text};
use crate::tracks::fx;

/// VFS path of the chunk.
pub const VEHICLES_PATH: &str = "Scripts/config/vehicles.luac";
/// Keys a car, a surface or either global table may have (the ROM's cars have 60).
pub const MAX_CAR_KEYS: usize = 128;
/// `CarParams::gearSpeed` holds six.
pub const MAX_FORWARD_GEARS: usize = 6;
/// Miles per hour in 1 u/s (fx32 raw): the divisor `loadParams` turns gear speeds with.
pub const MPH_PER_UNIT: i32 = 0x23CB;

/// Whether the game does anything with a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldStatus {
    Used,
    /// Used only by a switch that is off in the ROM (spring steering).
    SwitchedOff,
    /// Read, but no code uses it: what it was meant for is unknown beyond its name.
    Unused,
}

impl FieldStatus {
    pub fn label(self) -> &'static str {
        match self {
            FieldStatus::Used => "used",
            FieldStatus::SwitchedOff => "switched off",
            FieldStatus::Unused => "not used by the game",
        }
    }
}

/// A key of `carParams.<Car>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VehicleField {
    pub key: &'static str,
    /// `u` is the game's length unit (1 m on its speedometer); `/step` values apply once per physics step of
    /// 0x44 raw seconds, not per second. `?` when unknown.
    pub unit: &'static str,
    pub status: FieldStatus,
    /// The functions that use it (for an unused key, the one that copies or reads it).
    pub functions: &'static str,
    pub meaning: &'static str,
}

const UNKNOWN: &str = "unknown";

/// The keys that are not plain numbers.
const SPECIAL_FIELDS: [VehicleField; 6] = [
    VehicleField {
        key: "FrontWheel",
        unit: "u",
        status: FieldStatus::Used,
        functions: "CarPhysics::createWheels, CarWheel::getVisualPosition, CarPhysics::applySuspension",
        meaning: "centre of the left front wheel (x, y, z; +x is left); the right one has x negated",
    },
    VehicleField {
        key: "RearWheel",
        unit: "u",
        status: FieldStatus::Used,
        functions: "CarPhysics::createWheels, CarWheel::getVisualPosition, CarPhysics::applySuspension",
        meaning: "centre of the left rear wheel (x, y, z)",
    },
    VehicleField {
        key: "ChassisExtentRightFront",
        unit: "u",
        status: FieldStatus::Used,
        functions: "CarPhysics::updateContacts, CarPhysics::collideCorner",
        meaning: "front corner of the collision body, mirrored for the other side",
    },
    VehicleField {
        key: "ChassisExtentRightRear",
        unit: "u",
        status: FieldStatus::Used,
        functions: "CarPhysics::updateContacts, CarPhysics::collideCorner",
        meaning: "rear corner of the collision body, mirrored for the other side",
    },
    VehicleField {
        key: "Gears",
        unit: "mph, s",
        status: FieldStatus::Used,
        functions: "VehicleConfig::loadParams, gearboxSetGears",
        meaning: "reverse, then the forward gears: top speed, and seconds from the previous gear's speed to it at full pull; the last gear and reverse take longer, because their pull fades before their top speed",
    },
    VehicleField {
        key: "UseSpringSteering",
        unit: "bool",
        status: FieldStatus::Used,
        functions: "CarPhysics::updateSteeringAndThrottle",
        meaning: "selects spring steering instead of SteerRate",
    },
];

macro_rules! numbers {
    ($($field:ident $key:literal $unit:literal $status:ident $functions:literal $meaning:expr;)*) => {
        /// The plain numbers of a car, fx32 raw. Units and meanings: [`vehicle_fields`].
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub struct CarNumbers {
            $(#[doc = concat!("`", $key, "`, unit: ", $unit, ".")] pub $field: i32,)*
        }

        const NUMBER_FIELDS: &[VehicleField] = &[$(VehicleField {
            key: $key,
            unit: $unit,
            status: FieldStatus::$status,
            functions: $functions,
            meaning: $meaning,
        },)*];

        impl CarNumbers {
            /// The value of a key (exact spelling), fx32 raw.
            pub fn get(&self, key: &str) -> Option<i32> {
                match key {
                    $($key => Some(self.$field),)*
                    _ => None,
                }
            }

            /// Sets the number of a key, fx32 raw. Whether there is such a key.
            pub fn set(&mut self, key: &str, raw: i32) -> bool {
                self.slot(key.as_bytes()).map(|v| *v = raw).is_some()
            }

            fn slot(&mut self, key: &[u8]) -> Option<&mut i32> {
                $(if key == $key.as_bytes() {
                    return Some(&mut self.$field);
                })*
                None
            }
        }
    };
}

numbers! {
    front_radius "FrontRadius" "u" Used "CarPhysics::castWheelRay, CarWheel::spin" "front wheel radius";
    rear_radius "RearRadius" "u" Used "CarPhysics::castWheelRay, CarWheel::spin" "rear wheel radius";
    wheel_travel_phys "WheelTravelPhys" "u" Used "CarWheel::clampCompression" "suspension travel: compression stays within half of this either way";
    wheel_travel_visual_min "WheelTravelVisualMin" "u" Used "CarWheel::getVisualPosition" "least compression a wheel is drawn with";
    wheel_travel_visual_max "WheelTravelVisualMax" "u" Used "CarWheel::getVisualPosition" "most compression a wheel is drawn with";
    suspension_force_linear_y "SuspensionForceLinearY" "1/s²" Used "CarPhysics::applySuspension" "spring: upward acceleration per u of compression, per wheel";
    suspension_force_linear_xz "SuspensionForceLinearXZ" "1/s²" Used "CarPhysics::applySuspension" "spring: the horizontal part, on slopes";
    suspension_friction_linear "SuspensionFrictionLinear" "1/s" Used "CarPhysics::applySuspension" "damping of up and down speed, per touching wheel";
    suspension_force_roll "SuspensionForceRoll" "1/(u²·s²)" Used "CarPhysics::applySuspension" "scale of the springs' turning effect side to side";
    suspension_force_pitch "SuspensionForcePitch" "1/(u²·s²)" Used "CarPhysics::applySuspension" "scale of the springs' turning effect front to back";
    collision_elasticity "CollisionElasticity" "0..1" Used "CarPhysics::collideCorner" "bounce off walls (network races use 205 raw instead)";
    centre_of_gravity_in_z "CentreOfGravityInZ" "rad/s²" Used "CarPhysics::applySuspension" "nose-down pull after 4 frames in the air";
    body_roll_multiplier "BodyRollMultiplier" "internal" Used "CarPhysics::applySuspension" "how strongly the drawn body leans in a turn";
    body_roll_max "BodyRollMax" "rad" Used "CarPhysics::applySuspension" "limit of that lean";
    rpm_min "RpmMin" "rpm" Used "Gearbox::update" "lowest engine speed";
    rpm_max "RpmMax" "rpm" Used "gearboxSetGears, gearboxGetTorque" "engine speed of zero pull";
    rpm_auto_upshift "RpmAutoUpshift" "rpm" Used "Gearbox::update, gearboxGetTorque" "engine speed the gearbox shifts up at";
    rpm_full_engine_braking "RpmFullEngineBraking" "rpm" Used "gearboxGetTorque" "engine speed of full engine braking";
    gear_up_shift_delay "GearUpShiftDelay" "s" Used "Gearbox::update" "no pull for this long after shifting up";
    torque_engine_braking "TorqueEngineBraking" "internal" Used "gearboxGetTorque" "negative pull above RpmMax";
    falling_rpm_friction "FallingRpmFriction" "u/s²" Used "Gearbox::update, CarPhysics::getForwardFriction" "slowing when off the accelerator, in gear";
    brake_friction "BrakeFriction" "u/s²" Used "CarPhysics::getForwardFriction" "slowing at full brake";
    side_friction "SideFriction" "u/s²" Used "CarPhysics::applyFrictionAndGravity" "grip: the most sideways speed cancelled per second";
    normal_driving_friction "NormalDrivingFriction" "1/s" Used "CarPhysics::applyFrictionAndGravity" "drag proportional to speed; replaced, not scaled, on a surface with an entry";
    steer_rate "SteerRate" "1/s" Used "CarPhysics::updateSteeringAndThrottle" "how fast the steering follows the pad";
    steer_when_slow "SteerWhenSlow" "rad/(u·s)" Used "CarPhysics::steerAndMove" "turning strength at low speed";
    steer_when_fast "SteerWhenFast" "rad/(u·s)" Used "CarPhysics::steerAndMove" "turning strength at high speed";
    steer_effect_speed_fraction_1 "SteerEffectSpeedFraction1" "of top speed" Used "CarPhysics::steerAndMove" "where the change from slow to fast steering begins";
    steer_effect_speed_fraction_2 "SteerEffectSpeedFraction2" "of top speed" Used "CarPhysics::steerAndMove" "where that change ends";
    steer_speed_multiplier "SteerSpeedMultiplier" "factor" Used "CarPhysics::steerAndMove" "applied to that speed fraction when off the accelerator";
    steer_brake_friction "SteerBrakeFriction" "u/s²" Used "CarPhysics::getForwardFriction" "slowing caused by steering";
    steer_brake_friction_low "SteerBrakeFrictionLow" "u/s" Used "CarPhysics::getForwardFriction" "speed at which that slowing begins";
    steer_brake_friction_high "SteerBrakeFrictionHigh" "u/s" Used "CarPhysics::getForwardFriction" "speed at which that slowing is complete";
    steer_brake_ramp "SteerBrakeRamp" "/step" Used "CarPhysics::steerAndMove" "how fast that slowing follows the steering";
    angular_friction_y_ground "AngularFrictionYGround" "1/s" Used "CarPhysics::applySuspension" "how fast turning dies out on the ground";
    angular_friction_y_air "AngularFrictionYAir" "1/s" Used "CarPhysics::applySuspension" "how fast turning dies out in the air";
    angular_friction_xz_ground "AngularFrictionXZGround" "1/s" Used "CarPhysics::applySuspension" "how fast pitch and roll die out; used in the air too, despite the name";
    drift_forward_multiplier "DriftForwardMultiplier" "factor" Used "CarPhysics::steerAndMove" "how much of a slide's stored energy pushes the car forward";
    drift_energy_decay "DriftEnergyDecay" "/step" Used "CarPhysics::steerAndMove" "how much of that energy is kept";
    power_slide_increment "PowerSlideIncrement" "/step" Used "CarPhysics::applyDriveForce" "loss of grip while braking and steering, up to 97.5 %";
    power_slide_decrement "PowerSlideDecrement" "/step" Used "CarPhysics::applyDriveForce" "how fast that grip comes back";
    speed_boost_torque "SpeedBoostTorque" "factor" Used "CarPhysics::updateSurface" "on a boost pad, engine pull is multiplied by this and the accelerator counts as fully pressed, whatever the driver does";
    speed_trap_torque "SpeedTrapTorque" "/step" Used "CarPhysics::updateSurface, CarPhysics::updateSteeringAndThrottle" "from touching a speed trap on, engine pull is multiplied by this every step. Leaving the trap does not end it: only a boost pad, a checkpoint or a reset does. Until then the accelerator stays as it was at the first touch; braking still works";
    air_brake_factor "AirBrakeFactor" "u/s per step" Used "CarPhysics::applyAirControl" "slowing in the air with the brake";
    air_drag_factor "AirDragFactor" "u/s per step" Used "CarPhysics::applyAirControl" "slowing in the air without the accelerator";
    air_turn_factor "AirTurnFactor" "rad/s per step" Used "CarPhysics::applyAirControl" "turning in the air";
    air_turn_decay "AirTurnDecay" "/step" Used "CarPhysics::applyAirControl" "how that turning fades";
    steer_spring "SteerSpring" "1/s²" SwitchedOff "CarPhysics::updateSteeringAndThrottle" "stiffness of spring steering";
    steer_friction "SteerFriction" "1/s" SwitchedOff "CarPhysics::updateSteeringAndThrottle" "damping of spring steering";
    angular_friction_y_handbrake "AngularFrictionYHandbrake" "?" Unused "CarPhysics::loadCarParams (copied only)" UNKNOWN;
    angular_friction_xz_air "AngularFrictionXZAir" "?" Unused "CarPhysics::loadCarParams (copied only)" UNKNOWN;
    handbrake_friction "HandbrakeFriction" "?" Unused "CarPhysics::loadCarParams (copied only)" UNKNOWN;
    self_righting_torque "SelfRightingTorque" "?" Unused "CarPhysics::loadCarParams (copied only)" UNKNOWN;
    slipstream_boost "SlipstreamBoost" "?" Unused "VehicleConfig::loadParams (read only)" UNKNOWN;
}

/// The 60 keys the game reads per car.
pub fn vehicle_fields() -> impl Iterator<Item = &'static VehicleField> {
    SPECIAL_FIELDS.iter().chain(NUMBER_FIELDS)
}

/// One entry of `Gears`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gear {
    /// `[1]` as stored: miles per hour, fx32 raw (reverse is negative).
    pub mph: i32,
    /// `FX_Div(mph, 0x23CB)`: u/s, fx32 raw.
    pub speed: i32,
    /// `[2]`: seconds from the previous gear's speed (reverse and first: from standing) to this one's **at full
    /// pull**, fx32 raw. The last gear and reverse take longer: their pull fades from `RpmAutoUpshift` on.
    pub seconds: i32,
}

/// A car's parameters. The fields are public, so a hand-made value may hold anything; the functions that compute
/// with it check what they need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarParams {
    pub car: Environment,
    pub numbers: CarNumbers,
    /// `FrontWheel`: the **left** front wheel's centre in car space (+X left, +Y up, +Z forward), fx32 raw u.
    pub front_wheel: [i32; 3],
    /// `RearWheel`: the left rear wheel's centre (z is negative).
    pub rear_wheel: [i32; 3],
    /// `ChassisExtentRightFront`, fx32 raw u.
    pub chassis_right_front: [i32; 3],
    /// `ChassisExtentRightRear`, fx32 raw u.
    pub chassis_right_rear: [i32; 3],
    pub use_spring_steering: bool,
    pub reverse: Gear,
    /// Forward gears, 1 to [`MAX_FORWARD_GEARS`] when read from a chunk.
    pub gears: Vec<Gear>,
}

/// The value of a key, as [`CarParams::value`] gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    /// fx32 raw.
    Number(i32),
    /// fx32 raw.
    Vector([i32; 3]),
    Bool(bool),
    /// Reverse first, then the forward gears.
    Gears(Vec<Gear>),
}

impl CarParams {
    /// The value of one of [`vehicle_fields`]' keys.
    pub fn value(&self, key: &str) -> Option<FieldValue> {
        Some(match key {
            "FrontWheel" => FieldValue::Vector(self.front_wheel),
            "RearWheel" => FieldValue::Vector(self.rear_wheel),
            "ChassisExtentRightFront" => FieldValue::Vector(self.chassis_right_front),
            "ChassisExtentRightRear" => FieldValue::Vector(self.chassis_right_rear),
            "UseSpringSteering" => FieldValue::Bool(self.use_spring_steering),
            "Gears" => FieldValue::Gears(
                std::iter::once(self.reverse)
                    .chain(self.gears.iter().copied())
                    .collect(),
            ),
            _ => FieldValue::Number(self.numbers.get(key)?),
        })
    }

    /// The numbers a surface can change, unchanged.
    fn surface_numbers(&self) -> SurfaceNumbers {
        let n = &self.numbers;
        SurfaceNumbers {
            side_friction: n.side_friction,
            steer_when_fast: n.steer_when_fast,
            steer_when_slow: n.steer_when_slow,
            angular_friction_y_ground: n.angular_friction_y_ground,
            normal_driving_friction: n.normal_driving_friction,
        }
    }
}

/// The surfaces `loadParams` knows, by `SurfaceType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SurfaceKind {
    Tarmac,
    Grass,
    Gravel,
    Sand,
    Rumble,
    Dirt,
    Wood,
}

impl SurfaceKind {
    pub const ALL: [SurfaceKind; 7] = [
        SurfaceKind::Tarmac,
        SurfaceKind::Grass,
        SurfaceKind::Gravel,
        SurfaceKind::Sand,
        SurfaceKind::Rumble,
        SurfaceKind::Dirt,
        SurfaceKind::Wood,
    ];

    /// The key in `surfaceParams` (exact spelling).
    pub fn name(self) -> &'static str {
        [
            "Tarmac", "Grass", "Gravel", "Sand", "Rumble", "Dirt", "Wood",
        ][self as usize]
    }
}

/// Five numbers, fx32 raw. As a `surfaceParams` entry the first four are **factors** and the last is a drag of its
/// own (1/s); as [`Vehicles::on_surface`] returns them, all five are the car's numbers in force.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SurfaceNumbers {
    pub side_friction: i32,
    pub steer_when_fast: i32,
    pub steer_when_slow: i32,
    pub angular_friction_y_ground: i32,
    pub normal_driving_friction: i32,
}

/// `config/vehicles`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vehicles {
    /// By [`Environment::index`].
    pub cars: [CarParams; 3],
    /// `surfaceParams` by [`SurfaceKind`]; without an entry the car's own numbers apply.
    pub surfaces: [Option<SurfaceNumbers>; 7],
    /// Entries the game does not read, e.g. `carParams.Rally.Foo` (none in the ROM).
    pub ignored: Vec<String>,
}

fn schema(at: &str, reason: impl Into<String>) -> CarError {
    CarError::Schema {
        path: VEHICLES_PATH.into(),
        at: at.into(),
        reason: reason.into(),
    }
}

fn table(at: &str, v: Option<Value>) -> Result<TableId, CarError> {
    match v {
        Some(Value::Table(t)) => Ok(t),
        Some(other) => Err(schema(
            at,
            format!("is a {}, expected a table", other.type_name()),
        )),
        None => Err(schema(at, "is missing")),
    }
}

fn number(at: &str, v: Value) -> Result<i32, CarError> {
    match v {
        Value::Number(n) => Ok(n),
        other => Err(schema(
            at,
            format!("is a {}, expected a number", other.type_name()),
        )),
    }
}

/// The entries of a table with string keys, at most [`MAX_CAR_KEYS`].
fn string_entries<'e>(
    ev: &'e Evaluated,
    at: &str,
    t: TableId,
) -> Result<Vec<(&'e [u8], Value)>, CarError> {
    let mut out = Vec::new();
    for (k, v) in ev.entries(t) {
        if out.len() >= MAX_CAR_KEYS {
            return Err(CarError::Limit {
                path: VEHICLES_PATH.into(),
                at: at.into(),
                what: "keys",
                limit: MAX_CAR_KEYS,
            });
        }
        let Value::String(s) = k else {
            return Err(schema(
                at,
                format!("has key {}, expected a name", key_text(ev, k)),
            ));
        };
        out.push((ev.str(s), v));
    }
    Ok(out)
}

/// Exactly `n` values at `[1]..[n]`.
fn list(ev: &Evaluated, at: &str, v: Value, n: usize) -> Result<Vec<Value>, CarError> {
    let f = Fields::read(ev, table(at, Some(v))?).map_err(|e| schema(at, e))?;
    let vals: Vec<Value> = (1..=n).map(|i| f.get(i)).collect();
    if vals.iter().any(|v| v.is_nil()) || !f.get(n + 1).is_nil() {
        return Err(schema(at, format!("does not have exactly {n} entries")));
    }
    Ok(vals)
}

fn vector(ev: &Evaluated, at: &str, v: Value) -> Result<[i32; 3], CarError> {
    let mut out = [0; 3];
    for (o, v) in out.iter_mut().zip(list(ev, at, v, 3)?) {
        *o = number(at, v)?;
    }
    Ok(out)
}

fn read_gears(ev: &Evaluated, at: &str, v: Value) -> Result<(Gear, Vec<Gear>), CarError> {
    let t = table(at, Some(v))?;
    let count = ev.entries(t).take(MAX_FORWARD_GEARS + 2).count();
    if !(2..=MAX_FORWARD_GEARS + 1).contains(&count) {
        return Err(schema(
            at,
            format!("needs reverse and 1 to {MAX_FORWARD_GEARS} forward gears"),
        ));
    }
    let mut gears = Vec::with_capacity(count);
    for (i, g) in list(ev, at, v, count)?.into_iter().enumerate() {
        let at = format!("{at}[{}]", i + 1);
        let pair = list(ev, &at, g, 2)?;
        let mph = number(&at, pair[0])?;
        gears.push(Gear {
            mph,
            // The divisor is a non-zero constant.
            speed: fx::div(mph, MPH_PER_UNIT).unwrap_or(0),
            seconds: number(&at, pair[1])?,
        });
    }
    let reverse = gears.remove(0);
    Ok((reverse, gears))
}

fn read_car(
    ev: &Evaluated,
    car: Environment,
    at: &str,
    t: TableId,
    ignored: &mut Vec<String>,
) -> Result<CarParams, CarError> {
    let mut numbers = CarNumbers::default();
    let [mut front, mut rear, mut chassis_front, mut chassis_rear] = [[0; 3]; 4];
    let mut spring = false;
    let mut gears = None;
    let entries = string_entries(ev, at, t)?;
    for &(key, v) in &entries {
        let at = || format!("{at}.{}", crate::lua::latin1(key));
        match key {
            b"FrontWheel" => front = vector(ev, &at(), v)?,
            b"RearWheel" => rear = vector(ev, &at(), v)?,
            b"ChassisExtentRightFront" => chassis_front = vector(ev, &at(), v)?,
            b"ChassisExtentRightRear" => chassis_rear = vector(ev, &at(), v)?,
            b"Gears" => gears = Some(read_gears(ev, &at(), v)?),
            b"UseSpringSteering" => match v {
                Value::Boolean(b) => spring = b,
                other => {
                    return Err(schema(
                        &at(),
                        format!("is a {}, expected a boolean", other.type_name()),
                    ));
                }
            },
            _ => match numbers.slot(key) {
                Some(slot) => *slot = number(&at(), v)?,
                None => ignored.push(short_name(at())),
            },
        }
    }
    let missing = |key: &str| !entries.iter().any(|(k, _)| *k == key.as_bytes());
    if let Some(f) = vehicle_fields().find(|f| missing(f.key)) {
        return Err(schema(&format!("{at}.{}", f.key), "is missing"));
    }
    let (reverse, gears) = gears.ok_or_else(|| schema(&format!("{at}.Gears"), "is missing"))?;
    Ok(CarParams {
        car,
        numbers,
        front_wheel: front,
        rear_wheel: rear,
        chassis_right_front: chassis_front,
        chassis_right_rear: chassis_rear,
        use_spring_steering: spring,
        reverse,
        gears,
    })
}

/// An ignored entry's name, at most 120 characters (a chunk's strings may be 64 KiB each).
fn short_name(s: String) -> String {
    if s.chars().count() <= 120 {
        s
    } else {
        s.chars().take(119).chain(['…']).collect()
    }
}

impl Vehicles {
    /// Reads an evaluated `config/vehicles` (`VehicleConfig::loadParams`). All three cars must be there. Car names
    /// match in any case, keys and surface names exactly, as in the game.
    pub fn read(ev: &Evaluated) -> Result<Self, CarError> {
        let mut ignored = Vec::new();
        let mut cars: [Option<CarParams>; 3] = [None, None, None];
        let t = table("carParams", ev.global(b"carParams"))?;
        for (key, v) in string_entries(ev, "carParams", t)? {
            let at = short_name(format!("carParams.{}", crate::lua::latin1(key)));
            let Some(car) = Environment::ALL
                .into_iter()
                .find(|e| key.eq_ignore_ascii_case(e.name().as_bytes()))
            else {
                ignored.push(at);
                continue;
            };
            let params = read_car(ev, car, &at, table(&at, Some(v))?, &mut ignored)?;
            if cars[car.index()].replace(params).is_some() {
                return Err(schema(&at, "the car has two entries"));
            }
        }
        let mut take = |e: Environment| {
            cars[e.index()]
                .take()
                .ok_or_else(|| schema(&format!("carParams.{}", e.name()), "is missing"))
        };
        let cars = [
            take(Environment::Stadium)?,
            take(Environment::Desert)?,
            take(Environment::Rally)?,
        ];

        let mut surfaces = [None; 7];
        let t = table("surfaceParams", ev.global(b"surfaceParams"))?;
        for (key, v) in string_entries(ev, "surfaceParams", t)? {
            let at = short_name(format!("surfaceParams.{}", crate::lua::latin1(key)));
            let Some(kind) = SurfaceKind::ALL
                .into_iter()
                .find(|s| key == s.name().as_bytes())
            else {
                ignored.push(at);
                continue;
            };
            let mut s = SurfaceNumbers::default();
            let mut seen = 0;
            for (k, v) in string_entries(ev, &at, table(&at, Some(v))?)? {
                let at = format!("{at}.{}", crate::lua::latin1(k));
                let slot = match k {
                    b"SideFriction" => &mut s.side_friction,
                    b"SteerWhenFast" => &mut s.steer_when_fast,
                    b"SteerWhenSlow" => &mut s.steer_when_slow,
                    b"AngularFrictionYGround" => &mut s.angular_friction_y_ground,
                    b"NormalDrivingFriction" => &mut s.normal_driving_friction,
                    _ => {
                        ignored.push(short_name(at));
                        continue;
                    }
                };
                *slot = number(&at, v)?;
                seen += 1;
            }
            if seen != 5 {
                return Err(schema(&at, format!("has {seen} of its 5 numbers")));
            }
            surfaces[kind as usize] = Some(s);
        }
        Ok(Self {
            cars,
            surfaces,
            ignored,
        })
    }

    pub fn car(&self, car: Environment) -> &CarParams {
        &self.cars[car.index()]
    }

    /// The car's five numbers on a surface (`CarPhysics::updateSurface`): four are multiplied by the surface's
    /// factors, the drag is **replaced** by the surface's. Without an entry they are the car's own, so dirt drives
    /// like tarmac.
    pub fn on_surface(&self, car: Environment, surface: SurfaceKind) -> SurfaceNumbers {
        let own = self.car(car).surface_numbers();
        match self.surfaces[surface as usize] {
            None => own,
            Some(s) => SurfaceNumbers {
                side_friction: fx::mul(own.side_friction, s.side_friction),
                steer_when_fast: fx::mul(own.steer_when_fast, s.steer_when_fast),
                steer_when_slow: fx::mul(own.steer_when_slow, s.steer_when_slow),
                angular_friction_y_ground: fx::mul(
                    own.angular_friction_y_ground,
                    s.angular_friction_y_ground,
                ),
                normal_driving_friction: s.normal_driving_friction,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixty_distinct_keys_with_a_status() {
        let keys: std::collections::BTreeSet<_> = vehicle_fields().map(|f| f.key).collect();
        assert_eq!((keys.len(), vehicle_fields().count()), (60, 60));
        let of = |s| vehicle_fields().filter(|f| f.status == s).count();
        assert_eq!(of(FieldStatus::Unused), 5);
        assert_eq!(of(FieldStatus::SwitchedOff), 2);
        for f in vehicle_fields() {
            assert_eq!(f.status == FieldStatus::Unused, f.meaning == UNKNOWN);
            assert_eq!(f.status == FieldStatus::Unused, f.unit == "?");
            assert!(!f.functions.is_empty());
        }
    }
}
