//! Block viewer: the track pieces of each environment as the editor groups them, with their display names in a
//! chosen language, the piece's model (ground or raised variant, `_low`, rotation 0–3) drawn as the game places
//! it, and toggleable overlays: the footprint cells, the collision mesh's edges by surface type and the trigger
//! rectangles. The side panel says in plain words what the block is; its files, ids and raw values are in a collapsed
//! section.
//!
//! A whole-ROM view ([`crate::viewers::SOURCE_VIEWS`]), built when the ROM loads and dropped with it. The catalog
//! (`tmds_core::pieces::Catalog`) and the texts are read once, the first time the view is shown; piece lists are
//! computed when the environment or language changes, filtered when the filter changes, and drawn virtualized.
//! Selecting a piece converts its model (the environment's `textureBatch` in the load context) and builds its
//! overlays once, frees the previous piece's GPU buffers, and uploads on the shared renderer; frames are drawn only
//! when something changed. The view model (no GPU) is in [`scene`].

pub mod icons;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod rom_tests;
mod save_model;
pub mod scene;

use std::collections::HashMap;
use std::rc::Rc;

use eframe::egui;
use tmds_core::blocks::BlockName;
use tmds_core::graphics2d::BlockIcons;
use tmds_core::pieces::{Catalog, EnvCatalog, Environment, FolderEntry, Piece, Role};
use tmds_core::strings::Language;
use tmds_render::math::IDENTITY4;
use tmds_render::presets::{Preset, RaceConfig};
use tmds_render::{self as tr, ViewMode, Wireframe};

use crate::model_view::camera::Orbit;
use crate::model_view::{GpuView, Library, repaint_waker, scene_for, target_size};
use crate::rom_source::RomSource;
use crate::stays::{ENVIRONMENTS, LANGUAGES, Stays};
use crate::tracks::scene::readable;
use crate::tracks::shape::cannot_change;
use crate::viewers::{Panels, SourceContext, SourceView, swatch};
use scene::{NameSource, PieceRow, PieceView, Placement, Texts, Variant};
use tmds_models::adapter::AdaptCache;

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
    All,
    Folders,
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
            Self::Race => "Lit as in a race",
            Self::Neutral => "Neutral light",
        }
    }
}

/// Overlay slots.
const FOOTPRINT: usize = 0;
const COLLISION: usize = 1;
const TRIGGERS: usize = 2;

/// What went wrong besides the picture itself ([`GpuView::errors`]): the uploads until the next one, the frame until the
/// next one.
#[derive(Debug, Default)]
struct GpuErrors {
    model: Option<String>,
    lines: Option<String>,
    render: Option<String>,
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
    /// A block of the same environment that can be changed, if this one can't: its number and its name.
    instead: Option<(u8, String)>,
    /// Which side panels are open; unset until the first frame shows how much room there is.
    panels: Option<Panels>,
    /// The view's width in the last frame.
    width: f32,
    /// The list's small pictures.
    icons: Option<icons::Icons>,
    save_card: crate::model_view::save_card::SaveCard,
    /// Somebody wants to change this one.
    wants_to_change: Option<BlockName>,
}

