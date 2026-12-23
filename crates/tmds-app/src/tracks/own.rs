//! "Your tracks": the tracks a visitor built in the game, out of their save file (`docs/formats/save.md` §6,
//! `docs/formats/custom-tracks.md`). `tmds_core::save` reads the file and `tmds_core::custom` places a track; from there on it is
//! shown like a built-in one. Here are the list, what is said about a track, and what is said when there is none.
//!
//! **Privacy.** A track's and its author's name are shown here, where the game shows them, and go nowhere else: no error, no log,
//! and no type with `Debug` holds them. A save is forgotten when it is closed or another one is opened.

use std::rc::Rc;

use eframe::egui;
use tmds_core::custom::{CustomTrack, Missing, Note, PackedTrack, Problem, TrackHeader, missing};
use tmds_core::pieces::{Catalog, Environment};
use tmds_core::save::{IMAGE_LEN, SaveFile, Slot, SlotProblem};
use tmds_core::tracks::{CustomSource, PlaceOptions, TimeOfDay, Track, TrackLibrary, TrackSource};

use super::scene::{self, Goal};
use super::{DataState, Opened, TracksView, list_row};
use crate::rom_source::RomSource;
use crate::viewers::{Panels, SaveRequest, swatch};

/// What `--select` calls the track in a slot: `save/3`.
#[cfg(not(target_arch = "wasm32"))]
const SELECT_PREFIX: &str = "save/";

/// How a track is marked in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Ready,
    /// It cannot be raced to the end yet, or nobody has done so.
    Unfinished,
    /// Neither of its copies is good, or its size is impossible: the game would drop it (save.md §6).
    Damaged,
    /// It cannot be drawn for another reason: the file is cut off, or a value or block in it is none of the game's.
    Refused,
}

impl Mark {
    fn is_shown(self) -> bool {
        matches!(self, Self::Ready | Self::Unfinished)
    }
}

/// A used slot in the list.
struct Row {
    source: TrackSource,
    /// The track's name; the slot's number where nothing vouches for a name.
    name: String,
    small: String,
    mark: Mark,
    /// Why it is refused.
    reason: Option<String>,
}

/// The open save and its list.
#[derive(Default)]
pub struct Own {
    save: Option<Rc<SaveFile>>,
    /// The list shows "Your tracks" instead of an environment.
    pub listed: bool,
    /// Made with the ROM's catalog, when that has been read.
    rows: Option<Vec<Row>>,
    /// The save has just been opened: its list is shown, and its first track.
    arrived: bool,
    pub request: Option<SaveRequest>,
}

/// What only a track of the visitor's own has.
pub struct OwnTrack {
    header: TrackHeader,
    /// Laps the race really has.
    laps: u8,
    missing: Vec<Missing>,
    notes: Vec<Note>,
    /// How its slot was read.
    slot_notes: Vec<String>,
    /// Ids of its blocks that the game sells, each once.
    pub shop: Vec<u8>,
}

/// Whether a time of day is all it takes to draw the track, as far as its own values and the catalog tell.
fn is_drawable(t: &PackedTrack, catalog: &Catalog) -> bool {
    let known = |env| {
        let pieces = &catalog.env(env).pieces;
        t.pieces.iter().all(|p| pieces.contains_key(&p.id))
    };
    t.problems().iter().all(|p| *p == Problem::TimeOfDay) && t.header.environment.is_some_and(known)
}

/// The slot as the source of a track. For one without a known environment it only serves to tell it from others.
fn source_of(slot: &Slot) -> TrackSource {
    let h = slot.header();
    let env = h.and_then(|h| h.environment);
    TrackSource::custom(
        CustomSource::Slot(slot.number),
        env.unwrap_or(Environment::Stadium),
        h.is_some_and(|h| h.is_platform),
    )
}

