//! The app: entry list on the left, info and the selected file's tabs (viewers, hex) in the middle,
//! status bar (active wgpu backend, load timings) at the bottom.

#[cfg(all(test, not(target_arch = "wasm32")))]
use std::collections::BTreeMap;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};

use crate::data_source::human_size;
use crate::files::Files;
use crate::films::Films;
use crate::host::Host;
use crate::library::Library;
use crate::loader::{LoadTimings, Loader};
use crate::phone::Held;
use crate::site::News;
use crate::viewers::SourceView;
use flow::Desk;
#[cfg(not(target_arch = "wasm32"))]
use flow::Page;

/// Kept drives when a game is closed.
#[path = "drives.rs"]
mod drives;
/// `--film`.
#[cfg(not(target_arch = "wasm32"))]
#[path = "films/at_start.rs"]
mod film_at_start;
/// What happens with files: opening, keeping, closing, forgetting.
#[path = "library/flow.rs"]
mod flow;
pub use flow::into_game::TITLE as INTO_THE_GAME;
/// Blocks that are changed here, on their way into the library.
#[path = "library/made_blocks.rs"]
mod made_blocks;
/// Programs that join.
#[cfg(not(target_arch = "wasm32"))]
#[path = "programs.rs"]
mod programs;

/// With what a start tries to draw.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Graphics {
    /// Vulkan and nothing else, on a real graphics card. That takes half as long as [`Graphics::Any`].
    Vulkan,
    /// Whatever there is: everything is started and compared (on Windows Vulkan, DirectX 12 and OpenGL).
    Any,
}

/// wgpu setup. [`Graphics::Any`] are egui-wgpu's defaults, which also go by the variables `WGPU_...`.
#[cfg(not(target_arch = "wasm32"))]
pub fn wgpu_options(graphics: Graphics) -> egui_wgpu::WgpuConfiguration {
    use std::sync::Arc;

    let mut options = egui_wgpu::WgpuConfiguration::default();
    if let (Graphics::Vulkan, egui_wgpu::WgpuSetup::CreateNew(setup)) =
        (graphics, &mut options.wgpu_setup)
    {
        setup.instance_descriptor.backends = wgpu::Backends::VULKAN;
        setup.native_adapter_selector = Some(Arc::new(|adapters, surface| {
            let can_show = |a: &&wgpu::Adapter| surface.is_none_or(|s| a.is_surface_supported(s));
            let all = adapters.iter().filter(can_show);
            let ranked = all.filter_map(|a| Some((rank(a.get_info().device_type)?, a)));
            // The first of the best, as the system lists them.
            let best = ranked.min_by_key(|(rank, _)| *rank);
            best.map(|(_, a)| a.clone())
                .ok_or_else(|| "no graphics card with Vulkan".to_owned())
        }));
    }
    options
}

/// Which one is taken: a card of its own first. `None`: not with Vulkan alone. A processor that draws is the last resort, and with something
/// else there may be a real card.
#[cfg(not(target_arch = "wasm32"))]
fn rank(kind: wgpu::DeviceType) -> Option<u8> {
    match kind {
        wgpu::DeviceType::DiscreteGpu => Some(0),
        wgpu::DeviceType::IntegratedGpu => Some(1),
        wgpu::DeviceType::VirtualGpu => Some(2),
        wgpu::DeviceType::Other => Some(3),
        wgpu::DeviceType::Cpu => None,
    }
}

/// Starts with Vulkan, and with everything if that cannot be. `has_begun`: the app was there, so whatever ended it is no matter of the start.
/// `is_chosen`: somebody has said with what to draw.
///
/// # Errors
/// What the last try has said.
#[cfg(not(target_arch = "wasm32"))]
pub fn start_with<E>(
    is_chosen: bool,
    has_begun: impl Fn() -> bool,
    mut run: impl FnMut(Graphics) -> Result<(), E>,
) -> Result<(), E> {
    // Elsewhere there is only one to choose from.
    if is_chosen || !cfg!(any(windows, target_os = "linux")) {
        return run(Graphics::Any);
    }
    match run(Graphics::Vulkan) {
        Err(_) if !has_begun() => {
            say("there is no Vulkan here that can be used: trying everything else");
            run(Graphics::Any)
        }
        done => done,
    }
}

/// Whether one of wgpu's own variables says with what to draw.
#[cfg(not(target_arch = "wasm32"))]
pub fn graphics_are_chosen() -> bool {
    ["WGPU_BACKEND", "WGPU_POWER_PREF", "WGPU_ADAPTER_NAME"]
        .iter()
        .any(|v| std::env::var_os(v).is_some())
}

/// wgpu setup.
///
/// Web: WebGPU only (the `webgl` feature is not compiled in). The page checks for WebGPU before
/// loading the app and shows an HTML notice when it is missing (`index.html`). The device asks
/// for `Limits::default()`, the limits every WebGPU implementation must offer.
#[cfg(target_arch = "wasm32")]
pub fn wgpu_options() -> egui_wgpu::WgpuConfiguration {
    use std::sync::Arc;

    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = wgpu::Backends::BROWSER_WEBGPU;
    setup.device_descriptor = Arc::new(|_adapter: &wgpu::Adapter| wgpu::DeviceDescriptor {
        label: Some("tmds-app device"),
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    });
    egui_wgpu::WgpuConfiguration {
        wgpu_setup: setup.into(),
        ..Default::default()
    }
}

/// Short name of the active backend, as the status bar shows it.
pub fn backend_name(backend: wgpu::Backend) -> String {
    match backend {
        wgpu::Backend::BrowserWebGpu => "WebGPU".to_owned(),
        wgpu::Backend::Gl => "OpenGL".to_owned(),
        wgpu::Backend::Vulkan => "Vulkan".to_owned(),
        wgpu::Backend::Dx12 => "DX12".to_owned(),
        wgpu::Backend::Metal => "Metal".to_owned(),
        other => format!("{other:?}"),
    }
}

