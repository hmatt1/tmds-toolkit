//! The tables that exist only as code in ARM9 overlay 2, read by running the game's own functions with the
//! [`crate::arm`] interpreter (`docs/formats/track-pieces.md` §3). Every address here is pinned to the supported
//! ROM (SHA-1 [`crate::rom::SUPPORTED_SHA1_HEX`], overlay 2 SHA-1 [`OVERLAY2_SHA1_HEX`]) and named after its symbol
//! in the decompilation's `dsd-config/arm9/overlays/ov002/symbols.txt`.

use std::collections::BTreeSet;

use super::{Environment, PiecesError, Shape};
use crate::arm::{self, Function, Memory, Region};
use crate::bytes::{slice, u32_at, usize_from};
use crate::rom::{Overlay, Rom};

/// Overlay 2's id in the ARM9 overlay table.
pub const OVERLAY2_ID: u32 = 2;
/// Its load address.
pub const OVERLAY2_RAM: u32 = 0x020F_FE00;
/// Its size in RAM and, since it is stored uncompressed, in the ROM.
pub const OVERLAY2_SIZE: u32 = 0x2E440;
/// SHA-1 of the overlay file on the supported ROM.
pub const OVERLAY2_SHA1_HEX: &str = "2fc6ea210190f8222cb01a47168ce218e0fc1ace";

/// Number of footprint shapes (`TrackPieceShape0..57`).
pub const SHAPE_COUNT: usize = 58;

/// `TrackPieceShapeN::TrackPieceShapeN` (address, size in bytes), N = 0..57.
pub const SHAPE_CTORS: [(u32, u32); SHAPE_COUNT] = [
    (0x0212_8490, 0x38),
    (0x0212_840C, 0x3C),
    (0x0212_83D0, 0x3C),
    (0x0212_8390, 0x40),
    (0x0212_8350, 0x40),
    (0x0212_8310, 0x40),
    (0x0212_82D0, 0x40),
    (0x0212_828C, 0x44),
    (0x0212_8244, 0x48),
    (0x0212_81FC, 0x48),
    (0x0212_81C0, 0x3C),
    (0x0212_8180, 0x40),
    (0x0212_8140, 0x40),
    (0x0212_80FC, 0x44),
    (0x0212_80B8, 0x44),
    (0x0212_8074, 0x44),
    (0x0212_8030, 0x44),
    (0x0212_7FEC, 0x44),
    (0x0212_7FA8, 0x44),
    (0x0212_7F64, 0x44),
    (0x0212_7F24, 0x40),
    (0x0212_7EE4, 0x40),
    (0x0212_7EA4, 0x40),
    (0x0212_7E64, 0x40),
    (0x0212_7E24, 0x40),
    (0x0212_7DE4, 0x40),
    (0x0212_7DA4, 0x40),
    (0x0212_7D64, 0x40),
    (0x0212_7D20, 0x44),
    (0x0212_7CE0, 0x40),
    (0x0212_7C98, 0x48),
    (0x0212_7C50, 0x48),
    (0x0212_7C10, 0x40),
    (0x0212_7BD0, 0x40),
    (0x0212_7B90, 0x40),
    (0x0212_7B50, 0x40),
    (0x0212_7B0C, 0x44),
    (0x0212_7AD0, 0x3C),
    (0x0212_7A90, 0x40),
    (0x0212_7A4C, 0x44),
    (0x0212_7A08, 0x44),
    (0x0212_79C8, 0x40),
    (0x0212_7988, 0x40),
    (0x0212_7940, 0x48),
    (0x0212_78F4, 0x4C),
    (0x0212_78B0, 0x44),
    (0x0212_786C, 0x44),
    (0x0212_782C, 0x40),
    (0x0212_77EC, 0x40),
    (0x0212_77AC, 0x40),
    (0x0212_7768, 0x44),
    (0x0212_7724, 0x44),
    (0x0212_76E4, 0x40),
    (0x0212_76A0, 0x44),
    (0x0212_765C, 0x44),
    (0x0212_7618, 0x44),
    (0x0212_75D8, 0x40),
    (0x0212_7598, 0x40),
];