/// What the buttons of the side panels say when pointed at.
const PANELS: [&str; 2] = [
    "Show or hide the list of blocks",
    "Show or hide what is known about this block",
];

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
            browse: Browse::All,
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
            instead: None,
            panels: None,
            width: 0.0,
            icons: None,
            save_card: Default::default(),
            wants_to_change: None,
        }
    }

    fn read(&self) -> impl Fn(&str) -> Option<Vec<u8>> + '_ {
        |p| self.library.read(p)
    }

    fn go_through(&mut self, s: &mut Stays<'_>) {
        const VIEWS: [(&str, ViewMode); 5] = [
            ("picture", ViewMode::Shaded),
            ("texture", ViewMode::Texture),
            ("colours", ViewMode::VertexColors),
            ("normals", ViewMode::Normals),
            ("coordinates", ViewMode::Uvs),
        ];
        const OUTLINES: [(&str, Wireframe); 3] = [
            ("off", Wireframe::Off),
            ("over", Wireframe::Overlay),
            ("only", Wireframe::Only),
        ];
        const LIGHTS: [(&str, PresetChoice); 2] = [
            ("race", PresetChoice::Race),
            ("neutral", PresetChoice::Neutral),
        ];
        let browse = [("all", Browse::All), ("folders", Browse::Folders)];
        s.one_of("blocks.browse", &mut self.browse, Browse::All, &browse);
        let stadium = Environment::Stadium;
        s.one_of("blocks.environment", &mut self.env, stadium, &ENVIRONMENTS);
        let usual = scene::default_language();
        s.one_of("blocks.language", &mut self.language, usual, &LANGUAGES);
        s.flag("blocks.space", &mut self.show[FOOTPRINT], true);
        s.flag("blocks.collision", &mut self.show[COLLISION], true);
        s.flag("blocks.triggers", &mut self.show[TRIGGERS], true);
        s.flag("blocks.lines_on_top", &mut self.on_top, true);
        s.one_of(
            "blocks.light",
            &mut self.preset,
            PresetChoice::Race,
            &LIGHTS,
        );
        s.one_of(
            "blocks.picture",
            &mut self.view_mode,
            ViewMode::Shaded,
            &VIEWS,
        );
        s.one_of(
            "blocks.outlines",
            &mut self.wireframe,
            Wireframe::Off,
            &OUTLINES,
        );
        let panels = [Some("blocks.list"), Some("blocks.details")];
        s.panels(panels, &mut self.panels, &mut self.width);
        self.render_needed |= s.takes_any();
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
        self.texts_error = err;
        self.row_of = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id, i))
            .collect();
        // In its own environment and the (possibly new) language.
        self.update_heading();
        self.rows_for = Some((self.env, self.language));
        self.filtered_for = None;
    }

    /// The small pictures of the environment in the list.
    fn refresh_icons(&mut self, ctx: &egui::Context) {
        if self.icons.as_ref().is_none_or(|i| i.env != self.env) {
            // The other environment's are freed first.
            self.icons = None;
            let env = self.env;
            let read = self
                .rom
                .with_views(|rom, vfs| BlockIcons::load(rom, vfs, env));
            let read = read.and_then(|r| r.map_err(|e| e.to_string()));
            self.icons = Some(icons::Icons::new(ctx, env, read));
        }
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
                    || r.internal.to_lowercase().contains(&needle)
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
        let can = |id| {
            let environment = p.env;
            cannot_change(&data.catalog, BlockName { environment, id }).is_none()
        };
        let mut all = data.catalog.env(p.env).pieces_in_walk_order().into_iter();
        let other = all.find(|o| !can(p.id) && can(o.id));
        self.instead = other.and_then(|o| {
            let other = Placement { id: o.id, ..p };
            let row = scene::heading_row(&data.catalog.envs, &other, table)?;
            Some((o.id, row.title))
        });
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
        if let Some(gpu) = &mut self.gpu {
            gpu.retry_target();
        }
        self.update_heading();
    }

    /// The list; whether a block was clicked, be it the open one.
    fn browser(&mut self, ui: &mut egui::Ui) -> bool {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.browse, Browse::All, "All blocks");
            ui.selectable_value(&mut self.browse, Browse::Folders, "Folders")
                .on_hover_text("As in the game's track editor");
        });
        ui.horizontal(|ui| {
            for e in Environment::ALL {
                if ui.selectable_label(self.env == e, e.name()).clicked() && self.env != e {
                    self.env = e;
                    self.folder = 0;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Names in");
            egui::ComboBox::from_id_salt("blocks_language")
                .selected_text(self.language.label())
                .show_ui(ui, |ui| {
                    for l in Language::ALL {
                        ui.selectable_value(&mut self.language, l, l.label());
                    }
                })
                .response
                .on_hover_text(
                    "The game only names the blocks in its shop. The others go by the names in its files.",
                );
        });
        self.refresh_rows();
        self.refresh_icons(ui.ctx());
        if let Some(e) = &self.texts_error {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("The names cannot be read: {e}"),
            );
        }
        if let Some(e) = self.icons.as_ref().and_then(|i| i.error.as_ref()) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "The small pictures cannot be shown.",
            )
            .on_hover_text(e);
        }
        ui.separator();
        if self.browse == Browse::All {
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("Search by name")
                    .desired_width(f32::INFINITY),
            );
            self.refilter();
            ui.weak(format!(
                "{} of {} blocks",
                self.filtered.len(),
                self.rows.len()
            ));
        }
        let mut clicked = None;
        let DataState::Ready(data) = &self.state else {
            return false;
        };
        let cat = data.catalog.env(self.env);
        let selected = self.placement.filter(|p| p.env == self.env).map(|p| p.id);
        let row_h = row_height(ui);
        let icon = |id| self.icons.as_ref().and_then(|i| i.get(id));
        match self.browse {
            Browse::Folders => {
                if cat.folders.is_empty() {
                    ui.weak("This environment has no editor folders.");
                    return false;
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
                        let name = if k == 0 {
                            "All folders".to_owned()
                        } else {
                            readable(name)
                        };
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
                        for (_, e) in entries.get(range).unwrap_or(&[]) {
                            match e {
                                FolderEntry::Folder { folder: f, .. } => {
                                    let name =
                                        cat.folders.get(*f).map_or("?", |fo| fo.name.as_str());
                                    if folder_button(ui, name, row_h) {
                                        go = Some(*f);
                                    }
                                }
                                FolderEntry::Piece { id } => {
                                    if let Some(r) =
                                        self.row_of.get(id).and_then(|&i| self.rows.get(i))
                                        && row_button(
                                            ui,
                                            r,
                                            icon(*id),
                                            selected == Some(*id),
                                            row_h,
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
                                && row_button(ui, r, icon(r.id), selected == Some(r.id), row_h)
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
        clicked.is_some()
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        if let Some(p) = &mut self.panels
            && Panels::toggles_beside(self.width)
        {
            let [list, info] = PANELS;
            ui.horizontal(|ui| p.toggles(ui, list, info));
        }
        let Some(p) = self.placement else {
            ui.weak("Pick a block from the list.");
            return;
        };
        let DataState::Ready(data) = &self.state else {
            return;
        };
        let Some(piece) = data.catalog.env(p.env).pieces.get(&p.id) else {
            return;
        };
        let variants = scene::variants(p.env, piece);
        let of = BlockName {
            environment: p.env,
            id: p.id,
        };
        let why = cannot_change(&data.catalog, of);
        let mut next = p;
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
                        for (v, label, _) in &variants {
                            ui.selectable_value(&mut next.variant, *v, label);
                        }
                    })
                    .response
                    .on_hover_text(
                        "Some blocks look different when they are built above the ground.",
                    );
            }
            ui.label("Turn");
            for r in 0..4u8 {
                ui.selectable_value(&mut next.rotation, r, format!("{}°", u32::from(r) * 90));
            }
            ui.separator();
            let before = self.show;
            ui.checkbox(&mut self.show[FOOTPRINT], "Space it takes")
                .on_hover_text("The boxes the block fills on the track editor's grid");
            ui.checkbox(&mut self.show[COLLISION], "Collision shape")
                .on_hover_text(
                    "The invisible, simpler shape the car really drives on and bumps into",
                );
            if self
                .view
                .as_ref()
                .is_some_and(|v| !v.trigger_boxes.is_empty())
            {
                ui.checkbox(&mut self.show[TRIGGERS], "Checkpoint or finish line")
                    .on_hover_text("A line you can't see in the game: driving through it counts");
            }
            if before != self.show {
                self.render_needed = true;
            }
            if ui.button("Reset view").clicked() {
                self.orbit.reset(self.view.as_ref().and_then(|v| v.bounds));
                self.render_needed = true;
            }

            let least = egui::vec2(0.0, crate::phone::at_least(ui, 0.0));
            let button = egui::Button::new("Change this block").min_size(least);
            let button = ui.add_enabled(why.is_none(), button);
            let button = button.on_hover_text(
                "Make a block of your own of it, with a hill for one. The game's stays as it is",
            );
            let button = button.on_disabled_hover_text(why.unwrap_or_default());
            if button.clicked() {
                self.wants_to_change = Some(of);
            }
            self.save_model(ui);
        });
        // Nobody can point at a grey button with a finger.
        let by_finger = crate::viewers::on_a_phone(ui) || crate::phone::is_for_fingers(ui.ctx());
        if let (Some(why), true) = (why, by_finger) {
            ui.add(egui::Label::new(format!("{why}.")).wrap());
            if let Some((id, name)) = self.instead.clone() {
                let least = egui::vec2(0.0, crate::phone::at_least(ui, 0.0));
                let text = format!("Take \"{name}\" instead");
                if ui.add(egui::Button::new(text).min_size(least)).clicked() {
                    self.env = p.env;
                    self.select(id);
                    return;
                }
            }
        }
        if next != p {
            self.place(next, next.variant != p.variant);
        }
        ui.weak("Drag to turn, right-drag to move, wheel to zoom, double-click to reset.");
    }

    /// The settings most people don't need, collapsed.
    fn more_options(&mut self, ui: &mut egui::Ui) {
        let Some(p) = self.placement else { return };
        let mut next = p;
        let mut preset_changed = false;
        ui.collapsing("More options", |ui| {
            let on_top = self.on_top;
            ui.checkbox(&mut self.on_top, "Show lines through the block");
            self.render_needed |= on_top != self.on_top;
            let has_low = self.view.as_ref().is_some_and(|v| v.has_low);
            ui.add_enabled_ui(has_low, |ui| {
                ui.checkbox(&mut next.low, "Simple model")
                    .on_hover_text("The model with fewer details that the game shows from far away")
                    .on_disabled_hover_text("There is no simpler model for this one.");
            });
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
                    ViewMode::Shaded => "Normal picture",
                    ViewMode::Normals => "Surface directions",
                    ViewMode::VertexColors => "Vertex colours",
                    ViewMode::Uvs => "Texture coordinates",
                    ViewMode::Texture => "Texture only",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.view_mode, ViewMode::Shaded, "Normal picture");
                    ui.selectable_value(&mut self.view_mode, ViewMode::Texture, "Texture only");
                    ui.selectable_value(
                        &mut self.view_mode,
                        ViewMode::Normals,
                        "Surface directions",
                    );
                });
            egui::ComboBox::from_id_salt("blocks_wire")
                .selected_text(match self.wireframe {
                    Wireframe::Off => "No outlines",
                    Wireframe::Overlay => "Outline every polygon",
                    Wireframe::Only => "Only outlines",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.wireframe, Wireframe::Off, "No outlines");
                    ui.selectable_value(
                        &mut self.wireframe,
                        Wireframe::Overlay,
                        "Outline every polygon",
                    );
                    ui.selectable_value(&mut self.wireframe, Wireframe::Only, "Only outlines");
                });
            if view != self.view_mode || wire != self.wireframe {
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
    }

    fn viewport(&mut self, ui: &mut egui::Ui) {
        let race = match (&self.state, self.placement) {
            (DataState::Ready(data), Some(p)) => data.race[p.env.index()],
            _ => RaceConfig::default(),
        };
        let Some(gpu) = &mut self.gpu else {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "No graphics device: the block cannot be drawn.",
            );
            return;
        };
        if let Some(lost) = gpu.shared.health.device_lost() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("The graphics device was lost ({lost}). Restart the app to draw again."),
            );
            return;
        }
        let size = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        let max_side = MAX_VIEW_SIDE.min(gpu.shared.rs.device.limits().max_texture_dimension_2d);
        let px = target_size(rect.size(), ppp, max_side);
        self.render_needed |= gpu.prepare(px, ui.ctx());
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
            self.orbit.pan(d.x, d.y, rect.size().min_elem());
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
            self.errors.model = None;
            match renderer.upload(model) {
                Ok(m) => gpu.model = Some(m),
                Err(e) => self.errors.model = Some(e.to_string()),
            }
            self.upload_model = false;
            self.render_needed = true;
        }
        if self.upload_overlays {
            self.overlays = [None, None, None];
            self.errors.lines = None;
            if let Some(v) = &self.view {
                let sources = [
                    Some(&v.footprint),
                    v.collision.as_ref().ok(),
                    Some(&v.triggers),
                ];
                for (g, o) in self.overlays.iter_mut().zip(sources) {
                    match o.map(|o| renderer.upload_overlay(o)) {
                        Some(Ok(uploaded)) => *g = Some(uploaded),
                        Some(Err(e)) => self.errors.lines = Some(e.to_string()),
                        None => {}
                    }
                }
            }
            self.upload_overlays = false;
            self.render_needed = true;
        }
        // What turned out not to fit, just now or (on the web) since the last frame, is left out; the rest stays.
        let mut failed = false;
        if let Some(e) = gpu.model.as_ref().and_then(|m| m.work().error()) {
            self.errors.model = Some(e);
            gpu.model = None;
            failed = true;
        }
        for g in &mut self.overlays {
            if let Some(e) = g.as_ref().and_then(|g| g.work().error()) {
                self.errors.lines = Some(e);
                *g = None;
                failed = true;
            }
        }
        if failed {
            self.render_needed = true;
            // The legend lists the lines that are drawn.
            ui.ctx().request_repaint();
        }
        if gpu.model.is_none() {
            // The lines are drawn without a model, too. Nothing in this one can fail.
            gpu.model = renderer.upload(&tr::RenderModel::default()).ok();
        }
        if self.render_needed {
            if let (Some(model), Some(target)) = (&gpu.model, &gpu.target) {
                let mut s = scene_for(
                    &self.preset.preset(race),
                    self.orbit.camera_for(rect.aspect_ratio()),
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
                let drawn = renderer.render_with_overlays(target, model, &s, &draws);
                self.errors.render = drawn.err().map(|e| e.to_string());
            }
            self.render_needed = false;
        }
        renderer.poll_errors(&repaint_waker(ui.ctx()));
        drop(renderer);
        let say = |what: &str, e: &Option<String>| e.as_ref().map(|e| format!("{what}: {e}"));
        gpu.paint(
            ui,
            rect,
            &[
                &say("The block's model cannot be shown", &self.errors.model),
                &say("Some lines cannot be shown", &self.errors.lines),
                &say("The block cannot be drawn", &self.errors.render),
            ],
        );
    }

    fn info_panel(&mut self, ui: &mut egui::Ui) {
        if self.placement.is_none() {
            ui.weak("No block chosen.");
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("blocks_info")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.about(ui);
                ui.add_space(8.0);
                self.more_options(ui);
                ui.collapsing("Technical details", |ui| self.technical(ui));
            });
    }

    /// The chosen block and its environment's catalog.
    fn chosen(&self) -> Option<(&Data, &EnvCatalog, &Piece)> {
        let (DataState::Ready(data), Some(p)) = (&self.state, self.placement) else {
            return None;
        };
        let cat = data.catalog.env(p.env);
        Some((data, cat, cat.pieces.get(&p.id)?))
    }

    /// The block in plain words.
    fn about(&self, ui: &mut egui::Ui) {
        let Some((_, cat, piece)) = self.chosen() else {
            return;
        };
        // D3: the heading of the selected piece's own environment, not of the list's current one.
        if let Some(r) = &self.heading {
            ui.heading(&r.title);
            if let Some(note) = name_note(r.source, cat.shop_entry(piece.id).is_some()) {
                ui.weak(note);
            }
        }
        if let Some(note) = picture_note(piece) {
            ui.weak(note);
        }
        if let Some(note) = collision_note(cat.env, piece.id) {
            ui.colored_label(ui.visuals().warn_fg_color, note);
        }
        if self.view.as_ref().is_some_and(has_problems) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Parts of this block could not be shown. Technical details say why.",
            );
        }
        ui.add_space(4.0);
        egui::Grid::new("blocks_about")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                for (k, v) in about_rows(cat, piece, self.view.as_ref()) {
                    ui.label(k);
                    ui.add(egui::Label::new(v).wrap());
                    ui.end_row();
                }
            });
        let Some(v) = &self.view else { return };
        // Without a GPU, or before the upload in this frame, what is about to be drawn.
        let drawn = [FOOTPRINT, COLLISION, TRIGGERS].map(|slot| {
            let there = self.gpu.is_none() || self.upload_overlays || self.overlays[slot].is_some();
            self.show[slot] && there
        });
        let legend = legend(v, drawn);
        if !legend.is_empty() {
            ui.add_space(6.0);
            ui.strong("What the lines show");
        }
        for ([r, g, b, _], text) in legend {
            ui.horizontal(|ui| {
                swatch(ui, [r, g, b]);
                ui.label(text);
            });
        }
    }

    /// The collapsed section for people who know the files.
    fn technical(&self, ui: &mut egui::Ui) {
        let Some((data, cat, piece)) = self.chosen() else {
            return;
        };
        egui::Grid::new("blocks_info_grid")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                for (k, v) in info_rows(&data.catalog, cat, piece, self.view.as_ref()) {
                    ui.label(k);
                    ui.add(egui::Label::new(v).selectable(true).wrap());
                    ui.end_row();
                }
            });
        let Some(v) = &self.view else { return };
        if let Some(c) = &v.collision_info {
            ui.strong("Collision surfaces");
            for &(s, n) in &c.surfaces {
                let name = tmds_core::hzc::SurfaceType::from_value(s)
                    .map_or_else(|| format!("{s} (none)"), |t| format!("{s} {}", t.name()));
                ui.label(format!("{name}: {n} triangles"));
            }
        }
        // A file that cannot be read is listed above.
        if let (Ok(_), Err(e)) = (&v.set, &v.adapted) {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("The model cannot be converted: {e}"),
            );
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
}

