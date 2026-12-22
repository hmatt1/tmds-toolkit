//! M5 reference: the game's own car code, host-built from the decompilation (see `docs/oracle.md`, "M5").
//!
//! [`CarFiles`] holds the two config chunks and the ROM's sine table, gated (`gate.rs`); [`CarGame`] is a session over them (it
//! holds the one lock around game code while it lives):
//!
//! - [`CarGame::load`]: `VehicleConfig::VehicleConfig` (`loadParams`) and a flat world: [`CarGame::numbers`],
//!   [`CarGame::rest`], [`CarGame::surface`];
//! - [`CarGame::gearbox`], [`CarGame::torque`], [`CarGame::spin`]: `Gearbox` and `CarWheel::spin` on given numbers;
//! - [`CarGame::car`]: a `CarPhysics` with its `PlayerCar`, placed by the physics ([`CarGame::live`],
//!   [`CarGame::put_down`] and [`CarGame::step`]) or by a recording ([`CarGame::recorded`], [`CarGame::ghost`]);
//! - [`CarGame::shop`]: `loadSkinShop`, `ShopLocks` and `isSkinLocked`.
//!
//! A call out of order, an index outside the game's arrays, or an angle of `i32::MIN` (the game would read before its sine table)
//! is [`OracleError::CarsRejected`] before any game code runs. Without the decompilation at build time
//! [`CarFiles::new`] and [`CarGame::open`] return [`OracleError::NotBuilt`].

#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
pub(crate) mod gate;

use crate::error::OracleError;
use crate::tracks::SIN_COS_TABLE_BYTES;

fn rejected(why: impl Into<String>) -> OracleError {
    OracleError::CarsRejected(why.into())
}

/// The inputs, gated.
#[derive(Debug)]
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
pub struct CarFiles {
    vehicles: Vec<u8>,
    skin_shop: Vec<u8>,
    sine: Vec<i16>,
    cars: [bool; 3],
    skins: usize,
}

impl CarFiles {
    /// `config/vehicles` and `config/SkinShop` as chunks, and `FX_SinCosTable_` as the ROM stores it.
    pub fn new(
        vehicles: &[u8],
        skin_shop: &[u8],
        sin_cos_table: &[u8],
    ) -> Result<Self, OracleError> {
        if sin_cos_table.len() != SIN_COS_TABLE_BYTES {
            return Err(rejected(format!(
                "the sine table is {} bytes, not {SIN_COS_TABLE_BYTES}",
                sin_cos_table.len()
            )));
        }
        let run = |what: &str, chunk: &[u8]| match crate::lua::game_run(chunk) {
            Err(OracleError::NotBuilt) => Err(OracleError::NotBuilt),
            Err(e) => Err(rejected(format!("{what}: {e}"))),
            Ok(g) => Ok(g),
        };
        let cars = gate::vehicles(&run("config/vehicles", vehicles)?).map_err(rejected)?;
        let skins = gate::skin_shop(&run("config/SkinShop", skin_shop)?).map_err(rejected)?;
        Ok(Self {
            vehicles: vehicles.to_vec(),
            skin_shop: skin_shop.to_vec(),
            sine: sin_cos_table
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b))
                .collect(),
            cars,
            skins,
        })
    }
}

/// A 4x3 matrix: rows 0..2 the basis, row 3 the translation, fx32 raw.
pub type Rows = [[i32; 3]; 4];

/// What `Gearbox::setParams` reads. Speeds in raw u/s (`CarParams::gearSpeed`), times in raw seconds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GameGears {
    /// (speed, time) of the forward gears.
    pub forward: Vec<(i32, i32)>,
    pub reverse: (i32, i32),
    pub rpm_max: i32,
    pub rpm_full_engine_braking: i32,
    pub rpm_auto_upshift: i32,
    pub torque_engine_braking: i32,
}

