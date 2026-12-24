//! The block viewer's view model, without a GPU: display names, a piece placement's model and transform, and the
//! three overlays (footprint cells, collision edges, trigger rectangles), built from tmds-core's `pieces`, `hzc`
//! and `strings` with the conventions of `docs/formats/track-pieces.md`:
//!
//! - **Piece space**: the piece position P is the origin (the game's small ground offset of 0x59A plus the
//!   per-environment y offset, §2.5, is left out). Cells are 32 × 8 × 32 units.
//! - **Model**: drawn with the scene's model transform `v · R(rot) + offset(rot)`, R = `MTX_RotY43` for the exact
//!   quarter turn (row 0 = (c, 0, −s), row 2 = (s, 0, c)), offset = `Catalog::model_offset` (§2.5).
//! - **Footprint** (§2.3): the cell at offset (dx, dy, dz) of the rotated grid spans [32·dx − 16, 32·dx + 16] ×
//!   [8·dy, 8·dy + 8] × [32·dz − 16, 32·dz + 16] in piece space.
//! - **Collision**: the `.hzc` vertices are in the model's own space (the game moves them with the model matrix,
//!   `transformFromOriginal`), so they are drawn with the model transform.
//! - **Triggers** (§5.3): `Catalog::trigger_boxes` gives rows and translation in piece space; the game's test
//!   region is ±0.55 along rows 0 and 1, so each is drawn as that rectangle plus a short line along row 2 (its
//!   normal).
//!
//! Overlays in piece space are drawn with the inverse of the model transform as their per-draw matrix, because the
//! renderer applies the scene's model transform to overlays too.

use std::collections::HashMap;

use tmds_core::hzc::Hzc;
use tmds_core::pieces::{
    Catalog, EnvCatalog, Environment, Piece, Role, TriggerBox, collision_file, low_model,
    model_file,
};
use tmds_core::strings::{Language, Part, TextTable, Tokens, latin1};
use tmds_render::ModelTransform;
use tmds_render::math::Mat4;
use tmds_render::overlay::{LineOverlay, surface_color};
use tmds_render::presets::Preset;

use crate::model_view::adapter::{self, AdaptCache, Adapted};
use crate::model_view::library::{LoadedSet, load_set};
use crate::tracks::scene::readable;

/// Cell size in world units (§2.3).
pub const CELL: [f32; 3] = [32.0, 8.0, 32.0];
/// Colour of an occupied footprint cell (grid bytes 1, 3 and 6 alike).
pub const OCCUPIED_COLOR: [u8; 4] = [70, 210, 255, 255];
/// Colour of the piece's own cell (offset 0, 0, 0) when occupied.
pub const ORIGIN_COLOR: [u8; 4] = [255, 255, 255, 255];
/// Colour of an empty cell inside the footprint's bounding box (`unk_0b` = 1 shapes).
pub const HOLE_COLOR: [u8; 4] = [255, 90, 60, 255];
/// Checkpoint trigger colour.
pub const CHECKPOINT_COLOR: [u8; 4] = [255, 210, 0, 255];
/// Finish (and multilap) trigger colour.
pub const FINISH_COLOR: [u8; 4] = [255, 60, 170, 255];
/// How far holes are drawn inside their cell, so they stay distinct from neighbouring occupied cells.
const HOLE_INSET: f32 = 1.0;
/// Length of the line drawn along a trigger's normal (row 2).
const TRIGGER_NORMAL: f32 = 6.0;

/// The strings the viewers show: `tokens.dat` and, per language, all three text parts: the shop's names are in the
/// menus' part (FrontEnd), the words of the track names in the race's (BackEnd). The game loads one of the two at a
/// time; every text has its own id, so holding both changes no lookup.
pub struct Texts {
    tokens: Tokens,
    tables: HashMap<Language, Result<TextTable, String>>,
}

