//! What is the same for every car of one kind (`docs/formats/physics.md` 6): its numbers, and what is worked out from them once.

use tmds_core::cars::{
    CarLibrary, CarNumbers, CarParams, Gearbox, GearboxGear, Look, SurfaceKind, SurfaceNumbers,
    Vehicles, gravity, skin_model,
};
use tmds_core::nsbmd::Nsbmd;
use tmds_core::pieces::{Environment, model_file};
use tmds_core::vfs::Vfs;

use crate::SetupError;
use crate::math::{ONE, Vec3, div, mul};

/// The bounce off walls in a race over the wireless network, where the car's own is not used.
pub const NETWORK_BOUNCE: i32 = 205;

/// The numbers of a kind of car. The fields are public for "what if" experiments; the game's own come from
/// [`CarModel::load`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarModel {
    pub car: Environment,
    /// The numbers of `config/vehicles`, by the game's keys.
    pub numbers: CarNumbers,
    /// The wheels' places in the car: front left, front right, rear left, rear right.
    pub wheels: [Vec3; 4],
    pub wheel_radius: [i32; 4],
    /// The corners of the body that feel for walls: front left, front right, rear left, rear right.
    pub corners: [Vec3; 4],
    /// The point under the roof where the corners' rays start. Its height comes from the car's 3D model.
    pub roof_point: Vec3,
    /// Negative: downwards.
    pub gravity: i32,
    /// `CollisionElasticity`.
    pub bounce: i32,
    /// Spring steering, which no car of the game uses.
    pub spring_steering: bool,
    pub gearbox: Gearbox,
    pub top_speed: i32,
    /// Below this speed, accelerator and brake together drive forward.
    pub half_first_gear_speed: i32,
    /// The five numbers in force on each surface, by surface number + 1 (-1: none, to 11).
    pub on_surface: [SurfaceNumbers; 13],
}

impl CarModel {
    /// The car from `config/vehicles`. `model_height` is the height of its `lod1` model ([`model_height`]).
    pub fn new(
        vehicles: &Vehicles,
        car: Environment,
        model_height: i32,
    ) -> Result<Self, SetupError> {
        let own = own_numbers(vehicles.car(car));
        let mut on_surface = [own; 13];
        for kind in SurfaceKind::ALL {
            on_surface[kind as usize + 1] = vehicles.on_surface(car, kind);
        }
        Self::from_params(vehicles.car(car), on_surface, model_height)
    }

    /// The car from its parameters and the numbers in force on each surface.
    pub fn from_params(
        p: &CarParams,
        on_surface: [SurfaceNumbers; 13],
        model_height: i32,
    ) -> Result<Self, SetupError> {
        let n = p.numbers;
        let gearbox = Gearbox::new(p).map_err(|e| SetupError::Car(e.to_string()))?;
        let mirrored = |v: Vec3| [v[0].wrapping_neg(), v[1], v[2]];
        let half_height = mul(mul(model_height, ONE / 2), 0xAE1);
        Ok(Self {
            car: p.car,
            numbers: n,
            wheels: [
                p.front_wheel,
                mirrored(p.front_wheel),
                p.rear_wheel,
                mirrored(p.rear_wheel),
            ],
            wheel_radius: [n.front_radius, n.front_radius, n.rear_radius, n.rear_radius],
            corners: [
                mirrored(p.chassis_right_front),
                p.chassis_right_front,
                mirrored(p.chassis_right_rear),
                p.chassis_right_rear,
            ],
            roof_point: [0, half_height.wrapping_add(p.front_wheel[1]), 0],
            gravity: gravity(p.car),
            bounce: n.collision_elasticity,
            spring_steering: p.use_spring_steering,
            top_speed: gearbox.top_speed(),
            half_first_gear_speed: mul(p.gears.first().map_or(0, |g| g.speed), ONE / 2),
            gearbox,
            on_surface,
        })
    }

    /// The game's car, from its files.
    pub fn load(vfs: &Vfs<'_>, cars: &CarLibrary, car: Environment) -> Result<Self, SetupError> {
        Self::new(&cars.vehicles, car, model_height(vfs, car)?)
    }

    /// The numbers in force on a surface (-1 for none).
    #[inline]
    pub fn numbers_on(&self, surface: i32) -> &SurfaceNumbers {
        let i = usize::try_from(surface + 1).unwrap_or(0).min(12);
        &self.on_surface[i]
    }

    /// A gear: -1 is reverse, 1 the first. `None` for a gear the car does not have.
    #[inline]
    pub fn gear(&self, gear: i32) -> Option<&GearboxGear> {
        match gear {
            -1 => Some(&self.gearbox.reverse),
            n => self
                .gearbox
                .gears
                .get(usize::try_from(n.wrapping_sub(1)).ok()?),
        }
    }
}

/// The car's own five numbers, which hold on a surface without an entry.
fn own_numbers(p: &CarParams) -> SurfaceNumbers {
    let n = &p.numbers;
    SurfaceNumbers {
        side_friction: n.side_friction,
        steer_when_fast: n.steer_when_fast,
        steer_when_slow: n.steer_when_slow,
        angular_friction_y_ground: n.angular_friction_y_ground,
        normal_driving_friction: n.normal_driving_friction,
    }
}

/// The height of a car's near model (`GraphicsManager::getModelSize` of `lod1`): the box's height times the position scale. All
/// skins have the same.
pub fn model_height(vfs: &Vfs<'_>, car: Environment) -> Result<i32, SetupError> {
    let name = skin_model(car, 0, Look::RaceNear).map_err(|e| SetupError::Car(e.to_string()))?;
    let path = model_file(&name);
    let fail = |e: String| SetupError::File(path.clone(), e);
    let bytes = vfs.read_path(&path).map_err(|e| fail(e.to_string()))?;
    let file = Nsbmd::parse(&bytes).map_err(|e| fail(e.to_string()))?;
    let info = &file.model().map_err(|e| fail(e.to_string()))?.info;
    Ok(mul(i32::from(info.box_whd[1]), info.pos_scale))
}

/// How far a value has come from `low` to `high`, 0 to 1.0, 0 when the two are equal.
#[inline]
pub(crate) fn fraction_between(value: i32, low: i32, high: i32) -> i32 {
    let range = high.wrapping_sub(low);
    let mut over = value.wrapping_sub(low);
    // In this order, as in the game: a range below 0 wins.
    if over < 0 {
        over = 0;
    }
    if over > range {
        over = range;
    }
    div(over, range)
}
