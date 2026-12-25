//! Placement (`docs/formats/tracks.md` §3, §5.1, §5.2): grid to world, models, matrices, pillars (with the Rally
//! piece 45 rule), the Rally piece 57 order, the grid fill, the `_dup` collision variants, roles, checkpoint
//! numbers and trigger matrices, all in the game's fx32 arithmetic.

use std::collections::{BTreeMap, BTreeSet};

use super::TrackError;
use super::fx::{self, Mtx43};
use super::source::env_short;
use super::table::{GRID_SIZE, MAX_PIECES, TrackTable};
use super::wear::{self, OwnPieces, ShapeSource, Wears, Worn};
use crate::bytes::{slice, u32_at, usize_from};
use crate::pieces::code::{OVERLAY2_RAM, OVERLAY2_SIZE};
use crate::pieces::{Catalog, EnvCatalog, Environment, Piece, Role, model_file};
use crate::rom::Rom;

/// `pieceYOffsetByEnvironment` (overlay 2 `.rodata`, three fx32), read by `trackLoaderLoadTrack`.
pub const Y_OFFSETS_ADDR: u32 = 0x0212_BD60;
/// `s_unk_0212b64c`: the pillar part heights in cells, four `u8`, read by `trackPieceCreatePillars`.
pub const PILLAR_HEIGHTS_ADDR: u32 = 0x0212_B64C;
/// `s_unk_0212b654`: the Y angle of each rotation, four fx32 radians, read by `trackPieceLoadModel`.
pub const ROTATION_ANGLES_ADDR: u32 = 0x0212_B654;
/// `0x59A`: added to every piece's and pillar's y (§3.1; fx32 raw, world units).
pub const BASE_Y: i32 = 0x59A;
/// Cell size in x and z (32.0) and in y (8.0), fx32.
pub const CELL_XZ: i32 = 0x20000;
pub const CELL_Y: i32 = 0x8000;
/// Raised means y above this (1.0, fx32 raw world units) and a `name2` (`trackPieceSetPosition`).
pub const RAISED_ABOVE: i32 = 0x1000;
/// The Rally piece moved to the front of the order (§3.3) and the piece whose pillars stop on it (§3.2).
pub const RALLY_FIRST_ID: u8 = 0x39;
pub const RALLY_PILLAR_STOP_ID: u8 = 0x2D;
/// Stadium checkpoint piece with the fixed trigger tilt (§5.2).
pub const TILTED_CHECKPOINT_ID: u8 = 0x81;
/// Collision variants per id: `seen[9]` in `raceTrackFillGrid`.
pub const DUP_SLOTS: usize = 9;
/// Grid cells (20 × 20 × 20).
pub const GRID_CELLS: usize = 8000;
/// Byte offset into `RaceTrack::grid` that `pieces[255]` aliases (`pieces` at 0x60, `grid` at 0x25C):
/// `0x60 + 255 × 4 − 0x25C`, i.e. cells `[1][5][12..=15]` (§3.5).
pub const PHANTOM_GRID_OFFSET: usize = 0x200;

/// The overlay 2 constants placement reads (§3.1, §3.2), read from the ROM at run time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackCode {
    /// `pieceYOffsetByEnvironment` by environment (fx32 raw, world units).
    pub y_offset: [i32; 3],
    /// `s_unk_0212b654`: the Y angle of rotations 0..3 (fx32 raw, radians).
    pub rotation_angles: [i32; 4],
    /// `s_unk_0212b64c`: pillar part heights in cells.
    pub pillar_heights: [u8; 4],
}

impl TrackCode {
    /// Reads the constants from overlay 2 (SHA-1 pinned, [`crate::pieces::code::overlay2`]).
    pub fn from_rom(rom: &Rom<'_>) -> Result<Self, TrackError> {
        Self::from_overlay(crate::pieces::code::overlay2(rom)?)
    }

    /// Reads the constants from overlay 2's bytes (loaded at [`OVERLAY2_RAM`]).
    pub fn from_overlay(image: &[u8]) -> Result<Self, TrackError> {
        if image.len() != usize_from(OVERLAY2_SIZE) {
            return Err(TrackError::Overlay(format!(
                "overlay 2 is {} bytes, expected {OVERLAY2_SIZE}",
                image.len()
            )));
        }
        let at = |addr: u32| usize_from(addr - OVERLAY2_RAM);
        let word = |addr: u32| {
            u32_at(image, at(addr))
                .map(|w| w as i32)
                .ok_or_else(|| TrackError::Overlay(format!("{addr:#010x} is outside overlay 2")))
        };
        let mut y_offset = [0; 3];
        for (i, v) in y_offset.iter_mut().enumerate() {
            *v = word(Y_OFFSETS_ADDR + 4 * i as u32)?;
        }
        let mut rotation_angles = [0; 4];
        for (i, v) in rotation_angles.iter_mut().enumerate() {
            *v = word(ROTATION_ANGLES_ADDR + 4 * i as u32)?;
        }
        let h = slice(image, at(PILLAR_HEIGHTS_ADDR), 4)
            .ok_or_else(|| TrackError::Overlay("pillar heights outside overlay 2".into()))?;
        Ok(Self {
            y_offset,
            rotation_angles,
            pillar_heights: [h[0], h[1], h[2], h[3]],
        })
    }