impl Texts {
    /// Parses `strings/Main/tokens.dat` from `read` (game path → bytes).
    pub fn load(read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Self, String> {
        let path = tmds_core::strings::tokens_path().to_ascii_lowercase();
        let bytes = read(&path).ok_or_else(|| format!("{path}: not in the source"))?;
        let tokens = Tokens::parse(&bytes).map_err(|e| format!("{path}: {e}"))?;
        Ok(Self {
            tokens,
            tables: HashMap::new(),
        })
    }

    /// The table of `language` (loaded on first use and kept).
    pub fn table(
        &mut self,
        language: Language,
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<&TextTable, String> {
        let tokens = &self.tokens;
        self.tables
            .entry(language)
            .or_insert_with(|| {
                let mut t = TextTable::new(tokens.clone());
                for part in Part::ALL {
                    let path = tmds_core::strings::str_path(part, language).to_ascii_lowercase();
                    let bytes = read(&path).ok_or_else(|| format!("{path}: not in the source"))?;
                    t.load_part(part, &bytes)
                        .map_err(|e| format!("{path}: {e}"))?;
                }
                Ok(t)
            })
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// The language the game picks with no `sku.bin` (region 1) on an English console: `us` (strings.md §5).
pub fn default_language() -> Language {
    tmds_core::strings::default_language(tmds_core::strings::REGION_WITHOUT_SKU, 0)
}

/// Where a piece's display name comes from (track-pieces.md §7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameSource {
    /// The shop's text in the chosen language.
    ShopText,
    /// The `TP_` global of the layout chunk, without the prefix (the game shows no name).
    ChunkName,
    /// The model name (Rally `PillarList` parts).
    ModelName,
}

/// One row of a piece list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PieceRow {
    pub id: u8,
    pub title: String,
    pub source: NameSource,
    /// The small line below: what it is used as, and its price.
    pub secondary: String,
    /// Id and name in the files, for the search.
    pub internal: String,
}

/// What a block is used as, in words; `None` for an ordinary one.
pub fn use_label(roles: &[Role]) -> Option<&'static str> {
    let has = |r| roles.contains(&r);
    if has(Role::Multilap) || has(Role::Start) && has(Role::Finish) {
        Some("Start and finish line")
    } else if has(Role::Start) {
        Some("Start line")
    } else if has(Role::Finish) {
        Some("Finish line")
    } else if has(Role::Checkpoint) {
        Some("Checkpoint")
    } else {
        None
    }
}

/// Whether and for how much the game sells a block.
pub fn price_label(cat: &EnvCatalog, piece: &Piece) -> String {
    match cat.shop_entry(piece.id) {
        Some(s) => format!("{} coppers in the shop", s.price),
        None if piece.tp_name.is_none() => "Not for building: part of a pillar".to_owned(),
        None => "Always available".to_owned(),
    }
}

/// The piece's internal name: its `TP_` global without the prefix, else its model name.
pub fn internal_name(env: Environment, piece: &Piece) -> String {
    if let Some(tp) = &piece.tp_name {
        return tp.strip_prefix("TP_").unwrap_or(tp).to_owned();
    }
    piece
        .ground_model(env)
        .map(|m| m.rsplit('/').next().unwrap_or(&m).to_owned())
        .unwrap_or_default()
}

/// The row of one piece: the shop text when the piece is sold and the key resolves, else the chunk name, else the
/// model name.
pub fn piece_row(cat: &EnvCatalog, piece: &Piece, texts: Option<&TextTable>) -> PieceRow {
    let internal = internal_name(cat.env, piece);
    let shop_text = cat.shop_entry(piece.id).and_then(|s| {
        // The key's own bytes, as the game looks them up (not its Latin-1 → UTF-8 display form).
        let t = texts?.get(&s.key);
        (!t.is_empty()).then(|| latin1(t))
    });
    let (title, source) = match shop_text {
        Some(t) => (t, NameSource::ShopText),
        None if piece.tp_name.is_some() => (readable(&internal), NameSource::ChunkName),
        None => (readable(&internal), NameSource::ModelName),
    };
    PieceRow {
        id: piece.id,
        title,
        source,
        secondary: match use_label(&cat.roles_of(piece.id)) {
            Some(u) => format!("{u} · {}", price_label(cat, piece)),
            None => price_label(cat, piece),
        },
        internal: format!("0x{:02x} {internal}", piece.id),
    }
}

/// The row of the selected piece, resolved in the placement's own environment (the list on the left may show
/// another environment by now).
pub fn heading_row(
    envs: &[EnvCatalog],
    placement: &Placement,
    texts: Option<&TextTable>,
) -> Option<PieceRow> {
    let cat = envs.iter().find(|c| c.env == placement.env)?;
    let piece = cat.pieces.get(&placement.id)?;
    Some(piece_row(cat, piece, texts))
}

/// Every piece of an environment in catalog walk order.
pub fn piece_rows(cat: &EnvCatalog, texts: Option<&TextTable>) -> Vec<PieceRow> {
    cat.pieces_in_walk_order()
        .into_iter()
        .map(|p| piece_row(cat, p, texts))
        .collect()
}

/// Which model of a piece is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Variant {
    /// Not raised (`name1`, or `name2` without a `name1`).
    Ground,
    /// Raised: `raised_models()[i]` (balloon/zeppelin have three).
    Raised(usize),
}

