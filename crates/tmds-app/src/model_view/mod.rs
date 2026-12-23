//! Model viewer for `.nsbmd` files: the model drawn by tmds-render the way the game draws it, with an orbit
//! camera, the scene presets (car viewer, race, neutral), wireframe and debug views, and a side panel with the
//! model's structure, its materials and their textures, and a texture gallery.
//!
//! The model's textures are bound as the game binds them on the screen that shows it (`bind::game_load_context`:
//! e.g. a track piece after its environment's texture batch); textures the game does not find there are drawn
//! untextured and listed. "Find textures anywhere" (opt-in, not what the game shows) scans every model of the
//! source for the missing names, within a time budget per frame.
//!
//! Cost: the model is converted when it opens, when the preset changes and when found textures arrive; shapes and
//! textures are decoded once ([`adapter::AdaptCache`]) and a preset change that keeps the geometry only updates
//! the materials. A frame is rendered into the offscreen target only when the camera, the view options or the
//! panel size change. Gallery textures are decoded when they scroll into view, within a time budget per frame
//! and a texel budget. One renderer per GPU device serves every viewer ([`install_gpu`]).

pub mod adapter;
pub mod camera;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod rom_tests;
#[cfg(test)]
pub(crate) mod synth;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use tmds_core::nsbmd::tex::DecodeBudget;
use tmds_core::nsbmd::{Nsbmd, ResName, bind};
use tmds_core::pieces::Environment;
use tmds_render::presets::{ModelKind, Preset, RaceConfig};
use tmds_render::{self as tr, Camera, Scene, ViewMode, Wireframe};
use web_time::{Duration, Instant};

use crate::data_source::DataSource;
use crate::viewers::{OpenContext, Panels, Tabs, Viewer, extension, on_a_phone};
use adapter::{AdaptCache, Adapted, ExtraTexture, GallerySource, ModelFiles, TextureStatus};
use camera::Orbit;

/// Time a "find textures anywhere" step may take per frame (like the loader's hashing slices).
const SCAN_BUDGET: Duration = Duration::from_millis(8);
/// Time gallery decoding may take per frame.
const GALLERY_BUDGET: Duration = Duration::from_millis(4);
/// Largest offscreen target side, in pixels.
const MAX_VIEW_SIDE: u32 = 4096;

pub fn matches(path: &str, bytes: &[u8]) -> bool {
    extension(path) == "nsbmd" || bytes.starts_with(b"BMD0")
}

pub fn open(cx: &OpenContext<'_>) -> Tabs {
    vec![Box::new(ModelViewer::new(cx))]
}

/// The game's name of an entry: `vfs/graphics/Cars/...` → `graphics/cars/...` (the VFS index is lower case).
pub fn game_path(entry_path: &str) -> String {
    entry_path
        .strip_prefix("vfs/")
        .unwrap_or(entry_path)
        .replace('\\', "/")
        .to_ascii_lowercase()
}

// --- shared per-device GPU state --------------------------------------------------------------------------

/// What every model viewer on one device shares: the renderer (shader, pipelines, buffers) and the device's
/// health (uncaptured errors, loss).
pub struct SharedGpu {
    pub(crate) rs: egui_wgpu::RenderState,
    pub(crate) renderer: RefCell<tr::Renderer>,
    pub(crate) health: tr::GpuHealth,
}

thread_local! {
    static SHARED_GPU: RefCell<Option<Rc<SharedGpu>>> = const { RefCell::new(None) };
}

/// Installs the GPU error and device-loss handlers on the app's device and creates the shared renderer. Call
/// once at start; returns the health the app shows. A recorded failure requests a repaint of `ctx`, so it shows
/// even when nothing else redraws (on the web these callbacks arrive asynchronously).
pub fn install_gpu(rs: &egui_wgpu::RenderState, ctx: &egui::Context) -> tr::GpuHealth {
    let ctx = ctx.clone();
    shared_gpu_with(rs, Some(Arc::new(move || ctx.request_repaint())))
        .health
        .clone()
}

/// The shared state for `rs`'s device (created on first use; normally by [`install_gpu`] at start).
pub(crate) fn shared_gpu(rs: &egui_wgpu::RenderState) -> Rc<SharedGpu> {
    shared_gpu_with(rs, None)
}

fn shared_gpu_with(
    rs: &egui_wgpu::RenderState,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Rc<SharedGpu> {
    SHARED_GPU.with(|s| {
        let mut s = s.borrow_mut();
        if let Some(g) = s.as_ref()
            && g.rs.device == rs.device
        {
            return Rc::clone(g);
        }
        // The handlers first, so an error while the renderer builds its shader and pipelines is recorded
        // instead of reaching wgpu's default (panicking) handler.
        let health = tr::GpuHealth::install_waking(&rs.device, wake);
        let g = Rc::new(SharedGpu {
            rs: rs.clone(),
            renderer: RefCell::new(tr::Renderer::new(&rs.device, &rs.queue)),
            health,
        });
        *s = Some(Rc::clone(&g));
        g
    })
}

/// A waker that requests a repaint: polling the renderer's error scopes with it means a scope resolving later
/// (on the web, a frame or so after the GPU calls) wakes the UI to show the error.
struct RepaintWaker(egui::Context);

impl std::task::Wake for RepaintWaker {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.0.request_repaint();
    }
}

pub(crate) fn repaint_waker(ctx: &egui::Context) -> std::task::Waker {
    std::task::Waker::from(Arc::new(RepaintWaker(ctx.clone())))
}

// --- the library: game files by game path, built once per source ------------------------------------------

/// Case-insensitive access to the source's game files by game path.
#[derive(Clone)]
pub struct Library {
    source: Option<Rc<dyn DataSource>>,
    index: Rc<LibraryIndex>,
}

struct LibraryIndex {
    /// Game path → entry path.
    by_game_path: HashMap<String, String>,
    /// Model files (game paths, sorted).
    models: Vec<String>,
}

/// The last source's index, kept while the source lives.
type CachedIndex = Option<(Weak<dyn DataSource>, Rc<LibraryIndex>)>;

thread_local! {
    static LIBRARY: RefCell<CachedIndex> = const { RefCell::new(None) };
}

