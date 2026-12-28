//! "Your tracks": the tracks a visitor built in the game, out of their save file (`docs/formats/save.md` §6,
//! `docs/formats/custom-tracks.md`). `tmds_core::save` reads the file and `tmds_core::custom` places a track; from there on it is
//! shown like a built-in one. Here are the list, what is said about a track, and what is said when there is none.
//!
//! **Privacy.** A track's and its author's name are shown here, where the game shows them, and go nowhere else: no error, no log,
//! and no type with `Debug` holds them.
//!
//! Several saves can be open. There is none that is "the" open one: the list has the tracks of all, each save under its name.

use std::rc::Rc;

use eframe::egui;
use tmds_core::custom::{CustomTrack, Missing, Note, PackedTrack, Problem, TrackHeader, missing};
use tmds_core::pieces::{Catalog, Environment};
use tmds_core::save::{IMAGE_LEN, SaveFile, Slot, SlotProblem};
use tmds_core::tracks::{CustomSource, PlaceOptions, TimeOfDay, Track, TrackLibrary, TrackSource};

use super::hills::Hills;
use super::scene::{self, Goal};
use super::{DataState, Opened, TracksView, list_row};
use crate::rom_source::RomSource;
use crate::viewers::{OpenSave, Panels, SaveRequest, swatch};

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

/// A used slot in the list. Slots of different saves can have the same `source`: only with the save it names a track.
struct Row {
    source: TrackSource,
    /// The track's name; the slot's number where nothing vouches for a name.
    name: String,
    small: String,
    mark: Mark,
    /// Why it is refused.
    reason: Option<String>,
}

/// An open save and its list.
struct Listed {
    open: OpenSave,
    /// Made with the ROM's catalog, when that has been read.
    rows: Option<Vec<Row>>,
}

/// The open saves and their lists.
#[derive(Default)]
pub struct Own {
    saves: Vec<Listed>,
    /// The save that the open track is from, if it is one of these.
    current: u32,
    /// The list shows "Your tracks" instead of an environment.
    pub listed: bool,
    /// This save has just been opened: its list is shown, and its first track.
    arrived: Option<u32>,
    /// The slot whose track is open holds another one now: a newer version of its save has come.
    changed: Option<u8>,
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
    /// It is in no save, but was built here: its number there.
    pub built: Option<u32>,
    /// Which of its blocks are somebody's own: only one that was built here can have any.
    pub hills: Hills,
}

impl OwnTrack {
    /// What somebody has called it.
    pub fn title(&self) -> String {
        self.header.track_name.shown().to_string()
    }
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
        Missing::Laps => "It is set to 0 laps, so a drive on it never ends.".into(),
        Missing::AuthorRun => {
            "It hasn't been driven to the finish since it was last changed. Until then the game doesn't offer it for races."
                .into()
        }
    }
}

impl OwnTrack {
    /// A track that was just placed, and what is known of it besides. `slot_notes`: how its slot was read.
    pub fn of(
        placed: CustomTrack,
        library: &TrackLibrary,
        slot_notes: Vec<String>,
    ) -> (Track, Self) {
        let cat = library.catalog.env(placed.track.table.environment);
        let ids = placed.track.placement.pieces.iter().map(|p| p.id);
        let mut shop: Vec<u8> = ids.filter(|id| cat.shop_entry(*id).is_some()).collect();
        shop.sort_unstable();
        shop.dedup();
        let own = Self {
            header: placed.header,
            laps: placed.laps,
            missing: placed.missing,
            notes: placed.notes,
            slot_notes,
            shop,
            built: None,
            hills: Hills::default(),
        };
        (placed.track, own)
    }

    /// It was built here, with this number.
    pub fn built_here(&mut self, number: u32) {
        self.built = Some(number);
        // Only the game wants its author to have finished it.
        self.missing.retain(|m| *m != Missing::AuthorRun);
        self.notes.retain(|n| *n != Note::DateNotSet);
    }

