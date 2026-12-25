//! M4 reference: the game's own track code, host-built from the decompilation (see `docs/oracle.md`, "M4"), run on the
//! ROM's scripts through the game's Lua.
//!
//! [`TrackFiles`] holds the files the game code may see, gated ([`gate`](self#the-input-gate)); [`TrackGame`] is a session
//! over them (it holds the one lock around game code while it lives). A run is, in the game's order:
//!
//! 1. [`TrackGame::begin`]: `TrackScene::TrackScene` (`config/tracks`) and `trackSceneLoad` (sky, lights, ground plane,
//!    piece catalog, surroundings);
//! 2. [`TrackGame::load_race`]: `raceTrackLoad`; or [`TrackGame::load_editor`]: `trackLoaderLoadTrack`,
//!    `editorGridAddPieces`, `raceTrackSetPieces` (puzzles and prebuilds, which `raceTrackLoad` does not load);
//! 3. [`TrackGame::restart`]: `RaceState::restart(TRUE)`: finish lines, checkpoints, the start piece's collision, the
//!    respawn point and its drop.
//!
//! Custom tracks (M8, see `docs/oracle.md`, "M8"): [`TrackGame::pack_script`] and [`TrackGame::pack_pieces`] are
//! `trackLoaderPack`, [`TrackGame::unpack`] is `trackLoaderUnpack`; [`TrackGame::load_custom`] is `raceTrackLoad` of a saved track
//! (difficulty 6) and [`TrackGame::load_custom_editor`] the editor's way, on which [`TrackGame::check_track`] runs the game's check.
//!
//! # The input gate
//!
//! See `gate.rs`. A file that fails is registered by name only and listed in [`TrackFiles::refused`]. A call that would open a
//! script that is missing, failed, or was given without contents returns [`OracleError::TracksRejected`] before any game
//! code runs: the game takes such a script's globals without a check. A collision mesh that is missing or failed ends the
//! run in [`OracleError::TracksFault`] (the game's loader handles it). Guards in the glue stop a run the same way where only
//! the game's own state can tell (a covered cell outside the grid; `pieces[255]`, the out-of-range read of
//! `raceTrackFindNeighboursOfKind`, when the DS word it reads could be a piece's address).
//!
//! Without the decompilation at build time every call returns [`OracleError::NotBuilt`].

pub(crate) mod gate;

use std::collections::{BTreeMap, BTreeSet};

use crate::error::OracleError;
pub use crate::track_info::GameTrackInfo;

/// `RaceSetup::difficulty` of a custom track.
pub const CUSTOM: i32 = 6;

/// Bytes of the ROM's `FX_SinCosTable_`: 4096 pairs of `s16`.
pub const SIN_COS_TABLE_BYTES: usize = 4096 * 4;

/// The environments' short names, as in the scripts' paths.
const ENV_SHORT: [&str; 3] = ["sta", "des", "ral"];
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
const DIFFICULTIES: [&str; 6] = ["practice", "easy", "medium", "hard", "extreme", "bonus"];

fn rejected(why: impl Into<String>) -> OracleError {
    OracleError::TracksRejected(why.into())
}

/// Lower case, `/` separators: the key the gate files a path under (the glue itself uses the game's `normalizePath`).
fn key(path: &str) -> String {
    path.to_ascii_lowercase().replace('\\', "/")
}

/// The files of a VFS as the game code may see them.
#[derive(Debug)]
pub struct TrackFiles {
    /// Path and contents; `None`: only that the file exists.
    #[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
    files: Vec<(String, Option<Vec<u8>>)>,
    #[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
    names: BTreeSet<String>,
    /// Those the game code may read, by key: given with contents that passed the gate.
    #[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
    readable: BTreeSet<String>,
    #[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
    sine: Vec<i16>,
    tables: BTreeMap<String, gate::TableSummary>,
    catalogs: [Option<BTreeSet<i32>>; 3],
    refused: Vec<(String, String)>,
}

impl TrackFiles {
    /// Gates `files` (every path of the VFS; contents for those the game code should read) and the ROM's sine table (as
    /// stored: little-endian `s16` pairs). Contents of files no part of this oracle reads are dropped to their name. Two paths
    /// that are the same to the game (case, `/` or `\`) are an error.
    pub fn new(
        files: Vec<(String, Option<Vec<u8>>)>,
        sin_cos_table: &[u8],
    ) -> Result<Self, OracleError> {
        if sin_cos_table.len() != SIN_COS_TABLE_BYTES {
            return Err(rejected(format!(
                "the sine table is {} bytes, not {SIN_COS_TABLE_BYTES}",
                sin_cos_table.len()
            )));
        }
        let mut me = Self {
            names: files.iter().map(|(p, _)| key(p)).collect(),
            readable: BTreeSet::new(),
            files: Vec::with_capacity(files.len()),
            sine: sin_cos_table
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b))
                .collect(),
            tables: BTreeMap::new(),
            catalogs: [None, None, None],
            refused: Vec::new(),
        };
        if me.names.len() != files.len() {
            return Err(rejected("two files with one path"));
        }
        // PieceData is checked against its layout, so the layouts go first.
        let (layouts, rest): (Vec<_>, Vec<_>) = files
            .into_iter()
            .partition(|(p, _)| key(p).ends_with("/trackpiecelayout.luac"));
        for (path, data) in layouts.into_iter().chain(rest) {
            let data = match data {
                None => None,
                Some(bytes) => match me.check(&key(&path), &bytes) {
                    Ok(true) => {
                        me.readable.insert(key(&path));
                        Some(bytes)
                    }
                    Ok(false) => None,
                    Err(GateError::NotBuilt) => return Err(OracleError::NotBuilt),
                    Err(GateError::Refused(why)) => {
                        me.refused.push((path.clone(), why));
                        None
                    }
                },
            };
            me.files.push((path, data));
        }
        Ok(me)
    }

    /// Whether the game code may read the file: `Ok(false)` when nothing here reads such a file.
    fn check(&mut self, path: &str, bytes: &[u8]) -> Result<bool, GateError> {
        if i32::try_from(bytes.len()).is_err() {
            return Err(GateError::Refused("2 GiB or more".into()));
        }
        if path.ends_with(".hzc") {
            gate::mesh(bytes)?;
            return Ok(true);
        }
        if path.starts_with("ghosts/") && path.ends_with(".bin") {
            gate::ghost(bytes)?;
            return Ok(true);
        }
        if !(path.ends_with(".luac") || path.ends_with(".dcsc")) {
            return Ok(false);
        }
        let g = match crate::lua::game_run(bytes) {
            Ok(g) => g,
            Err(OracleError::NotBuilt) => return Err(GateError::NotBuilt),
            Err(e) => return Err(GateError::Refused(e.to_string())),
        };
        let screen = |file: &str| {
            ENV_SHORT
                .iter()
                .position(|e| path == format!("scripts/screens/{e}/{file}.luac"))
        };
        if let Some(e) = screen("trackpiecelayout") {
            self.catalogs[e] = Some(gate::layout(&g)?);
            return Ok(true);
        }
        if let Some(e) = screen("piecedata") {
            let ids = self.catalogs[e]
                .as_ref()
                .ok_or_else(|| GateError::Refused("its layout was refused or is missing".into()))?;
            gate::piece_data(&g, ids)?;
            return Ok(true);
        }
        if path.starts_with("scenes/puz/") && path.ends_with("-layout.dcsc") {
            gate::puzzle_layout(&g)?;
            return Ok(true);
        }
        match path {
            "scripts/config/tracks.luac" => gate::tracks_config(&g)?,
            "scripts/config/platformprogression.luac" => {
                gate::progression(&g, "PlatformProgression", 2, 9, 15)?;
            }
            "scripts/config/raceprogression.luac" => {
                gate::progression(&g, "RaceProgression", 3, 7, 90)?;
            }
            "scripts/config/puzzleprogression.luac" => {
                gate::progression(&g, "PuzzleProgression", 2, 9, 15)?;
            }
            _ => {
                if g.global(b"Track").is_none() {
                    return Ok(false);
                }
                let summary = gate::track(&g)?;
                self.tables.insert(path.to_owned(), summary);
            }
        }
        Ok(true)
    }

    /// Files the gate refused, with the reason.
    pub fn refused(&self) -> &[(String, String)] {
        &self.refused
    }

    /// How many `Track` tables passed the gate.
    pub fn track_tables(&self) -> usize {
        self.tables.len()
    }

    /// The gated table of a script name.
    #[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
    fn table(&self, name: &str) -> Result<&gate::TableSummary, OracleError> {
        let path = self.script(name)?;
        self.tables
            .get(&path)
            .ok_or_else(|| rejected(format!("{path}: not a Track table")))
    }

    /// The path `ScriptFile::load` opens for a script name (its order of candidates), if the game code may read it: the file
    /// exists, was given with contents, and passed the gate.
    #[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
    fn script(&self, name: &str) -> Result<String, OracleError> {
        let path = [
            format!("scripts/{name}.lua"),
            format!("scripts/{name}.luac"),
            format!("scenes/{name}.dcs"),
            format!("scenes/{name}.dcsc"),
        ]
        .into_iter()
        .map(|p| key(&p))
        .find(|p| self.names.contains(p))
        .ok_or_else(|| rejected(format!("no script {name}")))?;
        self.may_read(&path)?;
        Ok(path)
    }

    /// Refuses a file the glue would withhold, with the gate's reason if it has one.
    #[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
    fn may_read(&self, path: &str) -> Result<(), OracleError> {
        if self.readable.contains(path) {
            return Ok(());
        }
        let why = self.refused.iter().find(|(p, _)| key(p) == path).map_or(
            "given without contents, or not a file this oracle reads",
            |(_, why)| why,
        );
        Err(rejected(format!("{path}: {why}")))
    }
}