/// `s_grid_*`: the grid each shape's `getGrid` must return, N = 0..57.
pub const SHAPE_GRIDS: [u32; SHAPE_COUNT] = [
    0x0212_B7D0,
    0x0212_B7D4,
    0x0212_B7F0,
    0x0212_B8C0,
    0x0212_B848,
    0x0212_BA10,
    0x0212_B9B8,
    0x0212_B86C,
    0x0212_B8F0,
    0x0212_BA30,
    0x0212_B81C,
    0x0212_B7EC,
    0x0212_B878,
    0x0212_B80C,
    0x0212_B854,
    0x0212_BBC0,
    0x0212_B970,
    0x0212_BB84,
    0x0212_B988,
    0x0212_B7FC,
    0x0212_B7E0,
    0x0212_B7E8,
    0x0212_B92C,
    0x0212_B7E4,
    0x0212_B918,
    0x0212_B8A8,
    0x0212_B8B4,
    0x0212_BB18,
    0x0212_B814,
    0x0212_B9F0,
    0x0212_B940,
    0x0212_B958,
    0x0212_B860,
    0x0212_B83C,
    0x0212_B7F4,
    0x0212_B824,
    0x0212_B904,
    0x0212_B9D4,
    0x0212_BA70,
    0x0212_B834,
    0x0212_B89C,
    0x0212_BA94,
    0x0212_BC4C,
    0x0212_B890,
    0x0212_BCB8,
    0x0212_B804,
    0x0212_B82C,
    0x0212_BB4C,
    0x0212_B8E0,
    0x0212_BA50,
    0x0212_BAB8,
    0x0212_BAE8,
    0x0212_BC04,
    0x0212_B8D0,
    0x0212_B884,
    0x0212_B9A0,
    0x0212_B7D8,
    0x0212_B7DC,
];

/// `TrackPieceShape0::getGrid`; shape N's is 12 bytes further per N (`ldr r0, [pc]`; `bx lr`; literal).
pub const GET_GRID_BASE: u32 = 0x0212_86A8;
/// Size of each `getGrid`.
pub const GET_GRID_SIZE: u32 = 12;
/// The vtable of `TrackPieceShape57`; shape N's is at `+ 12 × (57 − N)` (words 0, 0, getGrid). An object points
/// at the vtable + 8.
pub const VTABLE_57: u32 = 0x0212_DD60;
/// `.rodata` range holding every `s_grid_*`.
pub const GRID_RODATA: (u32, u32) = (0x0212_B7D0, 0x0212_BD60);
/// `rotateShapeGrid`'s buffer (`rotatedShapeGrid[0xFC]`): no grid may be larger.
pub const MAX_GRID_BYTES: usize = 0xFC;

/// `trackPieceIsStart`, `IsFinish`, `IsMultilap`, `IsCheckpoint` (address, size).
pub const PREDICATES: [(Role, u32, u32); 4] = [
    (Role::Start, 0x0210_6C90, 0x5C),
    (Role::Finish, 0x0210_6C34, 0x5C),
    (Role::Multilap, 0x0210_6BC0, 0x74),
    (Role::Checkpoint, 0x0210_6A20, 0x1A0),
];
/// `raceSetup` (ARM9 `.bss`, a `RaceSetup*`), read by the predicates.
pub const RACE_SETUP_PTR: u32 = 0x020F_FC58;
/// Offset of `RaceSetup::environment`.
pub const RACE_SETUP_ENVIRONMENT: u32 = 0x20;

/// `__sinit_ov002_track_piece` (address, size).
pub const SINIT_TRACK_PIECE: (u32, u32) = (0x0212_BD6C, 0x4C0);
/// `.p__sinit_ov002_track_piece`: the overlay's static-initializer table entry that must point at it.
pub const SINIT_TABLE_ENTRY: u32 = 0x0212_C718;
/// The `.bss` range the initializer must fill exactly: `s_off_12, 06, 05, 04, 07, 13, 08, 09, 00, 01, 10, 02, 03,
/// 11`, 0x30 bytes each, in that order.
pub const MODEL_OFFSETS_BSS: (u32, u32) = (0x0212_E248, 0x0212_E4E8);
/// `s_off_NN` in `.bss` order, with the unrotated `(sx, sz)` each is used for (`trackPieceUpdateTransform`).
pub const MODEL_OFFSET_TABLES: [(u8, u8, u8); 14] = [
    (12, 5, 5),
    (6, 3, 3),
    (5, 2, 3),
    (4, 2, 2),
    (7, 3, 2),
    (13, 7, 4),
    (8, 3, 1),
    (9, 4, 2),
    (0, 1, 2),
    (1, 1, 3),
    (10, 4, 3),
    (2, 1, 6),
    (3, 2, 1),
    (11, 4, 4),
];

