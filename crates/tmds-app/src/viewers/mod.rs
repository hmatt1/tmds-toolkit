//! The viewer registry: which views a selected file gets, chosen by file type.
//!
//! Each [`Registration`] says which files it handles (`matches`, by path and/or leading bytes) and builds one
//! or more tabs for them (`open`). The app shows every matching registration's tabs first and then, for
//! **every** file, the hex view as the last tab. To add a format: write a module with a `matches` and an
//! `open` function and add a line to [`REGISTRY`]. A viewer that needs other files of the source (e.g. a model's
//! texture batch) or the GPU uses [`Open::WithContext`].

pub mod block;
pub mod lua;
pub mod nations;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub mod nations_made_up;
pub mod track;

use std::collections::HashMap;
use std::rc::Rc;

use eframe::egui;
use eframe::egui_wgpu;
use tmds_core::blocks::BlockFile;
use tmds_core::save::SaveFile;
use tmds_core::tracks::TrackSource;
use tmds_session::Score;
use tmds_session::build::TrackFromFile;

use crate::data_source::DataSource;
use crate::library::index::Meant;
use crate::stays::Stays;
use crate::tracks::my_block::ChangedBlock;

/// One tab of the centre panel for the selected file.
pub trait Viewer {
    /// The tab's label.
    fn title(&self) -> &str;
    /// Draw the tab. `bytes` are the selected file's bytes.
    fn ui(&mut self, ui: &mut egui::Ui, bytes: &[u8]);
    /// Something else is shown (called in every frame while it is): let go of what only the shown picture needs.
    fn hide(&mut self) {}
    /// A whole block that somebody wants to use on a track, since the last call.
    fn wants_use(&mut self) -> Option<Rc<BlockFile>> {
        None
    }
    /// A track that somebody wants to have, since the last call.
    fn wants_track(&mut self) -> Option<Rc<TrackFromFile>> {
        None
    }
    /// A block that has come with a track, and that somebody wants to have in their library.
    fn wants_to_keep(&mut self) -> Option<Rc<BlockFile>> {
        None
    }
    /// The same for one that they want in a copy of their game.
    fn wants_into_game(&mut self) -> Option<Rc<BlockFile>> {
        None
    }
    /// The same for one that they want to change in the block editor.
    fn wants_change(&mut self) -> Option<Rc<BlockFile>> {
        None
    }
    /// A changed block that somebody wants to see on a track, since the last call.
    fn wants_on_track(&mut self) -> Option<Rc<ChangedBlock>> {
        None
    }
}

/// The tabs a registration builds for one file.
pub type Tabs = Vec<Box<dyn Viewer>>;

/// What a context-aware viewer gets when it opens.
pub struct OpenContext<'a> {
    /// The source's entry path.
    pub path: &'a str,
    pub bytes: &'a [u8],
    /// The source the file comes from (to read related files).
    pub source: Option<Rc<dyn DataSource>>,
    /// The game that is open beside a single file, for what the file is compared with.
    pub game: Option<Rc<crate::rom_source::RomSource>>,
    /// The app's wgpu state (device, queue, egui renderer), if it runs on wgpu.
    pub render_state: Option<egui_wgpu::RenderState>,
}