/// The scripts a run opens before its track: `TrackScene`'s constructor, `loadLayout`, `loadPieceData`.
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
fn scene_scripts(environment: usize) -> [String; 3] {
    let e = ENV_SHORT[environment];
    [
        "config/tracks".to_owned(),
        format!("screens/{e}/TrackPieceLayout"),
        format!("screens/{e}/PieceData"),
    ]
}

/// The scripts the `Progression` constructor opens (the glue leaves the shops' out).
#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
const PROGRESSION_SCRIPTS: [&str; 3] = [
    "config/PlatformProgression",
    "config/RaceProgression",
    "config/PuzzleProgression",
];

enum GateError {
    NotBuilt,
    Refused(String),
}

impl From<String> for GateError {
    fn from(why: String) -> Self {
        Self::Refused(why)
    }
}

/// What `RaceSetup` is set to for a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    /// 1 race, 3 Quick Race, 8 platform; 7 puzzle, 6 editor.
    pub mode: i32,
    /// 0..5, or [`CUSTOM`].
    pub difficulty: i32,
    pub track_number: i32,
    /// 0 Stadium, 1 Desert, 2 Rally.
    pub environment: i32,
    /// 0 rise, 1 day, 2 set.
    pub time_of_day: i32,
    /// What `application->random.next()` gives (modes 1 and 8 take it modulo 3 as the balloon variant).
    pub random: i32,
}

#[cfg_attr(not(tmds_oracle_game), allow(dead_code))]
impl Setup {
    fn check(&self) -> Result<(), OracleError> {
        let ok = [1, 3, 6, 7, 8].contains(&self.mode)
            && (0..=CUSTOM).contains(&self.difficulty)
            && (0..=9999).contains(&self.track_number)
            && (0..=2).contains(&self.environment)
            && (0..=2).contains(&self.time_of_day)
            // The game takes the value as u32 before the modulo.
            && self.random >= 0;
        if ok {
            Ok(())
        } else {
            Err(rejected(format!("race setup {self:?}")))
        }
    }

    /// The name `raceTrackLoad` makes, for the gate only.
    fn race_name(&self) -> Result<String, OracleError> {
        let d = DIFFICULTIES
            .get(self.difficulty as usize)
            .ok_or_else(|| rejected("a custom track has no script"))?;
        Ok(if self.mode == 8 {
            format!("pla/{d}/{}", self.track_number)
        } else {
            let e = ENV_SHORT[self.environment as usize];
            format!("{e}/{d}/{}", self.track_number)
        })
    }
}

/// A piece as the loader makes it, in the loader's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameRow {
    pub id: i32,
    pub rotation: i32,
    pub position: [i32; 3],
}

/// A piece of the race's track, or one of its pillar parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GamePiece {
    pub id: i32,
    pub shape_id: i32,
    pub dup_index: i32,
    /// 0xFF for none.
    pub checkpoint_number: i32,
    pub position: [i32; 3],
    pub grid_pos: [i32; 3],
    pub rotation: i32,
    pub raised: bool,
    pub fixed: bool,
    /// The model's matrix, rows 0..2 the basis, row 3 the translation.
    pub matrix: [[i32; 3]; 4],
    /// `modelPath`, as the game builds it.
    pub model: String,
    /// `lowModelPath` and its model's matrix, when `modelExists` found it.
    pub low_model: Option<(String, [[i32; 3]; 4])>,
    /// `dupCollisionName`, as its `NameId` holds it (lower case, `\`).
    pub collision_name: Option<String>,
    /// The pillar parts in slot order (always empty for a part).
    pub pillars: Vec<GamePiece>,
}

/// The race's track after a load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GameState {
    pub piece_count: i32,
    /// `TrackInfo`: laps, environment, time of day, author time, and the gold/silver/bronze `setAuthorTime` derives.
    pub info_lap_count: i32,
    pub info_environment: i32,
    pub info_time_of_day: i32,
    pub info_author_time: i32,
    pub info_medals: [i32; 3],
    pub info_has_author_name: bool,
    /// `RaceTrack::lapCount` and `multilap` (set by `raceTrackLoad` only).
    pub lap_count: i32,
    pub multilap: bool,
    /// `raceTrackGetStart`'s index, -1 for none.
    pub start_piece: i32,
    pub starts: i32,
    pub finishes: i32,
    pub checkpoint_count: i32,
    /// Whether `trackSceneSetStartModel` got the start piece's model.
    pub start_model_is_start_piece: bool,
    /// Reads of `pieces[255]` (empty cells in the neighbour search), and those the glue had to refuse.
    pub phantom_reads: i32,
    pub phantom_refused: i32,
    pub laps_left: i32,
}

/// A trigger as `raceTrackMakeFinishLine` / `raceTrackMakeCheckpoints` make it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameTrigger {
    pub name: String,
    pub checkpoint: bool,
    /// The checkpoint's piece (`part.pieceIndex`); `None` for a finish line, whose trigger keeps none.
    pub piece: Option<i32>,
    pub matrix: [[i32; 3]; 4],
}

/// The start after `RaceState::restart(TRUE)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameStart {
    pub respawn_position: [i32; 3],
    pub respawn_direction: [i32; 3],
    pub respawn_checkpoint: i32,
    /// `TrackScene::startMatrix`.
    pub matrix: [[i32; 3]; 4],
    /// Shapes in the collision world: the ground plane, the start piece, its pillars.
    pub shapes: i32,
}

/// The shape a drop hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameSurface {
    Ground,
    StartPiece,
    Pillar(i32),
}

/// `hits[0]` of the game's `castSegment` for the start's drop segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameHit {
    pub on: GameSurface,
    pub distance: i32,
    pub point: [i32; 3],
    pub normal: [i32; 3],
    pub surface: i32,
    /// How many shapes the segment hit.
    pub hits: i32,
    /// The triangle of the shape's mesh, in file order; `None` for the ground plane.
    pub triangle: Option<usize>,
}