impl Library {
    /// The library of a source; the index is built once per source and shared by later viewers.
    pub fn new(source: Option<Rc<dyn DataSource>>) -> Self {
        let Some(src) = source else {
            return Self {
                source: None,
                index: Rc::new(LibraryIndex {
                    by_game_path: HashMap::new(),
                    models: Vec::new(),
                }),
            };
        };
        let index = LIBRARY.with(|l| {
            let mut l = l.borrow_mut();
            if let Some((weak, index)) = l.as_ref()
                && weak.upgrade().is_some_and(|s| Rc::ptr_eq(&s, &src))
            {
                return Rc::clone(index);
            }
            let index = Rc::new(Self::build(src.as_ref()));
            *l = Some((Rc::downgrade(&src), Rc::clone(&index)));
            index
        });
        Self {
            source: Some(src),
            index,
        }
    }

    fn build(src: &dyn DataSource) -> LibraryIndex {
        let mut by_game_path = HashMap::new();
        for e in src.entries() {
            if e.path.starts_with("vfs/") {
                by_game_path.insert(game_path(&e.path), e.path.clone());
            }
        }
        let mut models: Vec<String> = by_game_path
            .keys()
            .filter(|p| p.ends_with(".nsbmd"))
            .cloned()
            .collect();
        models.sort();
        LibraryIndex {
            by_game_path,
            models,
        }
    }

    /// The bytes of a game file (`graphics/tracks/sta/texturebatch.nsbmd`).
    pub fn read(&self, game_path: &str) -> Option<Vec<u8>> {
        let entry = self
            .index
            .by_game_path
            .get(&game_path.to_ascii_lowercase())?;
        self.source
            .as_ref()?
            .read(entry)
            .ok()
            .map(std::borrow::Cow::into_owned)
    }

    /// Every model file (game paths, sorted).
    pub fn model_paths(&self) -> &[String] {
        &self.index.models
    }
}

/// A model and the files of its game load context.
pub struct LoadedSet {
    /// Game path (or file name for a dropped file).
    pub name: String,
    pub file: Nsbmd,
    pub context: Vec<(String, Nsbmd)>,
    /// Context models that could not be loaded, with the reason.
    pub missing: Vec<String>,
}

impl LoadedSet {
    pub fn files(&self) -> ModelFiles<'_> {
        ModelFiles {
            name: &self.name,
            file: &self.file,
            context: &self.context,
        }
    }
}

/// Parses a model and loads its context (`bind::game_load_context`) through `read` (game path → bytes).
pub fn load_set(
    name: &str,
    bytes: &[u8],
    read: impl Fn(&str) -> Option<Vec<u8>>,
) -> Result<LoadedSet, String> {
    let file = Nsbmd::parse(bytes).map_err(|e| e.to_string())?;
    let mut context = Vec::new();
    let mut missing = Vec::new();
    for n in bind::game_load_context(name) {
        let p = format!("graphics/{n}.nsbmd");
        match read(&p) {
            Some(b) => match Nsbmd::parse(&b) {
                Ok(f) => context.push((n, f)),
                Err(e) => missing.push(format!("{p}: {e}")),
            },
            None => missing.push(format!("{p}: not in the source")),
        }
    }
    Ok(LoadedSet {
        name: name.to_owned(),
        file,
        context,
        missing,
    })
}

/// Whether a model file has a `TEX0` block, from its 16-byte header alone (`dataBlocks` = 2).
fn header_has_tex0(bytes: &[u8]) -> bool {
    bytes.len() >= 16
        && bytes.starts_with(b"BMD0")
        && u16::from_le_bytes([bytes[14], bytes[15]]) == 2
}

/// The viewer's preset choice (the race configuration is kept separately).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PresetChoice {
    Neutral,
    CarViewer,
    Race,
}

impl PresetChoice {
    fn for_kind(kind: ModelKind) -> Self {
        match kind {
            ModelKind::Car => Self::CarViewer,
            ModelKind::TrackOrMisc => Self::Race,
            ModelKind::Other => Self::Neutral,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Neutral => "Neutral (file colours)",
            Self::CarViewer => "Car viewer",
            Self::Race => "Race",
        }
    }
}

/// The preset for a choice; `race` are the race's colours for the model ([`race_colours_for`]).
fn preset_of(choice: PresetChoice, race: RaceConfig) -> Preset {
    match choice {
        PresetChoice::Neutral => Preset::Neutral,
        PresetChoice::CarViewer => Preset::CarViewer,
        PresetChoice::Race => Preset::Race(race),
    }
}

/// The environment a model belongs to, by its game path (`tracks/sta/...`, `cars/desert/...`, `misc/rallygrass/...`).
fn environment_of(name: &str) -> Option<Environment> {
    let dirs = name.to_ascii_lowercase();
    let mut dirs = dirs.split(['/', '\\']).rev().skip(1);
    dirs.find_map(|d| {
        Environment::ALL
            .into_iter()
            .find(|e| d.starts_with(&e.short_name().to_ascii_lowercase()))
    })
}