// Fake objects for the interpreter, outside overlay 2 and ARM9 `.bss` (DS main-RAM mirror addresses).
const FAKE_SHAPE: u32 = 0x0280_0000;
const FAKE_PIECE: u32 = 0x0280_1000;
const FAKE_SETUP: u32 = 0x0280_2000;
const FAKE_STACK: u32 = 0x0280_3000;
const STACK_BYTES: usize = 0x100;
/// Byte every writable fake region starts as.
const POISON: u8 = 0xA5;

/// A piece role decided by code (`trackPieceIs*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Start,
    Finish,
    Multilap,
    Checkpoint,
}

impl Role {
    pub const ALL: [Role; 4] = [Role::Start, Role::Finish, Role::Multilap, Role::Checkpoint];

    pub fn name(self) -> &'static str {
        match self {
            Role::Start => "start",
            Role::Finish => "finish",
            Role::Multilap => "multilap",
            Role::Checkpoint => "checkpoint",
        }
    }
}

/// The ids (0..=255) for which each predicate is true, in one environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoleSets {
    pub start: BTreeSet<u8>,
    pub finish: BTreeSet<u8>,
    pub multilap: BTreeSet<u8>,
    pub checkpoint: BTreeSet<u8>,
}

impl RoleSets {
    pub fn get(&self, role: Role) -> &BTreeSet<u8> {
        match role {
            Role::Start => &self.start,
            Role::Finish => &self.finish,
            Role::Multilap => &self.multilap,
            Role::Checkpoint => &self.checkpoint,
        }
    }

    fn get_mut(&mut self, role: Role) -> &mut BTreeSet<u8> {
        match role {
            Role::Start => &mut self.start,
            Role::Finish => &mut self.finish,
            Role::Multilap => &mut self.multilap,
            Role::Checkpoint => &mut self.checkpoint,
        }
    }

    /// The roles of piece `id`.
    pub fn roles_of(&self, id: u8) -> Vec<Role> {
        Role::ALL
            .into_iter()
            .filter(|r| self.get(*r).contains(&id))
            .collect()
    }
}

/// One `s_off_NN` table: the model offset (fx32 raw x, y, z) for each rotation of a shape with this unrotated
/// `(sx, sz)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelOffsetTable {
    /// The `NN` of `s_off_NN`.
    pub index: u8,
    pub sx: u8,
    pub sz: u8,
    pub offsets: [[i32; 3]; 4],
}

/// Everything read from overlay 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeTables {
    /// The 58 shapes, by id.
    pub shapes: Vec<Shape>,
    /// Role predicates per environment (Stadium, Desert, Rally).
    pub roles: [RoleSets; 3],
    /// The 14 model-offset tables, in `.bss` order.
    pub model_offsets: Vec<ModelOffsetTable>,
}

impl CodeTables {
    /// Reads overlay 2 from the ROM (checks of §3.1, including its SHA-1) and extracts the tables.
    pub fn from_rom(rom: &Rom<'_>) -> Result<Self, PiecesError> {
        Self::extract(overlay2(rom)?)
    }

    /// Extracts the tables from overlay 2's bytes (loaded at [`OVERLAY2_RAM`]) without checking their SHA-1:
    /// every function still runs under the interpreter's invariants. For tests with synthetic overlays.
    pub fn extract(image: &[u8]) -> Result<Self, PiecesError> {
        if image.len() != usize_from(OVERLAY2_SIZE) {
            return Err(PiecesError::Overlay(format!(
                "overlay 2 is {} bytes, expected {OVERLAY2_SIZE}",
                image.len()
            )));
        }
        let shapes = (0..SHAPE_COUNT)
            .map(|n| extract_shape(image, n))
            .collect::<Result<Vec<_>, _>>()?;
        check_grids_disjoint(&shapes)?;
        let roles = [
            extract_roles(image, Environment::Stadium)?,
            extract_roles(image, Environment::Desert)?,
            extract_roles(image, Environment::Rally)?,
        ];
        let model_offsets = extract_model_offsets(image)?;
        Ok(Self {
            shapes,
            roles,
            model_offsets,
        })
    }

    /// The shape `getShape(shape_id)` returns: the shape with that id, else shape 0.
    pub fn shape(&self, shape_id: i32) -> Option<&Shape> {
        self.shapes
            .iter()
            .find(|s| i32::from(s.id) == shape_id)
            .or_else(|| self.shapes.first())
    }