fn row(slot: &Slot, catalog: &Catalog) -> Row {
    let drawable = slot.track().filter(|t| is_drawable(t, catalog));
    let mark = match drawable {
        None if matches!(
            slot.problem(),
            Some(SlotProblem::Damaged | SlotProblem::ImpossibleSize(_))
        ) =>
        {
            Mark::Damaged
        }
        None => Mark::Refused,
        Some(t) if missing(t, catalog).is_empty() => Mark::Ready,
        Some(_) => Mark::Unfinished,
    };
    let reason = drawable.is_none().then(|| {
        let text = slot.problem_text();
        text.unwrap_or_else(|| "it has a block that this game doesn't have".to_owned())
    });
    let (name, small) = match slot.header() {
        Some(h) => {
            let env = h.environment.map_or("Unknown", Environment::name);
            (
                h.track_name.shown().to_owned(),
                format!("{env} · {}", blocks(h.piece_count.into())),
            )
        }
        None => (
            format!("Slot {}", slot.number),
            "Nothing of it can be read".to_owned(),
        ),
    };
    Row {
        source: source_of(slot),
        name,
        small,
        mark,
        reason,
    }
}

fn blocks(n: usize) -> String {
    match n {
        0 => "no blocks".to_owned(),
        1 => "1 block".to_owned(),
        n => format!("{n} blocks"),
    }
}

fn rows(save: &SaveFile, catalog: &Catalog) -> Vec<Row> {
    let mut rows: Vec<Row> = save.used_slots().map(|s| row(s, catalog)).collect();
    // The game keeps names different, but a file need not: then the slot tells them apart.
    let names: Vec<String> = rows.iter().map(|r| r.name.clone()).collect();
    for r in &mut rows {
        if names.iter().filter(|n| **n == r.name).count() > 1 {
            r.name = format!("{} (slot {})", r.name, r.source.number);
        }
    }
    rows
}

/// What a track still needs, in words for its author.
fn missing_text(m: Missing) -> String {
    match m {
        Missing::Blocks => "It has no blocks yet.".into(),
        Missing::Start => "It has no start yet: a start block or a multilap block.".into(),
        Missing::SingleStart(n) => format!("It has {n} starts, but may only have one."),
        Missing::Finish => "It has no finish yet.".into(),
        Missing::SeparateFinish => {
            "It is a multilap track, whose start is also the finish, so it can't have another finish."
                .into()
        }
        Missing::Checkpoint => "It is a multilap track, which needs at least one checkpoint.".into(),
        Missing::Laps => "It is set to 0 laps, so nobody could ever finish it.".into(),
        Missing::AuthorRun => {
            "It hasn't been driven to the finish since it was last changed. Until then the game doesn't offer it for races."
                .into()
        }
    }
}

/// An oddity in words, `None` for what is said elsewhere or matters only in the technical details.
fn note_text(n: Note) -> Option<String> {
    match n {
        Note::NegativeTime => Some("One of its times is below zero.".into()),
        Note::GoalsOutOfOrder => Some("Its medal goals are not in the usual order.".into()),
        Note::LapsIgnored(n) => Some(format!(
            "It is set to {n} laps, but without a multilap start it is driven once."
        )),
        Note::UnusedBits | Note::UnknownDifficulty(_) | Note::DateNotSet | Note::SharedCells(_) => {
            None
        }
    }
}

impl Own {
    /// Another save, or none.
    fn set(&mut self, save: Option<Rc<SaveFile>>) {
        *self = Self {
            arrived: save.is_some(),
            listed: self.listed || save.is_some(),
            save,
            ..Self::default()
        };
    }

    /// Another list is shown, and no track of the save opens by itself.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn leave(&mut self) {
        (self.listed, self.arrived) = (false, false);
    }

    /// Placing showed that a track cannot be drawn, such as one with a block over the edge of the grid: the list says so from now
    /// on.
    pub fn refuse(&mut self, source: TrackSource, reason: &str) {
        let mut rows = self.rows.iter_mut().flatten();
        if let Some(r) = rows.find(|r| r.source == source && r.mark.is_shown()) {
            (r.mark, r.reason) = (Mark::Refused, Some(reason.to_owned()));
        }
    }

    /// Places the track in a slot. One without a valid time of day is shown by day.
    pub fn place(
        &self,
        library: &TrackLibrary,
        rom: &RomSource,
        from: CustomSource,
        keep: Option<TimeOfDay>,
        options: PlaceOptions,
    ) -> Result<(Track, OwnTrack), String> {
        let CustomSource::Slot(n) = from else {
            return Err("it is not in a save".into());
        };
        let save = self.save.as_ref().ok_or("no save is open")?;
        let packed = save.track(n).map_err(|e| e.to_string())?;
        let time = keep.or(packed.header.time_of_day).or(Some(TimeOfDay::Day));
        let placed = rom
            .with_views(|_, vfs| CustomTrack::load(library, vfs, from, packed, time, options))?
            .map_err(|e| e.to_string())?;
        let slot = save.slots().iter().find(|s| s.number == n);
        let cat = library.catalog.env(placed.track.table.environment);
        let ids = placed.track.placement.pieces.iter().map(|p| p.id);
        let mut shop: Vec<u8> = ids.filter(|id| cat.shop_entry(*id).is_some()).collect();
        shop.sort_unstable();
        shop.dedup();
        let own = OwnTrack {
            header: placed.header,
            laps: placed.laps,
            missing: placed.missing,
            notes: placed.notes,
            slot_notes: slot.map(Slot::notes).unwrap_or_default(),
            shop,
        };
        Ok((placed.track, own))
    }
}