/// What to say about a name that is not the game's text. `sold`: it is in the shop, so the game has one.
fn name_note(source: NameSource, sold: bool) -> Option<&'static str> {
    match (source, sold) {
        (NameSource::ShopText, _) => None,
        (_, true) => {
            Some("The game's name for this block could not be read. This one comes from its files.")
        }
        (_, false) => Some("The game has no name for this block. This one comes from its files."),
    }
}

/// The colours and meanings of the lines that are drawn (`drawn`: by overlay slot).
fn legend(v: &PieceView, drawn: [bool; 3]) -> Vec<([u8; 4], String)> {
    let mut out: Vec<([u8; 4], String)> = Vec::new();
    let mut add = |color, text: &str| out.push((color, text.to_owned()));
    if drawn[FOOTPRINT] {
        let f = v.footprint_info;
        if f.origin {
            add(scene::ORIGIN_COLOR, "the box you place it by");
        }
        if f.occupied > usize::from(f.origin) {
            let text = if f.origin {
                "other boxes it fills"
            } else {
                "boxes it fills"
            };
            add(scene::OCCUPIED_COLOR, text);
        }
        if f.holes > 0 {
            add(scene::HOLE_COLOR, "boxes it leaves free");
        }
    }
    if drawn[TRIGGERS] {
        let has = |checkpoint| {
            let mut boxes = v.trigger_boxes.iter();
            boxes.any(|b| (b.role == Role::Checkpoint) == checkpoint)
        };
        if has(true) {
            add(scene::CHECKPOINT_COLOR, "checkpoint line");
        }
        if has(false) {
            add(scene::FINISH_COLOR, "finish line");
        }
    }
    if drawn[COLLISION]
        && let Some(c) = &v.collision_info
    {
        for &(s, _) in &c.surfaces {
            let name = tmds_core::hzc::SurfaceType::from_value(s).map_or("other", |t| t.name());
            let name = readable(name).to_lowercase();
            add(tr::surface_color(s), &format!("collision shape: {name}"));
        }
    }
    out
}