    /// The model offset for a shape's unrotated `(sx, sz)` and a rotation (zero when there is no table, and for
    /// 1 × 1) (`trackPieceUpdateTransform`).
    pub fn model_offset(&self, sx: u8, sz: u8, rotation: u8) -> [i32; 3] {
        self.model_offsets
            .iter()
            .find(|t| t.sx == sx && t.sz == sz)
            .and_then(|t| t.offsets.get(usize::from(rotation)).copied())
            .unwrap_or([0; 3])
    }

    pub fn roles(&self, env: Environment) -> &RoleSets {
        &self.roles[env.index()]
    }
}

/// Checks overlay 2's table entry and FAT entry (§3.1).
pub fn check_overlay2_entry(o: &Overlay, file_len: usize) -> Result<(), PiecesError> {
    let fail = |what: String| Err(PiecesError::Overlay(what));
    if o.is_compressed() {
        return fail(
            "overlay 2 is compressed (flags bit 24 set); only the stored form is supported".into(),
        );
    }
    if o.ram_address != OVERLAY2_RAM {
        return fail(format!(
            "overlay 2 loads at {:#010x}, expected {OVERLAY2_RAM:#010x}",
            o.ram_address
        ));
    }
    if o.ram_size != OVERLAY2_SIZE || file_len != usize_from(o.ram_size) {
        return fail(format!(
            "overlay 2: RAM size {:#x}, file {file_len:#x} bytes, expected both {OVERLAY2_SIZE:#x}",
            o.ram_size
        ));
    }
    if !(o.sinit_start..o.sinit_end).contains(&SINIT_TABLE_ENTRY) {
        return fail(format!(
            "overlay 2's static initializers {:#010x}..{:#010x} do not include {SINIT_TABLE_ENTRY:#010x}",
            o.sinit_start, o.sinit_end
        ));
    }
    Ok(())
}

/// Overlay 2's bytes from the ROM, after the §3.1 checks and the SHA-1 pin.
pub fn overlay2<'a>(rom: &Rom<'a>) -> Result<&'a [u8], PiecesError> {
    let mut entries = rom.arm9_overlays().iter().filter(|o| o.id == OVERLAY2_ID);
    let o = entries
        .next()
        .ok_or_else(|| PiecesError::Overlay("no ARM9 overlay 2".into()))?;
    if entries.next().is_some() {
        return Err(PiecesError::Overlay("ARM9 overlay 2 listed twice".into()));
    }
    let file = u16::try_from(o.file_id)
        .ok()
        .and_then(|id| rom.file_by_id(id))
        .ok_or_else(|| PiecesError::Overlay("overlay 2's file is missing".into()))?;
    check_overlay2_entry(o, file.len())?;
    let sha1 = crate::rom::sha1_hex(file);
    if sha1 != OVERLAY2_SHA1_HEX {
        return Err(PiecesError::Overlay(format!(
            "overlay 2 SHA-1 {sha1}, expected {OVERLAY2_SHA1_HEX}"
        )));
    }
    Ok(file)
}

fn ov_word(image: &[u8], addr: u32) -> Option<u32> {
    let off = usize_from(addr.checked_sub(OVERLAY2_RAM)?);
    u32_at(image, off)
}

fn ov_bytes(image: &[u8], addr: u32, len: usize) -> Option<&[u8]> {
    let off = usize_from(addr.checked_sub(OVERLAY2_RAM)?);
    slice(image, off, len)
}

fn function<'a>(image: &'a [u8], start: u32, size: u32) -> Result<Function<'a>, arm::ArmError> {
    Function::new(image, OVERLAY2_RAM, start, size)
}

fn code_err(function: String) -> impl Fn(arm::ArmError) -> PiecesError {
    move |source| PiecesError::Code {
        function: function.clone(),
        source,
    }
}

fn bad_shape(n: usize, what: String) -> PiecesError {
    PiecesError::Overlay(format!("TrackPieceShape{n}: {what}"))
}