/// What to show once the files given on the command line have loaded (native only): `tmds-app FILE [SAVE] [--view NAME
/// [--select ITEM]] [--ghosts MEDALS] [--time SECONDS] [--open PATH] [--tab N]`.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Startup {
    /// A second file, the save.
    pub save: Option<std::path::PathBuf>,
    /// A whole-ROM view by its title (`Blocks`, case-insensitive), or `Files` for the game's files. Without it a
    /// ROM opens on its tracks, or on the files when `open` or `tab` ask for one.
    pub view: Option<String>,
    /// What to show in that view: a track (`sta/easy/0`), a track of a save by its slot (`save/3`, `s2/3`), a block
    /// (`sta/0x07`), a car's skin (`desert/3`), a picture (`Main menu`), a sound (`Horn 3`) or a text (by name, or a word
    /// in it).
    pub select: Option<String>,
    /// The ghosts to show on that track, by medal (`gold,silver`): the camera is behind the first.
    pub ghosts: Option<String>,
    /// The race time they are shown at, in seconds.
    pub time: Option<f64>,
    /// A path in the source's entry list (case-insensitive), selected in the file browser.
    pub open: Option<String>,
    /// The selected file's tab, 0-based; the hex view comes after the viewers.
    pub tab: Option<usize>,
    /// Save the race as a film, and close.
    pub film: Option<film_at_start::Task>,
}

#[cfg(not(target_arch = "wasm32"))]
pub use film_at_start::exit_code as film_exit_code;

#[cfg(not(target_arch = "wasm32"))]
impl Startup {
    pub const USAGE: &'static str = "usage: tmds-app [FILE [SAVE]] [--view NAME [--select ITEM]] [--ghosts MEDALS] [--time SECONDS] [--film FILE [--film-with JSON]] [--open PATH] [--tab N]";

    /// Splits the command line (without the program name) into the file to open and the startup options. No message, here or
    /// when the options are applied, repeats what was typed: it can be a path in the wrong place.
    ///
    /// # Errors
    /// A message for an unknown option, a missing or malformed value, or a third file. Without a file the options are for the game
    /// that is kept.
    pub fn from_args(
        mut args: impl Iterator<Item = std::ffi::OsString>,
    ) -> Result<(Option<std::path::PathBuf>, Self), String> {
        let mut file = None;
        let mut startup = Self::default();
        let (mut film, mut film_with) = (None, None);
        while let Some(arg) = args.next() {
            match arg.to_str() {
                // Its folder can have any name.
                Some("--film") => {
                    let path = args.next().map(std::path::PathBuf::from);
                    film = Some(path.ok_or("--film needs a value")?);
                }
                Some(
                    flag @ ("--view" | "--select" | "--ghosts" | "--time" | "--open" | "--tab"
                    | "--film-with"),
                ) => {
                    let value = args
                        .next()
                        .and_then(|v| v.into_string().ok())
                        .ok_or_else(|| format!("{flag} needs a value"))?;
                    match flag {
                        "--view" => startup.view = Some(value),
                        "--select" => startup.select = Some(value),
                        "--ghosts" => startup.ghosts = Some(value),
                        "--time" => {
                            let seconds = value.parse().ok().filter(|t: &f64| t.is_finite());
                            let bad = || "--time: not a number of seconds".to_owned();
                            startup.time = Some(seconds.ok_or_else(bad)?);
                        }
                        "--open" => startup.open = Some(value),
                        "--film-with" => film_with = Some(value),
                        _ => {
                            startup.tab = Some(
                                value
                                    .parse()
                                    .map_err(|_| "--tab: not a tab number".to_owned())?,
                            );
                        }
                    }
                }
                Some(flag) if flag.starts_with("--") => {
                    let flag = flag.split('=').next().unwrap_or("");
                    return Err(format!("unknown option {flag}"));
                }
                _ if file.is_none() => file = Some(std::path::PathBuf::from(arg)),
                _ if startup.save.is_none() => startup.save = Some(std::path::PathBuf::from(arg)),
                _ => return Err("more than a ROM and a save given".to_owned()),
            }
        }
        if startup.select.is_some() && startup.view.is_none() {
            return Err("--select needs --view".to_owned());
        }
        if (startup.ghosts.is_some() || startup.time.is_some()) && startup.select.is_none() {
            return Err("--ghosts and --time need --view Tracks and --select".to_owned());
        }
        match (film, film_with) {
            (Some(path), with) => {
                if startup.select.is_none() {
                    return Err("--film needs --view Tracks and --select".to_owned());
                }
                startup.film = Some(film_at_start::Task::new(path, with.as_deref())?);
            }
            (None, Some(_)) => return Err("--film-with needs --film".to_owned()),
            (None, None) => {}
        }
        Ok((file, startup))
    }
}

/// The index of the view called `title` (any case).
fn view_named(titles: &[&str], title: &str) -> Option<usize> {
    titles.iter().position(|t| t.eq_ignore_ascii_case(title))
}

/// The error line after the startup options: the reason there was before, then what they could not find.
#[cfg(not(target_arch = "wasm32"))]
fn with_problems(reason: Option<String>, problems: &[String]) -> Option<String> {
    let problems = (!problems.is_empty()).then(|| problems.join("; "));
    match (reason, problems) {
        (Some(r), Some(p)) => Some(format!("{r} {p}")),
        (r, p) => r.or(p),
    }
}

/// Which view the startup options ask for: `None` = the file browser. `current` is what is shown without them.
#[cfg(not(target_arch = "wasm32"))]
fn startup_mode(
    titles: &[&str],
    current: Option<usize>,
    startup: &Startup,
) -> Result<Option<usize>, String> {
    match &startup.view {
        // Its button used to be called "Files".
        Some(v)
            if ["Files", flow::FILES_VIEW]
                .iter()
                .any(|t| v.eq_ignore_ascii_case(t)) =>
        {
            Ok(None)
        }
        // The ROM could not be read or is another one, which has been said.
        Some(_) if titles.is_empty() => Err("--view: no ROM is open".to_owned()),
        Some(v) => view_named(titles, v)
            .map(Some)
            .ok_or_else(|| format!("--view: no such view ({})", titles.join(", "))),
        // A file or a tab is in the file browser.
        None if startup.open.is_some() || startup.tab.is_some() => Ok(None),
        None => Ok(current),
    }
}