/// A light as `setLight` last got it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GameLight {
    pub direction: [i32; 3],
    pub color: [i32; 4],
    /// How often it was set.
    pub sets: i32,
}

/// The scene after `trackSceneLoad` (and any `trackSceneUpdate`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameScene {
    pub fog_color: [i32; 4],
    /// Ambient, diffuse, specular.
    pub material0: [[i32; 4]; 3],
    pub ground_color: [i32; 4],
    pub material1: [[i32; 4]; 3],
    pub sky_spin_speed: i32,
    pub sky_angle: i32,
    pub balloon_variant: i32,
    pub random_calls: i32,
    pub sky_model: String,
    pub sky_draw_order: i32,
    pub sky_scale: [i32; 3],
    pub sky_matrix: [[i32; 3]; 4],
    pub ground_model: String,
    pub ground_draw_order: i32,
    pub lights: [GameLight; 4],
    /// `setMaterialColors`: light mask and (ambient, diffuse, specular) per slot.
    pub slots: [(i32, [[i32; 4]; 3]); 2],
    /// `setFog`: on, colour, slope, offset.
    pub fog: (i32, [i32; 4], i32, i32),
    /// The four surroundings: model, draw order, matrix.
    pub surroundings: Vec<(String, i32, [[i32; 3]; 4])>,
    pub far_clip: i32,
    pub near_clip: i32,
    /// The collision ground plane: normal and surface.
    pub ground_plane: ([i32; 3], i32),
    /// Every model `loadModel` was asked for, in order; and `keepModel`.
    pub loaded: Vec<String>,
    pub kept: Vec<String>,
}

/// A challenge's progression row as the game's getters give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameTargets {
    /// Gold, silver and bronze medals required to unlock.
    pub required: [i32; 3],
    /// Gold, silver, bronze targets: retries (platform) or raw fx32 seconds (puzzle).
    pub targets: [i32; 3],
}

/// A ghost file as `CarRecording::loadFile` reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameGhost {
    pub finish_time: u32,
    pub lap_count: u32,
    pub checkpoint_count: u32,
    pub data_size: u32,
}

#[cfg(tmds_oracle_game)]
pub use session::TrackGame;
#[cfg(not(tmds_oracle_game))]
pub use stub::TrackGame;

/// `TrackInfo::setAuthorTime` (custom tracks): gold, silver, bronze.
pub fn game_custom_medal_times(author: i32) -> Result<[i32; 3], OracleError> {
    #[cfg(tmds_oracle_game)]
    {
        let _g = crate::lock::game();
        Ok(crate::ffi::tracks_author_time(author))
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = author;
        Err(OracleError::NotBuilt)
    }
}

/// `HudTimer::updateDigits`: minutes, seconds, hundredths as two digits each. Fails if a cell is not a digit's.
pub fn game_hud_digits(seconds: i32) -> Result<[i32; 6], OracleError> {
    #[cfg(tmds_oracle_game)]
    {
        let c = {
            let _g = crate::lock::game();
            crate::ffi::tracks_hud_digits(seconds)
        };
        // Cells 15.. are the digits; 25 the separators.
        let d = [c[0], c[1], c[3], c[4], c[6], c[7]].map(|v| v - 15);
        if c[2] != 25 || c[5] != 25 || d.iter().any(|v| !(0..=9).contains(v)) {
            return Err(OracleError::TracksFault(format!("HUD cells {c:?}")));
        }
        Ok(d)
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = seconds;
        Err(OracleError::NotBuilt)
    }
}

/// `RaceResultScreen::getRaceMedal` of a built-in race: 4 author, 3 gold, 2 silver, 1 bronze, 0 none. `ghosts` are the
/// finish times of ghosts 0, 1, 2 (bronze, silver, gold).
pub fn game_race_medal(author: i32, ghosts: [u32; 3], race_time: i32) -> Result<i32, OracleError> {
    #[cfg(tmds_oracle_game)]
    {
        let _g = crate::lock::game();
        crate::ffi::tracks_race_medal(author, ghosts, race_time).map_err(OracleError::TracksFault)
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = (author, ghosts, race_time);
        Err(OracleError::NotBuilt)
    }
}

/// What `TrackCheckScreen::enter` found, after `TrackEditor::checkTrack`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameCheck {
    /// Its `result`: 1 nothing missing, 2 no start, 3 more than one, 4 no finish, 5 a multilap start and a finish, 6 no checkpoint.
    pub result: i32,
    /// It goes on to the full test drive.
    pub valid: bool,
    /// `TrackInfo::lapCount` afterwards.
    pub laps: i32,
}

/// One step in the game's track editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorStep {
    /// `TrackEditor::placeNewPiece`: id, rotation, cell.
    Place([u8; 5]),
    /// `TrackEditor::commitMove` of the block in a slot (1..=126): its rotation and cell from now on.
    Move(usize, [u8; 4]),
    /// `editorGridRemovePiece` of the block in a slot.
    Remove(usize),
    Undo,
    Redo,
    /// `editorGridClear`, as `TrackEditor::restart` calls it.
    Clear,
}

/// The game's `EditorGrid`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameEditor {
    /// Its 127 slots, of which it leaves the first one empty: id, rotation, cell.
    pub slots: Vec<Option<[u8; 5]>>,
    /// The slot in each cell, 0 for none: `[y * 400 + x * 20 + z]`.
    pub grid: Vec<u8>,
    /// `editorGridIsFull` with everything unlocked.
    pub full: bool,
}

/// A slot of the editor's bar in a puzzle (`EditorFolder`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameStock {
    pub slot: usize,
    pub id: i32,
    /// How many are left.
    pub stock: i32,
}

/// `trackLoaderUnpackInfo` on any bytes, at least a header's 52.
pub fn game_unpack_info(bytes: &[u8]) -> Result<GameTrackInfo, OracleError> {
    let bytes = bytes
        .first_chunk::<{ crate::saves::HEADER_BYTES }>()
        .ok_or_else(|| rejected("fewer bytes than a header"))?;
    #[cfg(tmds_oracle_game)]
    {
        let _g = crate::lock::game();
        crate::ffi::tracks_unpack_info(bytes).map_err(OracleError::TracksFault)
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = bytes;
        Err(OracleError::NotBuilt)
    }
}

/// `RaceResultScreen::getRaceMedal` or `getPlatformMedal` on a custom track with this packed header, for a time or a number of
/// retries (as the race counts them, so any number from 0): 4 author, 3 gold, 2 silver, 1 bronze, 0 none.
pub fn game_custom_medal(packed: &[u8], platform: bool, value: i32) -> Result<i32, OracleError> {
    let header = packed
        .get(..crate::saves::HEADER_BYTES)
        .ok_or_else(|| rejected("fewer bytes than a header"))?;
    if platform && value < 0 {
        return Err(rejected(format!("{value} retries")));
    }
    #[cfg(tmds_oracle_game)]
    {
        let _g = crate::lock::game();
        crate::ffi::tracks_packed(header)
            .and_then(|()| crate::ffi::tracks_custom_medal(platform, value))
            .map_err(OracleError::TracksFault)
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = header;
        Err(OracleError::NotBuilt)
    }
}

