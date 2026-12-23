//! The app: entry list on the left, info and the selected file's tabs (viewers, hex) in the middle,
//! status bar (active wgpu backend, load timings) at the bottom.

use std::collections::BTreeMap;
use std::rc::Rc;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use tmds_core::save::SaveFile;

use crate::data_source::{DataSource, LoadedFile, human_size};
use crate::hex_view::HexView;
use crate::host::Host;
use crate::intake::{self, Intake};
use crate::loader::{LoadEvent, LoadTimings, Loader};
use crate::rom_source::RomSource;
use crate::viewers::{self, OpenContext, Panels, SaveRequest, SourceContext, SourceView, Viewer};

/// wgpu setup.
///
/// Native: egui-wgpu's defaults (the platform's primary backend, e.g. Vulkan or DX12).
#[cfg(not(target_arch = "wasm32"))]
pub fn wgpu_options() -> egui_wgpu::WgpuConfiguration {
    egui_wgpu::WgpuConfiguration::default()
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

struct TreeNode {
    name: String,
    /// Full path of this directory (for stable ids), or of the file.
    path: String,
    children: Vec<TreeNode>,
    /// Index into `DataSource::entries` for files.
    entry: Option<usize>,
}

fn build_tree(source: &dyn DataSource) -> Vec<TreeNode> {
    #[derive(Default)]
    struct Dir {
        dirs: BTreeMap<String, Dir>,
        files: BTreeMap<String, usize>,
    }
    fn convert(dir: Dir, prefix: &str) -> Vec<TreeNode> {
        let mut out = Vec::with_capacity(dir.dirs.len() + dir.files.len());
        for (name, sub) in dir.dirs {
            let path = format!("{prefix}{name}/");
            let children = convert(sub, &path);
            out.push(TreeNode {
                name,
                path,
                children,
                entry: None,
            });
        }
        for (name, idx) in dir.files {
            out.push(TreeNode {
                path: format!("{prefix}{name}"),
                name,
                children: Vec::new(),
                entry: Some(idx),
            });
        }
        out
    }

    let mut root = Dir::default();
    for (idx, entry) in source.entries().iter().enumerate() {
        let mut parts: Vec<&str> = entry.path.split('/').filter(|p| !p.is_empty()).collect();
        let Some(file) = parts.pop() else { continue };
        let mut dir = &mut root;
        for part in parts {
            dir = dir.dirs.entry(part.to_owned()).or_default();
        }
        dir.files.insert(file.to_owned(), idx);
    }
    convert(root, "")
}

struct Selected {
    index: usize,
    path: String,
    info: Vec<(String, String)>,
    bytes: Vec<u8>,
    /// Format-specific tabs from the viewer registry; the hex view is always the tab after them.
    viewers: Vec<Box<dyn Viewer>>,
    /// Active tab: an index into `viewers`, or `viewers.len()` for the hex view.
    tab: usize,
}

/// What to show once the files given on the command line have loaded (native only): `tmds-app FILE [SAVE] [--view NAME
/// [--select ITEM]] [--ghosts MEDALS] [--time SECONDS] [--open PATH] [--tab N]`.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Startup {
    /// A second file, the save.
    pub save: Option<std::path::PathBuf>,
    /// A whole-ROM view by its title (`Blocks`, case-insensitive), or `Files` for the file browser. Without it a
    /// ROM opens on its tracks, or on the files when `open` or `tab` ask for one.
    pub view: Option<String>,
    /// What to show in that view: a track (`sta/easy/0`), a track of the save by its slot (`save/3`), a block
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
}

#[cfg(not(target_arch = "wasm32"))]
impl Startup {
    pub const USAGE: &'static str = "usage: tmds-app [FILE [SAVE]] [--view NAME [--select ITEM]] [--ghosts MEDALS] [--time SECONDS] [--open PATH] [--tab N]";