/// How a registration builds its tabs.
pub enum Open {
    /// From the file alone.
    Simple(fn(path: &str, bytes: &[u8]) -> Tabs),
    /// With the source and the GPU state.
    WithContext(fn(cx: &OpenContext<'_>) -> Tabs),
}

/// A file type and how to view it.
pub struct Registration {
    /// What the registration views (logged when it is chosen).
    pub name: &'static str,
    /// Whether this registration handles the file (`path` is the source's entry path).
    pub matches: fn(path: &str, bytes: &[u8]) -> bool,
    /// The tabs for the file. Building them must not panic on bad input; errors are shown in a tab.
    pub open: Open,
}

/// Every registered file type, in priority order.
pub const REGISTRY: &[Registration] = &[
    Registration {
        name: "Block of one's own (.tmdsblock)",
        matches: block::matches,
        open: Open::WithContext(block::open),
    },
    Registration {
        name: "Track that somebody has built (.tmdstrack)",
        matches: track::matches,
        open: Open::WithContext(track::open),
    },
    Registration {
        name: "Track of TrackMania Nations Forever (.Challenge.Gbx)",
        matches: nations::matches,
        open: Open::WithContext(nations::open),
    },
    Registration {
        name: "Lua chunk (.luac, .dcsc)",
        matches: lua::matches,
        open: Open::Simple(lua::open),
    },
    Registration {
        name: "NitroSystem model (.nsbmd)",
        matches: crate::model_view::matches,
        open: Open::WithContext(crate::model_view::open),
    },
    Registration {
        name: "3D model (.glb)",
        matches: crate::model_view::glb_view::matches,
        open: Open::WithContext(crate::model_view::glb_view::tabs),
    },
];

/// A view over the whole loaded ROM rather than one file (the block catalog, ...). The app shows each as a
/// top-level mode next to "Game files" once the supported ROM is loaded; it is built when the ROM loads (cheaply: heavy
/// work waits until it is first shown) and dropped with the ROM.
pub trait SourceView {
    /// The mode's label in the menu bar.
    fn title(&self) -> &str;
    /// Shows one of the view's items by name, as `--select` asks (a track, a block), reading what it needs at once.
    /// Native only, as the command line is.
    ///
    /// # Errors
    /// What is wrong with the name, or why the item cannot be shown.
    #[cfg(not(target_arch = "wasm32"))]
    fn select(&mut self, name: &str) -> Result<(), String>;
    /// Shows ghosts by their medals (`gold,silver`) at a race time in seconds, as `--ghosts` and `--time` ask.
    ///
    /// # Errors
    /// What is wrong with the request; most views have no ghosts.
    #[cfg(not(target_arch = "wasm32"))]
    fn ghosts(&mut self, _medals: Option<&str>, _seconds: Option<f64>) -> Result<(), String> {
        Err("only the Tracks view has ghosts".to_owned())
    }
    /// Puts this block in place of the game's, to be seen and driven on, if it is a view of tracks.
    ///
    /// # Errors
    /// Why it can't be, in words.
    fn use_block(&mut self, _file: &Rc<BlockFile>) -> Result<(), String> {
        Ok(())
    }
    /// The block with a shape of its own that the tracks of this view have now: a drive that is made there needs it.
    fn worn_block(&self) -> Option<Rc<BlockFile>> {
        None
    }
    /// The next version of a block: where the tracks have an earlier one, they get it. `false`: not now, as somebody drives there.
    fn wear_next(&mut self, _file: &Rc<BlockFile>) -> bool {
        true
    }
    /// The blocks of one's own that the library has now, the one that was changed last first, if somebody builds in this view.
    fn your_blocks(&mut self, _all: &Rc<[YourBlock]>) {}
    /// Shows this block in place of the game's, if it is a view of tracks.
    fn show_block(&mut self, _block: &Rc<ChangedBlock>) {}
    /// A block of the game that somebody wants to change, since the last call.
    fn wants_to_change(&mut self) -> Option<tmds_core::blocks::BlockName> {
        None
    }
    /// The id of a block in the library with which somebody goes on, instead of beginning a new one, since the last call.
    fn wants_to_go_on(&mut self) -> Option<String> {
        None
    }
    /// A block of a track that somebody wants to have in their library, since the last call.
    fn wants_to_keep(&mut self) -> Option<Rc<BlockFile>> {
        None
    }
    /// Takes this block of the game into the block editor, if it has one, reading what it needs at once.
    fn change_block(&mut self, _block: tmds_core::blocks::BlockName) {}
    /// Takes a whole block out of its file into the block editor, if it has one. `item`: its thing in the library, whose next version it becomes.
    ///
    /// # Errors
    /// Why this version can't change it, in words.
    fn edit_block(&mut self, _file: &Rc<BlockFile>, _item: Option<Meant>) -> Result<(), String> {
        Ok(())
    }
    /// Opens this track, if it is a view of tracks, reading what it needs at once.
    fn open_track(&mut self, _track: tmds_core::tracks::TrackSource) -> bool {
        false
    }
    /// Opens a solution of a puzzle that is not here any more by its layout, if it is a view of tracks. Whether it is shown.
    fn open_laid_out(
        &mut self,
        _track: tmds_core::tracks::TrackSource,
        _layout: &tmds_core::ghosts::TrackLayout,
    ) -> bool {
        false
    }
    /// Draws the page on which somebody picks a track, if it is a view of tracks. `medals`: to watch the medal ghosts, which only races have. Whether one was
    /// opened.
    fn pick_a_track(&mut self, _ui: &mut egui::Ui, _medals: bool) -> bool {
        false
    }
    /// Draws what holds everywhere, for the page *Settings*.
    fn settings(&mut self, _ui: &mut egui::Ui) {}
    /// Draws the list of the tracks that somebody has built, with the way to begin one, if it is a view of tracks. Whether one was opened: in the builder, or
    /// `false` to be looked at.
    fn your_tracks(&mut self, _ui: &mut egui::Ui) -> Option<bool> {
        None
    }
    /// From which place the builder was opened, by its name; `None`: from a track, which is there again behind it. Whether somebody has just left it for that place.
    fn is_behind_the_builder(&mut self, _place: &str, _for_building: bool) -> bool {
        false
    }
    /// The best that the person has driven on each track, as far as the library knows.
    fn best_ones(&mut self, _all: &Rc<HashMap<TrackSource, Score>>) {}
    /// The small picture of a track from above, if it is a view of tracks and has made it already.
    fn picture_of(&self, _track: &TrackSource) -> Option<egui::TextureHandle> {
        None
    }
    /// Makes the first one of these that is still missing. Whether there was one.
    fn make_a_picture(&mut self, _ctx: &egui::Context, _of: &[TrackSource]) -> bool {
        false
    }
    /// What the open track is called, if it is a view of tracks. `None` as well while somebody builds: the builder has a bar of its own, and its own way back.
    fn is_about(&self) -> Option<String> {
        None
    }
    /// What somebody goes on with who opens this view.
    fn goes_on(&mut self, _ctx: &egui::Context) -> Option<GoesOn> {
        None
    }
    /// Somebody has clicked on that.
    fn goes_on_now(&mut self) {}
    /// These saves are open now. `arrived`: one that is to be shown. Whether this view shows the tracks in them.
    fn set_saves(&mut self, _saves: &[OpenSave], _arrived: Option<u32>) -> bool {
        false
    }
    /// What the visitor has asked for in this view since the last call.
    fn save_request(&mut self) -> Option<SaveRequest> {
        None
    }
    /// The race that this view shows, for a film that a command asks for. `ctx`: the window's.
    ///
    /// # Errors
    /// There is none, or not yet.
    #[cfg(not(target_arch = "wasm32"))]
    fn film(
        &self,
        _ctx: &egui::Context,
        _order: &crate::tracks::film::FilmOrder,
    ) -> Result<crate::tracks::film::RaceFilm, tmds_session::Error> {
        let text = "no race is on the screen";
        Err(tmds_session::Error::needs("track", text))
    }
    /// Goes on with whatever a film needs and is only there once the view has been drawn for a while: also in a window that nobody sees.
    #[cfg(not(target_arch = "wasm32"))]
    fn load_unseen(&mut self) {}
    /// Goes through what somebody can choose here, one line for each choice ([`Stays`]): it is as it was the next time.
    fn choices(&mut self, s: &mut Stays<'_>);
    /// Another view is shown (called in every frame while it is): let go of what only the shown picture needs.
    fn hide(&mut self);
    /// Whether something is open that a phone's "back" closes. `does`: close it.
    #[cfg(any(target_arch = "wasm32", test))]
    fn back(&mut self, _does: bool) -> bool {
        false
    }
    /// How many times "back" closes something here, one after the other: each needs an entry of its own in the browser's history.
    #[cfg(any(target_arch = "wasm32", test))]
    fn back_deep(&mut self) -> usize {
        usize::from(self.back(false))
    }
    /// On a phone the view's own ways, to other tracks and cameras, are in the app's bar beside the way back; on its side below that.
    fn beside(&mut self, _ui: &mut egui::Ui) {}
    /// Draw the whole view (it fills the window below the menu bar, above the status bar).
    fn ui(&mut self, ui: &mut egui::Ui);
}

/// What somebody was at the last time. No `Debug`: names are personal.
pub struct GoesOn {
    /// "Go on with", "Go on building".
    pub what: &'static str,
    pub name: String,
    pub picture: Option<egui::TextureHandle>,
}

/// A save that is open. No `Debug`: names are personal.
#[derive(Clone)]
pub struct OpenSave {
    /// Never used again in this run, and the same as long as the save is open.
    pub id: u32,
    /// What commands call it (`docs/studio/session.md` §2): `s2`, as the library does, or `s1x` for one that is only open now.
    pub call: String,
    pub name: String,
    pub save: Rc<SaveFile>,
    /// The whole file, for the library, and to take back a change; with its hash.
    pub bytes: Rc<Vec<u8>>,
    pub sha1: String,
    /// By what the file is known again when it comes once more ([`crate::library::rules::source`]).
    pub source: Option<String>,
    /// Its place in the library, if it is kept: the id, and since when, as ids begin anew after "Forget everything".
    pub kept: Option<(String, u64)>,
}

/// A block of one's own in the library, for whoever builds with it. No `Debug`: names are personal.
pub struct YourBlock {
    pub item: Meant,
    /// What it is called there.
    pub name: String,
    pub of: tmds_core::blocks::BlockName,
    /// As a track carries it, or why none can.
    pub block: Result<std::sync::Arc<tmds_core::build::Carried>, tmds_core::build::NotCarried>,
}

/// What a view asks the app to do about saves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveRequest {
    /// Let the visitor pick one.
    Open,
}

/// All but the one that is shown.
pub fn others<T>(all: &mut [T], shown: Option<usize>) -> impl Iterator<Item = &mut T> {
    let all = all.iter_mut().enumerate();
    all.filter(move |(i, _)| Some(*i) != shown).map(|(_, v)| v)
}

/// What a source view gets when it opens.
pub struct SourceContext {
    /// The ROM (for readers that need the ROM itself, e.g. overlay code).
    pub rom: Rc<crate::rom_source::RomSource>,
    /// The same ROM as a data source (game files by entry path).
    pub source: Rc<dyn DataSource>,
    /// The app's wgpu state, if it runs on wgpu.
    pub render_state: Option<egui_wgpu::RenderState>,
    /// The session, for the views that have moved to it.
    pub studio: tmds_session::Studio,
    /// Where films are made.
    pub films: crate::films::Films,
}

/// A whole-ROM view and how to build it.
pub struct SourceRegistration {
    pub name: &'static str,
    pub open: fn(cx: &SourceContext) -> Box<dyn SourceView>,
}

/// Every whole-ROM view, in menu order.
pub const SOURCE_VIEWS: &[SourceRegistration] = &[
    SourceRegistration {
        name: "Tracks (built-in tracks)",
        open: crate::tracks::open,
    },
    SourceRegistration {
        name: "Blocks (track pieces)",
        open: crate::blocks::open,
    },
    SourceRegistration {
        name: "Cars (cars and skins)",
        open: crate::cars::open,
    },
    SourceRegistration {
        name: "Pictures (menus, sprites, fonts)",
        open: crate::pictures::open,
    },
    SourceRegistration {
        name: "Sounds (sound effects)",
        open: crate::sounds::open,
    },
    SourceRegistration {
        name: "Texts (all languages)",
        open: crate::texts::open,
    },
];

/// The source views for a loaded ROM.
pub fn source_views_for(cx: &SourceContext) -> Vec<Box<dyn SourceView>> {
    SOURCE_VIEWS
        .iter()
        .map(|r| {
            log::debug!("source view: {}", r.name);
            (r.open)(cx)
        })
        .collect()
}

/// The format-specific tabs for a file (without the hex tab, which the app always adds).
pub fn viewers_for(cx: &OpenContext<'_>) -> Tabs {
    REGISTRY
        .iter()
        .filter(|r| (r.matches)(cx.path, cx.bytes))
        .flat_map(|r| {
            log::debug!("viewer: {}", r.name);
            match r.open {
                Open::Simple(open) => open(cx.path, cx.bytes),
                Open::WithContext(open) => open(cx),
            }
        })
        .collect()
}

/// The side panels of a whole-ROM view that are open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panels {
    pub list: bool,
    pub info: bool,
}

impl Panels {
    /// From this width on both fit beside the picture.
    const BOTH: f32 = 860.0;
    /// From this width on one of them does. In a narrower view, as on a phone, an open panel takes the picture's place.
    pub const ONE: f32 = 560.0;
    /// Instead of what the list's button says, for a view that has no such panel: there is no button then.
    pub const NO_LIST: &str = "";
    /// The same for the details. Its list is always beside the picture where it fits, so that only a phone has the bar.
    pub const NO_DETAILS: &str = "";
    pub const CLOSED: Self = Self {
        list: false,
        info: false,
    };
    /// The view's width before its first frame, if the panels are as somebody has left them another time.
    pub const LEFT_SO: f32 = -1.0;