/// `CollisionMesh::createGrid` and with it `buildGrid`: the grid the game makes of a mesh without one.
///
/// Refused: a corner that does not exist, a dimension of 0 or above 64, a mesh of 2^28 raw or more, and one that is not flat along an axis but
/// thinner than 51 raw: its margin is rounded to nothing there, and the game would write behind the last cell. `links`: how many the caller
/// expects; more than 65 534 would not fit into the game's 16 bits.
pub fn game_build_grid(
    vertices: &[[i32; 3]],
    triangles: &[[u16; 3]],
    dims: [u32; 3],
    links: usize,
) -> Result<crate::m3::hzc::GameGrid, OracleError> {
    let no = |why: &str| Err(rejected(format!("a mesh for buildGrid: {why}")));
    if vertices.is_empty() || triangles.is_empty() || triangles.len() > 0xFFFF {
        return no("its counts");
    }
    if triangles
        .iter()
        .flatten()
        .any(|&c| usize::from(c) >= vertices.len())
    {
        return no("a corner that does not exist");
    }
    if dims.iter().any(|d| !(1..=64).contains(d)) || links >= 0xFFFF {
        return no("its cells or links");
    }
    for k in 0..3 {
        let along = || vertices.iter().map(|v| i64::from(v[k]));
        let (low, high) = (along().min().unwrap_or(0), along().max().unwrap_or(0));
        if low <= -(1 << 28) || high >= 1 << 28 || (1..51).contains(&(high - low)) {
            return no("too thin or too large");
        }
    }
    #[cfg(tmds_oracle_game)]
    {
        let _g = crate::lock::game();
        let (cells, [min, size], links) = crate::ffi::tracks_build_grid(vertices, triangles, dims)
            .map_err(OracleError::TracksFault)?;
        Ok(crate::m3::hzc::GameGrid {
            cells,
            dims,
            min,
            size,
            links,
        })
    }
    #[cfg(not(tmds_oracle_game))]
    Err(OracleError::NotBuilt)
}

/// The mode of the DS's divider (`DIVCNT` bits 0..1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DivMode {
    Div32By32,
    Div64By32,
    Div64By64,
}

/// The glue's stand-in for the divider unit, on its own: the 64-bit quotient and the remainder's low word.
pub fn divider_unit(mode: DivMode, numer: i64, denom: i64) -> Result<(i64, i32), OracleError> {
    #[cfg(tmds_oracle_game)]
    {
        let _g = crate::lock::game();
        Ok(crate::ffi::tracks_divide(mode as i32, numer, denom))
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = (mode, numer, denom);
        Err(OracleError::NotBuilt)
    }
}

/// The glue's stand-in for the square-root unit in 64-bit mode.
pub fn sqrt_unit(param: u64) -> Result<u32, OracleError> {
    #[cfg(tmds_oracle_game)]
    {
        let _g = crate::lock::game();
        Ok(crate::ffi::tracks_sqrt(param))
    }
    #[cfg(not(tmds_oracle_game))]
    {
        let _ = param;
        Err(OracleError::NotBuilt)
    }
}

#[cfg(not(tmds_oracle_game))]
mod stub {
    use super::*;
    use std::convert::Infallible;
    use std::marker::PhantomData;

    /// Not built: [`TrackGame::open`] always fails, so no value exists and the other methods cannot be reached.
    #[derive(Debug)]
    pub struct TrackGame<'a> {
        never: Infallible,
        _files: PhantomData<&'a TrackFiles>,
    }

    impl<'a> TrackGame<'a> {
        pub fn open(_: &'a TrackFiles) -> Result<Self, OracleError> {
            Err(OracleError::NotBuilt)
        }
        pub fn read_track_info(
            &mut self,
            _: &str,
        ) -> Result<(i32, i32, Option<i32>, i32), OracleError> {
            match self.never {}
        }
        pub fn begin(&mut self, _: Setup) -> Result<(), OracleError> {
            match self.never {}
        }
        pub fn loader_rows(&mut self, _: &str) -> Result<Vec<GameRow>, OracleError> {
            match self.never {}
        }
        pub fn load_race(&mut self) -> Result<(), OracleError> {
            match self.never {}
        }
        pub fn load_editor(&mut self, _: &str) -> Result<(), OracleError> {
            match self.never {}
        }
        pub fn pack_script(
            &mut self,
            _: &str,
            _: &GameTrackInfo,
            _: bool,
        ) -> Result<(Vec<u8>, GameTrackInfo), OracleError> {
            match self.never {}
        }
        pub fn pack_pieces(
            &mut self,
            _: &[[u8; 5]],
            _: &GameTrackInfo,
            _: bool,
        ) -> Result<(Vec<u8>, GameTrackInfo), OracleError> {
            match self.never {}
        }
        pub fn unpack(&mut self, _: &[u8]) -> Result<(GameTrackInfo, Vec<GameRow>), OracleError> {
            match self.never {}
        }
        pub fn load_custom(&mut self, _: &[u8]) -> Result<(), OracleError> {
            match self.never {}
        }
        pub fn load_custom_editor(&mut self, _: &[u8]) -> Result<(), OracleError> {
            match self.never {}
        }
        pub fn check_track(&mut self) -> Result<GameCheck, OracleError> {
            match self.never {}
        }
        pub fn open_editor(&mut self, _: &[u8]) -> Result<(), OracleError> {
            match self.never {}
        }
        pub fn open_puzzle(&mut self) -> Result<(), OracleError> {
            match self.never {}
        }
        pub fn stock(&mut self) -> Result<Vec<GameStock>, OracleError> {
            match self.never {}
        }
        pub fn drive(&mut self) -> Result<(), OracleError> {
            match self.never {}
        }
        pub fn edit(&mut self, _: EditorStep) -> Result<bool, OracleError> {
            match self.never {}
        }
        pub fn editor(&mut self) -> Result<GameEditor, OracleError> {
            match self.never {}
        }
        pub fn top_row(&mut self, _: u8) -> Result<i32, OracleError> {
            match self.never {}
        }
        pub fn restart(&mut self) -> Result<(), OracleError> {
            match self.never {}
        }
        pub fn state(&self) -> Result<GameState, OracleError> {
            match self.never {}
        }
        pub fn pieces(&self) -> Result<Vec<GamePiece>, OracleError> {
            match self.never {}
        }
        pub fn grid(&self) -> Result<Vec<u8>, OracleError> {
            match self.never {}
        }
        pub fn triggers(&self) -> Result<Vec<GameTrigger>, OracleError> {
            match self.never {}
        }
        pub fn start(&self) -> Result<GameStart, OracleError> {
            match self.never {}
        }
        pub fn drop_from(&self, _: [i32; 3]) -> Result<Option<GameHit>, OracleError> {
            match self.never {}
        }
        pub fn turn_start(&mut self, _: [[i32; 3]; 4]) -> Result<(), OracleError> {
            match self.never {}
        }
        pub fn walk_steps(&self) -> [i32; 8] {
            match self.never {}
        }
        pub fn update_scene(&mut self, _: [[i32; 3]; 4]) -> Result<(), OracleError> {
            match self.never {}
        }
        pub fn scene(&self) -> Result<GameScene, OracleError> {
            match self.never {}
        }
        pub fn medal_targets(
            &mut self,
            _: i32,
            _: i32,
            _: i32,
        ) -> Result<GameTargets, OracleError> {
            match self.never {}
        }
        pub fn ghost(&mut self, _: &str) -> Result<Option<GameGhost>, OracleError> {
            match self.never {}
        }
    }
}

#[cfg(tmds_oracle_game)]
mod session {
    use super::*;
    use crate::ffi;
    use std::ffi::CString;
    use std::marker::PhantomData;
    use std::sync::MutexGuard;