    fn rotation_matrix(&self, rotation: u8) -> Result<Mtx43, TrackError> {
        let a = *self
            .rotation_angles
            .get(usize::from(rotation))
            .ok_or_else(|| TrackError::Math(format!("rotation {rotation} has no angle")))?;
        let (s, c) = fx::sin_cos_folded(a).ok_or_else(|| {
            TrackError::Math(format!("angle {a:#x} indexes outside the sine table"))
        })?;
        Ok(Mtx43::rot_y(s, c))
    }
}

/// Options a viewer chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlaceOptions {
    /// `TrackScene::balloonVariant` 0..2 (§3.2): `balloon`/`zeppelin` raised models become `<word>`, `<word>F`,
    /// `<word>FB`. Values above 2 act as 0, as in the game.
    pub balloon_variant: u8,
}

/// The 20 × 20 × 20 grid, `[y][x][z]`, each cell a piece index or [`Grid::EMPTY`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grid {
    pub cells: Vec<u8>,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            cells: vec![Self::EMPTY; GRID_CELLS],
        }
    }
}

impl Grid {
    pub const EMPTY: u8 = 0xFF;

    fn index(x: i32, y: i32, z: i32) -> Option<usize> {
        let n = i32::from(GRID_SIZE);
        ((0..n).contains(&x) && (0..n).contains(&y) && (0..n).contains(&z))
            .then(|| usize::try_from((y * n + x) * n + z).ok())
            .flatten()
    }

    /// The value of grid cell (x, y, z), `None` outside the grid.
    pub fn get(&self, x: i32, y: i32, z: i32) -> Option<u8> {
        Self::index(x, y, z).and_then(|i| self.cells.get(i).copied())
    }

    fn set(&mut self, x: i32, y: i32, z: i32, v: u8) -> bool {
        match Self::index(x, y, z).and_then(|i| self.cells.get_mut(i)) {
            Some(c) => {
                *c = v;
                true
            }
            None => false,
        }
    }

    /// The four grid bytes the game reads as `pieces[255]` ([`PHANTOM_GRID_OFFSET`]), little endian.
    pub fn phantom_word(&self) -> u32 {
        u32_at(&self.cells, PHANTOM_GRID_OFFSET).unwrap_or(0)
    }
}

/// One pillar part (`TrackPiece(comboParts[i], pos, rotation)`, §3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pillar {
    /// The part's piece id (`comboParts[bit]`).
    pub id: u8,
    /// The bit of the height it stands for (0..3: 1, 2, 4, 8 cells by [`TrackCode::pillar_heights`]).
    pub bit: u8,
    /// Its bottom row, in grid cells above row 0.
    pub base: i32,
    /// Its height in grid cells.
    pub height: u8,
    /// Position: the parent's x and z, y = `T(base · 0x8000) + 0x59A` (fx32 raw, world units).
    pub position: [i32; 3],
    pub raised: bool,
    /// Model name as the game builds it (`Tracks/<env>/<name>`).
    pub model: String,
    pub low_model: Option<String>,
    /// Model matrix: the parent's rotation, translation = position + the part's model offset.
    pub matrix: Mtx43,
    /// The collision resource `<model><dup>_dup` (the parent's dup index); its `.hzc` is the model's own.
    pub collision_name: Option<String>,
}

/// How `raceTrackFillGrid` chose a piece's collision variant (§3.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DupOutcome {
    /// The only piece with its id: variant 0.
    Unique,
    /// Same-id neighbours found: the lowest variant they do not use.
    Chosen,
    /// No same-id neighbour (always so for the piece at index 0, whose cells are skipped): variant 0.
    NoNeighbour,
    /// All nine variants taken by neighbours: the game sets none (no collision name; the index stays 0).
    Exhausted,
}

/// The game's out-of-range read in `raceTrackFindNeighboursOfKind` (§3.5): an empty cell (`0xFF`) of the
/// piece's layer is looked up as `pieces[255]`, past the 127-entry array, which aliases four grid bytes
/// ([`Grid::phantom_word`]) compared with the piece's address. Modelled as "never equal".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhantomRead {
    /// Empty cells of the piece's layer compared through `pieces[255]`.
    pub reads: u32,
}

/// A piece's collision variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DupIndex {
    /// `TrackPiece::dupIndex` (0..8).
    pub index: u8,
    pub outcome: DupOutcome,
    /// Pieces with the same id, this one included.
    pub same_id: usize,
    /// `seen[0..9]`: variants used by same-id neighbours.
    pub seen: [bool; DUP_SLOTS],
    pub phantom: PhantomRead,
}

