//! tmds-core `nsbmd` → tmds-render input.
//!
//! What the game does, in order (docs/formats/nsbmd.md §12-14, nds-3d.md §10-11):
//! 1. load the models of the game's load context and bind textures (`bind::resolve_textures` after
//!    `bind::game_load_context`); the binding writes each bound material's `texImageParam`, `magW` and
//!    `magH` (`Model::bindTextures`, `model_resource.cpp`), so they are copied onto the material data before the
//!    SBC runs;
//! 2. edit the materials at load (`Model::setupMaterials`, nds-3d.md §10.2) with the preset's colour slots: the
//!    edits write the material data, so they are applied to a copy of the core model's materials, and the
//!    material masks of the SBC's MAT decide what reaches the engine;
//! 3. lamp materials (race only, nds-3d.md §11): `LampMaterial::applyMaterial` replaces the MAT result in MAT's
//!    callback before the alpha test, so it is applied to the material data with the masks forced open;
//! 4. run the SBC as `sbc_tm.c` does (`Model::draw_list`): one mesh per draw, with the registers it sends.
//!
//! Fixed point becomes `f32` only through `tmds_core::nsbmd::float`. Work is bounded before it is done: shapes
//! are decoded once per model ([`AdaptCache`]), meshes, vertices, triangles, textures and texels are checked
//! against `tmds_render::limits` as they grow, identical texture decodes are shared, and the error list is
//! capped.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use tmds_core::nsbmd::bind::{self, FileId, LoadedModel, Resolution};
use tmds_core::nsbmd::gx::{self, ColorSource};
use tmds_core::nsbmd::tex::DecodeBudget;
use tmds_core::nsbmd::texmtx::fx_div;
use tmds_core::nsbmd::{
    DrawItem, DrawSource, MatrixOp, Model, NodeRotation, Nsbmd, NsbmdError, ResName, TexMtxState,
    float,
};
use tmds_render::limits;
use tmds_render::math::{IDENTITY3, IDENTITY4, Mat3, Mat4, mul3, transform_point};
use tmds_render::presets::{self, Lamps, ModelKind, Preset};
use tmds_render::{self as tr, Rgb5};

/// Errors kept per conversion; later ones are only counted ([`Adapted::errors_suppressed`]).
pub const MAX_ADAPT_ERRORS: usize = 64;

/// A model file with the files of its load context (already parsed).
pub struct ModelFiles<'a> {
    /// The model's game path (`graphics/cars/stadium/0/lod1.nsbmd`, any case, `/` or `\`) or file name.
    pub name: &'a str,
    pub file: &'a Nsbmd,
    /// `(model name, file)` of the context models that exist, in load order.
    pub context: &'a [(String, Nsbmd)],
}

/// A texture found outside the game's load context ("find textures anywhere").
#[derive(Clone, Debug)]
pub struct ExtraTexture {
    /// Where it was found.
    pub from: String,
    /// Its `TEX0` image parameter (format, size).
    pub image_param: u32,
    /// Its `TEX0` extra parameter (original width and height).
    pub extra_param: u32,
    pub texture: Rc<tr::RgbaTexture>,
}

/// How a file material got its texture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextureStatus {
    /// No texture→material entry names it.
    Untextured,
    /// Bound as the game binds it.
    Resolved {
        texture: ResName,
        from: String,
        palette: Option<ResName>,
    },
    /// Named, but the game finds no texture in this context: drawn untextured.
    Unresolved { texture: ResName },
    /// Not found by the game; found elsewhere by "find textures anywhere" (not what the game shows).
    FoundElsewhere { texture: ResName, from: String },
}

/// One file material for the side panel.
#[derive(Clone, Debug)]
pub struct MaterialRow {
    pub name: ResName,
    pub texture: TextureStatus,
    /// The registers after binding and the load-time edits (before the MAT mask).
    pub dif_amb: u32,
    pub spe_emi: u32,
    pub poly_attr: u32,
    pub tex_image_param: u32,
    /// Draws that use it.
    pub draws: usize,
}

/// Where a gallery texture's pixels come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GallerySource {
    /// Already decoded: index into the render model's textures.
    Render(usize),
    /// Texture `i` of the file's own `TEX0`, not bound (decoded on demand, with its game palette).
    OwnTex0(usize),
}

/// A gallery entry (metadata only; pixels on demand).
#[derive(Clone, Debug)]
pub struct GalleryEntry {
    pub name: ResName,
    pub width: u32,
    pub height: u32,
    /// Where it comes from (own TEX0, a context model, elsewhere).
    pub from: String,
    /// Bound to a material of this model.
    pub bound: bool,
    pub source: GallerySource,
}

/// Counts for the side panel and the corpus test.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub draws: usize,
    pub meshes: usize,
    pub vertices: usize,
    pub polygons: usize,
    pub triangles: usize,
    pub materials: usize,
    pub textured: usize,
    pub untextured: usize,
    pub unresolved: usize,
    /// Render textures (after deduplication).
    pub textures: usize,
    /// Texels over the render textures.
    pub texels: usize,
}

/// The adapter's output.
pub struct Adapted {
    pub model: tr::RenderModel,
    pub rows: Vec<MaterialRow>,
    /// Texture names the game does not find in this context (drawn untextured).
    pub unresolved: Vec<ResName>,
    pub gallery: Vec<GalleryEntry>,
    pub stats: Stats,
    /// Model-root bounds of all vertices (min, max).
    pub bounds: Option<([f32; 3], [f32; 3])>,
    /// Approximations made (billboards, unknown matrix restores...).
    pub notes: Vec<String>,
    /// Failures (per shape, texture budget, limits); the rest of the model is still drawn.
    pub errors: Vec<String>,
    /// Errors beyond [`MAX_ADAPT_ERRORS`].
    pub errors_suppressed: usize,
}

impl Adapted {
    fn error(&mut self, e: String) {
        if self.errors.len() < MAX_ADAPT_ERRORS {
            self.errors.push(e);
        } else {
            self.errors_suppressed += 1;
        }
    }
}

/// A decoded shape.
struct CachedShape {
    prims: Vec<tr::Primitive>,
    vertices: usize,
    triangles: usize,
}

/// What identifies a texture decode: the image (file, parameter with offset, size, format, colour-0 flag) and the
/// palette data (file, byte offset with the 4-colour flag in bit 31, the size the game uploads). Equal keys
/// decode to equal pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct TexKey {
    file: FileId,
    image_param: u32,
    palette: Option<(FileId, usize, usize)>,
}

/// What a draw sends: a shape, or a `CALLDL` list (absolute offset, size).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ShapeKey {
    Shape(u8),
    CallDl(usize, u32),
}