/// Whether something of the block is missing from the picture.
fn has_problems(v: &PieceView) -> bool {
    v.set.is_err()
        || v.collision.is_err()
        || v.adapted
            .as_ref()
            .map_or(true, |a| !a.errors.is_empty() || !a.unresolved.is_empty())
}

/// What most people want to know about a block.
fn about_rows(
    cat: &EnvCatalog,
    piece: &Piece,
    view: Option<&PieceView>,
) -> Vec<(&'static str, String)> {
    let mut rows = vec![("Environment", cat.env.name().to_owned())];
    if let Some(use_) = scene::use_label(&cat.roles_of(piece.id)) {
        rows.push(("Used as", use_.to_owned()));
    }
    if let Some(v) = view {
        let [x, y, z] = v.footprint_info.size;
        let boxes = |n: u8| if n == 1 { "box" } else { "boxes" };
        rows.push((
            "Size",
            format!("{x} × {z} {}, {y} {} high", boxes(x.max(z)), boxes(y)),
        ));
    }
    rows.push(("How to get it", scene::price_label(cat, piece)));
    rows
}

/// A sub-folder's button. The game shows folders as icons only, never their names (`editorUiShowFolder` sets sprite
/// cells, `src/overlay2/ov002_editor_ui.cpp:1287-1335`; track-pieces.md §1.7), so the name is the chunk's global and
/// the arrow is ours.
fn folder_label(name: &str) -> String {
    format!("{} ›", readable(name))
}

