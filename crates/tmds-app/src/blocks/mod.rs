//! Block viewer: the track pieces of each environment as the editor groups them, with their display names in a
//! chosen language, the piece's model (ground or raised variant, `_low`, rotation 0–3) drawn as the game places
//! it, and toggleable overlays: the footprint cells, the collision mesh's edges by surface type and the trigger
//! rectangles. The side panel lists the piece's roles, shape, files, shop entry and trigger values.
//!
//! A whole-ROM view ([`crate::viewers::SOURCE_VIEWS`]), built when the ROM loads and dropped with it. The catalog
//! (`tmds_core::pieces::Catalog`) and the texts are read once, the first time the view is shown; piece lists are
//! computed when the environment or language changes, filtered when the filter changes, and drawn virtualized.
//! Selecting a piece converts its model (the environment's `textureBatch` in the load context) and builds its
//! overlays once, frees the previous piece's GPU buffers, and uploads on the shared renderer; frames are drawn only
//! when something changed. The view model (no GPU) is in [`scene`].

#[cfg(all(test, not(target_arch = "wasm32")))]
mod rom_tests;
pub mod scene;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use eframe::egui;
use tmds_core::pieces::{Catalog, EnvCatalog, Environment, FolderEntry, Piece, Role};
use tmds_core::strings::Language;
use tmds_render::math::IDENTITY4;
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{self as tr, ViewMode, Wireframe};

use crate::model_view::adapter::AdaptCache;
use crate::model_view::camera::Orbit;
use crate::model_view::{GpuView, Library, RepaintWaker, scene_for, target_size};
use crate::rom_source::RomSource;
use crate::viewers::{SourceContext, SourceView, swatch};
use scene::{NameSource, PieceRow, PieceView, Placement, Texts, Variant};

/// Largest offscreen target side, in pixels (as the model viewer).
const MAX_VIEW_SIDE: u32 = 4096;

pub fn open(cx: &SourceContext) -> Box<dyn SourceView> {
    Box::new(BlocksView::new(cx))
}

/// The catalog and texts, read once per ROM.
struct Data {
    catalog: Catalog,
    /// The race's daytime colours by environment (`config/tracks`).
    race: [RaceConfig; 3],
    texts: Result<Texts, String>,
}

