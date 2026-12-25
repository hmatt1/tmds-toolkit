//! The file browser: the files of one source as a tree, and the chosen one with its information, its viewers and its bytes. The game's
//! files have one (the view "Game files"), and a single file that is opened beside the game has one of its own.

use std::collections::BTreeMap;
use std::rc::Rc;

use eframe::egui;
use eframe::egui_wgpu;
use tmds_core::blocks::BlockFile;
use tmds_session::build::TrackFromFile;

use crate::data_source::DataSource;
use crate::hex_view::HexView;
use crate::rom_source::RomSource;
use crate::tracks::my_block::ChangedBlock;
use crate::viewers::{self, OpenContext, Panels, Viewer};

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

pub struct Files {
    /// Shared with viewers that read related files (a model's texture batch).
    source: Rc<dyn DataSource>,
    tree: Vec<TreeNode>,
    pub filter: String,
    /// Entry indices matching `filter` (computed when the filter changes).
    filtered: Vec<usize>,
    filtered_for: String,
    selected: Option<Selected>,
    hex: HexView,
    /// Whether the list is open, and the width in the last frame ([`Panels::begin`]).
    panels: Option<Panels>,
    width: f32,
    /// The game beside a single file, and the app's wgpu state, for the viewers that need them.
    game: Option<Rc<RomSource>>,
    render_state: Option<egui_wgpu::RenderState>,
    /// Why the chosen file cannot be read.
    pub error: Option<String>,
}

impl Files {
    pub fn new(source: Rc<dyn DataSource>, render_state: Option<egui_wgpu::RenderState>) -> Self {
        Self::beside(source, None, render_state)
    }

    /// The same for a single file beside a game.
    pub fn beside(
        source: Rc<dyn DataSource>,
        game: Option<Rc<RomSource>>,
        render_state: Option<egui_wgpu::RenderState>,
    ) -> Self {
        let mut files = Self {
            tree: build_tree(source.as_ref()),
            source,
            filter: String::new(),
            filtered: Vec::new(),
            filtered_for: String::new(),
            selected: None,
            hex: HexView::default(),
            panels: None,
            width: 0.0,
            game,
            render_state,
            error: None,
        };
        files.select(0);
        files
    }

    /// The entry with this path, in any case.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn find(&self, path: &str) -> Option<usize> {
        let mut entries = self.source.entries().iter();
        entries.position(|e| e.path.eq_ignore_ascii_case(path))
    }

    /// Shows a tab of the chosen file; the one after its viewers is the hex view. Whether there is such a tab.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn show_tab(&mut self, tab: usize) -> bool {
        match &mut self.selected {
            Some(sel) if tab <= sel.viewers.len() => {
                sel.tab = tab;
                true
            }
            _ => false,
        }
    }

    pub fn select(&mut self, index: usize) {
        let source = &self.source;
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
                    game: self.game.clone(),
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

    /// See [`Viewer::wants_use`].
    pub fn wants_use(&mut self) -> Option<Rc<BlockFile>> {
        let viewers = self.selected.iter_mut().flat_map(|s| &mut s.viewers);
        viewers.filter_map(|v| v.wants_use()).next()
    }

    /// See [`Viewer::wants_track`].
    pub fn wants_track(&mut self) -> Option<Rc<TrackFromFile>> {
        let viewers = self.selected.iter_mut().flat_map(|s| &mut s.viewers);
        viewers.filter_map(|v| v.wants_track()).next()
    }

    /// See [`Viewer::wants_to_keep`].
    pub fn wants_to_keep(&mut self) -> Option<Rc<BlockFile>> {
        let viewers = self.selected.iter_mut().flat_map(|s| &mut s.viewers);
        viewers.filter_map(|v| v.wants_to_keep()).next()
    }

    /// See [`Viewer::wants_into_game`].
    pub fn wants_into_game(&mut self) -> Option<Rc<BlockFile>> {
        let viewers = self.selected.iter_mut().flat_map(|s| &mut s.viewers);
        viewers.filter_map(|v| v.wants_into_game()).next()
    }

    /// See [`Viewer::wants_change`].
    pub fn wants_change(&mut self) -> Option<Rc<BlockFile>> {
        let viewers = self.selected.iter_mut().flat_map(|s| &mut s.viewers);
        viewers.filter_map(|v| v.wants_change()).next()
    }

    /// See [`Viewer::wants_on_track`].
    pub fn wants_on_track(&mut self) -> Option<Rc<ChangedBlock>> {
        let viewers = self.selected.iter_mut().flat_map(|s| &mut s.viewers);
        viewers.filter_map(|v| v.wants_on_track()).next()
    }

    /// Tells the tabs that are not shown. `shown`: this browser is.
    pub fn hide_others(&mut self, shown: bool) {
        if let Some(sel) = &mut self.selected {
            let tab = shown.then_some(sel.tab);
            for v in viewers::others(&mut sel.viewers, tab) {
                v.hide();
            }
        }
    }

    /// Fills the window below the bars. A source with one file needs no list.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        crate::phone::dress_usual(ui);
        let texts = ["Show or hide the list of files", Panels::NO_DETAILS];
        let listed = self.source.entries().len() > 1;
        let panels = listed.then(|| Panels::begin(&mut self.panels, &mut self.width, ui, texts));
        if panels.is_some_and(|p| p.covers(self.width)) {
            let list = egui::CentralPanel::default();
            if list.show(ui, |ui| self.list(ui)).inner {
                // It was the list's turn; now the file's, also of one that is open already.
                self.panels = None;
                ui.ctx().request_repaint();
            }
            return;
        }
        if panels.is_some_and(|p| p.list) {
            egui::Panel::left("entries")
                .resizable(true)
                .default_size(260.0)
                .show(ui, |ui| self.list(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| self.chosen(ui));
    }

    /// The list of files; whether one was clicked, be it the open one.
    fn list(&mut self, ui: &mut egui::Ui) -> bool {
        let source = &self.source;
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

    /// The chosen file.
    fn chosen(&mut self, ui: &mut egui::Ui) {
        let Some(sel) = &mut self.selected else {
            ui.weak("This file can't be shown.");
            return;
        };
        let hex_tab = sel.viewers.len();
        // On its side a phone has room for the picture or for this, which is beside the bytes then. So it is with a single file: what it is comes first, and
        // its name is above.
        let is_low = crate::phone::held(ui.ctx()) == crate::phone::Held::Lying;
        let is_single = self.source.entries().len() == 1;
        let has_no_room = (is_low || is_single) && sel.tab < hex_tab;
        if !has_no_room {
            ui.strong(&sel.path);
        }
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
        if has_no_room {
            // The app's own line has its name.
        } else if viewers::on_a_phone(ui) {
            // Not at the cost of the picture: the last lines matter least.
            egui::ScrollArea::both()
                .id_salt(("entry_info_area", sel.index))
                .max_height(ui.available_height() * 0.3)
                .show(ui, info);
        } else {
            info(ui);
        }
        ui.separator();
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
