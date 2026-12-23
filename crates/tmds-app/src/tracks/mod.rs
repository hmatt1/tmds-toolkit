//! Track viewer: every built-in track (campaign races, platform tracks, puzzles, the editor's starter tracks),
//! built block by block as the game builds it, with its sky, ground, scenery, lights and haze at any time of day;
//! the start, checkpoints and finish marked; three cameras (overview, free flight, the game's at the start line);
//! the medal goals; and, on the 90 races, the medal ghosts driving ([`ghosts`], [`ghost_ui`]). With a save open, the
//! tracks the visitor built, too ([`own`]).
//!
//! A whole-ROM view ([`crate::viewers::SOURCE_VIEWS`]). The library (`tmds_core::tracks::TrackLibrary`), the texts and
//! every track's header are read once, the first time the view is shown. Opening a track places it at once and then
//! converts and uploads its models a few per frame ([`LOAD_BUDGET`]), each distinct model once; the picture fills in
//! as they arrive. Models the previous track already uploaded with the same colours are kept, everything else of it is
//! freed first. Another time of day loads next to the shown one, which is replaced when the new one is complete. A
//! frame is rendered only when something changed. The view model (no GPU) is in [`scene`], the cameras in [`camera`].

pub mod camera;
mod garage;
mod ghost_bar;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod ghost_tests;
mod ghost_ui;
mod ghosts;
pub mod order;
mod own;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod rom_tests;
pub mod scene;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod trial_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod view_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod walk_tests;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use eframe::egui;
use tmds_core::cars::CarRig;
use tmds_core::pieces::Environment;
use tmds_core::strings::Language;
use tmds_core::tracks::{
    self as core, DropSurface, PlaceOptions, TimeOfDay, Track, TrackKind, TrackLibrary, TrackSource,
};
use tmds_render::presets::Preset;
use tmds_render::{self as tr, Camera, DrawInstance, ModelTransform, OverlayDraw, Wireframe, math};
use tmds_session::{Picture, Placed, Studio};
use web_time::{Duration, Instant};

use crate::blocks::scene::{self as blocks, Texts};
use crate::data_source::DataSource;
use crate::model_view::camera::{Orbit, Pointer, focus_ring};
use crate::model_view::{GpuView, Library, repaint_waker, target_size};
use crate::rom_source::RomSource;
use crate::viewers::{OpenSave, Panels, SaveRequest, SourceContext, SourceView};
use crate::widgets::{self, Widgets};
use camera::{Fly, Mode};
use garage::Garage;
use ghosts::Playback;
use order::{DrawOrder, NoCull, Order};
use own::{Own, OwnTrack};
use scene::{Bounds, Converter, Header, Label, Motion, Plan, Words};

/// Time converting and uploading models may take per frame (at least one model per frame).
const LOAD_BUDGET: Duration = Duration::from_millis(12);
/// Largest offscreen target side, in pixels (as the model viewer).
const MAX_VIEW_SIDE: u32 = 4096;
/// The game's frame rate: the sky turns once per frame.
const FRAMES_PER_SECOND: f32 = 60.0;
/// The track shown first: the first race of the campaign.
const FIRST_TRACK: &str = "sta/practice/0";
/// Problems listed at most.
const MAX_SHOWN_PROBLEMS: usize = 12;

pub fn open(cx: &SourceContext) -> Box<dyn SourceView> {
    Box::new(TracksView::new(cx))
}

/// One row of the list.
struct Entry {
    source: TrackSource,
    header: Result<Header, String>,
}

/// What is read once per ROM.
struct Data {
    library: TrackLibrary,
    no_cull: NoCull,
    texts: Result<Texts, String>,
    /// Every source with a track, in the game's order.
    entries: Vec<Entry>,
}

enum DataState {
    /// Not read yet: the first frame shows a message, the next reads.
    NotRead,
    Reading,
    Ready(Box<Data>),
    Failed(String),
}

/// The open track (whatever the time of day).
struct Opened {
    /// Shared with the job that checks its ghosts.
    track: Arc<Track>,
    bounds: Bounds,
    /// The corners of the cells the blocks fill, for framing.
    points: Vec<[f32; 3]>,
    labels: Vec<Label>,
    markers: tr::LineOverlay,
    /// A puzzle's blocks for the player.
    stock: Option<Result<Vec<scene::Stock>, String>>,
    /// A track of the visitor's own.
    own: Option<OwnTrack>,
}

/// A converted and (with a GPU) uploaded model.
struct Loaded {
    /// Not shown at all: it could not be read, converted or uploaded (`problems` says why).
    failed: bool,
    gpu: Option<tr::GpuModel>,
    /// The start piece's materials once the race has started ([`scene::Converted::started`]).
    started: Option<Vec<tr::Material>>,
    bounds: Option<Bounds>,
    problems: Vec<String>,
    stats: tr::ModelStats,
}

/// A track's models and draws at one time of day.
struct Stage {
    time_of_day: TimeOfDay,
    plan: Plan,
    /// The order of the plan's draws for the last camera ([`Stage::set_order`]).
    order: DrawOrder,
    /// One per spec; `None` until loaded.
    models: Vec<Option<Rc<Loaded>>>,
    /// The next spec to load.
    next: usize,
    /// The box around everything but the sky, and the sky's horizontal radius, of what has loaded.
    world: Option<Bounds>,
    sky_radius: f32,
    sky_angle: i32,
    /// Fraction of a game frame not yet applied to the sky.
    sky_clock: f32,
    /// The race has started: the start's lamp is green.
    started: bool,
}

impl Stage {
    fn new(plan: Plan, time_of_day: TimeOfDay) -> Self {
        Self {
            time_of_day,
            models: vec![None; plan.specs.len()],
            next: 0,
            world: None,
            sky_radius: 0.0,
            sky_angle: plan.sky_angle,
            sky_clock: 0.0,
            started: false,
            order: DrawOrder::default(),
            plan,
        }
    }

    /// Takes over the models another stage has already loaded with the same colours, where this one has none yet. Failed
    /// ones are left out, so they are tried again.
    fn reuse(&mut self, old: &Stage) {
        // A model's materials depend on the colours only, so equal colours and an equal spec mean an equal model.
        if (self.plan.config, self.plan.ground_color) != (old.plan.config, old.plan.ground_color) {
            return;
        }
        let have: HashMap<&scene::Spec, &Rc<Loaded>> = old
            .plan
            .specs
            .iter()
            .zip(&old.models)
            .filter_map(|(s, m)| m.as_ref().filter(|m| !m.failed).map(|m| (s, m)))
            .collect();
        for (s, slot) in self.plan.specs.iter().zip(&mut self.models) {
            if slot.is_none() {
                *slot = have.get(s).map(|m| Rc::clone(m));
            }
        }
        self.measure();
    }

    /// Leaves out the models whose upload turned out to have failed (on the web that is known later, when another track may
    /// already use the model). Whether there were any.
    fn drop_failed(&mut self) -> bool {
        let mut any = false;
        for (spec, slot) in self.plan.specs.iter().zip(&mut self.models) {
            let Some(m) = slot else { continue };
            let Some(e) = m.gpu.as_ref().and_then(|g| g.work().error()) else {
                continue;
            };
            let mut problems = m.problems.clone();
            problems.push(format!("{}: {e}", spec.path));
            *slot = Some(Rc::new(Loaded {
                failed: true,
                gpu: None,
                started: None,
                bounds: m.bounds,
                problems,
                stats: m.stats,
            }));
            any = true;
        }
        any
    }

    /// How many different models could not be loaded.
    fn failed(&self) -> usize {
        self.models.iter().flatten().filter(|m| m.failed).count()
    }

    fn is_loaded(&self) -> bool {
        self.next >= self.plan.specs.len()
    }

    /// Recomputes the scene's box and the sky's radius from the loaded models.
    fn measure(&mut self) {
        self.world = None;
        self.sky_radius = 0.0;
        for d in &self.plan.draws {
            let Some(b) = self.models[d.spec].as_ref().and_then(|m| m.bounds) else {
                continue;
            };
            match &d.motion {
                Motion::Fixed(t) => scene::extend_box(&mut self.world, b, t),
                Motion::Ground => {
                    scene::extend_box(&mut self.world, b, &ModelTransform::default());
                }
                Motion::Sky => {
                    let s = tr::track::sky_scale();
                    let x = b.0[0].abs().max(b.1[0].abs()) * s[0];
                    let z = b.0[2].abs().max(b.1[2].abs()) * s[2];
                    self.sky_radius = x.max(z);
                }
            }
        }
    }