/// The race's daytime colours (`config/tracks`) for a model's environment; Stadium's for a model of none. The
/// renderer's stand-ins when the source has no such file (a model dropped on its own).
fn race_colours_for(name: &str, library: &Library) -> RaceConfig {
    let env = environment_of(name).unwrap_or(Environment::Stadium);
    crate::tracks::scene::race_colours(&|p| library.read(p))
        .map(|c| c[env.index()])
        .unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SideTab {
    Model,
    Materials,
    Textures,
}

/// GPU side of one viewer: its uploaded model and offscreen target (registered with egui), on the shared
/// renderer.
pub(crate) struct GpuView {
    pub(crate) shared: Rc<SharedGpu>,
    pub(crate) model: Option<tr::GpuModel>,
    pub(crate) target: Option<tr::OffscreenTarget>,
    pub(crate) texture: Option<egui::TextureId>,
    /// Whether egui's texture shows the target: not while it is unclear if there is room for one again.
    showing: bool,
    /// Why there is no target, until another one is known to be good; and the size that is not tried again.
    target_error: Option<String>,
    failed_size: Option<[u32; 2]>,
    /// Whether the last frame that failed on the GPU has been drawn once more.
    redrawn: bool,
}

/// What a view says instead of its picture.
pub(crate) const NO_ROOM: &str = "There is no room for the picture on the graphics device.";

impl GpuView {
    pub(crate) fn new(rs: &egui_wgpu::RenderState) -> Self {
        Self {
            shared: shared_gpu(rs),
            model: None,
            target: None,
            texture: None,
            showing: false,
            target_error: None,
            failed_size: None,
            redrawn: false,
        }
    }

    /// Starts a frame `size` pixels large: learns which GPU calls have failed since the last one, and makes a target if
    /// that has another size. Returns whether to draw: there is a new one, or the last frame turned out to have failed, which
    /// is drawn once more (what it lacked room for is not tried again, so it can come out smaller, or say why it cannot).
    ///
    /// egui never keeps showing a target whose textures could not be allocated: it paints the whole window in one pass,
    /// which an invalid texture makes invalid as a whole. Natively a failure is known at once, on the web a frame or so
    /// later. The same size is not tried again until [`GpuView::retry_target`].
    pub(crate) fn prepare(&mut self, size: [u32; 2], ctx: &egui::Context) -> bool {
        let waker = repaint_waker(ctx);
        self.shared.renderer.borrow_mut().poll_errors(&waker);
        self.settle_target();
        let has = self.target.as_ref().map(|t| [t.width(), t.height()]);
        if has == Some(size) || self.failed_size == Some(size) {
            return self.frame_failed();
        }
        // Free the old target before making the new one. egui's texture is not painted until it shows the new one.
        self.failed_size = None;
        self.target = None;
        self.showing = false;
        let made = self
            .shared
            .renderer
            .borrow_mut()
            .create_target(size[0], size[1]);
        match made {
            Ok(t) => self.target = Some(t),
            Err(e) => self.fail_target(size, &e.to_string()),
        }
        self.settle_target();
        self.redrawn = false;
        if self.target.is_some() {
            // For what moves by itself, which stops while there is no picture.
            ctx.request_repaint();
        }
        self.target.is_some()
    }

    /// Whether the last frame failed and has not been drawn again since.
    fn frame_failed(&mut self) -> bool {
        let Some(t) = &self.target else { return false };
        let frame = t.frame();
        if frame.pending() {
            return false;
        }
        let failed = frame.error().is_some();
        failed && !std::mem::replace(&mut self.redrawn, failed)
    }

    /// Whether there is no picture and will be none until something changes: nothing needs to move.
    pub(crate) fn is_stuck(&self) -> bool {
        self.target.is_none() && self.failed_size.is_some()
    }

    /// Lets go of the picture (16 bytes per pixel) while its view is not shown. [`GpuView::prepare`] makes another one.
    pub(crate) fn release(&mut self) {
        self.target = None;
        self.showing = false;
        self.target_error = None;
        self.failed_size = None;
        self.free_texture();
    }

    fn free_texture(&mut self) {
        if let Some(id) = self.texture.take() {
            self.shared.rs.renderer.write().free_texture(&id);
        }
    }

    /// Acts on what is known about the target's allocation by now.
    fn settle_target(&mut self) {
        let Some(t) = &self.target else { return };
        if let Some(e) = t.work().error() {
            self.fail_target([t.width(), t.height()], &e);
            return;
        }
        if !t.work().pending() {
            self.target_error = None;
        }
        if self.showing || self.target_error.is_some() {
            return;
        }
        let rs = &self.shared.rs;
        let mut r = rs.renderer.write();
        let nearest = wgpu::FilterMode::Nearest;
        match self.texture {
            Some(id) => {
                r.update_egui_texture_from_wgpu_texture(&rs.device, t.color_view(), nearest, id);
            }
            None => {
                self.texture = Some(r.register_native_texture(&rs.device, t.color_view(), nearest));
            }
        }
        self.showing = true;
    }

    fn fail_target(&mut self, size: [u32; 2], error: &str) {
        self.target = None;
        self.showing = false;
        self.target_error = Some(format!("{NO_ROOM} ({error})"));
        self.failed_size = Some(size);
        self.free_texture();
    }

    /// The picture, while there is one, for a view that paints parts of it itself.
    pub(crate) fn picture(&self) -> Option<egui::TextureId> {
        self.texture.filter(|_| self.showing)
    }

    /// Lets the size that failed, and a scene with too many parts, be tried again: something else is about to be shown, so memory may have been freed.
    pub(crate) fn retry_target(&mut self) {
        self.failed_size = None;
        self.redrawn = false;
        self.shared.renderer.borrow_mut().retry();
    }

    /// What is wrong with the picture itself.
    pub(crate) fn errors(&self) -> Vec<String> {
        let frame = self.target.as_ref().and_then(|t| t.frame().error());
        let frame = frame.map(|e| format!("GPU error: {e}"));
        self.target_error.iter().cloned().chain(frame).collect()
    }

    /// Paints the picture and, over it, what went wrong with it and `more`. Messages stay inside the picture: above it
    /// they would change its size, for which a new target is made, whose failure is another message.
    pub(crate) fn paint(&self, ui: &egui::Ui, rect: egui::Rect, more: &[&Option<String>]) {
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(16, 16, 20));
        if let Some(id) = self.picture() {
            painter.image(
                id,
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        let mut errors = self.errors();
        errors.extend(more.iter().copied().flatten().cloned());
        let mut at = rect.min + egui::vec2(10.0, 10.0);
        for e in errors {
            let font = egui::TextStyle::Body.resolve(ui.style());
            let color = ui.visuals().error_fg_color;
            let text = painter.layout(e, font, color, (rect.width() - 20.0).max(50.0));
            let size = text.size();
            let back = egui::Rect::from_min_size(at, size).expand(4.0);
            painter.rect_filled(back, 3.0, egui::Color32::from_black_alpha(200));
            painter.galley(at, text, color);
            at.y += size.y + 10.0;
        }
    }
}

/// The offscreen target's size for a view of `size` points: its pixels, both sides scaled down alike when one is
/// longer than `max_side` (clamping them one by one would squash the picture).
pub(crate) fn target_size(size: egui::Vec2, pixels_per_point: f32, max_side: u32) -> [u32; 2] {
    let px = size * pixels_per_point;
    let fit = (max_side as f32 / px.max_elem().max(1.0)).min(1.0);
    [px.x, px.y].map(|v| ((v * fit).round() as u32).clamp(1, max_side))
}

/// Lets go of the thread's shared renderer (the views that still use it keep it alive). The app does when it closes: left
/// to the thread-local's own destructor, the GPU resources are freed after the main function, when the driver and
/// wgpu-core's thread-locals may be gone, which crashed on exit.
pub(crate) fn forget_shared_gpu() {
    SHARED_GPU.with(|s| *s.borrow_mut() = None);
}

impl Drop for GpuView {
    fn drop(&mut self) {
        self.free_texture();
    }
}

/// The "find textures anywhere" scan in progress; its decodes are charged to their own budget.
struct Scan {
    next: usize,
    wanted: HashSet<ResName>,
    budget: DecodeBudget,
}

/// Gallery textures uploaded to egui, decoded on demand. The own-`TEX0` decodes (the bound textures are already
/// decoded, within the adapter's budget) are charged to their own [`DecodeBudget`] (tmds-core's
/// `MAX_DECODED_TEXTURES`, `MAX_DECODED_TEXELS`).
#[derive(Default)]
struct Gallery {
    handles: Vec<Option<egui::TextureHandle>>,
    /// Shared handles for identical own-`TEX0` decodes (image parameter, palette).
    by_key: HashMap<(u32, Option<usize>), egui::TextureHandle>,
    budget: DecodeBudget,
    /// Entries refused by the budget (not retried).
    refused: HashSet<usize>,
    /// Entries that could not be decoded (not retried: a failed decode may still have been charged to the
    /// budget, so retrying every frame would drain it).
    failed: HashSet<usize>,
}

struct ModelViewer {
    title: String,
    library: Library,
    set: Result<LoadedSet, String>,
    kind: ModelKind,
    choice: PresetChoice,
    /// The race's colours for this model.
    race: RaceConfig,
    cache: AdaptCache,
    adapted: Option<Adapted>,
    adapt_error: Option<String>,
    orbit: Orbit,
    view: ViewMode,
    wireframe: Wireframe,
    gpu: Option<GpuView>,
    upload_error: Option<String>,
    render_error: Option<String>,
    upload_needed: bool,
    render_needed: bool,
    side: SideTab,
    /// On a phone: whether the details are open, in the picture's place ([`Panels::begin`]).
    panels: Option<Panels>,
    width: f32,
    gallery: Gallery,
    gallery_zoom: f32,
    find_anywhere: bool,
    scan: Option<Scan>,
    extra: HashMap<ResName, ExtraTexture>,
}

impl ModelViewer {
    fn new(cx: &OpenContext<'_>) -> Self {
        let library = Library::new(cx.source.clone());
        let name = if cx.path.starts_with("vfs/") {
            game_path(cx.path)
        } else {
            cx.path.to_owned()
        };
        let set = load_set(&name, cx.bytes, |p| library.read(p));
        let kind = adapter::model_kind(&name);
        let choice = PresetChoice::for_kind(kind);
        let race = race_colours_for(&name, &library);
        let mut v = Self {
            title: "Model".into(),
            library,
            set,
            kind,
            choice,
            race,
            cache: AdaptCache::default(),
            adapted: None,
            adapt_error: None,
            orbit: Orbit::default(),
            view: ViewMode::Shaded,
            wireframe: Wireframe::Off,
            gpu: cx.render_state.as_ref().map(GpuView::new),
            upload_error: None,
            render_error: None,
            upload_needed: true,
            render_needed: true,
            side: SideTab::Model,
            panels: None,
            width: 0.0,
            gallery: Gallery::default(),
            gallery_zoom: 2.0,
            find_anywhere: false,
            scan: None,
            extra: HashMap::new(),
        };
        v.readapt();
        v.orbit = Orbit::fitted(v.adapted.as_ref().and_then(|a| a.bounds));
        v
    }

    /// Converts the model again (preset or found textures changed). Decodes are reused from the cache; when
    /// the geometry and textures are unchanged (a preset change), only the materials are updated on the GPU.
    fn readapt(&mut self) {
        let Ok(set) = &self.set else { return };
        match adapter::adapt(
            &set.files(),
            &preset_of(self.choice, self.race),
            &self.extra,
            &mut self.cache,
        ) {
            Ok(a) => {
                let same = self
                    .adapted
                    .as_ref()
                    .is_some_and(|old| same_geometry(&old.model, &a.model));
                let gpu_model = self.gpu.as_mut().and_then(|g| g.model.as_mut());
                match gpu_model {
                    // Same geometry and the same number of materials: only the materials change on the GPU.
                    Some(m)
                        if same
                            && !self.upload_needed
                            && m.materials().len() == a.model.materials.len() =>
                    {
                        m.materials_mut().clone_from_slice(&a.model.materials);
                    }
                    _ => {
                        self.upload_needed = true;
                        if let Some(gpu) = &mut self.gpu {
                            gpu.retry_target();
                        }
                        self.gallery = Gallery {
                            handles: vec![None; a.gallery.len()],
                            ..Gallery::default()
                        };
                    }
                }
                self.adapted = Some(a);
                self.adapt_error = None;
            }
            Err(e) => {
                self.adapted = None;
                self.adapt_error = Some(e.to_string());
                self.upload_needed = true;
            }
        }
        self.render_needed = true;
    }

    fn step_scan(&mut self, ctx: &egui::Context) {
        let Some(scan) = &mut self.scan else { return };
        let paths = self.library.model_paths();
        let start = Instant::now();
        while scan.next < paths.len() {
            let p = &paths[scan.next];
            scan.next += 1;
            if let Some(bytes) = self.library.read(p)
                && header_has_tex0(&bytes)
                && let Ok(f) = Nsbmd::parse(&bytes)
                && let Some(tex0) = &f.tex0
            {
                for (i, e) in tex0.textures.iter().enumerate() {
                    if !scan.wanted.contains(&e.name) || self.extra.contains_key(&e.name) {
                        continue;
                    }
                    let pal = tex0.find_palette(&e.name.game_palette_name());
                    let decoded = tex0.decode_budgeted(i, pal, &mut scan.budget);
                    if matches!(
                        decoded,
                        Err(tmds_core::nsbmd::NsbmdError::LimitExceeded { .. })
                    ) {
                        // The scan's decode budget is spent: nothing more can be found, so stop here.
                        log::warn!(
                            "find textures anywhere: decode budget spent, scan stopped at {p}"
                        );
                        scan.next = paths.len();
                        break;
                    }
                    if let Ok(d) = decoded {
                        self.extra.insert(
                            e.name,
                            ExtraTexture {
                                from: p.clone(),
                                image_param: e.image_param,
                                extra_param: e.extra_param,
                                texture: Rc::new(tr::RgbaTexture {
                                    name: e.name.to_text(),
                                    width: d.width as u32,
                                    height: d.height as u32,
                                    rgba: d.rgba,
                                }),
                            },
                        );
                    }
                    // Checked after each decode too: one file can hold many large textures.
                    if start.elapsed() >= SCAN_BUDGET {
                        break;
                    }
                }
            }
            if start.elapsed() >= SCAN_BUDGET {
                break;
            }
        }
        let all_found = scan.wanted.iter().all(|n| self.extra.contains_key(n));
        if scan.next >= paths.len() || all_found {
            self.scan = None;
            self.readapt();
        } else {
            ctx.request_repaint();
        }
    }

    fn start_scan(&mut self) {
        let wanted: HashSet<ResName> = self
            .adapted
            .as_ref()
            .map(|a| a.unresolved.iter().copied().collect())
            .unwrap_or_default();
        if !wanted.is_empty() {
            self.scan = Some(Scan {
                next: 0,
                wanted,
                budget: DecodeBudget::new(),
            });
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let before = self.choice;
            egui::ComboBox::from_id_salt("model_preset")
                .selected_text(self.choice.label())
                .show_ui(ui, |ui| {
                    for c in [
                        PresetChoice::CarViewer,
                        PresetChoice::Race,
                        PresetChoice::Neutral,
                    ] {
                        ui.selectable_value(&mut self.choice, c, c.label());
                    }
                })
                .response
                .on_hover_text(
                    "The game's light setup and load-time material edits for that screen \
                     (docs/formats/nds-3d.md §10). Race colours are the environment's, by day.",
                );
            if self.choice != before {
                self.readapt();
            }
            let view = self.view;
            egui::ComboBox::from_id_salt("model_view_mode")
                .selected_text(view_label(self.view))
                .show_ui(ui, |ui| {
                    for v in [
                        ViewMode::Shaded,
                        ViewMode::Normals,
                        ViewMode::VertexColors,
                        ViewMode::Uvs,
                        ViewMode::Texture,
                    ] {
                        ui.selectable_value(&mut self.view, v, view_label(v));
                    }
                });
            let wire = self.wireframe;
            egui::ComboBox::from_id_salt("model_wireframe")
                .selected_text(wire_label(self.wireframe))
                .show_ui(ui, |ui| {
                    for w in [Wireframe::Off, Wireframe::Overlay, Wireframe::Only] {
                        ui.selectable_value(&mut self.wireframe, w, wire_label(w));
                    }
                });
            if view != self.view || wire != self.wireframe {
                self.render_needed = true;
            }
            if ui
                .button("Reset view")
                .on_hover_text("Default angle, fitted to the model (also: double-click)")
                .clicked()
            {
                self.orbit
                    .reset(self.adapted.as_ref().and_then(|a| a.bounds));
                self.render_needed = true;
            }
        });
        ui.weak("Drag: rotate · right-drag: pan · wheel: zoom · double-click: reset");
    }

    fn viewport(&mut self, ui: &mut egui::Ui) {
        let Some(gpu) = &mut self.gpu else {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "No wgpu render state: the model cannot be drawn.",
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
        // Never ask for a target larger than the device allows (downlevel GPUs may allow only 2048), so growing
        // the window can't put the view into a permanent error.
        let max_side = MAX_VIEW_SIDE.min(gpu.shared.rs.device.limits().max_texture_dimension_2d);
        let px = target_size(rect.size(), ppp, max_side);
        self.render_needed |= gpu.prepare(px, ui.ctx());

        // Input.
        let bounds = self.adapted.as_ref().and_then(|a| a.bounds);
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

        // Upload and draw only when something changed.
        let mut renderer = gpu.shared.renderer.borrow_mut();
        if self.upload_needed {
            gpu.model = None; // free the old buffers first
            self.upload_error = None;
            if let Some(a) = &self.adapted {
                match renderer.upload(&a.model) {
                    Ok(m) => gpu.model = Some(m),
                    Err(e) => self.upload_error = Some(e.to_string()),
                }
            }
            self.upload_needed = false;
            self.render_needed = true;
        }
        // Known now or, on the web, since the last frame.
        if let Some(e) = gpu.model.as_ref().and_then(|m| m.work().error()) {
            gpu.model = None;
            self.upload_error = Some(format!("The model cannot be shown: {e}"));
        }
        if gpu.model.is_none() {
            // An empty picture instead of an earlier one, and instead of its errors. Nothing in this model can fail.
            gpu.model = renderer.upload(&tr::RenderModel::default()).ok();
            self.render_needed = true;
        }
        if self.render_needed {
            if let (Some(model), Some(target)) = (&gpu.model, &gpu.target) {
                let s = scene_for(
                    &preset_of(self.choice, self.race),
                    self.orbit.camera_for(rect.aspect_ratio()),
                    self.view,
                    self.wireframe,
                );
                let drawn = renderer.render(target, model, &s);
                self.render_error = drawn.err().map(|e| e.to_string());
            }
            self.render_needed = false;
        }
        renderer.poll_errors(&repaint_waker(ui.ctx()));
        drop(renderer);
        gpu.paint(ui, rect, &[&self.upload_error, &self.render_error]);
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.side, SideTab::Model, "Model");
            ui.selectable_value(&mut self.side, SideTab::Materials, "Materials");
            ui.selectable_value(&mut self.side, SideTab::Textures, "Textures");
        });
        ui.separator();
        match self.side {
            SideTab::Model => self.model_tab(ui),
            SideTab::Materials => self.materials_tab(ui),
            SideTab::Textures => self.textures_tab(ui),
        }
    }

    fn model_tab(&mut self, ui: &mut egui::Ui) {
        let Ok(set) = &self.set else { return };
        let mut toggled = None;
        egui::ScrollArea::new([on_a_phone(ui), true])
            .id_salt("model_info")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let m = set.file.model().ok();
                egui::Grid::new("model_info_grid")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        let mut row = |k: &str, v: String| {
                            ui.label(k);
                            ui.label(v);
                            ui.end_row();
                        };
                        row("Game name", set.name.clone());
                        row("Category", format!("{:?}", self.kind));
                        row("Models in file", set.file.models.len().to_string());
                        if let Some(m) = m {
                            row("Model", m.name.to_text());
                            row(
                                "Nodes / materials / shapes",
                                format!(
                                    "{} / {} / {}",
                                    m.nodes.len(),
                                    m.materials.materials.len(),
                                    m.shapes.shapes.len()
                                ),
                            );
                            let i = &m.info;
                            row(
                                "File counts",
                                format!(
                                    "{} vertices, {} polygons ({} triangles, {} quads)",
                                    i.num_vertex, i.num_polygon, i.num_triangle, i.num_quad
                                ),
                            );
                            row(
                                "posScale",
                                format!("{}", tmds_core::nsbmd::float::fx32(i.pos_scale)),
                            );
                        }
                        row(
                            "TEX0",
                            set.file.tex0.as_ref().map_or_else(
                                || "none".into(),
                                |t| {
                                    format!(
                                        "{} textures, {} palettes",
                                        t.textures.len(),
                                        t.palettes.len()
                                    )
                                },
                            ),
                        );
                        if let Some(a) = &self.adapted {
                            let s = a.stats;
                            row("Draws", s.draws.to_string());
                            row(
                                "Drawn",
                                format!(
                                    "{} vertices, {} polygons, {} triangles",
                                    s.vertices, s.polygons, s.triangles
                                ),
                            );
                            row(
                                "Materials",
                                format!(
                                    "{} textured, {} untextured ({} unresolved)",
                                    s.textured, s.untextured, s.unresolved
                                ),
                            );
                            row(
                                "Textures",
                                format!("{} decoded, {} texels", s.textures, s.texels),
                            );
                            if let Some((lo, hi)) = a.bounds {
                                row(
                                    "Bounds",
                                    format!(
                                        "({:.2}, {:.2}, {:.2}) – ({:.2}, {:.2}, {:.2})",
                                        lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]
                                    ),
                                );
                            }
                        }
                    });
                ui.separator();
                ui.strong("Load context");
                if set.context.is_empty() && set.missing.is_empty() {
                    ui.label("None: the game binds this model on its own.");
                }
                for (n, _) in &set.context {
                    ui.label(format!("loaded first: {n}"));
                }
                for m in &set.missing {
                    ui.colored_label(ui.visuals().warn_fg_color, format!("missing: {m}"));
                }
                if let Some(a) = &self.adapted {
                    if !a.unresolved.is_empty() {
                        ui.separator();
                        ui.strong("Textures the game does not find here (drawn untextured)");
                        for n in &a.unresolved {
                            ui.label(n.to_text());
                        }
                    }
                    let mut find = self.find_anywhere;
                    let any = !a.unresolved.is_empty() || !self.extra.is_empty();
                    ui.add_enabled_ui(any && self.library.source.is_some(), |ui| {
                        ui.checkbox(
                            &mut find,
                            "Find textures anywhere (not what the game shows)",
                        )
                        .on_hover_text(
                            "Searches every model of the ROM for the missing texture names.",
                        );
                    });
                    for n in &a.notes {
                        ui.weak(format!("Note: {n}"));
                    }
                    // At most MAX_ADAPT_ERRORS lines, then a count.
                    for e in &a.errors {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                    if a.errors_suppressed > 0 {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            format!("… and {} more errors", a.errors_suppressed),
                        );
                    }
                    if find != self.find_anywhere {
                        toggled = Some(find);
                    }
                    if let Some(s) = &self.scan {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(format!(
                                "Scanning models {}/{}",
                                s.next,
                                self.library.model_paths().len()
                            ));
                        });
                    }
                }
            });
        if let Some(find) = toggled {
            self.find_anywhere = find;
            if find {
                self.start_scan();
            } else {
                self.scan = None;
                self.extra.clear();
                self.readapt();
            }
        }
    }

    fn materials_tab(&mut self, ui: &mut egui::Ui) {
        let Some(a) = &self.adapted else { return };
        egui::ScrollArea::new([on_a_phone(ui), true])
            .id_salt("model_materials")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, r) in a.rows.iter().enumerate() {
                    let (tex, color) = match &r.texture {
                        TextureStatus::Untextured => ("untextured".to_owned(), None),
                        TextureStatus::Resolved {
                            texture,
                            from,
                            palette,
                        } => (
                            format!(
                                "{texture} (from {from}{})",
                                palette
                                    .as_ref()
                                    .map_or_else(String::new, |p| format!(", palette {p}"))
                            ),
                            None,
                        ),
                        TextureStatus::Unresolved { texture } => (
                            format!("{texture}: not found in the game's context, untextured"),
                            Some(ui.visuals().warn_fg_color),
                        ),
                        TextureStatus::FoundElsewhere { texture, from } => (
                            format!("{texture}: found in {from} (not what the game shows)"),
                            Some(ui.visuals().warn_fg_color),
                        ),
                    };
                    egui::CollapsingHeader::new(format!("{i:2} {} ({} draws)", r.name, r.draws))
                        .id_salt(("mat", i))
                        .show(ui, |ui| {
                            match color {
                                Some(c) => ui.colored_label(c, tex),
                                None => ui.label(tex),
                            };
                            ui.monospace(material_text(r));
                        });
                }
            });
    }

    fn textures_tab(&mut self, ui: &mut egui::Ui) {
        let (Some(a), Ok(set)) = (&self.adapted, &self.set) else {
            return;
        };
        ui.horizontal(|ui| {
            ui.label("Zoom");
            ui.add(egui::Slider::new(&mut self.gallery_zoom, 1.0..=8.0).step_by(1.0));
        });
        let ctx = ui.ctx().clone();
        let zoom = self.gallery_zoom;
        let gallery = &mut self.gallery;
        let start = Instant::now();
        let mut deferred = false;
        let mut decoded_this_frame = 0usize;
        egui::ScrollArea::new([on_a_phone(ui), true])
            .id_salt("model_textures")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if a.gallery.is_empty() {
                    ui.label("No textures.");
                }
                for (i, g) in a.gallery.iter().enumerate() {
                    ui.label(format!(
                        "{} {}×{}{}{}",
                        g.name,
                        g.width,
                        g.height,
                        if g.from.is_empty() {
                            String::new()
                        } else {
                            format!(", {}", g.from)
                        },
                        if g.bound { "" } else { " (not bound)" }
                    ));
                    let size = egui::vec2(g.width as f32 * zoom, g.height as f32 * zoom);
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    ui.add_space(6.0);
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let Some(slot) = gallery.handles.get_mut(i) else {
                        continue;
                    };
                    let refused = gallery.refused.contains(&i);
                    if refused || gallery.failed.contains(&i) {
                        ui.painter().text(
                            rect.left_top(),
                            egui::Align2::LEFT_TOP,
                            if refused {
                                "not shown: decode budget"
                            } else {
                                "not shown: cannot be decoded"
                            },
                            egui::TextStyle::Small.resolve(ui.style()),
                            ui.visuals().warn_fg_color,
                        );
                        continue;
                    }
                    if slot.is_none() {
                        // At least one decode per frame, whatever the time already spent (else a slow frame
                        // could defer forever); after that, stop at the frame's budget.
                        if decoded_this_frame > 0 && start.elapsed() >= GALLERY_BUDGET {
                            deferred = true;
                            continue;
                        }
                        decoded_this_frame += 1;
                        match gallery_texture(
                            &ctx,
                            set,
                            a,
                            g,
                            i,
                            &mut gallery.by_key,
                            &mut gallery.budget,
                        ) {
                            Ok(Some(h)) => *slot = Some(h),
                            Ok(None) => {
                                gallery.failed.insert(i);
                            }
                            Err(()) => {
                                gallery.refused.insert(i);
                            }
                        }
                    }
                    if let Some(h) = slot {
                        ui.painter().image(
                            h.id(),
                            rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }
                }
            });
        if deferred {
            ctx.request_repaint();
        }
    }
}

