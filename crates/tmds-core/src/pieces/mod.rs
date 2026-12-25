//! Track pieces (blocks): the catalog of each environment, footprint shapes, roles, model and collision names,
//! shop entries and trigger boxes. Spec: `docs/formats/track-pieces.md`.
//!
//! - [`CodeTables`]: shapes, role predicates and model offsets, read from overlay 2 by running the game's own
//!   functions in the fail-closed [`crate::arm`] interpreter (§3).
//! - [`Catalog`]: the `TrackPieceLayout`, `PieceData` and `BlockShop` chunks read as `TrackPieceCatalog`,
//!   `editorUiReadFolder` and `loadBlockShop` read them (§1, §6), combined with the code tables.
//!
//! ```no_run
//! # fn demo(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
//! use tmds_core::pieces::{Catalog, Environment};
//! let rom = tmds_core::rom::Rom::open(bytes)?;
//! let vfs = tmds_core::vfs::Vfs::from_rom(&rom)?;
//! let catalog = Catalog::from_rom(&rom, &vfs)?;
//! for piece in catalog.env(Environment::Stadium).pieces.values() {
//!     println!("{} {:?}", piece.id, piece.ground_model(Environment::Stadium));
//! }
//! # Ok(()) }
//! ```

mod add;
pub mod code;
// pub(crate) so that `tracks` reads its tables with the same field rules (M4).
pub(crate) mod lua_read;
mod shape;

use std::collections::{BTreeMap, BTreeSet, HashMap};

pub use add::{Row, free_slot, with_pillars, with_row};
pub use code::{CodeTables, ModelOffsetTable, Role, RoleSets};
pub use lua_read::{MAX_FIELDS, MAX_NAME_LEN, parse_id};
pub use shape::{RotatedGrid, Shape};

use crate::arm::ArmError;
use crate::lua::{self, Evaluated, LuaError, TableId, Value};
use crate::rom::Rom;
use crate::vfs::{Vfs, VfsError};
use lua_read::{Fields, model_name};

/// Folder nesting below `TopFolder` the reader follows (the game has no cycle check and would recurse forever).
/// The ROM nests at most 3 levels below `TopFolder`.
pub const MAX_FOLDER_DEPTH: usize = 8;
/// Folder tables walked per environment and reader, at most (a folder named twice is walked twice). The ROM walks
/// at most 54 (Stadium, `TopFolder` included).
pub const MAX_FOLDER_VISITS: usize = 512;
/// Folder entries visited per environment and reader, at most. The ROM visits at most 215 (Rally, `PillarList`
/// included).
pub const MAX_ENTRY_VISITS: usize = 4096;
/// Entries per environment's shop list: the save keeps 64 lock bits per environment (`ShopLocks::blockLocks`).
pub const MAX_SHOP_ENTRIES: usize = 64;
/// Editor folder slots (`EditorFolder::folderCells[10]` / `pieceIds[10]`).
pub const FOLDER_SLOTS: i32 = 10;

/// `TrackPieceInfo` defaults (`ov002_track_piece_info.h`): direction (0, 0, −0xFFF), trigger scale X 32.0,
/// Y 24.0.
pub const DEFAULT_DIRECTION: [i32; 3] = [0, 0, -0xFFF];
pub const DEFAULT_TRIGGER_SCALE_X: i32 = 0x20000;
pub const DEFAULT_TRIGGER_SCALE_Y: i32 = 0x18000;

/// Errors from reading the piece tables.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PiecesError {
    #[error("overlay 2: {0}")]
    Overlay(String),
    #[error("{function}: {source}")]
    Code {
        function: String,
        #[source]
        source: ArmError,
    },
    #[error("{path}: {source}")]
    Vfs {
        path: String,
        #[source]
        source: VfsError,
    },
    #[error("{path}: {source}")]
    Lua {
        path: String,
        #[source]
        source: LuaError,
    },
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
}

/// The three environments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Environment {
    Stadium,
    Desert,
    Rally,
}

impl Environment {
    pub const ALL: [Environment; 3] = [
        Environment::Stadium,
        Environment::Desert,
        Environment::Rally,
    ];

    /// `RaceSetup::environment` value.
    pub fn index(self) -> usize {
        match self {
            Environment::Stadium => 0,
            Environment::Desert => 1,
            Environment::Rally => 2,
        }
    }

    pub fn from_index(i: i64) -> Option<Self> {
        match i {
            0 => Some(Environment::Stadium),
            1 => Some(Environment::Desert),
            2 => Some(Environment::Rally),
            _ => None,
        }
    }