/// The variants a piece offers, with a label and the model name.
pub fn variants(env: Environment, piece: &Piece) -> Vec<(Variant, String, String)> {
    let mut out = Vec::new();
    if let Some(m) = piece.ground_model(env) {
        out.push((Variant::Ground, "On the ground".to_owned(), m));
    }
    let raised = piece.raised_models(env);
    let n = raised.len();
    for (i, m) in raised.into_iter().enumerate() {
        let label = if n > 1 {
            format!("Raised, picture {}", i + 1)
        } else {
            "Raised".to_owned()
        };
        out.push((Variant::Raised(i), label, m));
    }
    out
}

/// A piece as placed for viewing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Placement {
    pub env: Environment,
    pub id: u8,
    pub variant: Variant,
    /// Show `<model>_low` (when it exists).
    pub low: bool,
    /// Quarter turns, 0..3.
    pub rotation: u8,
}

/// `(sin, cos)` of a quarter turn 0..3, exact (callers clamp first).
fn quarter(rotation: u8) -> (f32, f32) {
    match rotation {
        0 => (0.0, 1.0),
        1 => (1.0, 0.0),
        2 => (0.0, -1.0),
        _ => (-1.0, 0.0),
    }
}

/// The model's transform for a rotation: `MTX_RotY43` for the quarter turn and the shape's model offset.
pub fn piece_transform(catalog: &Catalog, piece: &Piece, rotation: u8) -> ModelTransform {
    transform_with(rotation, |r| catalog.model_offset(piece, r))
}

/// The transform for a rotation and its model offset (`offset(r)`, raw fx32). The rotation is clamped to 0..3 once,
/// and that one value picks both the matrix and the offset (a rotation above 3 is shown as 3, as
/// `build_piece_view` reports it).
pub fn transform_with(rotation: u8, offset: impl FnOnce(u8) -> [i32; 3]) -> ModelTransform {
    let rotation = rotation.min(3);
    let (s, c) = quarter(rotation);
    let off = offset(rotation);
    ModelTransform {
        rotation: [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]],
        translation: off.map(|v| v as f32 / 4096.0),
        scale: [1.0; 3],
        swap_culling: false,
    }
}

/// The inverse of `v · R + t` (R a rotation, scale 1) as a row-vector matrix: `(v − t) · Rᵀ`.
pub fn inverse_matrix(t: &ModelTransform) -> Mat4 {
    let r = t.rotation;
    let mut m = [[0.0f32; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = r[j][i];
        }
    }
    for j in 0..3 {
        m[3][j] = -(0..3).map(|k| t.translation[k] * r[j][k]).sum::<f32>();
    }
    m[3][3] = 1.0;
    m
}