pub struct TmdsApp {
    /// The session, and what it needs of the world.
    host: Host,
    loader: Loader,
    /// Startup options, applied once the command-line file has loaded.
    #[cfg(not(target_arch = "wasm32"))]
    startup: Option<Startup>,
    /// The game's files, for the view "Game files".
    files: Option<Files>,
    last_load: Option<LoadTimings>,
    error: Option<String>,
    backend: String,
    adapter: String,
    /// The app's wgpu state, handed to viewers that draw with the GPU.
    render_state: Option<egui_wgpu::RenderState>,
    /// Uncaptured GPU errors and device loss (handlers installed at start), shown in the status bar.
    gpu_health: Option<tmds_render::GpuHealth>,
    /// The latest uncaptured GPU errors (at most a few) and how many more there were.
    gpu_errors: Vec<String>,
    gpu_errors_dropped: usize,
    #[cfg(target_arch = "wasm32")]
    has_told_of_loss: bool,
    /// Whole-ROM views ([`viewers::SOURCE_VIEWS`]), built when the supported ROM loads.
    source_views: Vec<Box<dyn SourceView>>,
    /// The mode shown: `None` = the file browser, `Some(i)` = `source_views[i]`.
    mode: Option<usize>,
    /// What somebody has left to change a block, and whether the editor has been open since.
    block_from: Option<(CameFrom, bool)>,
    made_blocks: made_blocks::MadeBlocks,
    /// What is open, what is kept, and which page is shown.
    desk: Desk,
    #[cfg(not(target_arch = "wasm32"))]
    programs: programs::Programs,
    /// The film that is being made. It goes on whatever is shown.
    films: Films,
    /// Whether somebody was at the wheel in the last turn.
    drove: bool,
    #[cfg(not(target_arch = "wasm32"))]
    film_at_start: film_at_start::AtStart,
}

/// Where somebody was before they have changed a block.
#[derive(Clone, Copy)]
enum CameFrom {
    View(usize),
    Page(flow::Page),
}

/// For the log (in a browser its console) and natively the terminal. Never a file's name or folder, nor anything out of a
/// save: both can be personal.
fn say(text: &str) {
    log::info!("{text}");
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("tmds-app: {text}");
}

/// Longer than a start takes, also on a slow computer.
#[cfg(not(target_arch = "wasm32"))]
pub const SLOW_START: std::time::Duration = std::time::Duration::from_secs(3);