/// A piece of the track, as `raceTrackLoad` leaves it (§3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedPiece {
    /// Index among the file's `TrackPiece` rows (file order).
    pub file_index: usize,
    /// The row's position in the `Track` walk.
    pub row: usize,
    pub id: u8,
    pub rotation: u8,
    /// The file's grid cell.
    pub cell: [u8; 3],
    /// Position, §3.1 (fx32 raw, world units; without the model offset).
    pub position: [i32; 3],
    /// `trackPieceGetGridPos` of the position, in grid cells (equal to `cell` for the ROM's tables).
    pub grid_pos: [u8; 3],
    /// The shape `getShape(shapeId)` gives.
    pub shape_id: u8,
    pub raised: bool,
    /// Model name as the game builds it: `Tracks/<env>/<name>` (lower-case env; VFS lookups ignore case). With a look of one's own its name, which no
    /// file of the game has ([`Placement::own_look`]).
    pub model: String,
    /// `<model>_low`, when the caller's `model_exists` says it exists.
    pub low_model: Option<String>,
    /// Both of them as the game has them, if one of them is a look of one's own ([`PlacedPiece::games_models`]).
    pub instead_of: Option<(String, Option<String>)>,
    /// Model matrix: rotation about Y from the sine table, translation = position + model offset.
    pub matrix: Mtx43,
    /// Whether the piece had pillars when loaded, so `raceTrackFillGrid` wrote its pillar layers.
    pub pillar_layers: bool,
    /// The final pillar parts (after the Rally piece 45 rule).
    pub pillars: Vec<Pillar>,
    /// Times the grid fill rebuilt the pillars (`trackPieceUpdatePillars(.., TRUE)`, Rally piece 45 over 57).
    pub pillar_rebuilds: u32,
    /// Occupied cells of its footprint (as written to the grid).
    pub footprint_cells: Vec<[u8; 3]>,
    /// Pillar-layer cells written to the grid.
    pub pillar_cells: Vec<[u8; 3]>,
    /// Pillar-layer cells not written because they hold a piece 57 (Rally piece 45).
    pub cells_over_57: Vec<[u8; 3]>,
    pub dup: DupIndex,
    /// `<model><dup>_dup` (`trackPieceSetDupCollision`); `None` when the game sets none.
    pub collision_name: Option<String>,
    /// What it is driven on as: 0 the game's block, else one of the own kinds, counted from 1 ([`super::wear::OwnPieces::kinds`]).
    pub kind: u8,
    /// The block of one's own that it wears, an index into [`super::wear::OwnPieces::blocks`], whether that is driven on or only seen.
    pub wears: Option<usize>,
    /// It stands raised, and the game has a shape of its own for that.
    pub is_on_raised_shape: bool,
    /// Roles by the environment's predicates.
    pub roles: Vec<Role>,
    /// `checkpointNumber` (§5.1): checkpoints 0.., a multilap start the next one; `None` for 0xFF.
    pub checkpoint_number: Option<u8>,
}

impl PlacedPiece {
    pub fn has_role(&self, r: Role) -> bool {
        self.roles.contains(&r)
    }

    /// The game's models of this piece, whatever look it wears.
    pub fn games_models(&self) -> (&String, &Option<String>) {
        let both = self.instead_of.as_ref();
        both.map_or((&self.model, &self.low_model), |(m, low)| (m, low))
    }
}

/// What a trigger is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    /// `cp<number>` on a checkpoint piece.
    Checkpoint { number: u8 },
    /// `finish` on every finish or multilap piece.
    Finish,
}

/// A trigger as `raceTrackMakeCheckpoints` / `raceTrackMakeFinishLine` build it (§5.2): the region is ±0.55
/// along rows 0 and 1 of the matrix around its translation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerBox {
    pub kind: TriggerKind,
    /// The game's trigger name (`cp0`, ..., `finish`).
    pub name: String,
    /// Index of the piece in [`Placement::pieces`].
    pub piece: usize,
    /// The trigger's world matrix (fx32 raw): row 0 along its width and row 1 along its height, both times the
    /// piece's trigger scales, row 3 its centre.
    pub matrix: Mtx43,
}

/// A cell written by more than one piece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellOverlap {
    pub cell: [u8; 3],
    /// The pieces (indices into [`Placement::pieces`]) that wrote it, in write order; the last one holds it.
    pub pieces: Vec<usize>,
}

/// The placed track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub environment: Environment,
    /// Pieces in the game's order (§3.3: Rally puts every piece 57 first).
    pub pieces: Vec<PlacedPiece>,
    pub grid: Grid,
    /// The start piece (§5.1): the first start or multilap piece.
    pub start: Option<usize>,
    /// Every finish or multilap piece, in order.
    pub finish: Vec<usize>,
    /// Checkpoint pieces in number order (the multilap start, when numbered, is not among them).
    pub checkpoints: Vec<usize>,
    /// `RaceTrack::checkpointCount`, the multilap start included.
    pub checkpoint_count: u8,
    /// Finish lines first, then checkpoints, as `RaceState::restart` makes them.
    pub triggers: Vec<TriggerBox>,
    /// Cells written by more than one piece.
    pub overlaps: Vec<CellOverlap>,
    /// [`Grid::phantom_word`] at the time of the dup pass (the final grid).
    pub phantom_word: u32,
    /// Whether the piece at index 0 has a same-id piece within the 3 × 3 window of one of its cells on its own
    /// layer (it would have found it without the index-0 quirk, §3.5).
    pub index0_has_same_id_neighbour: bool,
    /// The blocks of one's own on it.
    pub own: OwnPieces,
}

impl Placement {
    /// How many bytes of the game's files its blocks need while it is loaded: each model once, however often it stands there, and each shape once per collision
    /// variant. `size`: of a file, by its path. Of one's own only the shapes count: a look is no file of the DS. What that means for the
    /// original game: [`Placement::game_memory`].
    pub fn bytes_to_load(&self, size: &dyn Fn(&str) -> usize) -> usize {
        let (mut models, mut shapes) = (BTreeSet::new(), BTreeSet::new());
        for p in &self.pieces {
            models.extend([Some(&p.model), p.low_model.as_ref()].into_iter().flatten());
            shapes.extend(&p.collision_name);
            for l in &p.pillars {
                models.extend([Some(&l.model), l.low_model.as_ref()].into_iter().flatten());
                shapes.extend(&l.collision_name);
            }
        }
        let models = models.into_iter();
        let models = models
            .filter(|m| !wear::is_own_look(m))
            .map(|m| size(&model_file(m)));
        let shapes = shapes.into_iter().map(|s| match self.shape_source(s) {
            ShapeSource::Own(shape) => shape.bytes().len(),
            ShapeSource::Game(path) => size(&path),
        });
        models.chain(shapes).sum()
    }