/// Decode work kept across conversions of one model (preset changes, found textures): shapes and lists, and
/// textures by [`TexKey`], each decoded once; every texture decode is charged to one
/// [`DecodeBudget`] (tmds-core's `MAX_DECODED_TEXTURES`, `MAX_DECODED_TEXELS`).
#[derive(Default)]
pub struct AdaptCache {
    shapes: HashMap<ShapeKey, Result<Rc<CachedShape>, String>>,
    textures: HashMap<TexKey, Result<Rc<tr::RgbaTexture>, String>>,
    budget: DecodeBudget,
    /// Display-list bytes decoded into `shapes` so far (charged before each decode).
    dl_bytes: usize,
    /// Vertices kept in `shapes` so far.
    vertices: usize,
}

/// Display-list bytes one model may decode in total, over all its shapes and `CALLDL` lists, aliased or not
/// (the ROM's largest model decodes well under 1 MiB). Without it, many distinct `CALLDL` slices of one large
/// list, or many shapes aliasing it, would each be decoded in full.
pub const MAX_CACHED_DL_BYTES: usize = 16 << 20;

/// The model category the game's load-time edits use (nds-3d.md §10.2: by the model's name).
pub fn model_kind(name: &str) -> ModelKind {
    ModelKind::from_path(&name.replace('\\', "/"))
}

/// Which texture a file material draws with.
#[derive(Clone, Debug)]
enum TexSource {
    /// A texture object of the game's binding, with the object whose palette is bound.
    Bound {
        texture: usize,
        palette_of: Option<usize>,
    },
    /// Found by "find textures anywhere".
    Extra(ResName),
}

/// Which models get the race's `VisualShader` lamps (nds-3d.md §11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LampRule {
    /// A model shown on its own: race cars at rest, and any track piece as if it were the start piece.
    ByKind,
    /// The start piece of a loaded track, with all three lamps lit, so that none is left out of the model: whoever shows it
    /// puts out the ones that are off ([`presets::apply_lamps`]; tracks.md §5.4).
    StartGate,
    /// Any other piece of a loaded track: no shader, so lamp materials are ordinary materials (tracks.md §5.4).
    None,
}

/// [`adapt_with`] for a model shown on its own ([`LampRule::ByKind`]).
///
/// # Errors
/// As [`adapt_with`].
pub fn adapt(
    files: &ModelFiles<'_>,
    preset: &Preset,
    extra: &HashMap<ResName, ExtraTexture>,
    cache: &mut AdaptCache,
) -> Result<Adapted, NsbmdError> {
    adapt_with(files, preset, LampRule::ByKind, extra, cache)
}