    /// The transform of a draw for a camera.
    fn transform(&self, m: &Motion, camera: &Camera, sky_scale: f32) -> ModelTransform {
        match m {
            Motion::Fixed(t) => *t,
            Motion::Ground => tr::track::ground_transform(camera.eye[1]),
            Motion::Sky => {
                let (s, c) = core::fx::sin_cos_folded(self.sky_angle).unwrap_or((0, 4096));
                let mut t = tr::track::sky_transform(camera.eye, s, c);
                t.scale = t.scale.map(|v| v * sky_scale);
                t
            }
        }
    }

    /// Puts the draws in the game's order for a car (or a camera) at `from`; `game`: as the game's camera sees them.
    /// Nothing to do when neither has changed.
    fn set_order(&mut self, from: [f32; 3], game: bool) {
        let draws = &self.plan.draws;
        self.order.update(
            draws.len(),
            |i| draws[i].order,
            &self.plan.pieces,
            from,
            game,
        );
    }

    /// The instances of the models loaded so far, in the order last set, with `cars` (their `drawOrder` first, in that order)
    /// where the game draws them: after the backdrop of the same value, before every piece (cars.md §2.7).
    fn instances<'a>(
        &'a self,
        camera: &Camera,
        sky_scale: f32,
        cars: Vec<(u8, DrawInstance<'a>)>,
    ) -> Vec<DrawInstance<'a>> {
        let mut out = Vec::with_capacity(self.plan.draws.len() + cars.len());
        let mut cars = cars.into_iter().peekable();
        for &i in self.order.draws() {
            let Some(d) = self.plan.draws.get(i) else {
                continue;
            };
            let until = match d.order {
                Order::Backdrop(v) => v,
                Order::Piece(_) => u8::MAX,
            };
            while let Some((_, car)) = cars.next_if(|(order, _)| *order < until) {
                out.push(car);
            }
            if let Some(m) = &self.models[d.spec]
                && let Some(gpu) = &m.gpu
            {
                let place = self.transform(&d.motion, camera, sky_scale);
                out.push(DrawInstance {
                    materials: m.started.as_deref().filter(|_| self.started),
                    ..DrawInstance::new(gpu, place)
                });
            }
        }
        out.extend(cars.map(|(_, car)| car));
        out
    }

    /// Turns the sky for `dt` seconds of the game's 60 frames per second. Whether it moved.
    fn turn_sky(&mut self, dt: f32) -> bool {
        if self.plan.sky_spin == 0 {
            return false;
        }
        self.sky_clock += dt.clamp(0.0, 0.25) * FRAMES_PER_SECOND;
        let frames = self.sky_clock.floor();
        self.sky_clock -= frames;
        for _ in 0..frames as u32 {
            self.sky_angle = tr::track::advance_sky_angle(self.sky_angle, self.plan.sky_spin);
        }
        frames >= 1.0
    }
}

/// The scene of a frame: the race's lights and fog for the stage's colours and the camera, with the clip planes of
/// `fit`. `game`: the start camera, which also clears as the game does.
fn frame_scene(
    stage: &Stage,
    mut camera: Camera,
    fit: camera::Fit,
    game: bool,
    haze: bool,
    wire: bool,
) -> tr::Scene {
    camera.near = fit.near;
    camera.far = fit.far;
    let preset = Preset::Race(stage.plan.config);
    let mut s = preset.scene(camera);
    preset.update(&mut s);
    s.fog.enabled = haze;
    // The game clears to transparent black (the preset's), which its cameras never see behind the sky and the ground.
    // From high up a sliver between the ground's edge and the sky's lower rim can show: let it look like haze.
    if !game {
        s.clear_color = stage.plan.config.fog_color;
        s.clear_alpha = 31;
    }
    if wire {
        s.wireframe = Wireframe::Overlay;
    }
    s
}

/// Overlay slots.
const MARKERS: usize = 0;
const GRID: usize = 1;
const COLLISION: usize = 2;

/// What went wrong besides the picture itself ([`GpuView::errors`]).
#[derive(Default)]
struct Errors {
    overlay: Option<String>,
    /// The ghosts' driven lines.
    lines: Option<String>,
    render: Option<String>,
}

/// What the buttons of the side panels say when pointed at.
const PANELS: [&str; 2] = [
    "Show or hide the list of tracks",
    "Show or hide what is known about this track",
];

struct TracksView {
    /// `None` only in tests without a ROM, which hand the view its models directly.
    rom: Option<Rc<RomSource>>,
    library: Library,
    state: DataState,
    language: Language,
    /// The language `names`, `stock_names` and `texts_error` are in.
    names_for: Option<Language>,
    /// Track names, parallel to `Data::entries`.
    names: Vec<String>,
    /// Difficulties and times of day, in the same language.
    words: Words,
    /// Of a puzzle's blocks, or of the shop's blocks in a track of the visitor's own.
    stock_names: Vec<String>,
    texts_error: Option<String>,
    /// The environment the list shows.
    env: Environment,
    /// The open save, whose tracks are listed beside those of the environments.
    own: Own,
    selected: Option<TrackSource>,
    /// Bring the selected row into view (it was not chosen by clicking it).
    reveal: bool,
    opened: Option<Opened>,
    open_error: Option<String>,
    options: PlaceOptions,
    time_of_day: TimeOfDay,
    converter: Converter,
    /// The complete picture, and the one being loaded (drawn itself while there is no complete one).
    shown: Option<Stage>,
    loading: Option<Stage>,
    mode: Mode,
    orbit: Orbit,
    /// Whether the overview is still as opened (it then follows the window's shape).
    orbit_untouched: bool,
    /// The user has picked a camera or put one back: Play does not change it any more.
    camera_chosen: bool,
    fly: Fly,
    /// The view should get the keyboard on the next frame (flying has just begun).
    take_keyboard: bool,
    /// Width over height of the view when last drawn.
    aspect: f32,
    /// The game's distance haze, by camera: off by default in the overview, which looks from farther away than the
    /// haze lets the game's cameras see.
    haze: [bool; 5],
    moving_sky: bool,
    /// Which overlays are shown, and whether they show through the track.
    show: [bool; 3],
    on_top: bool,
    wireframe: bool,
    gpu: Option<GpuView>,
    overlays: [Option<tr::GpuOverlay>; 3],
    render_needed: bool,
    errors: Errors,
    /// Which side panels are open; unset until the first frame shows how much room there is.
    panels: Option<Panels>,
    /// The view's width in the last frame.
    width: f32,
    playback: Playback,
    /// The cars' measures by environment, read with the first ghost.
    rigs: Option<Result<[CarRig; 3], String>>,
    garage: Garage,
    ghost_lines: [Option<tr::GpuOverlay>; 3],
    /// How the camera of [`Mode::Above`] has been turned by hand. That of [`Mode::Follow`] is in the session.
    above: Orbit,
    /// What of the session the last picture showed, and how often playing had begun by then.
    drawn: (u64, u64),
    went_behind: u64,
    /// The picture's id, to know whether it has the keyboard.
    view_id: Option<egui::Id>,
}

impl TracksView {
    fn new(cx: &SourceContext) -> Self {
        Self::with_source(
            Some(Rc::clone(&cx.rom)),
            Rc::clone(&cx.source),
            cx.render_state.as_ref().map(GpuView::new),
            cx.studio.clone(),
        )
    }

    fn with_source(
        rom: Option<Rc<RomSource>>,
        source: Rc<dyn DataSource>,
        gpu: Option<GpuView>,
        studio: Studio,
    ) -> Self {
        // Playing may have begun before this view was there.
        let went_behind = studio.read().stage.transport.went_behind;
        Self {
            rom,
            library: Library::new(Some(source)),
            state: DataState::NotRead,
            language: blocks::default_language(),
            names_for: None,
            names: Vec::new(),
            words: Words::new(&|_| None),
            stock_names: Vec::new(),
            texts_error: None,
            env: Environment::Stadium,
            own: Own::default(),
            selected: None,
            reveal: false,
            opened: None,
            open_error: None,
            options: PlaceOptions::default(),
            time_of_day: TimeOfDay::Day,
            converter: Converter::default(),
            shown: None,
            loading: None,
            mode: Mode::Overview,
            orbit: Orbit::default(),
            orbit_untouched: true,
            camera_chosen: false,
            aspect: 1.4,
            fly: Fly::from_camera(&Camera::default(), camera::DEFAULT_FLY_SPEED),
            take_keyboard: false,
            haze: [false, true, true, true, false],
            moving_sky: false,
            show: [true, false, false],
            on_top: true,
            wireframe: false,
            gpu,
            overlays: [None, None, None],
            render_needed: true,
            errors: Errors::default(),
            panels: None,
            width: 0.0,
            playback: Playback::new(studio),
            rigs: None,
            garage: Garage::default(),
            ghost_lines: [None, None, None],
            above: camera::above(),
            drawn: (0, 0),
            went_behind,
            view_id: None,
        }
    }

    /// Whether there is a device and it is lost: nothing can be uploaded or drawn any more.
    fn device_lost(&self) -> bool {
        self.gpu
            .as_ref()
            .is_some_and(|g| g.shared.health.device_lost().is_some())
    }

