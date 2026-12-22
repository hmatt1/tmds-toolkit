//! The app: entry list on the left, info and the selected file's tabs (viewers, hex) in the middle,
//! status bar (active wgpu backend, load timings) at the bottom.

use std::collections::BTreeMap;
use std::rc::Rc;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};

use crate::data_source::{DataSource, human_size};
use crate::hex_view::HexView;
use crate::loader::{LoadEvent, LoadTimings, Loader};
use crate::rom_source::RomSource;
use crate::viewers::{self, OpenContext, SourceContext, SourceView, Viewer};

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

/// What to show once the file given on the command line has loaded (native only): `tmds-app FILE [--view NAME]
/// [--open PATH] [--tab N]`.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Startup {
    /// A whole-ROM view by its title (`Blocks`, case-insensitive), or `Files` for the file browser.
    pub view: Option<String>,
    /// A path in the source's entry list (case-insensitive), selected in the file browser.
    pub open: Option<String>,
    /// The selected file's tab, 0-based; the hex view comes after the viewers.
    pub tab: Option<usize>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Startup {
    pub const USAGE: &'static str = "usage: tmds-app [FILE] [--view NAME] [--open PATH] [--tab N]";

    /// Splits the command line (without the program name) into the file to open and the startup options.
    ///
    /// # Errors
    /// A message for an unknown option, a missing or malformed value, a second file, or options without a file.
    pub fn from_args(
        mut args: impl Iterator<Item = std::ffi::OsString>,
    ) -> Result<(Option<std::path::PathBuf>, Self), String> {
        let mut file = None;
        let mut startup = Self::default();
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some(flag @ ("--view" | "--open" | "--tab")) => {
                    let value = args
                        .next()
                        .and_then(|v| v.into_string().ok())
                        .ok_or_else(|| format!("{flag} needs a value"))?;
                    match flag {
                        "--view" => startup.view = Some(value),
                        "--open" => startup.open = Some(value),
                        _ => {
                            startup.tab = Some(
                                value
                                    .parse()
                                    .map_err(|_| format!("--tab: not a tab number: {value}"))?,
                            );
                        }
                    }
                }
                Some(flag) if flag.starts_with("--") => {
                    return Err(format!("unknown option {flag}"));
                }
                _ if file.is_some() => return Err("more than one file given".to_owned()),
                _ => file = Some(std::path::PathBuf::from(arg)),
            }
        }
        if file.is_none() && startup != Self::default() {
            return Err("--view, --open and --tab need a file to open".to_owned());
        }
        Ok((file, startup))
    }
}

pub struct TmdsApp {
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
        log::info!("wgpu backend: {backend} ({adapter})");
        #[cfg(not(target_arch = "wasm32"))]
        eprintln!("tmds-app: wgpu backend {backend} ({adapter})");