/// Says what a slow start is waiting for. There is no window before the graphics driver is ready, and on a computer that is busy with its
/// graphics card that has taken two minutes. Until what is given back is dropped.
#[cfg(not(target_arch = "wasm32"))]
pub fn say_if_slow(after: std::time::Duration) -> std::sync::mpsc::Sender<()> {
    tell_if_slow(after, || {
        say("Starting the graphics… The graphics card is busy, so this takes longer than usual.");
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn tell_if_slow(
    after: std::time::Duration,
    tell: impl FnOnce() + Send + 'static,
) -> std::sync::mpsc::Sender<()> {
    use std::sync::mpsc::{RecvTimeoutError, channel};
    let (ready, wait) = channel();
    std::thread::spawn(move || {
        if wait.recv_timeout(after) == Err(RecvTimeoutError::Timeout) {
            tell();
        }
    });
    ready
}

/// Uncaptured GPU errors kept for the status bar.
const MAX_SHOWN_GPU_ERRORS: usize = 4;

impl TmdsApp {
    pub fn new(cc: &eframe::CreationContext<'_>, library: Library) -> Self {
        crate::phone::is_patient(&cc.egui_ctx);
        let (backend, adapter) = match &cc.wgpu_render_state {
            Some(rs) => {
                let info = rs.adapter.get_info();
                (backend_name(info.backend), info.name)
            }
            None => ("none".to_owned(), String::new()),
        };
        // GPU errors nothing else catches, and device loss, become a status-bar message instead of a panic.
        let gpu_health = cc
            .wgpu_render_state
            .as_ref()
            .map(|rs| crate::model_view::install_gpu(rs, &cc.egui_ctx));
        say(&format!("wgpu backend {backend} ({adapter})"));

        #[cfg(not(test))]
        let host = Host::new(&cc.egui_ctx);
        #[cfg(test)]
        let host = Host::here(&cc.egui_ctx);

        Self {
            host,
            loader: Loader::default(),
            #[cfg(not(target_arch = "wasm32"))]
            startup: None,
            files: None,
            last_load: None,
            error: None,
            backend,
            adapter,
            render_state: cc.wgpu_render_state.clone(),
            gpu_health,
            gpu_errors: Vec::new(),
            gpu_errors_dropped: 0,
            #[cfg(target_arch = "wasm32")]
            has_told_of_loss: false,
            source_views: Vec::new(),
            mode: None,
            block_from: None,
            made_blocks: made_blocks::MadeBlocks::default(),
            desk: Desk::new(library, &cc.egui_ctx),
            #[cfg(not(target_arch = "wasm32"))]
            programs: programs::Programs::default(),
            films: Films::default(),
            drove: false,
            #[cfg(not(target_arch = "wasm32"))]
            film_at_start: film_at_start::AtStart::default(),
        }
    }

    /// Native: start loading the files given on the command line; `startup` is applied when they have loaded.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_initial_file(
        mut self,
        ctx: &egui::Context,
        path: Option<std::path::PathBuf>,
        startup: Startup,
    ) -> Self {
        let is_given = path.is_some();
        if let Some(path) = path {
            self.loader.load_path(ctx, path);
            if let Some(save) = &startup.save {
                self.loader.load_path(ctx, save.clone());
            }
            // They are opened for this run, and never kept.
            self.desk.by_hand_from = self.loader.next_number();
        }
        // Without a file they are for the game that is kept.
        if startup.film.is_some() {
            self.film_at_start = film_at_start::AtStart::Starting(None);
        }
        if is_given || startup != Startup::default() {
            self.startup = Some(startup);
        }
        self
    }

    /// Shows what the startup options ask for; anything not found becomes the error line (and stderr).
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_startup(&mut self, startup: &Startup) {
        // Why the file was not accepted; selecting an entry clears it.
        let reason = self.error.take();
        let mut problems = Vec::new();
        // A single file that was given is on top of the game that is kept.
        let single = self.desk.page == Page::Single;
        let files = match &mut self.desk.single {
            Some(s) if single => Some(&mut s.files),
            _ => self.files.as_mut(),
        };
        if let Some(path) = &startup.open {
            match files.as_ref().and_then(|f| f.find(path)) {
                Some(i) => problems.extend(files.and_then(|f| {
                    f.select(i);
                    f.error.take()
                })),
                None => problems.push("--open: no such entry in the file".to_owned()),
            }
        }
        if let Some(tab) = startup.tab {
            let files = match &mut self.desk.single {
                Some(s) if single => Some(&mut s.files),
                _ => self.files.as_mut(),
            };
            if !files.is_some_and(|f| f.show_tab(tab)) {
                problems.push(format!("--tab {tab}: the selected file has no such tab"));
            }
        }
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        match startup_mode(&titles, self.mode, startup) {
            Ok(_) if single && startup.view.is_none() => {}
            Ok(mode) => {
                self.mode = mode;
                self.desk.page = Page::Views;
                let view = mode.and_then(|i| self.source_views.get_mut(i));
                match (&startup.select, view) {
                    (Some(name), Some(v)) => {
                        if let Err(e) = v.select(name) {
                            problems.push(format!("--select: {e}"));
                        } else if (startup.ghosts.is_some() || startup.time.is_some())
                            && let Err(e) = v.ghosts(startup.ghosts.as_deref(), startup.time)
                        {
                            problems.push(format!("--ghosts, --time: {e}"));
                        }
                    }
                    (Some(_), None) => {
                        problems.push("--select: the file browser uses --open".to_owned());
                    }
                    (None, _) => {}
                }
            }
            Err(e) => problems.push(e),
        }
        if !problems.is_empty() {
            say(&problems.join("; "));
        }
        if let Some(task) = &startup.film {
            self.film_at_start = film_at_start::AtStart::new(task, &problems);
        }
        self.error = with_problems(reason, &problems);
    }

    /// Moves newly recorded uncaptured GPU errors into the status bar's list (bounded).
    fn poll_gpu_health(&mut self) {
        let Some(h) = &self.gpu_health else { return };
        // In a browser nothing that the app draws can be seen any more, so the page says it.
        #[cfg(target_arch = "wasm32")]
        if let Some(lost) = h.device_lost()
            && !std::mem::replace(&mut self.has_told_of_loss, true)
        {
            crate::web::graphics_lost(&lost.to_string());
        }
        let (errors, dropped) = h.take_errors();
        for e in errors {
            log::error!("GPU error: {e}");
            self.gpu_errors.push(e);
        }
        self.gpu_errors_dropped += dropped;
        if self.gpu_errors.len() > MAX_SHOWN_GPU_ERRORS {
            let excess = self.gpu_errors.len() - MAX_SHOWN_GPU_ERRORS;
            self.gpu_errors.drain(..excess);
            self.gpu_errors_dropped += excess;
        }
    }

    /// What a phone's "back" does: it closes what is open, the last first, or pauses the race. Whether there is something. `does`: do it.
    #[cfg(any(target_arch = "wasm32", test))]
    fn back(&mut self, ctx: &egui::Context, does: bool) -> bool {
        if crate::phone::has_mouse(ctx) {
            return false;
        }
        if egui::Popup::is_any_open(ctx) {
            if does {
                egui::Popup::close_all(ctx);
            }
            return true;
        }
        if crate::model_view::save_card::back(ctx, does) || self.leaves_page(does) {
            return true;
        }
        let shown = self.mode.and_then(|i| self.source_views.get_mut(i));
        shown.is_some_and(|v| v.back(does))
    }

    #[cfg(target_arch = "wasm32")]
    fn goes_back(&mut self, ctx: &egui::Context) {
        for _ in 0..crate::back_web::was_pressed() {
            self.back(ctx, true);
        }
        crate::back_web::is_open(self.back_deep(ctx));
    }

    /// How many times "back" has something to close, one after the other, as far as each needs an entry of its own in the browser's history.
    #[cfg(any(target_arch = "wasm32", test))]
    fn back_deep(&mut self, ctx: &egui::Context) -> usize {
        if crate::phone::has_mouse(ctx) {
            return 0;
        }
        let over = [
            egui::Popup::is_any_open(ctx),
            crate::model_view::save_card::back(ctx, false),
        ];
        let over = over.into_iter().filter(|is| *is).count();
        let pages = self.pages_deep(self.desk.page);
        // Out of the block editor it goes on to the page from which somebody went there.
        let behind = match self.block_from {
            Some((CameFrom::Page(page), true)) if pages == 0 => self.pages_deep(page),
            _ => 0,
        };
        let shown = self.mode.and_then(|i| self.source_views.get_mut(i));
        let shown = shown.filter(|_| pages == 0);
        over + pages + behind + shown.map_or(0, |v| v.back_deep())
    }

    /// Somebody has asked for it on the page of a changed block.
    fn show_block_on_track(&mut self, ctx: &egui::Context) {
        if let Some(file) = (self.desk.single.as_mut()).and_then(|s| s.files.wants_use()) {
            self.use_block(&file);
            ctx.request_repaint();
        }
        if let Some(file) = (self.desk.single.as_mut()).and_then(|s| s.files.wants_into_game()) {
            self.block_into_game(&file);
            ctx.request_repaint();
        }
        if let Some(track) = (self.desk.single.as_mut()).and_then(|s| s.files.wants_track()) {
            self.wants_track(track);
            ctx.request_repaint();
        }
        let of_page = (self.desk.single.as_mut()).and_then(|s| s.files.wants_to_keep());
        let of_track = self.source_views.iter_mut().find_map(|v| v.wants_to_keep());
        if let Some(file) = of_page.or(of_track) {
            self.keep_from_a_track(&file);
            ctx.request_repaint();
        }
        if let Some(file) = (self.desk.single.as_mut()).and_then(|s| s.files.wants_change()) {
            let item = self.desk.kept_single().map(|i| i.meant());
            if self.edit_block(&file, item.as_ref()) {
                // The page has the version from before, and the library is where the next one will be.
                let back = match item {
                    Some(_) => {
                        self.desk.single = None;
                        flow::Page::Library
                    }
                    None => flow::Page::Single,
                };
                self.block_from = Some((CameFrom::Page(back), false));
            }
            ctx.request_repaint();
        }
        let single = self.desk.single.as_mut();
        let Some(block) = single.and_then(|s| s.files.wants_on_track()) else {
            return;
        };
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = view_named(&titles, flow::FIRST_VIEW);
        self.desk.page = flow::Page::Views;
        for v in &mut self.source_views {
            v.show_block(&block);
        }
        ctx.request_repaint();
    }

    /// Somebody wants to change a block on the page of the blocks: that is done beside the tracks. Once they are done there, they are where they came from.
    fn change_a_block(&mut self, ctx: &egui::Context) {
        let wanted = self.source_views.iter_mut();
        if let Some(block) = wanted.filter_map(|v| v.wants_to_change()).last() {
            let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
            let from = self.mode;
            self.mode = view_named(&titles, flow::FIRST_VIEW);
            for v in &mut self.source_views {
                v.change_block(block);
            }
            self.block_from = from.map(|from| (CameFrom::View(from), false));
            ctx.request_repaint();
            return;
        }
        let before = self.source_views.iter_mut();
        if let Some(id) = before.filter_map(|v| v.wants_to_go_on()).last() {
            self.want(id, flow::Want::Change);
            ctx.request_repaint();
        }
        let Some((from, was_open)) = self.block_from else {
            return;
        };
        let is_open = {
            let studio = self.host.studio();
            let s = studio.read();
            s.building.blocks.open().is_some()
        };
        if is_open {
            self.block_from = Some((from, true));
        } else if was_open {
            self.block_from = None;
            // Not if something else is on the screen by now.
            let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
            if self.mode == view_named(&titles, flow::FIRST_VIEW)
                && self.desk.page == flow::Page::Views
            {
                match from {
                    CameFrom::View(view) => self.mode = Some(view),
                    CameFrom::Page(page) => self.desk.page = page,
                }
                ctx.request_repaint();
            }
        }
    }

    /// Whether the line at the bottom says more than how things are.
    fn has_something_to_say(&self) -> bool {
        let of_files = self.files.as_ref().and_then(|f| f.error.as_ref());
        let lost = self.gpu_health.as_ref().and_then(|h| h.device_lost());
        self.error.is_some()
            || lost.is_some()
            || of_files.is_some()
            || self.films.has_a_line()
            || self.loader.progress().is_some()
            || !self.gpu_errors.is_empty()
    }

    /// Once ever, after somebody's first drive with their thumbs: that there can be more room for it.
    fn tell_of_installing(&mut self, ctx: &egui::Context) {
        let drives = self.host.studio().read().drive.is_on();
        let has_driven = std::mem::replace(&mut self.drove, drives) && !drives;
        if has_driven && crate::touch::is_used(ctx) {
            self.offer_to_install(ctx);
        }
    }

    fn tell_of_link(&mut self, ctx: &egui::Context) {
        if crate::site::take_link(ctx) {
            let text = "This link needs a newer version of the toolkit. As soon as it is there, a line at the bottom of the window says so.";
            self.notice(text.into(), true, None);
        }
    }

    /// That there is a new version, and the way to it. It stays until somebody has taken it, so on a phone's side it is in the column of the menu: a line of
    /// its own would take a third of the picture there.
    fn news(&self, ui: &mut egui::Ui) {
        let news = crate::site::now(ui.ctx()).news;
        if news != News::No && self.host.is_at_ease() {
            ui.horizontal_wrapped(|ui| {
                let (text, button) = match news {
                    News::Stuck => ("A new version can't be stored here.", "Fetch it anew"),
                    News::NoNetwork => ("That did not work. Is there a network?", "Fetch it anew"),
                    _ => ("A new version is ready.", "Reload"),
                };
                let is_column = crate::phone::held(ui.ctx()) == Held::Lying;
                ui.label(match news {
                    News::NoNetwork if is_column => "No network?",
                    _ if is_column => "New version:",
                    _ => text,
                });
                let is_clicked = ui.button(button).clicked();
                // Whoever has unticked the box begins from the start.
                if self.files.is_some() && !self.desk.library.keeps() {
                    ui.weak("Your game isn't kept, so you add it again then.");
                }
                match news {
                    _ if !is_clicked => {}
                    News::Stuck | News::NoNetwork => crate::site::fetch_anew(),
                    _ => flow::reload(),
                }
            });
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        self.films.line(ui);
        if crate::phone::held(ui.ctx()) != Held::Lying {
            self.news(ui);
        }
        ui.horizontal(|ui| {
            let progress = self.loader.progress();
            let busy = progress.is_some();
            if let Some(progress) = progress {
                ui.spinner();
                ui.label(progress);
                if self.loader.can_cancel()
                    && ui
                        .button("Cancel")
                        .on_hover_text("Give up this file")
                        .clicked()
                {
                    self.loader.cancel(ui.ctx());
                    self.after_loading(&ui.ctx().clone());
                }
                ui.separator();
            }
            let is_phone = crate::phone::held(ui.ctx()) != Held::No;
            #[cfg(not(target_arch = "wasm32"))]
            if !is_phone {
                self.programs_button(ui);
                ui.separator();
            }
            if !is_phone {
                ui.label(format!("Renderer: wgpu / {}", self.backend))
                    .on_hover_text(&self.adapter);
            }
            if busy || is_phone {
                // Said already.
            } else if let Some(took) = self.desk.from_library {
                ui.separator();
                let ms = took.as_secs_f64() * 1e3;
                ui.label(format!("Your game came out of the library in {ms:.0} ms"));
            } else if let Some(t) = &self.last_load {
                ui.separator();
                ui.label(format!(
                    "Last load: {} in {:.0} ms read + {:.0} ms SHA-1",
                    human_size(t.size as u64),
                    t.read.as_secs_f64() * 1e3,
                    t.hash.as_secs_f64() * 1e3
                ));
            } else if !self.desk.is_starting() {
                // Until then it may still come.
                ui.separator();
                ui.label("No file loaded");
            }
            let of_files = self.files.as_ref().and_then(|f| f.error.as_ref());
            if let Some(err) = self.error.as_ref().or(of_files) {
                ui.separator();
                ui.colored_label(ui.visuals().error_fg_color, err);
            }
            if let Some(lost) = self.gpu_health.as_ref().and_then(|h| h.device_lost()) {
                ui.separator();
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("GPU device lost ({lost}): reload the app"),
                );
            }
            if gpu_errors_line(ui, &self.gpu_errors, self.gpu_errors_dropped) {
                self.gpu_errors.clear();
                self.gpu_errors_dropped = 0;
            }
        });
    }
}

/// One button for each view, and the file browser's. `shown`: `Some(None)` is the file browser, `None` another page. Whether one was
/// clicked, be it the one that is shown.
fn mode_buttons<'a>(
    ui: &mut egui::Ui,
    shown: &mut Option<Option<usize>>,
    titles: impl Iterator<Item = &'a str>,
) -> bool {
    let titles = titles.enumerate().map(|(i, t)| (Some(i), t));
    let mut clicked = false;
    for (mode, title) in titles.chain([(None, flow::FILES_VIEW)]) {
        clicked |= ui.selectable_value(shown, Some(mode), title).clicked();
    }
    clicked
}

/// The latest uncaptured GPU error in the status bar, in what is left of its one line: a message may have many lines, and
/// a higher bar would make the picture above smaller. Returns whether it was dismissed.
fn gpu_errors_line(ui: &mut egui::Ui, errors: &[String], dropped: usize) -> bool {
    let Some(last) = errors.last() else {
        return false;
    };
    ui.separator();
    let dismissed = ui.small_button("Dismiss").clicked();
    let more = errors.len() - 1 + dropped;
    let more = if more > 0 {
        format!(" (+{more} more)")
    } else {
        String::new()
    };
    let first = last.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let text = egui::RichText::new(format!("GPU error{more}: {first}"));
    ui.add(egui::Label::new(text.color(ui.visuals().error_fg_color)).truncate())
        .on_hover_text(errors.join("\n\n"));
    dismissed
}

impl Drop for TmdsApp {
    fn drop(&mut self) {
        crate::model_view::forget_shared_gpu();
    }
}

impl eframe::App for TmdsApp {
    /// Before every pass of the UI, and without one while the window is hidden.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::phone::dress(ctx);
        #[cfg(target_arch = "wasm32")]
        self.goes_back(ctx);
        self.host.turn(ctx);
        self.films.turn(ctx, &self.host);
        self.host.films = self.films.would_be_lost();
        self.tell_of_installing(ctx);
        self.tell_of_link(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.film_at_start(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.serve_programs(ctx);
            self.asks_before_closing(ctx);
            // Nothing is painted there, but a track that was built just before is stored all the same.
            if crate::widgets::window_is_hidden(ctx) {
                self.follow_unseen(ctx);
                self.follow_made_blocks(ctx);
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on_exit(&mut self) {
        self.host.stop_programs();
        self.store_the_last();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(not(target_arch = "wasm32"))]
        self.closing_line(&ctx);
        let full = ui.max_rect();
        crate::sounds::has_clicked(&ctx);
        self.handle_input(&ctx);
        self.follow_made_blocks(&ctx);
        self.poll_gpu_health();

        // Here also while somebody drives by touch: programs are there or not whoever drives how, and fields that moved with every pause would be under no thumb.
        #[cfg(not(target_arch = "wasm32"))]
        self.programs_line(ui);
        // Whoever drives on a phone needs all of it, unless something has gone wrong: at once if nothing can be drawn, else when the race stands.
        let lost = self.gpu_health.as_ref().and_then(|h| h.device_lost());
        let is_raced = match crate::touch::has_the_window(&ctx) {
            Some(stands) => lost.is_none() && !(stands && self.has_something_to_say()),
            None => false,
        };
        if is_raced {
            // Over the picture: with the bars it would get smaller just when somebody has finished.
            self.over_the_race(ui);
        } else {
            self.bars(ui);
        }
        self.hide_others();
        // On a phone the line is only there if it says something: a new version, too.
        let is_below = crate::phone::held(&ctx) != Held::Lying;
        let has_news =
            is_below && crate::site::now(&ctx).news != News::No && self.host.is_at_ease();
        let says = has_news || self.has_something_to_say();
        if !is_raced && (says || crate::phone::held(&ctx) == Held::No) {
            egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        }
        self.page(ui);
        #[cfg(not(target_arch = "wasm32"))]
        self.programs_card(&ctx);
        self.show_block_on_track(&ctx);
        self.change_a_block(&ctx);
        for problem in self.host.after_ui(&ctx) {
            self.notice(problem, true, None);
        }

        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop_overlay"),
            ));
            painter.rect_filled(full, 0.0, egui::Color32::from_black_alpha(160));
            painter.text(
                full.center(),
                egui::Align2::CENTER_CENTER,
                "Drop to open",
                egui::TextStyle::Heading.resolve(&ctx.global_style()),
                egui::Color32::WHITE,
            );
        }
    }
}