/// The slot that `--select save/3` asks for; `None` when it asks for something else.
#[cfg(not(target_arch = "wasm32"))]
pub fn selected_slot(name: &str) -> Option<Result<u8, String>> {
    let head = name.get(..SELECT_PREFIX.len())?;
    if !head.eq_ignore_ascii_case(SELECT_PREFIX) {
        return None;
    }
    let slot = &name[SELECT_PREFIX.len()..];
    Some(
        slot.parse().map_err(|_| {
            format!("no such slot: they are numbered 0 to 59, as in {SELECT_PREFIX}3")
        }),
    )
}

impl TracksView {
    /// Takes the save that has been opened, or forgets the one that was.
    pub(super) fn replace_save(&mut self, save: Option<Rc<SaveFile>>) {
        self.own.set(save);
        // A track of the old save goes with it.
        self.close_own();
    }

    fn close_own(&mut self) {
        if self.selected.is_some_and(|s| s.as_custom().is_some()) {
            self.selected = None;
            self.opened = None;
            self.shown = None;
            self.loading = None;
            self.open_error = None;
            self.open_ghosts();
            self.render_needed = true;
        }
    }

    /// Once the ROM's catalog is there: the list of the save, and, when it has just been opened, its first track.
    pub(super) fn prepare_own(&mut self, width: f32) {
        self.make_rows();
        if !std::mem::take(&mut self.own.arrived) {
            return;
        }
        let mut panels = self.panels.unwrap_or_else(|| Panels::for_width(width));
        panels.list = true;
        // On a phone the list has the window to itself.
        panels.info &= Panels::for_width(width).info;
        self.panels = Some(panels);
        let rows = self.own.rows.iter().flatten();
        let all: Vec<TrackSource> = rows
            .filter(|r| r.mark.is_shown())
            .map(|r| r.source)
            .collect();
        for source in all {
            self.open(source);
            if self.opened.is_some() || self.open_error.is_none() {
                return;
            }
        }
        // None of them: the marks say so, and a built-in track is shown.
        self.close_own();
    }

    fn make_rows(&mut self) {
        if let (None, Some(save), DataState::Ready(data)) =
            (&self.own.rows, &self.own.save, &self.state)
        {
            self.own.rows = Some(rows(save, &data.library.catalog));
        }
    }