    /// Splits the command line (without the program name) into the file to open and the startup options. No message, here or
    /// when the options are applied, repeats what was typed: it can be a path in the wrong place.
    ///
    /// # Errors
    /// A message for an unknown option, a missing or malformed value, a third file, or options without a file.
    pub fn from_args(
        mut args: impl Iterator<Item = std::ffi::OsString>,
    ) -> Result<(Option<std::path::PathBuf>, Self), String> {
        let mut file = None;
        let mut startup = Self::default();
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some(
                    flag @ ("--view" | "--select" | "--ghosts" | "--time" | "--open" | "--tab"),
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
        if file.is_none() && startup != Self::default() {
            return Err("the options need a file to open".to_owned());
        }
        if startup.select.is_some() && startup.view.is_none() {
            return Err("--select needs --view".to_owned());
        }
        if (startup.ghosts.is_some() || startup.time.is_some()) && startup.select.is_none() {
            return Err("--ghosts and --time need --view Tracks and --select".to_owned());
        }
        Ok((file, startup))
    }
}

/// The view a supported ROM opens on, by title: what most people come for.
const FIRST_VIEW: &str = "Tracks";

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
        Some(v) if v.eq_ignore_ascii_case("files") => Ok(None),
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
    /// Shared with viewers that read related files (a model's texture batch).
    source: Option<Rc<dyn DataSource>>,
    tree: Vec<TreeNode>,
    filter: String,
    /// Entry indices matching `filter` (computed when the filter changes).
    filtered: Vec<usize>,
    filtered_for: String,
    selected: Option<Selected>,
    hex: HexView,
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
    /// Whole-ROM views ([`viewers::SOURCE_VIEWS`]), built when the supported ROM loads.
    source_views: Vec<Box<dyn SourceView>>,
    /// The mode shown: `None` = the file browser, `Some(i)` = `source_views[i]`.
    mode: Option<usize>,
    /// Whether the file browser's list is open, and the browser's width in the last frame ([`Panels::begin`]).
    panels: Option<Panels>,
    width: f32,
    /// The open save. It is kept for the ROM that is opened after it, and never beyond this run of the app.
    save: Option<Rc<SaveFile>>,
    /// Saves of requests with a lower number are outdated ([`Loader::next_number`]).
    saves_from: u64,
    /// Why files were not opened, above everything else until they are dismissed.
    notices: Vec<String>,
}

/// Files taken from one drop: a ROM, a save, and some more to explain. The others are only counted.
const MAX_DROPPED: usize = 4;

/// For the log (in a browser its console) and natively the terminal. Never a file's name or folder, nor anything out of a
/// save: both can be personal.
fn say(text: &str) {
    log::info!("{text}");
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("tmds-app: {text}");
}

/// Uncaptured GPU errors kept for the status bar.
const MAX_SHOWN_GPU_ERRORS: usize = 4;

