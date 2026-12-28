//! What is the same for every car of one kind (`docs/formats/physics.md` 6): its numbers, and what is worked out from them once.

mod carry;

use tmds_core::cars::{
    CarLibrary, CarNumbers, CarParams, Gearbox, GearboxGear, Look, SurfaceKind, SurfaceNumbers,
    Vehicles, gravity, skin_model, vehicle_fields,
};
use tmds_core::nsbmd::Nsbmd;
use tmds_core::pieces::{Environment, model_file};
use tmds_core::rom::sha1;
use tmds_core::vfs::Vfs;

use crate::SetupError;
use crate::math::{ONE, Vec3, div, mul};

/// The bounce off walls in a race over the wireless network, where the car's own is not used.
pub const NETWORK_BOUNCE: i32 = 205;

/// The numbers of a kind of car. The game's own come from [`CarModel::load`], a car with other numbers from [`CarModel::modified`].
/// Several fields come from the same number, so one changed by itself gives a car that fits no set of numbers; a ghost can be written with
/// neither ([`CarModel::is_modified`]).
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
    /// What all of this was made from.
    source: Source,
    /// [`CarModel::fingerprint`] of the car before any change.
    original: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Source {
    params: CarParams,
    surfaces: Surfaces,
    model_height: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Surfaces {
    /// `surfaceParams`: factors and a drag.
    Table([Option<SurfaceNumbers>; 7]),
    /// The numbers in force, given one by one.
    Given([SurfaceNumbers; 13]),
}

/// A car's numbers, to change them: see [`CarModel::modified`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarChanges {
    /// Everything of `config/vehicles`, for example `params.numbers.side_friction`, the grip.
    pub params: CarParams,
    /// u/s², fx32 raw. Negative is downwards.
    pub gravity: i32,
    /// A factor on the engine's pull in every gear, fx32 raw: 0x1000 is the game's.
    pub engine_power: i32,
}

impl CarModel {
    /// The car from `config/vehicles`. `model_height` is the height of its `lod1` model ([`model_height`]).
    pub fn new(
        vehicles: &Vehicles,
        car: Environment,
        model_height: i32,
    ) -> Result<Self, SetupError> {
        Self::from_source(Source {
            params: vehicles.car(car).clone(),
            surfaces: Surfaces::Table(vehicles.surfaces),
            model_height,
        })
    }

    /// The car from its parameters and the numbers in force on each surface.
    pub fn from_params(
        p: &CarParams,
        on_surface: [SurfaceNumbers; 13],
        model_height: i32,
    ) -> Result<Self, SetupError> {
        Self::from_source(Source {
            params: p.clone(),
            surfaces: Surfaces::Given(on_surface),
            model_height,
        })
    }

    fn from_source(source: Source) -> Result<Self, SetupError> {
        let p = &source.params;
        let on_surface = match &source.surfaces {
            Surfaces::Given(all) => *all,
            Surfaces::Table(entries) => {
                let mut on_surface = [own_numbers(p); 13];
                let vehicles = Vehicles {
                    cars: std::array::from_fn(|_| p.clone()),
                    surfaces: *entries,
                    ignored: Vec::new(),
                };
                for kind in SurfaceKind::ALL {
                    on_surface[kind as usize + 1] = vehicles.on_surface(p.car, kind);
                }
                on_surface
            }
        };
        let n = p.numbers;
        let gearbox = Gearbox::new(p).map_err(|e| SetupError::Car(e.to_string()))?;
        let mirrored = |v: Vec3| [v[0].wrapping_neg(), v[1], v[2]];
        let half_height = mul(mul(source.model_height, ONE / 2), 0xAE1);
        let mut car = Self {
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
            original: 0,
            source,
        };
        car.original = car.fingerprint();
        Ok(car)
    }