    /// What somebody should know before they drive there. `None`: nothing out of the ordinary.
    pub fn before_the_drive(&self) -> Option<String> {
        let lines = self.missing.iter().filter_map(|m| match m {
            Missing::Finish => {
                Some("This track has no finish: you can drive, but not arrive.")
            }
            Missing::Laps => {
                Some("This track is set to 0 laps: you can drive, but not arrive.")
            }
            Missing::SingleStart(_) if self.built.is_some() => {
                Some("This track has more than one start. You begin at the first of them.")
            }
            Missing::SingleStart(_) => Some(
                "This track has more than one start. You begin at the one that comes first in the save.",
            ),
            Missing::SeparateFinish => {
                Some("Here a lap ends at the start and at the finish, whichever you cross.")
            }
            _ => None,
        });
        let all: Vec<&str> = lines.collect();
        (!all.is_empty()).then(|| all.join(" "))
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
    /// These saves are open now, in this order.
    fn set(&mut self, saves: &[OpenSave], arrived: Option<u32>) {
        let mut old = std::mem::take(&mut self.saves);
        self.saves = saves
            .iter()
            .map(|open| {
                let same = |l: &Listed| l.open.id == open.id && l.open.sha1 == open.sha1;
                let known = old.iter().position(same);
                Listed {
                    rows: known.and_then(|k| old[k].rows.take()),
                    open: open.clone(),
                }
            })
            .collect();
        self.listed |= arrived.is_some();
        // One that has not been looked at yet still has its turn, unless it is gone.
        self.arrived = arrived.or(self.arrived.filter(|id| self.save(*id).is_some()));
    }

    fn save(&self, id: u32) -> Option<&Listed> {
        self.saves.iter().find(|l| l.open.id == id)
    }

    /// What the save is called that the open track is from.
    pub fn shown_save(&self) -> Option<&str> {
        self.save(self.current).map(|l| l.open.name.as_str())
    }

    /// Every track of every open save that can be shown: the save's id, which track, its name, and what is said of it.
    pub fn all_shown(&self) -> Vec<(u32, TrackSource, String, String)> {
        let of = |l: &Listed| {
            let rows = l.rows.iter().flatten().filter(|r| r.mark.is_shown());
            let row = |r: &Row| (l.open.id, r.source, r.name.clone(), r.small.clone());
            rows.map(row).collect::<Vec<_>>()
        };
        self.saves.iter().flat_map(of).collect()
    }

    /// The save that the open track is from.
    pub fn current(&self) -> u32 {
        self.current
    }

    /// The track that is opened next is from this one.
    pub fn go_to(&mut self, save: u32) {
        (self.current, self.listed) = (save, true);
    }

    /// The rows of the save that the open track is from.
    fn rows_beside(&self) -> impl Iterator<Item = &Row> {
        let save = self.save(self.current);
        save.into_iter().flat_map(|l| l.rows.iter().flatten())
    }

    /// Another list is shown, and no track of the save opens by itself.
    pub fn leave(&mut self) {
        (self.listed, self.arrived) = (false, None);
    }

    /// Placing showed that a track cannot be drawn, such as one with a block over the edge of the grid: the list says so from now
    /// on.
    pub fn refuse(&mut self, source: TrackSource, reason: &str) {
        let id = self.current;
        let saves = self.saves.iter_mut().filter(|l| l.open.id == id);
        let mut rows = saves.flat_map(|l| l.rows.iter_mut().flatten());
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
        self.place_in(self.current, library, rom, from, keep, options)
    }

    /// The same of the save with this id, whichever is shown.
    pub fn place_in(
        &self,
        save: u32,
        library: &TrackLibrary,
        rom: &RomSource,
        from: CustomSource,
        keep: Option<TimeOfDay>,
        options: PlaceOptions,
    ) -> Result<(Track, OwnTrack), String> {
        let CustomSource::Slot(n) = from else {
            return Err("it is not in a save".into());
        };
        let save = &self.save(save).ok_or("no save is open")?.open.save;
        let packed = save.track(n).map_err(|e| e.to_string())?;
        let time = keep.or(packed.header.time_of_day).or(Some(TimeOfDay::Day));
        let placed = rom
            .with_views(|_, vfs| CustomTrack::load(library, vfs, from, packed, time, options))?
            .map_err(|e| e.to_string())?;
        let slot = save.slots().iter().find(|s| s.number == n);
        let notes = slot.map(Slot::notes).unwrap_or_default();
        Ok(OwnTrack::of(placed, library, notes))
    }
}

/// The save, by its id in commands, and the slot that `--select s2/3` asks for. `save/3` means the first one. `None` when it asks for
/// something else.
#[cfg(not(target_arch = "wasm32"))]
pub fn selected_slot(name: &str) -> Option<Result<(Option<String>, u8), String>> {
    let (head, slot) = name.split_once('/')?;
    let save = if head.eq_ignore_ascii_case("save") {
        None
    } else {
        // `sta/easy/0` is none of them.
        let id = head.to_ascii_lowercase();
        let number = id.strip_prefix('s')?;
        let number = number.strip_suffix('x').unwrap_or(number);
        number.parse::<u64>().ok()?;
        Some(id)
    };
    let slot = slot.parse().map(|slot| (save, slot));
    Some(slot.map_err(|_| "no such slot: they are numbered 0 to 59, as in save/3".to_owned()))
}

impl TracksView {
    /// Opens a track that somebody has built, by its layout: the first one in the open saves that is it, else the one that is built here. A race and a platform
    /// track are two. Whether there is one.
    pub(super) fn open_layout(&mut self, track: TrackSource) -> bool {
        self.builder.just_built = None;
        // One of the game's with somebody's own block on it, which is open.
        let open = self.opened.as_ref();
        if open.is_some_and(|o| o.track.placement.has_own_ground() && o.track.source == track) {
            return true;
        }
        self.make_rows();
        let is_it = |s: &&Slot| s.track().and_then(PackedTrack::identity) == Some(track);
        let found = self.own.saves.iter().find_map(|l| {
            let slot = l.open.save.used_slots().find(is_it)?;
            Some((l.open.id, source_of(slot)))
        });
        let Some((id, source)) = found else {
            return self.open_built(track);
        };
        (self.own.arrived, self.own.listed, self.own.current) = (None, true, id);
        self.open(source);
        self.reveal = true;
        true
    }