/// The fields of a `CarParams` that are not plain numbers, and what `VehicleConfig::getWheels` gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameCarRest {
    pub front_wheel: [i32; 3],
    pub rear_wheel: [i32; 3],
    pub chassis_right_front: [i32; 3],
    pub chassis_right_rear: [i32; 3],
    pub use_spring_steering: bool,
    pub gears: GameGears,
    /// `getWheels`: front and rear place, front and rear radius.
    pub wheels: ([i32; 3], [i32; 3], i32, i32),
}

/// `GearboxGear`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GameGear {
    pub ratio: i32,
    pub torque: i32,
    pub start_rpm: i32,
    /// 0 from the constructor where `gearboxSetGears` does not set it (first gear, reverse).
    pub downshift_rpm: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameGearbox {
    pub gears: Vec<GameGear>,
    pub reverse: GameGear,
    /// `Gearbox::getTopSpeed`.
    pub top_speed: i32,
}

/// What `CarPhysics`' constructor made of the parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GamePhysics {
    pub gravity: i32,
    pub top_speed: i32,
    /// Per `CarWheel`: `visualPos`, `radius`, `visualTravelMin`, `visualTravelMax`, `travel`.
    pub wheel_pos: [[i32; 3]; 4],
    pub radius: [i32; 4],
    pub visual_min: [i32; 4],
    pub visual_max: [i32; 4],
    pub travel: [i32; 4],
}

/// A `Visual3d` of the car.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameVisual {
    /// As its `NameId` holds it: lower case, `\`.
    pub model: String,
    pub draw_order: i32,
    pub visible: bool,
    pub shadow_volume: bool,
    pub body: bool,
}

/// The state `CarPhysics::updateWheels` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LivePose {
    pub matrix: Rows,
    pub body_roll: i32,
    pub steering: i32,
    /// Before `CarWheel::spin` turns it at `speed`.
    pub rotation: [i32; 4],
    pub compression: [i32; 4],
    /// `CarPhysics::forwardSpeed`.
    pub speed: i32,
}

/// The state `GhostPlayer::update` reads from a `CarRecording`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedPose {
    pub matrix: Rows,
    pub body_roll: i32,
    pub steering: i32,
    pub wheel_angle: i32,
    /// `packedWheelCompressions`: wheel i in byte i.
    pub compressions: [u8; 4],
}

/// A `CarRecording`'s state as the glue hands it out.
#[cfg(tmds_oracle_game)]
pub(crate) fn recorded_pose(r: &[i32; 18]) -> RecordedPose {
    RecordedPose {
        matrix: std::array::from_fn(|row| std::array::from_fn(|c| r[row * 3 + c])),
        body_roll: r[12],
        steering: r[13],
        wheel_angle: r[14],
        compressions: r[15].to_le_bytes(),
    }
}

/// The physics after a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameState {
    pub matrix: Rows,
    pub body_roll: i32,
    pub steering: i32,
    pub rotation: [i32; 4],
    pub compression: [i32; 4],
    pub velocity: [i32; 3],
    pub angular_velocity: [i32; 3],
    /// Wheels that touch the ground.
    pub touching: i32,
    /// Corners of the chassis that hit it in the last step.
    pub collisions: i32,
}

/// Where the parts are after `playerCarUpdate`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameParts {
    /// What the physics or the ghost handed to `PlayerCarView::setWheel` and `setHubMatrix`, for all three cars. `None` when
    /// they were not called (a car at another level than 0 whose ghost places no wheels).
    pub given: Option<GameGiven>,
    pub body: Rows,
    pub shadow: Rows,
    /// The visuals of the wheels, and of the hubs (Stadium only), when they are shown.
    pub wheels: Option<[Rows; 4]>,
    pub hubs: Option<[Rows; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameGiven {
    pub wheels: [Rows; 4],
    pub hubs: [Rows; 4],
    /// `CarWheel::getVisualCompression` (0 from a ghost).
    pub compression: [i32; 4],
}

/// A record of a ghost, played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameRecord {
    pub pose: RecordedPose,
    /// `CarRecording::position` afterwards: where the game reads the next record.
    pub position: usize,
    pub parts: GameParts,
}

