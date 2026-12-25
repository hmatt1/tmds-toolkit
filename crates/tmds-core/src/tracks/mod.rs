//! Tracks: sources, the `Track` table, placement exactly as the game does it, the scene (sky, ground,
//! surroundings, lights, fog), start, checkpoints, finish and medals. Spec: `docs/formats/tracks.md`.
//!
//! Pure data: everything takes chunk bytes, evaluated chunks or a [`Vfs`] (an in-memory view of the ROM).
//! Positions, matrices and colours stay fx32 (`1.0 = 4096`), computed with the game's own fixed-point
//! arithmetic ([`fx`]); a renderer converts with [`fx::to_f64`] / [`fx::Mtx43::to_f64`].
//!
//! - [`TrackSource`]: the 135 scenes and 3 prebuilds, kinds, names, display names, order (§1); custom tracks
//!   ([`CustomSource`]), which [`crate::custom`] reads.
//! - [`read_track_table`]: the `Track` table (§2), fail closed (§3.6).
//! - [`place`]: positions, models, matrices, pillars, the Rally order, grid fill, `_dup` variants, roles,
//!   checkpoint numbers and trigger matrices (§3, §5.1, §5.2).
//! - [`Scene`]: the `config/tracks` preset, sky, ground quads, surroundings, lights, clip planes (§4).
//! - [`start_point`], [`drop_start`], [`start_matrix`], [`chase1_at_rest`]: the start and its camera (§5.3-§5.5).
//! - [`Medals`], [`HudTime`]: times and medals per mode (§2.5).
//! - [`TrackLibrary`]: everything above loaded once from the ROM; [`TrackLibrary::load`] builds a [`Track`].
//!
//! ```no_run
//! # fn demo(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
//! use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource};
//! let rom = tmds_core::rom::Rom::open(bytes)?;
//! let vfs = tmds_core::vfs::Vfs::from_rom(&rom)?;
//! let lib = TrackLibrary::from_rom(&rom, &vfs)?;
//! let source = TrackSource::parse("sta/practice/0").unwrap();
//! let track = lib.load(&vfs, &source, PlaceOptions::default())?;
//! for p in &track.placement.pieces {
//!     println!("{} {:?} {}", p.id, p.position, p.model);
//! }
//! let scene = lib.scene(track.table.environment, track.table.time_of_day)?;
//! println!("{}", scene.sky.model);
//! # Ok(()) }
//! ```

pub mod fx;
mod medals;
mod memory;
mod place;
mod puzzle;
mod scene;
mod source;
mod start;
mod table;
mod wear;

pub use fx::Mtx43;
pub use medals::{
    GHOST_VERSION, HUD_MAX_TIME, HudTime, Medals, PLATFORM_PROGRESSION_PATH, PROGRESSION_ROWS,
    PUZZLE_PROGRESSION_PATH, PlatformRow, Progression, PuzzleRow, custom_medal_times,
    ghost_finish_time,
};
pub use memory::{GameMemory, MEMORY_WARNING, WARN_BELOW_KB};
pub use place::{
    BASE_Y, CELL_XZ, CELL_Y, CellOverlap, DUP_SLOTS, DupIndex, DupOutcome, GRID_CELLS, Grid,
    PHANTOM_GRID_OFFSET, PILLAR_HEIGHTS_ADDR, PhantomRead, Pillar, PlaceOptions, PlacedPiece,
    Placement, RAISED_ABOVE, RALLY_FIRST_ID, RALLY_PILLAR_STOP_ID, ROTATION_ANGLES_ADDR,
    TILTED_CHECKPOINT_ID, TrackCode, TriggerBox, TriggerKind, Y_OFFSETS_ADDR, place, place_wearing,
};
pub use puzzle::{Stock, puzzle_stock};
pub use scene::{
    COLOR_DIVISOR, FAR_CLIP, FOG_OFFSET, FOG_SLOPE, GROUND_ALPHA, GROUND_TEXCOORD, Ground,
    GroundQuad, NEAR_CLIP, PRESET_NUMBERS, SKY_SCALE, SLOT0_LIGHT_MASK, SLOT1_LIGHT_MASK, Scene,
    ScenePreset, Sky, Surrounding, TRACKS_CONFIG_PATH, camera_lights, color5, fixed_lights,
    preset_key, read_preset, surroundings,
};
pub use source::{
    CustomSource, Difficulty, TimeOfDay, TrackKind, TrackSource, env_short, ground_name,
    script_candidates,
};
pub use start::{
    CAMERAS_PATH, CameraPose, Chase1Params, CollisionBody, DROP_DIRECTION, DROP_LENGTH, DROP_LIFT,
    Drop, DropHit, DropSurface, MAX_WALK_CELLS, RESPAWN_ANGLES, StartPoint, TooManyCells,
    chase1_at_rest, drop_start, read_chase1_params, start_bodies, start_matrix, start_point,
};
pub use table::{
    AUTHOR_NAME_LEN, GRID_SIZE, MAX_PIECES, MAX_ROW_SLOTS, MAX_ROWS, PieceRow, RowType, TrackTable,
    read_track_table,
};
pub use wear::{Kind, KindSums, OwnPieces, PILLARS_NOTE, ShapeSource, Wears};
pub(crate) use wear::{Worn, kinds_by_sums};