    /// Shows the track in a slot, as `--select` asks.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn select_slot(&mut self, slot: u8) -> Result<(), String> {
        let save = self.own.save.as_ref();
        let save = save.ok_or("no save is open: give one after the ROM")?;
        // What is wrong with the slot is said here; that it is empty, too.
        if let Err(e) = save.track(slot)
            && !save.used_slots().any(|s| s.number == slot)
        {
            return Err(format!("slot {slot}: {e}"));
        }
        self.make_rows();
        let mut rows = self.own.rows.iter().flatten();
        let source = rows.find(|r| r.source.number == slot).map(|r| r.source);
        self.own.arrived = false;
        self.own.listed = true;
        self.open(source.ok_or("the ROM's blocks cannot be read")?);
        self.reveal = true;
        self.open_error.clone().map_or(Ok(()), Err)
    }

    /// The list of the save's tracks, or what to do to get one. Whether a track was clicked, be it the open one.
    pub(super) fn own_list(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(save) = self.own.save.clone() else {
            ui.add_space(6.0);
            ui.label(
                "Tracks you built in the game are in its save file. Open that file, or drop it on the window, to see \
                 them here.",
            );
            ui.add_space(4.0);
            ui.label(
                "Emulators keep it beside the ROM or in a folder called Battery or Saves. It has the ROM's name and \
                 ends in .sav or .dsv.",
            );
            ui.add_space(8.0);
            if ui.button("Open a save…").clicked() {
                self.own.request = Some(SaveRequest::Open);
            }
            ui.add_space(4.0);
            ui.weak("The file stays on this device and is never changed.");
            return false;
        };
        ui.horizontal_wrapped(|ui| {
            if ui.button("Open another save…").clicked() {
                self.own.request = Some(SaveRequest::Open);
            }
            if ui
                .button("Close it")
                .on_hover_text("Forget this save. The file itself stays as it is.")
                .clicked()
            {
                self.own.request = Some(SaveRequest::Close);
            }
        });
        if let Some(w) = save.warning() {
            ui.colored_label(ui.visuals().warn_fg_color, w);
        }
        let rows = self.own.rows.as_deref().unwrap_or(&[]);
        let mut clicked = None;
        egui::ScrollArea::vertical()
            .id_salt("tracks_own_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.0);
                if let Some(p) = save.list_problem() {
                    let text = format!("Your tracks can't be shown: {p}.");
                    ui.colored_label(ui.visuals().warn_fg_color, text);
                } else if rows.is_empty() {
                    ui.label("This save has no custom tracks.");
                }
                for r in rows {
                    let mark = match r.mark {
                        Mark::Ready => None,
                        Mark::Unfinished => Some(("not finished yet", ui.visuals().warn_fg_color)),
                        Mark::Damaged => Some(("damaged", ui.visuals().error_fg_color)),
                        Mark::Refused => Some(("can't be shown", ui.visuals().error_fg_color)),
                    };
                    let selected = self.selected == Some(r.source);
                    let mut shown = list_row(ui, &r.name, &r.small, mark, selected);
                    if let Some(reason) = &r.reason {
                        shown = shown.on_hover_text(reason);
                    }
                    if self.reveal && selected {
                        shown.scroll_to_me(Some(egui::Align::Center));
                        self.reveal = false;
                    }
                    if shown.clicked() {
                        clicked = Some(r.source);
                    }
                }
                ui.add_space(8.0);
                ui.collapsing("About this save", |ui| about_save(ui, &save));
            });
        if let Some(s) = clicked {
            self.open(s);
        }
        clicked.is_some()
    }

    /// Beside a slot that cannot be drawn: which one it is, and why.
    pub(super) fn own_refused(&self, ui: &mut egui::Ui) {
        let rows = self.own.rows.iter().flatten();
        let Some(r) = rows.into_iter().find(|r| Some(r.source) == self.selected) else {
            return;
        };
        ui.heading(&r.name);
        ui.label("This track can't be shown.");
        if let Some(e) = &self.open_error {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
        ui.add_space(4.0);
        ui.weak("Nothing in the save has been changed.");
        // Only where nothing speaks against it.
        let sound = self
            .own
            .save
            .as_ref()
            .is_some_and(|s| s.warning().is_none());
        let refused = self
            .own
            .rows
            .iter()
            .flatten()
            .filter(|r| !r.mark.is_shown());
        if sound && refused.count() == 1 {
            ui.weak("Your other tracks are not affected.");
        }
    }

    /// The track in plain words.
    pub(super) fn own_about(&self, ui: &mut egui::Ui, o: &Opened, own: &OwnTrack) {
        let (t, h) = (&o.track, &own.header);
        let kind = t.source.kind;
        ui.heading(h.track_name.shown());
        ui.label(format!("by {}", h.author_name.shown()));
        ui.label(scene::kind_hint(kind));
        ui.add_space(4.0);
        if own.missing.is_empty() {
            ui.label("It has everything that a race to the end needs.");
        } else {
            ui.strong("What it still needs");
            for m in &own.missing {
                ui.colored_label(ui.visuals().warn_fg_color, missing_text(*m));
            }
        }
        ui.add_space(4.0);
        egui::Grid::new("tracks_own_about")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                let mut row = |k: &str, v: &str, hover: Option<&str>| {
                    let name = ui.label(k);
                    let value = ui.add(egui::Label::new(v).wrap());
                    if let Some(hover) = hover {
                        name.on_hover_text(hover);
                        value.on_hover_text(hover);
                    }
                    ui.end_row();
                };
                row("Type", scene::kind_label(kind), None);
                row("Environment", t.table.environment.name(), None);
                row("Time of day", self.words.time_of_day(self.time_of_day), None);
                let stored = h.time_of_day.map(|t| self.words.time_of_day(t));
                row(
                    "Set by its author",
                    stored.unwrap_or("none that the game has; shown by day"),
                    Some("The game always races your own tracks at the time of day they were saved with."),
                );
                row("Laps", &own.laps.to_string(), None);
                row("Checkpoints", &t.placement.checkpoints.len().to_string(), None);
                row("Blocks", &t.placement.pieces.len().to_string(), None);
                row(
                    "Difficulty",
                    h.difficulty().map_or("unknown", |d| self.words.difficulty(d)),
                    Some("What the author chose. It changes nothing."),
                );
                row(
                    "Last saved",
                    &h.date.text().unwrap_or_else(|| "date not set".into()),
                    Some("By the clock of the console it was saved on."),
                );
            });
        if let Some((how, goals)) = scene::own_goals(h) {
            medal_grid(ui, &goals);
            ui.weak(how);
        } else {
            ui.add_space(6.0);
            ui.strong("Medals");
            ui.label("No goals are set. The game sets them when the track is driven to the finish in the editor.");
        }
        let notes: Vec<String> = scene::curiosities(t)
            .into_iter()
            .filter(|n| n != scene::NO_START)
            .chain(own.notes.iter().filter_map(|n| note_text(*n)))
            .chain(own.slot_notes.iter().map(|n| format!("In the save: {n}.")))
            .collect();
        if !notes.is_empty() {
            ui.add_space(6.0);
            ui.strong("Good to know");
            for n in notes {
                ui.label(n);
            }
        }
        ui.add_space(6.0);
        ui.strong("Ghosts");
        ui.label("There are none: a save doesn't keep any drives, and the game has medal ghosts only for its own races.");
        if !self.stock_names.is_empty() {
            ui.add_space(6.0);
            let title = format!("Blocks from the shop ({})", self.stock_names.len());
            egui::CollapsingHeader::new(title)
                .id_salt("tracks_own_shop")
                .show(ui, |ui| {
                    ui.weak("You buy these with coppers before you can build with them. Racing needs none.");
                    for name in &self.stock_names {
                        ui.label(name);
                    }
                });
        }
    }
}