    /// Reads the library, the texts and every track's header (once).
    fn read_data(&mut self) {
        let Some(rom) = &self.rom else {
            self.state = DataState::Failed("No ROM is open.".into());
            return;
        };
        let data = rom
            .with_views(|rom, vfs| {
                let library = TrackLibrary::from_rom(rom, vfs).map_err(|e| e.to_string())?;
                let no_cull = NoCull::from_rom(rom)?;
                let entries = TrackSource::with_track_table()
                    .into_iter()
                    .map(|source| {
                        let name = source.name();
                        let header = core::resolve_script(vfs, &name)
                            .ok_or_else(|| format!("{name}: not in the game's files"))
                            .and_then(|path| {
                                let bytes = vfs.read_path(&path).map_err(|e| e.to_string())?;
                                let ev = core::evaluate_chunk(&path, &bytes)
                                    .map_err(|e| e.to_string())?;
                                let t = core::read_track_table(&ev, &path)
                                    .map_err(|e| e.to_string())?;
                                Ok(Header::new(&t))
                            });
                        Entry { source, header }
                    })
                    .collect();
                Ok::<_, String>((library, no_cull, entries))
            })
            .and_then(|r| r);
        self.state = match data {
            Ok((library, no_cull, entries)) => DataState::Ready(Box::new(Data {
                library,
                no_cull,
                texts: Texts::load(&|p: &str| self.library.read(p)),
                entries,
            })),
            Err(e) => DataState::Failed(format!("The tracks cannot be read: {e}")),
        };
    }

    /// Recomputes the names when the language or the open puzzle changed.
    fn refresh_names(&mut self) {
        if self.names_for == Some(self.language) {
            return;
        }
        let DataState::Ready(data) = &mut self.state else {
            return;
        };
        let library = &self.library;
        let read = |p: &str| library.read(p);
        let (table, err) = match &mut data.texts {
            Ok(t) => match t.table(self.language, &read) {
                Ok(t) => (Some(t), None),
                Err(e) => (None, Some(e)),
            },
            Err(e) => (None, Some(e.clone())),
        };
        let text = |key: &str| table.map(|t| tmds_core::strings::latin1(t.get(key.as_bytes())));
        self.names = data
            .entries
            .iter()
            .map(|e| scene::track_name(&e.source, &text))
            .collect();
        self.words = Words::new(&text);
        self.stock_names = match &self.opened {
            Some(o) => {
                let cat = data.library.catalog.env(o.track.table.environment);
                let stock = o.stock.iter().flatten().flatten().map(|s| s.id);
                let shop = o.own.iter().flat_map(|own| own.shop.iter().copied());
                stock
                    .chain(shop)
                    .map(|id| {
                        cat.pieces.get(&id).map_or_else(
                            || format!("block 0x{id:02x}"),
                            |p| blocks::piece_row(cat, p, table).title,
                        )
                    })
                    .collect()
            }
            None => Vec::new(),
        };
        self.texts_error = err;
        self.names_for = Some(self.language);
    }

    /// Opens a track at its own time of day.
    fn open(&mut self, source: TrackSource) {
        self.selected = Some(source);
        self.place(source, None);
    }

    /// Places a track and starts loading it. `keep`: the time of day to use (else the file's), for a change that
    /// stays on the same track.
    fn place(&mut self, source: TrackSource, keep: Option<TimeOfDay>) {
        let DataState::Ready(data) = &self.state else {
            return;
        };
        let Some(rom) = &self.rom else { return };
        let options = self.options;
        let built_in = || {
            rom.with_views(|_, vfs| {
                let track = data
                    .library
                    .load(vfs, &source, options)
                    .map_err(|e| e.to_string())?;
                let stock = (source.kind == TrackKind::Puzzle).then(|| {
                    let name = TrackSource {
                        kind: TrackKind::PuzzleLayout,
                        ..source
                    }
                    .name();
                    let path = core::resolve_script(vfs, &name)
                        .ok_or_else(|| format!("{name}: not in the game's files"))?;
                    let bytes = vfs.read_path(&path).map_err(|e| e.to_string())?;
                    let ev = core::evaluate_chunk(&path, &bytes).map_err(|e| e.to_string())?;
                    scene::puzzle_stock(&ev).map_err(|e| format!("{path}: {e}"))
                });
                Ok::<_, String>((track, stock, None))
            })
            .and_then(|r| r)
        };
        let loaded = match source.as_custom() {
            Some(from) => {
                let placed = self.own.place(&data.library, rom, from, keep, options);
                placed.map(|(track, own)| (track, None, Some(own)))
            }
            None => built_in(),
        };
        self.overlays = [None, None, None];
        self.errors.overlay = None;
        self.names_for = None;
        match loaded {
            Ok((track, stock, own)) => {
                self.env = track.table.environment;
                self.time_of_day = keep.unwrap_or(track.table.time_of_day);
                let bounds = scene::track_bounds(&track);
                let points = scene::track_points(&track);
                let (markers, labels) = scene::markers(&track);
                if keep.is_none() {
                    self.orbit = camera::overview(bounds, &points, self.aspect);
                    self.orbit_untouched = true;
                    let stays = match self.mode {
                        Mode::Overview | Mode::Fly => false,
                        Mode::Start => track.start.is_some(),
                        Mode::Follow | Mode::Above => {
                            source.kind == TrackKind::Race && source.as_custom().is_none()
                        }
                    };
                    if !stays {
                        self.mode = Mode::Overview;
                    }
                }
                self.opened = Some(Opened {
                    track: Arc::new(track),
                    bounds,
                    points,
                    labels,
                    markers,
                    stock,
                    own,
                });
                self.open_error = None;
                if keep.is_none() {
                    self.open_ghosts();
                }
                self.load_stage(keep.is_some());
            }
            Err(e) => {
                self.own.refuse(source, &e);
                self.opened = None;
                self.shown = None;
                self.loading = None;
                self.open_error = Some(e);
                self.open_ghosts();
            }
        }
        self.render_needed = true;
    }

    /// Chooses another time of day for the open track. The shown picture stays until the new one is complete, or for
    /// good when there is none.
    fn set_time_of_day(&mut self, t: TimeOfDay) {
        self.time_of_day = t;
        self.load_stage(true);
    }

    /// Starts loading the open track at the chosen time of day. `beside`: keep showing the current picture until
    /// the new one is complete; otherwise the old one is dropped now, except for the models the new one needs.
    fn load_stage(&mut self, beside: bool) {
        let (DataState::Ready(data), Some(o)) = (&self.state, &self.opened) else {
            return;
        };
        let env = o.track.table.environment;
        let scene = match data.library.scene(env, self.time_of_day) {
            Ok(s) => s,
            Err(e) => {
                self.open_error = Some(e.to_string());
                self.loading = None;
                if !beside {
                    self.shown = None;
                } else if let Some(s) = &self.shown {
                    // The buttons keep saying what is shown.
                    self.time_of_day = s.time_of_day;
                }
                self.render_needed = true;
                return;
            }
        };
        let stage = Stage::new(
            scene::plan(&o.track, &scene, &data.library.catalog.code, &data.no_cull),
            self.time_of_day,
        );
        self.open_error = None;
        self.start(stage, beside);
    }

    /// Starts loading a stage, with the models the current ones share with it.
    fn start(&mut self, mut stage: Stage, beside: bool) {
        self.errors.render = None;
        if let Some(gpu) = &mut self.gpu {
            gpu.retry_target();
        }
        for old in self.shown.iter().chain(&self.loading) {
            stage.reuse(old);
        }
        if !beside {
            self.shown = None;
        }
        self.loading = Some(stage);
        self.render_needed = true;
    }

    /// Converts and uploads the next models, for at most `budget` (at least one). Not at all on a lost device.
    fn step_loading(&mut self, budget: Duration) {
        if self.device_lost() {
            return;
        }
        let Some(stage) = &mut self.loading else {
            return;
        };
        let start = Instant::now();
        let library = &self.library;
        let read = |p: &str| library.read(p);
        let mut renderer = self.gpu.as_ref().map(|g| g.shared.renderer.borrow_mut());
        while let Some(spec) = stage.plan.specs.get(stage.next) {
            let slot = &mut stage.models[stage.next];
            stage.next += 1;
            if slot.is_some() {
                continue;
            }
            let mut loaded = Loaded {
                failed: false,
                gpu: None,
                started: None,
                bounds: None,
                problems: Vec::new(),
                stats: tr::ModelStats::default(),
            };
            match self.converter.convert(&stage.plan, spec, &read) {
                Ok(c) => {
                    loaded.bounds = c.bounds;
                    loaded.started = c.started;
                    loaded.problems = c.problems;
                    // Natively the GPU's own errors are known at once: a model whose buffers could not be made is left
                    // out, or it would spoil every frame. On the web `late_errors` does that when they arrive.
                    let up = tr::validate_model(&c.model)
                        .map_err(|e| e.to_string())
                        .and_then(|s| {
                            loaded.stats = s;
                            let Some(r) = &mut renderer else {
                                return Ok(None);
                            };
                            let m = r.upload(&c.model).map_err(|e| e.to_string())?;
                            m.work().error().map_or(Ok(Some(m)), Err)
                        });
                    match up {
                        Ok(m) => loaded.gpu = m,
                        Err(e) => {
                            loaded.failed = true;
                            loaded.problems.push(format!("{}: {e}", spec.path));
                        }
                    }
                }
                Err(e) => {
                    loaded.failed = true;
                    loaded.problems.push(e);
                }
            }
            *slot = Some(Rc::new(loaded));
            if start.elapsed() >= budget {
                break;
            }
        }
        drop(renderer);
        stage.measure();
        if stage.is_loaded() {
            self.shown = self.loading.take();
        }
        self.render_needed = true;
    }