use crate::hzc::{Hzc, HzcError};
use crate::lua::{self, Evaluated, LuaError};
use crate::pieces::{Catalog, Environment, PiecesError, model_file};
use crate::rom::Rom;
use crate::vfs::{Vfs, VfsError};

/// Errors from reading or placing a track.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TrackError {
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
    #[error("{path}: {source}")]
    Hzc {
        path: String,
        #[source]
        source: HzcError,
    },
    #[error(transparent)]
    Pieces(#[from] PiecesError),
    #[error("the start: {0}")]
    Drop(#[from] TooManyCells),
    #[error("{path}: {at}: {reason}")]
    Schema {
        path: String,
        at: String,
        reason: String,
    },
    #[error("{path}: more than {limit} {what}")]
    Limit {
        path: String,
        what: &'static str,
        limit: usize,
    },
    #[error("{path}: piece {piece} (row {row}): {reason}")]
    Placement {
        path: String,
        piece: usize,
        row: usize,
        reason: String,
    },
    #[error("overlay 2: {0}")]
    Overlay(String),
    #[error("no script {name} (tried {tried})")]
    NotFound { name: String, tried: String },
    #[error("{0}")]
    Math(String),
}

/// Parses and evaluates a chunk.
pub fn evaluate_chunk(path: &str, bytes: &[u8]) -> Result<Evaluated, TrackError> {
    let err = |source| TrackError::Lua {
        path: path.to_owned(),
        source,
    };
    let chunk = lua::Chunk::parse(bytes).map_err(err)?;
    lua::evaluate(&chunk).map_err(err)
}

/// `ScriptFile::load`'s lookup (§1.1): the first of [`script_candidates`] the VFS has.
pub fn resolve_script(vfs: &Vfs<'_>, name: &str) -> Option<String> {
    script_candidates(name)
        .into_iter()
        .find(|p| vfs.find(p).is_some())
}

pub(crate) fn read(vfs: &Vfs<'_>, path: &str) -> Result<Vec<u8>, TrackError> {
    vfs.read_path(path)
        .map(|b| b.into_owned())
        .map_err(|source| TrackError::Vfs {
            path: path.to_owned(),
            source,
        })
}

/// Whether the VFS has `graphics/<name>.nsbmd` (the game's `modelExists`; the ROM has no `.pvs` files).
pub fn vfs_model_exists<'v>(vfs: &'v Vfs<'_>) -> impl Fn(&str) -> bool + 'v {
    move |name: &str| vfs.find(&model_file(name)).is_some()
}

/// The collision mesh of a part of the start: one of the game's, or of a block of one's own.
pub(crate) fn read_collision(
    vfs: &Vfs<'_>,
    placement: &Placement,
    body: &CollisionBody,
) -> Result<Hzc, TrackError> {
    let path = match placement.shape_source(&body.collision_name) {
        ShapeSource::Own(shape) => return Ok(shape.mesh().clone()),
        ShapeSource::Game(path) => path,
    };
    let bytes = read(vfs, &path)?;
    Hzc::parse(&bytes).map_err(|source| TrackError::Hzc { path, source })
}

/// The start of a track (§5.3-§5.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    /// The respawn point and direction before the drop.
    pub point: StartPoint,
    /// The start piece's collision shapes (piece, then pillars).
    pub bodies: Vec<CollisionBody>,
    /// The drop onto the start piece's collision and the ground plane.
    pub drop: Drop,
    /// The start matrix at the dropped point: every car's **world** matrix at the start (fx32 raw). Row 0 = up ×
    /// forward, which points to the car's **left**, row 1 up, row 2 forward, row 3 the position.
    pub matrix: Mtx43,
    /// The default start camera (`Chase1Camera` at rest), `None` if its arithmetic fails.
    pub camera: Option<CameraPose>,
}