        Self {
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
        }
    }

    /// Native: start loading a file given on the command line; `startup` is applied when it has loaded.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_initial_file(
        mut self,
        ctx: &egui::Context,
        path: Option<std::path::PathBuf>,
        startup: Startup,
    ) -> Self {
        if let Some(path) = path {
            self.loader.load_path(ctx, path);
            self.startup = Some(startup);
        }
        self
    }

    /// Shows what the startup options ask for; anything not found becomes the error line (and stderr).
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_startup(&mut self, startup: &Startup) {
        let mut problems = Vec::new();
        if let Some(path) = &startup.open {
            let index = self.source.as_ref().and_then(|s| {
                s.entries()
                    .iter()
                    .position(|e| e.path.eq_ignore_ascii_case(path))
            });
            match index {
                Some(i) => self.select(i),
                None => problems.push(format!("--open: no entry {path}")),
            }
        }
        if let Some(tab) = startup.tab {
            // `viewers.len()` is the hex view.
            match &mut self.selected {
                Some(sel) if tab <= sel.viewers.len() => sel.tab = tab,
                _ => problems.push(format!("--tab {tab}: the selected file has no such tab")),
            }
        }
        if let Some(view) = &startup.view {
            if view.eq_ignore_ascii_case("files") {
                self.mode = None;
            } else {
                match self
                    .source_views
                    .iter()
                    .position(|v| v.title().eq_ignore_ascii_case(view))
                {
                    Some(i) => self.mode = Some(i),
                    None => problems.push(format!("--view: no view named {view}")),
                }
            }
        }
        if !problems.is_empty() {
            let message = problems.join("; ");
            eprintln!("tmds-app: {message}");
            self.error = Some(message);
        }
    }

    /// Replace the current source: a [`RomSource`] for the supported ROM, otherwise the
    /// [`crate::data_source::LoadedFile`] itself (see `handle_input`).
    pub fn set_source(&mut self, source: Box<dyn DataSource>) {
        self.set_shared_source(Rc::from(source));
    }

    /// The supported ROM: the file browser plus the whole-ROM views ([`viewers::SOURCE_VIEWS`]).
    pub fn set_rom(&mut self, rom: RomSource) {
        let rom = Rc::new(rom);
        let source: Rc<dyn DataSource> = rom.clone();
        self.set_shared_source(Rc::clone(&source));
        self.source_views = viewers::source_views_for(&SourceContext {
            rom,
            source,
            render_state: self.render_state.clone(),
        });
    }

    fn set_shared_source(&mut self, source: Rc<dyn DataSource>) {
        self.tree = build_tree(source.as_ref());
        // Drop the old viewers (and their GPU resources) before the source they may share.
        self.selected = None;
        self.source_views.clear();
        self.mode = None;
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
        let dropped = ctx.input(|i| i.raw.dropped_files.first().cloned());
        if let Some(file) = dropped {
            self.loader.load_dropped(ctx, file);
        }
        match self.loader.poll(ctx) {
            Some(LoadEvent::Done(file, timings)) => {
                log::info!(
                    "loaded {} ({} bytes): read {:?}, hashing {:?}, sha-1 {}",
                    file.label(),
                    timings.size,
                    timings.read,
                    timings.hash,
                    file.sha1_hex()
                );
                #[cfg(not(target_arch = "wasm32"))]
                eprintln!(
                    "tmds-app: loaded {} ({} bytes): read {:.1} ms, sha-1 {:.1} ms, sha-1 {}",
                    file.label(),
                    timings.size,
                    timings.read.as_secs_f64() * 1e3,
                    timings.hash.as_secs_f64() * 1e3,
                    file.sha1_hex()
                );
                self.last_load = Some(timings);
                // The supported ROM opens as its file systems; anything else is shown as raw bytes.
                // The identity check reuses the SHA-1 the loader just computed (no second hash).
                match RomSource::try_new(file) {
                    Ok(rom) => {
                        log::info!("opened ROM: {}", rom.summary());
                        self.set_rom(rom);
                    }
                    Err((file, reason)) => {
                        self.set_source(Box::new(file));
                        self.error = Some(format!(
                            "Not opened as TrackMania DS (USA): {reason}. Showing the file's bytes."
                        ));
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(startup) = self.startup.take() {
                    self.apply_startup(&startup);
                }
            }
            Some(LoadEvent::Failed(err)) => self.error = Some(err),
            None => {}
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.loader.is_busy(), egui::Button::new("Open file…"))
                .clicked()
            {
                self.loader.pick_file(ui.ctx());
            }
            ui.label("or drop a file on the window. Files stay on this device.");
            if !self.source_views.is_empty() {
                ui.separator();
                ui.selectable_value(&mut self.mode, None, "Files");
                for (i, v) in self.source_views.iter().enumerate() {
                    ui.selectable_value(&mut self.mode, Some(i), v.title());
                }
            }
        });
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(format!("Renderer: wgpu / {}", self.backend))
                .on_hover_text(&self.adapter);
            ui.separator();
            if let Some(progress) = self.loader.progress() {
                ui.spinner();
                ui.label(progress);
            } else if let Some(t) = &self.last_load {
                ui.label(format!(
                    "Last load: {} in {:.0} ms read + {:.0} ms SHA-1",
                    human_size(t.size as u64),
                    t.read.as_secs_f64() * 1e3,
                    t.hash.as_secs_f64() * 1e3
                ));
            } else {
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
            if let Some(last) = self.gpu_errors.last() {
                ui.separator();
                let more = self.gpu_errors.len() - 1 + self.gpu_errors_dropped;
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    if more > 0 {
                        format!("GPU error: {last} (+{more} more)")
                    } else {
                        format!("GPU error: {last}")
                    },
                )
                .on_hover_text(self.gpu_errors.join("\n\n"));
            }
        });
    }

    fn entry_panel(&mut self, ui: &mut egui::Ui) {
        let Some(source) = &self.source else {
            ui.weak("Nothing loaded.");
            return;
        };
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
            egui::ScrollArea::vertical()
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
            egui::ScrollArea::vertical()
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
    }

    fn central(&mut self, ui: &mut egui::Ui) {
        let Some(sel) = &mut self.selected else {
            ui.centered_and_justified(|ui| {
                ui.heading("Open a file (button above) or drop one here.");
            });
            return;
        };
        ui.strong(&sel.path);
        egui::Grid::new("entry_info")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                for (k, v) in &sel.info {
                    ui.label(k);
                    ui.add(egui::Label::new(egui::RichText::new(v).monospace()).selectable(true));
                    ui.end_row();
                }
            });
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

impl eframe::App for TmdsApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        self.handle_input(&ctx);
        self.poll_gpu_health();

        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        match self.mode.and_then(|i| self.source_views.get_mut(i)) {
            Some(view) => {
                egui::CentralPanel::default().show(ui, |ui| view.ui(ui));
            }
            None => {
                egui::Panel::left("entries")
                    .resizable(true)
                    .default_size(260.0)
                    .show(ui, |ui| self.entry_panel(ui));
                egui::CentralPanel::default().show(ui, |ui| self.central(ui));
            }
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
                open: Some("vfs/a.nsbmd".to_owned()),
                tab: Some(1),
            }
        );
        // Options may come before the file.
        assert_eq!(parse(&["--tab", "0", "rom.nds"]).unwrap().1.tab, Some(0));
        for bad in [
            &["rom.nds", "--view"][..],
            &["rom.nds", "--tab", "x"],
            &["rom.nds", "--tab", "-1"],
            &["rom.nds", "--zoom", "2"],
            &["a.nds", "b.nds"],
            &["--view", "Blocks"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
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