    /// The short name in paths (`raceSetupGetEnvironmentShortName`).
    pub fn short_name(self) -> &'static str {
        match self {
            Environment::Stadium => "Sta",
            Environment::Desert => "Des",
            Environment::Rally => "Ral",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Environment::Stadium => "Stadium",
            Environment::Desert => "Desert",
            Environment::Rally => "Rally",
        }
    }

    /// Parses `sta`/`des`/`ral` or the full name, any case.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|e| s.eq_ignore_ascii_case(e.short_name()) || s.eq_ignore_ascii_case(e.name()))
    }

    /// VFS path of the environment's layout chunk.
    pub fn layout_path(self) -> String {
        format!(
            "Scripts/screens/{}/TrackPieceLayout.luac",
            self.short_name()
        )
    }

    /// VFS path of the environment's `PieceData` chunk.
    pub fn piece_data_path(self) -> String {
        format!("Scripts/screens/{}/PieceData.luac", self.short_name())
    }

    /// The model every piece model of this environment takes its textures from (`trackSceneLoad`,
    /// `ShopBlockListScreen::enter`): `Tracks/<Env>/textureBatch`.
    pub fn texture_batch_model(self) -> String {
        format!("Tracks/{}/textureBatch", self.short_name())
    }
}

/// VFS path of the shop chunk.
pub const BLOCK_SHOP_PATH: &str = "Scripts/config/BlockShop.luac";

/// Which `TrackPieceLayout` global a piece was reached from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceList {
    TopFolder,
    PillarList,
}

/// Trigger numbers (fx32 raw) from a `PieceData` marker entry, or the defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trigger {
    pub offset_z: i32,
    pub offset_y: i32,
    pub scale_x: i32,
    pub scale_y: i32,
}

impl Default for Trigger {
    fn default() -> Self {
        Self {
            offset_z: 0,
            offset_y: 0,
            scale_x: DEFAULT_TRIGGER_SCALE_X,
            scale_y: DEFAULT_TRIGGER_SCALE_Y,
        }
    }
}

/// One catalog piece (`TrackPieceInfo`) with what `PieceData` added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub id: u8,
    /// `shapeId` as read (not range-checked by the game; see [`Catalog::shape`]).
    pub shape_id: i32,
    pub cost: u8,
    pub env_cost: u8,
    /// Ground model name (`None` for an empty string).
    pub name1: Option<String>,
    /// Raised model name (`None` when absent or empty).
    pub name2: Option<String>,
    pub list: PieceList,
    /// Position in the catalog walk (`TopFolder` depth first, then `PillarList`).
    pub walk_index: usize,
    /// The `TP_` global bound to the piece table, if any.
    pub tp_name: Option<String>,
    /// `PieceDataCombo`: the four pillar parts (`None`: 0xFF, no pillars).
    pub combo_parts: Option<[u8; 4]>,
    /// Marker vectors (fx32 raw).
    pub ground_offset: [i32; 3],
    pub raised_offset: [i32; 3],
    pub direction: [i32; 3],
    pub trigger: Trigger,
    /// `PieceData{Start,Checkpoint,Finish}` entries naming this piece (the last one's values win).
    pub marker_entries: usize,
}

impl Piece {
    /// The model when not raised: `Tracks/<Env>/<name1>`, or `name2` without a `name1`.
    pub fn ground_model(&self, env: Environment) -> Option<String> {
        self.name1
            .as_ref()
            .or(self.name2.as_ref())
            .map(|n| format!("Tracks/{}/{n}", env.short_name()))
    }

    /// The models when raised (grid y ≥ 1 and a `name2`): `name2`, or for `balloon`/`zeppelin` (any case) the
    /// three variants by `TrackScene::balloonVariant` 0, 1, 2.
    pub fn raised_models(&self, env: Environment) -> Vec<String> {
        let Some(n2) = &self.name2 else {
            return Vec::new();
        };
        let dir = format!("Tracks/{}/", env.short_name());
        for word in ["balloon", "zeppelin"] {
            if n2.eq_ignore_ascii_case(word) {
                return ["", "F", "FB"]
                    .iter()
                    .map(|s| format!("{dir}{word}{s}"))
                    .collect();
            }
        }
        vec![format!("{dir}{n2}")]
    }

    /// Whether it is the same on the ground and raised. (The balloon and the zeppelin have three models, but not one for each height.)
    pub fn has_one_shape(&self) -> bool {
        match (&self.name1, &self.name2) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => true,
        }
    }

    /// The shop preview's model: `name2` when present, else `name1` (`ShopBlockListScreen::readLayoutFolder`).
    pub fn shop_model(&self, env: Environment) -> Option<String> {
        self.name2
            .as_ref()
            .or(self.name1.as_ref())
            .map(|n| format!("Tracks/{}/{n}", env.short_name()))
    }

    /// Every model name the piece can use: ground, then raised variants.
    pub fn models(&self, env: Environment) -> Vec<String> {
        let mut v: Vec<String> = self.ground_model(env).into_iter().collect();
        for m in self.raised_models(env) {
            if !v.contains(&m) {
                v.push(m);
            }
        }
        v
    }
}

/// The `.nsbmd` VFS path of a model name (`Model::load`).
pub fn model_file(model: &str) -> String {
    format!("graphics/{model}.nsbmd")
}