    /// Whether ten or more blocks of one kind are so close together that one of them gets no shape ([`DupOutcome::Exhausted`]). The game then fails as soon as
    /// the car comes near it (collision.md 10).
    pub fn has_block_without_shape(&self) -> bool {
        let mut all = self.pieces.iter();
        all.any(|p| p.dup.outcome == DupOutcome::Exhausted)
    }

    /// Highest collision variant.
    pub fn max_dup_index(&self) -> u8 {
        self.pieces.iter().map(|p| p.dup.index).max().unwrap_or(0)
    }

    /// Inclusive bounds over every written footprint and pillar cell, `None` for an empty track.
    pub fn bounds(&self) -> Option<([u8; 3], [u8; 3])> {
        let mut it = self
            .pieces
            .iter()
            .flat_map(|p| p.footprint_cells.iter().chain(&p.pillar_cells));
        let first = *it.next()?;
        Some(it.fold((first, first), |(lo, hi), c| {
            (
                std::array::from_fn(|i| lo[i].min(c[i])),
                std::array::from_fn(|i| hi[i].max(c[i])),
            )
        }))
    }

    /// Whether the phantom word could be a main-RAM address (`0x02000000..0x02400000`). A piece address is
    /// there, so only then could the game's out-of-range compare ever be true.
    pub fn phantom_could_alias(&self) -> bool {
        (0x0200_0000..0x0240_0000).contains(&self.phantom_word)
    }
}

/// Model name for a piece (§3.2): `name1` (or `name2` without one) when not raised, else `name2` with the
/// balloon/zeppelin variants.
fn model_name(env: Environment, p: &Piece, raised: bool, balloon_variant: u8) -> Option<String> {
    let dir = format!("Tracks/{}/", env_short(env));
    let name = if raised {
        let n2 = p.name2.as_deref()?;
        let mut name = n2.to_owned();
        for word in ["balloon", "zeppelin"] {
            if n2.eq_ignore_ascii_case(word) {
                name = match balloon_variant {
                    1 => format!("{word}F"),
                    2 => format!("{word}FB"),
                    _ => word.to_owned(),
                };
            }
        }
        name
    } else {
        p.name1.clone().or_else(|| p.name2.clone())?
    };
    Some(format!("{dir}{name}"))
}

/// Grid to world for one axis (§3.1): `T(F(M(g, cell)))`.
fn grid_axis(raw: i32, cell: i32) -> i32 {
    fx::trunc_half(fx::floor(fx::mul(raw, cell)))
}

/// `trackPieceGetGridPos`.
fn grid_pos(path: &str, i: usize, row: usize, pos: [i32; 3]) -> Result<[u8; 3], TrackError> {
    let cells = [CELL_XZ, CELL_Y, CELL_XZ];
    let mut out = [0u8; 3];
    for a in 0..3 {
        let g = fx::div(pos[a], cells[a]).map(|v| v >> 12);
        out[a] = g
            .and_then(|g| u8::try_from(g).ok())
            .filter(|&g| g < GRID_SIZE)
            .ok_or_else(|| TrackError::Placement {
                path: path.to_owned(),
                piece: i,
                row,
                reason: format!("grid position {g:?} on axis {a} is outside 0..19"),
            })?;
    }
    Ok(out)
}

/// Everything about one placed body (piece or pillar part) that `trackPieceSetPosition` computes.
struct Body {
    position: [i32; 3],
    grid_pos: [u8; 3],
    shape_id: u8,
    raised: bool,
    model: String,
    low_model: Option<String>,
    matrix: Mtx43,
}

struct Ctx<'a> {
    path: &'a str,
    env: Environment,
    cat: &'a Catalog,
    envcat: &'a EnvCatalog,
    code: &'a TrackCode,
    options: PlaceOptions,
    model_exists: &'a dyn Fn(&str) -> bool,
}

impl Ctx<'_> {
    fn err(&self, piece: usize, row: usize, reason: impl Into<String>) -> TrackError {
        TrackError::Placement {
            path: self.path.to_owned(),
            piece,
            row,
            reason: reason.into(),
        }
    }

    fn body(
        &self,
        i: usize,
        row: usize,
        id: u8,
        rotation: u8,
        position: [i32; 3],
    ) -> Result<(Body, &Piece), TrackError> {
        let p = self.envcat.pieces.get(&id).ok_or_else(|| {
            self.err(
                i,
                row,
                format!("piece id {id} is not in the {} catalog", self.env.name()),
            )
        })?;
        let grid_pos = grid_pos(self.path, i, row, position)?;
        let raised = position[1] > RAISED_ABOVE && p.name2.is_some();
        let model = model_name(self.env, p, raised, self.options.balloon_variant)
            .ok_or_else(|| self.err(i, row, format!("piece {id} has no model name")))?;
        let low = crate::pieces::low_model(&model);
        let low_model = (self.model_exists)(&low).then_some(low);
        let shape = self
            .cat
            .shape(p)
            .ok_or_else(|| self.err(i, row, "overlay 2 has no shapes"))?;
        let mut matrix = self.code.rotation_matrix(rotation)?;
        matrix.m[3] = fx::add3(position, self.cat.model_offset(p, rotation));
        Ok((
            Body {
                position,
                grid_pos,
                shape_id: shape.id,
                raised,
                model,
                low_model,
                matrix,
            },
            p,
        ))
    }
}