    /// The picture to draw: the complete one, or the one being loaded when there is none.
    fn visible(&self) -> Option<&Stage> {
        self.shown.as_ref().or(self.loading.as_ref())
    }

    fn camera(&mut self) -> Camera {
        let car = self.playback.focus_position();
        if let (Mode::Above, Some(car)) = (self.mode, car) {
            return Orbit {
                target: car,
                ..self.above
            }
            .camera_for(self.aspect);
        }
        if let (Mode::Follow, Some(car), Some((view, fov))) =
            (self.mode, car, self.playback.chase())
        {
            return camera::follow(&view, fov, car, &self.playback.behind(), self.aspect);
        }
        let start = || {
            let s = self.opened.as_ref()?.track.start.as_ref()?;
            s.camera.as_ref().map(camera::start_camera)
        };
        match self.mode {
            Mode::Overview => self.orbit.camera(),
            Mode::Fly => self.fly.camera(),
            // Also until the ghost is there.
            Mode::Start | Mode::Follow | Mode::Above => {
                start().unwrap_or_else(|| self.orbit.camera())
            }
        }
    }

    /// Where the pieces' distances are measured from, for the draw order: the car waiting at the start in the game's
    /// camera (races measure from the car), the followed ghost, else the camera, as the game's track editor does.
    fn order_origin(&self, camera: &Camera) -> [f32; 3] {
        if self.mode.needs_ghost()
            && let Some(car) = self.playback.focus_position()
        {
            return car;
        }
        let start = self.opened.as_ref().and_then(|o| o.track.start.as_ref());
        match start {
            Some(s) if self.mode == Mode::Start => s.drop.point.map(|v| v as f32 / 4096.0),
            _ => camera.eye,
        }
    }

    /// Switches camera; flying starts from where the last camera was.
    fn set_mode(&mut self, mode: Mode) {
        if mode == Mode::Fly && self.mode != Mode::Fly {
            self.fly = Fly::from_camera(&self.camera(), self.fly.speed);
            self.take_keyboard = true;
        }
        self.mode = mode;
        self.render_needed = true;
    }

    // --- panels ---------------------------------------------------------------------------------------------

    /// The list; whether a track was clicked, be it the open one.
    fn list(&mut self, ui: &mut egui::Ui) -> bool {
        ui.horizontal_wrapped(|ui| {
            for e in Environment::ALL {
                let on = !self.own.listed && self.env == e;
                let name = egui::RichText::new(e.name()).strong();
                if ui.selectable_label(on, name).clicked() {
                    (self.env, self.own.listed) = (e, false);
                }
            }
            let name = egui::RichText::new("Your tracks").strong();
            ui.selectable_value(&mut self.own.listed, true, name)
                .on_hover_text("The tracks you built in the game, from your save file");
        });
        if self.own.listed {
            ui.separator();
            return self.own_list(ui);
        }
        ui.horizontal(|ui| {
            ui.label("Names in");
            egui::ComboBox::from_id_salt("tracks_language")
                .selected_text(self.language.label())
                .show_ui(ui, |ui| {
                    for l in Language::ALL {
                        ui.selectable_value(&mut self.language, l, l.label());
                    }
                });
        });
        self.refresh_names();
        if let Some(e) = &self.texts_error {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("The names cannot be read: {e}"),
            );
        }
        ui.separator();
        let DataState::Ready(data) = &self.state else {
            return false;
        };
        let mut clicked = None;
        egui::ScrollArea::vertical()
            .id_salt(("tracks_list", self.env.index()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut section = None;
                for (i, e) in data.entries.iter().enumerate() {
                    // A track whose file cannot be read stays listed under its folder's environment.
                    let env = e
                        .header
                        .as_ref()
                        .map_or(e.source.folder_environment, |h| Some(h.environment));
                    if env.is_some_and(|env| env != self.env) {
                        continue;
                    }
                    let here = (
                        e.source.kind,
                        e.source
                            .difficulty
                            .filter(|_| e.source.kind == TrackKind::Race),
                    );
                    if section != Some(here) {
                        section = Some(here);
                        ui.add_space(6.0);
                        ui.strong(match here {
                            (TrackKind::Race, Some(d)) => {
                                format!("Races: {}", self.words.difficulty(d))
                            }
                            (TrackKind::Platform, _) => "Platform tracks".into(),
                            (TrackKind::Puzzle, _) => "Puzzles".into(),
                            _ => "Track editor".into(),
                        });
                    }
                    let name = self.names.get(i).map_or("?", String::as_str);
                    let small = match &e.header {
                        Ok(h) => h.summary(e.source.kind),
                        Err(_) => "cannot be read".into(),
                    };
                    let row = list_row(ui, name, &small, None, self.selected == Some(e.source));
                    let row = match &e.header {
                        Ok(_) => row,
                        Err(err) => row.on_hover_text(err),
                    };
                    if self.reveal && self.selected == Some(e.source) {
                        row.scroll_to_me(Some(egui::Align::Center));
                        self.reveal = false;
                    }
                    if row.clicked() {
                        clicked = Some(e.source);
                    }
                }
            });
        if let Some(s) = clicked {
            self.open(s);
        }
        clicked.is_some()
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let has_start = self
            .opened
            .as_ref()
            .and_then(|o| o.track.start.as_ref())
            .is_some_and(|s| s.camera.is_some());
        let (mut mode, mut tod) = (self.mode, self.time_of_day);
        ui.horizontal_wrapped(|ui| {
            if let Some(p) = &mut self.panels
                && Panels::toggles_beside(self.width)
            {
                let [list, info] = PANELS;
                p.toggles(ui, list, info);
                ui.separator();
            }
            ui.label("Camera");
            let ghosts = self.playback.focus().is_some();
            let with_ghost = Mode::GHOST.into_iter().filter(|_| self.playback.has_race());
            for m in Mode::FREE.into_iter().chain(with_ghost) {
                let possible = match m {
                    Mode::Overview | Mode::Fly => true,
                    Mode::Start => has_start,
                    Mode::Follow | Mode::Above => ghosts || self.mode == m,
                };
                let button = egui::Button::selectable(mode == m, m.label());
                let r = ui.add_enabled(possible, button).on_hover_text(m.hover());
                if r.clicked() {
                    mode = m;
                    self.camera_chosen = true;
                }
            }
            if matches!(self.mode, Mode::Overview | Mode::Follow | Mode::Above)
                && ui.button("Reset view").clicked()
            {
                self.reset_view();
            }
            if self.mode == Mode::Fly {
                ui.separator();
                ui.label("Speed");
                ui.add(
                    egui::Slider::new(&mut self.fly.speed, camera::FLY_SPEEDS)
                        .logarithmic(true)
                        .show_value(false),
                );
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Time of day");
            for t in TimeOfDay::ALL {
                ui.selectable_value(&mut tod, t, self.words.time_of_day(t));
            }
            ui.separator();
            let before = self.show[MARKERS];
            ui.checkbox(&mut self.show[MARKERS], "Start, checkpoints, finish")
                .on_hover_text(MARKERS_HOVER);
            self.render_needed |= before != self.show[MARKERS];
        });
        if mode != self.mode {
            self.set_mode(mode);
        }
        if tod != self.time_of_day {
            self.set_time_of_day(tod);
        }
        ui.weak(self.mode.help());
    }

    /// Puts the current camera back to how it began, as the user asked.
    fn reset_view(&mut self) {
        self.camera_chosen = true;
        match self.mode {
            Mode::Follow => self
                .playback
                .studio
                .send(ghosts::set_behind(camera::behind())),
            Mode::Above => self.above = camera::above(),
            Mode::Overview | Mode::Fly | Mode::Start => self.reset_overview(),
        }
        self.render_needed = true;
    }

