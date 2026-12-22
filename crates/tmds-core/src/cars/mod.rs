//! Cars and skins: model files, vehicle parameters, assembly from a pose, the pose at rest, the skin shop, and the
//! skin-select and shop screens. Spec: `docs/formats/cars.md`.
//!
//! The **car and the environment are the same index**, so a car is an [`Environment`]. A skin is a number 0..15 (the
//! folder's name); the game shows it counting from 1.
//!
//! - [`look_parts`], [`load_order`], [`all_models`], [`never_loaded`]: which model goes where (§1, §2.7).
//! - [`Vehicles`], [`CarParams`], [`vehicle_fields`]: `config/vehicles` with units and meanings (§5).
//! - [`Gearbox`], [`Figures`]: the engine's fixed-point gears, and the few honest figures for people (§5.6).
//! - [`CarRig`], [`CarPose`], [`CarParts`], [`RestPose`]: a pose in, part matrices out (§2.2-§2.5).
//! - [`SkinShop`]: prices, free skins, lock bits, name keys (§4).
//! - [`ScreenSetup`], [`Turntable`], [`screen_lights`]: skin select and shop (§3).
//! - [`CarLibrary`]: the two config chunks read once.
//!
//! # Traps
//! - **Handedness.** Row vectors: `v' = v · M`. In car space **+X is the car's left**, +Y up, +Z forward. Seen from
//!   behind, a wheel with positive x is on the left.
//! - **World, not view.** Every matrix here is a model-to-world matrix (a camera's too: its row 0 points to the
//!   camera's left). A view matrix is the inverse, which the caller makes.
//! - Matrices are fx32 (`4096` = 1.0). Model vertices need the model's own scale first, as for any `.nsbmd`.
//!
//! ```no_run
//! # fn demo(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
//! use tmds_core::cars::{CarLibrary, Look, PoseSource, look_parts};
//! use tmds_core::pieces::Environment;
//! let rom = tmds_core::rom::Rom::open(bytes)?;
//! let vfs = tmds_core::vfs::Vfs::from_rom(&rom)?;
//! let lib = CarLibrary::from_vfs(&vfs)?;
//! let car = Environment::Desert;
//! let rest = lib.rest_pose(car)?;
//! let pose = rest.pose(rest.level_matrix([0, 0, 0]));
//! let parts = lib.rig(car).assemble(&pose, PoseSource::Physics)?;
//! for p in look_parts(car, 7, Look::RaceNear)? {
//!     println!("{} at {:?}", p.model, parts.matrix(p.part).to_f64());
//! }
//! # Ok(()) }
//! ```

mod assembly;
mod figures;
mod files;
mod params;
mod skins;
mod viewer;

pub use assembly::{
    CarParts, CarPose, CarRig, DESERT_WHEEL_LIFT, MAX_SPIN_STEP, PHYSICS_STEP, PoseSource,
    RECORDED_COMPRESSION_CAP, RestPose, SHADOW_DIRECTION, SHADOW_DISTANCE, SHADOW_DROP,
    SHADOW_OFFSET, WheelPart, body_matrix, gravity, shadow_matrix, spin_step,
};
pub use figures::{
    Figures, GearFigure, Gearbox, GearboxGear, HUD_SPEED_FACTOR, MIN_STEP_GAIN, NotComputable, kmh,
};
pub use files::{
    Look, Part, PartModel, SKINS, STAND_MATERIALS, WheelId, all_models, hub_model, load_order,
    look_parts, never_loaded, shadow_model, skin_model, wheel_model,
};
pub use params::{
    CarNumbers, CarParams, FieldStatus, FieldValue, Gear, MAX_CAR_KEYS, MAX_FORWARD_GEARS,
    MPH_PER_UNIT, SurfaceKind, SurfaceNumbers, VEHICLES_PATH, VehicleField, Vehicles,
    vehicle_fields,
};
pub use skins::{FREE_SKINS, SKIN_LOCK_BITS, SKIN_SHOP_PATH, Skin, SkinLocks, SkinShop, SkinState};
pub use viewer::{
    CarScreen, ScreenLight, ScreenSetup, TURNTABLE_STEP, Turntable, screen_lights, screen_setup,
};

use crate::lua::{self, Evaluated, LuaError};
use crate::pieces::{Environment, model_file};
use crate::vfs::{Vfs, VfsError};

/// Errors from reading the car data or using it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CarError {
    #[error("{path}: {source}")]
    Lua {
        path: String,
        #[source]
        source: LuaError,
    },
    #[error("{path}: {source}")]
    Vfs {
        path: String,
        #[source]
        source: VfsError,
    },
    #[error("{path}: {at}: {reason}")]
    Schema {
        path: String,
        at: String,
        reason: String,
    },
    #[error("{path}: {at}: more than {limit} {what}")]
    Limit {
        path: String,
        at: String,
        what: &'static str,
        limit: usize,
    },
    #[error("skin {0} is not 0..15")]
    Skin(u8),
    /// An angle the game's sine lookup would read outside its table for (only `i32::MIN`).
    #[error("{what} {raw} is outside the sine table")]
    Angle { what: &'static str, raw: i32 },
    #[error("not computable: {0}")]
    NotComputable(#[from] NotComputable),
}

fn evaluate(path: &str, bytes: &[u8]) -> Result<Evaluated, CarError> {
    let err = |source| CarError::Lua {
        path: path.to_owned(),
        source,
    };
    lua::evaluate(&lua::Chunk::parse(bytes).map_err(err)?).map_err(err)
}

/// `config/vehicles` and `config/SkinShop`, read once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarLibrary {
    pub vehicles: Vehicles,
    pub skins: SkinShop,
}

impl CarLibrary {
    pub fn from_vfs(vfs: &Vfs<'_>) -> Result<Self, CarError> {
        let read = |path: &str| {
            vfs.read_path(path).map_err(|source| CarError::Vfs {
                path: path.to_owned(),
                source,
            })
        };
        Self::from_parts(&read(VEHICLES_PATH)?, &read(SKIN_SHOP_PATH)?)
    }

    /// From the chunk bytes of `config/vehicles` and `config/SkinShop`.
    pub fn from_parts(vehicles: &[u8], skin_shop: &[u8]) -> Result<Self, CarError> {
        Ok(Self {
            vehicles: Vehicles::read(&evaluate(VEHICLES_PATH, vehicles)?)?,
            skins: SkinShop::read(&evaluate(SKIN_SHOP_PATH, skin_shop)?)?,
        })
    }

    pub fn params(&self, car: Environment) -> &CarParams {
        self.vehicles.car(car)
    }

    /// What assembling this car needs. Keep it and call [`CarRig::assemble`] per frame.
    pub fn rig(&self, car: Environment) -> CarRig {
        CarRig::new(car, self.params(car))
    }

    /// The closed-form pose of a still car (§2.4).
    pub fn rest_pose(&self, car: Environment) -> Result<RestPose, CarError> {
        Ok(RestPose::closed_form(car, self.params(car))?)
    }

    /// The friendly figures of §5.6.
    pub fn figures(&self, car: Environment) -> Result<Figures, CarError> {
        Ok(Figures::new(&self.vehicles, car)?)
    }
}

/// The model files of [`all_models`] that the VFS does not have (none on the supported ROM).
pub fn missing_files(vfs: &Vfs<'_>) -> Vec<String> {
    all_models()
        .iter()
        .map(|m| model_file(m))
        .filter(|p| vfs.find(p).is_none())
        .collect()
}
