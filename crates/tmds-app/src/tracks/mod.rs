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
//! frame is rendered only when something changed. The view model (no GPU) is in [`scene`], the cameras in [`camera`], what is drawn and
//! how in [`picture`], and its place in the window in [`screen`].

#[cfg(any(target_arch = "wasm32", test))]
mod back;
mod build;
pub mod by_touch;
pub mod camera;
mod camera_menu;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod camera_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod car_effects_tests;
mod crowd;
mod crowd_rows;
pub use crowd_rows::grouped;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod draw_log;
pub(crate) mod drive;
mod drive_hint;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) mod drive_tests;
mod editor;
mod fade;
mod fewer;
pub mod film;
mod film_card;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod film_making_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod film_tests;
mod finish_line;
#[cfg(test)]
pub use finish_line::what_became_of_it;
mod fit;
mod foreground;
mod from_above;
mod garage;
mod ghost_bar;
pub mod ghost_lines;
mod ghost_list;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod ghost_list_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod ghost_tests;
mod ghost_ui;
mod ghosts;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod glass_tests;
mod held_lines;
mod held_over;
mod held_strands;
mod hills;
mod in_place;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod in_place_tests;
#[cfg(all(test, feature = "review-renders"))]
mod lift_renders;
mod looks;
pub mod my_block;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod my_block_tests;
mod my_block_ui;
mod on_phone;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod on_phone_tests;
pub mod order;
mod over;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod over_rom_tests;
mod own;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod own_block_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub use own::tests::saved;
mod physics;
pub mod pick;
mod picture;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod picture_tests;
mod race_display;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod race_display_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod rom_tests;
mod save_model;
pub mod scene;
mod screen;
mod settings;
pub mod shape;
mod smoke;
mod sound;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod sound_tests;
mod stage;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod touch_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod trial_tests;
mod tries_line;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod view_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod walk_tests;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use eframe::egui;
use tmds_core::build::shared::GameTrack;
use tmds_core::cars::CarRig;
use tmds_core::ghosts::Medal;
use tmds_core::pieces::Environment;
use tmds_core::strings::Language;
use tmds_core::tracks::{
    self as core, DropSurface, PlaceOptions, TimeOfDay, Track, TrackKind, TrackLibrary, TrackSource,
};
use tmds_render::Camera;
use tmds_session::build::BlockKit;
use tmds_session::{Against, Audience, Behind, CarCamera, GhostKey, Picture, Placed, Studio, When};
use web_time::Duration;

use crate::blocks::scene::{self as blocks, Texts};
use crate::data_source::DataSource;
use crate::films::Films;
use crate::model_view::camera::{Orbit, Pointer, focus_ring};
use crate::model_view::{GpuView, Library};
use crate::phone::Held;
use crate::rom_source::RomSource;
use crate::sounds::race::RaceSound;
use crate::stays::{LANGUAGES, Stays};
use crate::viewers::{GoesOn, OpenSave, Panels, SaveRequest, SourceContext, SourceView, YourBlock};
use crate::widgets::{self, Widgets};
pub use build::{DRIVE, plain_name};
use camera::{Fly, Mode};
pub use drive::{free_place, over_the_race, picture_place};
#[cfg(test)]
pub use ghost_bar::tries_in_words;
pub use settings::part;

/// What Home says of a track that is in the builder.
pub const GO_ON_BUILDING: &str = "Go on building";
#[cfg(all(test, not(target_arch = "wasm32")))]
pub use ghost_bar::box_id;
use ghost_lines::GhostLines;
use ghosts::Playback;
use hills::Hills;
use order::NoCull;
use over::draw_labels;
use own::{Own, OwnTrack};
use picture::{COLLISION, Cars, Frame, GRID, MARKERS};
use scene::{Bounds, Header, Label, Words};
use screen::Screen;
use stage::Stage;

/// Time converting and uploading models may take per frame (at least one model per frame).
const LOAD_BUDGET: Duration = Duration::from_millis(12);
/// The track shown first: the first race of the campaign.
const FIRST_TRACK: &str = "sta/practice/0";
/// In which cameras there is the game's haze, if nobody says otherwise.
const HAZE: [bool; 5] = [false, true, true, true, false];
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
    /// Shared with what makes the ground that somebody drives on.
    library: Arc<TrackLibrary>,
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
    /// Shared with the job that checks its ghosts. It wears somebody's own block, if one is shown.
    track: Arc<Track>,
    /// The same without that.
    bare: Arc<Track>,
    bounds: Bounds,
    /// The corners of the cells the blocks fill, for framing.
    points: Vec<[f32; 3]>,
    labels: Vec<Label>,
    /// A puzzle's blocks for the player.
    stock: Option<Result<Vec<core::Stock>, String>>,
    /// A track of the visitor's own.
    own: Option<OwnTrack>,
    /// Which of its blocks are somebody's own that the track carries.
    hills: Hills,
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
    /// Why nobody can drive on the open track.
    no_drive: Option<String>,
    /// The track that is driven on, and its balloons. Mostly the open one, but whoever builds drives on theirs ([`TracksView::drive_on`]).
    driven: std::cell::RefCell<Option<(Arc<Track>, u8)>>,
    options: PlaceOptions,
    time_of_day: TimeOfDay,
    /// Another one than the track's own, for every track, until somebody chooses the own one of a track again.
    time_chosen: Option<TimeOfDay>,
    /// The built-in track that was opened last: the one to begin with the next time.
    last_track: String,
    /// The camera that somebody has picked last, also where it cannot be: another track may have it.
    picked: Option<Mode>,
    /// It is from another time, and still to be taken, by the first track that is open.
    takes_picked: bool,
    /// The picture, with all that is on the GPU.
    screen: Screen,
    /// The models of the blocks of one's own that tracks carry.
    looks: hills::Looks,
    pick: pick::Pick,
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
    /// Which side panels are open; unset until the first frame shows how much room there is.
    panels: Option<Panels>,
    /// The view's width in the last frame.
    width: f32,
    playback: Playback,
    driving: drive::DriveView,
    sound: RaceSound,
    /// The card with the volume and the switches is open.
    sound_open: Cell<bool>,
    lines: GhostLines,
    list: ghost_list::GhostList,
    editor: editor::Editor,
    builder: build::Builder,
    shaper: shape::Shaper,
    /// The solution that was opened last by the layout in a drive's file, since it is not here any more.
    laid_out: Option<(TrackSource, tmds_core::ghosts::TrackLayout)>,
    lab: physics::LabView,
    /// What the game draws over the picture.
    foreground: foreground::Foreground,
    /// The cars' measures by environment, read with the first ghost.
    rigs: Option<Result<[CarRig; 3], String>>,
    /// How the camera of [`Mode::Above`] has been turned by hand. That of [`Mode::Follow`] is in the session.
    above: Orbit,
    /// What of the session the last picture showed, and how often playing had begun by then.
    drawn: (u64, u64, u8),
    went_behind: u64,
    /// For [`TracksView::keep_up`]: whether the race ran in the last picture, and the step of who drives.
    kept_up: (bool, i64),
    /// The camera is on the bumper of its car, which is not drawn then.
    on_board: bool,
    /// Somebody has dragged in the picture ([`TracksView::mouse_help`]).
    has_dragged: bool,
    /// The picture's id, to know whether it has the keyboard.
    view_id: Option<egui::Id>,
    /// Who looks at it: a film has a view of its own ([`film`]).
    audience: Audience,
    films: Films,
    film_card: film_card::FilmCard,
    save_card: crate::model_view::save_card::SaveCard,
    /// Which of the places of somebody's own block the camera has gone to last, and on which track.
    my_block_seen: Option<(TrackSource, usize)>,
}