/// Decodes (or reuses) one gallery texture and uploads it to egui. `Err` when the decode budget refuses it;
/// `Ok(None)` when it cannot be decoded.
fn gallery_texture(
    ctx: &egui::Context,
    set: &LoadedSet,
    a: &Adapted,
    g: &adapter::GalleryEntry,
    i: usize,
    by_key: &mut HashMap<(u32, Option<usize>), egui::TextureHandle>,
    budget: &mut DecodeBudget,
) -> Result<Option<egui::TextureHandle>, ()> {
    let upload = |w: u32, h: u32, rgba: &[u8]| {
        ctx.load_texture(
            format!("nsbmd-tex-{i}-{}", g.name),
            egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba),
            egui::TextureOptions::NEAREST,
        )
    };
    match g.source {
        GallerySource::Render(r) => Ok(a
            .model
            .textures
            .get(r)
            .map(|t| upload(t.width, t.height, &t.rgba))),
        GallerySource::OwnTex0(k) => {
            let Some(tex0) = set.file.tex0.as_ref() else {
                return Ok(None);
            };
            let Some(e) = tex0.textures.get(k) else {
                return Ok(None);
            };
            let pal = tex0.find_palette(&e.name.game_palette_name());
            let key = (e.image_param & 0x3FFF_FFFF, pal);
            if let Some(h) = by_key.get(&key) {
                return Ok(Some(h.clone()));
            }
            match tex0.decode_budgeted(k, pal, budget) {
                Ok(d) => {
                    let h = upload(d.width as u32, d.height as u32, &d.rgba);
                    by_key.insert(key, h.clone());
                    Ok(Some(h))
                }
                Err(tmds_core::nsbmd::NsbmdError::LimitExceeded { .. }) => Err(()),
                Err(_) => Ok(None),
            }
        }
    }
}