    /// What fits a window `width` points wide, leaving most of it to the picture.
    pub fn for_width(width: f32) -> Self {
        Self {
            list: width >= Self::ONE,
            info: width >= Self::BOTH,
        }
    }

    /// The window has become `width` points wide, `before` it was another width: closes what no longer fits.
    pub fn shrink(&mut self, before: f32, width: f32) {
        let (had, has) = (Self::for_width(before), Self::for_width(width));
        self.list &= has.list || !had.list;
        self.info &= has.info || !had.info;
    }

    /// Which panels to show in this frame; call it before anything else is laid out. `width`: the view's in the last frame.
    /// Where not both panels fit, their buttons are in a bar above them, so that no panel can push them out, and opening one
    /// closes the other. Where both do, the buttons belong to the view's other controls ([`Panels::toggles_beside`]).
    pub fn begin(
        open: &mut Option<Self>,
        width: &mut f32,
        ui: &mut egui::Ui,
        [list, info]: [&str; 2],
    ) -> Self {
        let now = ui.available_width();
        ui.data_mut(|d| d.insert_temp(on_phone_id(), false));
        let p = open.get_or_insert_with(|| Self::for_width(now));
        p.shrink(*width, now);
        let beside = egui::Id::unique(("panels beside the picture", list, info));
        if *width == Self::LEFT_SO {
            // As far as there is room, and all of it once there is.
            ui.data_mut(|d| d.insert_temp(beside, [p.list, p.info]));
            let fits = Self::for_width(now);
            (p.list, p.info) = (p.list && fits.list, p.info && fits.info);
        } else if *width > 0.0 && !Self::toggles_beside(*width) && Self::toggles_beside(now) {
            // There is room again: as they were when there was before.
            let was = ui.data(|d| d.get_temp(beside)).unwrap_or([true, true]);
            [p.list, p.info] = was;
        }
        if Self::toggles_beside(now) {
            ui.data_mut(|d| d.insert_temp(beside, [p.list, p.info]));
        }
        *width = now;
        p.list &= list != Self::NO_LIST;
        p.info &= info != Self::NO_DETAILS;
        let mut bar_below = Self::BOTH;
        if info == Self::NO_DETAILS {
            p.list |= now >= Self::ONE;
            bar_below = Self::ONE;
        }
        if now < bar_below {
            let list_was_open = p.list;
            egui::Panel::top("side_panels").show(ui, |ui| {
                ui.horizontal(|ui| p.toggles(ui, list, info));
            });
            if p.list && p.info {
                p.list = !list_was_open;
                p.info = list_was_open;
            }
        }
        *p
    }