/// The parts of a piece's state the pillar rule reads.
struct State {
    id: u8,
    rotation: u8,
    position: [i32; 3],
    grid_y: u8,
    raised: bool,
    combo: Option<[u8; 4]>,
}

/// `trackPieceCreatePillars` (§3.2) against the current grid and pieces.
fn create_pillars(
    ctx: &Ctx<'_>,
    i: usize,
    row: usize,
    me: &State,
    grid: &Grid,
    pieces: &[State],
) -> Result<Vec<Pillar>, TrackError> {
    let Some(parts) = me.combo else {
        return Ok(Vec::new());
    };
    let mut base: i32 = 0;
    let mut grid_y = me.grid_y;
    if grid_y > 15 || grid_y == 0 {
        return Ok(Vec::new());
    }
    if me.id == RALLY_PILLAR_STOP_ID && ctx.env == Environment::Rally {
        for y in (0..=i32::from(me.grid_y)).rev() {
            let pos = [me.position[0], fx::trunc_half(y * CELL_Y), me.position[2]];
            // raceTrackGetPieceAt: roundFx32(FX_Div(pos, cell)) on each axis.
            let c = [
                fx::div(pos[0], CELL_XZ).map(fx::round),
                fx::div(pos[1], CELL_Y).map(fx::round),
                fx::div(pos[2], CELL_XZ).map(fx::round),
            ];
            let [Some(cx), Some(cy), Some(cz)] = c else {
                return Err(ctx.err(i, row, "pillar scan: division by zero"));
            };
            let cell = grid.get(cx, cy, cz).ok_or_else(|| {
                ctx.err(
                    i,
                    row,
                    format!("pillar scan cell ({cx}, {cy}, {cz}) is outside the grid"),
                )
            })?;
            if cell == Grid::EMPTY {
                continue;
            }
            let found = pieces
                .get(usize::from(cell))
                .ok_or_else(|| ctx.err(i, row, format!("grid holds unknown piece index {cell}")))?;
            if found.id != RALLY_FIRST_ID {
                continue;
            }
            if y == 1 {
                return Ok(Vec::new());
            }
            if found.position[1].wrapping_add(CELL_Y) >= me.position[1] {
                return Ok(Vec::new());
            }
            let diff = i32::from(me.grid_y) - y;
            if diff == 1 {
                return Ok(Vec::new());
            }
            grid_y = (diff - 1) as u8;
            base = y + 1;
            // The following `y == 1` adjustment in the game is dead code (y == 1 returned above).
            break;
        }
    }
    let mut out = Vec::new();
    let mut h = grid_y;
    for bit in 0..4u8 {
        if h & 1 != 0 {
            let id = parts[usize::from(bit)];
            let pos = [
                me.position[0],
                fx::trunc_half(base.wrapping_mul(CELL_Y)).wrapping_add(BASE_Y),
                me.position[2],
            ];
            let (body, info) = ctx.body(i, row, id, me.rotation, pos)?;
            if body.raised && info.combo_parts.is_some() {
                return Err(ctx.err(
                    i,
                    row,
                    format!("pillar part {id} is raised and has pillars of its own (the game would recurse)"),
                ));
            }
            let height = ctx.code.pillar_heights[usize::from(bit)];
            out.push(Pillar {
                id,
                bit,
                base,
                height,
                position: body.position,
                raised: body.raised,
                model: body.model,
                low_model: body.low_model,
                matrix: body.matrix,
                collision_name: None,
            });
            base = base.wrapping_add(i32::from(height));
        }
        h >>= 1;
    }
    Ok(out)
}

/// Places a track (§3, §5.1, §5.2).
///
/// `model_exists(name)` answers whether `graphics/<name>.nsbmd` exists (for the `_low` models; the game's
/// `modelExists`); pass `&|_| false` to skip low models.
///
/// # Errors
/// [`TrackError::Limit`] for more than [`MAX_PIECES`] rows (checked first; so a piece index is never
/// [`Grid::EMPTY`]). [`TrackError::Placement`] for a row whose `id`, `rotation` or `cell` disagrees with its `raw`
/// numbers (only possible in a table not made by [`super::read_track_table`]), ids missing from the environment's catalog, grid positions or footprint and
/// pillar cells outside the grid, and pillar parts that would recurse; [`TrackError::Math`] for an angle
/// outside the sine table.
pub fn place(
    path: &str,
    table: &TrackTable,
    catalog: &Catalog,
    code: &TrackCode,
    options: PlaceOptions,
    model_exists: &dyn Fn(&str) -> bool,
) -> Result<Placement, TrackError> {
    let none = Wears::default();
    place_wearing(path, table, catalog, code, options, model_exists, &none)
}