/// Whether two conversions draw the same geometry with the same textures (so only materials differ).
fn same_geometry(a: &tr::RenderModel, b: &tr::RenderModel) -> bool {
    a.meshes == b.meshes
        && a.textures.len() == b.textures.len()
        && a.textures
            .iter()
            .zip(&b.textures)
            .all(|(x, y)| x.name == y.name && x.width == y.width && x.height == y.height)
}

/// The frame's scene: the preset with a camera, its per-frame light updates, and the view options.
pub fn scene_for(preset: &Preset, camera: Camera, view: ViewMode, wireframe: Wireframe) -> Scene {
    let mut s = preset.scene(camera);
    preset.update(&mut s);
    s.view = view;
    s.wireframe = wireframe;
    s
}

fn view_label(v: ViewMode) -> &'static str {
    match v {
        ViewMode::Shaded => "Shaded",
        ViewMode::Normals => "Normals",
        ViewMode::VertexColors => "Vertex colours",
        ViewMode::Uvs => "Texture coordinates",
        ViewMode::Texture => "Texture only",
    }
}

fn wire_label(w: Wireframe) -> &'static str {
    match w {
        Wireframe::Off => "No wireframe",
        Wireframe::Overlay => "Wireframe over model",
        Wireframe::Only => "Wireframe only",
    }
}