    fn reset_overview(&mut self) {
        if let Some(o) = &self.opened {
            self.orbit = camera::overview(o.bounds, &o.points, self.aspect);
            self.orbit_untouched = true;
        }
        self.render_needed = true;
    }

    /// Leaves out the models and lines that turned out not to fit, wherever they are used by now (on the web that is known a
    /// frame or so after their upload).
    fn late_errors(&mut self, ctx: &egui::Context) {
        let mut any = false;
        for stage in self.shown.iter_mut().chain(&mut self.loading) {
            any |= stage.drop_failed();
        }
        for (g, show) in self.overlays.iter_mut().zip(&mut self.show) {
            if let Some(e) = g.as_ref().and_then(|g| g.work().error()) {
                *g = None;
                *show = false;
                self.errors.overlay = Some(format!("These lines cannot be shown: {e}"));
                any = true;
            }
        }
        let lines = self.ghost_lines.iter().flatten();
        if let Some(e) = lines.into_iter().find_map(|g| g.work().error()) {
            self.fail_lines(&e);
            any = true;
        }
        any |= self.garage.drop_failed();
        if any {
            self.render_needed = true;
            // The number of missing models is above the picture.
            ctx.request_repaint();
        }
    }

    /// Uploads the overlays that are switched on and not uploaded yet.
    fn upload_overlays(&mut self) {
        let Some(o) = &self.opened else { return };
        let Some(gpu) = &self.gpu else { return };
        for slot in [MARKERS, GRID, COLLISION] {
            if !self.show[slot] || self.overlays[slot].is_some() {
                continue;
            }
            let built = match slot {
                MARKERS => Ok(o.markers.clone()),
                GRID => Ok(scene::grid_overlay(&o.track)),
                _ => scene::collision_overlay(&o.track, &|p| self.library.read(p)),
            };
            let uploaded = built.and_then(|lines| {
                let mut r = gpu.shared.renderer.borrow_mut();
                r.upload_overlay(&lines).map_err(|e| e.to_string())
            });
            match uploaded {
                Ok(g) => self.overlays[slot] = Some(g),
                Err(e) => {
                    // Switched off, so it is not tried again every frame.
                    self.show[slot] = false;
                    self.errors.overlay = Some(format!("These lines cannot be shown: {e}"));
                }
            }
            self.render_needed = true;
        }
    }