/// [`place`] with blocks of one's own on some of the pieces. Everything about them is as with the game's block whose number they wear, but the
/// names of their shapes, and that neighbours are counted by kind ([`super::wear`]).
///
/// # Errors
/// As [`place`], and for a piece that wears a block which stands for another one.
pub fn place_wearing(
    path: &str,
    table: &TrackTable,
    catalog: &Catalog,
    code: &TrackCode,
    options: PlaceOptions,
    model_exists: &dyn Fn(&str) -> bool,
    wears: &Wears,
) -> Result<Placement, TrackError> {
    if table.pieces.len() > MAX_PIECES {
        return Err(TrackError::Limit {
            path: path.to_owned(),
            what: "TrackPiece rows",
            limit: MAX_PIECES,
        });
    }
    let env = table.environment;
    let ctx = Ctx {
        path,
        env,
        cat: catalog,
        envcat: catalog.env(env),
        code,
        options,
        model_exists,
    };

    // trackLoaderLoadTrack: every piece row in file order, pillars built against the empty race grid.
    struct Loaded {
        file_index: usize,
        row: usize,
        id: u8,
        rotation: u8,
        cell: [u8; 3],
        body: Body,
        combo: Option<[u8; 4]>,
        pillars: Vec<Pillar>,
        is_on_raised_shape: bool,
    }
    let empty = Grid::default();
    let mut loaded = Vec::with_capacity(table.pieces.len());
    for (k, r) in table.pieces.iter().enumerate() {
        if !r.matches_raw() {
            return Err(ctx.err(
                k,
                r.row,
                format!(
                    "id {}, rotation {}, cell {:?} are not what the row's raw numbers {:?} give",
                    r.id, r.rotation, r.cell, r.raw
                ),
            ));
        }
        let off = code.y_offset[r.environment_at_row.index()];
        let position = [
            grid_axis(r.raw[2], CELL_XZ),
            grid_axis(r.raw[3], CELL_Y)
                .wrapping_add(BASE_Y)
                .wrapping_add(off),
            grid_axis(r.raw[4], CELL_XZ),
        ];
        let (body, info) = ctx.body(k, r.row, r.id, r.rotation, position)?;
        wear::check(wears, env, k, r.id, &|why| ctx.err(k, r.row, why))?;
        let combo = info.combo_parts;
        let is_on_raised_shape = body.raised && !info.has_one_shape();
        let state = State {
            id: r.id,
            rotation: r.rotation,
            position,
            grid_y: body.grid_pos[1],
            raised: body.raised,
            combo,
        };
        let pillars = if state.raised && combo.is_some() {
            create_pillars(&ctx, k, r.row, &state, &empty, &[])?
        } else {
            Vec::new()
        };
        loaded.push(Loaded {
            file_index: k,
            row: r.row,
            id: r.id,
            rotation: r.rotation,
            cell: r.cell,
            body,
            combo,
            pillars,
            is_on_raised_shape,
        });
    }

    // raceTrackLoad: Rally puts every piece 57 first, then the rest, each in file order.
    if env == Environment::Rally {
        let (mut first, rest): (Vec<Loaded>, Vec<Loaded>) =
            loaded.into_iter().partition(|l| l.id == RALLY_FIRST_ID);
        first.extend(rest);
        loaded = first;
    }

    let states: Vec<State> = loaded
        .iter()
        .map(|l| State {
            id: l.id,
            rotation: l.rotation,
            position: l.body.position,
            grid_y: l.body.grid_pos[1],
            raised: l.body.raised,
            combo: l.combo,
        })
        .collect();

    // raceTrackFillGrid.
    let mut grid = Grid::default();
    let mut claims: BTreeMap<[u8; 3], Vec<usize>> = BTreeMap::new();
    struct Filled {
        footprint: Vec<[u8; 3]>,
        pillar_cells: Vec<[u8; 3]>,
        over_57: Vec<[u8; 3]>,
        rebuilds: u32,
        pillar_layers: bool,
    }
    let mut fill: Vec<Filled> = Vec::new();
    for i in 0..loaded.len() {
        let (row, id, rotation, grid_p) = {
            let l = &loaded[i];
            (l.row, l.id, l.rotation, l.body.grid_pos)
        };
        let idx = u8::try_from(i).map_err(|_| ctx.err(i, row, "more than 255 pieces"))?;
        let info = ctx
            .envcat
            .pieces
            .get(&id)
            .ok_or_else(|| ctx.err(i, row, "piece left the catalog"))?;
        let shape = catalog
            .shape(info)
            .ok_or_else(|| ctx.err(i, row, "overlay 2 has no shapes"))?;
        let rotated = shape
            .rotate(rotation)
            .ok_or_else(|| ctx.err(i, row, format!("rotation {rotation} is above 3")))?;
        let [w, _, depth] = rotated.size.map(i32::from);
        let sy = i32::from(shape.sy());
        let [gx, gy, gz] = grid_p.map(i32::from);
        let written = |grid: &mut Grid,
                       claims: &mut BTreeMap<[u8; 3], Vec<usize>>,
                       x: i32,
                       y: i32,
                       z: i32|
         -> Result<[u8; 3], TrackError> {
            if !grid.set(x, y, z, idx) {
                return Err(ctx.err(i, row, format!("cell ({x}, {y}, {z}) is outside the grid")));
            }
            let c = [x as u8, y as u8, z as u8];
            let v = claims.entry(c).or_default();
            if !v.contains(&i) {
                v.push(i);
            }
            Ok(c)
        };
        let mut pillar_cells = Vec::new();
        let mut over_57 = Vec::new();
        let mut rebuilds = 0u32;
        let pillar_layers = !loaded[i].pillars.is_empty();
        if pillar_layers {
            let rally45 = env == Environment::Rally && id == RALLY_PILLAR_STOP_ID;
            for y in 0..gy {
                let mut k = 0usize;
                for z in 0..depth {
                    for x in (1 - w)..=0 {
                        let (cx, cz) = (gx + x, gz + z);
                        let mut over = false;
                        if rally45 {
                            let cell = grid.get(cx, y, cz).ok_or_else(|| {
                                ctx.err(
                                    i,
                                    row,
                                    format!("pillar cell ({cx}, {y}, {cz}) is outside the grid"),
                                )
                            })?;
                            if cell != Grid::EMPTY
                                && states.get(usize::from(cell)).map(|s| s.id)
                                    == Some(RALLY_FIRST_ID)
                            {
                                over = true;
                            }
                        }
                        if over {
                            k += 1;
                            over_57.push([cx as u8, y as u8, cz as u8]);
                            rebuilds += 1;
                            // trackPieceUpdatePillars(piece, &position, TRUE): raised, so rebuilt.
                            let new = create_pillars(&ctx, i, row, &states[i], &grid, &states)?;
                            loaded[i].pillars = new;
                        } else {
                            let occupied = rotated.cells.get(k).copied().unwrap_or(0) != 0;
                            k += 1;
                            if occupied {
                                pillar_cells.push(written(&mut grid, &mut claims, cx, y, cz)?);
                            }
                        }
                    }
                }
            }
        }
        let mut footprint = Vec::new();
        let mut k = 0usize;
        for h in 0..sy {
            for z in 0..depth {
                for x in (1 - w)..=0 {
                    let occupied = rotated.cells.get(k).copied().unwrap_or(0) != 0;
                    k += 1;
                    if occupied {
                        footprint.push(written(&mut grid, &mut claims, gx + x, gy + h, gz + z)?);
                    }
                }
            }
        }
        fill.push(Filled {
            footprint,
            pillar_cells,
            over_57,
            rebuilds,
            pillar_layers,
        });
    }

    let worn: Vec<Worn> = loaded
        .iter()
        .map(|l| Worn {
            block: wears.at(l.file_index),
            raised: l.is_on_raised_shape,
        })
        .collect();
    let (own_kinds, kinds) = wear::kinds(wears, &worn);
    // What the game compares is the number. An own kind counts as one of its own.
    let numbers: Vec<(u8, u8)> = loaded.iter().zip(&kinds).map(|(l, k)| (l.id, *k)).collect();

    let pillar_kinds: Vec<u8> = numbers
        .iter()
        .map(|n| wear::pillar_kind(&numbers, *n))
        .collect();

    // The dup pass (raceTrackFillGrid's second loop, raceTrackFindNeighboursOfKind).
    let n = loaded.len();
    let mut dup_index = vec![0u8; n];
    let mut dups = Vec::with_capacity(n);
    let mut index0_neighbour = false;
    for i in 0..n {
        let number = numbers[i];
        let same_id = numbers.iter().filter(|n| **n == number).count();
        let mut seen = [false; DUP_SLOTS];
        let mut phantom = PhantomRead::default();
        let gy = i32::from(loaded[i].body.grid_pos[1]);
        let outcome = if same_id == 1 {
            DupOutcome::Unique
        } else {
            let mut found = false;
            for x in 0..20 {
                for z in 0..20 {
                    let idx = grid.get(x, gy, z).unwrap_or(Grid::EMPTY);
                    if idx == 0 {
                        continue;
                    }
                    if idx == Grid::EMPTY {
                        // pieces[255]: never this piece (see PhantomRead).
                        phantom.reads += 1;
                        continue;
                    }
                    if usize::from(idx) != i {
                        continue;
                    }
                    let x0 = if x > 0 { x - 1 } else { x };
                    let z0 = if z > 0 { z - 1 } else { z };
                    let x1 = (x0 + 2).min(19);
                    let z1 = (z0 + 2).min(19);
                    for a in x0..=x1 {
                        for b in z0..=z1 {
                            let k = grid.get(a, gy, b).unwrap_or(Grid::EMPTY);
                            if k == Grid::EMPTY || usize::from(k) == i {
                                continue;
                            }
                            if numbers.get(usize::from(k)) == Some(&number) {
                                found = true;
                                if let Some(s) =
                                    seen.get_mut(usize::from(dup_index[usize::from(k)]))
                                {
                                    *s = true;
                                }
                            }
                        }
                    }
                }
            }
            if found {
                match seen.iter().position(|s| !s) {
                    Some(j) => {
                        dup_index[i] = j as u8;
                        DupOutcome::Chosen
                    }
                    None => DupOutcome::Exhausted,
                }
            } else {
                DupOutcome::NoNeighbour
            }
        };
        if i == 0 && same_id > 1 {
            index0_neighbour = index0_would_find(&grid, &numbers, gy);
        }
        dups.push(DupIndex {
            index: dup_index[i],
            outcome,
            same_id,
            seen,
            phantom,
        });
    }

    // Roles, start, checkpoints, finish lines.
    let roles = &ctx.envcat.roles;
    let start = loaded
        .iter()
        .position(|l| roles.start.contains(&l.id) || roles.multilap.contains(&l.id));
    let finish: Vec<usize> = (0..n)
        .filter(|&i| roles.finish.contains(&loaded[i].id) || roles.multilap.contains(&loaded[i].id))
        .collect();
    let checkpoints: Vec<usize> = (0..n)
        .filter(|&i| roles.checkpoint.contains(&loaded[i].id))
        .collect();
    let mut numbers: Vec<Option<u8>> = vec![None; n];
    let mut count: u8 = 0;
    for &i in &checkpoints {
        numbers[i] = Some(count);
        count = count.wrapping_add(1);
    }
    if let Some(s) = start
        && roles.multilap.contains(&loaded[s].id)
    {
        numbers[s] = Some(count);
        count = count.wrapping_add(1);
    }

    // Assemble.
    let mut pieces = Vec::with_capacity(n);
    for (i, (mut l, f)) in loaded.into_iter().zip(fill).enumerate() {
        let Filled {
            footprint,
            pillar_cells,
            over_57,
            rebuilds,
            pillar_layers,
        } = f;
        let dup = dups[i].clone();
        let collision_name = (dup.outcome != DupOutcome::Exhausted).then(|| {
            format!(
                "{}{}_dup",
                wear::shape_name(&l.body.model, kinds[i]),
                dup.index
            )
        });
        let pillars = l
            .pillars
            .into_iter()
            .map(|mut p| {
                let name = wear::shape_name(&p.model, pillar_kinds[i]);
                p.collision_name = collision_name
                    .as_ref()
                    .map(|_| format!("{name}{}_dup", dup.index));
                p
            })
            .collect();
        // Last, since the names above are made of the game's.
        let before = (l.body.model.clone(), l.body.low_model.clone());
        wear::dress(wears, &worn[i], &mut l.body.model, &mut l.body.low_model);
        let is_same = (&before.0, &before.1) == (&l.body.model, &l.body.low_model);
        pieces.push(PlacedPiece {
            file_index: l.file_index,
            row: l.row,
            id: l.id,
            rotation: l.rotation,
            cell: l.cell,
            position: l.body.position,
            grid_pos: l.body.grid_pos,
            shape_id: l.body.shape_id,
            raised: l.body.raised,
            model: l.body.model,
            low_model: l.body.low_model,
            instead_of: (!is_same).then_some(before),
            matrix: l.body.matrix,
            pillar_layers,
            pillars,
            pillar_rebuilds: rebuilds,
            footprint_cells: footprint,
            pillar_cells,
            cells_over_57: over_57,
            dup,
            collision_name,
            kind: kinds[i],
            wears: worn[i].block,
            is_on_raised_shape: l.is_on_raised_shape,
            roles: roles.roles_of(l.id),
            checkpoint_number: numbers[i],
        });
    }

    let mut triggers = Vec::new();
    for &i in &finish {
        triggers.push(TriggerBox {
            kind: TriggerKind::Finish,
            name: "finish".into(),
            piece: i,
            matrix: trigger_matrix(&ctx, &pieces[i], false)?,
        });
    }
    for &i in &checkpoints {
        let number = numbers[i].unwrap_or(0);
        triggers.push(TriggerBox {
            kind: TriggerKind::Checkpoint { number },
            name: format!("cp{number}"),
            piece: i,
            matrix: trigger_matrix(&ctx, &pieces[i], true)?,
        });
    }

    let overlaps = claims
        .into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|(cell, pieces)| CellOverlap { cell, pieces })
        .collect();
    let phantom_word = grid.phantom_word();
    Ok(Placement {
        environment: env,
        pieces,
        grid,
        start,
        finish,
        checkpoints,
        checkpoint_count: count,
        triggers,
        overlaps,
        phantom_word,
        index0_has_same_id_neighbour: index0_neighbour,
        own: OwnPieces {
            wears: wears.clone(),
            kinds: own_kinds,
        },
    })
}