/// The low-detail model name (`<model>_low`), used when it exists.
pub fn low_model(model: &str) -> String {
    format!("{model}_low")
}

/// The `.hzc` VFS path for a collision resource name: a name ending in `_dup` loses its last five characters
/// (`<digit>_dup`) first (`CollisionMesh::load`), so every `_dup` variant loads the model's own `.hzc`.
pub fn collision_file(resource: &str) -> String {
    let base = if resource.ends_with("_dup") && resource.len() >= 5 {
        resource.get(..resource.len() - 5).unwrap_or(resource)
    } else {
        resource
    };
    format!("graphics/{base}.hzc")
}

/// One slot of an editor folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderEntry {
    /// A sub-folder: index into [`EnvCatalog::folders`], and its icon's sprite cell.
    Folder { folder: usize, icon_cell: u32 },
    /// A piece (its editor icon is the sprite cell with the piece's id).
    Piece { id: u8 },
}

/// One editor folder (`EditorFolder`), as `editorUiReadFolder` builds it from `TopFolder`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// The global's name.
    pub name: String,
    pub parent: Option<usize>,
    /// `(slot, entry)` in walk order; slot is `[1] >> 12`, 0..9.
    pub entries: Vec<(u8, FolderEntry)>,
}

/// One `BlockShop` row (`BlockShopEntry`), in its environment's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopEntry {
    pub piece_id: u8,
    pub price: i16,
    pub environment: Environment,
    pub unk_02: u8,
    /// Text key of the display name, exactly the bytes the game looks up (`textTableFindId`, strings.md). Use
    /// this for text lookups.
    pub key: Vec<u8>,
    /// The same key decoded as Latin-1, for display only.
    pub name: String,
    /// Thousandths.
    pub model_scale: i32,
    pub offset_z: i32,
    pub offset_y: i32,
    pub offset_x: i32,
    /// Position in the environment's list = the lock bit in `ShopLocks::blockLocks[env]`.
    pub lock_index: usize,
}

/// One environment's catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvCatalog {
    pub env: Environment,
    /// Pieces by id.
    pub pieces: BTreeMap<u8, Piece>,
    /// Editor folders; `[0]` is `TopFolder` (empty list if there is none).
    pub folders: Vec<Folder>,
    /// `TPV_` names by shape id.
    pub shape_names: BTreeMap<u8, Vec<String>>,
    /// `TP_` globals reachable from no folder.
    pub unreached_tp: Vec<String>,
    /// The shop list.
    pub shop: Vec<ShopEntry>,
    /// Role predicates for this environment.
    pub roles: RoleSets,
}

impl EnvCatalog {
    /// Pieces in catalog walk order.
    pub fn pieces_in_walk_order(&self) -> Vec<&Piece> {
        let mut v: Vec<&Piece> = self.pieces.values().collect();
        v.sort_by_key(|p| p.walk_index);
        v
    }

    /// The first shop entry with this piece id (the one `isBlockLocked` uses).
    pub fn shop_entry(&self, id: u8) -> Option<&ShopEntry> {
        self.shop.iter().find(|s| s.piece_id == id)
    }

    pub fn roles_of(&self, id: u8) -> Vec<Role> {
        self.roles.roles_of(id)
    }
}

/// A trigger rectangle for display: the trigger matrix (rows 0-2 and the translation, in world units relative to
/// the piece's position). The game's test region is ±0.55 along rows 0 and 1, in the plane they span.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TriggerBox {
    /// `Checkpoint` or `Finish` (finish and multilap pieces).
    pub role: Role,
    pub rows: [[f64; 3]; 3],
    pub translation: [f64; 3],
}

/// All environments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    pub code: CodeTables,
    pub envs: Vec<EnvCatalog>,
}

fn fx(v: i32) -> f64 {
    f64::from(v) / 4096.0
}

impl Catalog {
    /// Reads overlay 2 and every catalog chunk from the ROM.
    pub fn from_rom(rom: &Rom<'_>, vfs: &Vfs<'_>) -> Result<Self, PiecesError> {
        let code = CodeTables::from_rom(rom)?;
        let read = |path: String| {
            vfs.read_path(&path)
                .map(|b| b.into_owned())
                .map_err(|source| PiecesError::Vfs { path, source })
        };
        let mut layouts = Vec::new();
        let mut piece_data = Vec::new();
        for e in Environment::ALL {
            layouts.push(read(e.layout_path())?);
            piece_data.push(read(e.piece_data_path())?);
        }
        let shop = read(BLOCK_SHOP_PATH.to_owned())?;
        let l: Vec<&[u8]> = layouts.iter().map(Vec::as_slice).collect();
        let p: Vec<&[u8]> = piece_data.iter().map(Vec::as_slice).collect();
        Self::from_chunks(code, &l, &p, &shop)
    }