fn rgb_text(c: u32) -> String {
    format!("({},{},{})", c & 31, (c >> 5) & 31, (c >> 10) & 31)
}

/// The registers of a material row, decoded.
fn material_text(r: &adapter::MaterialRow) -> String {
    let pa = r.poly_attr;
    let mode = ["modulate", "decal", "toon", "shadow"][((pa >> 4) & 3) as usize];
    let cull = [
        "no faces",
        "back faces only",
        "front faces only",
        "both faces",
    ][((pa >> 6) & 3) as usize];
    let mut flags = Vec::new();
    for (bit, name) in [
        (11, "xlu-depth"),
        (12, "far-clip"),
        (13, "1-dot"),
        (14, "depth-equal"),
        (15, "fog"),
    ] {
        if pa & (1 << bit) != 0 {
            flags.push(name);
        }
    }
    if r.dif_amb & 0x8000 != 0 {
        flags.push("vertex colour");
    }
    if r.spe_emi & 0x8000 != 0 {
        flags.push("shininess table");
    }
    let p = r.tex_image_param;
    let texgen = ["none", "texcoord", "normal", "vertex"][(p >> 30) as usize];
    format!(
        "diffuse {} ambient {}\nspecular {} emission {}\nlights {:04b}, {mode}, {cull}\nalpha {}, polygon ID {}\n\
         texture {}x{}{}{}{}{}, texgen {texgen}\n{}",
        rgb_text(r.dif_amb),
        rgb_text(r.dif_amb >> 16),
        rgb_text(r.spe_emi),
        rgb_text(r.spe_emi >> 16),
        pa & 0xF,
        (pa >> 16) & 31,
        (pa >> 24) & 63,
        8 << ((p >> 20) & 7),
        8 << ((p >> 23) & 7),
        if p & (1 << 16) != 0 { " repeat-S" } else { "" },
        if p & (1 << 17) != 0 { " repeat-T" } else { "" },
        if p & (1 << 18) != 0 { " flip-S" } else { "" },
        if p & (1 << 19) != 0 { " flip-T" } else { "" },
        flags.join(", "),
    )
}