    /// Takes the saves that are open now.
    pub(super) fn replace_saves(&mut self, saves: &[OpenSave], arrived: Option<u32>) {
        let before = self.own.save(self.own.current);
        let before = before.map(|l| Rc::clone(&l.open.save));
        self.own.set(saves, arrived);
        let now = self.own.save(self.own.current);
        let slot = self.selected.and_then(|s| s.as_custom());
        if slot
            .is_some_and(|s| matches!(s, CustomSource::Layout(_) | CustomSource::Solution { .. }))
        {
            // One that is built here has nothing to do with them.
            return;
        }
        let (Some(before), Some(now)) = (before, now) else {
            // A track goes with its save.
            return if now.is_none() {
                self.close_own()
            };
        };
        if let Some(CustomSource::Slot(n)) = slot
            && !Rc::ptr_eq(&before, &now.open.save)
            && before.track(n).ok() != now.open.save.track(n).ok()
        {
            // Another track in its slot is shown in its place; with none there, it is closed.
            if now.open.save.used_slots().any(|s| s.number == n) {
                self.own.changed = Some(n);
            } else {
                self.close_own();
            }
        }
    }

    fn close_own(&mut self) {
        self.own.changed = None;
        if self.selected.is_some_and(|s| s.as_custom().is_some()) {
            self.selected = None;
            self.opened = None;
            self.screen.picture.close();
            self.open_error = None;
            self.open_ghosts();
            self.screen.render_needed = true;
        }
    }

    /// Once the ROM's catalog is there: the list of the save, and, when it has just been opened, its first track.
    pub(super) fn prepare_own(&mut self, width: f32) {
        self.make_rows();
        if let Some(n) = self.own.changed.take() {
            let mut rows = self.own.rows_beside();
            let source = rows.find(|r| r.source.number == n).map(|r| r.source);
            drop(rows);
            if let Some(source) = source {
                self.open(source);
            }
        }
        let Some(id) = self.own.arrived.take() else {
            return;
        };
        let mut panels = self.panels.unwrap_or_else(|| Panels::for_width(width));
        panels.list = true;
        // On a phone the list has the window to itself.
        panels.info &= Panels::for_width(width).info;
        self.panels = Some(panels);
        self.reveal = true;
        // A track of it that is open stays open: this was only a newer version, or the same file again.
        let is_own = self.selected.is_some_and(|s| s.as_custom().is_some());
        if self.own.current == id && is_own && self.opened.is_some() {
            return;
        }
        self.own.current = id;
        let rows = self.own.rows_beside();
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

    pub(super) fn make_rows(&mut self) {
        let DataState::Ready(data) = &self.state else {
            return;
        };
        for l in self.own.saves.iter_mut().filter(|l| l.rows.is_none()) {
            l.rows = Some(rows(&l.open.save, &data.library.catalog));
        }
    }

    /// Shows the track in a slot, as `--select` asks. Without an `id` it is one of the first save.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn select_slot(&mut self, call: Option<&str>, slot: u8) -> Result<(), String> {
        let mut saves = self.own.saves.iter().map(|l| &l.open);
        let save = match call {
            None => saves
                .next()
                .ok_or("no save is open: give one after the ROM")?,
            Some(call) => saves
                .find(|s| s.call == call)
                .ok_or("no such save is open")?,
        };
        let (id, save) = (save.id, &save.save);
        // What is wrong with the slot is said here; that it is empty, too.
        if let Err(e) = save.track(slot)
            && !save.used_slots().any(|s| s.number == slot)
        {
            return Err(format!("slot {slot}: {e}"));
        }
        self.make_rows();
        self.own.arrived = None;
        self.own.listed = true;
        self.own.current = id;
        let mut rows = self.own.rows_beside();
        let source = rows.find(|r| r.source.number == slot).map(|r| r.source);
        drop(rows);
        self.open(source.ok_or("the ROM's blocks cannot be read")?);
        self.reveal = true;
        self.open_error.clone().map_or(Ok(()), Err)
    }