enum DataState {
    /// Not read yet: the first frame shows a message, the next reads.
    NotRead,
    Reading,
    Ready(Box<Data>),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Browse {
    Folders,
    All,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PresetChoice {
    Race,
    Neutral,
}

impl PresetChoice {
    fn preset(self, race: RaceConfig) -> Preset {
        match self {
            Self::Race => Preset::Race(race),
            Self::Neutral => Preset::Neutral,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Race => "Race lighting",
            Self::Neutral => "Neutral (file colours)",
        }
    }
}

/// Overlay slots.
const FOOTPRINT: usize = 0;
const COLLISION: usize = 1;
const TRIGGERS: usize = 2;

/// The view's GPU errors, kept apart so that one step cannot clear another's: an upload error stays until the next
/// upload attempt (not cleared by the fallback upload or a successful render in the same frame), a render error
/// until the next render, a target error until a target is made, and an error the renderer's scopes report later
/// until the next upload.
#[derive(Debug, Default)]
struct GpuErrors {
    target: Option<String>,
    model_upload: Option<String>,
    overlay_upload: Option<String>,
    render: Option<String>,
    scope: Option<String>,
}

impl GpuErrors {
    /// A new model upload is attempted: the previous upload's errors no longer apply.
    fn begin_upload(&mut self) {
        self.model_upload = None;
        self.scope = None;
    }

    fn messages(&self) -> impl Iterator<Item = &String> {
        [
            &self.target,
            &self.model_upload,
            &self.overlay_upload,
            &self.render,
            &self.scope,
        ]
        .into_iter()
        .flatten()
    }
}

struct BlocksView {
    rom: Rc<RomSource>,
    library: Library,
    state: DataState,
    env: Environment,
    language: Language,
    /// Rows of `env` in `language`, and the row of each id.
    rows: Vec<PieceRow>,
    row_of: HashMap<u8, usize>,
    rows_for: Option<(Environment, Language)>,
    texts_error: Option<String>,
    browse: Browse,
    folder: usize,
    filter: String,
    filtered: Vec<usize>,
    filtered_for: Option<(String, Environment, Language)>,
    placement: Option<Placement>,
    view: Option<PieceView>,
    view_error: Option<String>,
    cache: AdaptCache,
    preset: PresetChoice,
    show: [bool; 3],
    on_top: bool,
    view_mode: ViewMode,
    wireframe: Wireframe,
    orbit: Orbit,
    gpu: Option<GpuView>,
    overlays: [Option<tr::GpuOverlay>; 3],
    upload_model: bool,
    upload_overlays: bool,
    render_needed: bool,
    errors: GpuErrors,
    /// The selected piece's row in its own environment (the list may show another).
    heading: Option<PieceRow>,
}

impl BlocksView {
    fn new(cx: &SourceContext) -> Self {
        Self {
            rom: Rc::clone(&cx.rom),
            library: Library::new(Some(Rc::clone(&cx.source))),
            state: DataState::NotRead,
            env: Environment::Stadium,
            language: scene::default_language(),
            rows: Vec::new(),
            row_of: HashMap::new(),
            rows_for: None,
            texts_error: None,
            browse: Browse::Folders,
            folder: 0,
            filter: String::new(),
            filtered: Vec::new(),
            filtered_for: None,
            placement: None,
            view: None,
            view_error: None,
            cache: AdaptCache::default(),
            preset: PresetChoice::Race,
            show: [true, true, true],
            on_top: true,
            view_mode: ViewMode::Shaded,
            wireframe: Wireframe::Off,
            orbit: Orbit::default(),
            gpu: cx.render_state.as_ref().map(GpuView::new),
            overlays: [None, None, None],
            upload_model: false,
            upload_overlays: false,
            render_needed: true,
            errors: GpuErrors::default(),
            heading: None,
        }
    }

    fn read(&self) -> impl Fn(&str) -> Option<Vec<u8>> + '_ {
        |p| self.library.read(p)
    }

    /// Reads the catalog and the texts (once).
    fn read_data(&mut self) {
        let catalog = self
            .rom
            .with_views(|rom, vfs| Catalog::from_rom(rom, vfs).map_err(|e| e.to_string()))
            .and_then(|r| r);
        self.state = match catalog {
            Ok(catalog) => {
                let read = self.read();
                let texts = Texts::load(&read);
                match crate::tracks::scene::race_colours(&read) {
                    Ok(race) => DataState::Ready(Box::new(Data {
                        catalog,
                        race,
                        texts,
                    })),
                    Err(e) => DataState::Failed(format!("The race colours cannot be read: {e}")),
                }
            }
            Err(e) => DataState::Failed(format!("The block catalog cannot be read: {e}")),
        };
    }

    /// Recomputes the rows when the environment or language changed.
    fn refresh_rows(&mut self) {
        if self.rows_for == Some((self.env, self.language)) {
            return;
        }
        let DataState::Ready(data) = &mut self.state else {
            return;
        };
        let library = &self.library;
        let read = |p: &str| library.read(p);
        let table = match &mut data.texts {
            Ok(t) => t.table(self.language, &read).map(Some),
            Err(e) => Err(e.clone()),
        };
        let cat = data.catalog.env(self.env);
        let (table, err) = match table {
            Ok(t) => (t, None),
            Err(e) => (None, Some(e)),
        };
        self.rows = scene::piece_rows(cat, table);
        // The selected piece's heading, in its own environment and the (possibly new) language.
        self.heading = self
            .placement
            .and_then(|p| scene::heading_row(&data.catalog.envs, &p, table));
        self.texts_error = err;
        self.row_of = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id, i))
            .collect();
        self.rows_for = Some((self.env, self.language));
        self.filtered_for = None;
    }

    fn refilter(&mut self) {
        let key = (self.filter.clone(), self.env, self.language);
        if self.filtered_for.as_ref() == Some(&key) {
            return;
        }
        let needle = self.filter.to_lowercase();
        self.filtered = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                needle.is_empty()
                    || r.title.to_lowercase().contains(&needle)
                    || r.secondary.to_lowercase().contains(&needle)
            })
            .map(|(i, _)| i)
            .collect();
        self.filtered_for = Some(key);
    }

    fn select(&mut self, id: u8) {
        let p = Placement {
            env: self.env,
            id,
            variant: Variant::Ground,
            low: false,
            rotation: self.placement.map_or(0, |p| p.rotation),
        };
        self.place(p, true);
    }

    /// The selected piece's heading row, resolved in the placement's environment.
    fn update_heading(&mut self) {
        let (DataState::Ready(data), Some(p)) = (&mut self.state, self.placement) else {
            self.heading = None;
            return;
        };
        let library = &self.library;
        let read = |path: &str| library.read(path);
        let table = match &mut data.texts {
            Ok(t) => t.table(self.language, &read).ok(),
            Err(_) => None,
        };
        self.heading = scene::heading_row(&data.catalog.envs, &p, table);
    }

    /// Builds the view of a placement. `refit`: frame the camera on it.
    fn place(&mut self, p: Placement, refit: bool) {
        let DataState::Ready(data) = &self.state else {
            return;
        };
        let old_model = self.view.as_ref().map(|v| v.model_path.clone());
        let same_piece = self
            .placement
            .is_some_and(|o| (o.env, o.id, o.variant, o.low) == (p.env, p.id, p.variant, p.low));
        if !same_piece {
            // A new model: drop the previous decodes.
            self.cache = AdaptCache::default();
        }
        let library = &self.library;
        let read = |path: &str| library.read(path);
        let built = scene::build_piece_view(
            &data.catalog,
            p,
            &self.preset.preset(data.race[p.env.index()]),
            &mut self.cache,
            &read,
        );
        match built {
            Ok(v) => {
                if old_model.as_deref() != Some(v.model_path.as_str()) || !same_piece {
                    self.upload_model = true;
                }
                if refit {
                    self.orbit = Orbit::fitted(v.bounds);
                }
                self.placement = Some(v.placement);
                self.view = Some(v);
                self.view_error = None;
            }
            Err(e) => {
                self.placement = Some(p);
                self.view = None;
                self.view_error = Some(e);
                self.upload_model = true;
            }
        }
        self.upload_overlays = true;
        self.render_needed = true;
        self.update_heading();
    }

    fn browser(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for e in Environment::ALL {
                if ui.selectable_label(self.env == e, e.name()).clicked() && self.env != e {
                    self.env = e;
                    self.folder = 0;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Language");
            egui::ComboBox::from_id_salt("blocks_language")
                .selected_text(self.language.label())
                .show_ui(ui, |ui| {
                    for l in Language::ALL {
                        ui.selectable_value(&mut self.language, l, l.label());
                    }
                })
                .response
                .on_hover_text(
                    "Shop pieces show their shop text in this language; other pieces their chunk name \
                     (the game shows them as icons only).",
                );
        });
        self.refresh_rows();
        if let Some(e) = &self.texts_error {
            ui.colored_label(ui.visuals().warn_fg_color, format!("Texts: {e}"));
        }
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.browse, Browse::Folders, "Editor folders");
            ui.selectable_value(&mut self.browse, Browse::All, "All pieces");
        });
        ui.separator();
        if self.browse == Browse::All {
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("Filter by name or id")
                    .desired_width(f32::INFINITY),
            );
            self.refilter();
            ui.weak(format!(
                "{} of {} pieces",
                self.filtered.len(),
                self.rows.len()
            ));
        }
        let mut clicked = None;
        let DataState::Ready(data) = &self.state else {
            return;
        };
        let cat = data.catalog.env(self.env);
        let selected = self.placement.filter(|p| p.env == self.env).map(|p| p.id);
        let row_h = ui.text_style_height(&egui::TextStyle::Body) * 2.0 + 6.0;
        match self.browse {
            Browse::Folders => {
                if cat.folders.is_empty() {
                    ui.weak("This environment has no editor folders.");
                    return;
                }
                let folder = self.folder.min(cat.folders.len() - 1);
                // Breadcrumb: root … current.
                let mut chain = vec![folder];
                while let Some(p) = chain
                    .last()
                    .and_then(|&f| cat.folders.get(f))
                    .and_then(|f| f.parent)
                {
                    if chain.contains(&p) || chain.len() > tmds_core::pieces::MAX_FOLDER_DEPTH + 1 {
                        break;
                    }
                    chain.push(p);
                }
                chain.reverse();
                let mut go = None;
                ui.horizontal_wrapped(|ui| {
                    for (k, &f) in chain.iter().enumerate() {
                        if k > 0 {
                            ui.label("›");
                        }
                        let name = cat.folders.get(f).map_or("?", |fo| fo.name.as_str());
                        if ui.link(name).clicked() {
                            go = Some(f);
                        }
                    }
                });
                let entries = cat
                    .folders
                    .get(folder)
                    .map_or(&[][..], |f| f.entries.as_slice());
                egui::ScrollArea::vertical()
                    .id_salt("blocks_folder")
                    .auto_shrink([false, false])
                    .show_rows(ui, row_h, entries.len(), |ui, range| {
                        for (slot, e) in entries.get(range).unwrap_or(&[]) {
                            match e {
                                FolderEntry::Folder { folder: f, .. } => {
                                    let name =
                                        cat.folders.get(*f).map_or("?", |fo| fo.name.as_str());
                                    if ui
                                        .add_sized(
                                            [ui.available_width(), row_h - 4.0],
                                            egui::Button::new(folder_label(*slot, name)),
                                        )
                                        .clicked()
                                    {
                                        go = Some(*f);
                                    }
                                }
                                FolderEntry::Piece { id } => {
                                    if let Some(r) =
                                        self.row_of.get(id).and_then(|&i| self.rows.get(i))
                                        && row_button(
                                            ui,
                                            r,
                                            selected == Some(*id),
                                            row_h,
                                            Some(*slot),
                                        )
                                    {
                                        clicked = Some(*id);
                                    }
                                }
                            }
                        }
                    });
                if let Some(f) = go {
                    self.folder = f;
                }
            }
            Browse::All => {
                egui::ScrollArea::vertical()
                    .id_salt("blocks_all")
                    .auto_shrink([false, false])
                    .show_rows(ui, row_h, self.filtered.len(), |ui, range| {
                        for &i in self.filtered.get(range).unwrap_or(&[]) {
                            if let Some(r) = self.rows.get(i)
                                && row_button(ui, r, selected == Some(r.id), row_h, None)
                            {
                                clicked = Some(r.id);
                            }
                        }
                    });
            }
        }
        if let Some(id) = clicked {
            self.select(id);
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let Some(p) = self.placement else {
            ui.weak("Pick a piece on the left.");
            return;
        };
        let DataState::Ready(data) = &self.state else {
            return;
        };
        let Some(piece) = data.catalog.env(p.env).pieces.get(&p.id) else {
            return;
        };
        let variants = scene::variants(p.env, piece);
        let mut next = p;
        let mut preset_changed = false;
        ui.horizontal_wrapped(|ui| {
            if variants.len() > 1 {
                egui::ComboBox::from_id_salt("blocks_variant")
                    .selected_text(
                        variants
                            .iter()
                            .find(|(v, _, _)| *v == p.variant)
                            .map_or("?", |(_, l, _)| l.as_str()),
                    )
                    .show_ui(ui, |ui| {
                        for (v, label, model) in &variants {
                            ui.selectable_value(&mut next.variant, *v, label)
                                .on_hover_text(model);
                        }
                    })
                    .response
                    .on_hover_text(
                        "Ground: the piece at grid y 0. Raised: at grid y ≥ 1 with a name2 \
                         (track-pieces.md §2.6, §4.1).",
                    );
            }
            let has_low = self.view.as_ref().is_some_and(|v| v.has_low);
            ui.add_enabled_ui(has_low, |ui| {
                ui.checkbox(&mut next.low, "_low")
                    .on_hover_text("The low-detail model the game draws far away (when it exists)");
            });
            ui.label("Rotation");
            for r in 0..4u8 {
                ui.selectable_value(&mut next.rotation, r, format!("{}°", u32::from(r) * 90));
            }
            ui.separator();
            let before = self.show;
            ui.checkbox(&mut self.show[FOOTPRINT], "Footprint");
            ui.checkbox(&mut self.show[COLLISION], "Collision");
            ui.checkbox(&mut self.show[TRIGGERS], "Triggers");
            let on_top = self.on_top;
            ui.checkbox(&mut self.on_top, "Over the model")
                .on_hover_text("Draw the overlays over the model instead of hidden behind it");
            if before != self.show || on_top != self.on_top {
                self.render_needed = true;
            }
        });
        ui.horizontal_wrapped(|ui| {
            let preset = self.preset;
            egui::ComboBox::from_id_salt("blocks_preset")
                .selected_text(self.preset.label())
                .show_ui(ui, |ui| {
                    for c in [PresetChoice::Race, PresetChoice::Neutral] {
                        ui.selectable_value(&mut self.preset, c, c.label());
                    }
                });
            let (view, wire) = (self.view_mode, self.wireframe);
            egui::ComboBox::from_id_salt("blocks_view_mode")
                .selected_text(match self.view_mode {
                    ViewMode::Shaded => "Shaded",
                    ViewMode::Normals => "Normals",
                    ViewMode::VertexColors => "Vertex colours",
                    ViewMode::Uvs => "Texture coordinates",
                    ViewMode::Texture => "Texture only",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.view_mode, ViewMode::Shaded, "Shaded");
                    ui.selectable_value(&mut self.view_mode, ViewMode::Texture, "Texture only");
                    ui.selectable_value(&mut self.view_mode, ViewMode::Normals, "Normals");
                });
            egui::ComboBox::from_id_salt("blocks_wire")
                .selected_text(match self.wireframe {
                    Wireframe::Off => "No wireframe",
                    Wireframe::Overlay => "Wireframe over model",
                    Wireframe::Only => "Wireframe only",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.wireframe, Wireframe::Off, "No wireframe");
                    ui.selectable_value(
                        &mut self.wireframe,
                        Wireframe::Overlay,
                        "Wireframe over model",
                    );
                    ui.selectable_value(&mut self.wireframe, Wireframe::Only, "Wireframe only");
                });
            if view != self.view_mode || wire != self.wireframe {
                self.render_needed = true;
            }
            if ui.button("Reset view").clicked() {
                self.orbit.reset(self.view.as_ref().and_then(|v| v.bounds));
                self.render_needed = true;
            }
            preset_changed = preset != self.preset;
        });
        if preset_changed {
            // Same model, other load-time edits: convert again (decodes are reused) and re-upload.
            self.place(next, false);
            self.upload_model = true;
        } else if next != p {
            let refit = (next.variant, next.low) != (p.variant, p.low);
            self.place(next, refit);
        }
        ui.weak("Drag: rotate · right-drag: pan · wheel: zoom · double-click: reset");
    }

    fn viewport(&mut self, ui: &mut egui::Ui) {
        let race = match (&self.state, self.placement) {
            (DataState::Ready(data), Some(p)) => data.race[p.env.index()],
            _ => RaceConfig::default(),
        };
        let Some(gpu) = &mut self.gpu else {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "No wgpu render state: pieces cannot be drawn.",
            );
            return;
        };
        if let Some(lost) = gpu.shared.health.device_lost() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("The GPU device was lost ({lost}); reload the app to draw again."),
            );
            return;
        }
        let size = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        let max_side = MAX_VIEW_SIDE.min(gpu.shared.rs.device.limits().max_texture_dimension_2d);
        let px = target_size(rect.size(), ppp, max_side);
        match gpu.ensure_target(px) {
            Ok(true) => self.render_needed = true,
            Ok(false) => {}
            Err(e) => {
                self.errors.target = Some(e);
                return;
            }
        }
        self.errors.target = None;
        let bounds = self.view.as_ref().and_then(|v| v.bounds);
        if response.dragged_by(egui::PointerButton::Primary) {
            let d = response.drag_delta();
            self.orbit.rotate(d.x, d.y);
            self.render_needed = true;
        }
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            let d = response.drag_delta();
            self.orbit.pan(d.x, d.y, rect.height());
            self.render_needed = true;
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.orbit.zoom(scroll);
                self.render_needed = true;
            }
        }
        if response.double_clicked() {
            self.orbit.reset(bounds);
            self.render_needed = true;
        }

        let mut renderer = gpu.shared.renderer.borrow_mut();
        if self.upload_model {
            // Free the previous piece's buffers before uploading the next.
            gpu.model = None;
            let empty = tr::RenderModel::default();
            let model = match self.view.as_ref().map(|v| &v.adapted) {
                Some(Ok(a)) => &a.model,
                _ => &empty,
            };
            self.errors.begin_upload();
            match renderer.upload(model) {
                Ok(m) => gpu.model = Some(m),
                Err(e) => {
                    // Kept until the next upload: the fallback below and the render after it don't clear it.
                    self.errors.model_upload = Some(format!("model upload: {e}"));
                    // Still draw the overlays.
                    gpu.model = renderer.upload(&empty).ok();
                }
            }
            self.upload_model = false;
            self.render_needed = true;
        }
        if self.upload_overlays {
            self.overlays = [None, None, None];
            self.errors.overlay_upload = None;
            if let Some(v) = &self.view {
                let sources = [
                    Some(&v.footprint),
                    v.collision.as_ref().ok(),
                    Some(&v.triggers),
                ];
                for (slot, o) in sources.into_iter().enumerate() {
                    if let Some(o) = o {
                        match renderer.upload_overlay(o) {
                            Ok(g) => self.overlays[slot] = Some(g),
                            Err(e) => {
                                self.errors.overlay_upload = Some(format!("overlay upload: {e}"));
                            }
                        }
                    }
                }
            }
            self.upload_overlays = false;
            self.render_needed = true;
        }
        if self.render_needed {
            if let (Some(model), Some(target)) = (&gpu.model, &gpu.target) {
                let mut s = scene_for(
                    &self.preset.preset(race),
                    &self.orbit,
                    self.view_mode,
                    self.wireframe,
                );
                let mut draws = Vec::new();
                if let Some(v) = &self.view {
                    s.model = v.transform;
                    let to_piece_space = scene::inverse_matrix(&v.transform);
                    for (slot, g) in self.overlays.iter().enumerate() {
                        if let (true, Some(g)) = (self.show[slot], g) {
                            draws.push(tr::OverlayDraw {
                                overlay: g,
                                matrix: if slot == COLLISION {
                                    IDENTITY4
                                } else {
                                    to_piece_space
                                },
                                depth_test: !self.on_top,
                            });
                        }
                    }
                }
                self.errors.render = renderer
                    .render_with_overlays(target, model, &s, &draws)
                    .err()
                    .map(|e| format!("render: {e}"));
            }
            self.render_needed = false;
        }
        let waker = std::task::Waker::from(Arc::new(RepaintWaker(ui.ctx().clone())));
        if let Some(e) = renderer.take_error_waking(&waker) {
            self.errors.scope = Some(format!("GPU error: {e}"));
        }
        drop(renderer);
        ui.painter()
            .rect_filled(rect, 0.0, egui::Color32::from_rgb(16, 16, 20));
        if let Some(id) = gpu.texture {
            ui.painter().image(
                id,
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
    }

    fn info_panel(&mut self, ui: &mut egui::Ui) {
        let (DataState::Ready(data), Some(p)) = (&self.state, self.placement) else {
            ui.weak("No piece selected.");
            return;
        };
        let cat = data.catalog.env(p.env);
        let Some(piece) = cat.pieces.get(&p.id) else {
            return;
        };
        // D3: the heading of the selected piece's own environment, not of the list's current one.
        let row = self.heading.as_ref();
        egui::ScrollArea::vertical()
            .id_salt("blocks_info")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(r) = row {
                    ui.heading(&r.title);
                    ui.weak(match r.source {
                        NameSource::ShopText => "shop text",
                        NameSource::ChunkName => "chunk name (the game shows no name)",
                        NameSource::ModelName => "model name (the game shows no name)",
                    });
                }
                if let Some(note) = collision_note(p.env, p.id) {
                    ui.colored_label(ui.visuals().warn_fg_color, note);
                }
                egui::Grid::new("blocks_info_grid")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        for (k, v) in info_rows(&data.catalog, cat, piece, self.view.as_ref()) {
                            ui.label(k);
                            ui.add(egui::Label::new(v).selectable(true));
                            ui.end_row();
                        }
                    });
                if let Some(v) = &self.view {
                    if let Some(c) = &v.collision_info {
                        ui.separator();
                        ui.strong("Collision surfaces (edge colours)");
                        for &(s, n) in &c.surfaces {
                            let [r, g, b, _] = tr::surface_color(s);
                            let name = tmds_core::hzc::SurfaceType::from_value(s).map_or_else(
                                || format!("{s} (none)"),
                                |t| format!("{s} {}", t.name()),
                            );
                            ui.horizontal(|ui| {
                                swatch(ui, [r, g, b]);
                                ui.label(format!("{name}: {n} triangles"));
                            });
                        }
                    }
                    ui.separator();
                    ui.strong("Overlay colours");
                    for (c, text) in [
                        (scene::ORIGIN_COLOR, "the piece's own cell"),
                        (scene::OCCUPIED_COLOR, "occupied cell (grid byte 1, 3 or 6)"),
                        (
                            scene::HOLE_COLOR,
                            "empty cell of the footprint (unk_0b = 1)",
                        ),
                        (scene::CHECKPOINT_COLOR, "checkpoint trigger"),
                        (scene::FINISH_COLOR, "finish / multilap trigger"),
                    ] {
                        ui.horizontal(|ui| {
                            swatch(ui, [c[0], c[1], c[2]]);
                            ui.label(text);
                        });
                    }
                    if let Ok(a) = &v.adapted {
                        for e in &a.errors {
                            ui.colored_label(ui.visuals().error_fg_color, e);
                        }
                        if !a.unresolved.is_empty() {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                format!(
                                    "{} textures not found in the load context",
                                    a.unresolved.len()
                                ),
                            );
                        }
                    }
                }
            });
    }
}

