//! The app: entry list on the left, info + hex view in the middle, 3D viewport on the right,
//! status bar (active wgpu backend, load timings) at the bottom.

use std::collections::BTreeMap;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};

use crate::cube;
use crate::data_source::{DataSource, human_size};
use crate::hex_view::HexView;
use crate::loader::{LoadEvent, LoadTimings, Loader};
use crate::rom_source::RomSource;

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
}

pub struct TmdsApp {
    loader: Loader,
    source: Option<Box<dyn DataSource>>,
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
    has_wgpu: bool,
    animate: bool,
    angle: f32,
}

impl TmdsApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (backend, adapter, has_wgpu) = match &cc.wgpu_render_state {
            Some(rs) => {
                cube::init(rs);
                let info = rs.adapter.get_info();
                (backend_name(info.backend), info.name, true)
            }
            None => ("none".to_owned(), String::new(), false),
        };
        log::info!("wgpu backend: {backend} ({adapter})");
        #[cfg(not(target_arch = "wasm32"))]
        eprintln!("tmds-app: wgpu backend {backend} ({adapter})");

        Self {
            loader: Loader::default(),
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
            has_wgpu,
            animate: true,
            angle: 0.0,
        }
    }

    /// Native: start loading a file given on the command line.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_initial_file(
        mut self,
        ctx: &egui::Context,
        path: Option<std::path::PathBuf>,
    ) -> Self {
        if let Some(path) = path {
            self.loader.load_path(ctx, path);
        }
        self
    }

    /// Replace the current source: a [`RomSource`] for the supported ROM, otherwise the
    /// [`crate::data_source::LoadedFile`] itself (see `handle_input`).
    pub fn set_source(&mut self, source: Box<dyn DataSource>) {
        self.tree = build_tree(source.as_ref());
        self.source = Some(source);
        self.selected = None;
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
        match source.read(&entry.path) {
            Ok(bytes) => {
                self.selected = Some(Selected {
                    index,
                    path: entry.path.clone(),
                    info: source.info(&entry.path),
                    bytes: bytes.into_owned(),
                });
                self.error = None;
            }
            Err(err) => self.error = Some(err.to_string()),
        }
        self.hex.reset();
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
                        self.set_source(Box::new(rom));
                    }
                    Err((file, reason)) => {
                        self.set_source(Box::new(file));
                        self.error = Some(format!(
                            "Not opened as TrackMania DS (USA): {reason}. Showing the file's bytes."
                        ));
                    }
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

    fn viewport_panel(&mut self, ui: &mut egui::Ui) {
        ui.strong("3D viewport");
        ui.label("Render-path spike: wgpu paint callback.");
        ui.checkbox(&mut self.animate, "Rotate");
        if !self.has_wgpu {
            ui.colored_label(ui.visuals().error_fg_color, "No wgpu render state.");
            return;
        }
        if self.animate {
            self.angle += ui.input(|i| i.stable_dt).min(0.1);
            ui.ctx().request_repaint();
        }
        let side = ui.available_width().min(ui.available_height()).max(32.0);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::drag());
        if response.dragged() {
            self.angle += response.drag_delta().x * 0.01;
        }
        ui.painter()
            .rect_filled(rect, 4.0, egui::Color32::from_rgb(24, 26, 32));
        cube::paint(ui, rect, self.angle);
    }

    fn central(&mut self, ui: &mut egui::Ui) {
        let Some(sel) = &self.selected else {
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
        self.hex.ui(ui, &sel.bytes);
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

        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("entries")
            .resizable(true)
            .default_size(260.0)
            .show(ui, |ui| self.entry_panel(ui));
        egui::Panel::right("viewport3d")
            .resizable(true)
            .default_size(280.0)
            .show(ui, |ui| self.viewport_panel(ui));
        egui::CentralPanel::default().show(ui, |ui| self.central(ui));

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
