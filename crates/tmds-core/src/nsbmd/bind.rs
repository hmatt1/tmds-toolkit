//! Material → texture/palette binding as TrackMania DS does it (spec `docs/formats/nsbmd.md` §12-14), as pure
//! functions over already-parsed files (no I/O).
//!
//! The game binds with its own texture manager instead of NitroSystem's `bindMdlTex`/`bindMdlPltt`:
//! - a model with a `TEX0` takes texture *i* of its texture→material dictionary from index *i* of its own `TEX0`
//!   (`Model::bindTextures`, `model_resource.cpp:445-451`; `createTexture`, `texture_manager.cpp:108-201`), but
//!   `createTexture` first returns any **existing** texture object of that name, from any model;
//! - a model without one looks each name up in the registered texture batches (in registration order) and then in
//!   the table of existing textures (`findTexture`, `texture_manager.cpp:251-279`);
//! - each texture's palette is the `TEX0` palette named `<texture>_pl` (`createTexture`, `:144-165`), and a
//!   palette→material entry binds the palette of the bound texture whose palette name equals it
//!   (`bindTextures`, `model_resource.cpp:478-501`).
//!
//! [`TextureManager`] reproduces that state machine; [`resolve_textures`] runs it for one model after the models
//! the game would have loaded before it, and [`game_load_context`] says which those are.

use super::model::Model;
use super::tex::{DecodeBudget, DecodedTexture, TexFormat};
use super::texmtx::fx_div;
use super::{Nsbmd, NsbmdError, ResName};

/// The texture manager's table size (`textures.resize(0x60)`, `texture_manager.cpp:102`).
pub const MAX_TEXTURES: usize = 0x60;

/// A loaded model file and its name (the game's model name, e.g. `Tracks/sta/textureBatch` or the VFS path
/// `graphics/tracks/sta/texturebatch.nsbmd`; only the "texturebatch" test reads it).
#[derive(Debug, Clone, Copy)]
pub struct LoadedModel<'a> {
    pub name: &'a str,
    pub file: &'a Nsbmd,
}

/// Whether the game treats a model as a texture batch (`ModelTable::create`, `model_resource.cpp:210-215`:
/// the normalised, lower-cased name contains `"texturebatch"`).
pub fn is_texture_batch(name: &str) -> bool {
    name.to_ascii_lowercase().contains("texturebatch")
}

/// Which file a texture or palette lives in: an index into the `loaded` slice, or the model being resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FileId {
    Loaded(usize),
    Model,
}

/// A texture object as the game's `TextureManager` creates it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameTexture {
    pub name: ResName,
    pub file: FileId,
    /// Index in that file's `TEX0` texture dictionary.
    pub texture: usize,
    pub image_param: u32,
    pub extra_param: u32,
    /// `<name>_pl` (truncated to 16 bytes).
    pub palette_name: ResName,
    /// Index in the same `TEX0`'s palette dictionary, if the lookup found it.
    pub palette: Option<usize>,
    pub palette_flag: u16,
    /// Bytes the game uploads for the palette (`getPaletteSize`).
    pub palette_size: usize,
}

impl GameTexture {
    pub fn format(&self) -> TexFormat {
        TexFormat::from_raw(self.image_param >> 26)
    }
}

/// How the game found a texture→material entry's texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Created from the model's own `TEX0` (by the binding entry's index).
    OwnTex0,
    /// The model has a `TEX0` but its texture dictionary has no entry at the binding entry's index (the game
    /// would read past the dictionary).
    OwnIndexOutOfRange,
    /// Found in a registered texture batch (`loaded` index).
    Batch(usize),
    /// An existing texture object, created earlier by another model (`loaded` index of its creator).
    Existing(usize),
    /// Not found: the materials stay untextured.
    NotFound,
}

/// One texture→material entry and what it resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryResolution {
    pub name: ResName,
    pub origin: Origin,
    /// Index into [`TextureManager::textures`] of the texture object, if any.
    pub texture: Option<usize>,
}

/// A material's binding after `bindTextures`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialBinding {
    /// The bound texture object (index into [`TextureManager::textures`]).
    pub texture: Option<usize>,
    /// The texture object whose palette is bound (normally the same as `texture`).
    pub palette_of: Option<usize>,
    /// `texImageParam` after binding: material bits 16-31 | texture bits 16-31; bits 0-15 (VRAM address) 0.
    pub tex_image_param: u32,
    /// fx32 `magW`/`magH` after binding.
    pub mag_w: i32,
    pub mag_h: i32,
}