/// A sub-folder's button. The game shows folders as icons only, never their names (`editorUiShowFolder` sets sprite
/// cells, `src/overlay2/ov002_editor_ui.cpp:1287-1335`; track-pieces.md §1.7), so the name is the chunk's global and
/// the arrow is ours.
fn folder_label(slot: u8, name: &str) -> String {
    format!("{slot}: {name} ›")
}

/// A note on the two blocks whose collision mesh does not match their model in the game's own files
/// (`docs/formats/hzc.md` §7), so that nobody takes it for a mistake of this viewer.
fn collision_note(env: Environment, id: u8) -> Option<&'static str> {
    (env == Environment::Stadium && matches!(id, 0xAA | 0xAB))
        .then_some("In the original game, this block's collision shape doesn't match its model.")
}

/// Reads a `--select` name: `<environment>/<id>`, e.g. `sta/0x07` or `Rally/45`.
#[cfg(not(target_arch = "wasm32"))]
fn parse_selection(name: &str) -> Option<(Environment, u8)> {
    let (env, id) = name.trim().split_once('/')?;
    let env = Environment::ALL
        .into_iter()
        .find(|e| env.eq_ignore_ascii_case(e.short_name()) || env.eq_ignore_ascii_case(e.name()))?;
    let hex = id.strip_prefix("0x").or_else(|| id.strip_prefix("0X"));
    let id = match hex {
        Some(h) => u8::from_str_radix(h, 16),
        None => id.parse(),
    };
    Some((env, id.ok()?))
}