impl TmdsApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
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
            source: None,
            tree: Vec::new(),
            filter: String::new(),
            filtered: Vec::new(),
            filtered_for: String::new(),
            selected: None,
            hex: HexView::default(),
            last_load: None,
            error: None,
            backend,
            adapter,
            render_state: cc.wgpu_render_state.clone(),
            gpu_health,
            gpu_errors: Vec::new(),
            gpu_errors_dropped: 0,
            source_views: Vec::new(),
            mode: None,
            panels: None,
            width: 0.0,
            save: None,
            saves_from: 0,
            notices: Vec::new(),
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
        if let Some(path) = path {
            self.loader.load_path(ctx, path);
            if let Some(save) = &startup.save {
                self.loader.load_path(ctx, save.clone());
            }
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
        if let Some(path) = &startup.open {
            let index = self.source.as_ref().and_then(|s| {
                s.entries()
                    .iter()
                    .position(|e| e.path.eq_ignore_ascii_case(path))
            });
            match index {
                Some(i) => {
                    self.select(i);
                    problems.extend(self.error.take());
                }
                None => problems.push("--open: no such entry in the file".to_owned()),
            }
        }
        if let Some(tab) = startup.tab {
            // `viewers.len()` is the hex view.
            match &mut self.selected {
                Some(sel) if tab <= sel.viewers.len() => sel.tab = tab,
                _ => problems.push(format!("--tab {tab}: the selected file has no such tab")),
            }
        }
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        match startup_mode(&titles, self.mode, startup) {
            Ok(mode) => {
                self.mode = mode;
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
        self.error = with_problems(reason, &problems);
    }

    /// Replace the current source: a [`RomSource`] for the supported ROM, or a single file of the game
    /// ([`crate::data_source::LoadedFile`]); see `open_file`.
    pub fn set_source(&mut self, source: Box<dyn DataSource>) {
        self.set_shared_source(Rc::from(source));
    }

    /// The supported ROM: the file browser plus the whole-ROM views ([`viewers::SOURCE_VIEWS`]), opening on
    /// [`FIRST_VIEW`].
    pub fn set_rom(&mut self, rom: RomSource) {
        let rom = Rc::new(rom);
        let source: Rc<dyn DataSource> = rom.clone();
        self.set_shared_source(Rc::clone(&source));
        self.source_views = viewers::source_views_for(&SourceContext {
            rom,
            source,
            render_state: self.render_state.clone(),
            studio: self.host.studio(),
        });
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = view_named(&titles, FIRST_VIEW);
        if self.save.is_some() {
            self.show_save();
        }
    }

    /// A save: its tracks are shown at once with a ROM open, else when one is.
    fn set_save(&mut self, save: SaveFile) {
        self.save = Some(Rc::new(save));
        if self.source_views.is_empty() {
            // Whatever single file was open gives way to the page that asks for the ROM.
            self.close_single();
        } else {
            self.show_save();
        }
    }

    /// Hands the save to the views, and shows the one that has its tracks.
    fn show_save(&mut self) {
        for (i, v) in self.source_views.iter_mut().enumerate() {
            if v.set_save(self.save.as_ref()) {
                self.mode = Some(i);
            }
        }
    }

    /// Does what the views have asked for.
    fn answer_requests(&mut self, ctx: &egui::Context) {
        let asked = self.source_views.iter_mut().find_map(|v| v.save_request());
        match asked {
            Some(SaveRequest::Open) if !self.loader.is_busy() => self.pick_file(ctx),
            Some(SaveRequest::Close) => self.close_save(),
            _ => {}
        }
    }

    fn pick_file(&mut self, ctx: &egui::Context) {
        self.notices.clear();
        self.loader.pick_file(ctx);
    }

    fn set_shared_source(&mut self, source: Rc<dyn DataSource>) {
        self.tree = build_tree(source.as_ref());
        // Drop the old viewers (and their GPU resources) before the source they may share.
        self.selected = None;
        self.source_views.clear();
        self.host.close_game();
        self.mode = None;
        // On a phone the file comes first, also when the list of the last source was open.
        self.panels = None;
        self.source = Some(source);
        self.filtered_for.clear();
        self.filtered.clear();
        self.filter.clear();
        if self
            .source
            .as_ref()
            .is_some_and(|s| !s.entries().is_empty())
        {
            self.select(0);
        }
    }

    fn select(&mut self, index: usize) {
        let Some(source) = &self.source else { return };
        let Some(entry) = source.entries().get(index) else {
            return;
        };
        // Drop the previous selection's viewers (and their GPU resources) before building the next.
        self.selected = None;
        match source.read(&entry.path) {
            Ok(bytes) => {
                let bytes = bytes.into_owned();
                let viewers = viewers::viewers_for(&OpenContext {
                    path: &entry.path,
                    bytes: &bytes,
                    source: Some(Rc::clone(source)),
                    render_state: self.render_state.clone(),
                });
                self.selected = Some(Selected {
                    index,
                    path: entry.path.clone(),
                    info: source.info(&entry.path),
                    bytes,
                    viewers,
                    tab: 0,
                });
                self.error = None;
            }
            Err(err) => self.error = Some(err.to_string()),
        }
        self.hex.reset();
    }

    /// Moves newly recorded uncaptured GPU errors into the status bar's list (bounded).
    fn poll_gpu_health(&mut self) {
        let Some(h) = &self.gpu_health else { return };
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

    fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            self.notices.clear();
        }
        for file in dropped.iter().take(MAX_DROPPED) {
            self.loader.load_dropped(ctx, file);
        }
        if dropped.len() > MAX_DROPPED {
            self.notice(format!(
                "Only the first {MAX_DROPPED} of the {} files were looked at. Drop the others again, a few at a time.",
                dropped.len()
            ));
        }
        let Some(event) = self.loader.poll(ctx) else {
            return;
        };
        match event {
            LoadEvent::Done {
                file,
                timings,
                number,
            } => self.open_file(file, timings, number),
            LoadEvent::Failed(reason) => {
                self.notice(format!("The file cannot be read: {reason}"));
            }
        }
        self.after_loading();
    }

    /// Applies the startup options once the last of the files is there, or has been given up.
    fn after_loading(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.loader.is_busy()
            && let Some(startup) = self.startup.take()
        {
            self.apply_startup(&startup);
        }
    }

    /// Something about files, above everything else until it is dismissed, and logged. It names no file.
    fn notice(&mut self, text: String) {
        say(&text);
        self.notices.push(text);
    }

    /// Opens what has been loaded. The identity check reuses the SHA-1 the loader just computed (no second hash).
    fn open_file(&mut self, file: LoadedFile, timings: LoadTimings, number: u64) {
        say(&format!(
            "loaded a file of {} bytes: read {:.1} ms, sha-1 {:.1} ms",
            timings.size,
            timings.read.as_secs_f64() * 1e3,
            timings.hash.as_secs_f64() * 1e3
        ));
        self.last_load = Some(timings);
        match intake::sort(file) {
            Intake::Rom(rom) => {
                say(&format!("opened the ROM: {}", rom.summary()));
                self.error = None;
                self.set_rom(*rom);
            }
            // Asked for before the open one, or before one was closed.
            Intake::Save(_) if number < self.saves_from => say("left out an outdated save"),
            Intake::Save(save) => {
                say("opened a save");
                self.saves_from = number;
                self.error = None;
                self.set_save(save);
            }
            Intake::Single(file) => {
                say("opened a single file of the game");
                self.error = None;
                self.set_source(Box::new(file));
            }
            Intake::Refused(reason) => self.notice(reason),
        }
    }

    /// Forgets the save, and any that is still being read.
    fn close_save(&mut self) {
        self.save = None;
        self.saves_from = self.loader.next_number();
        for v in &mut self.source_views {
            v.set_save(None);
        }
    }

    /// Forgets the single file that is open.
    fn close_single(&mut self) {
        self.selected = None;
        self.source = None;
        self.tree.clear();
        self.mode = None;
        self.error = None;
    }

    /// Tells the views and tabs that are not shown.
    fn hide_others(&mut self) {
        for v in others(&mut self.source_views, self.mode) {
            v.hide();
        }
        if let Some(sel) = &mut self.selected {
            let shown = self.mode.is_none().then_some(sel.tab);
            for v in others(&mut sel.viewers, shown) {
                v.hide();
            }
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        // With a ROM open, a narrow window needs the room for the views, which must all stay reachable: the bar wraps.
        const HINT_FROM: f32 = 900.0;
        let hint = "or drop a file on the window. Files stay on this device.";
        let show_hint = self.source_views.is_empty() || ui.available_width() >= HINT_FROM;
        ui.horizontal_wrapped(|ui| {
            let open = ui
                .add_enabled(!self.loader.is_busy(), egui::Button::new("Open file…"))
                .on_hover_text(hint);
            if open.clicked() {
                self.pick_file(ui.ctx());
            }
            // A single file is shown in its place.
            let hidden =
                self.save.is_some() && self.source_views.is_empty() && self.source.is_some();
            if hidden && ui.button("Back to your save").clicked() {
                self.close_single();
            }
            if show_hint {
                ui.label(hint);
            }
            if !self.source_views.is_empty() {
                ui.separator();
                let titles = self.source_views.iter().map(|v| v.title());
                mode_buttons(ui, &mut self.mode, titles);
            }
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // First, so that the button is within reach on a phone.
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
                    self.after_loading();
                }
                ui.separator();
            }
            ui.label(format!("Renderer: wgpu / {}", self.backend))
                .on_hover_text(&self.adapter);
            if busy {
                // Said already.
            } else if let Some(t) = &self.last_load {
                ui.separator();
                ui.label(format!(
                    "Last load: {} in {:.0} ms read + {:.0} ms SHA-1",
                    human_size(t.size as u64),
                    t.read.as_secs_f64() * 1e3,
                    t.hash.as_secs_f64() * 1e3
                ));
            } else {
                ui.separator();
                ui.label("No file loaded");
            }
            if let Some(err) = &self.error {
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

    /// The list of files; whether one was clicked, be it the open one.
    fn entry_panel(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(source) = &self.source else {
            ui.weak("Nothing loaded.");
            return false;
        };
        let phone = viewers::on_a_phone(ui);
        if phone {
            // Names that are too long are not broken, but scroll sideways.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        }
        ui.strong(source.label());
        ui.label(format!("{} entries", source.entries().len()));
        ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text("Filter paths")
                .desired_width(f32::INFINITY),
        );
        ui.separator();

        let selected = self.selected.as_ref().map(|s| s.index);
        let mut clicked = None;

        if self.filter.is_empty() {
            egui::ScrollArea::new([phone, true])
                .id_salt("entry_tree")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for node in &self.tree {
                        show_node(ui, node, selected, &mut clicked, 0);
                    }
                });
        } else {
            if self.filtered_for != self.filter {
                let needle = self.filter.to_lowercase();
                self.filtered = source
                    .entries()
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.path.to_lowercase().contains(&needle))
                    .map(|(i, _)| i)
                    .collect();
                self.filtered_for.clone_from(&self.filter);
            }
            let row_height = ui.text_style_height(&egui::TextStyle::Body);
            let entries = source.entries();
            egui::ScrollArea::new([phone, true])
                .id_salt("entry_filtered")
                .auto_shrink([false, false])
                .show_rows(ui, row_height, self.filtered.len(), |ui, range| {
                    for &idx in self.filtered.get(range).unwrap_or(&[]) {
                        if let Some(e) = entries.get(idx)
                            && ui
                                .selectable_label(selected == Some(idx), &e.path)
                                .clicked()
                        {
                            clicked = Some(idx);
                        }
                    }
                });
        }

        if let Some(idx) = clicked {
            self.select(idx);
        }
        clicked.is_some()
    }

    /// Why files were not opened, each until it is dismissed.
    fn notice_bar(&mut self, ui: &mut egui::Ui) {
        self.notices.retain(|n| {
            let row = ui.horizontal_wrapped(|ui| {
                ui.colored_label(ui.visuals().warn_fg_color, n);
                ui.button("OK").clicked()
            });
            !row.inner
        });
    }

    /// A save is open, but no ROM: without the game's own blocks and textures no track can be drawn.
    fn save_page(&mut self, ui: &mut egui::Ui, save: &SaveFile) {
        let ctx = ui.ctx().clone();
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.heading("Your save is open");
            ui.add_space(6.0);
            if let Some(w) = save.warning() {
                ui.colored_label(ui.visuals().warn_fg_color, w);
            }
            ui.label(
                "Now open your TrackMania DS (USA) ROM, or drop it here, to see your tracks: they are built from the \
                 blocks in it.",
            );
            ui.add_space(8.0);
            let open = egui::Button::new("Open the ROM…");
            if ui.add_enabled(!self.loader.is_busy(), open).clicked() {
                self.pick_file(&ctx);
            }
            if ui.button("Close the save").clicked() {
                self.close_save();
            }
            ui.add_space(8.0);
            ui.weak("Both files stay on this device, and the save is never changed.");
        });
    }

    fn central(&mut self, ui: &mut egui::Ui) {
        if self.source.is_none()
            && let Some(save) = self.save.clone()
        {
            return self.save_page(ui, &save);
        }
        let Some(sel) = &mut self.selected else {
            ui.centered_and_justified(|ui| {
                ui.heading("Open a file (button above) or drop one here.");
            });
            return;
        };
        ui.strong(&sel.path);
        let info = |ui: &mut egui::Ui| {
            egui::Grid::new("entry_info")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    for (k, v) in &sel.info {
                        ui.label(k);
                        let v = egui::RichText::new(v).monospace();
                        ui.add(egui::Label::new(v).selectable(true));
                        ui.end_row();
                    }
                });
        };
        if viewers::on_a_phone(ui) {
            // Not at the cost of the picture: the last lines matter least.
            egui::ScrollArea::both()
                .id_salt(("entry_info_area", sel.index))
                .max_height(ui.available_height() * 0.3)
                .show(ui, info);
        } else {
            info(ui);
        }
        ui.separator();
        let hex_tab = sel.viewers.len();
        ui.horizontal(|ui| {
            for (i, v) in sel.viewers.iter().enumerate() {
                ui.selectable_value(&mut sel.tab, i, v.title());
            }
            ui.selectable_value(&mut sel.tab, hex_tab, "Hex");
        });
        ui.separator();
        match sel.viewers.get_mut(sel.tab) {
            Some(viewer) => viewer.ui(ui, &sel.bytes),
            None => self.hex.ui(ui, &sel.bytes),
        }
    }
}