/// `v · R + t`.
pub fn apply(t: &ModelTransform, v: [f32; 3]) -> [f32; 3] {
    let r = t.rotation;
    std::array::from_fn(|j| v[0] * r[0][j] + v[1] * r[1][j] + v[2] * r[2][j] + t.translation[j])
}

/// Footprint counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FootprintInfo {
    pub occupied: usize,
    pub holes: usize,
    /// Whether the piece's own cell is occupied (empty in some shapes).
    pub origin: bool,
    /// Rotated size `[sx', sy, sz']`.
    pub size: [u8; 3],
}

/// The footprint at `rotation` as cell boxes in piece space: occupied cells (the piece's own cell in white) and,
/// for shapes with empty cells, the holes (inset, another colour).
pub fn footprint_overlay(
    catalog: &Catalog,
    piece: &Piece,
    rotation: u8,
) -> (LineOverlay, FootprintInfo) {
    let mut o = LineOverlay::new();
    let mut info = FootprintInfo::default();
    let Some(grid) = catalog.shape(piece).and_then(|s| s.rotate(rotation)) else {
        return (o, info);
    };
    info.size = grid.size;
    let [sx, sy, sz] = grid.size.map(usize::from);
    for y in 0..sy {
        for z in 0..sz {
            for i in 0..sx {
                let byte = grid.cell(i, y, z).unwrap_or(0);
                let d = [i as f32 - (sx as f32 - 1.0), y as f32, z as f32];
                let lo = [d[0] * CELL[0] - 16.0, d[1] * CELL[1], d[2] * CELL[2] - 16.0];
                let hi = [lo[0] + CELL[0], lo[1] + CELL[1], lo[2] + CELL[2]];
                if byte != 0 {
                    info.occupied += 1;
                    let origin = i + 1 == sx && y == 0 && z == 0;
                    info.origin |= origin;
                    o.add_box(lo, hi, if origin { ORIGIN_COLOR } else { OCCUPIED_COLOR });
                } else {
                    info.holes += 1;
                    let lo = lo.map(|v| v + HOLE_INSET);
                    let hi = hi.map(|v| v - HOLE_INSET);
                    o.add_box(lo, hi, HOLE_COLOR);
                }
            }
        }
    }
    (o, info)
}

/// The collision mesh's distinct edges in model space, coloured by surface type (`surface_color`).
pub fn collision_overlay(mesh: &Hzc) -> LineOverlay {
    let mut o = LineOverlay::new();
    let v = |i: u16| {
        mesh.vertices
            .get(usize::from(i))
            .map_or([0.0; 3], |p| p.map(|x| x as f32 / 4096.0))
    };
    for (a, b, s) in mesh.edges() {
        o.push(v(a), v(b), surface_color(s));
    }
    o
}