/// One list row: title, then id and internal name. Returns whether it was clicked.
fn row_button(ui: &mut egui::Ui, r: &PieceRow, selected: bool, h: f32, slot: Option<u8>) -> bool {
    let title = match slot {
        Some(s) => format!("{s}: {}", r.title),
        None => r.title.clone(),
    };
    let mut job = egui::text::LayoutJob::default();
    let body = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::TextStyle::Small.resolve(ui.style());
    let strong = ui.visuals().strong_text_color();
    let weak = ui.visuals().weak_text_color();
    job.append(
        &title,
        0.0,
        egui::TextFormat {
            font_id: body,
            color: if r.source == NameSource::ShopText {
                strong
            } else {
                ui.visuals().text_color()
            },
            italics: r.source != NameSource::ShopText,
            ..Default::default()
        },
    );
    job.append(
        &format!("\n{}", r.secondary),
        0.0,
        egui::TextFormat {
            font_id: small,
            color: weak,
            ..Default::default()
        },
    );
    ui.add_sized(
        [ui.available_width(), h - 4.0],
        egui::Button::selectable(selected, job),
    )
    .clicked()
}

fn fx(v: i32) -> String {
    tmds_core::lua::fx32_decimal(v)
}

/// The info panel's rows.
fn info_rows(
    catalog: &Catalog,
    cat: &EnvCatalog,
    piece: &Piece,
    view: Option<&PieceView>,
) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let mut row = |k: &str, v: String| rows.push((k.to_owned(), v));
    row("Id", format!("0x{:02x} ({})", piece.id, piece.id));
    row("Environment", cat.env.name().to_owned());
    if let Some(tp) = &piece.tp_name {
        row("Chunk name", tp.clone());
    }
    let roles = cat.roles_of(piece.id);
    row(
        "Roles",
        if roles.is_empty() {
            "none".to_owned()
        } else {
            roles
                .iter()
                .map(|r| r.name())
                .collect::<Vec<_>>()
                .join(", ")
        },
    );
    row(
        "Cost",
        format!("{} (environment cost {})", piece.cost, piece.env_cost),
    );
    match catalog.shape(piece) {
        Some(s) => {
            let names = cat
                .shape_names
                .get(&s.id)
                .map(|n| format!(" ({})", n.join(", ")))
                .unwrap_or_default();
            row(
                "Shape",
                format!(
                    "{}{}{names}: {} × {} × {} cells{}",
                    s.id,
                    if i32::from(s.id) != piece.shape_id {
                        format!(" (shapeId {} has no shape)", piece.shape_id)
                    } else {
                        String::new()
                    },
                    s.sx(),
                    s.sy(),
                    s.sz(),
                    if s.unk_0b != 0 {
                        ", has holes (unk_0b 1)"
                    } else {
                        ""
                    }
                ),
            );
        }
        None => row("Shape", format!("{} (none)", piece.shape_id)),
    }
    if let Some(v) = view {
        let f = v.footprint_info;
        row(
            "Footprint",
            format!(
                "{} × {} × {} at {}°: {} occupied, {} empty",
                f.size[0],
                f.size[1],
                f.size[2],
                u32::from(v.placement.rotation) * 90,
                f.occupied,
                f.holes
            ),
        );
        let t = v.transform.translation;
        row("Model offset", format!("({}, {}, {})", t[0], t[1], t[2]));
        row("Model", format!("graphics/{}.nsbmd", v.model_name));
        if let Ok(s) = &v.set {
            let ctx: Vec<&str> = s.context.iter().map(|(n, _)| n.as_str()).collect();
            row(
                "Load context",
                if ctx.is_empty() {
                    "none".into()
                } else {
                    ctx.join(", ")
                },
            );
            for m in &s.missing {
                row("Missing", m.clone());
            }
        } else if let Err(e) = &v.set {
            row("Model error", e.clone());
        }
        row(
            "Low model",
            if v.has_low {
                "exists".to_owned()
            } else {
                "none".to_owned()
            },
        );
        match (&v.collision, &v.collision_info) {
            (Ok(_), Some(c)) => row(
                "Collision",
                format!(
                    "{} ({} vertices, {} triangles, {} edges, {} materials)",
                    v.collision_path, c.vertices, c.triangles, c.edges, c.materials
                ),
            ),
            (Err(e), _) => row("Collision", e.clone()),
            _ => {}
        }
    }
    match cat.shop_entry(piece.id) {
        Some(s) => {
            row("Shop price", format!("{} coppers", s.price));
            row(
                "Unlock bit",
                format!(
                    "{} (ShopLocks.blockLocks[{}][{}])",
                    s.lock_index,
                    cat.env.index(),
                    s.lock_index
                ),
            );
            row("Shop text key", s.name.clone());
        }
        None => row("Shop", "not sold (always available)".to_owned()),
    }
    let t = piece.trigger;
    if piece.marker_entries > 0 || !cat.roles_of(piece.id).is_empty() {
        row(
            "Trigger",
            format!(
                "offset z {}, offset y {}, scale x {}, scale y {}{}",
                fx(t.offset_z),
                fx(t.offset_y),
                fx(t.scale_x),
                fx(t.scale_y),
                if piece.marker_entries == 0 {
                    " (defaults)"
                } else {
                    ""
                }
            ),
        );
        if let Some(v) = view {
            for b in &v.trigger_boxes {
                let w = 1.1 * len(b.rows[0]);
                let h = 1.1 * len(b.rows[1]);
                row(
                    match b.role {
                        Role::Checkpoint => "Checkpoint trigger",
                        _ => "Finish trigger",
                    },
                    format!(
                        "centre ({:.2}, {:.2}, {:.2}), {w:.2} × {h:.2}",
                        b.translation[0], b.translation[1], b.translation[2]
                    ),
                );
            }
        }
        row(
            "Markers",
            format!(
                "ground offset ({}, {}, {}), raised offset ({}, {}, {})",
                fx(piece.ground_offset[0]),
                fx(piece.ground_offset[1]),
                fx(piece.ground_offset[2]),
                fx(piece.raised_offset[0]),
                fx(piece.raised_offset[1]),
                fx(piece.raised_offset[2])
            ),
        );
    }
    if let Some(parts) = piece.combo_parts {
        row(
            "Pillar parts",
            parts
                .iter()
                .map(|p| format!("0x{p:02x}"))
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    rows
}

fn len(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

impl SourceView for BlocksView {
    fn title(&self) -> &str {
        "Blocks"
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn select(&mut self, name: &str) -> Result<(), String> {
        let (env, id) =
            parse_selection(name).ok_or_else(|| format!("not a block: {name} (e.g. sta/0x07)"))?;
        if matches!(self.state, DataState::NotRead | DataState::Reading) {
            self.read_data();
        }
        let cat = match &self.state {
            DataState::Ready(data) => data.catalog.env(env),
            DataState::Failed(e) => return Err(e.clone()),
            DataState::NotRead | DataState::Reading => return Err("not read yet".into()),
        };
        if !cat.pieces.contains_key(&id) {
            return Err(format!("{} has no block 0x{id:02x}", env.name()));
        }
        // List it where the editor has it (the Rally pillar parts are in no folder).
        let folder = cat.folders.iter().position(|f| {
            f.entries
                .iter()
                .any(|(_, e)| *e == FolderEntry::Piece { id })
        });
        self.env = env;
        self.browse = if folder.is_some() {
            Browse::Folders
        } else {
            Browse::All
        };
        self.folder = folder.unwrap_or(0);
        BlocksView::select(self, id);
        self.view_error.clone().map_or(Ok(()), Err)
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        if matches!(self.state, DataState::NotRead) {
            // Show a message this frame; read on the next.
            self.state = DataState::Reading;
            ui.centered_and_justified(|ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading the block catalog…");
                });
            });
            ui.ctx().request_repaint();
            return;
        }
        if matches!(self.state, DataState::Reading) {
            self.read_data();
        }
        if let DataState::Failed(e) = &self.state {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        egui::Panel::left("blocks_browser")
            .resizable(true)
            .default_size(300.0)
            .show(ui, |ui| self.browser(ui));
        egui::Panel::right("blocks_info")
            .resizable(true)
            .default_size(340.0)
            .show(ui, |ui| self.info_panel(ui));
        egui::Panel::top("blocks_controls").show(ui, |ui| self.controls(ui));
        for e in self.view_error.iter().chain(self.errors.messages()) {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        if self.placement.is_some() {
            self.viewport(ui);
        } else {
            ui.centered_and_justified(|ui| {
                ui.label("Pick a piece on the left.");
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_sculptures_have_a_collision_note() {
        let noted: Vec<(Environment, u8)> = Environment::ALL
            .into_iter()
            .flat_map(|e| (0..=255).map(move |id| (e, id)))
            .filter(|&(e, id)| collision_note(e, id).is_some())
            .collect();
        let s = Environment::Stadium;
        assert_eq!(noted, [(s, 0xAA), (s, 0xAB)]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn selection_names() {
        assert_eq!(parse_selection("sta/0x07"), Some((Environment::Stadium, 7)));
        assert_eq!(parse_selection("RALLY/45"), Some((Environment::Rally, 45)));
        for bad in [
            "", "sta", "sta/", "sta/0x", "sta/256", "sta/-1", "moon/1", "sta/1/2",
        ] {
            assert_eq!(parse_selection(bad), None, "{bad}");
        }
    }

    /// D2: a failed model upload stays reported through the fallback upload and a successful render in the same
    /// frame (it used to be cleared by the render), and is cleared only by the next upload attempt.
    #[test]
    fn upload_errors_survive_the_fallback_render() {
        let mut e = GpuErrors::default();
        // Frame 1: the model upload fails, the empty fallback uploads, the overlays fail, the render succeeds.
        e.begin_upload();
        e.model_upload = Some("model upload: too large".into());
        e.overlay_upload = Some("overlay upload: bad line".into());
        e.render = None;
        let shown: Vec<&String> = e.messages().collect();
        assert_eq!(shown.len(), 2, "{shown:?}");
        // Later frames re-render (camera moves) without touching the upload errors.
        e.render = None;
        assert!(e.messages().any(|m| m.starts_with("model upload")));
        // A render error is replaced by the next render's result.
        e.render = Some("render: x".into());
        e.render = None;
        assert!(!e.messages().any(|m| m.starts_with("render")));
        // The next upload attempt clears the model upload error (and late scope errors).
        e.scope = Some("GPU error: y".into());
        e.begin_upload();
        assert_eq!(e.model_upload, None);
        assert_eq!(e.scope, None);
        assert!(
            e.overlay_upload.is_some(),
            "cleared by the next overlay upload only"
        );
    }
}