/// The medal goals with their colours.
pub fn medal_grid(ui: &mut egui::Ui, goals: &[Goal]) {
    ui.add_space(6.0);
    ui.strong("Medals");
    egui::Grid::new("tracks_medals")
        .num_columns(2)
        .show(ui, |ui| {
            for g in goals {
                ui.horizontal(|ui| {
                    swatch(ui, g.color);
                    ui.label(g.medal);
                });
                ui.strong(&g.text);
                ui.end_row();
            }
        });
}

/// The file itself: its kind, size and oddities, nothing of what is in it.
fn about_save(ui: &mut egui::Ui, save: &SaveFile) {
    ui.label(format!(
        "Kind: {}; {} of {IMAGE_LEN} bytes",
        save.container().name(),
        save.data_len().min(IMAGE_LEN)
    ));
    let (good, all) = (save.good_tables(), save.tables().len());
    ui.label(format!("{good} of its {all} parts are undamaged."));
    for n in save.notes() {
        ui.label(format!("Note: {n}."));
    }
    ui.weak("The file is only read, and forgotten when you close it or leave.");
}

/// The rows of the technical details that only a track of a save has.
pub fn technical_rows(own: &OwnTrack, slot: u8, row: &mut dyn FnMut(&str, String)) {
    let h = &own.header;
    row("Slot of the save", format!("{slot} (of 0 to 59)"));
    row("Laps as stored", h.lap_count.to_string());
    let t = &h.times;
    row(
        "Stored times (raw)",
        format!(
            "author {}, gold {}, silver {}, bronze {}",
            t.author, t.gold, t.silver, t.bronze
        ),
    );
    let d = &h.date;
    row(
        "Stored date",
        format!(
            "year {}, month {}, day {}, {}:{:02}",
            d.year, d.month, d.day, d.hour, d.minute
        ),
    );
    for n in &own.notes {
        row("Note", n.to_string());
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "own_tests.rs"]
mod tests;