    /// Mouse and keyboard for the current camera.
    fn handle_input(&mut self, ui: &mut egui::Ui, response: &egui::Response) {
        let pointer = Pointer::read(ui, response);
        let Pointer {
            drag,
            turning,
            panning,
            scroll,
        } = pointer;
        if self.mode == Mode::Start && turning {
            self.set_mode(Mode::Fly);
        }
        match self.mode {
            Mode::Overview => {
                let keys = self.orbit.apply_keys(ui, response);
                // Slower than the model viewer's: a track is looked at from farther away.
                let moved = self.orbit.apply(&pointer, 0.5, response.rect.height());
                if moved || keys.turned || keys.zoomed {
                    camera::keep_above_ground(&mut self.orbit);
                    self.orbit_untouched = false;
                    self.render_needed = true;
                }
                if response.double_clicked() {
                    self.reset_view();
                }
            }
            Mode::Fly => {
                // The arrow keys move the camera only while the view has the keyboard, else they move egui's focus.
                if response.is_pointer_button_down_on() || std::mem::take(&mut self.take_keyboard) {
                    response.request_focus();
                }
                let arrows = egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                };
                ui.memory_mut(|m| m.set_focus_lock_filter(response.id, arrows));
                let focused = response.has_focus();
                if turning || panning {
                    self.fly.look(drag.x, drag.y);
                    self.render_needed = true;
                }
                if scroll != 0.0 {
                    self.fly.change_speed(scroll);
                }
                if ui.ctx().text_edit_focused() {
                    return;
                }
                let (dir, fast, dt) = ui.input(|i| {
                    use egui::Key;
                    let down = |key, arrow: Option<Key>| {
                        i.key_down(key) || focused && arrow.is_some_and(|a| i.key_down(a))
                    };
                    let axis = |plus, minus| f32::from(i8::from(plus) - i8::from(minus));
                    (
                        [
                            axis(
                                down(Key::D, Some(Key::ArrowRight)),
                                down(Key::A, Some(Key::ArrowLeft)),
                            ),
                            axis(down(Key::E, None), down(Key::Q, None)),
                            axis(
                                down(Key::W, Some(Key::ArrowUp)),
                                down(Key::S, Some(Key::ArrowDown)),
                            ),
                        ],
                        i.modifiers.shift,
                        i.stable_dt,
                    )
                });
                if dir != [0.0; 3] {
                    self.fly.step(dir, fast, dt);
                    self.render_needed = true;
                    ui.ctx().request_repaint();
                }
            }
            Mode::Start => {}
            Mode::Follow => {
                let now = self.playback.behind();
                Widgets::new(ui, &self.playback.studio).turn(response, now, ghosts::set_behind);
                if response.double_clicked() {
                    self.reset_view();
                }
            }
            Mode::Above => {
                let o = &mut self.above;
                let keys = o.apply_keys(ui, response);
                // Any button turns: the camera stays with its car.
                let round = Pointer {
                    turning: turning || panning,
                    panning: false,
                    ..pointer
                };
                if o.apply(&round, 0.7, 1.0) || keys.turned || keys.zoomed {
                    self.render_needed = true;
                }
                camera::limit_above(&mut self.above);
                if response.double_clicked() {
                    self.reset_view();
                }
            }
        }
    }

    fn viewport(&mut self, ui: &mut egui::Ui) {
        let size = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (view, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        // The start camera's picture has the DS screen's shape; drawing, labels and mouse all use its rectangle.
        let rect = if self.mode == Mode::Start {
            ui.painter().rect_filled(view, 0.0, egui::Color32::BLACK);
            camera::race_frame(view)
        } else {
            view
        };
        let response = ui.interact(
            rect,
            ui.scope_id().with("tracks_view"),
            egui::Sense::click_and_drag(),
        );
        self.view_id = Some(response.id);
        let aspect = view.width() / view.height();
        if (aspect - self.aspect).abs() > 0.01 {
            self.aspect = aspect;
            if self.orbit_untouched {
                self.reset_overview();
            }
        }
        self.handle_input(ui, &response);
        widgets::before_the_picture(ui, &self.playback.studio);
        self.follow_the_session();
        if self.moving_sky && !self.gpu.as_ref().is_some_and(GpuView::is_stuck) {
            let dt = ui.input(|i| i.stable_dt);
            let stage = self.shown.as_mut().or(self.loading.as_mut());
            if let Some(s) = stage.filter(|s| s.plan.sky_spin != 0) {
                self.render_needed |= s.turn_sky(dt);
                ui.ctx().request_repaint();
            }
        }
        // A drag may have turned the start camera into a flying one: its picture fills the view.
        let rect = if self.mode == Mode::Start { rect } else { view };
        let camera = self.camera();
        let cars = self.ghost_cars();
        self.draw(ui, rect, &camera, &cars);
        self.tell_picture();
        let mut taken = Vec::new();
        if self.show[MARKERS]
            && let Some(o) = &self.opened
        {
            taken = draw_labels(ui, rect, &camera, &o.labels);
        }
        self.ghost_names(ui, rect, &camera, &cars, &mut taken);
        if self.mode == Mode::Overview || self.mode.needs_ghost() {
            focus_ring(ui, rect, &response);
        }
        if let Some(l) = &self.loading {
            ui.painter().text(
                rect.left_bottom() + egui::vec2(10.0, -10.0),
                egui::Align2::LEFT_BOTTOM,
                format!("Building the track… {} of {}", l.next, l.plan.specs.len()),
                egui::TextStyle::Body.resolve(ui.style()),
                egui::Color32::WHITE,
            );
        }
    }

    /// What the session has come to since the last picture. The first Play from the view of the whole track, in which a track opens,
    /// goes behind the car: from up there it is a dot. Not once the user has chosen a camera or turned this one.
    fn follow_the_session(&mut self) {
        let (key, went_behind) = {
            let s = self.playback.state();
            (s.picture_key(), s.stage.transport.went_behind)
        };
        let chosen = self.camera_chosen || !self.orbit_untouched;
        if went_behind != self.went_behind && self.mode == Mode::Overview && !chosen {
            self.set_mode(Mode::Follow);
        }
        self.went_behind = went_behind;
        self.render_needed |= key != self.drawn;
        self.drawn = key;
    }

    /// Whether the race can be seen, for its clock.
    fn tell_picture(&self) {
        let stuck = self.gpu.as_ref().is_some_and(GpuView::is_stuck);
        // First what does not get better by waiting: nothing is loaded on a lost device.
        let picture = if stuck || self.device_lost() {
            Picture::Unable
        } else if self.loading.is_some() {
            Picture::Loading
        } else {
            Picture::Shown
        };
        self.playback.studio.tell_picture(picture);
    }

    /// Renders when needed and shows the picture.
    fn draw(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        camera: &Camera,
        cars: &[Option<Placed>; 3],
    ) {
        ui.painter()
            .rect_filled(rect, 0.0, egui::Color32::from_rgb(16, 16, 20));
        if self.gpu.is_none() {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "No graphics device: the track cannot be drawn.",
                egui::TextStyle::Body.resolve(ui.style()),
                ui.visuals().error_fg_color,
            );
            return;
        }
        if self.device_lost() {
            // The status bar says what happened.
            return;
        }
        self.upload_overlays();
        let Some(gpu) = &mut self.gpu else { return };
        let ppp = ui.ctx().pixels_per_point();
        let max_side = MAX_VIEW_SIDE.min(gpu.shared.rs.device.limits().max_texture_dimension_2d);
        self.render_needed |= gpu.prepare(target_size(rect.size(), ppp, max_side), ui.ctx());
        self.late_errors(ui.ctx());
        let origin = self.order_origin(camera);
        let Some(gpu) = &self.gpu else { return };
        let Some(stage) = self.shown.as_mut().or(self.loading.as_mut()) else {
            // No track: not the last one's picture either.
            return;
        };
        let mut renderer = gpu.shared.renderer.borrow_mut();
        if self.render_needed
            && let Some(target) = &gpu.target
        {
            // Close to the road, as the game's cameras; only the start camera also clears as the game does.
            let game = matches!(self.mode, Mode::Start | Mode::Follow);
            stage.set_order(origin, game);
            stage.started = self.playback.has_started();
            let fit = camera::fit(camera.eye, stage.world, stage.sky_radius, game);
            let s = frame_scene(
                stage,
                *camera,
                fit,
                self.mode == Mode::Start,
                self.haze[self.mode as usize],
                self.wireframe,
            );
            let draws: Vec<OverlayDraw<'_>> = self
                .overlays
                .iter()
                .zip(self.show)
                .filter_map(|(g, on)| g.as_ref().filter(|_| on))
                .map(|g| OverlayDraw {
                    depth_test: !self.on_top,
                    ..OverlayDraw::new(g)
                })
                .chain(
                    self.playback
                        .shown()
                        .iter()
                        .filter(|_| self.playback.lines)
                        .filter_map(|(m, _)| self.ghost_lines[m.index()].as_ref())
                        // Close by, a line that shows through everything would only confuse.
                        .map(|g| OverlayDraw {
                            depth_test: !self.on_top || self.mode == Mode::Follow,
                            ..OverlayDraw::new(g)
                        }),
                )
                .collect();
            let ghosts = self.garage.draws(
                self.playback.env(),
                stage.plan.config,
                self.playback.detailed,
                cars.iter().flatten(),
            );
            let instances = stage.instances(camera, fit.sky, ghosts);
            let drawn = renderer.render_scene(target, &instances, &s, &draws);
            self.errors.render = drawn
                .err()
                .map(|e| format!("The track cannot be drawn: {e}"));
            self.render_needed = false;
        }
        renderer.poll_errors(&repaint_waker(ui.ctx()));
        drop(renderer);
        gpu.paint(
            ui,
            rect,
            &[
                &self.errors.overlay,
                &self.errors.lines,
                &self.errors.render,
                &self.ghost_problem(),
            ],
        );
    }

    fn info(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("tracks_info")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.about(ui);
                self.ghost_info(ui);
                ui.add_space(8.0);
                self.more_options(ui);
                if let (Some(o), Some(stage)) = (&self.opened, self.visible()) {
                    egui::CollapsingHeader::new("Technical details")
                        .id_salt("tracks_technical")
                        .show(ui, |ui| {
                            technical(ui, o, stage);
                            self.ghost_technical(ui);
                        });
                }
            });
    }

    /// The track in plain words.
    fn about(&self, ui: &mut egui::Ui) {
        let (DataState::Ready(data), Some(o)) = (&self.state, &self.opened) else {
            return self.own_refused(ui);
        };
        if let Some(own) = &o.own {
            return self.own_about(ui, o, own);
        }
        let t = &o.track;
        let kind = t.source.kind;
        let name = data
            .entries
            .iter()
            .position(|e| e.source == t.source)
            .and_then(|i| self.names.get(i))
            .map_or("Track", String::as_str);
        ui.heading(name);
        ui.label(scene::kind_hint(kind));
        ui.add_space(4.0);
        egui::Grid::new("tracks_about")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                let mut row = |k: &str, v: String| {
                    ui.label(k);
                    ui.add(egui::Label::new(v).wrap());
                    ui.end_row();
                };
                row(
                    "Type",
                    match t.source.difficulty {
                        Some(d) => {
                            format!("{}, {}", scene::kind_label(kind), self.words.difficulty(d))
                        }
                        None => scene::kind_label(kind).to_owned(),
                    },
                );
                row("Environment", t.table.environment.name().to_owned());
                row(
                    "Time of day",
                    self.words.time_of_day(self.time_of_day).to_owned(),
                );
                let hint = scene::time_of_day_hint(kind);
                ui.label("Set in the file").on_hover_text(hint);
                ui.label(self.words.time_of_day(t.table.time_of_day))
                    .on_hover_text(hint);
                ui.end_row();
                let mut row = |k: &str, v: String| {
                    ui.label(k);
                    ui.add(egui::Label::new(v).wrap());
                    ui.end_row();
                };
                if matches!(kind, TrackKind::Race) {
                    row("Laps", t.table.lap_count.to_string());
                }
                row("Checkpoints", t.placement.checkpoints.len().to_string());
                row("Blocks", t.placement.pieces.len().to_string());
            });
        if let Some((how, goals)) = scene::goals(&t.medals) {
            own::medal_grid(ui, &goals);
            ui.weak(how);
        }
        match &o.stock {
            Some(Ok(stock)) => {
                ui.add_space(6.0);
                ui.strong("Blocks you get to build with");
                for (s, name) in stock.iter().zip(&self.stock_names) {
                    ui.label(format!("{} × {name}", s.count));
                }
                if stock.is_empty() {
                    ui.weak("None.");
                }
            }
            Some(Err(e)) => {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("The puzzle's blocks cannot be read: {e}"),
                );
            }
            None => {}
        }
        let notes = scene::curiosities(t);
        if !notes.is_empty() {
            ui.add_space(6.0);
            ui.strong("Good to know");
            for n in notes {
                ui.label(n);
            }
        }
    }

    fn more_options(&mut self, ui: &mut egui::Ui) {
        let before = (self.haze, self.show, self.on_top, self.wireframe);
        let mut options = self.options;
        let has_balloon = self.opened.as_ref().is_some_and(|o| {
            o.track.placement.pieces.iter().any(|p| {
                let m = p.model.to_ascii_lowercase();
                p.raised && (m.contains("/balloon") || m.contains("/zeppelin"))
            })
        });
        let turns = self.visible().is_some_and(|s| s.plan.sky_spin != 0);
        egui::CollapsingHeader::new("More options")
            .id_salt("tracks_options")
            .show(ui, |ui| {
                ui.checkbox(&mut self.haze[self.mode as usize], "Distance haze")
                    .on_hover_text(
                        "The game fades things that are far away. It is off in the overview, where everything is \
                         far away.",
                    );
                ui.add_enabled_ui(turns, |ui| {
                    ui.checkbox(&mut self.moving_sky, "Moving clouds")
                        .on_disabled_hover_text("The sky only moves during the day.");
                });
                ui.checkbox(&mut self.show[GRID], "Building grid")
                    .on_hover_text(
                        "The boxes each block fills on the track editor's grid. Boxes used by more than one \
                         block are red.",
                    );
                ui.checkbox(&mut self.show[COLLISION], "Collision shapes")
                    .on_hover_text(
                        "The invisible, simpler shapes the car really drives on and bumps into. Colours show the \
                         surface (road, grass, sand, ...).",
                    );
                ui.checkbox(&mut self.on_top, "Show lines through the track");
                ui.checkbox(&mut self.wireframe, "Outline every polygon");
                self.ghost_options(ui);
                if has_balloon {
                    ui.horizontal(|ui| {
                        ui.label("Balloon picture");
                        for v in 0..3u8 {
                            ui.selectable_value(
                                &mut options.balloon_variant,
                                v,
                                (v + 1).to_string(),
                            );
                        }
                    })
                    .response
                    .on_hover_text(
                        "Balloons and airships come with three pictures; in campaign and platform races the game \
                         picks one at random.",
                    );
                }
            });
        if before != (self.haze, self.show, self.on_top, self.wireframe) {
            self.errors.overlay = None;
            self.render_needed = true;
        }
        if options != self.options {
            self.options = options;
            if let Some(s) = self.selected {
                self.place(s, Some(self.time_of_day));
            }
        }
    }
}