    /// The same in a window as small as a phone's, for a view with a layout of its own there. A panel is opened for a moment then: whatever was open
    /// where there was more room is closed.
    pub fn begin_on_phone(open: &mut Option<Self>, width: &mut f32, ui: &egui::Ui) -> Self {
        let is_new = !ui.data(|d| d.get_temp(on_phone_id())).unwrap_or(false);
        let p = open.get_or_insert(Self::CLOSED);
        if *width == Self::LEFT_SO || is_new && *width > 0.0 {
            *p = Self::CLOSED;
        }
        // There is room for one.
        p.info &= !p.list;
        ui.data_mut(|d| d.insert_temp(on_phone_id(), true));
        *width = ui.available_width();
        *p
    }

    /// Whether the buttons go among the view's other controls.
    pub fn toggles_beside(width: f32) -> bool {
        width >= Self::BOTH
    }

    /// Whether the open panel is shown instead of the picture.
    pub fn covers(self, width: f32) -> bool {
        width < Self::ONE && (self.list || self.info)
    }

    /// The buttons that open and close them, with what each says when pointed at.
    pub fn toggles(&mut self, ui: &mut egui::Ui, list: &str, info: &str) {
        if list != Self::NO_LIST {
            ui.toggle_value(&mut self.list, "List").on_hover_text(list);
        }
        if info != Self::NO_DETAILS {
            ui.toggle_value(&mut self.info, "Details")
                .on_hover_text(info);
        }
    }
}

/// Whether a view was shown in a layout for phones last ([`Panels::begin_on_phone`]).
fn on_phone_id() -> egui::Id {
    egui::Id::unique("a view was on a phone")
}

/// Whether the whole window is as narrow as a phone. The viewers of single files, which have a part of it, go by this: beside
/// the list of files that part can be narrow, too.
pub fn on_a_phone(ui: &egui::Ui) -> bool {
    ui.ctx().content_rect().width() < Panels::ONE
}

/// A small filled square for a colour legend. Painted, because egui's fonts have no square character.
pub fn swatch(ui: &mut egui::Ui, [r, g, b]: [u8; 3]) {
    let side = ui.text_style_height(&egui::TextStyle::Body) * 0.7;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 2.0, egui::Color32::from_rgb(r, g, b));
}