fn extract_shape(image: &[u8], n: usize) -> Result<Shape, PiecesError> {
    let (ctor, size) = SHAPE_CTORS[n];
    let name = format!("TrackPieceShape{n}::TrackPieceShape{n}");
    let f = function(image, ctor, size).map_err(code_err(name.clone()))?;
    let mut mem = Memory::new();
    mem.add(Region::writable("TrackPieceShape", FAKE_SHAPE, 12, POISON))
        .map_err(code_err(name.clone()))?;
    let ret = arm::call(&f, &[FAKE_SHAPE], None, &mut mem).map_err(code_err(name))?;
    if ret.r0() != Some(FAKE_SHAPE) {
        return Err(bad_shape(
            n,
            "constructor did not return its object in r0".into(),
        ));
    }
    let obj = mem
        .region("TrackPieceShape")
        .ok_or_else(|| bad_shape(n, "object region lost".into()))?;
    if obj.unwritten() != 0 {
        return Err(bad_shape(
            n,
            format!("constructor left {} of 12 bytes unwritten", obj.unwritten()),
        ));
    }
    let d = obj.data();
    let vptr = u32_at(d, 0).unwrap_or(0);
    let id = u32_at(d, 4).unwrap_or(u32::MAX);
    let (sx, sy, sz, unk_0b) = (d[8], d[9], d[10], d[11]);
    let n32 = u32::try_from(n).unwrap_or(u32::MAX);
    if id != n32 {
        return Err(bad_shape(n, format!("id {id}")));
    }
    if unk_0b > 1 {
        return Err(bad_shape(n, format!("unk_0b = {unk_0b}, expected 0 or 1")));
    }
    let vtable = VTABLE_57 + 12 * (57 - n32);
    if vptr != vtable + 8 {
        return Err(bad_shape(
            n,
            format!("vtable pointer {vptr:#010x}, expected {:#010x}", vtable + 8),
        ));
    }
    let get_grid = GET_GRID_BASE + GET_GRID_SIZE * n32;
    let slot = ov_word(image, vptr).unwrap_or(0);
    if slot != get_grid {
        return Err(bad_shape(
            n,
            format!("vtable slot {slot:#010x}, expected getGrid at {get_grid:#010x}"),
        ));
    }
    let gname = format!("TrackPieceShape{n}::getGrid");
    let g = function(image, get_grid, GET_GRID_SIZE).map_err(code_err(gname.clone()))?;
    let gret = arm::call(&g, &[], None, &mut Memory::new()).map_err(code_err(gname))?;
    let grid_addr = gret.r0().unwrap_or(0);
    if grid_addr != SHAPE_GRIDS[n] {
        return Err(bad_shape(
            n,
            format!(
                "getGrid returns {grid_addr:#010x}, expected {:#010x}",
                SHAPE_GRIDS[n]
            ),
        ));
    }
    let len = usize::from(sx) * usize::from(sy) * usize::from(sz);
    if len == 0 || len > MAX_GRID_BYTES {
        return Err(bad_shape(n, format!("size {sx}×{sy}×{sz}")));
    }
    let end = u64::from(grid_addr) + len as u64;
    if grid_addr < GRID_RODATA.0 || end > u64::from(GRID_RODATA.1) {
        return Err(bad_shape(
            n,
            format!("grid at {grid_addr:#010x} (+{len}) is outside .rodata"),
        ));
    }
    let grid = ov_bytes(image, grid_addr, len)
        .ok_or_else(|| bad_shape(n, "grid outside the overlay".into()))?
        .to_vec();
    Ok(Shape {
        id: u8::try_from(n).unwrap_or(u8::MAX),
        size: [sx, sy, sz],
        unk_0b,
        grid_address: grid_addr,
        grid,
    })
}

fn check_grids_disjoint(shapes: &[Shape]) -> Result<(), PiecesError> {
    let mut spans: Vec<(u32, u32, u8)> = shapes
        .iter()
        .map(|s| {
            let len = u32::try_from(s.grid.len()).unwrap_or(u32::MAX);
            (s.grid_address, s.grid_address.saturating_add(len), s.id)
        })
        .collect();
    spans.sort_unstable();
    for w in spans.windows(2) {
        if w[1].0 < w[0].1 {
            return Err(PiecesError::Overlay(format!(
                "grids of shapes {} and {} overlap",
                w[0].2, w[1].2
            )));
        }
    }
    Ok(())
}

fn predicate_memory(env: Environment, piece: Option<i32>) -> Result<Memory, arm::ArmError> {
    let mut mem = Memory::new();
    mem.add(Region::read_only(
        "raceSetup",
        RACE_SETUP_PTR,
        FAKE_SETUP.to_le_bytes().to_vec(),
    ))?;
    let e = u32::try_from(env.index()).unwrap_or(0);
    mem.add(Region::read_only(
        "RaceSetup::environment",
        FAKE_SETUP + RACE_SETUP_ENVIRONMENT,
        e.to_le_bytes().to_vec(),
    ))?;
    if let Some(id) = piece {
        mem.add(Region::read_only(
            "TrackPiece::id",
            FAKE_PIECE,
            id.to_le_bytes().to_vec(),
        ))?;
    }
    Ok(mem)
}