/// The hover of the checkbox that shows the start, the checkpoints and the finish.
const MARKERS_HOVER: &str = "Lines you can't see in the game. Drive through a checkpoint's line to reach that \
    checkpoint. The finish line only counts once you have passed every checkpoint. The numbers are the order of the \
    checkpoints in the track's file, not the order you drive them in.";

/// Says that some of a track's models are missing from the picture.
fn missing_models(n: usize) -> String {
    let (models, are) = if n == 1 {
        ("model", "is")
    } else {
        ("models", "are")
    };
    format!(
        "{n} {models} of this track could not be shown and {are} missing here. Technical details say why."
    )
}

/// A list row: the name, and a small line below it. `mark`: what is special about it, in its own colour.
fn list_row(
    ui: &mut egui::Ui,
    name: &str,
    small: &str,
    mark: Option<(&str, egui::Color32)>,
    selected: bool,
) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    let body = egui::TextStyle::Body.resolve(ui.style());
    let below = egui::FontId::new(body.size * 0.85, body.family.clone());
    let format = |font_id, color| egui::TextFormat {
        font_id,
        color,
        ..Default::default()
    };
    job.append(name, 0.0, format(body, ui.visuals().strong_text_color()));
    let dim = if selected {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    job.append(&format!("\n{small}"), 0.0, format(below.clone(), dim));
    if let Some((text, color)) = mark {
        let color = if selected { dim } else { color };
        job.append(&format!(" · {text}"), 0.0, format(below, color));
    }
    // Justified, so the whole width is clickable, with the text at the left.
    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
        ui.add(egui::Button::selectable(selected, job))
    })
    .inner
}

/// Where a world point is in the view, `None` behind the camera or outside the view.
fn project(rect: egui::Rect, c: &Camera, p: [f32; 3]) -> Option<egui::Pos2> {
    let view = math::look_at(c.eye, c.target, c.up);
    let aspect = rect.width() / rect.height().max(1.0);
    // Only x, y and w are used, so any clip planes do.
    let proj = math::perspective(c.fov_y, aspect, 1.0, 2.0);
    let q = math::transform_point(p, &math::mul4(&view, &proj));
    if q[3] <= 0.1 || !q.iter().all(|v| v.is_finite()) {
        return None;
    }
    let at = egui::pos2(
        rect.left() + (q[0] / q[3] + 1.0) * 0.5 * rect.width(),
        rect.top() + (1.0 - q[1] / q[3]) * 0.5 * rect.height(),
    );
    rect.contains(at).then_some(at)
}

/// Where a label that belongs at `want` covers none of `taken`: there, else just above what is in its way, else just below.
/// `None` when that is outside the view.
fn free_place(want: egui::Rect, taken: &[egui::Rect], view: egui::Rect) -> Option<egui::Rect> {
    const GAP: f32 = 2.0;
    let in_the_way = |r: egui::Rect| taken.iter().find(|t| t.shrink(0.01).intersects(r)).copied();
    if in_the_way(want).is_none() {
        return Some(want);
    }
    [true, false].into_iter().find_map(|up| {
        let mut r = want;
        // Every step passes one of them for good.
        while let Some(t) = in_the_way(r) {
            let by = if up {
                t.top() - GAP - r.bottom()
            } else {
                t.bottom() + GAP - r.top()
            };
            r = r.translate(egui::vec2(0.0, by));
        }
        view.contains_rect(r).then_some(r)
    })
}

/// A text on a dark ground at a place in the view, or beside it where `taken` leaves room. The place it takes; `None` when
/// there is no room for it.
fn draw_label(
    ui: &egui::Ui,
    rect: egui::Rect,
    at: egui::Pos2,
    text: &str,
    [r, g, b]: [u8; 3],
    taken: &[egui::Rect],
) -> Option<egui::Rect> {
    let painter = ui.painter().with_clip_rect(rect);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let color = egui::Color32::from_rgb(r, g, b);
    let text = painter.layout_no_wrap(text.to_owned(), font, color);
    let bg = egui::Rect::from_center_size(at, text.size() + egui::vec2(10.0, 4.0));
    let bg = free_place(bg, taken, rect)?;
    painter.rect_filled(bg, 5.0, egui::Color32::from_black_alpha(190));
    let place = egui::Align2::CENTER_CENTER.anchor_size(bg.center(), text.size());
    painter.galley(place.min, text, color);
    Some(bg)
}

/// The track's own labels, each where it belongs. The places they take.
fn draw_labels(
    ui: &egui::Ui,
    rect: egui::Rect,
    camera: &Camera,
    labels: &[Label],
) -> Vec<egui::Rect> {
    let place = |l: &Label| {
        let at = project(rect, camera, l.at)?;
        let [r, g, b, _] = l.color;
        draw_label(ui, rect, at, &l.text, [r, g, b], &[])
    };
    labels.iter().filter_map(place).collect()
}

fn point(p: [i32; 3]) -> String {
    let v = p.map(|v| f64::from(v) / 4096.0);
    format!("({:.3}, {:.3}, {:.3})", v[0], v[1], v[2])
}

/// The collapsed section for people who know the files.
fn technical(ui: &mut egui::Ui, o: &Opened, stage: &Stage) {
    let t = &o.track;
    let loaded = || stage.models.iter().flatten();
    egui::Grid::new("tracks_technical_grid")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            let mut row = |k: &str, v: String| {
                ui.label(k);
                ui.add(egui::Label::new(v).selectable(true).wrap());
                ui.end_row();
            };
            if let Some(own) = &o.own {
                own::technical_rows(own, t.source.number, &mut row);
            } else {
                row("Name in the files", t.source.name());
                row("File", t.path.clone());
                row(
                    "Author time",
                    t.table.author_time.map_or_else(
                        || "not in the file".into(),
                        |a| format!("{} (raw {a})", scene::time_text(a)),
                    ),
                );
            }
            row(
                "Colours",
                format!(
                    "Scripts/config/tracks, {}",
                    core::preset_key(t.table.environment, stage.time_of_day)
                ),
            );
            row(
                "Models",
                format!(
                    "{} different, {} drawn, {} triangles",
                    stage.plan.specs.len(),
                    stage.plan.draws.len(),
                    stage
                        .plan
                        .draws
                        .iter()
                        .filter_map(|d| stage.models[d.spec].as_ref())
                        .map(|m| m.stats.triangles)
                        .sum::<usize>()
                ),
            );
            let pillars: usize = t.placement.pieces.iter().map(|p| p.pillars.len()).sum();
            row("Pillar parts", pillars.to_string());
            if let Some((lo, hi)) = t.placement.bounds() {
                row(
                    "Grid cells used",
                    format!(
                        "x {}–{}, y {}–{}, z {}–{}",
                        lo[0], hi[0], lo[1], hi[1], lo[2], hi[2]
                    ),
                );
            }
            row(
                "Highest _dup variant",
                t.placement.max_dup_index().to_string(),
            );
            if let Some(s) = &t.start {
                row("Start point", point(s.drop.point));
                row("Before the drop", point(s.point.point));
                row(
                    "Dropped onto",
                    match s.drop.hit.map(|h| h.surface) {
                        Some(DropSurface::Ground) => "the ground plane".into(),
                        Some(DropSurface::Mesh { body, triangle }) => format!(
                            "{}, triangle {triangle}",
                            s.bodies.get(body).map_or("?", |b| b.hzc_path.as_str())
                        ),
                        None => "nothing".into(),
                    },
                );
            }
            for tr in &t.placement.triggers {
                row(
                    &format!("Trigger {}", tr.name),
                    format!("block {}, centre {}", tr.piece, point(tr.matrix.m[3])),
                );
            }
        });
    ui.weak(
        "Checkpoint numbers follow the order of the blocks in the file, not the order you drive them in; the \
         game's own names count from 0.",
    );
    let problems: Vec<&String> = loaded().flat_map(|m| &m.problems).collect();
    for p in problems.iter().take(MAX_SHOWN_PROBLEMS) {
        ui.colored_label(ui.visuals().warn_fg_color, p.as_str());
    }
    if problems.len() > MAX_SHOWN_PROBLEMS {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("… and {} more", problems.len() - MAX_SHOWN_PROBLEMS),
        );
    }
}