/// A loaded track: a built-in one, or the placed part of a [`crate::custom::CustomTrack`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub source: TrackSource,
    /// The VFS path the chunk came from; for a custom track its [`CustomSource::name`].
    pub path: String,
    pub table: TrackTable,
    pub placement: Placement,
    /// `None` when the track has no start piece.
    pub start: Option<Start>,
    pub medals: Medals,
}

impl Track {
    /// Every model **of the game** that the track's pieces and pillars use (full and existing low models), sorted, deduplicated. The looks of
    /// one's own are [`Placement::own_look`]'s.
    pub fn models(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for p in &self.placement.pieces {
            let models = std::iter::once(&p.model).chain(&p.low_model);
            v.extend(models.filter(|m| !wear::is_own_look(m)).cloned());
            for pl in &p.pillars {
                v.push(pl.model.clone());
                v.extend(pl.low_model.clone());
            }
        }
        v.sort_by_key(|s| s.to_ascii_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }

    /// Every `.hzc` **of the game** that the pieces and pillars load (`_dup` names stripped), sorted, deduplicated. Those of one's own are in the
    /// placement ([`Placement::shape_source`]).
    pub fn collision_files(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .placement
            .pieces
            .iter()
            .flat_map(|p| {
                p.collision_name
                    .iter()
                    .chain(p.pillars.iter().flat_map(|pl| pl.collision_name.iter()))
            })
            .filter_map(|n| match self.placement.shape_source(n) {
                ShapeSource::Game(path) => Some(path),
                ShapeSource::Own(_) => None,
            })
            .collect();
        v.sort_by_key(|s| s.to_ascii_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }
}

/// What every track needs besides its own chunk, read once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackLibrary {
    pub catalog: Catalog,
    pub code: TrackCode,
    /// `config/tracks` entries by environment and time of day (`[env][tod]`).
    pub presets: [[ScenePreset; 3]; 3],
    /// `config/cameras` `Chase1Camera` parameters by environment.
    pub chase1: [Chase1Params; 3],
    pub progression: Progression,
}

impl TrackLibrary {
    /// Reads the catalog, overlay 2's constants and the config chunks from the ROM.
    pub fn from_rom(rom: &Rom<'_>, vfs: &Vfs<'_>) -> Result<Self, TrackError> {
        let catalog = Catalog::from_rom(rom, vfs)?;
        let code = TrackCode::from_rom(rom)?;
        Self::from_parts(
            catalog,
            code,
            &read(vfs, TRACKS_CONFIG_PATH)?,
            &read(vfs, CAMERAS_PATH)?,
            &read(vfs, PLATFORM_PROGRESSION_PATH)?,
            &read(vfs, PUZZLE_PROGRESSION_PATH)?,
        )
    }

    /// Builds the library from its parts (chunk bytes of `config/tracks`, `config/cameras`,
    /// `config/PlatformProgression`, `config/PuzzleProgression`).
    pub fn from_parts(
        catalog: Catalog,
        code: TrackCode,
        tracks_config: &[u8],
        cameras: &[u8],
        platform_progression: &[u8],
        puzzle_progression: &[u8],
    ) -> Result<Self, TrackError> {
        let tc = evaluate_chunk(TRACKS_CONFIG_PATH, tracks_config)?;
        let mut presets = [[ScenePreset::default(); 3]; 3];
        for e in Environment::ALL {
            for t in TimeOfDay::ALL {
                presets[e.index()][usize::from(t.index())] = read_preset(&tc, e, t)?;
            }
        }
        let cam = evaluate_chunk(CAMERAS_PATH, cameras)?;
        let mut chase1 = [Chase1Params::default(); 3];
        for e in Environment::ALL {
            chase1[e.index()] = read_chase1_params(&cam, e)?;
        }
        let progression = Progression::read(
            &evaluate_chunk(PLATFORM_PROGRESSION_PATH, platform_progression)?,
            &evaluate_chunk(PUZZLE_PROGRESSION_PATH, puzzle_progression)?,
        )?;
        Ok(Self {
            catalog,
            code,
            presets,
            chase1,
            progression,
        })
    }

    pub fn preset(&self, env: Environment, tod: TimeOfDay) -> &ScenePreset {
        &self.presets[env.index()][usize::from(tod.index())]
    }

    pub fn chase1_params(&self, env: Environment) -> &Chase1Params {
        &self.chase1[env.index()]
    }