/// Why the list has no picture beside a block: the parts of Rally's pillars, which are in no folder either, are the only ones
/// without (graphics-2d.md 3.5).
fn picture_note(piece: &Piece) -> Option<&'static str> {
    let part = piece.tp_name.is_none();
    part.then_some("The editor has no picture: the game places this part itself.")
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

/// The height of every row of the list, folders too: `show_rows` counts on it. Two lines of text beside a picture.
fn row_height(ui: &egui::Ui) -> f32 {
    let text = ui.text_style_height(&egui::TextStyle::Body) * 2.0 + 2.0;
    text.max(icons::SIDE as f32 + 2.0)
}

/// A sub-folder in the list. Returns whether it was clicked.
fn folder_button(ui: &mut egui::Ui, name: &str, h: f32) -> bool {
    let button = egui::Button::new(folder_label(name)).truncate();
    ui.add_sized([ui.available_width(), h], button).clicked()
}

/// One list row: the editor's small picture, the name, and what it is used as or costs, each cut to one line. Returns whether
/// it was clicked.
fn row_button(
    ui: &mut egui::Ui,
    r: &PieceRow,
    icon: Option<(egui::TextureId, egui::Rect)>,
    selected: bool,
    h: f32,
) -> bool {
    let size = egui::vec2(ui.available_width(), h);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        let label = format!("{}, {}", r.title, r.secondary);
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, label)
    });
    if !ui.is_rect_visible(rect) {
        return response.clicked();
    }
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if selected || response.hovered() || response.has_focus() {
        let v = ui.style().interact_selectable(&response, selected);
        painter.rect(
            rect,
            v.corner_radius,
            v.weak_bg_fill,
            v.bg_stroke,
            egui::StrokeKind::Inside,
        );
    }
    let side = icons::SIDE as f32;
    let left = rect.left() + ui.spacing().button_padding.x;
    if let Some((id, uv)) = icon {
        let at = egui::pos2(left, rect.center().y - side / 2.0);
        let place = egui::Rect::from_min_size(at, egui::Vec2::splat(side));
        painter.image(id, place, uv, egui::Color32::WHITE);
    }
    // Left free without a picture, too, so that the names stay in line.
    let left = left + side + 6.0;
    let line = |text: &str, style: egui::TextStyle, color| {
        let font = style.resolve(ui.style());
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.right() - left - 4.0);
        painter.layout_job(job)
    };
    let v = ui.visuals();
    let title = line(&r.title, egui::TextStyle::Body, v.strong_text_color());
    let below = line(&r.secondary, egui::TextStyle::Small, v.weak_text_color());
    let top = rect.center().y - (title.size().y + below.size().y) / 2.0;
    let second = egui::pos2(left, top + title.size().y);
    let cut = title.elided || below.elided;
    painter.galley(egui::pos2(left, top), title, v.text_color());
    painter.galley(second, below, v.text_color());
    let clicked = response.clicked();
    if cut {
        response.on_hover_text(format!("{}\n{}", r.title, r.secondary));
    }
    clicked
}