/// The trigger rectangles in piece space (±0.55 along rows 0 and 1 around the translation) with a line along
/// row 2.
pub fn trigger_overlay(boxes: &[TriggerBox]) -> LineOverlay {
    let mut o = LineOverlay::new();
    for b in boxes {
        let color = if b.role == Role::Checkpoint {
            CHECKPOINT_COLOR
        } else {
            FINISH_COLOR
        };
        let t = b.translation.map(|v| v as f32);
        let r = b.rows.map(|row| row.map(|v| v as f32));
        let corner = |a: f32, c: f32| -> [f32; 3] {
            std::array::from_fn(|k| t[k] + 0.55 * (a * r[0][k] + c * r[1][k]))
        };
        let q = [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        for k in 0..4 {
            o.push(q[k], q[(k + 1) % 4], color);
        }
        o.push(q[0], q[2], color);
        let len = (r[2][0] * r[2][0] + r[2][1] * r[2][1] + r[2][2] * r[2][2]).sqrt();
        if len > 0.0 && len.is_finite() {
            let n: [f32; 3] = std::array::from_fn(|k| t[k] + r[2][k] / len * TRIGGER_NORMAL);
            o.push(t, n, color);
        }
    }
    o
}

/// Bounds of an overlay's points after `f`.
fn extend(bounds: &mut Option<([f32; 3], [f32; 3])>, p: [f32; 3]) {
    if !p.iter().all(|v| v.is_finite()) {
        return;
    }
    let (lo, hi) = bounds.get_or_insert((p, p));
    for k in 0..3 {
        lo[k] = lo[k].min(p[k]);
        hi[k] = hi[k].max(p[k]);
    }
}

/// Everything the viewer draws for a placement (no GPU).
pub struct PieceView {
    pub placement: Placement,
    /// The model name shown (`Tracks/<Env>/<name>`, `_low` appended when chosen and present).
    pub model_name: String,
    /// The `.nsbmd` game path.
    pub model_path: String,
    /// Whether `<model>_low` exists.
    pub has_low: bool,
    /// The `.hzc` game path (from the base model name, `_low` or not).
    pub collision_path: String,
    pub set: Result<LoadedSet, String>,
    pub adapted: Result<Adapted, String>,
    pub transform: ModelTransform,
    /// Piece space.
    pub footprint: LineOverlay,
    pub footprint_info: FootprintInfo,
    /// Model space.
    pub collision: Result<LineOverlay, String>,
    pub collision_info: Option<CollisionInfo>,
    /// Piece space.
    pub triggers: LineOverlay,
    pub trigger_boxes: Vec<TriggerBox>,
    /// Piece-space bounds of the model and the overlays, for the camera.
    pub bounds: Option<([f32; 3], [f32; 3])>,
}

/// Collision mesh counts for the info panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollisionInfo {
    pub vertices: usize,
    pub triangles: usize,
    pub edges: usize,
    pub materials: usize,
    /// Surface value → triangles.
    pub surfaces: Vec<(i16, usize)>,
}