/// The game's texture manager state (registered batches and the existing-texture table), over files the
/// caller keeps (`files[i]` for `FileId::Loaded(i)`, `model` for `FileId::Model`).
#[derive(Debug, Clone, Default)]
pub struct TextureManager {
    /// The table of texture objects in slot order (at most [`MAX_TEXTURES`]).
    pub textures: Vec<GameTexture>,
    /// Texture objects created while the table was full (returned to their creator, never found again).
    pub overflow: Vec<GameTexture>,
    /// Registered batch files (`registerModel`), in order.
    pub batches: Vec<usize>,
}

/// A handle to a texture object: in the table or in the overflow list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handle {
    Table(usize),
    Overflow(usize),
}

impl TextureManager {
    pub fn new() -> Self {
        Self::default()
    }

    fn get(&self, h: Handle) -> Option<&GameTexture> {
        match h {
            Handle::Table(i) => self.textures.get(i),
            Handle::Overflow(i) => self.overflow.get(i),
        }
    }

    fn find_existing(&self, name: &ResName) -> Option<usize> {
        self.textures.iter().position(|t| &t.name == name)
    }

    /// `TextureManager::createTexture` for texture `idx` of `file`'s `TEX0`.
    fn create(&mut self, file: &Nsbmd, id: FileId, idx: usize) -> Option<Handle> {
        let tex0 = file.tex0.as_ref()?;
        let entry = tex0.textures.get(idx)?;
        if let Some(i) = self.find_existing(&entry.name) {
            return Some(Handle::Table(i));
        }
        let palette_name = entry.name.game_palette_name();
        let palette = tex0.find_palette(&palette_name);
        let (palette_flag, palette_size) = match palette {
            Some(p) => (
                tex0.palettes.get(p).map(|e| e.flag).unwrap_or(0),
                tex0.game_palette_size(p, entry.format()),
            ),
            None => (0, 0),
        };
        let t = GameTexture {
            name: entry.name,
            file: id,
            texture: idx,
            image_param: entry.image_param,
            extra_param: entry.extra_param,
            palette_name,
            palette,
            palette_flag,
            palette_size,
        };
        if self.textures.len() < MAX_TEXTURES {
            self.textures.push(t);
            Some(Handle::Table(self.textures.len() - 1))
        } else {
            self.overflow.push(t);
            Some(Handle::Overflow(self.overflow.len() - 1))
        }
    }

    /// `TextureManager::registerModel` for a texture batch: registers it and creates every texture of its
    /// `TEX0` (outside the canvas mode, `texture_manager.cpp:281-295`).
    pub fn register_batch(&mut self, file: &Nsbmd, id: usize) {
        self.batches.push(id);
        let n = file.tex0.as_ref().map_or(0, |t| t.textures.len());
        for i in 0..n {
            self.create(file, FileId::Loaded(id), i);
        }
    }