fn fx(v: i32) -> String {
    tmds_core::lua::fx32_decimal(v)
}

/// The rows of the technical details.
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
    fn wants_to_change(&mut self) -> Option<BlockName> {
        self.wants_to_change.take()
    }

    fn choices(&mut self, s: &mut Stays<'_>) {
        self.go_through(s);
    }

    fn title(&self) -> &str {
        "Blocks"
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn select(&mut self, name: &str) -> Result<(), String> {
        let (env, id) = parse_selection(name).ok_or("no such block (e.g. sta/0x07)")?;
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

    fn hide(&mut self) {
        if let Some(g) = &mut self.gpu {
            g.release();
        }
        self.icons = None;
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        crate::phone::dress_usual(ui);
        if matches!(self.state, DataState::NotRead) {
            // Show a message this frame; read on the next.
            self.state = DataState::Reading;
            ui.centered_and_justified(|ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading the blocks…");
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
        let panels = Panels::begin(&mut self.panels, &mut self.width, ui, PANELS);
        if panels.covers(self.width) {
            if panels.info {
                self.info_panel(ui);
                return;
            }
            if self.browser(ui) {
                // It was the list's turn; now the block's, also of one that is open already.
                self.panels = Some(Panels::for_width(self.width));
                ui.ctx().request_repaint();
            }
            return;
        }
        if panels.list {
            egui::Panel::left("blocks_browser")
                .resizable(true)
                .default_size(330.0)
                .show(ui, |ui| self.browser(ui));
        }
        if panels.info {
            egui::Panel::right("blocks_info")
                .resizable(true)
                .default_size(340.0)
                .show(ui, |ui| self.info_panel(ui));
        }
        egui::Panel::top("blocks_controls").show(ui, |ui| self.controls(ui));
        if let Some(e) = &self.view_error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        if self.placement.is_some() {
            self.viewport(ui);
        } else {
            ui.centered_and_justified(|ui| {
                ui.label("Pick a block from the list.");
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list scrolls by the height of a row, so each one must have exactly that, however long its name.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn every_row_has_the_height_the_list_counts_on() {
        let row = |title: &str, secondary: &str| PieceRow {
            id: 1,
            title: title.to_owned(),
            source: NameSource::ShopText,
            secondary: secondary.to_owned(),
            internal: String::new(),
        };
        let long = "a long name ".repeat(20);
        let rows = [row("Short", "free"), row(&long, &long)];
        let mut w = crate::test_ui::Window::new(None, [330, 600]);
        for selected in [false, true] {
            w.frame(Vec::new(), |ui| {
                crate::phone::dress_usual(ui);
                let h = row_height(ui);
                let step = h + ui.spacing().item_spacing.y;
                let mut top = ui.next_widget_position().y;
                let mut check = |ui: &egui::Ui, what: &str| {
                    let next = ui.next_widget_position().y;
                    assert!((next - top - step).abs() < 0.01, "{what}: {}", next - top);
                    top = next;
                };
                for r in &rows {
                    row_button(ui, r, None, selected, h);
                    check(ui, &r.title);
                }
                for name in ["Tilt", &long] {
                    folder_button(ui, name, h);
                    check(ui, name);
                }
            });
        }
        assert!(w.find("Short").is_some() && w.find("free").is_some());
    }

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

    #[test]
    fn a_missing_name_is_explained() {
        use NameSource::{ChunkName, ModelName, ShopText};
        let note = |s, sold| name_note(s, sold).unwrap_or_default();
        assert_eq!(name_note(ShopText, true), None);
        assert!(note(ChunkName, false).contains("has no name"));
        assert!(note(ModelName, false).contains("has no name"));
        assert!(note(ChunkName, true).contains("could not be read"));
    }
}