/// A `SkinShopEntry` through `getSkinShopEntry`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameSkin {
    pub unk_00: i32,
    pub price: i32,
    pub car: i32,
    pub not_in_shop: i32,
    pub owned: bool,
    pub name: Vec<u8>,
}

/// A save table's bits as `ShopLocks::load` reads them: 192 of the blocks, 48 of the tracks, 49 of the skins.
pub const LOCK_BITS: usize = 192 + 48 + 49;

#[cfg(tmds_oracle_game)]
pub use session::CarGame;
#[cfg(not(tmds_oracle_game))]
pub use stub::CarGame;

#[cfg(not(tmds_oracle_game))]
mod stub {
    use super::*;
    use std::convert::Infallible;
    use std::marker::PhantomData;

    /// Not built: [`CarGame::open`] always fails, so no value exists and the other methods cannot be reached.
    #[derive(Debug)]
    pub struct CarGame<'a> {
        never: Infallible,
        _files: PhantomData<&'a CarFiles>,
    }

    macro_rules! unreachable_methods {
        ($($name:ident($($arg:ty),*) -> $ret:ty;)*) => {
            impl CarGame<'_> {
                $(pub fn $name(&mut self $(, _: $arg)*) -> Result<$ret, OracleError> {
                    match self.never {}
                })*
            }
        };
    }

    impl<'a> CarGame<'a> {
        pub fn open(_: &'a CarFiles) -> Result<Self, OracleError> {
            Err(OracleError::NotBuilt)
        }
    }

    unreachable_methods! {
        load([bool; 3], i32) -> usize;
        numbers(usize) -> Vec<(String, i32)>;
        rest(usize) -> GameCarRest;
        surface(i32) -> Option<[i32; 5]>;
        gearbox(&GameGears) -> GameGearbox;
        torque(i32, &[i32]) -> Vec<i32>;
        spin(&[[i32; 3]]) -> Vec<i32>;
        car(usize, u8, bool, [i32; 3]) -> GamePhysics;
        set_skin(u8) -> ();
        visuals() -> Vec<GameVisual>;
        loaded() -> (Vec<String>, Vec<String>);
        material() -> (i32, [i32; 3]);
        on_surface(i32) -> [i32; 5];
        live(&LivePose) -> (GameState, GameParts);
        put_down(Rows) -> GameState;
        step() -> (GameState, GameParts);
        recorded(&RecordedPose) -> GameParts;
        ghost(&[u8]) -> Vec<usize>;
        ghost_step() -> GameRecord;
        shop() -> Vec<GameSkin>;
        set_locks(Option<&[bool; LOCK_BITS]>) -> ();
        skin_locked(usize, u8, u32) -> bool;
    }
}

#[cfg(tmds_oracle_game)]
mod session {
    use super::*;
    use crate::ffi::{self, CarsRawGears, CarsRawParts, CarsRawState};
    use std::sync::MutexGuard;