fn run_predicate(
    image: &[u8],
    role: Role,
    start: u32,
    size: u32,
    env: Environment,
    piece: Option<i32>,
) -> Result<bool, PiecesError> {
    let name = format!(
        "trackPieceIs{} (environment {}, id {})",
        match role {
            Role::Start => "Start",
            Role::Finish => "Finish",
            Role::Multilap => "Multilap",
            Role::Checkpoint => "Checkpoint",
        },
        env.index(),
        piece.map_or_else(|| "NULL".to_owned(), |k| k.to_string())
    );
    let f = function(image, start, size).map_err(code_err(name.clone()))?;
    let mut mem = predicate_memory(env, piece).map_err(code_err(name.clone()))?;
    let arg = if piece.is_some() { FAKE_PIECE } else { 0 };
    let ret = arm::call(&f, &[arg], None, &mut mem).map_err(code_err(name.clone()))?;
    match ret.r0() {
        Some(0) => Ok(false),
        Some(1) => Ok(true),
        other => Err(PiecesError::Overlay(format!(
            "{name} returned {other:?}, expected 0 or 1"
        ))),
    }
}

fn extract_roles(image: &[u8], env: Environment) -> Result<RoleSets, PiecesError> {
    let mut sets = RoleSets::default();
    for (role, start, size) in PREDICATES {
        for k in 0..=255u8 {
            if run_predicate(image, role, start, size, env, Some(i32::from(k)))? {
                sets.get_mut(role).insert(k);
            }
        }
        // The editor's arrow (id −1) and a NULL piece are never anything.
        for piece in [Some(-1), None] {
            if run_predicate(image, role, start, size, env, piece)? {
                return Err(PiecesError::Overlay(format!(
                    "{} is true for {piece:?} in environment {}",
                    role.name(),
                    env.index()
                )));
            }
        }
    }
    Ok(sets)
}

fn extract_model_offsets(image: &[u8]) -> Result<Vec<ModelOffsetTable>, PiecesError> {
    let (start, size) = SINIT_TRACK_PIECE;
    let entry = ov_word(image, SINIT_TABLE_ENTRY).unwrap_or(0);
    if entry != start {
        return Err(PiecesError::Overlay(format!(
            "static-initializer entry at {SINIT_TABLE_ENTRY:#010x} is {entry:#010x}, expected {start:#010x}"
        )));
    }
    let name = "__sinit_ov002_track_piece".to_owned();
    let f = function(image, start, size).map_err(code_err(name.clone()))?;
    let (lo, hi) = MODEL_OFFSETS_BSS;
    let bss_len = usize_from(hi - lo);
    let mut mem = Memory::new();
    mem.add(Region::writable("s_off", lo, bss_len, POISON))
        .map_err(code_err(name.clone()))?;
    mem.add(Region::writable("stack", FAKE_STACK, STACK_BYTES, POISON))
        .map_err(code_err(name.clone()))?;
    let sp = FAKE_STACK + u32::try_from(STACK_BYTES).unwrap_or(0);
    arm::call(&f, &[], Some(sp), &mut mem).map_err(code_err(name))?;
    let bss = mem
        .region("s_off")
        .ok_or_else(|| PiecesError::Overlay("s_off region lost".into()))?;
    if bss.unwritten() != 0 {
        return Err(PiecesError::Overlay(format!(
            "__sinit_ov002_track_piece left {} of {bss_len} bytes of {lo:#010x}..{hi:#010x} unwritten",
            bss.unwritten()
        )));
    }
    let d = bss.data();
    let word = |at: usize| u32_at(d, at).map(|w| w as i32).unwrap_or(0);
    Ok(MODEL_OFFSET_TABLES
        .iter()
        .enumerate()
        .map(|(k, &(index, sx, sz))| {
            let mut offsets = [[0i32; 3]; 4];
            for (r, v) in offsets.iter_mut().enumerate() {
                for (c, x) in v.iter_mut().enumerate() {
                    *x = word(k * 0x30 + r * 12 + c * 4);
                }
            }
            ModelOffsetTable {
                index,
                sx,
                sz,
                offsets,
            }
        })
        .collect())
}