impl TracksView {
    fn new(cx: &SourceContext) -> Self {
        Self::with_source(
            Some(Rc::clone(&cx.rom)),
            Rc::clone(&cx.source),
            cx.render_state.as_ref().map(GpuView::new),
            cx.studio.clone(),
        )
        .with_films(cx.films.clone())
    }

    fn with_films(mut self, films: Films) -> Self {
        self.films = films;
        self
    }

    fn with_source(
        rom: Option<Rc<RomSource>>,
        source: Rc<dyn DataSource>,
        gpu: Option<GpuView>,
        studio: Studio,
    ) -> Self {
        Self::with_library(rom, Library::new(Some(source)), gpu, studio)
    }

    fn with_library(
        rom: Option<Rc<RomSource>>,
        library: Library,
        gpu: Option<GpuView>,
        studio: Studio,
    ) -> Self {
        // Playing may have begun before this view was there.
        let went_behind = studio.read().stage.transport.went_behind;
        let foreground = foreground::Foreground::new(rom.as_deref());
        Self {
            rom,
            screen: Screen::new(gpu, library.clone()),
            looks: hills::Looks::default(),
            pick: pick::Pick::default(),
            library,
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
            no_drive: None,
            driven: Default::default(),
            options: PlaceOptions::default(),
            time_of_day: TimeOfDay::Day,
            time_chosen: None,
            last_track: FIRST_TRACK.to_owned(),
            picked: None,
            takes_picked: false,
            mode: Mode::Overview,
            orbit: Orbit::default(),
            orbit_untouched: true,
            camera_chosen: false,
            aspect: 1.4,
            fly: Fly::from_camera(&Camera::default(), camera::DEFAULT_FLY_SPEED),
            take_keyboard: false,
            haze: HAZE,
            moving_sky: false,
            show: [true, false, false],
            on_top: true,
            wireframe: false,
            panels: None,
            width: 0.0,
            playback: Playback::new(studio),
            driving: drive::DriveView::default(),
            sound: RaceSound::default(),
            sound_open: Cell::new(false),
            lines: GhostLines::default(),
            list: ghost_list::GhostList::default(),
            editor: editor::Editor::default(),
            builder: build::Builder::default(),
            shaper: shape::Shaper::default(),
            laid_out: None,
            lab: physics::LabView::default(),
            foreground,
            rigs: None,
            above: camera::above(),
            drawn: (0, 0, 0),
            went_behind,
            kept_up: (false, 0),
            on_board: false,
            has_dragged: false,
            view_id: None,
            audience: Audience::Person,
            films: Films::default(),
            film_card: film_card::FilmCard::default(),
            save_card: Default::default(),
            my_block_seen: None,
        }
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
                let mut games = Vec::new();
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
                                games.extend(GameTrack::new(source, &t));
                                Ok(Header::new(&t))
                            });
                        Entry { source, header }
                    })
                    .collect();
                let puzzles = library.puzzles(vfs);
                Ok::<_, String>((library, no_cull, entries, puzzles, games))
            })
            .and_then(|r| r);
        self.state = match data {
            Ok((library, no_cull, entries, puzzles, games)) => {
                let library = Arc::new(library);
                let kit = BlockKit::new(Arc::clone(&library)).with_puzzles(puzzles);
                let files = rom.files();
                let kit = kit.with_files(Box::new(move |path| files.read(path)));
                kit.set_games_tracks(games);
                self.playback.studio.bring_blocks(Some(Arc::new(kit)));
                DataState::Ready(Box::new(Data {
                    library,
                    no_cull,
                    texts: Texts::load(&|p: &str| self.library.read(p)),
                    entries,
                }))
            }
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
        self.builder.just_built = None;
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
                    let stock = data.library.puzzle_stock(vfs, &source);
                    stock.map_err(|e| e.to_string())
                });
                Ok::<_, String>((track, stock, None))
            })
            .and_then(|r| r)
        };
        let loaded = match source.as_custom() {
            Some(from) => {
                let placed = match from {
                    core::CustomSource::Layout(_) | core::CustomSource::Solution { .. } => {
                        self.place_built(&data.library, rom, source, keep)
                    }
                    _ => self.own.place(&data.library, rom, from, keep, options),
                };
                placed.map(|(track, own)| (track, None, Some(own)))
            }
            None => built_in(),
        };
        self.names_for = None;
        match loaded {
            Ok((bare, stock, own)) => {
                let bare = Arc::new(bare);
                let track = self.dressed(&bare);
                self.env = track.table.environment;
                let chosen = keep.or(self.time_chosen);
                self.time_of_day = chosen.unwrap_or(track.table.time_of_day);
                let bounds = scene::track_bounds(&track);
                let points = scene::track_points(&track);
                let (markers, labels) = scene::markers(&track);
                if keep.is_none() {
                    self.orbit = camera::overview(bounds, &points, self.aspect);
                    self.orbit_untouched = true;
                    if !Self::can_open_with(self.mode, source, track.start.is_some()) {
                        self.mode = Mode::Overview;
                    }
                }
                if source.as_custom().is_none() {
                    self.last_track = source.name();
                }
                let marked = (Arc::clone(&track), markers);
                self.screen.picture.set_track(Some(marked));
                self.opened = Some(Opened {
                    hills: own.as_ref().map(|o| o.hills.clone()).unwrap_or_default(),
                    track,
                    bare,
                    bounds,
                    points,
                    labels,
                    stock,
                    own,
                });
                self.open_error = None;
                if keep.is_none() {
                    self.open_ghosts();
                    self.bring_cameras();
                } else {
                    // Perhaps with another balloon.
                    self.bring_grounds();
                }
                self.load_stage(keep.is_some());
            }
            Err(e) => {
                self.own.refuse(source, &e);
                self.opened = None;
                self.screen.picture.set_track(None);
                self.screen.picture.close();
                self.open_error = Some(e);
                self.open_ghosts();
            }
        }
        self.screen.render_needed = true;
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
                let picture = &mut self.screen.picture;
                picture.loading = None;
                if !beside {
                    picture.shown = None;
                } else if let Some(s) = &picture.shown {
                    // The buttons keep saying what is shown.
                    self.time_of_day = s.time_of_day;
                }
                self.screen.render_needed = true;
                return;
            }
        };
        let mut stage = Stage::new(
            scene::plan(&o.track, &scene, &data.library.catalog.code, &data.no_cull),
            self.time_of_day,
        );
        let (track, hills) = (Arc::clone(&o.track), o.hills.clone());
        self.dress(&mut stage, &track, &hills);
        self.open_error = None;
        self.screen.start(stage, beside);
    }

    fn camera(&mut self) -> Camera {
        self.on_board = false;
        let car = self.playback.focus_position();
        if let (Mode::Above, Some(car)) = (self.mode, car) {
            return Orbit {
                target: car,
                ..self.above
            }
            .camera_for(self.aspect);
        }
        if let (Mode::Follow, Some(seen)) = (self.mode, self.playback.chase()) {
            self.on_board = seen.on_board;
            // While driving it is the game's camera, however somebody has turned it to look at a ghost.
            let turned = if self.is_driving() && !self.can_turn_beside_the_drive() {
                camera::behind()
            } else {
                self.playback.behind()
            };
            return camera::follow(&seen, &turned, self.aspect);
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

    /// Whether a track that is opened can be looked at so.
    fn can_open_with(mode: Mode, source: TrackSource, has_start: bool) -> bool {
        match mode {
            Mode::Overview => true,
            Mode::Fly => false,
            Mode::Start => has_start,
            Mode::Follow | Mode::Above => has_start && tmds_session::can_drive(&source),
        }
    }

    /// The camera that somebody has picked another time, as soon as there is a track to look at.
    fn take_camera(&mut self) {
        let Some(track) = self.opened.as_ref().map(|o| &o.track) else {
            return;
        };
        if !self.takes_picked || self.is_driving() {
            return;
        }
        let has_start = track.start.is_some();
        let source = self.selected;
        self.takes_picked = false;
        self.camera_chosen = self.picked.is_some();
        let can = |m: &Mode| {
            *m == Mode::Fly || source.is_some_and(|s| Self::can_open_with(*m, s, has_start))
        };
        let mode = self.picked.filter(can).unwrap_or(Mode::Overview);
        self.set_mode(mode);
        // The keyboard is for whoever has just begun to fly.
        self.take_keyboard = false;
    }

    /// Switches camera; flying starts from where the last camera was.
    fn set_mode(&mut self, mode: Mode) {
        if mode == Mode::Fly && self.mode != Mode::Fly {
            self.fly = Fly::from_camera(&self.camera(), self.fly.speed);
            self.take_keyboard = true;
        }
        self.mode = mode;
        self.screen.render_needed = true;
    }

    // --- panels ---------------------------------------------------------------------------------------------

    /// The list; whether a track was clicked, be it the open one.
    fn list(&mut self, ui: &mut egui::Ui) -> bool {
        let is_phone = crate::phone::held(ui.ctx()) != Held::No;
        let mut closes = false;
        ui.horizontal_wrapped(|ui| {
            if is_phone {
                ui.spacing_mut().button_padding.x = 5.0;
            }
            for e in Environment::ALL {
                let on = !self.own.listed && self.env == e;
                let name = egui::RichText::new(e.name()).strong();
                let least = egui::vec2(crate::phone::at_least(ui, 0.0), 0.0);
                let button = egui::Button::selectable(on, name).min_size(least);
                if ui.add(button).clicked() {
                    (self.env, self.own.listed) = (e, false);
                }
            }
            // How many are built here: whoever comes back the next day looks for one.
            let own = {
                let s = self.playback.state();
                // Solutions are listed below their puzzles.
                let solves = |n| s.building.record(n).is_some_and(|r| r.solves().is_some());
                s.doc.all_built().filter(|(n, _)| !solves(*n)).count()
            };
            let name = match own {
                0 => "Your tracks".to_owned(),
                n => format!("Your tracks ({n})"),
            };
            let name = egui::RichText::new(name).strong();
            ui.selectable_value(&mut self.own.listed, true, name)
                .on_hover_text(
                    "The tracks you have built here, and those in your save file from the game",
                );
            if is_phone {
                let least = egui::vec2(crate::phone::FINGER, 0.0);
                closes = ui.add(egui::Button::new("Close").min_size(least)).clicked();
            }
        });
        if closes {
            self.panels = Some(Panels::CLOSED);
        }
        if self.own.listed {
            ui.separator();
            // All in one list: whoever has built many still gets to those of the saves.
            let area = egui::ScrollArea::vertical()
                .id_salt("tracks_own_list")
                .auto_shrink([false, false]);
            let clicked = area.show(ui, |ui| {
                self.built_list(ui, false);
                ui.separator();
                ui.add_space(6.0);
                ui.strong("Built in the game");
                self.own_list(ui)
            });
            return clicked.inner;
        }
        // On a phone it is below the names: few want it, and there is no room to spare.
        let mut language = self.language;
        if !is_phone {
            names_in(ui, &mut language);
            self.language = language;
        }
        self.new_track_button(ui, "Build a track", self.env);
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
        let (solutions, shown) = (self.solutions(), self.shown_built());
        let studio = &self.playback.studio;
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
                    for one in solutions.chunk_by(|a, b| a.of == b.of) {
                        if one[0].of == e.source {
                            Self::solutions_below(ui, studio, one, shown, &mut self.reveal);
                        }
                    }
                }
                if is_phone {
                    ui.add_space(12.0);
                    names_in(ui, &mut language);
                }
            });
        self.language = language;
        if let Some(s) = clicked {
            self.open_no_last_built();
            self.open(s);
        }
        clicked.is_some()
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let has_start = self.has_start_camera();
        let mut picked_now = None;
        ui.horizontal_wrapped(|ui| {
            if let Some(p) = &mut self.panels
                && Panels::toggles_beside(self.width)
            {
                let [list, info] = PANELS;
                p.toggles(ui, list, info);
                ui.separator();
            }
            ui.label("Camera");
            let picked = if self.has_room_for_cameras(ui) {
                self.cameras(ui, has_start, false)
            } else {
                let studio = self.playback.studio.clone();
                let now = self.camera_label(self.mode);
                let mut picked = None;
                Widgets::new(ui, &studio).chosen_list(now, "Choose another camera", |w| {
                    picked = self.cameras(w.ui, has_start, true);
                });
                picked
            };
            picked_now = picked;
            if self.mode == Mode::Fly {
                ui.separator();
                ui.label("Speed");
                ui.add(
                    egui::Slider::new(&mut self.fly.speed, camera::FLY_SPEEDS)
                        .logarithmic(true)
                        .show_value(false),
                );
            }
            // At the end, and with its room kept: nothing moves when it comes.
            if matches!(self.mode, Mode::Overview | Mode::Follow | Mode::Above) {
                let reset = egui::Button::new("Reset view");
                if ui.add_visible(self.is_turned(), reset).clicked() {
                    self.reset_view();
                }
            }
        });
        if let Some(m) = picked_now {
            self.pick_camera(m);
        }
    }

    fn has_start_camera(&self) -> bool {
        let start = self.opened.as_ref().and_then(|o| o.track.start.as_ref());
        start.is_some_and(|s| s.camera.is_some())
    }

    fn pick_camera(&mut self, m: Mode) {
        self.camera_chosen = true;
        (self.picked, self.takes_picked) = (Some(m), false);
        if m != self.mode {
            self.set_mode(m);
        }
    }

    /// What the open track is called.
    fn open_name(&self) -> Option<String> {
        let o = self.opened.as_ref()?;
        if let Some(own) = &o.own {
            // What is placed of a track that is built here has no name.
            let s = self.playback.state();
            let built = own.built.and_then(|n| s.doc.built(n));
            return Some(built.map_or_else(|| own.title(), |t| t.name.to_string()));
        }
        let DataState::Ready(data) = &self.state else {
            return None;
        };
        let mut all = data.entries.iter();
        let i = all.position(|e| e.source == o.bare.source)?;
        self.names.get(i).cloned()
    }

    fn camera_label(&self, m: Mode) -> &'static str {
        match m {
            Mode::Follow => camera_menu::words(self.playback.state().stage.cameras.camera).0,
            _ => m.label(),
        }
    }

    /// The cameras beside each other, or below each other in a list. The one that somebody clicks on.
    fn cameras(&self, ui: &mut egui::Ui, has_start: bool, in_a_list: bool) -> Option<Mode> {
        let studio = &self.playback.studio;
        let ghosts = self.playback.focus().is_some();
        let with_ghost = Mode::GHOST.into_iter().filter(|_| self.playback.has_race());
        let mut picked = None;
        // Whoever has no keys can only look around there, which the overview does as well.
        let has_keys = crate::phone::has_mouse(ui.ctx());
        for m in Mode::FREE.into_iter().chain(with_ghost) {
            if m == Mode::Fly && !has_keys && self.mode != m {
                continue;
            }
            let possible = match m {
                Mode::Overview | Mode::Fly => true,
                Mode::Start => has_start,
                Mode::Follow | Mode::Above => ghosts || self.mode == m,
            };
            if m == Mode::Follow && self.mode == m {
                // In the list they come last, with what belongs to them.
                if !in_a_list {
                    camera_menu::camera_menu(ui, studio, When::Watching);
                }
                continue;
            }
            let button = egui::Button::selectable(self.mode == m, self.camera_label(m));
            let r = ui.add_enabled(possible, button).on_hover_text(m.hover());
            if r.clicked() {
                picked = Some(m);
            }
        }
        if in_a_list && self.mode == Mode::Follow {
            ui.separator();
            camera_menu::games_cameras(&mut Widgets::new(ui, studio), When::Watching);
        }
        picked
    }

    /// Whether the row has room for a button for each camera. With both panels open in a small window it has not, and there is one list instead: a second
    /// row would take from the picture. Without the panels a second row is all right, as on a phone. Whichever camera is chosen, it is the same.
    fn has_room_for_cameras(&self, ui: &egui::Ui) -> bool {
        let beside = Panels::toggles_beside(self.width);
        let has_lab = self.has_lab();
        let both = |p: Panels| p.list && (p.info || has_lab) && beside;
        if !self.panels.is_some_and(both) {
            return true;
        }
        let font = egui::TextStyle::Button.resolve(ui.style());
        let space = ui.spacing();
        let between = 2.0 * space.button_padding.x + space.item_spacing.x;
        let wide = |text: &str| {
            let text = text.to_owned();
            let text = ui
                .painter()
                .layout_no_wrap(text, font.clone(), egui::Color32::WHITE);
            text.size().x + between
        };
        let all = Mode::FREE.into_iter().chain(Mode::GHOST);
        let all: f32 = all.map(|m| wide(m.label())).sum::<f32>() + wide("Reset view");
        ui.available_size_before_wrap().x + space.item_spacing.x >= all
    }

    /// Whether somebody has turned or moved the current camera, so that there is something to go back to.
    fn is_turned(&self) -> bool {
        match self.mode {
            Mode::Overview => !self.orbit_untouched,
            // From the bumper there is nothing to be seen of that.
            Mode::Follow => {
                let s = self.playback.state();
                s.stage.behind != Behind::default() && s.cameras().camera != CarCamera::Bumper
            }
            Mode::Above => self.above != camera::above(),
            Mode::Fly | Mode::Start => false,
        }
    }

    /// What the mouse and the keys do to the current camera, in the picture until somebody has dragged there: whoever has knows it. On a phone,
    /// which has neither, what fingers do.
    fn mouse_help(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let (is_playing, chosen, now) = {
            let s = self.playback.state();
            let playing = s.stage.transport.playing;
            (playing, s.stage.cameras.camera, s.cameras().camera)
        };
        // Why a camera is not as somebody expects is said also to whoever has dragged: they may just have tried it.
        let (words, is_new) = match self.mode {
            Mode::Follow if now == CarCamera::Bumper => (camera_menu::ON_BOARD, true),
            Mode::Follow if chosen != now => (camera_menu::IN_THE_LAB, true),
            // The lab's own panel says that one can drag.
            mode => {
                let words = match crate::phone::is_for_fingers(ui.ctx()) {
                    true => mode.help_for_fingers(),
                    false => mode.help(),
                };
                (words, !self.has_dragged && !self.has_lab())
            }
        };
        let is_busy = self.is_driving() || self.is_editing() || is_playing;
        let has_trouble = self.sound.trouble().is_some();
        // In a narrow window with a mouse there is no room for so many words, nor in what a list leaves of the picture.
        let is_phone = crate::phone::held(ui.ctx()) != Held::No;
        let has_list = self.panels.is_some_and(|p| p.list || p.info);
        let has_no_room = is_phone && (has_list || crate::phone::has_mouse(ui.ctx()));
        if !is_new || is_busy || has_trouble || has_no_room {
            return;
        }
        // At the top, where the sky is: further down are the car and the game's display. Under the scale of the lines, if there is one.
        let under = if self.has_lines_scale() { 44.0 } else { 0.0 };
        let mut below = rect.with_min_y(rect.top() + under);
        if self.has_lab() {
            // That corner has the key to the lab's arrows. Over the game's display, then, which has the lower ones.
            let display = 26.0 * (rect.width() / 256.0).min(rect.height() / 192.0);
            below = rect.with_min_y((rect.bottom() - display - 60.0).max(rect.top()));
        }
        sound::words_in(ui, below, words.to_owned());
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
        self.screen.render_needed = true;
    }

    fn reset_overview(&mut self) {
        if let Some(o) = &self.opened {
            self.orbit = camera::overview(o.bounds, &o.points, self.aspect);
            self.orbit_untouched = true;
        }
        self.screen.render_needed = true;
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
        self.has_dragged |= turning || panning;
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
                    self.screen.render_needed = true;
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
                    self.screen.render_needed = true;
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
                    self.screen.render_needed = true;
                    ui.ctx().request_repaint();
                }
            }
            // On board there is nothing to turn, and nobody would see how far away it is.
            Mode::Start | Mode::Follow if self.on_board => {}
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
                    self.screen.render_needed = true;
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
        if self.is_driving() {
            crate::widgets::keep_the_keyboard(ui, &response);
            self.turn_beside_the_drive(ui, &response);
        } else {
            self.handle_input(ui, &response);
        }
        widgets::before_the_picture(ui, &self.playback.studio);
        self.follow_the_session();
        self.keep_up(ui.ctx());
        self.renew_lines();
        if self.moving_sky {
            self.screen.turn_sky(ui);
        }
        // A drag may have turned the start camera into a flying one: its picture fills the view.
        let rect = if self.mode == Mode::Start { rect } else { view };
        let camera = self.camera();
        self.look_into_the_step();
        let mut cars = self.cars_in_view();
        self.stage_the_ghosts(&mut cars);
        self.draw_the_step(&camera);
        self.draw(ui, rect, camera, &cars);
        self.tell_picture();
        self.sound_turn(ui.ctx(), &camera);
        let mut taken = Vec::new();
        if self.show[MARKERS]
            && !self.is_driving()
            && let Some(o) = &self.opened
        {
            taken = draw_labels(ui, rect, &camera, &o.labels);
        }
        self.lab_over(ui, rect, &camera, &mut taken);
        self.ghost_names(ui, rect, &camera, &cars, &mut taken);
        self.lines_legend(ui, rect.shrink(8.0), self.playback.names);
        self.editor_marks(ui, rect, &camera);
        if (self.mode == Mode::Overview || self.mode.needs_ghost()) && !self.is_driving() {
            focus_ring(ui, rect, &response);
        }
        if let Some(l) = &self.screen.picture.loading {
            ui.painter().text(
                rect.left_bottom() + egui::vec2(10.0, -10.0),
                egui::Align2::LEFT_BOTTOM,
                format!("Building the track… {} of {}", l.next, l.plan.specs.len()),
                egui::TextStyle::Body.resolve(ui.style()),
                egui::Color32::WHITE,
            );
        } else {
            self.mouse_help(ui, rect);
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
        self.screen.render_needed |= key != self.drawn;
        self.drawn = key;
    }

    /// Whether the race can do with all pixels, by how long the pictures take.
    fn keep_up(&mut self, ctx: &egui::Context) {
        let before = self.screen.fewer.share();
        let now = {
            let s = self.playback.state();
            let t = &s.stage.transport;
            let (runs, step) = match s.drive.wheel() {
                Some(w) => (w.is_running() && w.has_begun(), w.step_now()),
                None => (t.playing, 0),
            };
            let is_driving = s.drive.wheel().is_some();
            // In the countdown, or where somebody begins to watch.
            let begins = match is_driving {
                true => step <= 0 && self.kept_up.1 > 0,
                false => runs && !self.kept_up.0,
            };
            self.kept_up = (runs, step);
            fewer::Now {
                is_on: is_driving || runs,
                runs: runs && self.screen.picture.loading.is_none(),
                begins,
            }
        };
        if self.playback.fewer_pixels.get() {
            let passed = ctx.input(|i| i.unstable_dt);
            self.screen.fewer.turn(f64::from(passed), now);
        } else {
            self.screen.fewer = fewer::Fewer::default();
        }
        let share = self.screen.fewer.share();
        if share != before {
            // The lines are as wide as before.
            let pixels = &self.lines.pixels;
            pixels.set(pixels.get() * share / before);
            self.screen.render_needed = true;
        }
    }

    /// How far the sky has turned: with the race, or by itself for whoever wants that.
    fn sky_angle(&self) -> Option<i32> {
        if self.moving_sky {
            return self.screen.sky_angle();
        }
        let (start, spin) = self.screen.picture.sky()?;
        let updates = self.playback.state().sky_turned()?;
        Some(tmds_render::track::sky_angle_after(start, spin, updates))
    }

    /// Whether the race can be seen, for its clock.
    fn tell_picture(&self) {
        // First what does not get better by waiting: nothing is loaded on a lost device.
        let picture = if self.screen.is_stuck() || self.screen.device_lost() {
            Picture::Unable
        } else if self.screen.picture.loading.is_some() {
            Picture::Loading
        } else {
            Picture::Shown
        };
        self.playback.studio.tell_picture(picture);
    }

    /// Draws the picture, with the cars of this frame.
    fn draw(&mut self, ui: &egui::Ui, rect: egui::Rect, camera: Camera, cars: &[Placed]) {
        // Of cars with the same rank the last of the list comes first, so that the best medal lies over the others.
        let (mut cars, smoke) = self.cars_and_smoke(cars);
        cars.extend(self.stage_the_driver(self.drivers_car_in_view()));
        let (tries, many) = self.tries_in_view(camera.eye, cars.len());
        cars.extend(tries);
        let strands = self.tries_lines(ui.ctx());
        let lines = self.ghost_lines();
        let over = self.over();
        // Whoever drives sees what the game shows.
        let mut overlays = self.show;
        overlays[MARKERS] &= !self.is_driving();
        // Whoever adds a field to the frame need not come here, unless the view is to show it.
        #[allow(clippy::needless_update)]
        let frame = Frame {
            camera,
            origin: self.order_origin(&camera),
            close: matches!(self.mode, Mode::Start | Mode::Follow),
            clears_black: self.mode == Mode::Start,
            lamp: self.start_lamp(),
            haze: self.haze[self.mode as usize],
            sky_angle: self.sky_angle(),
            wireframe: self.wireframe,
            overlays,
            overlays_through: self.on_top,
            lines: &lines,
            strands: &strands,
            cars: Cars {
                env: self.playback.env(),
                detailed: self.playback.detailed,
                cars: &cars,
                many: &many,
            },
            smoke: &smoke,
            over: &over,
            share: Some(self.screen.fewer.share()).filter(|s| *s < 1.0),
            ..Frame::default()
        };
        let (rigs, playback) = (&self.rigs, &self.playback);
        self.screen.show(ui, rect, &frame, |p| {
            ghost_ui::car_problem(p, rigs, playback.focus().is_some())
        });
        self.stop_what_failed();
    }

    /// Switches off what could not be shown, so that it is not tried again in every frame.
    fn stop_what_failed(&mut self) {
        let failed = self.screen.picture.take_failed();
        for (show, failed) in self.show.iter_mut().zip(failed.overlays) {
            *show &= !failed;
        }
        self.lines.on &= !failed.lines;
    }

    fn info(&mut self, ui: &mut egui::Ui) {
        if self.ghost_page(ui) {
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("tracks_info")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.about(ui);
                ui.add_space(8.0);
                self.more_options(ui);
                if let (Some(o), Some(stage)) = (&self.opened, self.screen.picture.stage()) {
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
            .position(|e| e.source == o.bare.source)
            .and_then(|i| self.names.get(i))
            .map_or("Track", String::as_str);
        ui.heading(name);
        if let Some(text) = self.with_which_block() {
            ui.label(text);
        }
        ui.label(scene::kind_hint(kind));
        if kind == TrackKind::Puzzle {
            self.solve_button(ui, t.source);
        }
        self.copy_button(ui, o);
        ui.add_space(4.0);
        egui::Grid::new("tracks_about")
            .min_row_height(crate::phone::TEXT_ROW)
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
        let mut tod = self.time_of_day;
        let has_balloon = self.opened.as_ref().is_some_and(|o| {
            o.track.placement.pieces.iter().any(|p| {
                let m = p.games_models().0.to_ascii_lowercase();
                p.raised && (m.contains("/balloon") || m.contains("/zeppelin"))
            })
        });
        let turns = self
            .screen
            .picture
            .stage()
            .is_some_and(|s| s.plan.sky_spin != 0);
        egui::CollapsingHeader::new("More options")
            .id_salt("tracks_options")
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Time of day");
                    for t in TimeOfDay::ALL {
                        ui.selectable_value(&mut tod, t, self.words.time_of_day(t));
                    }
                });
                self.lab_button(&mut Widgets::new(ui, &self.playback.studio), 0.0);
                ui.checkbox(&mut self.show[MARKERS], "Start, checkpoints, finish")
                    .on_hover_text(MARKERS_HOVER);
                ui.checkbox(&mut self.haze[self.mode as usize], "Distance haze")
                    .on_hover_text(
                        "The game fades things that are far away. It is off in the overview, where everything is \
                         far away.",
                    );
                ui.add_enabled_ui(turns, |ui| {
                    ui.checkbox(&mut self.moving_sky, "Moving clouds")
                        .on_hover_text(
                            "The sky turns all the time, also while no race goes on. With the race it turns as in the game; the switch for \
                             that is on the card beside \"Sound\".",
                        )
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
                            let on = options.balloon_variant == v;
                            let least = egui::vec2(crate::phone::at_least(ui, 0.0), 0.0);
                            let button = egui::Button::selectable(on, (v + 1).to_string());
                            if ui.add(button.min_size(least)).clicked() {
                                options.balloon_variant = v;
                            }
                        }
                    })
                    .response
                    .on_hover_text(
                        "Balloons and airships come with three pictures; in campaign and platform races the game \
                         picks one at random.",
                    );
                }
                self.save_model(ui);
            });
        if tod != self.time_of_day {
            let own = self.opened.as_ref().map(|o| o.track.table.time_of_day);
            self.time_chosen = Some(tod).filter(|t| Some(*t) != own);
            self.set_time_of_day(tod);
        }
        if before != (self.haze, self.show, self.on_top, self.wireframe) {
            self.screen.picture.errors.overlay = None;
            self.screen.render_needed = true;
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

/// In which language the names of the tracks are.
fn names_in(ui: &mut egui::Ui, language: &mut Language) {
    ui.horizontal(|ui| {
        ui.label("Names in");
        egui::ComboBox::from_id_salt("tracks_language")
            .selected_text(language.label())
            .show_ui(ui, |ui| {
                for l in Language::ALL {
                    ui.selectable_value(language, l, l.label());
                }
            });
    });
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
        .min_row_height(crate::phone::TEXT_ROW)
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            let mut row = |k: &str, v: String| {
                ui.label(k);
                ui.add(egui::Label::new(v).selectable(true).wrap());
                ui.end_row();
            };
            if let Some(own) = &o.own {
                let slot = own.built.is_none().then_some(t.source.number);
                own::technical_rows(own, slot, &mut row);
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
            self.leave_the_builder_for_another();
            self.open_no_last_built();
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
        self.leave_the_builder_for_another();
        self.open_no_last_built();
        self.own.leave();
        self.open(source);
        self.reveal = true;
        self.open_error.clone().map_or(Ok(()), Err)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn ghosts(&mut self, medals: Option<&str>, seconds: Option<f64>) -> Result<(), String> {
        self.show_ghosts(medals, seconds)
    }

    fn choices(&mut self, s: &mut Stays<'_>) {
        const TIMES: [(&str, Option<TimeOfDay>); 4] = [
            ("the_tracks", None),
            ("sunrise", Some(TimeOfDay::Rise)),
            ("day", Some(TimeOfDay::Day)),
            ("sunset", Some(TimeOfDay::Set)),
        ];
        const CAMERAS: [(&str, Mode); 5] = [
            ("overview", Mode::Overview),
            ("fly", Mode::Fly),
            ("start", Mode::Start),
            ("behind", Mode::Follow),
            ("above", Mode::Above),
        ];
        const MEDALS: [(&str, GhostKey); 3] = [
            ("gold", GhostKey::Medal(Medal::Gold)),
            ("silver", GhostKey::Medal(Medal::Silver)),
            ("bronze", GhostKey::Medal(Medal::Bronze)),
        ];
        let usual = blocks::default_language();
        s.one_of("tracks.language", &mut self.language, usual, &LANGUAGES);
        let is_track = |w: &str| {
            let all = TrackSource::with_track_table();
            TrackSource::parse(w).is_some_and(|t| all.contains(&t))
        };
        s.word("tracks.track", &mut self.last_track, FIRST_TRACK, is_track);
        s.one_of("tracks.time_of_day", &mut self.time_chosen, None, &TIMES);
        let cameras = CAMERAS.map(|(w, m)| (w, Some(m)));
        s.one_of("tracks.camera", &mut self.picked, None, &cameras);
        self.takes_picked |= s.takes("tracks.camera");
        let above = camera::above();
        let turn = (-1000.0, 1000.0);
        s.number("tracks.above_yaw", &mut self.above.yaw, above.yaw, turn);
        s.number(
            "tracks.above_pitch",
            &mut self.above.pitch,
            above.pitch,
            (0.1, 1.6),
        );
        let far = &mut self.above.distance;
        s.number("tracks.above_distance", far, above.distance, (15.0, 700.0));
        let speeds = (*camera::FLY_SPEEDS.start(), *camera::FLY_SPEEDS.end());
        let speed = &mut self.fly.speed;
        s.number("tracks.fly_speed", speed, camera::DEFAULT_FLY_SPEED, speeds);
        for ((word, _), (on, usual)) in CAMERAS.iter().zip(self.haze.iter_mut().zip(HAZE)) {
            s.flag(&format!("tracks.haze_{word}"), on, usual);
        }
        s.flag("tracks.moving_clouds", &mut self.moving_sky, false);
        s.flag("tracks.markers", &mut self.show[MARKERS], true);
        s.flag("tracks.grid", &mut self.show[GRID], false);
        s.flag("tracks.collision", &mut self.show[COLLISION], false);
        s.flag("tracks.lines_on_top", &mut self.on_top, true);
        s.flag("tracks.outlines", &mut self.wireframe, false);
        let p = &mut self.playback;
        s.flag("tracks.detailed_cars", &mut p.detailed, true);
        s.flag("tracks.hide_overlaps", &mut p.hide_overlaps, true);
        s.flag("tracks.names", &mut p.names, true);
        s.flag("tracks.gaps_on_timeline", &mut p.on_the_timeline, false);
        let mut hints = !self.driving.hint.off;
        s.flag("tracks.drive_hints", &mut hints, true);
        self.driving.hint.off = !hints;
        let mut stores = p.state().wants_finished_stored();
        s.flag("tracks.store_finished", &mut stores, true);
        p.studio.want_finished_stored(stores);
        let mut gas = p.gas_by_itself.get();
        s.flag("tracks.gas_by_itself", &mut gas, false);
        p.gas_by_itself.set(gas);
        let mut fewer = p.fewer_pixels.get();
        s.flag("tracks.fewer_pixels", &mut fewer, true);
        p.fewer_pixels.set(fewer);
        let mut is_short = p.state().wants_short_countdown();
        s.flag("tracks.short_countdown", &mut is_short, true);
        p.studio.want_short_countdown(is_short);
        let mut against = p.state().against();
        const RACED: [(&str, Against); 3] = [
            ("my_best", Against::MyBest),
            ("gold", Against::Gold),
            ("nobody", Against::Nobody),
        ];
        s.one_of("tracks.race", &mut against, Against::MyBest, &RACED);
        p.studio.set_against(against);
        if matches!(p.versus, GhostKey::Medal(_)) {
            s.one_of("tracks.against", &mut p.versus, MEDALS[1].1, &MEDALS);
        } else {
            s.cannot_say("tracks.against");
        }
        self.list.choices(s);
        self.lab.choices(s);
        self.builder.choices(s);
        self.film_card.choices(s);
        let panels = [Some("tracks.list"), Some("tracks.details")];
        s.panels(panels, &mut self.panels, &mut self.width);
        if s.takes("tracks.time_of_day")
            && let Some(own) = self.opened.as_ref().map(|o| o.track.table.time_of_day)
        {
            self.set_time_of_day(self.time_chosen.unwrap_or(own));
        }
        self.screen.render_needed |= s.takes_any();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn film(
        &self,
        ctx: &egui::Context,
        order: &film::FilmOrder,
    ) -> Result<film::RaceFilm, tmds_session::Error> {
        self.race_film(ctx, order)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_unseen(&mut self) {
        self.screen.load(LOAD_BUDGET);
    }

    fn show_block(&mut self, block: &Rc<my_block::ChangedBlock>) {
        self.show_my_block(Rc::clone(block));
    }

    fn change_block(&mut self, block: tmds_core::blocks::BlockName) {
        if matches!(self.state, DataState::NotRead | DataState::Reading) {
            self.read_data();
        }
        let command = shape::change(&self.playback.state(), block);
        self.playback.studio.send(command);
    }

    fn worn_block(&self) -> Option<Rc<tmds_core::blocks::BlockFile>> {
        let worn = self.screen.picture.my_block.as_ref();
        worn.filter(|b| b.has_shape())?.file.clone()
    }

    fn wear_next(&mut self, file: &Rc<tmds_core::blocks::BlockFile>) -> bool {
        let is_done = self.wear_next_version(file);
        if is_done {
            self.take_from_the_editor(file);
        }
        is_done
    }

    fn wants_to_keep(&mut self) -> Option<Rc<tmds_core::blocks::BlockFile>> {
        self.builder.block_to_keep()
    }

    fn your_blocks(&mut self, all: &Rc<[YourBlock]>) {
        self.take_your_blocks(all);
    }

    fn wants_to_go_on(&mut self) -> Option<String> {
        self.shaper.goes_on.take()
    }

    fn edit_block(
        &mut self,
        file: &Rc<tmds_core::blocks::BlockFile>,
        item: Option<crate::library::index::Meant>,
    ) -> Result<(), String> {
        self.edit_own_block(file, item)
    }

    fn use_block(&mut self, file: &Rc<tmds_core::blocks::BlockFile>) -> Result<(), String> {
        self.use_own_block(file)?;
        // It is seen on a track, and not behind the block editor.
        self.leave_the_shaper_for_another();
        Ok(())
    }

    fn open_track(&mut self, track: TrackSource) -> bool {
        if matches!(self.state, DataState::NotRead | DataState::Reading) {
            self.read_data();
        }
        self.leave_the_builder_for_another();
        self.open_no_last_built();
        if track.layout.is_some() {
            return self.open_layout(track);
        }
        self.own.leave();
        self.open(track);
        self.reveal = true;
        true
    }

    fn open_laid_out(
        &mut self,
        track: TrackSource,
        layout: &tmds_core::ghosts::TrackLayout,
    ) -> bool {
        self.show_laid_out(track, layout)
    }

    fn pick_a_track(&mut self, ui: &mut egui::Ui, medals: bool) -> bool {
        self.pick_page(ui, medals)
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        self.settings_part(ui);
    }

    fn is_behind_the_builder(&mut self, place: &str, for_building: bool) -> bool {
        // Where no track was open before, there is nothing to go back to but the place.
        let goes_there = for_building || self.builder.is_first();
        self.builder.set_behind(goes_there.then_some(place));
        self.builder.has_been_left()
    }

    fn your_tracks(&mut self, ui: &mut egui::Ui) -> Option<bool> {
        self.your_tracks_part(ui)
    }

    fn best_ones(&mut self, all: &Rc<std::collections::HashMap<TrackSource, tmds_session::Score>>) {
        self.take_best_ones(all);
    }

    fn picture_of(&self, track: &TrackSource) -> Option<egui::TextureHandle> {
        self.small_picture(track)
    }

    fn make_a_picture(&mut self, ctx: &egui::Context, of: &[TrackSource]) -> bool {
        self.makes_a_picture(ctx, of)
    }

    fn is_about(&self) -> Option<String> {
        let is_building = self.builder.is_open() || self.shaper.is_open();
        self.open_name().filter(|_| !is_building)
    }

    fn goes_on(&mut self, ctx: &egui::Context) -> Option<GoesOn> {
        self.goes_on_with(ctx)
    }

    fn goes_on_now(&mut self) {
        self.build_on_the_last();
    }

    fn set_saves(&mut self, saves: &[OpenSave], arrived: Option<u32>) -> bool {
        self.replace_saves(saves, arrived);
        true
    }

    fn save_request(&mut self) -> Option<SaveRequest> {
        self.own.request.take()
    }

    fn hide(&mut self) {
        self.sound.hide();
        self.screen.hide();
    }

    #[cfg(any(target_arch = "wasm32", test))]
    fn back(&mut self, does: bool) -> bool {
        self.closes_the_last(does)
    }

    #[cfg(any(target_arch = "wasm32", test))]
    fn back_deep(&mut self) -> usize {
        self.closes_one_after_the_other()
    }

    fn beside(&mut self, ui: &mut egui::Ui) {
        let is_shown = matches!(self.state, DataState::Ready(_));
        // The builder has a layout of its own.
        let is_building = self.builder.is_open() || self.shaper.is_open();
        if is_shown && !self.is_driving() && !self.is_editing() && !is_building {
            self.ways(ui);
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
        self.begin_lab(ui);
        // First: what else has come, like a save that was dropped here, waits until nobody drives.
        if self.drive_ui(ui) {
            return;
        }
        self.open_the_last_built();
        self.follow_the_editor();
        if self.shaper_ui(ui) || self.builder_ui(ui) {
            return;
        }
        self.leave_the_film_card(ui.ctx());
        self.prepare_own(ui.available_width());
        if self.selected.is_none()
            && let Some(first) = TrackSource::parse(&self.last_track)
        {
            self.open(first);
            self.reveal = true;
        }
        self.take_camera();
        self.open_list_if_asked();
        let held = crate::phone::held(ui.ctx());
        if held != Held::No && !self.is_editing() {
            return self.on_phone(ui, held);
        }
        if self.is_editing() && crate::phone::is_too_low_to_edit(ui.ctx()) {
            return self.turn_to_edit(ui);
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
        self.screen.load(LOAD_BUDGET);
        if self.screen.picture.loading.is_some() && !self.screen.device_lost() {
            ui.ctx().request_repaint();
        }
        if covers {
            // The race waits meanwhile, as it does behind another view.
            self.sound.hide();
            self.step_ghosts(ui.ctx());
            if panels.info {
                self.info(ui);
            }
            return;
        }
        self.ghost_frame(ui);
        if self.has_lab() {
            self.lab_side(ui);
        } else if panels.info {
            egui::Panel::right("tracks_info")
                .resizable(true)
                .default_size(300.0)
                .show(ui, |ui| self.info(ui));
        }
        // On a phone the editor and the picture need all the room there is.
        if !(self.is_editing() && crate::viewers::on_a_phone(ui)) {
            egui::Panel::top("tracks_controls").show(ui, |ui| self.controls(ui));
        }
        self.picture_and_cards(ui);
    }
}

impl TracksView {
    /// What is left of the view: the picture, and what lies over it.
    fn picture_and_cards(&mut self, ui: &mut egui::Ui) {
        if let Some(e) = &self.open_error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("This track cannot be shown: {e}"),
            );
        }
        let failed = self.screen.picture.stage().map_or(0, Stage::failed);
        if failed > 0 {
            ui.colored_label(ui.visuals().warn_fg_color, missing_models(failed));
        }
        self.my_block_line(ui);
        let rect = ui.available_rect_before_wrap();
        self.viewport(ui);
        self.sound_over(ui, rect);
        self.film_over(ui, rect);
        drive::tell_picture_place(ui, rect, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_models_are_counted_in_words() {
        assert!(missing_models(1).starts_with("1 model of this track could not be shown and is"));
        assert!(missing_models(3).starts_with("3 models of this track could not be shown and are"));
    }
}