/// Converts a model for a preset. `extra` holds textures found by "find textures anywhere" (empty for what the
/// game shows); `cache` keeps decoded shapes and textures between calls for the same `files`.
///
/// # Errors
/// When the file has no model or its SBC cannot be run; other problems go to [`Adapted::errors`].
pub fn adapt_with(
    files: &ModelFiles<'_>,
    preset: &Preset,
    lamps: LampRule,
    extra: &HashMap<ResName, ExtraTexture>,
    cache: &mut AdaptCache,
) -> Result<Adapted, NsbmdError> {
    let file = files.file;
    let loaded: Vec<LoadedModel<'_>> = files
        .context
        .iter()
        .map(|(name, file)| LoadedModel { name, file })
        .collect();
    let res = bind::resolve_textures(
        LoadedModel {
            name: files.name,
            file,
        },
        &loaded,
    )?;

    let (model, sources) = prepare_model(files, preset, lamps, extra, &res)?;

    let mut out = Adapted {
        model: tr::RenderModel::default(),
        rows: Vec::new(),
        unresolved: Vec::new(),
        gallery: Vec::new(),
        stats: Stats::default(),
        bounds: None,
        notes: Vec::new(),
        errors: Vec::new(),
        errors_suppressed: 0,
    };

    // Rows: one per file material.
    let entry_of = entry_names(&model);
    for (i, m) in model.materials.materials.iter().enumerate() {
        let status = texture_status(&res, files, i, entry_of.get(&i), extra);
        if let TextureStatus::Unresolved { texture } = &status
            && !out.unresolved.contains(texture)
        {
            out.unresolved.push(*texture);
        }
        out.rows.push(MaterialRow {
            name: m.name,
            texture: status,
            dif_amb: m.dif_amb,
            spe_emi: m.spe_emi,
            poly_attr: m.poly_attr,
            tex_image_param: m.tex_image_param,
            draws: 0,
        });
    }

    // The draws.
    let draws = model.draw_list()?;
    out.stats.draws = draws.len();
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    let mut notes = BTreeSet::new();
    let mut tex_index: HashMap<TexKey, Option<usize>> = HashMap::new();
    let mut extra_index: HashMap<ResName, usize> = HashMap::new();
    let (mut vertices, mut triangles) = (0usize, 0usize);
    for item in &draws {
        // Limits before any decode or mesh is built.
        if out.model.meshes.len() >= limits::MAX_MESHES {
            out.error(format!(
                "more than {} draws: the rest are not drawn",
                limits::MAX_MESHES
            ));
            break;
        }
        let shape = match cached_shape(&model, file, item, cache) {
            Ok(s) => s,
            Err(e) => {
                out.error(format!("draw at SBC {:#x}: {e}", item.sbc_offset));
                continue;
            }
        };
        vertices = vertices.saturating_add(shape.vertices);
        triangles = triangles.saturating_add(shape.triangles);
        if vertices > limits::MAX_VERTICES || triangles > limits::MAX_TRIANGLES {
            out.error(format!(
                "over {} vertices or {} triangles: the remaining draws are not drawn",
                limits::MAX_VERTICES,
                limits::MAX_TRIANGLES
            ));
            break;
        }
        let (matrix, normal_matrix, billboard) = draw_matrices(&model, &item.matrix, &mut notes);
        let mi = item.material.map(usize::from);
        if let Some(row) = mi.and_then(|i| out.rows.get_mut(i)) {
            row.draws += 1;
        }
        let mut mat = tr::Material {
            name: mi
                .and_then(|i| model.materials.materials.get(i))
                .map_or_else(String::new, |m| m.name.to_text()),
            ..tr::Material::default()
        };
        mat.set_dif_amb(item.dif_amb);
        mat.set_spe_emi(item.spe_emi);
        mat.set_polygon_attr(item.poly_attr);
        let source = mi.and_then(|i| sources.get(i)).and_then(Option::as_ref);
        mat.texture = source.and_then(|s| {
            let index = render_texture(
                s,
                &res,
                files,
                &loaded,
                extra,
                cache,
                &mut tex_index,
                &mut extra_index,
                &mut out,
            )?;
            material_texture(item, index, &mut notes)
        });
        for v in shape.prims.iter().flat_map(|p| &p.vertices) {
            let q = transform_point(v.position, &matrix);
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        let named = |s: u8| Some(model.shapes.shapes.get(usize::from(s))?.name.to_text());
        out.model.meshes.push(tr::Mesh {
            name: item.shape().and_then(named).unwrap_or_default(),
            material: out.model.materials.len(),
            matrix,
            normal_matrix,
            billboard,
            primitives: shape.prims.clone(),
        });
        out.model.materials.push(mat);
    }
    if lo[0].is_finite() {
        out.bounds = Some((lo, hi));
    }

    gallery(&mut out, file);

    let stats = tr::validate_model(&out.model).map_err(|e| NsbmdError::Invalid {
        what: "render model",
        reason: e.to_string(),
    })?;
    out.stats.meshes = stats.meshes;
    out.stats.vertices = stats.vertices;
    out.stats.polygons = stats.polygons;
    out.stats.triangles = stats.triangles;
    out.stats.textures = out.model.textures.len();
    out.stats.texels = stats.texels;
    out.stats.materials = out.rows.len();
    for r in &out.rows {
        match r.texture {
            TextureStatus::Untextured => out.stats.untextured += 1,
            TextureStatus::Unresolved { .. } => {
                out.stats.untextured += 1;
                out.stats.unresolved += 1;
            }
            TextureStatus::Resolved { .. } | TextureStatus::FoundElsewhere { .. } => {
                out.stats.textured += 1
            }
        }
    }
    out.notes = notes.into_iter().collect();
    Ok(out)
}

/// The material data the SBC sees, and each material's texture: the game's binding (and found textures)
/// written onto a copy of the materials, then the load-time edits and lamps.
fn prepare_model(
    files: &ModelFiles<'_>,
    preset: &Preset,
    rule: LampRule,
    extra: &HashMap<ResName, ExtraTexture>,
    res: &Resolution,
) -> Result<(Model, Vec<Option<TexSource>>), NsbmdError> {
    let mut model: Model = files.file.model()?.clone();
    let kind = model_kind(files.name);
    let entry_of = entry_names(&model);
    let mut sources = vec![None; model.materials.materials.len()];
    for (i, m) in model.materials.materials.iter_mut().enumerate() {
        let b = res.binding.as_ref().and_then(|b| b.materials.get(i));
        if let Some(b) = b
            && let Some(t) = b.texture
        {
            // `bindTextures`: the bound texture's parameter bits and the magnification.
            m.tex_image_param = b.tex_image_param;
            m.mag_w = b.mag_w;
            m.mag_h = b.mag_h;
            sources[i] = Some(TexSource::Bound {
                texture: t,
                palette_of: b.palette_of,
            });
        } else if let Some(name) = entry_of.get(&i)
            && let Some(x) = extra.get(name)
        {
            // The same rule for a texture found elsewhere.
            m.tex_image_param = (m.tex_image_param & 0xFFFF_0000) | (x.image_param & 0xFFFF_0000);
            let (w, h) = (
                (x.extra_param & 0x7FF) as i32,
                ((x.extra_param >> 11) & 0x7FF) as i32,
            );
            let (ow, oh) = (i32::from(m.orig_width), i32::from(m.orig_height));
            m.mag_w = if w != ow {
                fx_div(w << 12, ow << 12)
            } else {
                0x1000
            };
            m.mag_h = if h != oh {
                fx_div(h << 12, oh << 12)
            } else {
                0x1000
            };
            sources[i] = Some(TexSource::Extra(*name));
        }
    }
    edit_core_materials(&mut model, preset, kind);
    if let Preset::Race(_) = preset {
        let path = files.name.replace('\\', "/").to_ascii_lowercase();
        let lamps = match kind {
            _ if rule == LampRule::None => None,
            ModelKind::Car => Some(Lamps::race_car_at_rest(path.contains("cars/desert"))),
            // The start gate's shader is attached to the piece's full-detail model only, never its `_low` model
            // (`trackSceneSetStartModel`: `startPiece->getModel()`), so `_low` gates keep their file materials.
            ModelKind::TrackOrMisc if path.ends_with("_low") || path.ends_with("_low.nsbmd") => {
                None
            }
            ModelKind::TrackOrMisc if rule == LampRule::StartGate => Some(Lamps {
                lamp0: 13,
                lamp1: 13,
                lamp2: 13,
            }),
            ModelKind::TrackOrMisc => Some(Lamps {
                lamp0: 13,
                lamp1: 0,
                lamp2: 0,
            }),
            ModelKind::Other => None,
        };
        if let Some(l) = lamps {
            apply_lamps_core(&mut model, &l);
        }
    }
    Ok((model, sources))
}

/// Material index → the texture→material entry naming it (first one).
fn entry_names(model: &Model) -> HashMap<usize, ResName> {
    let mut entry_of = HashMap::new();
    for e in &model.materials.tex_to_mat {
        for &m in &e.materials {
            entry_of.entry(usize::from(m)).or_insert(e.name);
        }
    }
    entry_of
}

fn to_render_materials(model: &Model) -> Vec<tr::Material> {
    model
        .materials
        .materials
        .iter()
        .map(|m| {
            let mut t = tr::Material {
                name: m.name.to_text(),
                ..tr::Material::default()
            };
            t.set_dif_amb(m.dif_amb);
            t.set_spe_emi(m.spe_emi);
            t.set_polygon_attr(m.poly_attr);
            t
        })
        .collect()
}

/// `POLYGON_ATTR` bits the renderer's material defines.
const PA_BITS: u32 = 0x3F1F_F8FF;

/// `Model::setupMaterials` on the core material data (nds-3d.md §10.2), through the renderer's implementation:
/// decode the registers, edit, encode back, keeping the bits the registers do not define.
fn edit_core_materials(model: &mut Model, preset: &Preset, kind: ModelKind) {
    if *preset == Preset::Neutral {
        return;
    }
    let mut mats = to_render_materials(model);
    preset.edit_materials(kind, &mut mats);
    for (m, t) in model.materials.materials.iter_mut().zip(&mats) {
        m.dif_amb = (m.dif_amb & 0x8000_0000) | t.dif_amb();
        m.spe_emi = (m.spe_emi & 0x8000_0000) | t.spe_emi();
        m.poly_attr = (m.poly_attr & !PA_BITS) | t.polygon_attr();
    }
}

/// `LampMaterial::applyMaterial` (`lamp_material.cpp`, nds-3d.md §11) on the material data. The callback runs in
/// MAT after the masks and before the alpha test and replaces both colour words whole and the ID and alpha, so
/// the lamp materials' colour flags (bits 6-11) and their `polyAttrMask` ID/alpha bits are forced on.
fn apply_lamps_core(model: &mut Model, lamps: &Lamps) {
    let before = to_render_materials(model);
    let mut after = before.clone();
    presets::apply_lamps(lamps, &mut after);
    const ID_ALPHA: u32 = 0x3F1F_0000;
    for ((m, b), a) in model
        .materials
        .materials
        .iter_mut()
        .zip(&before)
        .zip(&after)
    {
        // By name, as the game's handler does: a lamp material is overwritten (and its masks forced on) even when
        // its stored values already equal the lamp's.
        if !presets::is_lamp_material(&b.name) {
            continue;
        }
        m.dif_amb = a.dif_amb();
        m.spe_emi = a.spe_emi();
        m.poly_attr = (m.poly_attr & !ID_ALPHA) | (a.polygon_attr() & ID_ALPHA);
        m.poly_attr_mask |= ID_ALPHA;
        m.flag |= 0x0FC0;
    }
}

fn texture_status(
    res: &Resolution,
    files: &ModelFiles<'_>,
    material: usize,
    entry: Option<&ResName>,
    extra: &HashMap<ResName, ExtraTexture>,
) -> TextureStatus {
    let Some(entry) = entry else {
        return TextureStatus::Untextured;
    };
    let mb = res.binding.as_ref().and_then(|b| b.materials.get(material));
    match mb
        .and_then(|b| b.texture)
        .and_then(|t| res.manager.textures.get(t))
    {
        Some(gt) => TextureStatus::Resolved {
            texture: gt.name,
            from: file_label(files, gt.file),
            palette: mb
                .and_then(|b| b.palette_of)
                .and_then(|p| res.manager.textures.get(p))
                .and_then(|p| p.palette.map(|_| p.palette_name)),
        },
        None => match extra.get(entry) {
            Some(x) => TextureStatus::FoundElsewhere {
                texture: *entry,
                from: x.from.clone(),
            },
            None => TextureStatus::Unresolved { texture: *entry },
        },
    }
}

fn file_label(files: &ModelFiles<'_>, id: FileId) -> String {
    match id {
        FileId::Model => "own TEX0".into(),
        FileId::Loaded(i) => files
            .context
            .get(i)
            .map_or_else(|| "?".into(), |c| c.0.clone()),
    }
}

fn rgba_texture(name: String, d: tmds_core::nsbmd::tex::DecodedTexture) -> tr::RgbaTexture {
    tr::RgbaTexture {
        name,
        width: d.width as u32,
        height: d.height as u32,
        rgba: d.rgba,
    }
}

/// Texels of a texture from its image parameter (sides 8 << n).
fn param_texels(p: u32) -> usize {
    (8usize << ((p >> 20) & 7)) * (8usize << ((p >> 23) & 7))
}

/// The render texture for a material's texture source: decoded once per [`TexKey`] (cached across calls),
/// within the model's texture count and texel budget (`tmds_render::limits`).
#[allow(clippy::too_many_arguments)]
fn render_texture(
    source: &TexSource,
    res: &Resolution,
    files: &ModelFiles<'_>,
    loaded: &[LoadedModel<'_>],
    extra: &HashMap<ResName, ExtraTexture>,
    cache: &mut AdaptCache,
    tex_index: &mut HashMap<TexKey, Option<usize>>,
    extra_index: &mut HashMap<ResName, usize>,
    out: &mut Adapted,
) -> Option<usize> {
    let budget_ok = |out: &mut Adapted, texels: usize| {
        let total = out
            .model
            .textures
            .iter()
            .map(|t| t.width as usize * t.height as usize)
            .sum::<usize>();
        if out.model.textures.len() >= limits::MAX_TEXTURES
            || total.saturating_add(texels) > limits::MAX_TOTAL_TEXELS
        {
            out.error(format!(
                "texture budget ({} textures, {} texels) exhausted: drawn untextured",
                limits::MAX_TEXTURES,
                limits::MAX_TOTAL_TEXELS
            ));
            false
        } else {
            true
        }
    };
    match source {
        TexSource::Bound {
            texture,
            palette_of,
        } => {
            let gt = res.manager.textures.get(*texture)?;
            // The palette by where its data is (file, byte offset, 4-colour flag), not by its name.
            let palette = palette_of
                .and_then(|p| res.manager.textures.get(p))
                .and_then(|p| {
                    let file = match p.file {
                        FileId::Model => files.file,
                        FileId::Loaded(i) => &files.context.get(i)?.1,
                    };
                    let tex0 = file.tex0.as_ref()?;
                    let pi = p.palette?;
                    let e = tex0.palettes.get(pi)?;
                    // The bytes the game uploads depend on the palette and the texture's format (a 4x4 texture's
                    // colours on how long its palette is), so the size is part of the key: two entries at one
                    // offset with different sizes must not share a decode.
                    let format = tmds_core::nsbmd::TexFormat::from_raw((gt.image_param >> 26) & 7);
                    Some((
                        p.file,
                        e.byte_offset() | (usize::from(e.flag & 1) << 31),
                        tex0.game_palette_size(pi, format),
                    ))
                });
            let key = TexKey {
                file: gt.file,
                image_param: gt.image_param & 0x3FFF_FFFF,
                palette,
            };
            if let Some(i) = tex_index.get(&key) {
                return *i;
            }
            let texels = param_texels(gt.image_param);
            let cached = cache.textures.get(&key).cloned();
            let decoded = match cached {
                Some(d) => d,
                None => {
                    if !budget_ok(out, texels) {
                        tex_index.insert(key, None);
                        return None;
                    }
                    let d = res
                        .manager
                        .decode_budgeted(
                            loaded,
                            files.file,
                            *texture,
                            *palette_of,
                            &mut cache.budget,
                        )
                        .map(|d| Rc::new(rgba_texture(gt.name.to_text(), d)))
                        .map_err(|e| e.to_string());
                    cache.textures.insert(key, d.clone());
                    d
                }
            };
            let index = match decoded {
                Ok(t) if budget_ok(out, texels) => {
                    out.model.textures.push((*t).clone());
                    Some(out.model.textures.len() - 1)
                }
                Ok(_) => None,
                Err(e) => {
                    out.error(format!("decoding texture {}: {e}", gt.name));
                    None
                }
            };
            tex_index.insert(key, index);
            index
        }
        TexSource::Extra(name) => {
            if let Some(&i) = extra_index.get(name) {
                return Some(i);
            }
            let x = extra.get(name)?;
            let t = &x.texture;
            if !budget_ok(out, t.width as usize * t.height as usize) {
                return None;
            }
            out.model.textures.push((**t).clone());
            let i = out.model.textures.len() - 1;
            extra_index.insert(*name, i);
            Some(i)
        }
    }
}

/// The render material's texture parameters for a draw, from the registers it sends (the bound
/// `TEXIMAGE_PARAM`, texgen forced by ENVMAP/PRJMAP) and its texture matrix state.
fn material_texture(
    item: &DrawItem,
    index: usize,
    notes: &mut BTreeSet<String>,
) -> Option<tr::MaterialTexture> {
    let param = item.tex_image_param;
    if (param >> 26) & 7 == 0 {
        return None;
    }
    let (matrix, envmap, orig) = match &item.tex_mtx {
        TexMtxState::Unknown => (IDENTITY4, false, [0, 0]),
        TexMtxState::Loaded(m) => (float::mtx44(m), false, [0, 0]),
        TexMtxState::EnvMap(info) => {
            let base = match &info.base {
                TexMtxState::Loaded(m) => float::mtx44(m),
                _ => IDENTITY4,
            };
            // The renderer leaves the effect matrix out; the ROM's are all identity (nds-3d.md §7.3).
            if info
                .effect_mtx
                .as_ref()
                .is_some_and(|m| float::mtx44(m) != IDENTITY4)
            {
                notes.insert("ENVMAP effect matrix (not identity) ignored".into());
            }
            if info.earlier > 0 {
                notes.insert(
                    "several ENVMAPs without a texture matrix load: only the last is drawn".into(),
                );
            }
            // MTX_SCALE (origWidth << 15, −origHeight << 15, 16): back to texels.
            let w = (info.scale[0] >> 15).unsigned_abs();
            let h = (info.scale[1] >> 15).unsigned_abs();
            (base, true, [w, h])
        }
        TexMtxState::PrjMap { .. } => {
            notes.insert("PRJMAP needs the camera: drawn with an identity texture matrix".into());
            (IDENTITY4, false, [0, 0])
        }
    };
    Some(tr::MaterialTexture {
        texture: index,
        repeat_s: param & (1 << 16) != 0,
        repeat_t: param & (1 << 17) != 0,
        flip_s: param & (1 << 18) != 0,
        flip_t: param & (1 << 19) != 0,
        texgen: tr::TexGen::from_bits(param >> 30),
        matrix,
        envmap,
        orig_size: orig,
    })
}

/// The draw's shape (or `CALLDL` list), decoded once per model, within the cache's budgets.
///
/// Primitives that form no polygon (fewer vertices than one triangle or quad needs) are dropped: they draw
/// nothing, and keeping them would let a list of empty `BEGIN_VTXS` multiply into millions of empty primitives
/// across draws without ever touching the vertex or triangle limits. Every kept primitive has at least 3 vertices,
/// so the vertex limit also bounds the number of primitives.
fn cached_shape(
    model: &Model,
    file: &Nsbmd,
    item: &DrawItem,
    cache: &mut AdaptCache,
) -> Result<Rc<CachedShape>, String> {
    let key = match item.source {
        DrawSource::Shape(s) => ShapeKey::Shape(s),
        DrawSource::CallDl { offset, size } => ShapeKey::CallDl(offset, size),
    };
    if let Some(done) = cache.shapes.get(&key) {
        return done.clone();
    }
    // Charge the bytes this decode reads before decoding.
    let dl_len = match key {
        ShapeKey::Shape(s) => model
            .shapes
            .shapes
            .get(usize::from(s))
            .map_or(0, |sh| usize::try_from(sh.size_dl).unwrap_or(usize::MAX)),
        ShapeKey::CallDl(_, size) => usize::try_from(size).unwrap_or(usize::MAX),
    };
    let decoded = cache.dl_bytes.saturating_add(dl_len);
    let result = if decoded > MAX_CACHED_DL_BYTES {
        Err(format!(
            "the model's display lists exceed {MAX_CACHED_DL_BYTES} bytes in total: not decoded"
        ))
    } else {
        cache.dl_bytes = decoded;
        decode_shape(model, file, key, cache.vertices)
    };
    if let Ok(s) = &result {
        cache.vertices = cache.vertices.saturating_add(s.vertices);
    }
    cache.shapes.insert(key, result.clone());
    result
}

/// Decodes a shape or list into renderer primitives, dropping those that form no polygon. `kept` is the number of
/// vertices already in the cache: past [`limits::MAX_VERTICES`] in total the decode stops with an error (more
/// could never be drawn).
fn decode_shape(
    model: &Model,
    file: &Nsbmd,
    key: ShapeKey,
    kept: usize,
) -> Result<Rc<CachedShape>, String> {
    let prims = match key {
        ShapeKey::Shape(s) => model.shape_primitives(file, s),
        ShapeKey::CallDl(offset, size) => calldl_primitives(file, offset, size),
    }
    .map_err(|e| e.to_string())?;
    let mut s = CachedShape {
        prims: Vec::new(),
        vertices: 0,
        triangles: 0,
    };
    for p in &prims.primitives {
        let kind = match p.kind {
            gx::PrimitiveKind::Triangles => tr::PrimitiveKind::Triangles,
            gx::PrimitiveKind::Quads => tr::PrimitiveKind::Quads,
            gx::PrimitiveKind::TriangleStrip => tr::PrimitiveKind::TriangleStrip,
            gx::PrimitiveKind::QuadStrip => tr::PrimitiveKind::QuadStrip,
        };
        if tr::formula::polygon_count(kind, p.vertices.len()) == 0 {
            continue;
        }
        s.vertices = s.vertices.saturating_add(p.vertices.len());
        if kept.saturating_add(s.vertices) > limits::MAX_VERTICES {
            return Err(format!(
                "the model's shapes hold over {} vertices: not decoded",
                limits::MAX_VERTICES
            ));
        }
        s.triangles = s
            .triangles
            .saturating_add(tr::formula::triangle_count(kind, p.vertices.len()));
        s.prims.push(tr::Primitive {
            kind,
            vertices: p.vertices.iter().map(vertex).collect(),
        });
    }
    Ok(Rc::new(s))
}

/// A `CALLDL` list's primitives: `size` bytes at absolute `offset` of the file. The list must lie inside the
/// `MDL0` block (the game loads `MDL0` and `TEX0` into separate buffers, `Model::loadModelFile`, so a list can't
/// reach the textures) and start on a 4-byte boundary (the geometry engine reads words).
fn calldl_primitives(file: &Nsbmd, offset: usize, size: u32) -> Result<gx::Primitives, NsbmdError> {
    let len = usize::try_from(size).unwrap_or(usize::MAX);
    let mdl0_start = file.mdl0.offset;
    let mdl0_end = mdl0_start.saturating_add(usize::try_from(file.mdl0.size).unwrap_or(usize::MAX));
    let out_of_bounds = NsbmdError::OutOfBounds {
        what: "CALLDL display list (inside MDL0, word-aligned)",
        offset,
        len,
        size: file.bytes().len(),
    };
    let end = offset.checked_add(len).ok_or(out_of_bounds.clone())?;
    if !offset.is_multiple_of(4) || offset < mdl0_start || end > mdl0_end {
        return Err(out_of_bounds);
    }
    let bytes = file.bytes().get(offset..end).ok_or(out_of_bounds)?;
    gx::assemble_bytes(bytes, offset)
}

/// A vertex as the renderer takes it. The normal is kept whenever one was sent (texgen 2 reads it even when a
/// later `COLOR` set the vertex colour); `lit` says whether the colour comes from lighting it.
fn vertex(v: &gx::Vertex) -> tr::Vertex {
    tr::Vertex {
        position: float::position(v.position),
        normal: v.normal.map(float::normal),
        lit: v.color_source == ColorSource::Normal,
        color: match v.color_source {
            ColorSource::Color => v.color.map(Rgb5::from_gx),
            _ => None,
        },
        texcoord: v.texcoord.map(float::texcoord),
    }
}

/// The matrix operations without `BB`/`BBY`, whether there was one, and notes. `BB` does not multiply the node's
/// transform: it reads the current (clip) matrix back and replaces it by an identity rotation with that matrix's
/// translation and row lengths (`NNSi_G3dFuncSbc_BB`, `sbc_tm.c:998-1206`), which the renderer does per frame on
/// the full model-view matrix. That equals the game's result when the operations after the `BB` are uniform
/// scales (POSSCALE), as in the ROM; anything else is noted.
fn strip_billboards(ops: &[MatrixOp], notes: &mut BTreeSet<String>) -> (Vec<MatrixOp>, bool) {
    let mut billboard = false;
    let mut plain = Vec::with_capacity(ops.len());
    for op in ops {
        match op {
            MatrixOp::Billboard { y_axis, .. } => {
                billboard = true;
                if *y_axis {
                    notes.insert("BBY (Y-axis billboard) drawn as a full billboard".into());
                }
            }
            other => {
                if billboard && !matches!(other, MatrixOp::Scale(_)) {
                    notes.insert(
                        "a matrix operation after a billboard is applied before it (approximation)"
                            .into(),
                    );
                }
                plain.push(other.clone());
            }
        }
    }
    (plain, billboard)
}

/// Position matrix, vector (rotation-only) matrix and billboard flag of a draw.
fn draw_matrices(
    model: &Model,
    ops: &[MatrixOp],
    notes: &mut BTreeSet<String>,
) -> (Mat4, Mat3, bool) {
    let (plain, billboard) = strip_billboards(ops, notes);
    let (m, approximate) = float::draw_matrix(model, &plain);
    if approximate {
        notes.insert("a matrix restore of an unknown slot or NODEMIX was taken as identity".into());
    }
    // The vector matrix gets each node's rotation, not its scale (MTX_SCALE only affects positions).
    let mut r = IDENTITY3;
    for op in &plain {
        if let MatrixOp::Node(i) = op
            && let Some(node) = model.nodes.get(usize::from(*i))
        {
            let n = match node.rot {
                NodeRotation::Identity => IDENTITY3,
                rot => {
                    let e = rot.matrix().map(float::fx32);
                    [[e[0], e[1], e[2]], [e[3], e[4], e[5]], [e[6], e[7], e[8]]]
                }
            };
            r = mul3(&n, &r);
        }
    }
    (m, r, billboard)
}

/// Gallery metadata: the bound textures, then the file's own `TEX0` textures not bound (decoded on demand).
fn gallery(out: &mut Adapted, file: &Nsbmd) {
    for (i, t) in out.model.textures.iter().enumerate() {
        let name = ResName::new(&t.name).unwrap_or(ResName([0; 16]));
        let from = out
            .rows
            .iter()
            .find_map(|r| match &r.texture {
                TextureStatus::Resolved { texture, from, .. }
                | TextureStatus::FoundElsewhere { texture, from }
                    if texture.to_text() == t.name =>
                {
                    Some(from.clone())
                }
                _ => None,
            })
            .unwrap_or_default();
        out.gallery.push(GalleryEntry {
            name,
            width: t.width,
            height: t.height,
            from,
            bound: true,
            source: GallerySource::Render(i),
        });
    }
    if let Some(tex0) = &file.tex0 {
        for (i, e) in tex0.textures.iter().enumerate() {
            if out.gallery.iter().any(|g| g.name == e.name) {
                continue;
            }
            out.gallery.push(GalleryEntry {
                name: e.name,
                width: e.width() as u32,
                height: e.height() as u32,
                from: "own TEX0 (not bound)".into(),
                bound: false,
                source: GallerySource::OwnTex0(i),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{self, Mat, Spec, Tex, Tex0Spec};

    fn parse(bytes: &[u8]) -> Nsbmd {
        Nsbmd::parse(bytes).expect("synthetic file parses")
    }

    fn run(file: &Nsbmd, name: &str, preset: &Preset) -> Adapted {
        let files = ModelFiles {
            name,
            file,
            context: &[],
        };
        adapt(&files, preset, &HashMap::new(), &mut AdaptCache::default()).expect("adapts")
    }

    #[test]
    fn kinds() {
        assert_eq!(
            model_kind("vfs/graphics/Cars/Stadium/0/lod1.nsbmd"),
            ModelKind::Car
        );
        assert_eq!(
            model_kind("graphics\\tracks\\sta\\gtcurve2ground.nsbmd"),
            ModelKind::TrackOrMisc
        );
        assert_eq!(
            model_kind("graphics/sky/sta/sky_day.nsbmd"),
            ModelKind::Other
        );
    }

    #[test]
    fn vertex_keeps_the_normal_when_colour_follows() {
        // B11: COLOR after NORMAL: not lit, but the normal stays for texgen 2.
        let v = gx::Vertex {
            position: [0x1000, 0, -0x800],
            normal: Some([0, 511, 0]),
            color: Some(0x001F),
            color_source: ColorSource::Color,
            texcoord: Some([32, 16]),
        };
        let t = vertex(&v);
        assert_eq!(t.position, [1.0, 0.0, -0.5]);
        assert_eq!(t.normal, Some([0.0, 511.0 / 512.0, 0.0]));
        assert!(!t.lit);
        assert_eq!(t.color, Some(Rgb5::new(31, 0, 0)));
        assert_eq!(t.texcoord, Some([2.0, 1.0]));
        let t = vertex(&gx::Vertex {
            color_source: ColorSource::Normal,
            ..v
        });
        assert!(t.lit);
        assert_eq!(t.color, None);
    }

    #[test]
    fn billboard_does_not_multiply_the_node() {
        // B1: BB node 0 (scale 2) then a material and its shape. BB replaces the matrix; the node's scale
        // must not be applied as well.
        let mut s = Spec::new(1);
        s.node_data = synth::scale_node([0x2000; 3]);
        s.sbc = vec![0x07, 0, 0x04, 0, 0x05, 0, 0x01];
        let f = parse(&s.build());
        let a = run(&f, "graphics/envmaps/x.nsbmd", &Preset::Neutral);
        assert_eq!(a.model.meshes.len(), 1);
        let m = &a.model.meshes[0];
        assert!(m.billboard);
        assert_eq!(m.matrix, IDENTITY4, "no node scale before the billboard");
        // With POSSCALE after the BB, the uniform scale is kept (the renderer applies it before its BB).
        let mut s = Spec::new(1);
        s.node_data = synth::scale_node([0x2000; 3]);
        s.pos_scale = 0x4000;
        s.sbc = vec![0x07, 0, 0x0B, 0x04, 0, 0x05, 0, 0x01];
        let f = parse(&s.build());
        let a = run(&f, "x", &Preset::Neutral);
        assert_eq!(a.model.meshes[0].matrix[0][0], 4.0);
        assert!(a.notes.is_empty(), "{:?}", a.notes);
    }

    #[test]
    fn strip_billboards_notes() {
        let mut notes = BTreeSet::new();
        let (plain, bb) = strip_billboards(
            &[
                MatrixOp::Node(0),
                MatrixOp::Billboard {
                    node: 1,
                    y_axis: true,
                },
                MatrixOp::Scale(0x2000),
            ],
            &mut notes,
        );
        assert!(bb);
        assert_eq!(plain, vec![MatrixOp::Node(0), MatrixOp::Scale(0x2000)]);
        assert_eq!(notes.len(), 1);
    }

    /// The draw list of a one-material model whose material (texture matrix with scale 2) has original size
    /// `orig` and is bound to an 8×8 16-colour texture.
    fn bound_draws(orig: u16) -> (Model, Vec<DrawItem>) {
        let mut s = Spec::new(1).with_tex0();
        s.mats[0].orig = (orig, orig);
        // TEXMTX_USE, ROTZERO, TRANSZERO, colours; the scale is present.
        s.mats[0].flag = 0x0FCD;
        s.mats[0].scale = Some([0x2000, 0x2000]);
        let f = parse(&s.build());
        let files = ModelFiles {
            name: "x",
            file: &f,
            context: &[],
        };
        let res = bind::resolve_textures(
            LoadedModel {
                name: "x",
                file: &f,
            },
            &[],
        )
        .expect("binds");
        let (model, sources) = prepare_model(
            &files,
            &Preset::Neutral,
            LampRule::ByKind,
            &HashMap::new(),
            &res,
        )
        .expect("prepares");
        assert!(matches!(sources[0], Some(TexSource::Bound { .. })));
        let draws = model.draw_list().expect("draws");
        (model, draws)
    }

    #[test]
    fn binding_writes_the_bound_parameters_before_the_sbc() {
        // B3: `bindTextures` (model_resource.cpp:468-472) writes the texture's parameter bits and magW/magH onto
        // the material before the SBC runs, so MAT's Maya texture matrix uses them.
        let (model, draws) = bound_draws(16);
        let m = &model.materials.materials[0];
        assert_eq!((m.mag_w, m.mag_h), (0x800, 0x800), "8 / 16");
        assert_eq!(
            (draws[0].tex_image_param >> 26) & 7,
            3,
            "format from the texture"
        );
        let (model1, draws1) = bound_draws(8);
        assert_eq!(model1.materials.materials[0].mag_w, 0x1000);
        let (TexMtxState::Loaded(a), TexMtxState::Loaded(b)) =
            (&draws[0].tex_mtx, &draws1[0].tex_mtx)
        else {
            panic!("texture matrices loaded by MAT");
        };
        assert_ne!(a, b, "the magnification reaches the texture matrix");
    }

    #[test]
    fn lamps_apply_before_the_alpha_test() {
        // B9: a desert car's `hlight` with file alpha 0 (transparent, its shape skipped) is drawn in the race at
        // the lamp's alpha 19, as `LampMaterial` sets it before MAT's alpha test; the path uses `\`.
        let mut s = Spec::new(2);
        s.mats[0].name = "body".into();
        s.mats[1].name = "hlight".into();
        s.mats[1].poly_attr = 0x0000_0081;
        let f = parse(&s.build());
        let neutral = run(
            &f,
            "graphics\\cars\\desert\\0\\lod1.nsbmd",
            &Preset::Neutral,
        );
        assert_eq!(neutral.model.meshes.len(), 1, "alpha 0: not drawn");
        let race = run(
            &f,
            "graphics\\cars\\desert\\0\\lod1.nsbmd",
            &Preset::Race(presets::RaceConfig::default()),
        );
        assert_eq!(race.model.meshes.len(), 2, "lamp alpha 19: drawn");
        let lamp = &race.model.materials[1];
        assert_eq!((lamp.alpha, lamp.polygon_id), (19, 47));
        assert_eq!(lamp.diffuse, Rgb5::WHITE);
        assert!(!lamp.vertex_color && !lamp.shininess_table);
        // A stadium car at rest: lamp alpha 0 → not drawn.
        let stadium = run(
            &f,
            "graphics/cars/stadium/0/lod1.nsbmd",
            &Preset::Race(presets::RaceConfig::default()),
        );
        assert_eq!(stadium.model.meshes.len(), 1);
    }

    /// `n` materials bound to `n` aliasing 1024×1024 4-colour textures (one 256 KiB image), with distinct
    /// palettes (`distinct`) or one shared palette.
    fn aliased(n: usize, distinct: bool) -> Vec<u8> {
        let mut s = Spec::new(n);
        let textures = (0..n)
            .map(|i| Tex::fmt(&format!("t{i}"), 2, 7, 7, 0))
            .collect();
        let palettes = (0..n)
            .map(|i| (format!("t{i}_pl"), if distinct { 8 * i } else { 0 }, true))
            .collect();
        s.tex0 = Some(Tex0Spec {
            textures,
            palettes,
            texdata: vec![0xE4; 1024 * 1024 / 4],
            pal: (0..4 * n as u16)
                .flat_map(|k| k.wrapping_mul(0x0421).to_le_bytes())
                .collect(),
        });
        for m in &mut s.mats {
            m.orig = (1024, 1024);
        }
        s.build()
    }

    #[test]
    fn aliased_textures_are_budgeted() {
        // B4: 64 aliasing 1024×1024 textures with distinct palettes: only the texel budget's worth is decoded,
        // the rest are untextured with an error, and nothing panics or runs away.
        let f = parse(&aliased(64, true));
        let a = run(&f, "x", &Preset::Neutral);
        let per = 1024 * 1024;
        assert_eq!(a.model.textures.len(), limits::MAX_TOTAL_TEXELS / per);
        assert!(a.stats.texels <= limits::MAX_TOTAL_TEXELS);
        assert!(!a.errors.is_empty());
        assert!(a.errors.len() <= MAX_ADAPT_ERRORS);
        // Errors past the cap are counted.
        assert_eq!(
            a.errors.len() + a.errors_suppressed,
            64 - limits::MAX_TOTAL_TEXELS / per
        );
    }

    #[test]
    fn identical_decodes_are_shared() {
        // B4: the same image and palette under 64 names decode once.
        let f = parse(&aliased(64, false));
        let mut cache = AdaptCache::default();
        let files = ModelFiles {
            name: "x",
            file: &f,
            context: &[],
        };
        let a = adapt(&files, &Preset::Neutral, &HashMap::new(), &mut cache).expect("adapts");
        assert_eq!(a.model.textures.len(), 1);
        assert!(
            a.model
                .materials
                .iter()
                .all(|m| m.texture.as_ref().is_some_and(|t| t.texture == 0))
        );
        assert_eq!(cache.textures.len(), 1);
        assert!(a.errors.is_empty(), "{:?}", a.errors);
    }

    /// One material and shape, drawn `draws` times; every shape's list is `dl`.
    fn repeated(draws: usize, dl: Option<Vec<u8>>) -> Nsbmd {
        let mut s = Spec::new(1);
        let mut sbc = vec![0x04, 0];
        for _ in 0..draws {
            sbc.extend([0x05, 0]);
        }
        sbc.push(0x01);
        s.sbc = sbc;
        s.dl = dl;
        parse(&s.build())
    }

    fn adapt_cached(f: &Nsbmd, cache: &mut AdaptCache) -> Adapted {
        let files = ModelFiles {
            name: "x",
            file: f,
            context: &[],
        };
        adapt(&files, &Preset::Neutral, &HashMap::new(), cache).expect("adapts")
    }

    #[test]
    fn many_draws_of_one_shape_decode_once() {
        // B6: tmds-core's MAX_DRAWS (4096) draws of shape 0 decode it once.
        let f = repeated(tmds_core::nsbmd::MAX_DRAWS, None);
        let mut cache = AdaptCache::default();
        let a = adapt_cached(&f, &mut cache);
        assert_eq!(a.model.meshes.len(), tmds_core::nsbmd::MAX_DRAWS);
        assert!(a.errors.is_empty(), "{:?}", a.errors);
        assert_eq!(cache.shapes.len(), 1);
    }

    /// A display list of `n` empty `BEGIN_VTXS` (packed 4 per word, triangles), then a zero word.
    fn empty_begins(n: usize) -> Vec<u8> {
        let mut w: Vec<u32> = Vec::new();
        for _ in 0..n / 4 {
            w.extend([0x4040_4040, 0, 0, 0, 0]);
        }
        w.push(0);
        w.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn empty_primitives_are_dropped_not_multiplied() {
        // Re-review blocker: 40 000 empty BEGIN_VTXS drawn MAX_DRAWS (4096) times would be 164 million empty
        // primitives (gigabytes) without touching the vertex or triangle limits. Empty primitives are dropped
        // when the shape is decoded, so every mesh is empty and nothing is multiplied.
        let f = repeated(tmds_core::nsbmd::MAX_DRAWS, Some(empty_begins(40_000)));
        let mut cache = AdaptCache::default();
        let a = adapt_cached(&f, &mut cache);
        assert_eq!(cache.shapes.len(), 1);
        assert_eq!(a.model.meshes.len(), tmds_core::nsbmd::MAX_DRAWS);
        assert!(a.model.meshes.iter().all(|m| m.primitives.is_empty()));
        assert_eq!(a.stats.vertices, 0);
    }

    #[test]
    fn renderer_refuses_too_many_primitives() {
        // Defence in depth: tmds-render counts primitives, empty or not.
        let mut model = tr::RenderModel::default();
        model.materials.push(tr::Material::default());
        model.meshes.push(tr::Mesh {
            name: String::new(),
            material: 0,
            matrix: IDENTITY4,
            normal_matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            billboard: false,
            primitives: vec![
                tr::Primitive {
                    kind: tr::PrimitiveKind::Triangles,
                    vertices: Vec::new(),
                };
                limits::MAX_PRIMITIVES + 1
            ],
        });
        assert!(matches!(
            tr::validate_model(&model),
            Err(tr::RenderError::TooLarge {
                what: "primitives",
                ..
            })
        ));
    }

    #[test]
    fn display_list_bytes_are_budgeted_per_model() {
        // Re-review blocker (cache side): many distinct CALLDL keys or aliased shapes each decode a whole list. The
        // cache charges every decode's bytes first; past MAX_CACHED_DL_BYTES the rest are refused undecoded.
        let f = repeated(1, Some(empty_begins(4)));
        let model = f.model().expect("model");
        let mut cache = AdaptCache {
            dl_bytes: MAX_CACHED_DL_BYTES,
            ..AdaptCache::default()
        };
        let item = model
            .draw_list()
            .expect("draws")
            .into_iter()
            .next()
            .expect("one draw");
        let Err(err) = cached_shape(model, &f, &item, &mut cache) else {
            panic!("a decode over the byte budget must be refused");
        };
        assert!(err.contains("exceed"), "{err}");
        assert_eq!(
            cache.dl_bytes, MAX_CACHED_DL_BYTES,
            "nothing charged for a refused decode"
        );
    }

    #[test]
    fn triangle_limit_stops_before_the_mesh_is_built() {
        // B6: a 65 537-vertex strip (65 535 triangles) drawn 5 times: the fifth draw would pass
        // MAX_TRIANGLES (262 144), so it is refused with one error before its primitives are copied.
        let f = repeated(5, Some(synth::long_strip(16_384)));
        let mut cache = AdaptCache::default();
        let a = adapt_cached(&f, &mut cache);
        assert_eq!(cache.shapes.len(), 1);
        assert_eq!(a.model.meshes.len(), 4);
        assert_eq!(a.stats.triangles, 4 * 65_535);
        assert_eq!(a.errors.len(), 1, "{:?}", a.errors);
    }

    #[test]
    fn calldl_draws_are_converted() {
        // A CALLDL of shape 0's display list (relative to the opcode) draws its strip like an SHP would.
        let mut s = Spec::new(1);
        s.sbc = vec![0x04, 0, 0x0A, 0, 0, 0, 0, 0, 0, 0, 0, 0x01];
        let mut bytes = s.build();
        let f = parse(&bytes);
        let model = f.model().expect("model");
        let shape = &model.shapes.shapes[0];
        let at = model
            .sbc
            .iter()
            .find(|i| matches!(i.cmd, tmds_core::nsbmd::sbc::SbcCommand::CallDl { .. }))
            .expect("CALLDL")
            .offset;
        let rel = (shape.dl_offset - at) as u32;
        bytes[at + 1..at + 5].copy_from_slice(&rel.to_le_bytes());
        bytes[at + 5..at + 9].copy_from_slice(&shape.size_dl.to_le_bytes());
        let f = parse(&bytes);
        let a = run(&f, "x", &Preset::Neutral);
        assert!(a.errors.is_empty(), "{:?}", a.errors);
        assert_eq!(a.model.meshes.len(), 1);
        assert_eq!(a.stats.triangles, 2);
    }

    #[test]
    fn preset_change_reuses_decodes() {
        // B12: a second conversion with another preset decodes nothing again.
        let f = parse(&Spec::new(3).with_tex0().build());
        let files = ModelFiles {
            name: "graphics/cars/stadium/0/lod1.nsbmd",
            file: &f,
            context: &[],
        };
        let mut cache = AdaptCache::default();
        let a = adapt(&files, &Preset::Neutral, &HashMap::new(), &mut cache).expect("adapts");
        let shapes = cache.shapes.len();
        let textures = cache.textures.len();
        let b = adapt(&files, &Preset::CarViewer, &HashMap::new(), &mut cache).expect("adapts");
        assert_eq!(
            (cache.shapes.len(), cache.textures.len()),
            (shapes, textures)
        );
        assert_eq!(a.model.meshes.len(), b.model.meshes.len());
        // The car viewer's slot ambient (2) replaces the file's (16).
        assert_ne!(a.model.materials[0].ambient, b.model.materials[0].ambient);
        let _ = Mat::new("unused");
    }
}