    /// Builds the catalog from the code tables and the chunk bytes (layouts and `PieceData` in environment
    /// order).
    pub fn from_chunks(
        code: CodeTables,
        layouts: &[&[u8]],
        piece_data: &[&[u8]],
        block_shop: &[u8],
    ) -> Result<Self, PiecesError> {
        let shop_ev = evaluate(BLOCK_SHOP_PATH, block_shop)?;
        let mut shops = read_block_shop(&shop_ev)?;
        let mut envs = Vec::new();
        for (i, e) in Environment::ALL.into_iter().enumerate() {
            let lp = e.layout_path();
            let pp = e.piece_data_path();
            let layout = evaluate(&lp, layouts.get(i).copied().unwrap_or(&[]))?;
            let pd = evaluate(&pp, piece_data.get(i).copied().unwrap_or(&[]))?;
            let shop = std::mem::take(&mut shops[i]);
            envs.push(read_env(e, &code, &layout, &pd, shop)?);
        }
        Ok(Self { code, envs })
    }

    pub fn env(&self, e: Environment) -> &EnvCatalog {
        &self.envs[e.index()]
    }

    /// The piece's shape as the game picks it (`getShape`: shape 0 when no shape has that id).
    pub fn shape(&self, piece: &Piece) -> Option<&Shape> {
        self.code.shape(piece.shape_id)
    }

    /// Model offset (fx32 raw) for the piece's shape and a rotation (`trackPieceUpdateTransform`).
    pub fn model_offset(&self, piece: &Piece, rotation: u8) -> [i32; 3] {
        self.shape(piece)
            .map(|s| self.code.model_offset(s.sx(), s.sz(), rotation))
            .unwrap_or([0; 3])
    }

    /// The triggers the race makes for this piece at `rotation` (0..3) in environment `e`
    /// (`raceTrackMakeCheckpoints`, `raceTrackMakeFinishLine`), relative to the piece position. Approximate
    /// (f64 trigonometry instead of the game's sine table); for display of a single piece. The exact fx32
    /// matrices of a placed track's triggers are [`crate::tracks::Placement::triggers`].
    pub fn trigger_boxes(&self, e: Environment, piece: &Piece, rotation: u8) -> Vec<TriggerBox> {
        if rotation > 3 {
            return Vec::new();
        }
        let roles = &self.env(e).roles;
        let off = self.model_offset(piece, rotation).map(fx);
        let angle = f64::from(rotation) * std::f64::consts::FRAC_PI_2;
        let (s, c) = angle.sin_cos();
        // MTX_RotY43: row 0 (cos, 0, −sin), row 1 (0, 1, 0), row 2 (sin, 0, cos).
        let base = [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]];
        let t = piece.trigger;
        let make = |role: Role, rot: [[f64; 3]; 3], unrotated_z: bool| {
            let mut rows = rot;
            for v in &mut rows[0] {
                *v *= fx(t.scale_x);
            }
            for v in &mut rows[1] {
                *v *= fx(t.scale_y);
            }
            let oz = fx(t.offset_z);
            let v = [oz * rot[2][0], oz * rot[2][1], oz * rot[2][2]];
            let translation = [
                off[0] + v[0],
                off[1] + fx(t.offset_y),
                off[2] + if unrotated_z { oz } else { v[2] },
            ];
            TriggerBox {
                role,
                rows,
                translation,
            }
        };
        let mut out = Vec::new();
        if roles.checkpoint.contains(&piece.id) {
            let rot = if e == Environment::Stadium && piece.id == 0x81 {
                // Fixed tilt of 0x1922 (π/2) about −X.
                let a = fx(0x1922);
                let (s, c) = a.sin_cos();
                [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
            } else {
                base
            };
            out.push(make(Role::Checkpoint, rot, true));
        }
        if roles.finish.contains(&piece.id) || roles.multilap.contains(&piece.id) {
            out.push(make(Role::Finish, base, false));
        }
        out
    }
}

fn evaluate(path: &str, bytes: &[u8]) -> Result<Evaluated, PiecesError> {
    let lua_err = |source| PiecesError::Lua {
        path: path.to_owned(),
        source,
    };
    let chunk = lua::Chunk::parse(bytes).map_err(lua_err)?;
    lua::evaluate(&chunk).map_err(lua_err)
}

struct Ctx<'a> {
    path: &'a str,
    ev: &'a Evaluated,
}