    /// `TextureManager::findTexture`: batches first (creating on first use), then the existing table.
    fn find(&mut self, files: &[LoadedModel<'_>], name: &ResName) -> (Option<Handle>, Origin) {
        for k in 0..self.batches.len() {
            let id = self.batches[k];
            let Some(lm) = files.get(id) else { continue };
            let Some(tex0) = lm.file.tex0.as_ref() else {
                continue;
            };
            if let Some(j) = tex0.textures.iter().position(|t| &t.name == name) {
                return (
                    self.create(lm.file, FileId::Loaded(id), j),
                    Origin::Batch(id),
                );
            }
        }
        match self.find_existing(name) {
            Some(i) => {
                let creator = match self.textures.get(i).map(|t| t.file) {
                    Some(FileId::Loaded(c)) => c,
                    _ => usize::MAX,
                };
                (Some(Handle::Table(i)), Origin::Existing(creator))
            }
            None => (None, Origin::NotFound),
        }
    }

    /// `Model::bindTextures` (`model_resource.cpp:434-521`) for a non-batch model.
    pub fn bind(
        &mut self,
        files: &[LoadedModel<'_>],
        file: &Nsbmd,
        id: FileId,
    ) -> Result<Binding, NsbmdError> {
        let model = file.model()?;
        let mb = &model.materials;
        let mut list: Vec<Handle> = Vec::new();
        let mut entries = Vec::with_capacity(mb.tex_to_mat.len());
        for (i, e) in mb.tex_to_mat.iter().enumerate() {
            let (h, origin) = match &file.tex0 {
                Some(tex0) => {
                    if i >= tex0.textures.len() {
                        (None, Origin::OwnIndexOutOfRange)
                    } else {
                        let before = self.textures.len();
                        let h = self.create(file, id, i);
                        let origin = match h {
                            Some(Handle::Table(k)) if k < before => {
                                match self.textures.get(k).map(|t| t.file) {
                                    Some(FileId::Loaded(c)) => Origin::Existing(c),
                                    _ => Origin::OwnTex0,
                                }
                            }
                            _ => Origin::OwnTex0,
                        };
                        (h, origin)
                    }
                }
                None => self.find(files, &e.name),
            };
            if let Some(h) = h {
                list.push(h);
            }
            entries.push(EntryResolution {
                name: e.name,
                origin,
                texture: match h {
                    Some(Handle::Table(k)) => Some(k),
                    _ => None,
                },
            });
        }
        let mut materials: Vec<MaterialBinding> = mb
            .materials
            .iter()
            .map(|m| MaterialBinding {
                texture: None,
                palette_of: None,
                tex_image_param: m.tex_image_param,
                mag_w: m.mag_w,
                mag_h: m.mag_h,
            })
            .collect();
        for e in &mb.tex_to_mat {
            for &h in &list {
                let Some(t) = self.get(h) else { continue };
                if t.name != e.name {
                    continue;
                }
                let (w, hgt) = (
                    (t.extra_param & 0x7FF) as i32,
                    ((t.extra_param >> 11) & 0x7FF) as i32,
                );
                for &mi in &e.materials {
                    let Some(m) = mb.materials.get(usize::from(mi)) else {
                        continue;
                    };
                    let Some(b) = materials.get_mut(usize::from(mi)) else {
                        continue;
                    };
                    b.tex_image_param =
                        (b.tex_image_param & 0xFFFF_0000) | (t.image_param & 0xFFFF_0000);
                    let (ow, oh) = (i32::from(m.orig_width), i32::from(m.orig_height));
                    b.mag_w = if w != ow {
                        fx_div(w << 12, ow << 12)
                    } else {
                        0x1000
                    };
                    b.mag_h = if hgt != oh {
                        fx_div(hgt << 12, oh << 12)
                    } else {
                        0x1000
                    };
                    b.texture = match h {
                        Handle::Table(k) => Some(k),
                        Handle::Overflow(_) => None,
                    };
                }
            }
        }
        for e in &mb.pltt_to_mat {
            for &h in &list {
                let Some(t) = self.get(h) else { continue };
                if t.palette_name != e.name {
                    continue;
                }
                for &mi in &e.materials {
                    if let Some(b) = materials.get_mut(usize::from(mi)) {
                        b.palette_of = match h {
                            Handle::Table(k) => Some(k),
                            Handle::Overflow(_) => None,
                        };
                    }
                }
            }
        }
        Ok(Binding { entries, materials })
    }

    /// Decodes a texture object with the palette of `palette_of` (normally itself).
    pub fn decode(
        &self,
        files: &[LoadedModel<'_>],
        model: &Nsbmd,
        texture: usize,
        palette_of: Option<usize>,
    ) -> Result<DecodedTexture, NsbmdError> {
        self.decode_inner(files, model, texture, palette_of, None)
    }

    /// [`TextureManager::decode`], charging `budget` with the texture's size before decoding.
    pub fn decode_budgeted(
        &self,
        files: &[LoadedModel<'_>],
        model: &Nsbmd,
        texture: usize,
        palette_of: Option<usize>,
        budget: &mut DecodeBudget,
    ) -> Result<DecodedTexture, NsbmdError> {
        self.decode_inner(files, model, texture, palette_of, Some(budget))
    }

    fn decode_inner(
        &self,
        files: &[LoadedModel<'_>],
        model: &Nsbmd,
        texture: usize,
        palette_of: Option<usize>,
        budget: Option<&mut DecodeBudget>,
    ) -> Result<DecodedTexture, NsbmdError> {
        let file_of = |id: FileId| -> Result<&Nsbmd, NsbmdError> {
            match id {
                FileId::Model => Ok(model),
                FileId::Loaded(i) => {
                    files
                        .get(i)
                        .map(|l| l.file)
                        .ok_or(NsbmdError::IndexOutOfRange {
                            what: "loaded files",
                            index: i,
                            count: files.len(),
                        })
                }
            }
        };
        let t = self
            .textures
            .get(texture)
            .ok_or(NsbmdError::IndexOutOfRange {
                what: "texture objects",
                index: texture,
                count: self.textures.len(),
            })?;
        let no_tex0 = || NsbmdError::Invalid {
            what: "texture object",
            reason: "its file has no TEX0".into(),
        };
        let tex0 = file_of(t.file)?.tex0.as_ref().ok_or_else(no_tex0)?;
        let entry = tex0.texture(t.texture)?;
        if let Some(b) = budget {
            b.charge(entry.width(), entry.height())?;
        }
        let palette: Vec<u16> = match palette_of.and_then(|p| self.textures.get(p)) {
            Some(pt) => match pt.palette {
                Some(pi) => {
                    let ptex0 = file_of(pt.file)?.tex0.as_ref().ok_or_else(no_tex0)?;
                    ptex0.palette_colors(pi, entry.format())?
                }
                None => Vec::new(),
            },
            None => Vec::new(),
        };
        let (img, idx) = tex0.image_bytes(entry)?;
        super::tex::decode_texels(entry, img, idx, &palette)
    }
}

/// What `bindTextures` did for one model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// Per texture→material entry, in dictionary order.
    pub entries: Vec<EntryResolution>,
    /// Per material.
    pub materials: Vec<MaterialBinding>,
}

/// The result of [`resolve_textures`]: the manager's final state and the model's binding.
#[derive(Debug, Clone)]
pub struct Resolution {
    pub manager: TextureManager,
    /// `None` when the model itself is a texture batch (the game never binds a batch's materials).
    pub binding: Option<Binding>,
}

impl Resolution {
    /// The texture object bound to material `m`, if any.
    pub fn material_texture(&self, m: usize) -> Option<&GameTexture> {
        let b = self.binding.as_ref()?.materials.get(m)?;
        self.manager.textures.get(b.texture?)
    }

    /// Decodes material `m`'s texture with its bound palette (`None` when untextured).
    pub fn decode_material(
        &self,
        files: &[LoadedModel<'_>],
        model: &Nsbmd,
        m: usize,
    ) -> Result<Option<DecodedTexture>, NsbmdError> {
        let Some(b) = self.binding.as_ref().and_then(|b| b.materials.get(m)) else {
            return Ok(None);
        };
        match b.texture {
            Some(t) => self.manager.decode(files, model, t, b.palette_of).map(Some),
            None => Ok(None),
        }
    }

    /// [`Resolution::decode_material`] through a [`DecodeBudget`].
    pub fn decode_material_budgeted(
        &self,
        files: &[LoadedModel<'_>],
        model: &Nsbmd,
        m: usize,
        budget: &mut DecodeBudget,
    ) -> Result<Option<DecodedTexture>, NsbmdError> {
        let Some(b) = self.binding.as_ref().and_then(|b| b.materials.get(m)) else {
            return Ok(None);
        };
        match b.texture {
            Some(t) => self
                .manager
                .decode_budgeted(files, model, t, b.palette_of, budget)
                .map(Some),
            None => Ok(None),
        }
    }
}

/// Runs the game's texture binding for `model` after the files in `loaded` were loaded, in that order: texture
/// batches are registered (all their textures created), every other file is bound (its textures created or
/// found), then `model` is bound. Pure: the result depends only on the arguments.
pub fn resolve_textures(
    model: LoadedModel<'_>,
    loaded: &[LoadedModel<'_>],
) -> Result<Resolution, NsbmdError> {
    let mut manager = TextureManager::new();
    for (i, lm) in loaded.iter().enumerate() {
        if is_texture_batch(lm.name) {
            manager.register_batch(lm.file, i);
        } else {
            manager.bind(loaded, lm.file, FileId::Loaded(i))?;
        }
    }
    let binding = if is_texture_batch(model.name) {
        None
    } else {
        Some(manager.bind(loaded, model.file, FileId::Model)?)
    };
    Ok(Resolution { manager, binding })
}

/// The models the game has loaded and bound before it binds `name`'s textures, in order (lower-case model
/// names without `graphics/` or `.nsbmd`; the caller keeps those that exist). One context per model, the
/// screen that shows it:
/// - `tracks/<env>/...` (not the batch itself): `tracks/<env>/texturebatch`, registered first by the track
///   scene (`ov002_track_scene.cpp:246-290`);
/// - `cars/<car>/<skin>/lod0`: nothing (the car viewer releases every model and loads the one asked for:
///   `CarViewerScreen::loadCarModel`, `car_viewer.cpp:121-144`);
/// - `cars/<car>/<skin>/lod1`: nothing (the race keeps it first: `PlayerCar::PlayerCar`,
///   `ov002_player_car.cpp:495-510`);
/// - `cars/<car>/<skin>/lod<n>shop`: `cars/<car>/<skin>/lod1`, `cars/<car>/lwheel`
///   (`ShopSkinListScreen::loadSkinModel`, `shop_skin_viewer.cpp:272-284`);
/// - other models in `cars/<car>/<skin>/` (lod3, hubs `fl`/`fr`/`rl`/`rr`): `cars/<car>/<skin>/lod1`,
///   `cars/<car>/lwheel`, `cars/<car>/rwheel` (the race keeps lod1, then each wheel and its hub:
///   `ov002_player_car.cpp:495-586`; lod3 is bound when first shown);
/// - `cars/<car>/rwheel`: `cars/<car>/lwheel`; `cars/<car>/shadow`: both wheels (`:542-616`);
/// - anything else: nothing.
///
/// Not included: in a race, the track's texture batch is also registered before the cars are created, so a
/// car texture missing from these files would still be found there if the batch has one of that name; callers
/// that model a race can put the batch first.
///
/// Accepts either form of the name (`Cars/Stadium/3/lod3`, `graphics/cars/stadium/3/lod3.nsbmd`, `\` or `/`).
pub fn game_load_context(name: &str) -> Vec<String> {
    let mut n = name.to_ascii_lowercase().replace('\\', "/");
    if let Some(s) = n.strip_prefix("graphics/") {
        n = s.to_owned();
    }
    if let Some(s) = n.strip_suffix(".nsbmd") {
        n = s.to_owned();
    }
    let parts: Vec<&str> = n.split('/').collect();
    match parts.as_slice() {
        ["tracks", env, piece] if *piece != "texturebatch" => {
            vec![format!("tracks/{env}/texturebatch")]
        }
        ["cars", _, _, "lod0" | "lod1"] => Vec::new(),
        ["cars", car, skin, file] if file.starts_with("lod") && file.ends_with("shop") => {
            vec![
                format!("cars/{car}/{skin}/lod1"),
                format!("cars/{car}/lwheel"),
            ]
        }
        ["cars", car, skin, _] => vec![
            format!("cars/{car}/{skin}/lod1"),
            format!("cars/{car}/lwheel"),
            format!("cars/{car}/rwheel"),
        ],
        ["cars", car, "rwheel"] => vec![format!("cars/{car}/lwheel")],
        ["cars", car, "shadow"] => vec![format!("cars/{car}/lwheel"), format!("cars/{car}/rwheel")],
        _ => Vec::new(),
    }
}

/// Every texture→material name of `model` that resolves to nothing among `loaded` (convenience for reports).
pub fn unresolved_names(model: &Model, binding: &Binding) -> Vec<ResName> {
    model
        .materials
        .tex_to_mat
        .iter()
        .zip(&binding.entries)
        .filter(|(_, r)| r.texture.is_none())
        .map(|(e, _)| e.name)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_rules() {
        assert_eq!(
            game_load_context("graphics/tracks/sta/StaRoad.nsbmd"),
            ["tracks/sta/texturebatch"]
        );
        assert!(game_load_context("Tracks/sta/textureBatch").is_empty());
        assert_eq!(
            game_load_context("Cars/Stadium/3/lod0shop"),
            ["cars/stadium/3/lod1", "cars/stadium/lwheel"]
        );
        assert!(game_load_context("cars/stadium/3/lod1").is_empty());
        assert!(game_load_context("cars/stadium/3/lod0").is_empty());
        assert_eq!(
            game_load_context("cars/rally/1/lod3"),
            [
                "cars/rally/1/lod1",
                "cars/rally/lwheel",
                "cars/rally/rwheel"
            ]
        );
        assert_eq!(
            game_load_context("cars/desert/shadow"),
            ["cars/desert/lwheel", "cars/desert/rwheel"]
        );
        assert!(game_load_context("sky/sta/sky_day").is_empty());
        assert!(is_texture_batch("Tracks/sta/textureBatch"));
        assert!(!is_texture_batch("Tracks/sta/road"));
    }

    #[test]
    fn palette_name_rule() {
        let n = ResName::new("glass").unwrap();
        assert_eq!(n.game_palette_name(), ResName::new("glass_pl").unwrap());
        let n = ResName::new("abcdefghijklmn").unwrap(); // 14 chars: "_p" fits
        assert_eq!(n.game_palette_name().to_text(), "abcdefghijklmn_p");
        let n = ResName::new("abcdefghijklmnop").unwrap();
        assert_eq!(n.game_palette_name(), n);
    }
}