    /// A session with the game's car code. Holds the lock; dropping it frees everything the game made.
    pub struct CarGame<'a> {
        files: &'a CarFiles,
        loaded: Option<[bool; 3]>,
        /// A car exists; whether it is another player's (level 2).
        car: Option<bool>,
        /// Records left in the open ghost.
        records: usize,
        gears: usize,
        skins: Option<usize>,
        _guard: MutexGuard<'static, ()>,
    }

    fn fault(why: String) -> OracleError {
        OracleError::CarsFault(why)
    }

    fn rows(m: [i32; 12]) -> Rows {
        std::array::from_fn(|r| std::array::from_fn(|c| m[r * 3 + c]))
    }

    fn flat(m: &Rows) -> [i32; 12] {
        std::array::from_fn(|i| m[i / 3][i % 3])
    }

    /// `TMDS_CARS_POISON`: a matrix the game did not write.
    const POISON: i32 = 0x5a5a_5a5a;

    fn written(what: &str, m: [i32; 12]) -> Result<Rows, OracleError> {
        if m == [POISON; 12] {
            return Err(fault(format!("the game did not place the {what}")));
        }
        Ok(rows(m))
    }

    fn four(what: &str, m: [[i32; 12]; 4]) -> Result<[Rows; 4], OracleError> {
        let mut out = [Rows::default(); 4];
        for (o, m) in out.iter_mut().zip(m) {
            *o = written(what, m)?;
        }
        Ok(out)
    }

    fn state(s: &CarsRawState) -> GameState {
        GameState {
            matrix: rows(s.matrix),
            body_roll: s.body_roll,
            steering: s.steering,
            rotation: s.rotation,
            compression: s.compression,
            velocity: s.velocity,
            angular_velocity: s.angular_velocity,
            touching: s.touching,
            collisions: s.collisions,
        }
    }

    fn parts(p: &CarsRawParts) -> Result<GameParts, OracleError> {
        let given = match (p.wheel_calls, p.hub_calls) {
            (0, 0) => None,
            (4, 4) => Some(GameGiven {
                wheels: four("wheels (setWheel)", p.given_wheels)?,
                hubs: four("hubs (setHubMatrix)", p.given_hubs)?,
                compression: p.compression,
            }),
            other => return Err(fault(format!("setWheel, setHubMatrix calls: {other:?}"))),
        };
        if p.body_visible == 0 || p.shadow_visible == 0 {
            return Err(fault("the body or the shadow is hidden".into()));
        }
        let shown = |what, count, all, m| match count {
            0 => Ok(None),
            n if n == all => four(what, m).map(Some),
            n => Err(fault(format!("{n} {what} shown"))),
        };
        Ok(GameParts {
            given,
            body: written("body", p.body)?,
            shadow: written("shadow", p.shadow)?,
            wheels: shown("wheels", p.wheels_visible, 4, p.drawn_wheels)?,
            hubs: if p.has_hubs == 0 {
                None
            } else {
                shown("hubs", p.hubs_visible, 4, p.drawn_hubs)?
            },
        })
    }

    fn text(b: Vec<u8>) -> String {
        String::from_utf8_lossy(&b).into_owned()
    }

    fn angle(what: &str, raw: i32) -> Result<(), OracleError> {
        if raw == i32::MIN {
            Err(rejected(format!(
                "{what} i32::MIN: outside the game's sine table"
            )))
        } else {
            Ok(())
        }
    }

    impl<'a> CarGame<'a> {
        /// Takes the lock and hands the inputs over.
        pub fn open(files: &'a CarFiles) -> Result<Self, OracleError> {
            let guard = crate::lock::game();
            ffi::cars_end();
            let me = Self {
                files,
                loaded: None,
                car: None,
                records: 0,
                gears: 0,
                skins: None,
                _guard: guard,
            };
            ffi::cars_set_sine(
                files
                    .sine
                    .as_slice()
                    .try_into()
                    .map_err(|_| rejected("sine table size"))?,
            );
            ffi::cars_set_script(0, &files.vehicles).map_err(fault)?;
            ffi::cars_set_script(1, &files.skin_shop).map_err(fault)?;
            Ok(me)
        }

        /// `VehicleConfig`'s constructor for a race with these cars (by environment), which keeps only those, and the ground
        /// plane with this surface. Returns how many cars it kept. Ends everything before it.
        pub fn load(&mut self, cars: [bool; 3], surface: i32) -> Result<usize, OracleError> {
            if let Some(e) = (0..3).find(|&e| cars[e] && !self.files.cars[e]) {
                return Err(rejected(format!("no {} in carParams", gate::CARS[e])));
            }
            if cars == [false; 3] || !(0..=11).contains(&surface) {
                return Err(rejected(format!("cars {cars:?}, surface {surface}")));
            }
            self.loaded = None;
            self.car = None;
            self.records = 0;
            self.gears = 0;
            self.skins = None;
            let mask = (0..3).filter(|&e| cars[e]).map(|e| 1 << e).sum();
            let n = ffi::cars_begin(mask, surface).map_err(fault)?;
            self.loaded = Some(cars);
            Ok(n as usize)
        }

        fn has(&self, car: usize) -> Result<i32, OracleError> {
            match self.loaded {
                Some(cars) if cars.get(car) == Some(&true) => Ok(car as i32),
                _ => Err(rejected(format!("car {car} is not loaded"))),
            }
        }

        /// Whether the car is another player's.
        fn a_car(&self) -> Result<bool, OracleError> {
            self.car.ok_or_else(|| rejected("no car"))
        }

        /// The plain numbers of a car's `CarParams`: the field's name in the game's struct, and its value.
        pub fn numbers(&mut self, car: usize) -> Result<Vec<(String, i32)>, OracleError> {
            ffi::cars_numbers(self.has(car)?).map_err(fault)
        }

        pub fn rest(&mut self, car: usize) -> Result<GameCarRest, OracleError> {
            let (v, spring, g, w) = ffi::cars_rest(self.has(car)?).map_err(fault)?;
            let v3 = |i: usize| [v[i], v[i + 1], v[i + 2]];
            let n = usize::try_from(g.num_gears)
                .ok()
                .filter(|n| (1..=6).contains(n))
                .ok_or_else(|| fault(format!("{} forward gears", g.num_gears)))?;
            Ok(GameCarRest {
                front_wheel: v3(0),
                rear_wheel: v3(3),
                chassis_right_front: v3(6),
                chassis_right_rear: v3(9),
                use_spring_steering: spring != 0,
                gears: GameGears {
                    forward: g.speed.into_iter().zip(g.time).take(n).collect(),
                    reverse: (g.reverse_speed, g.reverse_time),
                    rpm_max: g.rpm_max,
                    rpm_full_engine_braking: g.rpm_full_engine_braking,
                    rpm_auto_upshift: g.rpm_auto_upshift,
                    torque_engine_braking: g.torque_engine_braking,
                },
                wheels: ([w[0], w[1], w[2]], [w[3], w[4], w[5]], w[6], w[7]),
            })
        }

        /// `VehicleConfig::getSurfaceParams`: `None` when the script has no such surface.
        pub fn surface(&mut self, surface: i32) -> Result<Option<[i32; 5]>, OracleError> {
            if self.loaded.is_none() || !(0..=11).contains(&surface) {
                return Err(rejected(format!("surface {surface}")));
            }
            let [loaded, a, b, c, d, e] = ffi::cars_surface(surface).map_err(fault)?;
            Ok((loaded != 0).then_some([a, b, c, d, e]))
        }

        /// `Gearbox::Gearbox` (`gearboxSetGears`) and `getTopSpeed`. [`Self::torque`] then asks this gearbox.
        pub fn gearbox(&mut self, g: &GameGears) -> Result<GameGearbox, OracleError> {
            let n = g.forward.len();
            if !(1..=6).contains(&n) {
                return Err(rejected(format!("{n} forward gears")));
            }
            let mut raw = CarsRawGears {
                num_gears: n as i32,
                reverse_speed: g.reverse.0,
                reverse_time: g.reverse.1,
                rpm_max: g.rpm_max,
                rpm_full_engine_braking: g.rpm_full_engine_braking,
                rpm_auto_upshift: g.rpm_auto_upshift,
                torque_engine_braking: g.torque_engine_braking,
                ..CarsRawGears::default()
            };
            for (i, &(speed, time)) in g.forward.iter().enumerate() {
                raw.speed[i] = speed;
                raw.time[i] = time;
            }
            self.gears = 0;
            let b = ffi::cars_gearbox(&raw).map_err(fault)?;
            if b.gears != raw.num_gears {
                return Err(fault(format!("{} gears made of {n}", b.gears)));
            }
            self.gears = n;
            let gear = |i: usize| GameGear {
                ratio: b.ratio[i],
                torque: b.torque[i],
                start_rpm: b.start_rpm[i],
                downshift_rpm: b.downshift_rpm[i],
            };
            Ok(GameGearbox {
                gears: (0..n).map(gear).collect(),
                reverse: gear(6),
                top_speed: b.top_speed,
            })
        }

        /// `gearboxGetTorque` in gear -1, 0 or 1.., at each engine speed.
        pub fn torque(&mut self, gear: i32, rpms: &[i32]) -> Result<Vec<i32>, OracleError> {
            if self.gears == 0 || !(-1..=self.gears as i32).contains(&gear) {
                return Err(rejected(format!("gear {gear} of {}", self.gears)));
            }
            ffi::cars_torque(gear, rpms).map_err(fault)
        }

        /// `CarWheel::spin` for each (rotation, speed, radius).
        pub fn spin(&mut self, cases: &[[i32; 3]]) -> Result<Vec<i32>, OracleError> {
            ffi::cars_spin(cases).map_err(fault)
        }

        /// A car with its visuals: the followed player's at level 0, or another player's (`far`) at level 2. `model_size` is what
        /// `GraphicsManager::getModelSize` gives for its `lod1` (the physics takes the height).
        pub fn car(
            &mut self,
            car: usize,
            skin: u8,
            far: bool,
            model_size: [i32; 3],
        ) -> Result<GamePhysics, OracleError> {
            let e = self.has(car)?;
            if skin > 15 || model_size.iter().any(|v| !(0..1 << 24).contains(v)) {
                return Err(rejected(format!("skin {skin}, model size {model_size:?}")));
            }
            self.car = None;
            self.records = 0;
            let p = ffi::cars_car(e, i32::from(skin), far, model_size).map_err(fault)?;
            self.car = Some(far);
            Ok(GamePhysics {
                gravity: p.gravity,
                top_speed: p.top_speed,
                wheel_pos: p.wheel_pos,
                radius: p.radius,
                visual_min: p.visual_min,
                visual_max: p.visual_max,
                travel: p.travel,
            })
        }

        /// `playerCarSetSkin`.
        pub fn set_skin(&mut self, skin: u8) -> Result<(), OracleError> {
            self.a_car()?;
            if skin > 15 {
                return Err(rejected(format!("skin {skin}")));
            }
            ffi::cars_set_skin(i32::from(skin)).map_err(fault)
        }

        /// The car's models in the order `PlayerCar`'s constructor put them on the layer.
        pub fn visuals(&mut self) -> Result<Vec<GameVisual>, OracleError> {
            self.a_car()?;
            Ok(ffi::cars_visuals()
                .into_iter()
                .map(|(name, v)| GameVisual {
                    model: text(name),
                    draw_order: v[0],
                    visible: v[1] != 0,
                    shadow_volume: v[2] != 0,
                    body: v[3] != 0,
                })
                .collect())
        }

        /// What the constructor asked `loadModel` and `keepModel` for, in order.
        pub fn loaded(&mut self) -> Result<(Vec<String>, Vec<String>), OracleError> {
            self.a_car()?;
            let list = |kept| ffi::cars_loaded(kept).into_iter().map(text).collect();
            Ok((list(false), list(true)))
        }

        /// How many visuals hold the body's material, and the shadow's direction after `VEC_Normalize`.
        pub fn material(&mut self) -> Result<(i32, [i32; 3]), OracleError> {
            self.a_car()?;
            let [n, x, y, z] = ffi::cars_material().map_err(fault)?;
            Ok((n, [x, y, z]))
        }

        /// `CarPhysics::updateSurface` with all four wheels on a surface (-1: none): the numbers in force.
        pub fn on_surface(&mut self, surface: i32) -> Result<[i32; 5], OracleError> {
            self.a_car()?;
            if !(-1..=11).contains(&surface) {
                return Err(rejected(format!("surface {surface}")));
            }
            ffi::cars_on_surface(surface).map_err(fault)
        }

        /// `CarPhysics::updateWheels`, then `playerCarUpdate`.
        pub fn live(&mut self, p: &LivePose) -> Result<(GameState, GameParts), OracleError> {
            self.a_car()?;
            angle("lean", p.body_roll)?;
            let (s, o) = ffi::cars_live(&ffi::CarsLive {
                matrix: flat(&p.matrix),
                body_roll: p.body_roll,
                steering: p.steering,
                rotation: p.rotation,
                compression: p.compression,
                speed: p.speed,
            })
            .map_err(fault)?;
            Ok((state(&s), parts(&o)?))
        }

        /// `CarPhysics::reset` and `setMatrix(matrix, TRUE)`, as `LocalPlayer::reset` and `placeAtStart` do.
        pub fn put_down(&mut self, matrix: Rows) -> Result<GameState, OracleError> {
            self.a_car()?;
            let [r0, r1, r2, t] = matrix;
            if [r0, r1, r2]
                .iter()
                .flatten()
                .any(|v| !(-0x1000..=0x1000).contains(v))
                || t.iter().any(|v| !(-(1 << 24)..1 << 24).contains(v))
            {
                return Err(rejected(format!("matrix {matrix:?}")));
            }
            ffi::cars_put_down(flat(&matrix))
                .map(|s| state(&s))
                .map_err(fault)
        }

        /// One `CarPhysics::update` on the flat ground, then `playerCarUpdate`.
        pub fn step(&mut self) -> Result<(GameState, GameParts), OracleError> {
            self.a_car()?;
            let (s, o) = ffi::cars_step().map_err(fault)?;
            Ok((state(&s), parts(&o)?))
        }

        /// `GhostPlayer::update` with a recording in this state, then `playerCarUpdate`.
        pub fn recorded(&mut self, p: &RecordedPose) -> Result<GameParts, OracleError> {
            self.a_car()?;
            angle("lean", p.body_roll)?;
            angle("wheel angle", p.wheel_angle)?;
            self.records = 0;
            let (r, o) = ffi::cars_recorded(
                flat(&p.matrix),
                p.body_roll,
                p.steering,
                p.wheel_angle,
                u32::from_le_bytes(p.compressions),
            )
            .map_err(fault)?;
            if recorded_pose(&r) != *p {
                return Err(fault("the recording did not stand still".into()));
            }
            parts(&o)
        }

        /// Opens a ghost file (`CarRecording::loadFile`, `begin`): where each whole record before its declared size and its
        /// own end stops, by the gate's count. [`Self::ghost_step`] plays exactly those.
        pub fn ghost(&mut self, file: &[u8]) -> Result<Vec<usize>, OracleError> {
            self.a_car()?;
            self.records = 0;
            let ends = gate::ghost_records(file).map_err(rejected)?;
            ffi::cars_ghost_open(file).map_err(fault)?;
            self.records = ends.len();
            Ok(ends)
        }

        /// `GhostPlayer::update` (the recording's next record), then `playerCarUpdate`.
        pub fn ghost_step(&mut self) -> Result<GameRecord, OracleError> {
            self.a_car()?;
            self.records = self
                .records
                .checked_sub(1)
                .ok_or_else(|| rejected("no whole record left"))?;
            let (r, o) = ffi::cars_ghost_step().map_err(fault)?;
            if r[17] != 0 {
                return Err(fault("the recording ended early".into()));
            }
            Ok(GameRecord {
                pose: recorded_pose(&r),
                position: r[16] as u32 as usize,
                parts: parts(&o)?,
            })
        }

        /// `loadSkinShop`: the rows through `getSkinShopEntry` with a new save's locks.
        pub fn shop(&mut self) -> Result<Vec<GameSkin>, OracleError> {
            self.skins = None;
            let n = ffi::cars_shop().map_err(fault)?;
            if n as usize != self.files.skins {
                return Err(fault(format!("{n} of {} rows", self.files.skins)));
            }
            self.skins = Some(self.files.skins);
            self.shop_rows()
        }

        fn shop_rows(&self) -> Result<Vec<GameSkin>, OracleError> {
            (0..self.files.skins)
                .map(|i| {
                    let (v, name) = ffi::cars_shop_row(i as i32).map_err(fault)?;
                    Ok(GameSkin {
                        unk_00: v[0],
                        price: v[1],
                        car: v[2],
                        not_in_shop: v[3],
                        owned: v[4] != 0,
                        name,
                    })
                })
                .collect()
        }

        /// `ShopLocks::load` from a save table's bits, or (`None`) `ShopLocks::reset`.
        pub fn set_locks(&mut self, bits: Option<&[bool; LOCK_BITS]>) -> Result<(), OracleError> {
            if self.skins.is_none() {
                return Err(rejected("the shop is not loaded"));
            }
            ffi::cars_shop_locks(bits.map(|b| b.map(u8::from)).as_ref()).map_err(fault)
        }

        /// `isSkinLocked` with these cheats (`Progression::cheats`).
        pub fn skin_locked(
            &mut self,
            car: usize,
            skin: u8,
            cheats: u32,
        ) -> Result<bool, OracleError> {
            let rows = self
                .skins
                .ok_or_else(|| rejected("the shop is not loaded"))?;
            if car > 2 || skin > 15 || car * 16 + usize::from(skin) >= rows {
                return Err(rejected(format!("skin {skin} of car {car}")));
            }
            ffi::cars_skin_locked(car as i32, i32::from(skin), cheats)
                .map(|l| l != 0)
                .map_err(fault)
        }
    }

    impl Drop for CarGame<'_> {
        fn drop(&mut self) {
            ffi::cars_end();
        }
    }
}