impl Ctx<'_> {
    fn err(&self, at: impl Into<String>, reason: impl Into<String>) -> PiecesError {
        PiecesError::Schema {
            path: self.path.to_owned(),
            at: at.into(),
            reason: reason.into(),
        }
    }

    fn fields(&self, t: TableId, at: &str) -> Result<Fields, PiecesError> {
        Fields::read(self.ev, t).map_err(|r| self.err(at, r))
    }

    /// A global that must be a table, or absent/nil (`None`).
    fn table_global(&self, name: &str) -> Result<Option<TableId>, PiecesError> {
        match self.ev.global(name.as_bytes()) {
            None | Some(Value::Nil) => Ok(None),
            Some(Value::Table(t)) => Ok(Some(t)),
            Some(other) => Err(self.err(
                name,
                format!("is a {}, expected a table", other.type_name()),
            )),
        }
    }

    /// The id string at `[i]`, parsed (§1.3.1), as a catalog id 0..=255.
    fn id(&self, f: &Fields, i: usize, at: &str) -> Result<u8, PiecesError> {
        let s = f.string(self.ev, i).map_err(|r| self.err(at, r))?;
        let v = parse_id(s).map_err(|r| self.err(at, r))?;
        u8::try_from(v).map_err(|_| self.err(at, format!("id {v} is outside 0..255")))
    }
}

/// What the catalog walk accumulates.
struct Walk<'a> {
    ctx: Ctx<'a>,
    tp_names: HashMap<TableId, String>,
    pieces: BTreeMap<u8, Piece>,
    folder_visits: usize,
    entry_visits: usize,
    reached_tables: BTreeSet<TableId>,
}