/// Whether piece 0 would find a same-id neighbour on layer `gy` without the `idx != 0` test.
fn index0_would_find(grid: &Grid, ids: &[(u8, u8)], gy: i32) -> bool {
    let Some(&id) = ids.first() else {
        return false;
    };
    for x in 0..20 {
        for z in 0..20 {
            if grid.get(x, gy, z) != Some(0) {
                continue;
            }
            let x0 = if x > 0 { x - 1 } else { x };
            let z0 = if z > 0 { z - 1 } else { z };
            for a in x0..=(x0 + 2).min(19) {
                for b in z0..=(z0 + 2).min(19) {
                    if let Some(k) = grid.get(a, gy, b)
                        && k != Grid::EMPTY
                        && k != 0
                        && ids.get(usize::from(k)) == Some(&id)
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// `raceTrackMakeCheckpoints` (checkpoint) / `raceTrackMakeFinishLine` (finish) trigger matrix (§5.2).
fn trigger_matrix(ctx: &Ctx<'_>, p: &PlacedPiece, checkpoint: bool) -> Result<Mtx43, TrackError> {
    let info = ctx
        .envcat
        .pieces
        .get(&p.id)
        .ok_or_else(|| ctx.err(0, p.row, "piece left the catalog"))?;
    let mut m = p.matrix;
    if checkpoint && ctx.env == Environment::Stadium && p.id == TILTED_CHECKPOINT_ID {
        let (s, c) = fx::sin_cos(0x1922)
            .ok_or_else(|| TrackError::Math("0x1922 outside the sine table".into()))?;
        let t = p.matrix.m[3];
        m = Mtx43::rot_axis([-0xFFF, 0, 0], s, c);
        m.m[3] = t;
    }
    let t = info.trigger;
    for v in &mut m.m[0] {
        *v = fx::mul(*v, t.scale_x);
    }
    for v in &mut m.m[1] {
        *v = fx::mul(*v, t.scale_y);
    }
    let off = m.mul_vec33([0, 0, t.offset_z]);
    m.m[3][0] = m.m[3][0].wrapping_add(off[0]);
    m.m[3][1] = m.m[3][1].wrapping_add(t.offset_y);
    m.m[3][2] = m.m[3][2].wrapping_add(if checkpoint { t.offset_z } else { off[2] });
    Ok(m)
}