/// Lower-case extension of a `/`-separated path (`""` when none).
pub fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx<'a>(path: &'a str, bytes: &'a [u8]) -> OpenContext<'a> {
        OpenContext {
            path,
            bytes,
            source: None,
            game: None,
            render_state: None,
        }
    }

    #[test]
    fn small_windows_start_with_fewer_panels() {
        let p = |w| {
            let p = Panels::for_width(w);
            (p.list, p.info)
        };
        assert_eq!(p(1280.0), (true, true));
        assert_eq!(p(700.0), (true, false));
        assert_eq!(p(400.0), (false, false));
    }

    #[test]
    fn a_window_that_shrinks_closes_panels_once() {
        let mut p = Panels::for_width(1280.0);
        let open = |p: &Panels| (p.list, p.info);
        p.shrink(1280.0, 900.0);
        assert_eq!(open(&p), (true, true));
        p.shrink(900.0, 700.0);
        assert_eq!(open(&p), (true, false));
        // Opened by hand it stays, and a wider window opens nothing by itself.
        (p.list, p.info) = (false, true);
        p.shrink(700.0, 690.0);
        assert_eq!(open(&p), (false, true));
        p.shrink(690.0, 400.0);
        assert_eq!(open(&p), (false, true));
        p.shrink(400.0, 1280.0);
        assert_eq!(open(&p), (false, true));
    }

    #[test]
    fn extensions() {
        assert_eq!(extension("vfs/Scripts/config/UI.LUAC"), "luac");
        assert_eq!(extension("a/b.c/d"), "");
        assert_eq!(extension(".hidden"), "");
        assert_eq!(extension("x.dcsc"), "dcsc");
    }

    #[test]
    fn registry_picks_lua_by_extension_or_signature() {
        assert!(viewers_for(&cx("rom/arm9.bin", &[0; 16])).is_empty());
        // A broken .luac still gets its tabs (showing the error).
        assert!(!viewers_for(&cx("vfs/Scripts/x.luac", b"junk")).is_empty());
        // A dropped file with another name is recognised by the Lua signature.
        assert!(!viewers_for(&cx("dropped.bin", b"\x1bLua\x50")).is_empty());
    }

    #[test]
    fn registry_picks_models_and_survives_junk() {
        // A broken model still gets its tab (showing the error), without a GPU.
        let tabs = viewers_for(&cx("vfs/graphics/x.nsbmd", b"junk"));
        assert_eq!(tabs.len(), 1);
        assert!(!viewers_for(&cx("dropped.bin", b"BMD0\xff\xfe")).is_empty());
    }
}