impl Walk<'_> {
    /// `TrackPieceCatalog::loadFolder`.
    fn load_folder(
        &mut self,
        name: &str,
        list: PieceList,
        depth: usize,
    ) -> Result<(), PiecesError> {
        let Some(t) = self.ctx.table_global(name)? else {
            return Ok(());
        };
        if depth > MAX_FOLDER_DEPTH {
            return Err(PiecesError::Limit {
                path: self.ctx.path.to_owned(),
                what: "folder levels (a cycle?)",
                limit: MAX_FOLDER_DEPTH,
            });
        }
        self.folder_visits += 1;
        if self.folder_visits > MAX_FOLDER_VISITS {
            return Err(PiecesError::Limit {
                path: self.ctx.path.to_owned(),
                what: "folder walks",
                limit: MAX_FOLDER_VISITS,
            });
        }
        let entries: Vec<(Value, Value)> = self.ctx.ev.entries(t).collect();
        for (k, v) in entries {
            self.entry_visits += 1;
            if self.entry_visits > MAX_ENTRY_VISITS {
                return Err(PiecesError::Limit {
                    path: self.ctx.path.to_owned(),
                    what: "folder entries",
                    limit: MAX_ENTRY_VISITS,
                });
            }
            let at = format!("{name}[{}]", lua_read::key_text(self.ctx.ev, k));
            let Value::Table(entry) = v else {
                return Err(self.ctx.err(
                    at,
                    format!("folder entry is a {}, expected a table", v.type_name()),
                ));
            };
            let f = self.ctx.fields(entry, &at)?;
            match f.get(2) {
                Value::String(s) => {
                    let sub = String::from_utf8_lossy(self.ctx.ev.str(s)).into_owned();
                    self.load_folder(&sub, list, depth + 1)?;
                }
                Value::Table(p) => self.load_piece(p, list, &at)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// The piece-table part of `loadFolder` (§1.3).
    fn load_piece(&mut self, t: TableId, list: PieceList, at: &str) -> Result<(), PiecesError> {
        self.reached_tables.insert(t);
        let at = format!("{at}[2]");
        let ctx = &self.ctx;
        let f = ctx.fields(t, &at)?;
        let id = ctx.id(&f, 1, &at)?;
        let shape_id = f.number_or_zero(2).map_err(|r| ctx.err(&at, r))? >> 12;
        let mut idx = 3;
        let mut cost = 1u8;
        if let Value::Number(n) = f.get(idx) {
            cost = (n >> 12) as u8;
            idx += 1;
        }
        let mut env_cost = 1u8;
        if let Value::Number(n) = f.get(idx) {
            env_cost = (n >> 12) as u8;
            idx += 1;
        }
        let s1 = f
            .string(ctx.ev, idx)
            .map_err(|r| ctx.err(&at, format!("name1: {r}")))?;
        let name1 = if s1.is_empty() {
            None
        } else {
            Some(model_name(s1, "name1").map_err(|r| ctx.err(&at, r))?)
        };
        let mut name2 = None;
        if f.in_range(idx + 1) {
            let s2 = f
                .string(ctx.ev, idx + 1)
                .map_err(|r| ctx.err(&at, format!("name2: {r}")))?;
            if !s2.is_empty() {
                name2 = Some(model_name(s2, "name2").map_err(|r| ctx.err(&at, r))?);
            }
        }
        if name1.is_none() && name2.is_none() {
            return Err(ctx.err(&at, format!("piece {id} has neither name1 nor name2")));
        }
        if self.pieces.contains_key(&id) {
            // `addPiece`: the first piece of an id wins.
            return Ok(());
        }
        let walk_index = self.pieces.len();
        self.pieces.insert(
            id,
            Piece {
                id,
                shape_id,
                cost,
                env_cost,
                name1,
                name2,
                list,
                walk_index,
                tp_name: self.tp_names.get(&t).cloned(),
                combo_parts: None,
                ground_offset: [0; 3],
                raised_offset: [0; 3],
                direction: DEFAULT_DIRECTION,
                trigger: Trigger::default(),
                marker_entries: 0,
            },
        );
        Ok(())
    }
}

/// `editorUiReadFolder` over `TopFolder` (the folder tree; pieces themselves come from the catalog walk).
fn read_folders(ctx: &Ctx<'_>) -> Result<Vec<Folder>, PiecesError> {
    let mut folders = Vec::new();
    let mut visits = 0usize;
    let mut entries = 0usize;
    read_folder(
        ctx,
        "TopFolder",
        None,
        0,
        &mut folders,
        &mut visits,
        &mut entries,
    )?;
    Ok(folders)
}

fn read_folder(
    ctx: &Ctx<'_>,
    name: &str,
    parent: Option<usize>,
    depth: usize,
    folders: &mut Vec<Folder>,
    visits: &mut usize,
    entry_visits: &mut usize,
) -> Result<Option<usize>, PiecesError> {
    let Some(t) = ctx.table_global(name)? else {
        return Ok(None);
    };
    if depth > MAX_FOLDER_DEPTH {
        return Err(PiecesError::Limit {
            path: ctx.path.to_owned(),
            what: "folder levels (a cycle?)",
            limit: MAX_FOLDER_DEPTH,
        });
    }
    *visits += 1;
    if *visits > MAX_FOLDER_VISITS {
        return Err(PiecesError::Limit {
            path: ctx.path.to_owned(),
            what: "folder walks",
            limit: MAX_FOLDER_VISITS,
        });
    }
    let me = folders.len();
    folders.push(Folder {
        name: name.to_owned(),
        parent,
        entries: Vec::new(),
    });
    let list: Vec<(Value, Value)> = ctx.ev.entries(t).collect();
    for (k, v) in list {
        *entry_visits += 1;
        if *entry_visits > MAX_ENTRY_VISITS {
            return Err(PiecesError::Limit {
                path: ctx.path.to_owned(),
                what: "folder entries",
                limit: MAX_ENTRY_VISITS,
            });
        }
        let at = format!("{name}[{}]", lua_read::key_text(ctx.ev, k));
        let Value::Table(entry) = v else {
            return Err(ctx.err(
                at,
                format!("folder entry is a {}, expected a table", v.type_name()),
            ));
        };
        let f = ctx.fields(entry, &at)?;
        let slot_of = || -> Result<u8, PiecesError> {
            let slot = f.number_or_zero(1).map_err(|r| ctx.err(&at, r))? >> 12;
            u8::try_from(slot)
                .ok()
                .filter(|&s| i32::from(s) < FOLDER_SLOTS)
                .ok_or_else(|| {
                    ctx.err(
                        &at,
                        format!("slot {slot} is outside 0..{}", FOLDER_SLOTS - 1),
                    )
                })
        };
        match f.get(2) {
            Value::String(s) => {
                let slot = slot_of()?;
                let sub_name = String::from_utf8_lossy(ctx.ev.str(s)).into_owned();
                let cell = f
                    .string(ctx.ev, 3)
                    .map_err(|r| ctx.err(&at, format!("icon cell: {r}")))?;
                let icon_cell = parse_id(cell).map_err(|r| ctx.err(&at, r))?;
                if let Some(sub) = read_folder(
                    ctx,
                    &sub_name,
                    Some(me),
                    depth + 1,
                    folders,
                    visits,
                    entry_visits,
                )? && let Some(fo) = folders.get_mut(me)
                {
                    fo.entries.push((
                        slot,
                        FolderEntry::Folder {
                            folder: sub,
                            icon_cell,
                        },
                    ));
                }
            }
            Value::Table(p) => {
                let slot = slot_of()?;
                let pf = ctx.fields(p, &at)?;
                let id = ctx.id(&pf, 1, &at)?;
                if let Some(fo) = folders.get_mut(me) {
                    fo.entries.push((slot, FolderEntry::Piece { id }));
                }
            }
            _ => {}
        }
    }
    Ok(Some(me))
}

/// `TPV_<sx>x<sy>x<sz>[a-z]` → its numbers.
fn parse_tpv(name: &str) -> Option<[u8; 3]> {
    let rest = name.strip_prefix("TPV_")?;
    let rest = rest.trim_end_matches(|c: char| c.is_ascii_lowercase());
    let mut parts = rest.split('x');
    let mut out = [0u8; 3];
    for o in &mut out {
        *o = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

fn read_env(
    env: Environment,
    code: &CodeTables,
    layout: &Evaluated,
    piece_data: &Evaluated,
    shop: Vec<ShopEntry>,
) -> Result<EnvCatalog, PiecesError> {
    let path = env.layout_path();
    let ctx = Ctx {
        path: &path,
        ev: layout,
    };
    let mut tp_names = HashMap::new();
    let mut shape_names: BTreeMap<u8, Vec<String>> = BTreeMap::new();
    let mut tp_tables: Vec<(String, TableId)> = Vec::new();
    for (name, v) in layout.globals() {
        let name = String::from_utf8_lossy(name).into_owned();
        if name.starts_with("TPV_") {
            let Value::Number(n) = v else {
                return Err(ctx.err(&name, "is not a number"));
            };
            let size =
                parse_tpv(&name).ok_or_else(|| ctx.err(&name, "is not TPV_<sx>x<sy>x<sz>[a-z]"))?;
            let shape = u8::try_from(n >> 12)
                .ok()
                .filter(|_| n & 0xFFF == 0)
                .and_then(|id| code.shapes.iter().find(|s| s.id == id))
                .ok_or_else(|| ctx.err(&name, format!("names no shape (value raw {n})")))?;
            if shape.size != size {
                return Err(ctx.err(
                    &name,
                    format!("shape {} is {:?} in overlay 2's code", shape.id, shape.size),
                ));
            }
            shape_names.entry(shape.id).or_default().push(name);
        } else if name.starts_with("TP_")
            && let Value::Table(t) = v
        {
            tp_names.entry(t).or_insert_with(|| name.clone());
            tp_tables.push((name, t));
        }
    }
    let mut walk = Walk {
        ctx: Ctx {
            path: &path,
            ev: layout,
        },
        tp_names,
        pieces: BTreeMap::new(),
        folder_visits: 0,
        entry_visits: 0,
        reached_tables: BTreeSet::new(),
    };
    walk.load_folder("TopFolder", PieceList::TopFolder, 0)?;
    walk.load_folder("PillarList", PieceList::PillarList, 0)?;
    let unreached_tp = tp_tables
        .into_iter()
        .filter(|(_, t)| !walk.reached_tables.contains(t))
        .map(|(n, _)| n)
        .collect();
    let mut pieces = walk.pieces;
    let folders = read_folders(&ctx)?;
    for fo in &folders {
        for (_, e) in &fo.entries {
            if let FolderEntry::Piece { id } = e
                && !pieces.contains_key(id)
            {
                return Err(ctx.err(&fo.name, format!("editor piece {id} is not in the catalog")));
            }
        }
    }
    read_piece_data(env, piece_data, &mut pieces)?;
    Ok(EnvCatalog {
        env,
        pieces,
        folders,
        shape_names,
        unreached_tp,
        shop,
        roles: code.roles(env).clone(),
    })
}

/// `TrackPieceCatalog::loadPieceData` (§1.5).
fn read_piece_data(
    env: Environment,
    ev: &Evaluated,
    pieces: &mut BTreeMap<u8, Piece>,
) -> Result<(), PiecesError> {
    let path = env.piece_data_path();
    let ctx = Ctx { path: &path, ev };
    let global = |name: &str| -> Result<TableId, PiecesError> {
        ctx.table_global(name)?
            .ok_or_else(|| ctx.err(name, "is missing (the game's count() would fail)"))
    };
    fn piece_mut<'p>(
        pieces: &'p mut BTreeMap<u8, Piece>,
        ctx: &Ctx<'_>,
        id: u8,
        at: &str,
    ) -> Result<&'p mut Piece, PiecesError> {
        pieces
            .get_mut(&id)
            .ok_or_else(|| ctx.err(at, format!("piece {id} is not in the catalog")))
    }
    let combo = global("PieceDataCombo")?;
    for (k, v) in ev.entries(combo) {
        let at = format!("PieceDataCombo[{}]", lua_read::key_text(ev, k));
        let Value::Table(t) = v else {
            return Err(ctx.err(at, "entry is not a table"));
        };
        let f = ctx.fields(t, &at)?;
        let id = ctx.id(&f, 1, &at)?;
        let base = ctx.id(&f, 2, &at)?;
        let parts = [0u8, 1, 2, 3].map(|i| base.wrapping_add(i));
        piece_mut(pieces, &ctx, id, &at)?.combo_parts = Some(parts);
    }
    for name in ["PieceDataStart", "PieceDataCheckpoint", "PieceDataFinish"] {
        let t = global(name)?;
        for (k, v) in ev.entries(t) {
            let at = format!("{name}[{}]", lua_read::key_text(ev, k));
            let Value::Table(e) = v else {
                return Err(ctx.err(at, "entry is not a table"));
            };
            let f = ctx.fields(e, &at)?;
            let id = ctx.id(&f, 1, &at)?;
            let num = |i| f.number_or_zero(i).map_err(|r| ctx.err(&at, r));
            let ground = [num(2)?, num(3)?, num(4)?];
            let raised = [num(5)?, num(6)?, num(7)?];
            let direction = [num(8)?, num(9)?, num(10)?];
            let p = piece_mut(pieces, &ctx, id, &at)?;
            p.ground_offset = ground;
            p.raised_offset = raised;
            p.direction = direction;
            p.marker_entries += 1;
            if f.in_range(11) {
                p.trigger.offset_z = num(11)?;
                if f.in_range(12) {
                    p.trigger.offset_y = num(12)?;
                    if f.in_range(13) {
                        p.trigger.scale_x = num(13)?;
                        if f.in_range(14) {
                            p.trigger.scale_y = num(14)?;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// `loadBlockShop` (§6.1): the shop lists of the three environments.
fn read_block_shop(ev: &Evaluated) -> Result<[Vec<ShopEntry>; 3], PiecesError> {
    let ctx = Ctx {
        path: BLOCK_SHOP_PATH,
        ev,
    };
    let t = ctx
        .table_global("BlockShop")?
        .ok_or_else(|| ctx.err("BlockShop", "is missing"))?;
    let mut lists: [Vec<ShopEntry>; 3] = Default::default();
    for (k, v) in ev.entries(t) {
        let at = format!("BlockShop[{}]", lua_read::key_text(ev, k));
        let Value::Table(row) = v else {
            return Err(ctx.err(at, "row is not a table"));
        };
        let f = ctx.fields(row, &at)?;
        let num = |i| f.number_or_zero(i).map_err(|r| ctx.err(&at, r));
        let piece_id = ctx.id(&f, 1, &at)?;
        let price = (num(2)? >> 12) as i16;
        let list = num(3)? >> 12;
        let environment = Environment::from_index(i64::from(list))
            .ok_or_else(|| ctx.err(&at, format!("environment list {list} is not 0, 1 or 2")))?;
        let unk_02 = (num(4)? >> 12) as u8;
        let name_bytes = f
            .string(ev, 5)
            .map_err(|r| ctx.err(&at, format!("name: {r}")))?;
        let name = lua::latin1(name_bytes);
        let out = &mut lists[environment.index()];
        if out.len() >= MAX_SHOP_ENTRIES {
            return Err(PiecesError::Limit {
                path: BLOCK_SHOP_PATH.to_owned(),
                what: "shop entries in one environment",
                limit: MAX_SHOP_ENTRIES,
            });
        }
        let lock_index = out.len();
        out.push(ShopEntry {
            piece_id,
            price,
            environment,
            unk_02,
            key: name_bytes.to_vec(),
            name,
            model_scale: num(6)? >> 12,
            offset_z: num(7)? >> 12,
            offset_y: num(8)? >> 12,
            offset_x: num(9)? >> 12,
            lock_index,
        });
    }
    Ok(lists)
}

/// The fx32 value `loadBlockModel` makes of a thousandths value: `(int)((double)(v << 12) + 0.5) / 1000`.
pub fn thousandths_to_fx32(v: i32) -> i32 {
    let d = f64::from(v.wrapping_shl(12)) + 0.5;
    (d as i32) / 1000
}

/// Whether piece `id` is locked given the 64 lock bits of its environment (`isBlockLocked`, without the cheat):
/// the bit of the first shop entry with that id; never locked when not in the shop.
pub fn is_locked(env: &EnvCatalog, id: u8, lock_bits: &[bool]) -> bool {
    env.shop_entry(id)
        .and_then(|s| lock_bits.get(s.lock_index).copied())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tpv_names() {
        assert_eq!(parse_tpv("TPV_1x12x1"), Some([1, 12, 1]));
        assert_eq!(parse_tpv("TPV_3x1x2b"), Some([3, 1, 2]));
        assert_eq!(parse_tpv("TPV_3x1"), None);
        assert_eq!(parse_tpv("TPV_3x1x2x4"), None);
    }

    #[test]
    fn collision_names_strip_dup() {
        assert_eq!(
            collision_file("Tracks/Sta/Road0_dup"),
            "graphics/Tracks/Sta/Road.hzc"
        );
        assert_eq!(
            collision_file("Tracks/Sta/Road"),
            "graphics/Tracks/Sta/Road.hzc"
        );
    }

    #[test]
    fn thousandths_round_like_the_game() {
        assert_eq!(thousandths_to_fx32(-2500), -10239);
        assert_eq!(thousandths_to_fx32(1000), 4096);
    }

    #[test]
    fn balloon_variants() {
        let p = Piece {
            id: 1,
            shape_id: 0,
            cost: 1,
            env_cost: 1,
            name1: Some("Base".into()),
            name2: Some("Balloon".into()),
            list: PieceList::TopFolder,
            walk_index: 0,
            tp_name: None,
            combo_parts: None,
            ground_offset: [0; 3],
            raised_offset: [0; 3],
            direction: DEFAULT_DIRECTION,
            trigger: Trigger::default(),
            marker_entries: 0,
        };
        assert_eq!(
            p.raised_models(Environment::Rally),
            [
                "Tracks/Ral/balloon",
                "Tracks/Ral/balloonF",
                "Tracks/Ral/balloonFB"
            ]
        );
        assert_eq!(
            p.ground_model(Environment::Rally).as_deref(),
            Some("Tracks/Ral/Base")
        );
    }
}