    /// The tracks of all open saves, or what to do to get some. Whether a track was clicked, be it the open one.
    pub(super) fn own_list(&mut self, ui: &mut egui::Ui) -> bool {
        if self.own.saves.is_empty() {
            ui.add_space(6.0);
            ui.label(
                "Tracks you built in the game are in its save file. Add that file, or drop it on the window, to see \
                 them here.",
            );
            ui.add_space(4.0);
            ui.label(
                "Emulators keep it beside the ROM or in a folder called Battery or Saves. It has the ROM's name and \
                 ends in .sav or .dsv.",
            );
            ui.add_space(8.0);
            if ui.button("Add a save…").clicked() {
                self.own.request = Some(SaveRequest::Open);
            }
            ui.add_space(4.0);
            ui.weak("The file stays on this device and is never changed.");
            return false;
        }
        let mut clicked = None;
        let is_slot = |s: &TrackSource| matches!(s.as_custom(), Some(CustomSource::Slot(_)));
        let selected = self.selected.filter(is_slot);
        let mut list = SlotList {
            selected: selected.map(|s| (self.own.current, s)),
            reveal: self.reveal && selected.is_some(),
            clicked: &mut clicked,
        };
        ui.scope(|ui| {
            ui.weak(
                "From your save file. You can look at them, drive on them, and build on a copy.",
            );
            ui.add_space(6.0);
            if let [only] = &self.own.saves[..] {
                list.show(ui, only);
            } else {
                for l in &self.own.saves {
                    // The name is one's own: it is cut off where it is too long, not broken.
                    let title = egui::RichText::new(&l.open.name).strong();
                    let open = list.reveal && self.own.current == l.open.id;
                    egui::CollapsingHeader::new(title)
                        .id_salt(("tracks_own_save", l.open.id))
                        .default_open(true)
                        .open(open.then_some(true))
                        .show_unindented(ui, |ui| list.show(ui, l));
                }
            }
            ui.add_space(8.0);
            let add = ui.button("Add a save…");
            if add
                .on_hover_text("Its tracks are listed here, too")
                .clicked()
            {
                self.own.request = Some(SaveRequest::Open);
            }
        });
        // Once is enough. If it has not been in a list yet, it will be in the next frame.
        self.reveal &= list.reveal;
        if let Some((id, source)) = clicked {
            self.own.current = id;
            self.open(source);
        }
        clicked.is_some()
    }