    /// Where a run stands: the glue's functions are called in this order only.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Stage {
        Idle,
        Begun,
        Loaded,
        Restarted,
        /// The editor's grid alone: the race's track knows nothing of its pieces.
        Editing,
    }

    /// A session with the game code over a set of files. Holds the lock; dropping it frees everything the game made.
    pub struct TrackGame<'a> {
        files: &'a TrackFiles,
        setup: Option<Setup>,
        stage: Stage,
        _bytes: PhantomData<&'a [u8]>,
        _guard: MutexGuard<'static, ()>,
    }

    fn fault(code: Result<(), String>) -> Result<(), OracleError> {
        code.map_err(OracleError::TracksFault)
    }

    fn rows(m: [i32; 12]) -> [[i32; 3]; 4] {
        std::array::from_fn(|r| std::array::from_fn(|c| m[r * 3 + c]))
    }

    fn c_name(name: &str) -> Result<CString, OracleError> {
        // ScriptFile::load formats the name into 256 bytes with snprintf and then writes one byte after it.
        if name.len() > 200 {
            return Err(rejected("a script name longer than 200 bytes"));
        }
        CString::new(name).map_err(|_| rejected("a NUL in a name"))
    }

    impl<'a> TrackGame<'a> {
        /// Takes the lock and registers the files.
        pub fn open(files: &'a TrackFiles) -> Result<Self, OracleError> {
            let guard = crate::lock::game();
            ffi::tracks_files_reset();
            // From here on, Drop resets the table, so no pointer outlives the borrow of `files`.
            let me = Self {
                files,
                setup: None,
                stage: Stage::Idle,
                _bytes: PhantomData,
                _guard: guard,
            };
            ffi::tracks_set_sine(
                files
                    .sine
                    .as_slice()
                    .try_into()
                    .map_err(|_| rejected("sine table size"))?,
            );
            for (path, data) in &files.files {
                let c =
                    CString::new(path.as_str()).map_err(|_| rejected("a path with a NUL byte"))?;
                fault(ffi::tracks_file_add(&c, data.as_deref()))?;
            }
            Ok(me)
        }

        fn at(&self, stage: Stage) -> Result<(), OracleError> {
            if self.stage == stage {
                Ok(())
            } else {
                Err(rejected(format!(
                    "called at stage {:?}, needs {stage:?}",
                    self.stage
                )))
            }
        }

        /// Ends the run (also after a fault, which leaves the game's state unusable).
        fn end(&mut self) {
            ffi::tracks_end();
            self.stage = Stage::Idle;
            self.setup = None;
        }

        fn step(&mut self, r: Result<(), String>, next: Stage) -> Result<(), OracleError> {
            match r {
                Ok(()) => {
                    self.stage = next;
                    Ok(())
                }
                Err(why) => {
                    self.end();
                    Err(OracleError::TracksFault(why))
                }
            }
        }

        /// `raceSetupReadTrackInfo(name)` with its outputs preset as its caller presets them: environment (3 when the
        /// table has none), time of day (1), lap count (`None` when it has none), author time (0).
        pub fn read_track_info(
            &mut self,
            name: &str,
        ) -> Result<(i32, i32, Option<i32>, i32), OracleError> {
            self.files.table(name)?;
            self.end();
            let v = ffi::tracks_read_info(&c_name(name)?).map_err(OracleError::TracksFault)?;
            Ok((v[0], v[1], (v[2] >= 0).then_some(v[2]), v[3]))
        }

        /// The scene: `TrackScene`'s constructor and `trackSceneLoad`. Ends any run before it.
        pub fn begin(&mut self, setup: Setup) -> Result<(), OracleError> {
            setup.check()?;
            self.end();
            for script in scene_scripts(setup.environment as usize) {
                self.files.script(&script)?;
            }
            let r = ffi::tracks_begin(
                setup.mode,
                setup.difficulty,
                setup.track_number,
                setup.environment,
                setup.time_of_day,
                setup.random,
            );
            self.step(r, Stage::Begun)?;
            self.setup = Some(setup);
            Ok(())
        }

        /// What only the pair (table, catalog) can tell: the table is of the run's environment and every piece is in the
        /// catalog the game loaded (it dereferences the lookup unchecked).
        fn check_table(&self, name: &str, max_pieces: usize) -> Result<Setup, OracleError> {
            self.at(Stage::Begun)?;
            let setup = self.setup.ok_or_else(|| rejected("no race setup"))?;
            let t = self.files.table(name)?;
            if t.environment != setup.environment {
                return Err(rejected(format!(
                    "{name} is of environment {}, the run of {}",
                    t.environment, setup.environment
                )));
            }
            if t.pieces > max_pieces {
                return Err(rejected(format!("{name}: {} pieces", t.pieces)));
            }
            match t.ids.iter().find(|&&id| !ffi::tracks_catalog_has(id)) {
                Some(id) => Err(rejected(format!(
                    "{name}: piece id {id} is not in the catalog"
                ))),
                None => Ok(setup),
            }
        }

        /// `trackLoaderLoadTrack` alone: the pieces in the loader's order. The run stays at its stage.
        pub fn loader_rows(&mut self, name: &str) -> Result<Vec<GameRow>, OracleError> {
            self.check_table(name, 127)?;
            match ffi::tracks_load_rows(&c_name(name)?) {
                Ok(rows) => Ok(rows
                    .into_iter()
                    .map(|r| GameRow {
                        id: r[0],
                        rotation: r[1],
                        position: [r[2], r[3], r[4]],
                    })
                    .collect()),
                Err(why) => {
                    self.end();
                    Err(OracleError::TracksFault(why))
                }
            }
        }

        /// `raceTrackLoad` (modes 1, 3 and 8), which names the track from the race setup.
        pub fn load_race(&mut self) -> Result<(), OracleError> {
            self.at(Stage::Begun)?;
            let setup = self.setup.ok_or_else(|| rejected("no race setup"))?;
            if ![1, 3, 8].contains(&setup.mode) {
                return Err(rejected(format!(
                    "raceTrackLoad loads nothing in mode {}",
                    setup.mode
                )));
            }
            self.check_table(&setup.race_name()?, 127)?;
            let r = ffi::tracks_load(None);
            self.step(r, Stage::Loaded)
        }

        /// The editor's way (modes 6 and 7): `trackLoaderLoadTrack(name)`, `editorGridAddPieces`, `raceTrackSetPieces`.
        pub fn load_editor(&mut self, name: &str) -> Result<(), OracleError> {
            // The editor's grid has 127 slots and leaves slot 0 empty.
            let setup = self.check_table(name, 126)?;
            if ![6, 7].contains(&setup.mode) {
                return Err(rejected(format!("mode {} is not the editor's", setup.mode)));
            }
            let r = ffi::tracks_load(Some(&c_name(name)?));
            self.step(r, Stage::Loaded)
        }

        /// A call that leaves the run where it is, or ends it when the glue stopped it.
        fn kept<T>(&mut self, r: Result<T, String>) -> Result<T, OracleError> {
            r.map_err(|why| {
                self.end();
                OracleError::TracksFault(why)
            })
        }

        /// `trackLoaderPack` of a script's pieces, whose header (environment, time of day, laps, author time and the goals made of it)
        /// replaces that of `info`. `grid`: through the editor's grid, as the editor saves a track; else in the loader's order. The
        /// bytes, and the header that was packed.
        pub fn pack_script(
            &mut self,
            name: &str,
            info: &GameTrackInfo,
            grid: bool,
        ) -> Result<(Vec<u8>, GameTrackInfo), OracleError> {
            self.check_table(name, if grid { 126 } else { 127 })?;
            let r = ffi::tracks_pack(Some(&c_name(name)?), &[], grid, *info);
            self.kept(r)
        }

        /// `trackLoaderPack` of these pieces: id, rotation, cell.
        pub fn pack_pieces(
            &mut self,
            pieces: &[[u8; 5]],
            info: &GameTrackInfo,
            grid: bool,
        ) -> Result<(Vec<u8>, GameTrackInfo), OracleError> {
            self.at(Stage::Begun)?;
            if pieces.len() > if grid { 126 } else { 127 } {
                return Err(rejected(format!("{} pieces", pieces.len())));
            }
            for [id, rotation, cell @ ..] in pieces {
                if *rotation > 3 || cell.iter().any(|c| *c > 19) {
                    return Err(rejected(format!("rotation {rotation}, cell {cell:?}")));
                }
                self.has_piece((*id).into())?;
            }
            let rows: Vec<[i32; 5]> = pieces.iter().map(|p| p.map(i32::from)).collect();
            let r = ffi::tracks_pack(None, &rows, grid, *info);
            self.kept(r)
        }

        fn has_piece(&self, id: i32) -> Result<(), OracleError> {
            if ffi::tracks_catalog_has(id) {
                Ok(())
            } else {
                Err(rejected(format!("piece id {id} is not in the catalog")))
            }
        }

        /// Gives the glue a packed track the game code can take: see `gate.rs`.
        fn give_packed(&mut self, bytes: &[u8], cells: i32) -> Result<usize, OracleError> {
            self.at(Stage::Begun)?;
            let setup = self.setup.ok_or_else(|| rejected("no race setup"))?;
            let p = gate::packed(bytes).map_err(rejected)?;
            if p.environment != setup.environment {
                return Err(rejected(format!(
                    "a track of environment {}, the run of {}",
                    p.environment, setup.environment
                )));
            }
            for (id, cell) in &p.pieces {
                self.has_piece(*id)?;
                if *cell >= cells {
                    return Err(rejected(format!("a piece {id} in cell {cell}")));
                }
            }
            let r = ffi::tracks_packed(bytes);
            self.kept(r)?;
            Ok(p.pieces.len())
        }

        /// `trackLoaderUnpack` alone: the header, and the pieces in its order. Any cell 0..=63. The run stays at its stage.
        pub fn unpack(
            &mut self,
            bytes: &[u8],
        ) -> Result<(GameTrackInfo, Vec<GameRow>), OracleError> {
            self.give_packed(bytes, 64)?;
            let r = ffi::tracks_unpack();
            let (info, rows) = self.kept(r)?;
            let rows = rows.into_iter().map(|r| GameRow {
                id: r[0],
                rotation: r[1],
                position: [r[2], r[3], r[4]],
            });
            Ok((info, rows.collect()))
        }

        /// `raceTrackLoad` of a saved track: modes 1 and 8, difficulty [`CUSTOM`].
        pub fn load_custom(&mut self, bytes: &[u8]) -> Result<(), OracleError> {
            self.give_packed(bytes, 20)?;
            if !self
                .setup
                .is_some_and(|s| [1, 8].contains(&s.mode) && s.difficulty == CUSTOM)
            {
                return Err(rejected("not the setup of a custom track"));
            }
            let r = ffi::tracks_load_packed(false);
            self.step(r, Stage::Loaded)
        }

        /// `TrackEditor::loadTrack`'s way (mode 6): `trackLoaderUnpack`, `editorGridAddPieces`; then `raceTrackSetPieces`.
        pub fn load_custom_editor(&mut self, bytes: &[u8]) -> Result<(), OracleError> {
            if self.give_packed(bytes, 20)? > 126 {
                return Err(rejected("more pieces than the editor's grid has slots"));
            }
            if self.setup.is_none_or(|s| s.mode != 6) {
                return Err(rejected("not the editor's mode"));
            }
            let r = ffi::tracks_load_packed(true);
            self.step(r, Stage::Loaded)
        }

        /// `TrackEditor::checkTrack` and `TrackCheckScreen::enter`, after [`Self::load_custom_editor`].
        pub fn check_track(&mut self) -> Result<GameCheck, OracleError> {
            self.at(Stage::Loaded)?;
            let r = ffi::tracks_check();
            let (result, valid, laps) = self.kept(r)?;
            Ok(GameCheck {
                result,
                valid,
                laps,
            })
        }

        /// The editor with a packed track in it (mode 6): `trackLoaderUnpack` and `editorGridAddPieces`, for [`Self::edit`].
        pub fn open_editor(&mut self, bytes: &[u8]) -> Result<(), OracleError> {
            if self.give_packed(bytes, 20)? > 126 {
                return Err(rejected("more pieces than the editor's grid has slots"));
            }
            if self.setup.is_none_or(|s| s.mode != 6) {
                return Err(rejected("not the editor's mode"));
            }
            let r = ffi::tracks_edit_begin();
            self.step(r, Stage::Editing)
        }

        /// The editor with the race setup's puzzle in it (mode 7), its blocks locked and its stock in the bar, as `TrackEditor::enter` opens
        /// it. For [`Self::edit`].
        pub fn open_puzzle(&mut self) -> Result<(), OracleError> {
            let setup = self.setup.ok_or_else(|| rejected("no race setup"))?;
            let of = DIFFICULTIES.get(setup.difficulty as usize);
            let of = of.filter(|_| setup.mode == 7);
            let of = of.ok_or_else(|| rejected("not the setup of a puzzle"))?;
            let name = format!("puz/{of}/{}", setup.track_number);
            self.check_table(&name, 126)?;
            self.files.script(&format!("{name}-Layout"))?;
            let r = ffi::tracks_solve_begin();
            self.step(r, Stage::Editing)
        }

        /// What is left to build with, by the game's own count. After [`Self::open_puzzle`].
        pub fn stock(&mut self) -> Result<Vec<GameStock>, OracleError> {
            self.at(Stage::Editing)?;
            let r = ffi::tracks_edit_stock();
            let all = self.kept(r)?.into_iter().enumerate();
            // -1: `EditorFolder`'s constructor, so nothing is there.
            let there = all.filter(|(_, [id, _])| *id != -1);
            Ok(there
                .map(|(slot, [id, stock])| GameStock { slot, id, stock })
                .collect())
        }

        /// The editor's blocks as the race's track, as a test drive takes them (`EditorTestDrive::startTestDrive`): then [`Self::restart`].
        pub fn drive(&mut self) -> Result<(), OracleError> {
            self.at(Stage::Editing)?;
            let r = ffi::tracks_edit_drive();
            self.step(r, Stage::Loaded)
        }

        /// One step, and whether the game did it. A slot without a block is refused; one with a given block the game leaves alone.
        pub fn edit(&mut self, step: EditorStep) -> Result<bool, OracleError> {
            let (op, block, slot) = match step {
                EditorStep::Place(b) => (0, b, 0),
                EditorStep::Move(slot, [rotation, x, y, z]) => {
                    (1, [self.in_slot(slot)?, rotation, x, y, z], slot)
                }
                EditorStep::Remove(slot) => (2, [self.in_slot(slot)?, 0, 0, 0, 0], slot),
                EditorStep::Undo => (3, [0; 5], 0),
                EditorStep::Redo => (4, [0; 5], 0),
                EditorStep::Clear => (5, [0; 5], 0),
            };
            self.at(Stage::Editing)?;
            let [id, rotation, cell @ ..] = block;
            if rotation > 3 || cell.iter().any(|c| *c > 19) {
                return Err(rejected(format!("rotation {rotation}, cell {cell:?}")));
            }
            if op < 3 {
                self.has_piece(id.into())?;
            }
            let r = ffi::tracks_edit(op, block.map(i32::from), slot as i32);
            self.kept(r)
        }

        fn in_slot(&mut self, slot: usize) -> Result<u8, OracleError> {
            let block = self.editor()?.slots.get(slot).copied().flatten();
            Ok(block.ok_or_else(|| rejected(format!("nothing in slot {slot}")))?[0])
        }

        pub fn editor(&mut self) -> Result<GameEditor, OracleError> {
            self.at(Stage::Editing)?;
            let r = ffi::tracks_edit_state();
            let (rows, grid, full) = self.kept(r)?;
            let block = |r: [i32; 5]| (r[0] != 0).then(|| r.map(|v| v as u8));
            Ok(GameEditor {
                slots: rows.into_iter().map(block).collect(),
                grid,
                full,
            })
        }

        /// The highest row the editor lifts a block to: `trackPieceMaxHeight`.
        pub fn top_row(&mut self, id: u8) -> Result<i32, OracleError> {
            self.at(Stage::Editing)?;
            self.has_piece(id.into())?;
            let r = ffi::tracks_top_row(id.into());
            self.kept(r)
        }

        /// `RaceState::restart(TRUE)`. Refused for a track without a start piece, whose start the game leaves unset.
        pub fn restart(&mut self) -> Result<(), OracleError> {
            self.at(Stage::Loaded)?;
            if self.state()?.start_piece < 0 {
                return Err(rejected("no start piece"));
            }
            let r = ffi::tracks_restart();
            self.step(r, Stage::Restarted)
        }

        fn has_track(&self) -> Result<(), OracleError> {
            if matches!(self.stage, Stage::Loaded | Stage::Restarted) {
                Ok(())
            } else {
                Err(rejected("no track is loaded"))
            }
        }

        pub fn state(&self) -> Result<GameState, OracleError> {
            self.has_track()?;
            let s = ffi::tracks_state().map_err(OracleError::TracksFault)?;
            Ok(GameState {
                piece_count: s.piece_count,
                info_lap_count: s.info_lap_count,
                info_environment: s.info_environment,
                info_time_of_day: s.info_time_of_day,
                info_author_time: s.info_author_time,
                info_medals: s.info_medals,
                info_has_author_name: s.info_has_author_name != 0,
                lap_count: s.lap_count,
                multilap: s.multilap != 0,
                start_piece: s.start_piece,
                starts: s.starts,
                finishes: s.finishes,
                checkpoint_count: s.checkpoint_count,
                start_model_is_start_piece: s.start_model_is_start_piece != 0,
                phantom_reads: s.phantom_reads,
                phantom_refused: s.phantom_alias,
                laps_left: s.laps_left,
            })
        }

        fn piece(i: i32, pillar: i32) -> Option<GamePiece> {
            let p = ffi::tracks_piece(i, pillar)?;
            let text = |which| {
                ffi::tracks_piece_text(i, pillar, which)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
            };
            Some(GamePiece {
                id: p.id,
                shape_id: p.shape_id,
                dup_index: p.dup_index,
                checkpoint_number: p.checkpoint_number,
                position: p.position,
                grid_pos: p.grid_pos,
                rotation: p.rotation,
                raised: p.raised != 0,
                fixed: p.fixed != 0,
                matrix: rows(p.matrix),
                model: text(0).unwrap_or_default(),
                low_model: (p.has_low != 0)
                    .then(|| (text(1).unwrap_or_default(), rows(p.low_matrix))),
                collision_name: text(2),
                pillars: if pillar < 0 {
                    (0..4).filter_map(|k| Self::piece(i, k)).collect()
                } else {
                    Vec::new()
                },
            })
        }

        /// The race's pieces in its order, with their pillars.
        pub fn pieces(&self) -> Result<Vec<GamePiece>, OracleError> {
            let n = self.state()?.piece_count;
            (0..n)
                .map(|i| {
                    Self::piece(i, -1)
                        .ok_or_else(|| OracleError::TracksFault(format!("no piece {i} of {n}")))
                })
                .collect()
        }

        /// The 20 x 20 x 20 grid, `[y][x][z]`.
        pub fn grid(&self) -> Result<Vec<u8>, OracleError> {
            self.has_track()?;
            ffi::tracks_grid().ok_or_else(|| rejected("no grid"))
        }

        fn restarted(&self) -> Result<(), OracleError> {
            self.at(Stage::Restarted)
        }

        /// The triggers in the order they were made.
        pub fn triggers(&self) -> Result<Vec<GameTrigger>, OracleError> {
            self.restarted()?;
            Ok(ffi::tracks_triggers()
                .into_iter()
                .map(|(name, kind, piece, m)| GameTrigger {
                    name: String::from_utf8_lossy(&name).into_owned(),
                    checkpoint: kind == 1,
                    piece: (kind == 1).then_some(piece),
                    matrix: rows(m),
                })
                .collect())
        }

        pub fn start(&self) -> Result<GameStart, OracleError> {
            self.restarted()?;
            let s = ffi::tracks_start().map_err(OracleError::TracksFault)?;
            Ok(GameStart {
                respawn_position: s.respawn_position,
                respawn_direction: s.respawn_direction,
                respawn_checkpoint: s.respawn_checkpoint,
                matrix: rows(s.start_matrix),
                shapes: s.shapes,
            })
        }

        /// The game's `castSegment` with the start's drop segment from any point, against the collision world a restart
        /// leaves (ground plane, start piece, its pillars): the first hit.
        pub fn drop_from(&self, point: [i32; 3]) -> Result<Option<GameHit>, OracleError> {
            self.restarted()?;
            // Segments whose ends leave s32 world space by the mesh transform would wrap; the grid spans 0..640.
            if point.iter().any(|v| !(-(1 << 24)..1 << 24).contains(v)) {
                return Err(rejected(format!("drop from {point:?}")));
            }
            let h = ffi::tracks_drop(point).map_err(OracleError::TracksFault)?;
            Ok(match h.what {
                -1 => None,
                w => Some(GameHit {
                    on: match w {
                        0 => GameSurface::Ground,
                        1 => GameSurface::StartPiece,
                        k => GameSurface::Pillar(k - 2),
                    },
                    distance: h.distance,
                    point: h.point,
                    normal: h.normal,
                    surface: h.surface,
                    hits: h.hits,
                    triangle: usize::try_from(h.triangle).ok(),
                }),
            })
        }

        /// Turns the start piece's collision mesh to `matrix` for the drops that follow (the piece, its pillars and the start
        /// stay): the game only ever turns pieces about the vertical, where a drop moves through the mesh's grid along y.
        pub fn turn_start(&mut self, matrix: [[i32; 3]; 4]) -> Result<(), OracleError> {
            self.restarted()?;
            let [r0, r1, r2, t] = matrix;
            if [r0, r1, r2]
                .iter()
                .flatten()
                .any(|v| !(-0x1000..=0x1000).contains(v))
                || t.iter().any(|v| !(-(1 << 24)..1 << 24).contains(v))
            {
                return Err(rejected(format!("start matrix {matrix:?}")));
            }
            let mut m = [0; 12];
            for (o, v) in m.iter_mut().zip(matrix.iter().flatten()) {
                *o = *v;
            }
            let r = ffi::tracks_turn_start(m);
            self.step(r, Stage::Restarted)
        }

        /// Steps the game's `walkGridSegment` took since [`Self::begin`], by the axes that moved: index 1 for x, 2 for y, 4 for
        /// z, added up when several moved at once.
        pub fn walk_steps(&self) -> [i32; 8] {
            ffi::tracks_walk_steps()
        }

        /// `trackSceneUpdate` with the camera at this matrix.
        pub fn update_scene(&mut self, camera: [[i32; 3]; 4]) -> Result<(), OracleError> {
            if self.stage == Stage::Idle {
                return Err(rejected("no scene"));
            }
            let mut m = [0; 12];
            for (o, v) in m.iter_mut().zip(camera.iter().flatten()) {
                *o = *v;
            }
            let stage = self.stage;
            let r = ffi::tracks_scene_update(m);
            self.step(r, stage)
        }

        pub fn scene(&self) -> Result<GameScene, OracleError> {
            if self.stage == Stage::Idle {
                return Err(rejected("no scene"));
            }
            let s = ffi::tracks_scene().map_err(OracleError::TracksFault)?;
            let text = |which: i32| {
                String::from_utf8_lossy(&ffi::tracks_scene_text(which).unwrap_or_default())
                    .into_owned()
            };
            Ok(GameScene {
                fog_color: s.fog_color,
                material0: s.material0,
                ground_color: s.ground_color,
                material1: s.material1,
                sky_spin_speed: s.sky_spin_speed,
                sky_angle: s.sky_angle,
                balloon_variant: s.balloon_variant,
                random_calls: s.random_calls,
                sky_model: text(0),
                sky_draw_order: s.sky_draw_order,
                sky_scale: s.sky_scale,
                sky_matrix: rows(s.sky_matrix),
                ground_model: text(1),
                ground_draw_order: s.ground_draw_order,
                lights: std::array::from_fn(|i| GameLight {
                    direction: s.lights[i],
                    color: s.light_colors[i],
                    sets: s.light_sets[i],
                }),
                slots: std::array::from_fn(|i| (s.light_mask[i], s.slot_colors[i])),
                fog: (s.fog_on, s.fog_call_color, s.fog_slope, s.fog_offset),
                surroundings: (0..4)
                    .map(|i| {
                        (
                            text(2 + i as i32),
                            s.backdrop_draw_order[i],
                            rows(s.backdrop_matrix[i]),
                        )
                    })
                    .collect(),
                far_clip: s.far_clip,
                near_clip: s.near_clip,
                ground_plane: (s.ground_normal, s.ground_surface),
                loaded: (0..s.loaded_models).map(|i| text(100 + i)).collect(),
                kept: (0..s.kept_models).map(|i| text(10000 + i)).collect(),
            })
        }

        /// The game's `Progression` (its constructor reads the three tables) and `getRequiredMedals`,
        /// `getPlatformMedalTargets` or `getPuzzleMedalTargets` for one challenge. Ends any run.
        pub fn medal_targets(
            &mut self,
            mode: i32,
            difficulty: i32,
            challenge: i32,
        ) -> Result<GameTargets, OracleError> {
            if ![7, 8].contains(&mode)
                || !(0..=4).contains(&difficulty)
                || !(0..=2).contains(&challenge)
            {
                return Err(rejected(format!(
                    "no targets for mode {mode}, difficulty {difficulty}, challenge {challenge}"
                )));
            }
            self.end();
            for script in PROGRESSION_SCRIPTS {
                self.files.script(script)?;
            }
            ffi::tracks_progression(mode, difficulty, challenge)
                .map(|(required, targets)| GameTargets { required, targets })
                .map_err(OracleError::TracksFault)
        }

        /// `CarRecording::loadFile(path)`; `None` when it reads nothing (no such file, or another version).
        pub fn ghost(&mut self, path: &str) -> Result<Option<GameGhost>, OracleError> {
            self.end();
            if self.files.names.contains(&key(path)) {
                self.files.may_read(&key(path))?;
            }
            let v = ffi::tracks_ghost(&c_name(path)?).map_err(OracleError::TracksFault)?;
            Ok((v[0] != 0).then_some(GameGhost {
                finish_time: v[1],
                lap_count: v[2],
                checkpoint_count: v[3],
                data_size: v[4],
            }))
        }
    }

    impl Drop for TrackGame<'_> {
        fn drop(&mut self) {
            ffi::tracks_files_reset();
        }
    }
}