/// Builds the view of a placement. `read` gives a game file's bytes by game path (case ignored). Errors (missing
/// files, bad data) end up in the fields; nothing panics.
pub fn build_piece_view(
    catalog: &Catalog,
    placement: Placement,
    preset: &Preset,
    cache: &mut AdaptCache,
    read: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<PieceView, String> {
    let env = placement.env;
    let piece = catalog
        .env(env)
        .pieces
        .get(&placement.id)
        .ok_or_else(|| format!("{} has no piece 0x{:02x}", env.name(), placement.id))?;
    let all = variants(env, piece);
    let base = all
        .iter()
        .find(|(v, _, _)| *v == placement.variant)
        .or_else(|| all.first())
        .map(|(_, _, m)| m.clone())
        .ok_or_else(|| format!("piece 0x{:02x} has no model", piece.id))?;
    let rotation = placement.rotation.min(3);
    let low_name = low_model(&base);
    let low_path = model_file(&low_name).to_ascii_lowercase();
    let low_bytes = read(&low_path);
    let has_low = low_bytes.is_some();
    let (model_name, model_bytes) = match (placement.low, low_bytes) {
        (true, Some(b)) => (low_name, Some(b)),
        _ => {
            let p = model_file(&base).to_ascii_lowercase();
            (base.clone(), read(&p))
        }
    };
    let model_path = model_file(&model_name).to_ascii_lowercase();
    let set = match model_bytes {
        Some(b) => load_set(&model_path, &b, |p| read(p)),
        None => Err(format!("{model_path}: not in the source")),
    };
    let adapted = match &set {
        Ok(s) => {
            adapter::adapt(&s.files(), preset, &HashMap::new(), cache).map_err(|e| e.to_string())
        }
        Err(e) => Err(e.clone()),
    };
    let transform = piece_transform(catalog, piece, rotation);
    let (footprint, footprint_info) = footprint_overlay(catalog, piece, rotation);
    let collision_path = collision_file(&base).to_ascii_lowercase();
    let mesh = read(&collision_path)
        .ok_or_else(|| format!("{collision_path}: not in the source"))
        .and_then(|b| Hzc::parse(&b).map_err(|e| format!("{collision_path}: {e}")));
    let collision_info = mesh.as_ref().ok().map(|m| {
        let mut hist: std::collections::BTreeMap<i16, usize> = std::collections::BTreeMap::new();
        for t in 0..m.triangles.len() {
            *hist.entry(m.surface(t)).or_default() += 1;
        }
        CollisionInfo {
            vertices: m.vertices.len(),
            triangles: m.triangles.len(),
            edges: m.edges().len(),
            materials: m.materials.len(),
            surfaces: hist.into_iter().collect(),
        }
    });
    let collision = mesh.map(|m| collision_overlay(&m));
    let trigger_boxes = catalog.trigger_boxes(env, piece, rotation);
    let triggers = trigger_overlay(&trigger_boxes);

    let mut bounds = None;
    if let Ok(a) = &adapted
        && let Some((lo, hi)) = a.bounds
    {
        for k in 0..8 {
            let c = [
                if k & 1 != 0 { hi[0] } else { lo[0] },
                if k & 2 != 0 { hi[1] } else { lo[1] },
                if k & 4 != 0 { hi[2] } else { lo[2] },
            ];
            extend(&mut bounds, apply(&transform, c));
        }
    }
    for l in footprint.lines.iter().chain(&triggers.lines) {
        extend(&mut bounds, l.a);
        extend(&mut bounds, l.b);
    }
    Ok(PieceView {
        placement: Placement {
            rotation,
            ..placement
        },
        model_name,
        model_path,
        has_low,
        collision_path,
        set,
        adapted,
        transform,
        footprint,
        footprint_info,
        collision,
        collision_info,
        triggers,
        trigger_boxes,
        bounds,
    })
}

/// The CPU-side checks the renderer runs before uploading (no GPU): the model and each overlay. For the ROM tests,
/// which are native only.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub fn validate(view: &PieceView) -> Result<(tmds_render::ModelStats, [usize; 3]), String> {
    let stats = match &view.adapted {
        Ok(a) => tmds_render::validate_model(&a.model).map_err(|e| e.to_string())?,
        Err(e) => return Err(e.clone()),
    };
    let f = tmds_render::validate_overlay(&view.footprint).map_err(|e| e.to_string())?;
    let c = match &view.collision {
        Ok(o) => tmds_render::validate_overlay(o).map_err(|e| e.to_string())?,
        Err(e) => return Err(e.clone()),
    };
    let t = tmds_render::validate_overlay(&view.triggers).map_err(|e| e.to_string())?;
    Ok((stats, [f, c, t]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tmds_core::pieces::ShopEntry;
    use tmds_render::math::{IDENTITY4, mul4, transform_point};

    #[test]
    fn inverse_undoes_the_transform() {
        for rot in 0..4u8 {
            let (s, c) = quarter(rot);
            let t = ModelTransform {
                rotation: [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]],
                translation: [-32.0, 0.5, 64.0],
                scale: [1.0; 3],
                swap_culling: false,
            };
            let inv = inverse_matrix(&t);
            let p = [3.0, -2.0, 7.0];
            let q = apply(&t, p);
            let back = transform_point(q, &inv);
            for k in 0..3 {
                assert!((back[k] - p[k]).abs() < 1e-4, "rot {rot}: {back:?}");
            }
            // As a matrix: forward · inverse = identity.
            let mut fwd = tmds_render::math::extend3(&t.rotation);
            fwd[3] = [t.translation[0], t.translation[1], t.translation[2], 1.0];
            let id = mul4(&fwd, &inv);
            for i in 0..4 {
                for j in 0..4 {
                    assert!((id[i][j] - IDENTITY4[i][j]).abs() < 1e-5);
                }
            }
        }
    }

    #[test]
    fn quarter_turn_one_maps_x_to_minus_z() {
        // §2.5: rotation 1 maps +X to −Z and +Z to +X.
        let t = ModelTransform {
            rotation: {
                let (s, c) = quarter(1);
                [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]]
            },
            ..ModelTransform::default()
        };
        assert_eq!(apply(&t, [1.0, 0.0, 0.0]), [0.0, 0.0, -1.0]);
        assert_eq!(apply(&t, [0.0, 0.0, 1.0]), [1.0, 0.0, 0.0]);
    }

    fn piece(id: u8, tp: &str) -> Piece {
        Piece {
            id,
            shape_id: 0,
            cost: 1,
            env_cost: 1,
            name1: Some(format!("{tp}Model")),
            name2: None,
            list: tmds_core::pieces::PieceList::TopFolder,
            walk_index: 0,
            tp_name: Some(format!("TP_{tp}")),
            combo_parts: None,
            ground_offset: [0; 3],
            raised_offset: [0; 3],
            direction: tmds_core::pieces::DEFAULT_DIRECTION,
            trigger: tmds_core::pieces::Trigger::default(),
            marker_entries: 0,
        }
    }

    fn env_catalog(env: Environment, pieces: Vec<Piece>, shop: Vec<ShopEntry>) -> EnvCatalog {
        EnvCatalog {
            env,
            pieces: pieces.into_iter().map(|p| (p.id, p)).collect(),
            folders: Vec::new(),
            shape_names: Default::default(),
            unreached_tp: Vec::new(),
            shop,
            roles: Default::default(),
        }
    }

    fn shop(env: Environment, id: u8, key: &[u8]) -> ShopEntry {
        ShopEntry {
            piece_id: id,
            price: 10,
            environment: env,
            unk_02: 0,
            key: key.to_vec(),
            name: latin1(key),
            model_scale: 100,
            offset_z: 0,
            offset_y: 0,
            offset_x: 0,
            lock_index: 0,
        }
    }

    /// `tokens.dat` + FrontEnd texts for (key, text) records, all in part 1, built in-test.
    fn table(records: &[(&[u8], &[u8])]) -> TextTable {
        use tmds_core::strings::name_hash;
        let mut by_bucket: Vec<Vec<usize>> = vec![Vec::new(); 256];
        for (i, (k, _)) in records.iter().enumerate() {
            by_bucket[usize::from(name_hash(k))].push(i);
        }
        let mut blob = Vec::new();
        let mut bucket_bytes = [0u16; 256];
        let mut order = Vec::new();
        for (b, list) in by_bucket.iter().enumerate() {
            for &i in list {
                blob.push(1);
                blob.extend_from_slice(records[i].0);
                blob.push(0);
                bucket_bytes[b] += records[i].0.len() as u16 + 2;
                order.push(i);
            }
        }
        let size: usize = records.iter().map(|(_, t)| t.len() + 1).sum();
        let mut tok = Vec::new();
        for (count, size) in [(0u16, 0u32), (records.len() as u16, size as u32), (0, 0)] {
            tok.extend_from_slice(&count.to_le_bytes());
            tok.extend_from_slice(&size.to_le_bytes());
        }
        for b in bucket_bytes {
            tok.extend_from_slice(&b.to_le_bytes());
        }
        tok.extend_from_slice(&blob);
        let mut str_file = Vec::new();
        for &i in &order {
            let t = records[i].1;
            str_file.extend_from_slice(&(t.len() as u16).to_le_bytes());
            str_file.extend_from_slice(t);
        }
        let mut table = TextTable::new(Tokens::parse(&tok).expect("synthetic tokens.dat"));
        table
            .load_part(Part::FrontEnd, &str_file)
            .expect("synthetic .str");
        table
    }

    #[test]
    fn shop_names_use_the_key_bytes() {
        // D7: a key with a Latin-1 byte (é = 0xE9) resolves through its raw bytes; its UTF-8 display form
        // (0xC3 0xA9) would miss.
        let key: &[u8] = b"sta_tp_caf\xe9";
        let t = table(&[(key, b"Caf\xe9 block")]);
        assert!(t.get(latin1(key).as_bytes()).is_empty());
        let cat = env_catalog(
            Environment::Stadium,
            vec![piece(3, "Cafe")],
            vec![shop(Environment::Stadium, 3, key)],
        );
        let row = piece_row(&cat, &cat.pieces[&3], Some(&t));
        assert_eq!(row.source, NameSource::ShopText);
        assert_eq!(row.secondary, "10 coppers in the shop");
        assert_eq!(row.internal, "0x03 Cafe");
        assert_eq!(row.title, "Café block");
        // Not in the shop: the chunk name.
        let row = piece_row(&cat, &piece(4, "Other"), Some(&t));
        assert_eq!(
            (row.source, row.title.as_str()),
            (NameSource::ChunkName, "Other")
        );
    }

    #[test]
    fn uses_in_words() {
        use Role::{Checkpoint, Finish, Multilap, Start};
        assert_eq!(use_label(&[]), None);
        assert_eq!(use_label(&[Start]), Some("Start line"));
        assert_eq!(use_label(&[Finish]), Some("Finish line"));
        assert_eq!(use_label(&[Multilap]), Some("Start and finish line"));
        assert_eq!(use_label(&[Checkpoint]), Some("Checkpoint"));
    }

    #[test]
    fn heading_uses_the_placements_environment() {
        // D3: the same id in two environments; the heading follows the selected piece's environment.
        let envs = vec![
            env_catalog(
                Environment::Stadium,
                vec![piece(7, "StaFinish")],
                Vec::new(),
            ),
            env_catalog(Environment::Desert, vec![piece(7, "DesThing")], Vec::new()),
        ];
        let p = Placement {
            env: Environment::Stadium,
            id: 7,
            variant: Variant::Ground,
            low: false,
            rotation: 0,
        };
        assert_eq!(
            heading_row(&envs, &p, None).map(|r| r.title),
            Some("Sta Finish".into())
        );
        let p = Placement {
            env: Environment::Desert,
            ..p
        };
        assert_eq!(
            heading_row(&envs, &p, None).map(|r| r.title),
            Some("Des Thing".into())
        );
        let p = Placement {
            env: Environment::Rally,
            ..p
        };
        assert_eq!(heading_row(&envs, &p, None), None);
    }

    #[test]
    fn rotation_is_clamped_once_for_matrix_and_offset() {
        // D6: a rotation above 3 picks rotation 3's matrix and rotation 3's offset (it used to take `% 4` for the
        // matrix and `min(3)` for the offset).
        for (asked, used) in [(0u8, 0u8), (3, 3), (4, 3), (5, 3), (255, 3)] {
            let mut seen = None;
            let t = transform_with(asked, |r| {
                seen = Some(r);
                [i32::from(r) * 4096, 0, 0]
            });
            assert_eq!(seen, Some(used));
            assert_eq!(t.translation[0], f32::from(used));
            let (s, c) = quarter(used);
            assert_eq!(t.rotation, [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]]);
        }
    }

    #[test]
    fn trigger_rectangle_and_normal() {
        let b = TriggerBox {
            role: Role::Finish,
            rows: [[26.0, 0.0, 0.0], [0.0, 10.0, 0.0], [0.0, 0.0, 1.0]],
            translation: [0.0, 4.0, -7.0],
        };
        let o = trigger_overlay(&[b]);
        assert_eq!(o.lines.len(), 6);
        // Corner (−0.55·26, 4 − 0.55·10, −7).
        assert!((o.lines[0].a[0] + 14.3).abs() < 1e-4);
        assert!((o.lines[0].a[1] + 1.5).abs() < 1e-4);
        assert_eq!(o.lines[5].b, [0.0, 4.0, -1.0]);
    }
}