impl SourceView for TracksView {
    fn title(&self) -> &str {
        "Tracks"
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn select(&mut self, name: &str) -> Result<(), String> {
        if matches!(self.state, DataState::NotRead | DataState::Reading) {
            self.read_data();
        }
        if let DataState::Failed(e) = &self.state {
            return Err(e.clone());
        }
        if let Some(slot) = own::selected_slot(name) {
            let (save, slot) = slot?;
            return self.select_slot(save.as_deref(), slot);
        }
        let source = TrackSource::parse(name).ok_or_else(|| {
            format!("no such track (e.g. {FIRST_TRACK}, or save/3 for one of your own)")
        })?;
        // A puzzle's layout is part of its puzzle.
        let source = TrackSource {
            kind: match source.kind {
                TrackKind::PuzzleLayout => TrackKind::Puzzle,
                k => k,
            },
            ..source
        };
        self.own.leave();
        self.open(source);
        self.reveal = true;
        self.open_error.clone().map_or(Ok(()), Err)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn ghosts(&mut self, medals: Option<&str>, seconds: Option<f64>) -> Result<(), String> {
        self.show_ghosts(medals, seconds)
    }

    fn set_saves(&mut self, saves: &[OpenSave], arrived: Option<u32>) -> bool {
        self.replace_saves(saves, arrived);
        true
    }

    fn save_request(&mut self) -> Option<SaveRequest> {
        self.own.request.take()
    }

    fn hide(&mut self) {
        if let Some(g) = &mut self.gpu {
            g.release();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        if matches!(self.state, DataState::NotRead) {
            // Show a message this frame; read on the next.
            self.state = DataState::Reading;
            ui.centered_and_justified(|ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading the tracks…");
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
        self.prepare_own(ui.available_width());
        if self.selected.is_none()
            && let Some(first) = TrackSource::parse(FIRST_TRACK)
        {
            self.open(first);
        }
        let panels = Panels::begin(&mut self.panels, &mut self.width, ui, PANELS);
        let covers = panels.covers(self.width);
        if panels.list && covers {
            if self.list(ui) {
                // It was the list's turn; now the track's, also of one that is open already.
                self.panels = Some(Panels::for_width(self.width));
                ui.ctx().request_repaint();
            }
        } else if panels.list {
            egui::Panel::left("tracks_list")
                .resizable(true)
                .default_size(220.0)
                .show(ui, |ui| self.list(ui));
        }
        // For the other panels: the list may be closed, or have opened another track.
        self.refresh_names();
        // The list may have opened another track: load after it, so its first models show in this frame.
        self.step_loading(LOAD_BUDGET);
        if self.loading.is_some() && !self.device_lost() {
            ui.ctx().request_repaint();
        }
        if covers {
            // The race waits meanwhile, as it does behind another view.
            self.step_ghosts(ui.ctx());
            if panels.info {
                self.info(ui);
            }
            return;
        }
        self.ghost_frame(ui);
        if panels.info {
            egui::Panel::right("tracks_info")
                .resizable(true)
                .default_size(300.0)
                .show(ui, |ui| self.info(ui));
        }
        egui::Panel::top("tracks_controls").show(ui, |ui| self.controls(ui));
        if let Some(e) = &self.open_error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("This track cannot be shown: {e}"),
            );
        }
        let failed = self.visible().map_or(0, Stage::failed);
        if failed > 0 {
            ui.colored_label(ui.visuals().warn_fg_color, missing_models(failed));
        }
        self.viewport(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::scene::Use;
    use super::*;

    #[test]
    fn labels_project_where_the_camera_looks() {
        let rect = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(400.0, 200.0));
        let c = Camera {
            eye: [0.0, 0.0, 10.0],
            target: [0.0; 3],
            ..Camera::default()
        };
        let mid = project(rect, &c, [0.0; 3]).expect("in view");
        assert!((mid - rect.center()).length() < 0.01, "{mid:?}");
        // Up in the world is up on the screen, +x is right.
        let p = project(rect, &c, [1.0, 1.0, 0.0]).expect("in view");
        assert!(p.x > mid.x && p.y < mid.y);
        assert_eq!(project(rect, &c, [0.0, 0.0, 20.0]), None, "behind");
        assert_eq!(project(rect, &c, [100.0, 0.0, 0.0]), None, "outside");
    }

    #[test]
    fn labels_make_room_for_each_other() {
        let view = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0));
        let label =
            |x: f32, y: f32| egui::Rect::from_center_size(egui::pos2(x, y), egui::vec2(60.0, 20.0));
        let want = label(100.0, 100.0);
        assert_eq!(free_place(want, &[], view), Some(want));
        assert_eq!(free_place(want, &[label(200.0, 100.0)], view), Some(want));
        // One in the way, then another one above that: over both, still in the same column.
        let mut taken = vec![label(110.0, 105.0)];
        let first = free_place(want, &taken, view).expect("room");
        assert_eq!((first.center().x, first.bottom()), (100.0, 93.0));
        taken.push(first);
        let second = free_place(want, &taken, view).expect("room");
        assert_eq!(second.bottom(), first.top() - 2.0);
        assert!(taken.iter().all(|t| !t.intersects(second)));
        // At the upper edge it goes below; with no room at all it is left out.
        let top = free_place(label(100.0, 12.0), &[label(100.0, 14.0)], view).expect("room");
        assert_eq!(top.top(), 26.0);
        assert_eq!(free_place(want, &[view], view), None);
    }

    #[test]
    fn the_sky_steps_as_in_tmds_core() {
        let preset = core::ScenePreset {
            sky_spin_speed: 3,
            ..Default::default()
        };
        let sky = core::Scene::new(Environment::Stadium, TimeOfDay::Day, preset)
            .expect("a scene")
            .sky;
        let full = tr::track::SKY_FULL_TURN;
        for a in [0, 1, full - 4, full - 3, full - 1, full, -5] {
            assert_eq!(
                tr::track::advance_sky_angle(a, sky.spin_per_frame),
                sky.next_angle(a),
                "{a}"
            );
        }
    }

    #[test]
    fn the_sky_turns_at_sixty_frames_per_second() {
        let plan = Plan {
            specs: Vec::new(),
            draws: Vec::new(),
            pieces: Vec::new(),
            config: Default::default(),
            ground_color: tr::Rgb5::WHITE,
            sky_angle: 100,
            sky_spin: 2,
        };
        let mut s = Stage::new(plan.clone(), TimeOfDay::Day);
        // 120 pictures a second: the sky moves on every second one.
        assert!(!s.turn_sky(1.0 / 120.0));
        assert!(s.turn_sky(1.0 / 120.0));
        assert_eq!(s.sky_angle, 102);
        let mut still = Stage::new(
            Plan {
                sky_spin: 0,
                ..plan
            },
            TimeOfDay::Set,
        );
        assert!(!still.turn_sky(1.0));
    }

    #[test]
    fn stages_share_models_only_with_equal_colours() {
        let spec = |p: &str| scene::Spec {
            path: p.into(),
            usage: Use::Model,
        };
        let plan = |names: &[&str], fog: u8| Plan {
            specs: names.iter().map(|n| spec(n)).collect(),
            draws: Vec::new(),
            pieces: Vec::new(),
            config: tr::presets::RaceConfig {
                fog_color: tr::Rgb5::gray(fog),
                ..Default::default()
            },
            ground_color: tr::Rgb5::WHITE,
            sky_angle: 0,
            sky_spin: 0,
        };
        let mut old = Stage::new(plan(&["a", "b"], 20), TimeOfDay::Day);
        let loaded = |failed| {
            Some(Rc::new(Loaded {
                failed,
                gpu: None,
                started: None,
                bounds: None,
                problems: Vec::new(),
                stats: tr::ModelStats::default(),
            }))
        };
        old.models[1] = loaded(false);
        let mut same = Stage::new(plan(&["b", "a", "c"], 20), TimeOfDay::Day);
        same.reuse(&old);
        let have: Vec<bool> = same.models.iter().map(Option::is_some).collect();
        assert_eq!(have, [true, false, false], "only b was loaded");
        let mut other = Stage::new(plan(&["b"], 21), TimeOfDay::Set);
        other.reuse(&old);
        assert!(other.models[0].is_none(), "other colours, other materials");

        // From two stages, as when a track is changed while it loads: the second, which has nothing, takes nothing
        // away.
        let empty = Stage::new(plan(&["a", "b"], 20), TimeOfDay::Day);
        let mut both = Stage::new(plan(&["b"], 20), TimeOfDay::Day);
        both.reuse(&old);
        both.reuse(&empty);
        assert!(both.models[0].is_some());
        // A failed model is tried again, not kept.
        let mut broken = Stage::new(plan(&["a", "b"], 20), TimeOfDay::Day);
        broken.models = vec![loaded(true), loaded(false)];
        assert_eq!(broken.failed(), 1);
        let mut again = Stage::new(plan(&["a", "b"], 20), TimeOfDay::Day);
        again.reuse(&broken);
        let have: Vec<bool> = again.models.iter().map(Option::is_some).collect();
        assert_eq!(have, [false, true]);
    }

    #[test]
    fn missing_models_are_counted_in_words() {
        assert!(missing_models(1).starts_with("1 model of this track could not be shown and is"));
        assert!(missing_models(3).starts_with("3 models of this track could not be shown and are"));
    }
}