#[cfg(all(test, tmds_oracle_game))]
mod tests {
    use super::*;
    use crate::lua::tests::{RETURN, abc, abx, chunk, string_constant};

    const LOADK: u32 = 1;
    const SETGLOBAL: u32 = 7;
    const SETTABLE: u32 = 9;
    const NEWTABLE: u32 = 10;
    const SETLIST: u32 = 31;
    /// A SETTABLE operand from here on is a constant.
    const CONSTANT: u32 = 250;

    /// A chunk (our own bytes) of these constants and this code, with room for 32 registers.
    fn script(constants: &[Vec<u8>], code: &[u32]) -> Option<Vec<u8>> {
        let mut b = chunk(&constants.concat(), constants.len() as u32, code);
        // After the header (18 bytes), the source name (4 + 8), the line (4) and three more bytes: the stack size.
        b[18 + 4 + 8 + 4 + 3] = 32;
        Some(b)
    }

    fn number(raw: i32) -> Vec<u8> {
        [&[3][..], &raw.to_le_bytes()].concat()
    }

    /// The smallest scripts a Stadium scene loads from: one preset, one piece, no piece data.
    fn smallest_scene() -> Vec<(String, Option<Vec<u8>>)> {
        // tracks = { sta_day = { 0.5 x 26 } }
        let mut preset = vec![abx(NEWTABLE, 0, 0), abx(NEWTABLE, 1, 0)];
        preset.extend((2..28).map(|r| abx(LOADK, r, 2)));
        preset.extend([
            abx(SETLIST, 1, 25),
            abc(SETTABLE, 0, CONSTANT + 1, 1),
            abx(SETGLOBAL, 0, 0),
            RETURN,
        ]);
        let preset = script(
            &[
                string_constant("tracks"),
                string_constant("sta_day"),
                number(0x800),
            ],
            &preset,
        );
        // TopFolder = { { 0, { "1", 0, "a" } } }
        let layout = script(
            &[
                string_constant("TopFolder"),
                number(0),
                string_constant("1"),
                string_constant("a"),
            ],
            &[
                abx(NEWTABLE, 0, 0),
                abx(NEWTABLE, 1, 0),
                abx(LOADK, 2, 1),
                abx(NEWTABLE, 3, 0),
                abx(LOADK, 4, 2),
                abx(LOADK, 5, 1),
                abx(LOADK, 6, 3),
                abx(SETLIST, 3, 2),
                abx(SETLIST, 1, 1),
                abx(SETLIST, 0, 0),
                abx(SETGLOBAL, 0, 0),
                RETURN,
            ],
        );
        let names = ["Combo", "Start", "Checkpoint", "Finish"];
        let mut data = vec![abx(NEWTABLE, 0, 0)];
        data.extend((0..4).map(|k| abx(SETGLOBAL, 0, k)));
        data.push(RETURN);
        let data = script(
            &names.map(|n| string_constant(&format!("PieceData{n}"))),
            &data,
        );
        vec![
            ("Scripts/config/tracks.luac".into(), preset),
            ("Scripts/screens/sta/TrackPieceLayout.luac".into(), layout),
            ("Scripts/screens/sta/PieceData.luac".into(), data),
        ]
    }