/// The whole app with made-up saves.
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "app_save_tests.rs"]
mod save_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewers;

    #[cfg(not(target_arch = "wasm32"))]
    /// Only a slow start is spoken of.
    #[test]
    fn a_slow_start_says_what_it_waits_for() {
        use std::time::Duration;
        let (tx, rx) = std::sync::mpsc::channel();
        let fast = tx.clone();
        let ready = tell_if_slow(Duration::from_secs(5), move || {
            let _ = fast.send("fast");
        });
        drop(ready);
        let _waiting = tell_if_slow(Duration::from_millis(20), move || {
            let _ = tx.send("slow");
        });
        // Until both threads have ended.
        let said: Vec<&str> = rx.iter().collect();
        assert_eq!(said, ["slow"]);
    }

    /// Without Vulkan the app starts all the same, once; and it is never started again after it has run.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_computer_without_vulkan_starts_with_something_else() {
        use Graphics::{Any, Vulkan};
        let tries = |is_chosen, works: &[Graphics], begins: bool| {
            let tried = std::cell::RefCell::new(Vec::new());
            let done = start_with(
                is_chosen,
                || begins,
                |g| {
                    tried.borrow_mut().push(g);
                    works.contains(&g).then_some(()).ok_or(g)
                },
            );
            (tried.into_inner(), done)
        };
        if cfg!(any(windows, target_os = "linux")) {
            assert_eq!(tries(false, &[Vulkan, Any], false), (vec![Vulkan], Ok(())));
            assert_eq!(tries(false, &[Any], false), (vec![Vulkan, Any], Ok(())));
            assert_eq!(tries(false, &[], false), (vec![Vulkan, Any], Err(Any)));
            assert_eq!(tries(false, &[], true), (vec![Vulkan], Err(Vulkan)));
        }
        assert_eq!(tries(true, &[Vulkan, Any], false), (vec![Any], Ok(())));
        // A processor that draws is not taken for a card.
        assert_eq!(rank(wgpu::DeviceType::Cpu), None);
        assert!(rank(wgpu::DeviceType::DiscreteGpu) < rank(wgpu::DeviceType::IntegratedGpu));
        let backends = |g| match wgpu_options(g).wgpu_setup {
            egui_wgpu::WgpuSetup::CreateNew(s) => s.instance_descriptor.backends,
            egui_wgpu::WgpuSetup::Existing(_) => wgpu::Backends::empty(),
        };
        assert_eq!(backends(Vulkan), wgpu::Backends::VULKAN);
        if !graphics_are_chosen() {
            assert!(backends(Any).contains(wgpu::Backends::DX12 | wgpu::Backends::GL));
        }
    }

    #[test]
    fn startup_arguments() {
        let parse = |args: &[&str]| Startup::from_args(args.iter().map(std::ffi::OsString::from));
        assert_eq!(parse(&[]), Ok((None, Startup::default())));
        let (file, s) = parse(&[
            "rom.nds",
            "--view",
            "Blocks",
            "--select",
            "sta/0x07",
            "--open",
            "vfs/a.nsbmd",
            "--tab",
            "1",
        ])
        .unwrap();
        assert_eq!(file, Some(std::path::PathBuf::from("rom.nds")));
        assert_eq!(
            s,
            Startup {
                view: Some("Blocks".to_owned()),
                select: Some("sta/0x07".to_owned()),
                open: Some("vfs/a.nsbmd".to_owned()),
                tab: Some(1),
                ..Startup::default()
            }
        );
        let track = ["rom.nds", "--view", "Tracks", "--select", "sta/easy/0"];
        let ghosts = ["--ghosts", "gold,silver", "--time", "12.5"];
        let s = parse(&[&track[..], &ghosts].concat()).unwrap().1;
        assert_eq!(
            (s.ghosts.as_deref(), s.time),
            (Some("gold,silver"), Some(12.5))
        );
        let (file, s) = parse(&[
            "rom.nds", "my.sav", "--view", "Tracks", "--select", "save/3",
        ])
        .unwrap();
        assert_eq!(file, Some(std::path::PathBuf::from("rom.nds")));
        assert_eq!(s.save, Some(std::path::PathBuf::from("my.sav")));
        assert_eq!(s.select.as_deref(), Some("save/3"));
        let film = ["--film", "out/a.mp4", "--film-with", r#"{ "rate": 30 }"#];
        let s = parse(&[&track[..], &film].concat()).unwrap().1;
        let film = s.film.expect("a film");
        assert_eq!(film.path, std::path::PathBuf::from("out/a.mp4"));
        assert_eq!(film.with["rate"], 30);
        let bad = ["--film", "a.mp4", "--film-with", "30"];
        assert!(parse(&[&track[..], &bad].concat()).is_err());
        // Without a file they are for the game that is kept.
        let (file, s) = parse(&["--view", "Blocks"]).unwrap();
        assert_eq!((file, s.view.as_deref()), (None, Some("Blocks")));
        // Options may come before the file.
        assert_eq!(parse(&["--tab", "0", "rom.nds"]).unwrap().1.tab, Some(0));
        for bad in [
            &["rom.nds", "--view"][..],
            &["rom.nds", "--tab", "x"],
            &["rom.nds", "--tab", "-1"],
            &["rom.nds", "--zoom", "2"],
            &["a.nds", "b.sav", "c.sav"],
            &["--view"],
            &["--select", "sta/easy/0"],
            &["rom.nds", "--select", "sta/easy/0"],
            &["rom.nds", "--view", "Tracks", "--select"],
            &["rom.nds", "--view", "Tracks", "--ghosts", "gold"],
            &["rom.nds", "--film", "a.mp4"],
            &["rom.nds", "--film"],
            &["rom.nds", "--film-with", "{}"],
            &[
                "rom.nds",
                "--view",
                "Tracks",
                "--select",
                "sta/easy/0",
                "--time",
                "soon",
            ],
            &[
                "rom.nds",
                "--view",
                "Tracks",
                "--select",
                "sta/easy/0",
                "--time",
                "inf",
            ],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_rom_opens_on_its_tracks_unless_told_otherwise() {
        let titles = ["Tracks", "Blocks"];
        let first = view_named(&titles, flow::FIRST_VIEW);
        assert_eq!(first, Some(0));
        let mode = |args: &[&str]| {
            let args = ["rom.nds"].iter().chain(args).map(std::ffi::OsString::from);
            let (_, s) = Startup::from_args(args).expect("arguments");
            startup_mode(&titles, first, &s)
        };
        assert_eq!(mode(&[]), Ok(Some(0)));
        assert_eq!(mode(&["--view", "blocks"]), Ok(Some(1)));
        for files in ["Files", "files", "Game files"] {
            assert_eq!(mode(&["--view", files]), Ok(None));
        }
        // A file or a tab is in the file browser...
        assert_eq!(mode(&["--open", "vfs/a.nsbmd"]), Ok(None));
        assert_eq!(mode(&["--tab", "1"]), Ok(None));
        // ... unless a view is asked for as well.
        assert_eq!(mode(&["--open", "x", "--view", "Tracks"]), Ok(Some(0)));
        assert!(mode(&["--view", "Moon"]).is_err());
        // The real registry has the view.
        assert!(
            viewers::SOURCE_VIEWS
                .iter()
                .any(|v| v.name.starts_with(flow::FIRST_VIEW))
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_gpu_error_takes_one_line_until_it_is_dismissed() {
        let mut w = crate::test_ui::Window::new(None, [500, 200]);
        let show =
            |w: &mut crate::test_ui::Window, errors: &[String], click: Option<egui::Pos2>| {
                let events = click.map_or(Vec::new(), |pos| {
                    let press = |pressed| egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    };
                    vec![egui::Event::PointerMoved(pos), press(true), press(false)]
                });
                let (mut height, mut dismissed) = (0.0, false);
                w.frame(events, |ui| {
                    let bar = egui::Panel::bottom("status").show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Renderer");
                            dismissed |= gpu_errors_line(ui, errors, 2);
                        });
                    });
                    height = bar.response.rect.height();
                });
                (height, dismissed)
            };
        for _ in 0..2 {
            show(&mut w, &[], None);
        }
        let (empty, _) = show(&mut w, &[], None);
        let long = format!(
            "Validation Error {}\n\nCaused by:\n  more",
            "words ".repeat(200)
        );
        let errors = ["first".to_owned(), long];
        for _ in 0..2 {
            show(&mut w, &errors, None);
        }
        let (full, dismissed) = show(&mut w, &errors, None);
        assert_eq!((full, dismissed), (empty, false), "the bar's height");
        assert!(
            w.text.contains("GPU error (+3 more): Validation Error"),
            "{}",
            w.text
        );
        assert!(!w.text.contains("Caused by"));
        // Somewhere along the bar is the button.
        let clicked = (0..100).any(|i| {
            let at = egui::pos2(5.0 * i as f32, 200.0 - full / 2.0 - 4.0);
            show(&mut w, &errors, Some(at)).1
        });
        assert!(clicked, "nothing dismisses it");
    }

    /// On a phone the bar takes more lines, but every view can be reached.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn every_view_can_be_reached_in_a_narrow_window() {
        let titles = viewers::SOURCE_VIEWS.iter();
        let titles: Vec<&str> = titles
            .map(|v| v.name.split(" (").next().unwrap_or_default())
            .collect();
        assert_eq!(titles.len(), 6);
        for width in [1280, 390, 320] {
            let mut w = crate::test_ui::Window::new(None, [width, 700]);
            let mut mode = None;
            let ui = |ui: &mut egui::Ui, mode: &mut Option<Option<usize>>| {
                egui::Panel::top("menu").show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let _ = ui.button("Library");
                        let _ = ui.button("+ Add file");
                        ui.separator();
                        mode_buttons(ui, mode, titles.iter().copied());
                    });
                });
            };
            for _ in 0..3 {
                w.frame(Vec::new(), |u| ui(u, &mut mode));
            }
            for (i, title) in titles.iter().enumerate() {
                w.click(title, |u| ui(u, &mut mode));
                assert_eq!(mode, Some(Some(i)), "{title} at {width}");
            }
            w.click("Game files", |u| ui(u, &mut mode));
            assert_eq!(mode, Some(None));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn startup_problems_do_not_hide_why_a_file_was_not_accepted() {
        let line = |reason: Option<&str>, problems: &[&str]| {
            let problems: Vec<String> = problems.iter().map(|p| (*p).to_owned()).collect();
            with_problems(reason.map(str::to_owned), &problems)
        };
        assert_eq!(
            line(
                Some("Not opened."),
                &["--view: no view named Tracks", "--tab 9: x"]
            )
            .as_deref(),
            Some("Not opened. --view: no view named Tracks; --tab 9: x")
        );
        assert_eq!(
            line(Some("Not opened."), &[]).as_deref(),
            Some("Not opened.")
        );
        assert_eq!(line(None, &["--open: x"]).as_deref(), Some("--open: x"));
        assert_eq!(line(None, &[]), None);
    }

    /// Every character the UI's own texts use has a glyph in egui's fonts: a missing one shows as a box (the
    /// folder emoji of the Blocks view did). Checks every non-ASCII character of the app's sources outside comments
    /// and tests, so a new one is covered too.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ui_characters_have_glyphs() {
        fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).expect("src").flatten() {
                let p = e.path();
                if p.is_dir() {
                    sources(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut used: BTreeMap<char, String> = BTreeMap::new();
        for f in &files {
            let text = std::fs::read_to_string(f).expect("source");
            let code = text.split("#[cfg(test)]\nmod tests").next().unwrap_or("");
            for line in code.lines() {
                let line = line.split("//").next().unwrap_or("");
                for c in line.chars().filter(|c| !c.is_ascii()) {
                    used.entry(c).or_insert_with(|| f.display().to_string());
                }
            }
        }
        assert!(
            used.contains_key(&'·'),
            "the scan finds characters: {used:?}"
        );
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        for style in [egui::TextStyle::Body, egui::TextStyle::Small] {
            let font = style.resolve(&ctx.global_style());
            let has = |c: char| ctx.fonts_mut(|f| f.has_glyph(&font, c));
            assert!(
                !has('\u{1F4C1}'),
                "the folder emoji is what showed as a box"
            );
            let missing: Vec<_> = used.iter().filter(|(c, _)| !has(**c)).collect();
            assert!(missing.is_empty(), "no glyph for {missing:?}");
        }
    }

    #[test]
    fn all_views_but_the_shown_one_are_hidden() {
        let hidden = |shown| -> Vec<char> {
            viewers::others(&mut ['a', 'b', 'c'], shown)
                .map(|c| *c)
                .collect()
        };
        assert_eq!(hidden(Some(1)), ['a', 'c']);
        assert_eq!(hidden(None), ['a', 'b', 'c'], "the file browser");
        assert_eq!(hidden(Some(3)), ['a', 'b', 'c'], "the hex tab");
    }
}

/// The same, painted into pictures.
#[cfg(all(test, feature = "review-renders", not(target_arch = "wasm32")))]
#[path = "app_review_renders.rs"]
mod review_renders;