impl Viewer for ModelViewer {
    fn hide(&mut self) {
        if let Some(g) = &mut self.gpu {
            g.release();
        }
    }

    fn title(&self) -> &str {
        &self.title
    }

    fn ui(&mut self, ui: &mut egui::Ui, _bytes: &[u8]) {
        if let Err(e) = &self.set {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Not a model this viewer can read: {e}"),
            );
            return;
        }
        self.step_scan(ui.ctx());
        if on_a_phone(ui) {
            let texts = [
                Panels::NO_LIST,
                "Show or hide what is known about this model",
            ];
            let panels = Panels::begin(&mut self.panels, &mut self.width, ui, texts);
            if panels.covers(self.width) {
                self.side_panel(ui);
                return;
            }
        } else {
            egui::Panel::right("model_side")
                .resizable(true)
                .default_size(320.0)
                .show(ui, |ui| self.side_panel(ui));
        }
        egui::Panel::top("model_controls").show(ui, |ui| self.controls(ui));
        if let Some(e) = &self.adapt_error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        self.viewport(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_source::LoadedFile;

    #[test]
    fn game_paths_and_matching() {
        assert_eq!(
            game_path("vfs/graphics/Cars/Stadium/0/LOD1.nsbmd"),
            "graphics/cars/stadium/0/lod1.nsbmd"
        );
        assert!(matches("vfs/graphics/x.NSBMD", b""));
        assert!(matches("dropped", b"BMD0"));
        assert!(!matches("x.bin", b"BTX0"));
    }

    #[test]
    fn wide_views_keep_their_shape() {
        let v = egui::vec2;
        assert_eq!(target_size(v(800.0, 600.0), 1.0, 4096), [800, 600]);
        assert_eq!(target_size(v(800.0, 600.0), 1.5, 4096), [1200, 900]);
        // 5120 wide on a device or limit of 4096: both sides shrink alike.
        assert_eq!(target_size(v(5120.0, 1280.0), 1.0, 4096), [4096, 1024]);
        assert_eq!(target_size(v(1000.0, 4000.0), 2.0, 2048), [512, 2048]);
        assert_eq!(target_size(v(0.0, 0.0), 1.0, 4096), [1, 1]);
        assert_eq!(target_size(v(1e6, 1.0), 1.0, 4096), [4096, 1]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_picture_without_room_says_so_and_stays_calm() {
        let Some(shared) = crate::test_gpu::gpu("a_picture_without_room_says_so_and_stays_calm")
        else {
            return;
        };
        let mut w = crate::test_ui::Window::new(Some(&shared), [900, 500]);
        let bytes = synth::Spec::new(1).with_tex0().build();
        let mut v = ModelViewer::new(&OpenContext {
            path: "a.nsbmd",
            bytes: &bytes,
            source: None,
            render_state: w.render_state.clone(),
        });
        let gpu = Rc::clone(&v.gpu.as_ref().expect("a GPU").shared);
        w.check_late_target_failure(&gpu, |ui| v.ui(ui, &bytes));
        // A model whose upload fails late is left out, and says so. Neither its last picture nor what was wrong with that
        // remains.
        let picture = |v: &ModelViewer| {
            let target = v.gpu.as_ref().and_then(|g| g.target.as_ref());
            let r = gpu.renderer.borrow();
            pollster::block_on(r.read_rgba(target.expect("a target"))).expect("readback")
        };
        assert!(!picture(&v).is_uniform());
        let g = v.gpu.as_ref().expect("a GPU");
        let model = g.model.as_ref().expect("a model");
        model.work().fail("late".into());
        let target = g.target.as_ref().expect("a target");
        target.frame().fail("in its frame".into());
        for _ in 0..3 {
            w.frame(Vec::new(), |ui| v.ui(ui, &bytes));
            assert!(
                w.text.contains("The model cannot be shown: late"),
                "{}",
                w.text
            );
            assert!(!w.text.contains("in its frame"), "{}", w.text);
            assert!(picture(&v).is_uniform());
        }
    }

    #[test]
    fn models_know_their_environment() {
        for (name, env) in [
            (
                "graphics/tracks/sta/startdonut.nsbmd",
                Some(Environment::Stadium),
            ),
            (
                "graphics/cars/desert/0/lod1.nsbmd",
                Some(Environment::Desert),
            ),
            (
                "graphics/misc/rallygrass/bighill.nsbmd",
                Some(Environment::Rally),
            ),
            ("graphics/hud/stadium.nsbmd", None),
            ("desert.nsbmd", None),
        ] {
            assert_eq!(environment_of(name), env, "{name}");
        }
    }

    #[test]
    fn broken_file_opens_without_gpu() {
        let cx = OpenContext {
            path: "vfs/graphics/x.nsbmd",
            bytes: b"BMD0 junk",
            source: None,
            render_state: None,
        };
        let v = ModelViewer::new(&cx);
        assert!(v.set.is_err());
    }

    #[test]
    fn library_index_is_built_once_per_source() {
        // B12: a second viewer on the same source reuses the index.
        let src: Rc<dyn DataSource> =
            Rc::new(LoadedFile::new("a.nsbmd".into(), vec![0; 4], "00".into()));
        let a = Library::new(Some(Rc::clone(&src)));
        let b = Library::new(Some(Rc::clone(&src)));
        assert!(Rc::ptr_eq(&a.index, &b.index));
        let other: Rc<dyn DataSource> =
            Rc::new(LoadedFile::new("b.nsbmd".into(), vec![0; 4], "00".into()));
        let c = Library::new(Some(other));
        assert!(!Rc::ptr_eq(&a.index, &c.index));
    }

    #[test]
    fn scan_skips_files_without_tex0_by_header() {
        // B8: the header's block count says whether there is a TEX0, before any parsing.
        let with = synth::Spec::new(1).with_tex0().build();
        let without = synth::Spec::new(1).build();
        assert!(header_has_tex0(&with));
        assert!(!header_has_tex0(&without));
        assert!(!header_has_tex0(b"BMD0"));
    }

    #[test]
    fn preset_change_keeps_the_geometry() {
        // B12: car viewer and neutral convert to the same geometry; only materials differ.
        let bytes = synth::Spec::new(2).with_tex0().build();
        let cx = OpenContext {
            path: "vfs/graphics/cars/stadium/0/lod1.nsbmd",
            bytes: &bytes,
            source: None,
            render_state: None,
        };
        let mut v = ModelViewer::new(&cx);
        let before = v
            .adapted
            .as_ref()
            .map(|a| a.model.clone())
            .expect("adapted");
        v.choice = PresetChoice::Neutral;
        v.readapt();
        let after = &v.adapted.as_ref().expect("adapted").model;
        assert!(same_geometry(&before, after));
        assert_ne!(before.materials, after.materials);
    }
}