    /// The scene of §4 for an environment and time of day.
    pub fn scene(&self, env: Environment, tod: TimeOfDay) -> Result<Scene, TrackError> {
        Scene::new(env, tod, *self.preset(env, tod))
    }

    /// Reads and places a track chunk (§2, §3): the table and the placement only.
    pub fn place_chunk(
        &self,
        path: &str,
        chunk: &[u8],
        options: PlaceOptions,
        model_exists: &dyn Fn(&str) -> bool,
    ) -> Result<(TrackTable, Placement), TrackError> {
        let ev = evaluate_chunk(path, chunk)?;
        let table = read_track_table(&ev, path)?;
        let placement = place(
            path,
            &table,
            &self.catalog,
            &self.code,
            options,
            model_exists,
        )?;
        Ok((table, placement))
    }

    /// The start of a placement (§5.3-§5.5), with the drop onto the given meshes (one per [`start_bodies`]
    /// entry, in that order).
    pub fn start(
        &self,
        placement: &Placement,
        meshes: &dyn Fn(&CollisionBody) -> Result<Hzc, TrackError>,
    ) -> Result<Option<Start>, TrackError> {
        let Some(point) = start_point(placement, &self.catalog)? else {
            return Ok(None);
        };
        let bodies = start_bodies(placement, point.piece);
        let loaded = bodies.iter().map(meshes).collect::<Result<Vec<_>, _>>()?;
        let pairs: Vec<(Mtx43, &Hzc)> = bodies
            .iter()
            .zip(&loaded)
            .map(|(b, h)| (b.matrix, h))
            .collect();
        let drop = drop_start(point.point, &pairs)?;
        let matrix = start_matrix(drop.point, point.direction)
            .ok_or_else(|| TrackError::Math("start matrix: normalisation failed".into()))?;
        let camera = chase1_at_rest(self.chase1_params(placement.environment), &matrix);
        Ok(Some(Start {
            point,
            bodies,
            drop,
            matrix,
            camera,
        }))
    }

    /// The medals of a source (§2.5); race ghost headers are read through `ghost`, which returns the file's
    /// bytes or `None` when the file is missing.
    pub fn medals(
        &self,
        source: &TrackSource,
        table: &TrackTable,
        ghost: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Medals {
        match (source.kind, source.difficulty) {
            (TrackKind::Race, _) => {
                let t = source
                    .ghost_paths()
                    .map(|p| p.map(|path| ghost(&path).and_then(|b| ghost_finish_time(&b))))
                    .unwrap_or([None; 3]);
                Medals::Race {
                    author: table.author_time_or_zero(),
                    gold: t[2],
                    silver: t[1],
                    bronze: t[0],
                }
            }
            (TrackKind::Platform, Some(d)) => match self.progression.platform(d, source.number) {
                Some(r) => Medals::Platform {
                    gold_retries: Some(r.retries[0]),
                    silver_retries: Some(r.retries[1]),
                    bronze_retries: Some(r.retries[2]),
                },
                None => Medals::None,
            },
            (TrackKind::Puzzle, Some(d)) => match self.progression.puzzle(d, source.number) {
                Some(r) => Medals::Puzzle {
                    gold: r.times[0],
                    silver: r.times[1],
                    bronze: r.times[2],
                },
                None => Medals::None,
            },
            _ => Medals::None,
        }
    }

    /// Loads a built-in track from the VFS: script lookup, table, placement (low models where they exist),
    /// start with the collision drop, medals.
    pub fn load(
        &self,
        vfs: &Vfs<'_>,
        source: &TrackSource,
        options: PlaceOptions,
    ) -> Result<Track, TrackError> {
        let name = source.name();
        if !source.has_track_table() {
            return Err(TrackError::Schema {
                path: name,
                at: "Track".into(),
                reason: if source.as_custom().is_some() {
                    "a custom track is not among the game's files"
                } else {
                    "a puzzle layout has no Track table"
                }
                .into(),
            });
        }
        let path = resolve_script(vfs, &name).ok_or_else(|| TrackError::NotFound {
            tried: script_candidates(&name).join(", "),
            name: name.clone(),
        })?;
        let chunk = read(vfs, &path)?;
        let exists = vfs_model_exists(vfs);
        let (table, placement) = self.place_chunk(&path, &chunk, options, &exists)?;
        let start = self.start(&placement, &|b| read_collision(vfs, &placement, b))?;
        let medals = self.medals(source, &table, &|p: &str| read(vfs, p).ok());
        Ok(Track {
            source: *source,
            path,
            table,
            placement,
            start,
            medals,
        })
    }
}