    /// The same car with other numbers, in every place that comes from them. No drive with it can be written as a ghost, unless
    /// nothing was changed after all: such a time would look like a real one.
    ///
    /// Where a surface has numbers of its own, `config/vehicles` has them as factors, so they follow the change.
    pub fn modified(&self, change: impl FnOnce(&mut CarChanges)) -> Result<Self, SetupError> {
        let mut c = CarChanges {
            params: self.source.params.clone(),
            gravity: self.gravity,
            engine_power: ONE,
        };
        change(&mut c);
        // The kind of car goes with the track.
        c.params.car = self.car;
        if c.engine_power != ONE {
            for g in std::iter::once(&mut c.params.reverse).chain(&mut c.params.gears) {
                g.seconds = div(g.seconds, c.engine_power);
            }
        }
        let mut source = Source {
            params: c.params,
            ..self.source.clone()
        };
        if let Surfaces::Given(all) = &mut source.surfaces {
            // A copy of the car's own number follows it. Another number was given by hand, and stays.
            let (old, new) = (
                own_numbers(&self.source.params),
                own_numbers(&source.params),
            );
            for s in all {
                let follow = |v: &mut i32, old: i32, new: i32| {
                    if *v == old {
                        *v = new;
                    }
                };
                follow(&mut s.side_friction, old.side_friction, new.side_friction);
                follow(
                    &mut s.steer_when_fast,
                    old.steer_when_fast,
                    new.steer_when_fast,
                );
                follow(
                    &mut s.steer_when_slow,
                    old.steer_when_slow,
                    new.steer_when_slow,
                );
                follow(
                    &mut s.angular_friction_y_ground,
                    old.angular_friction_y_ground,
                    new.angular_friction_y_ground,
                );
                follow(
                    &mut s.normal_driving_friction,
                    old.normal_driving_friction,
                    new.normal_driving_friction,
                );
            }
        }
        let mut car = Self::from_source(source)?;
        car.gravity = c.gravity;
        car.original = self.original;
        Ok(car)
    }

    /// Whether any number is not the one the car was made with, by [`CarModel::modified`] or in a field.
    pub fn is_modified(&self) -> bool {
        self.fingerprint() != self.original
    }

    /// The first 8 bytes of a SHA-1 over every number a step can read (`docs/formats/studio-ghost.md` 2.6).
    pub fn fingerprint(&self) -> u64 {
        let mut v: Vec<i32> = vec![self.car.index() as i32];
        v.extend(self.wheels.iter().flatten());
        v.extend(self.wheel_radius);
        v.extend(self.corners.iter().flatten());
        v.extend(self.roof_point);
        v.extend([self.gravity, self.bounce, self.spring_steering.into()]);
        v.extend([self.top_speed, self.half_first_gear_speed]);
        let g = &self.gearbox;
        v.push(g.gears.len() as i32);
        for gear in g.gears.iter().chain([&g.reverse]) {
            v.extend([gear.ratio, gear.start_rpm, gear.torque]);
            v.extend([
                gear.downshift_rpm.is_some().into(),
                gear.downshift_rpm.unwrap_or(0),
            ]);
        }
        v.extend([g.rpm_auto_upshift, g.rpm_max]);
        v.extend([g.rpm_full_engine_braking, g.torque_engine_braking]);
        for s in &self.on_surface {
            v.extend([s.side_friction, s.steer_when_fast, s.steer_when_slow]);
            v.extend([s.angular_friction_y_ground, s.normal_driving_friction]);
        }
        v.extend(vehicle_fields().filter_map(|f| self.numbers.get(f.key)));
        short_hash(b"tmds-car-1\0", v)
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

/// The first 8 bytes of the SHA-1 over a name and numbers, little-endian.
pub(crate) fn short_hash(name: &[u8], words: impl IntoIterator<Item = i32>) -> u64 {
    let mut bytes = name.to_vec();
    bytes.extend(words.into_iter().flat_map(i32::to_le_bytes));
    let sum = sha1(&bytes);
    u64::from_le_bytes(std::array::from_fn(|i| sum[i]))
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