    /// The glue's second line behind [`TrackFiles::script`]: `ScriptLoader::load` throws for a missing script, through the
    /// game's C-linkage functions, where MSVC would let it pass uncaught under `/EHsc` (build.rs). Without the exception the
    /// game would read a nil global. The safe layer never gets here, so this calls the glue itself.
    #[test]
    fn a_missing_script_stops_the_game_code() {
        let begin = || crate::ffi::tracks_begin(1, 0, 0, 0, 1, 0);
        for _ in 0..3 {
            let _g = crate::lock::game();
            crate::ffi::tracks_files_reset();
            crate::ffi::tracks_set_sine(&[0; 4096 * 2]);
            let error = begin().expect_err("no script is there");
            assert!(
                error.contains("script not found") && error.contains("config\\tracks"),
                "{error}"
            );
            crate::ffi::tracks_end();
        }
        // The next run is not disturbed. sin 0, cos 1 for every angle.
        let sine = [0, 0, 0, 0x10].repeat(4096);
        let files = TrackFiles::new(smallest_scene(), &sine).unwrap();
        assert_eq!(files.refused(), []);
        let mut g = TrackGame::open(&files).unwrap();
        g.begin(Setup {
            mode: 1,
            difficulty: 0,
            track_number: 0,
            environment: 0,
            time_of_day: 1,
            random: 0,
        })
        .unwrap();
        let scene = g.scene().unwrap();
        assert_eq!(scene.fog_color, [0x800, 0x800, 0x800, 0x1000]);
        assert_eq!(scene.sky_model, "sky\\sta\\sky_day");
    }
}