#[cfg(all(test, tmds_oracle_game))]
mod tests {
    use crate::ffi;

    /// The glue's second line behind the checks above: called directly, it refuses what the safe layer never lets through, and
    /// its exceptions end in an error here.
    #[test]
    fn the_glue_refuses_on_its_own() {
        let _g = crate::lock::game();
        ffi::cars_end();
        let fault = |r: Result<(), String>, what: &str| {
            let why = r.expect_err(what);
            assert!(why.contains(what), "{why}");
        };
        // Thrown by ScriptLoader::load through the game's constructors.
        fault(
            ffi::cars_begin(7, 0).map(drop),
            "no script config\\vehicles",
        );
        fault(ffi::cars_shop().map(drop), "no script config\\skinshop");
        let mut gears = ffi::CarsRawGears::default();
        for n in [-1, 0, 7] {
            gears.num_gears = n;
            fault(ffi::cars_gearbox(&gears).map(drop), "1 to 6 forward gears");
        }
        let order = "out of order";
        fault(ffi::cars_rest(0).map(drop), order);
        fault(ffi::cars_torque(1, &[0]).map(drop), order);
        fault(ffi::cars_step().map(drop), order);
        fault(ffi::cars_ghost_step().map(drop), order);
        fault(ffi::cars_material().map(drop), order);
        fault(ffi::cars_shop_locks(None), order);
        gears.num_gears = 2;
        ffi::cars_gearbox(&gears).expect("two gears");
        fault(ffi::cars_torque(3, &[0]).map(drop), "no such gear");
        assert_eq!(ffi::cars_visuals(), []);
        ffi::cars_end();
    }
}