    /// Beside a slot that cannot be drawn: which one it is, and why.
    pub(super) fn own_refused(&self, ui: &mut egui::Ui) {
        let mut rows = self.own.rows_beside();
        let Some(r) = rows.find(|r| Some(r.source) == self.selected) else {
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
        let save = self.own.save(self.own.current);
        let sound = save.is_some_and(|l| l.open.save.warning().is_none());
        let refused = self.own.rows_beside().filter(|r| !r.mark.is_shown());
        if sound && refused.count() == 1 {
            ui.weak("Your other tracks are not affected.");
        }
    }

    /// The track in plain words.
    pub(super) fn own_about(&self, ui: &mut egui::Ui, o: &Opened, own: &OwnTrack) {
        let (t, h) = (&o.track, &own.header);
        let kind = t.source.kind;
        if t.source.puzzle().is_some() {
            return self.solution_about(ui, o, own.built);
        }
        if let Some(number) = own.built {
            self.built_heading(ui, number);
        } else {
            ui.heading(h.track_name.shown());
            ui.label(format!("by {}", h.author_name.shown()));
        }
        // With one save that is no question.
        if own.built.is_none()
            && self.own.saves.len() > 1
            && let Some(l) = self.own.save(self.own.current)
        {
            ui.weak(format!("in {}", l.open.name));
        }
        if let Some(text) = self.with_which_block() {
            ui.label(text);
        }
        ui.label(scene::kind_hint(kind));
        if own.built.is_none() {
            self.copy_button(ui, o);
        }
        ui.add_space(4.0);
        if own.missing.is_empty() {
            ui.label("It has everything that a race to the end needs.");
        } else {
            ui.strong("What it still needs");
            for m in &own.missing {
                ui.colored_label(ui.visuals().warn_fg_color, missing_text(*m));
            }
        }
        if let Some(why) = &self.no_drive {
            ui.colored_label(ui.visuals().warn_fg_color, why);
        }
        ui.add_space(4.0);
        egui::Grid::new("tracks_own_about")
            .min_row_height(crate::phone::TEXT_ROW)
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
                if own.built.is_none() {
                let stored = h.time_of_day.map(|t| self.words.time_of_day(t));
                row(
                    "Set by its author",
                    stored.unwrap_or("none that the game has; shown by day"),
                    Some("The game always races your own tracks at the time of day they were saved with."),
                );
                }
                row("Laps", &own.laps.to_string(), None);
                row("Checkpoints", &t.placement.checkpoints.len().to_string(), None);
                row("Blocks", &t.placement.pieces.len().to_string(), None);
                if own.built.is_some() {
                    return;
                }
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
        } else if own.built.is_none() {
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
        let what =
            "What you drive here and keep belongs to this track as it is now: with another block";
        ui.label(match own.built {
            Some(_) => format!("{what} or another number of laps it is another track."),
            None => format!(
                "A save doesn't keep any drives, and the game has medal ghosts only for its own races. {what}, another number of laps, or its blocks saved in another order it is another track."
            ),
        });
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

/// Draws the lists of saves, one after the other.
struct SlotList<'a> {
    /// The open track, and the save it is from.
    selected: Option<(u32, TrackSource)>,
    /// It is still to be scrolled to.
    reveal: bool,
    clicked: &'a mut Option<(u32, TrackSource)>,
}

impl SlotList<'_> {
    fn show(&mut self, ui: &mut egui::Ui, l: &Listed) {
        let save = &l.open.save;
        if let Some(w) = save.warning() {
            ui.colored_label(ui.visuals().warn_fg_color, w);
        }
        let rows = l.rows.as_deref().unwrap_or(&[]);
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
            let selected = self.selected == Some((l.open.id, r.source));
            let mut shown = list_row(ui, &r.name, &r.small, mark, selected);
            if let Some(reason) = &r.reason {
                shown = shown.on_hover_text(reason);
            }
            if self.reveal && selected {
                shown.scroll_to_me(Some(egui::Align::Center));
                self.reveal = false;
            }
            if shown.clicked() {
                *self.clicked = Some((l.open.id, r.source));
            }
        }
        ui.add_space(4.0);
        egui::CollapsingHeader::new("About this save")
            .id_salt(("tracks_own_about_save", l.open.id))
            .show(ui, |ui| about_save(ui, save, l.open.kept.is_some()));
    }
}

/// The medal goals with their colours.
pub fn medal_grid(ui: &mut egui::Ui, goals: &[Goal]) {
    ui.add_space(6.0);
    ui.strong("Medals");
    egui::Grid::new("tracks_medals")
        .min_row_height(crate::phone::TEXT_ROW)
        .num_columns(2)
        .show(ui, |ui| {
            crate::phone::dress_text(ui);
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
fn about_save(ui: &mut egui::Ui, save: &SaveFile, is_kept: bool) {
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
    ui.weak(if is_kept {
        "Your file is only read. A copy is stored on this device until you delete it."
    } else {
        "Your file is only read. It is not stored: it is gone from here when you close it or leave."
    });
}

/// The rows of the technical details that only a track of a save has.
pub fn technical_rows(own: &OwnTrack, slot: Option<u8>, row: &mut dyn FnMut(&str, String)) {
    let h = &own.header;
    let Some(slot) = slot else {
        return row("Laps as stored", h.lap_count.to_string());
    };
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
pub mod tests;