/// The file browser's button and one for each view.
fn mode_buttons<'a>(
    ui: &mut egui::Ui,
    mode: &mut Option<usize>,
    titles: impl Iterator<Item = &'a str>,
) {
    ui.selectable_value(mode, None, "Files");
    for (i, title) in titles.enumerate() {
        ui.selectable_value(mode, Some(i), title);
    }
}

/// All but the one that is shown.
fn others<T>(all: &mut [T], shown: Option<usize>) -> impl Iterator<Item = &mut T> {
    let all = all.iter_mut().enumerate();
    all.filter(move |(i, _)| Some(*i) != shown).map(|(_, v)| v)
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

fn show_node(
    ui: &mut egui::Ui,
    node: &TreeNode,
    selected: Option<usize>,
    clicked: &mut Option<usize>,
    depth: usize,
) {
    match node.entry {
        Some(idx) => {
            if ui
                .selectable_label(selected == Some(idx), &node.name)
                .on_hover_text(&node.path)
                .clicked()
            {
                *clicked = Some(idx);
            }
        }
        None => {
            egui::CollapsingHeader::new(&node.name)
                .id_salt(&node.path)
                .default_open(depth == 0)
                .show(ui, |ui| {
                    for child in &node.children {
                        show_node(ui, child, selected, clicked, depth + 1);
                    }
                });
        }
    }
}

impl Drop for TmdsApp {
    fn drop(&mut self) {
        crate::model_view::forget_shared_gpu();
    }
}

impl eframe::App for TmdsApp {
    /// Before every pass of the UI, and without one while the window is hidden.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.host.turn(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        self.handle_input(&ctx);
        self.poll_gpu_health();

        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        if !self.notices.is_empty() {
            egui::Panel::top("notices").show(ui, |ui| self.notice_bar(ui));
        }
        self.hide_others();
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        match self.mode.and_then(|i| self.source_views.get_mut(i)) {
            Some(view) => {
                egui::CentralPanel::default().show(ui, |ui| view.ui(ui));
            }
            None => {
                // With nothing to list, a phone needs the room.
                let texts = ["Show or hide the list of files", Panels::NO_DETAILS];
                let listed = self.source.is_some();
                let panels =
                    listed.then(|| Panels::begin(&mut self.panels, &mut self.width, ui, texts));
                if panels.is_some_and(|p| p.covers(self.width)) {
                    let list = egui::CentralPanel::default();
                    if list.show(ui, |ui| self.entry_panel(ui)).inner {
                        // It was the list's turn; now the file's, also of one that is open already.
                        self.panels = None;
                        ctx.request_repaint();
                    }
                } else {
                    if panels.is_some_and(|p| p.list) {
                        egui::Panel::left("entries")
                            .resizable(true)
                            .default_size(260.0)
                            .show(ui, |ui| self.entry_panel(ui));
                    }
                    egui::CentralPanel::default().show(ui, |ui| self.central(ui));
                }
            }
        }

        self.answer_requests(&ctx);
        for problem in self.host.after_ui(&ctx) {
            self.notice(problem);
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
    use crate::data_source::{DataSourceError, Entry};
    use std::borrow::Cow;

    struct Fake(Vec<Entry>);

    impl DataSource for Fake {
        fn label(&self) -> &str {
            "fake"
        }
        fn entries(&self) -> &[Entry] {
            &self.0
        }
        fn info(&self, _path: &str) -> Vec<(String, String)> {
            Vec::new()
        }
        fn read(&self, path: &str) -> Result<Cow<'_, [u8]>, DataSourceError> {
            Err(DataSourceError::NotFound(path.to_owned()))
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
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
        // Options may come before the file.
        assert_eq!(parse(&["--tab", "0", "rom.nds"]).unwrap().1.tab, Some(0));
        for bad in [
            &["rom.nds", "--view"][..],
            &["rom.nds", "--tab", "x"],
            &["rom.nds", "--tab", "-1"],
            &["rom.nds", "--zoom", "2"],
            &["a.nds", "b.sav", "c.sav"],
            &["--view", "Blocks"],
            &["rom.nds", "--select", "sta/easy/0"],
            &["rom.nds", "--view", "Tracks", "--select"],
            &["rom.nds", "--view", "Tracks", "--ghosts", "gold"],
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
        let first = view_named(&titles, FIRST_VIEW);
        assert_eq!(first, Some(0));
        let mode = |args: &[&str]| {
            let args = ["rom.nds"].iter().chain(args).map(std::ffi::OsString::from);
            let (_, s) = Startup::from_args(args).expect("arguments");
            startup_mode(&titles, first, &s)
        };
        assert_eq!(mode(&[]), Ok(Some(0)));
        assert_eq!(mode(&["--view", "blocks"]), Ok(Some(1)));
        assert_eq!(mode(&["--view", "Files"]), Ok(None));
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
                .any(|v| v.name.starts_with(FIRST_VIEW))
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
            let ui = |ui: &mut egui::Ui, mode: &mut Option<usize>| {
                egui::Panel::top("menu").show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let _ = ui.button("Open file…");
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
                assert_eq!(mode, Some(i), "{title} at {width}");
            }
            w.click("Files", |u| ui(u, &mut mode));
            assert_eq!(mode, None);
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
        let hidden =
            |shown| -> Vec<char> { others(&mut ['a', 'b', 'c'], shown).map(|c| *c).collect() };
        assert_eq!(hidden(Some(1)), ['a', 'c']);
        assert_eq!(hidden(None), ['a', 'b', 'c'], "the file browser");
        assert_eq!(hidden(Some(3)), ['a', 'b', 'c'], "the hex tab");
    }

    #[test]
    fn tree_groups_by_directory() {
        let e = |p: &str| Entry {
            path: p.to_owned(),
            size: 0,
        };
        let src = Fake(vec![e("b/x.bin"), e("a.bin"), e("b/c/y.bin"), e("b/w.bin")]);
        let tree = build_tree(&src);
        let names: Vec<&str> = tree.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["b", "a.bin"]); // directories first
        let b = &tree[0];
        let names: Vec<&str> = b.children.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["c", "w.bin", "x.bin"]);
        assert_eq!(b.children[2].entry, Some(0));
        assert_eq!(b.children[0].children[0].path, "b/c/y.bin");
    }
}
