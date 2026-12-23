//! The list of all ghosts of the track, beside the picture (`docs/studio/ghost-list.md`): a name, a time and a switch for each, and below it what
//! can be done with those that are selected. It reads the session's state and sends commands. How it is sorted, what is looked for, and which
//! parts are open is this window's.

#![forbid(clippy::disallowed_methods)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use eframe::egui;
use tmds_core::ghosts::{SplitPoint, TICK};
use tmds_session::{
    Change, CsvPreview, Driver, FileFrom, GhostKey, GhostKind, Ghosts, GhostsDuplicate,
    GhostsFollow, GhostsImportCsv, GhostsMove, GhostsRemove, GhostsSelect, GhostsSet, LinesSet,
    MAX_OFFSET, Rgb, SKINS, SOLID, SelectHow, State, Which, Whose,
};

use super::ghost_ui::{gap_color, goal, raw_time};
use super::ghosts::color_in;
use super::{TracksView, scene};
use crate::loader::{LoadEvent, Loader};
use crate::save::{Kind, Saver};
use crate::viewers::Panels;
use crate::widgets::{Choice, Pick, Scale, Widgets};

/// Up to so many ghosts have a button each wherever one is chosen; more are chosen in the list.
pub const FEW: usize = 6;
const ROW: f32 = 36.0;
/// The least of the list that is seen, and how much of the page it takes at most.
const LEAST_ROWS: f32 = 4.5;
const MOST_OF_PAGE: f32 = 0.5;
/// The places at the left and at the right of a row.
const SWITCH: f32 = 26.0;
const CIRCLE: f32 = 30.0;
const TIME: f32 = 70.0;
/// Rows of a table's preview that are written out.
const TOLD: usize = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Track,
    Ghosts,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sort {
    /// The ghosts' own order.
    #[default]
    Own,
    Name,
    Time,
    Start,
    Kind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Group {
    #[default]
    No,
    Kind,
    Tag,
}

/// What of the list is seen, and in which order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Seen {
    sort: Sort,
    group: Group,
    find: String,
    kind: Option<GhostKind>,
    tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    /// Of a group, with how many there are in it.
    Head(String, usize),
    Ghost(GhostKey),
}

/// What is worked out once for each state of the session and what is seen of it.
struct Kept {
    of: (u64, Seen),
    rows: Rc<[Row]>,
    /// Every tag that a ghost here has.
    tags: Rc<[String]>,
}

/// A table that somebody has opened, and what it would change.
struct Table {
    from: FileFrom,
    /// The session's state that this holds for.
    revision: u64,
    would: Result<CsvPreview, String>,
}

pub struct GhostList {
    page: Page,
    /// The bar's button was pressed.
    pub asked: Cell<bool>,
    seen: Seen,
    finds: bool,
    /// A click adds to those that are selected: for a finger.
    several: bool,
    looks: bool,
    tags: bool,
    table_open: bool,
    /// The one that was clicked last, from which Shift takes all.
    anchor: Cell<Option<GhostKey>>,
    /// Steps between each and the next one, for a row of starts.
    each: i32,
    kept: RefCell<Option<Kept>>,
    loader: Loader,
    saver: Saver,
    table: Option<Table>,
}

impl Default for GhostList {
    fn default() -> Self {
        Self {
            page: Page::Track,
            asked: Cell::new(false),
            seen: Seen::default(),
            finds: false,
            several: false,
            looks: false,
            tags: false,
            table_open: false,
            anchor: Cell::new(None),
            each: 10,
            kept: RefCell::new(None),
            loader: Loader::default(),
            saver: Saver::default(),
            table: None,
        }
    }
}

fn kind_name(k: GhostKind) -> &'static str {
    match k {
        GhostKind::Medal => "medal",
        GhostKind::Drive => "drive",
        GhostKind::File => "file",
        GhostKind::Run => "run",
    }
}

fn kinds_name(k: GhostKind) -> &'static str {
    match k {
        GhostKind::Medal => "Medals",
        GhostKind::Drive => "Drives",
        GhostKind::File => "Files",
        GhostKind::Run => "Runs",
    }
}

/// The parts of a ghost's row that can be clicked: `row`, `shown` and `followed`.
pub fn id(what: &str, key: GhostKey) -> egui::Id {
    egui::Id::unique(("tracks_ghost", what, key.to_string()))
}

/// So many steps as a time, without a sign.
fn as_time(steps: i32) -> String {
    let raw = i64::from(steps).abs() * i64::from(TICK);
    scene::time_text(i32::try_from(raw).unwrap_or(i32::MAX))
}

/// "10 steps later".
fn start_words(steps: i32) -> String {
    let s = if steps.abs() == 1 { "" } else { "s" };
    let when = if steps < 0 { "earlier" } else { "later" };
    format!("{} step{s} {when}", steps.abs())
}

/// The text without what does not fit in `width`.
fn cut(
    ui: &egui::Ui,
    text: &str,
    size: f32,
    color: egui::Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let font = egui::FontId::proportional(size);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    ui.painter().layout_job(job)
}

impl Kept {
    fn new(s: &State, seen: &Seen) -> Self {
        struct One {
            key: GhostKey,
            name: String,
            time: Option<u32>,
            start: i32,
            kind: GhostKind,
            tags: Vec<String>,
        }
        let find = seen.find.trim().to_lowercase();
        let mut tags = std::collections::BTreeSet::new();
        let mut all = Vec::new();
        for e in s.race.iter().flat_map(|r| &r.ghosts) {
            let whose = s.whose(e.key);
            let own: Vec<String> = whose
                .into_iter()
                .flat_map(|w| s.doc.tags(w))
                .map(|t| t.to_string())
                .collect();
            tags.extend(own.iter().cloned());
            let one = One {
                key: e.key,
                name: s
                    .doc
                    .name(e.key)
                    .map_or_else(|| e.key.to_string(), str::to_owned),
                time: s.race.as_ref().and_then(|r| r.driver(e.key)?.time_raw()),
                start: e.offset,
                kind: s.doc.kind(e.key),
                tags: own,
            };
            let has_tag = |t: &String| one.tags.iter().any(|o| o.eq_ignore_ascii_case(t));
            let is_found = find.is_empty() || one.name.to_lowercase().contains(&find);
            if is_found
                && seen.kind.is_none_or(|k| k == one.kind)
                && seen.tag.as_ref().is_none_or(has_tag)
            {
                all.push(one);
            }
        }
        match seen.sort {
            Sort::Own => {}
            Sort::Name => all.sort_by_cached_key(|o| o.name.to_lowercase()),
            // Whoever has not finished comes last.
            Sort::Time => all.sort_by_key(|o| o.time.unwrap_or(u32::MAX)),
            Sort::Start => all.sort_by_key(|o| o.start),
            Sort::Kind => all.sort_by_key(|o| o.kind),
        }
        let mut rows = Vec::new();
        let mut put = |title: String, some: Vec<&One>| {
            if !some.is_empty() {
                rows.push(Row::Head(title, some.len()));
                rows.extend(some.into_iter().map(|o| Row::Ghost(o.key)));
            }
        };
        match seen.group {
            Group::No => rows.extend(all.iter().map(|o| Row::Ghost(o.key))),
            Group::Kind => {
                for k in GhostKind::ALL {
                    let some = all.iter().filter(|o| o.kind == k).collect();
                    put(kinds_name(k).to_owned(), some);
                }
            }
            Group::Tag => {
                // One with several tags is in the group of its first: nobody is in the list twice.
                for t in &tags {
                    let some = all.iter().filter(|o| o.tags.first() == Some(t)).collect();
                    put(t.clone(), some);
                }
                let some = all.iter().filter(|o| o.tags.is_empty()).collect();
                put("Without a tag".to_owned(), some);
            }
        }
        Self {
            of: (s.revision, seen.clone()),
            rows: rows.into(),
            tags: tags.into_iter().collect(),
        }
    }

    fn keys(&self) -> impl Iterator<Item = GhostKey> + '_ {
        self.rows.iter().filter_map(|r| match r {
            Row::Ghost(k) => Some(*k),
            Row::Head(..) => None,
        })
    }
}

impl GhostList {
    /// What a click on a row selects.
    fn selects(&self, key: GhostKey, how: Pick, now: &State) -> GhostsSelect {
        let how = match how {
            Pick::Only if self.several => Pick::Also,
            h => h,
        };
        let is_selected = now.stage.selected.contains(&key);
        let of = |ghosts: Ghosts, how| GhostsSelect {
            ghosts: Some(ghosts),
            how,
        };
        let kept = self.kept.borrow();
        let place = |k: GhostKey| kept.as_ref()?.keys().position(|o| o == k);
        if let Pick::UpTo = how
            && let (Some(a), Some(b)) = (self.anchor.get().and_then(place), place(key))
        {
            let (from, to) = (a.min(b), a.max(b));
            let all = kept.iter().flat_map(Kept::keys);
            return of(all.skip(from).take(to - from + 1).collect(), SelectHow::Set);
        }
        self.anchor.set(Some(key));
        match how {
            Pick::Also if is_selected => of(key.into(), SelectHow::Remove),
            Pick::Also => of(key.into(), SelectHow::Add),
            // Clicked again, it is let go.
            _ if is_selected && now.stage.selected.len() == 1 => GhostsSelect::of(),
            _ => of(key.into(), SelectHow::Set),
        }
    }
}

/// What is known of those that are selected.
struct Chosen {
    ghosts: Ghosts,
    count: usize,
    /// The first of them, whose values are shown.
    first: GhostKey,
    whose: Whose,
    /// How many are locked and shown.
    locked: usize,
    shown: usize,
}

impl Chosen {
    /// A command for them with nothing in it yet.
    fn set(&self) -> GhostsSet {
        GhostsSet::of(self.ghosts.clone())
    }
}

impl TracksView {
    /// The only ghost that is selected, or the one that is followed if none is.
    pub(super) fn chosen_ghost(&self) -> Option<GhostKey> {
        let s = self.playback.state();
        let selected = &s.stage.selected;
        match selected.len() {
            0 => s.focus().map(|f| f.0),
            1 => selected.first().copied(),
            _ => None,
        }
    }

    /// The bar's button opens the list, or closes it if it is there.
    pub(super) fn open_list_if_asked(&mut self) {
        if !self.list.asked.take() {
            return;
        }
        let mut panels = self.panels.unwrap_or_else(|| Panels::for_width(self.width));
        let is_open = panels.info && self.list.page == Page::Ghosts;
        self.list.page = Page::Ghosts;
        panels.info = !is_open;
        // In a narrow window one takes the other's place.
        panels.list &= !panels.info || Panels::toggles_beside(self.width);
        self.panels = Some(panels);
    }

    /// The two pages of the details, and the one with the ghosts. Whether that is the one that is open.
    pub(super) fn ghost_page(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.playback.has_race() {
            return false;
        }
        let count = self.playback.list().len();
        ui.horizontal(|ui| {
            let studio = self.playback.studio.clone();
            let w = &mut Widgets::new(ui, &studio);
            for (page, text, hover) in [
                (Page::Track, "Track".to_owned(), "What is known about this track"),
                (
                    Page::Ghosts,
                    format!("Ghosts ({count})"),
                    "All ghosts of this track: show and hide them, follow one, and change how they look",
                ),
            ] {
                let button = egui::Button::selectable(self.list.page == page, text);
                if w.button_here(button.min_size(egui::vec2(70.0, 24.0)), hover) {
                    self.list.page = page;
                }
            }
        });
        ui.add_space(4.0);
        if self.list.page == Page::Track {
            return false;
        }
        self.ghosts_page(ui);
        true
    }

    pub(super) fn ghosts_page(&mut self, ui: &mut egui::Ui) {
        self.read_table(ui.ctx());
        if self.list.table.is_some() {
            return self.table_card(ui);
        }
        self.list_head(ui);
        self.list_rows(ui);
        self.select_line(ui);
        self.older_line(ui);
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("tracks_ghosts_below")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.own_ghost(ui);
                self.selected_card(ui);
                ui.add_space(6.0);
                ui.strong("Lines, cars and times");
                self.ghost_more(ui);
                self.table_buttons(ui);
            });
    }

    // --- the list ---------------------------------------------------------------------------------------------

    fn kept_rows(&self) -> (Rc<[Row]>, Rc<[String]>) {
        let s = self.playback.state();
        let mut kept = self.list.kept.borrow_mut();
        let is_same = |k: &Kept| k.of.0 == s.revision && k.of.1 == self.list.seen;
        if !kept.as_ref().is_some_and(is_same) {
            *kept = Some(Kept::new(&s, &self.list.seen));
        }
        kept.as_ref().map_or_else(
            || (Rc::from([]), Rc::from([])),
            |k| (Rc::clone(&k.rows), Rc::clone(&k.tags)),
        )
    }

    /// How many are shown, and with more than the medals how the list is sorted and what is looked for.
    fn list_head(&mut self, ui: &mut egui::Ui) {
        let list = self.playback.list();
        let on = list.iter().filter(|k| self.playback.is_on(**k)).count();
        let has_more = list.iter().any(|k| k.medal().is_none());
        if !has_more {
            return;
        }
        let studio = self.playback.studio.clone();
        let (_, tags) = self.kept_rows();
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Label::new(format!("{on} of {} shown", list.len())).selectable(false));
            let w = &mut Widgets::new(ui, &studio);
            for (text, on, hover) in [
                ("Show all", true, "Every ghost of this track"),
                ("Hide all", false, "Nobody is left on the track"),
            ] {
                w.button(egui::Button::new(text).small(), hover, || GhostsSet {
                    shown: on.into(),
                    ..GhostsSet::of(Which::All)
                });
            }
            let find = egui::Button::selectable(self.list.finds, "Find and sort");
            if w.button_here(
                find,
                "Look for some of them, or put the list in another order",
            ) {
                self.list.finds = !self.list.finds;
                if !self.list.finds {
                    self.list.seen = Seen::default();
                }
            }
        });
        if !self.list.finds {
            return;
        }
        let seen = &mut self.list.seen;
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &studio);
            let id = egui::Id::unique("tracks_find_ghost");
            w.field_here(id, 120.0, "Part of a name", &mut seen.find);
            for k in GhostKind::ALL {
                let on = seen.kind == Some(k);
                let button = egui::Button::selectable(on, kinds_name(k));
                if w.button_here(button, "Only these") {
                    seen.kind = (!on).then_some(k);
                }
            }
            for t in tags.iter() {
                let on = seen.tag.as_ref() == Some(t);
                let button = egui::Button::selectable(on, format!("#{t}"));
                if w.button_here(button, "Only those with this tag") {
                    seen.tag = (!on).then(|| t.clone());
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Label::new("Sort").selectable(false));
            let w = &mut Widgets::new(ui, &studio);
            for (sort, text, hover) in [
                (
                    Sort::Own,
                    "Own order",
                    "The order in which names and cars lie over each other",
                ),
                (Sort::Name, "Name", "From A to Z"),
                (Sort::Time, "Time", "The fastest first"),
                (Sort::Start, "Start", "Whoever starts first is the first"),
                (Sort::Kind, "Kind", "Medals, drives, files, runs"),
            ] {
                if w.button_here(egui::Button::selectable(seen.sort == sort, text), hover) {
                    seen.sort = sort;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Label::new("Groups").selectable(false));
            let w = &mut Widgets::new(ui, &studio);
            for (group, text) in [
                (Group::No, "None"),
                (Group::Kind, "Kind"),
                (Group::Tag, "Tag"),
            ] {
                if w.button_here(egui::Button::selectable(seen.group == group, text), "") {
                    seen.group = group;
                }
            }
        });
        let (rows, _) = self.kept_rows();
        let found: Vec<GhostKey> = rows
            .iter()
            .filter_map(|r| match r {
                Row::Ghost(k) => Some(*k),
                Row::Head(..) => None,
            })
            .collect();
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &studio);
            w.enabled = !found.is_empty();
            let hover = "What you do below the list is then done with all of them";
            let text = format!("Select these {}", found.len());
            w.button(egui::Button::new(text), hover, || GhostsSelect {
                ghosts: Some(found.iter().copied().collect()),
                ..GhostsSelect::of()
            });
            if self.list.seen.sort != Sort::Own && found.len() > 1 {
                let hover = "Makes this the ghosts' own order. Those that you do not see here stay where they are. Ctrl+Z undoes it.";
                w.button(egui::Button::new("Keep this order"), hover, || GhostsMove {
                    after: Some(found[0].into()),
                    ..GhostsMove::of(found[1..].iter().copied().collect::<Ghosts>())
                });
            }
        });
    }

    fn list_rows(&mut self, ui: &mut egui::Ui) {
        let (rows, _) = self.kept_rows();
        ui.horizontal(|ui| {
            let text = |t: &str| egui::RichText::new(t.to_owned()).size(11.0).weak();
            ui.add(egui::Label::new(text("Show")).selectable(false));
            let right = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(right, |ui| {
                ui.add(egui::Label::new(text("Follow")).selectable(false));
            });
        });
        if rows.is_empty() {
            ui.weak("No ghost is like that.");
            return;
        }
        let room = ui.available_height();
        let most = (room * MOST_OF_PAGE).max(LEAST_ROWS * ROW);
        let space = ui.spacing().item_spacing;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical()
            .id_salt("tracks_ghosts_rows")
            .max_height(most)
            .auto_shrink([false, true])
            .show_rows(ui, ROW, rows.len(), |ui, seen| {
                for i in seen {
                    let size = egui::vec2(ui.available_width(), ROW);
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    match &rows[i] {
                        Row::Head(title, n) => {
                            let at = rect.left_bottom() + egui::vec2(4.0, -6.0);
                            let text = format!("{title} ({n})");
                            let font = egui::FontId::proportional(13.0);
                            let color = ui.visuals().strong_text_color();
                            ui.painter()
                                .text(at, egui::Align2::LEFT_BOTTOM, text, font, color);
                        }
                        Row::Ghost(key) => self.list_row(ui, rect, *key),
                    }
                }
            });
        ui.spacing_mut().item_spacing = space;
    }

    /// Right below the rows: selecting without a keyboard.
    fn select_line(&mut self, ui: &mut egui::Ui) {
        let studio = self.playback.studio.clone();
        let has_more = self.playback.list().iter().any(|k| k.medal().is_none());
        if has_more {
            ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, &studio);
                let several = egui::Button::selectable(self.list.several, "Select several");
                let hover = "Each click on a name adds that ghost. With a keyboard: Ctrl and a click, or Shift for all in between.";
                if w.button_here(several, hover) {
                    self.list.several = !self.list.several;
                }
                w.enabled = !self.playback.state().stage.selected.is_empty();
                w.button(egui::Button::new("Select none"), "", GhostsSelect::of);
            });
        }
    }

    /// The library has more ghosts of this track than come by themselves.
    fn older_line(&mut self, ui: &mut egui::Ui) {
        let older = self.playback.state().older;
        if older == 0 {
            return;
        }
        let (s, are, text) = match older {
            1 => ("", "is", "Bring it here"),
            _ => ("s", "are", "Bring all here"),
        };
        let studio = self.playback.studio.clone();
        ui.horizontal_wrapped(|ui| {
            let said = format!("{older} older ghost{s} of this track {are} in the library.");
            ui.add(egui::Label::new(egui::RichText::new(said).weak()).selectable(false));
            let hover =
                "They are put into this list. \"Watch it\" in the library brings a single one.";
            if Widgets::new(ui, &studio).button_here(egui::Button::new(text), hover) {
                studio.wish(tmds_session::Wish::Older);
            }
        });
    }

    /// What is known of a ghost besides its name and its time.
    fn small_print(s: &State, key: GhostKey, whose: Whose) -> String {
        let mut all = vec![kind_name(s.doc.kind(key)).to_owned()];
        let offset = s.doc.offset(whose);
        if offset != 0 {
            all.push(start_words(offset));
        }
        if s.doc.locked(whose) {
            all.push("locked".into());
        }
        let recording = s.race.as_ref().and_then(|r| Some(&r.entry(key)?.recording));
        if let Some(tmds_session::Recording::Failed(_)) = recording {
            all.push("cannot be read".into());
        }
        all.extend(s.doc.tags(whose).iter().map(|t| format!("#{t}")));
        all.join(" \u{b7} ")
    }

    fn list_row(&self, ui: &mut egui::Ui, rect: egui::Rect, key: GhostKey) {
        let studio = &self.playback.studio;
        let s = self.playback.state();
        let Some(whose) = s.whose(key) else { return };
        let race = s.race.as_ref();
        let driver = race.and_then(|r| r.driver(key));
        let name = self.playback.name(key);
        let followed = s.focus().map(|f| f.0);
        let is_on = tmds_session::Race::is_on(&s.doc, key);
        let is_selected = s.stage.selected.contains(&key);
        // A medal's is known before its ghost has been read.
        let medal = |m| self.opened.as_ref().and_then(|o| goal(&o.track, m));
        let time = match driver {
            Some(d) => d.time_raw().map_or("no finish".into(), raw_time),
            None => key.medal().and_then(medal).unwrap_or_default(),
        };
        let finish = |d: &std::sync::Arc<Driver>| {
            let last = d.splits.last().copied();
            last.filter(|l| l.point == SplitPoint::Finish)
        };
        // In race time, whoever starts when: the page of the two says more.
        let gap = followed.filter(|f| *f != key).and_then(|f| {
            let gap = s.gap(&finish(driver?)?, (key, f), false)?;
            (gap.raw != 0).then(|| gap.to_string())
        });
        let small = Self::small_print(&s, key, whose);
        let [r, g, b] = color_in(&s, key);

        let id = |what| id(what, key);
        let hovered = {
            let selects = |how| self.list.selects(key, how, &s);
            Widgets::new(ui, studio).pick((id("row"), rect), &name, is_selected, selects)
        };
        let v = ui.visuals();
        let ground = match (is_selected, hovered) {
            (true, _) => Some(v.selection.bg_fill),
            (false, true) => Some(v.widgets.hovered.weak_bg_fill),
            _ => None,
        };
        if let Some(fill) = ground {
            ui.painter().rect_filled(rect.shrink(1.0), 4.0, fill);
        }
        let strong = match is_on || is_selected {
            true => v.strong_text_color(),
            false => v.weak_text_color(),
        };
        let weak = if is_selected {
            v.text_color()
        } else {
            v.weak_text_color()
        };
        let left = egui::Rect::from_min_size(rect.min, egui::vec2(SWITCH, ROW));
        let right = egui::Rect::from_min_size(
            egui::pos2(rect.right() - CIRCLE, rect.top()),
            egui::vec2(CIRCLE, ROW),
        );
        let square = egui::Rect::from_center_size(
            egui::pos2(left.right() + 6.0, rect.top() + 12.0),
            egui::Vec2::splat(10.0),
        );
        let p = ui.painter();
        p.rect_filled(square, 2.0, egui::Color32::from_rgb(r, g, b));
        let x = square.right() + 6.0;
        let above = |text: std::sync::Arc<egui::Galley>, x: f32| {
            let y = rect.top() + 12.0 - text.size().y * 0.5;
            p.galley(egui::pos2(x, y), text, strong);
        };
        let below = |text: std::sync::Arc<egui::Galley>, x: f32| {
            let y = rect.top() + 27.0 - text.size().y * 0.5;
            p.galley(egui::pos2(x, y), text, weak);
        };
        let end = right.left() - 2.0;
        let room = end - TIME - x;
        above(cut(ui, &name, 14.0, strong, room), x);
        below(cut(ui, &small, 11.0, weak, room), x);
        let text = cut(ui, &time, 13.0, strong, TIME);
        let at = end - text.size().x;
        above(text, at);
        if let Some(gap) = gap {
            let color = if is_selected { weak } else { gap_color(&gap) };
            let text = cut(ui, &gap, 11.0, color, TIME);
            let at = end - text.size().x;
            below(text, at);
        }
        drop(s);
        let w = &mut Widgets::new(ui, studio);
        w.switch((id("shown"), left), is_on, &format!("Show {name}"), |on| {
            GhostsSet {
                shown: on.into(),
                ..GhostsSet::of(key)
            }
        });
        let hover = "Follow this one: the camera, the clock and the differences are about it";
        let names = (format!("Follow {name}"), hover);
        let place = (id("followed"), right);
        w.circle(place, followed == Some(key), (&names.0, names.1), || {
            GhostsFollow::of(key)
        });
    }

    // --- below the list ---------------------------------------------------------------------------------------

    /// Those that are selected; without any the followed one, if it is no medal: then nothing has to be clicked first.
    fn chosen(&self) -> Option<Chosen> {
        let s = self.playback.state();
        let selected = &s.stage.selected;
        let race = s.race.as_ref()?;
        let all: Vec<GhostKey> = match selected.is_empty() {
            true => vec![s.focus()?.0]
                .into_iter()
                .filter(|k| k.medal().is_none())
                .collect(),
            false => {
                let list = race.ghosts.iter().map(|e| e.key);
                list.filter(|k| selected.contains(k)).collect()
            }
        };
        let first = *all.first()?;
        let is_locked = |k: &&GhostKey| s.whose(**k).is_some_and(|w| s.doc.locked(w));
        let is_shown = |k: &&GhostKey| tmds_session::Race::is_on(&s.doc, **k);
        Some(Chosen {
            ghosts: match selected.is_empty() {
                true => first.into(),
                false => Which::Selected.into(),
            },
            count: all.len(),
            first,
            whose: s.whose(first)?,
            locked: all.iter().filter(is_locked).count(),
            shown: all.iter().filter(is_shown).count(),
        })
    }

    /// What can be done with those that are selected.
    fn selected_card(&mut self, ui: &mut egui::Ui) {
        let studio = self.playback.studio.clone();
        let Some(c) = self.chosen() else {
            ui.weak("Click a name to see what you can do with that ghost.");
            return;
        };
        let name = self.playback.name(c.first);
        if c.count > 1 {
            ui.strong(format!("{} ghosts", c.count));
        } else if c.first.medal().is_some() {
            ui.strong(&name);
        }
        let only_medals = self
            .playback
            .list()
            .iter()
            .all(|k| k.medal().is_some() || !self.playback.state().stage.selected.contains(k))
            && !self.playback.state().stage.selected.is_empty();
        let is_locked = c.locked > 0;
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &studio);
            if c.count > 1 {
                w.enabled = c.shown < c.count;
                w.button(egui::Button::new("Show"), "", || GhostsSet {
                    shown: true.into(),
                    ..c.set()
                });
                w.enabled = c.shown > 0;
                w.button(egui::Button::new("Hide"), "", || GhostsSet {
                    shown: false.into(),
                    ..c.set()
                });
                w.enabled = true;
            }
            let hover = "Another one with the same drive, to give it other looks or another start. The library does not keep copies.";
            w.button(egui::Button::new("Copy"), hover, || GhostsDuplicate::of(c.ghosts.clone()));
            let (text, on, hover) = match is_locked {
                true => ("Unlock", false, "Then it can be changed again"),
                false => ("Lock", true, "Nothing changes it by mistake: only showing it and its place in the list still work"),
            };
            w.button(egui::Button::new(text), hover, || GhostsSet {
                locked: if on { true.into() } else { Change::Reset },
                ..c.set()
            });
            if c.count > 1 {
                w.enabled = !is_locked && !only_medals;
                let hover = "Takes them off this track, and out of the library. Medals cannot be removed, only hidden. Ctrl+Z brings them back.";
                w.button(egui::Button::new("Remove"), hover, || GhostsRemove::of(c.ghosts.clone()));
                w.enabled = true;
            }
            self.up_and_down(w, &c);
            if c.count == 1 && self.playback.focus().is_some_and(|f| f.0 != c.first) {
                let hover = "The followed ghost's checkpoints below are then compared with this one";
                if w.button_here(egui::Button::new("Compare with it"), hover) {
                    self.playback.versus = c.first;
                }
            }
        });
        if is_locked {
            if c.count > 1 {
                let text = format!(
                    "{} of {} are locked. Unlock them to change all.",
                    c.locked, c.count
                );
                ui.weak(text);
            } else if c.first.medal().is_some() {
                ui.weak("It is locked: unlock it to change it.");
            }
            return ui.add_space(4.0);
        }
        self.start_line(ui, &studio, &c);
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &studio);
            for (open, text, hover) in [
                (
                    &mut self.list.looks,
                    "Looks",
                    "Its paint, its colour, how solid it is, its name and its line",
                ),
                (&mut self.list.tags, "Tags", "Words to find them by"),
            ] {
                if w.button_here(egui::Button::selectable(*open, text), hover) {
                    *open = !*open;
                }
            }
        });
        if self.list.looks {
            self.looks(ui, &studio, &c);
        }
        if self.list.tags {
            self.tags(ui, &studio, &c);
        }
        ui.add_space(4.0);
    }

    /// One place up or down in the ghosts' own order.
    fn up_and_down(&self, w: &mut Widgets<'_>, c: &Chosen) {
        let list = self.playback.list();
        let is_chosen = |k: &GhostKey| {
            let s = self.playback.state();
            s.stage.selected.contains(k) || c.count == 1 && *k == c.first
        };
        let first = list.iter().position(is_chosen);
        let last = list.iter().rposition(is_chosen);
        let above = first.and_then(|i| i.checked_sub(1)).map(|i| list[i]);
        let below = last.and_then(|i| list.get(i + 1)).copied();
        for (text, beside, hover) in [
            (
                "Up",
                above,
                "Earlier in the list. Names and cars of the first lie over the others.",
            ),
            ("Down", below, "Later in the list"),
        ] {
            w.enabled = beside.is_some() && self.list.seen.sort == Sort::Own;
            let beside = beside.unwrap_or(c.first);
            w.button(egui::Button::new(text), hover, || {
                let to = Some(beside.into());
                let (before, after) = if text == "Up" { (to, None) } else { (None, to) };
                GhostsMove {
                    before,
                    after,
                    ..GhostsMove::of(c.ghosts.clone())
                }
            });
        }
        w.enabled = true;
    }

    /// When it starts.
    fn start_line(&mut self, ui: &mut egui::Ui, studio: &tmds_session::Studio, c: &Chosen) {
        let now = self.playback.state().doc.offset(c.whose);
        let text = match (c.count, now) {
            (1, 0) => "Starts with the clock".to_owned(),
            (1, n) => format!("Starts {} ({})", start_words(n), as_time(n)),
            _ => "Start all of them".to_owned(),
        };
        ui.add(egui::Label::new(text).selectable(false));
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, studio);
            for by in [-60, -10, -1, 1, 10, 60] {
                let hover = format!("{} than now. 60 steps are about a second.", start_words(by));
                let fits = (-MAX_OFFSET..=MAX_OFFSET).contains(&(now + by));
                w.enabled = fits;
                w.button(egui::Button::new(format!("{by:+}")), &hover, || GhostsSet {
                    offset_by_steps: Some(by),
                    ..c.set()
                });
            }
            w.enabled = c.count > 1 || now != 0;
            w.button(egui::Button::new("With the clock"), "As in a race", || {
                GhostsSet {
                    offset_steps: Change::Reset,
                    ..c.set()
                }
            });
        });
        if c.count > 1 {
            ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, studio);
                let hover = "The first of them stays where it is, and each other one starts so many steps after the one before it in the list";
                if let Some(n) = w.step_field("In a row, steps apart:", hover, self.list.each, (-600, 600)) {
                    self.list.each = n;
                }
                let each = self.list.each;
                w.button(egui::Button::new("Start in a row"), hover, || GhostsSet {
                    offset_each_steps: Some(each),
                    ..c.set()
                });
            });
        }
    }

    fn looks(&mut self, ui: &mut egui::Ui, studio: &tmds_session::Studio, c: &Chosen) {
        let (skin, chosen, solid, has_name, line) = {
            let s = self.playback.state();
            (
                self.playback.skin(c.first),
                s.doc.colour(c.whose),
                s.doc.solid(c.whose),
                s.doc.name_tag(c.whose),
                s.line(c.first).shown.unwrap_or(s.doc.lines_shown()),
            )
        };
        ui.indent("tracks_looks", |ui| {
            ui.add(egui::Label::new("Paint").selectable(false));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let w = &mut Widgets::new(ui, studio);
                for n in 0..SKINS {
                    let choice = Choice {
                        text: &format!("{:2}", n + 1),
                        chosen: skin == n,
                        disabled: None,
                        hover: Some("The paints as the page \"Cars\" numbers them"),
                    };
                    w.choice(choice, || GhostsSet {
                        skin: i32::from(n).into(),
                        ..c.set()
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Label::new("Colour").selectable(false));
                let now = self.playback.color(c.first);
                let w = &mut Widgets::new(ui, studio);
                let hover = "Of its name, its marks and its line. Click to choose another one.";
                w.colour(hover, now, |to| GhostsSet {
                    colour: Rgb(to).into(),
                    ..c.set()
                });
                w.enabled = chosen.is_some() || c.count > 1;
                w.button(
                    egui::Button::new("As before"),
                    "The colour it had by itself",
                    || GhostsSet {
                        colour: Change::Reset,
                        ..c.set()
                    },
                );
            });
            let scale = Scale {
                limits: (SOLID.0 * 100.0, SOLID.1 * 100.0),
                logarithmic: false,
                decimals: 0,
                unit: " %",
            };
            let hover = "Below 100 % you can see through the car";
            let w = &mut Widgets::new(ui, studio);
            w.slider(("Solid", hover), solid.into(), &scale, |to| GhostsSet {
                opacity: (to / 100.0).into(),
                ..c.set()
            });
            let hover = "If names are shown at all: \"More options\" on the page of the track";
            w.checkbox_with(has_name, "Name over the car".into(), hover, |on| {
                GhostsSet {
                    name_tag: on.into(),
                    ..c.set()
                }
            });
            let hover =
                "How thick it is and what its colours say is chosen below, under \"Driven lines\"";
            w.checkbox_with(line, "Its driven line".into(), hover, |on| LinesSet {
                ghosts: Some(c.ghosts.clone()),
                shown: on.into(),
                ..LinesSet::of()
            });
        });
    }

    fn tags(&mut self, ui: &mut egui::Ui, studio: &tmds_session::Studio, c: &Chosen) {
        // Of several, those that any of them has.
        let all: std::collections::BTreeSet<String> = {
            let s = self.playback.state();
            let selected = s.stage.selected.iter().copied();
            let keys: Vec<GhostKey> = match s.stage.selected.is_empty() {
                true => vec![c.first],
                false => selected.collect(),
            };
            let tags = keys.iter().filter_map(|k| s.whose(*k));
            tags.flat_map(|w| s.doc.tags(w).iter().map(|t| t.to_string()))
                .collect()
        };
        ui.indent("tracks_tags", |ui| {
            ui.horizontal_wrapped(|ui| {
                let w = &mut Widgets::new(ui, studio);
                for t in &all {
                    w.button(
                        egui::Button::new(format!("#{t}  x")),
                        "Take this tag away",
                        || GhostsSet {
                            remove_tags: Some(vec![t.clone()]),
                            ..c.set()
                        },
                    );
                }
                let id = egui::Id::unique("tracks_new_tag");
                let hover = "One or several words, then Enter";
                w.name_field((id, 110.0), "", hover, |text| GhostsSet {
                    add_tags: Some(text.split_whitespace().map(str::to_owned).collect()),
                    ..c.set()
                });
                w.ui.add(egui::Label::new(egui::RichText::new("new tag").weak()).selectable(false));
            });
        });
    }

    // --- the table --------------------------------------------------------------------------------------------

    fn table_buttons(&mut self, ui: &mut egui::Ui) {
        if self.playback.list().iter().all(|k| k.medal().is_some()) {
            return;
        }
        let studio = self.playback.studio.clone();
        ui.add_space(6.0);
        let w = &mut Widgets::new(ui, &studio);
        let button = egui::Button::selectable(self.list.table_open, "As a table");
        if w.button_here(button, "For a spreadsheet: out, and changed in again") {
            self.list.table_open = !self.list.table_open;
        }
        if !self.list.table_open {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &studio);
            w.enabled = !self.list.saver.is_busy();
            let hover = "All ghosts of this list with their times and looks, one in each row";
            if w.button_here(egui::Button::new("Save as CSV"), hover) {
                let table = self.playback.state().csv();
                match table {
                    Ok(text) => {
                        let ctx = w.ui.ctx().clone();
                        let bytes = text.into_bytes();
                        self.list.saver.start(&ctx, "ghosts", Kind::Csv, bytes);
                    }
                    Err(e) => self.list.saver.fail(e.message),
                }
            }
            w.enabled = !self.list.loader.is_busy();
            let hover = "Such a table with changes in it. First you see what it would change.";
            if w.button_here(egui::Button::new("Open a CSV"), hover) {
                let ctx = w.ui.ctx().clone();
                self.list.loader.pick_file(&ctx);
            }
        });
        self.list.saver.poll();
        self.list.saver.show_message(ui);
    }

    /// The file that was asked for may be there, and what it would change depends on how things are now.
    fn read_table(&mut self, ctx: &egui::Context) {
        let revision = self.playback.state().revision;
        match self.list.loader.poll(ctx) {
            Some(LoadEvent::Done { file, .. }) => {
                let (_, bytes, _) = file.into_parts();
                self.list.table = Some(Table {
                    from: FileFrom(bytes.into()),
                    // Of no state: it is looked at right below.
                    revision: u64::MAX,
                    would: Err(String::new()),
                });
            }
            Some(LoadEvent::Failed(why)) => {
                self.list
                    .saver
                    .fail(format!("The table cannot be opened: {why}"));
            }
            None => {}
        }
        if let Some(t) = self.list.table.as_mut().filter(|t| t.revision != revision) {
            let would = self.playback.studio.read().preview_csv(&t.from.0);
            t.would = would.map_err(|e| e.message);
            t.revision = revision;
        }
    }

    /// In place of the list: what a table would change, before it does.
    fn table_card(&mut self, ui: &mut egui::Ui) {
        let studio = self.playback.studio.clone();
        let Some(t) = &self.list.table else { return };
        ui.label(
            egui::RichText::new("What this table changes")
                .size(18.0)
                .strong(),
        );
        let can = match &t.would {
            Err(why) => {
                ui.colored_label(ui.visuals().error_fg_color, why);
                false
            }
            Ok(p) => {
                let s = |n: usize| if n == 1 { "" } else { "s" };
                ui.label(format!(
                    "{} ghost{} of {} would change.",
                    p.changing,
                    s(p.changing),
                    p.rows
                ));
                if p.wrong > 0 {
                    let text = format!(
                        "{} row{} cannot be read. Correct them in the table and open it again: nothing is changed before all of it is right.",
                        p.wrong,
                        s(p.wrong)
                    );
                    ui.colored_label(ui.visuals().error_fg_color, text);
                }
                p.wrong == 0 && p.changing > 0
            }
        };
        let mut done = false;
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, &studio);
            w.enabled = can;
            let text = egui::RichText::new("Make these changes").strong();
            let hover = "All of them in one step. Ctrl+Z undoes it.";
            if w.button_here(egui::Button::new(text), hover) {
                studio.send(GhostsImportCsv::of(t.from.clone()));
                done = true;
            }
            w.enabled = true;
            done |= w.button_here(egui::Button::new("Not now"), "Back to the list");
        });
        if let Ok(p) = &t.would {
            egui::ScrollArea::vertical()
                .id_salt("tracks_table")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // What is wrong comes first.
                    let wrong = p.list.iter().filter(|r| r.problem.is_some());
                    let right = p.list.iter().filter(|r| r.problem.is_none());
                    for r in wrong.chain(right).take(TOLD) {
                        let whose = r.ghost.as_deref().unwrap_or("?");
                        match (&r.problem, r.column) {
                            (Some(why), column) => {
                                let column = column.unwrap_or_default();
                                let text = format!("Line {}, {column}: {why}.", r.line);
                                ui.colored_label(ui.visuals().error_fg_color, text);
                            }
                            _ => {
                                let what = r.changes.join(", ");
                                ui.label(format!("Line {}, {whose}: {what}", r.line));
                            }
                        }
                    }
                    if p.list.len() > TOLD {
                        ui.weak(format!("And {} more.", p.list.len() - TOLD));
                    }
                });
        }
        if done {
            self.list.table = None;
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
impl TracksView {
    /// As if somebody had clicked on the page of the ghosts.
    pub(super) fn turn_to_ghosts(&mut self) {
        self.list.page = Page::Ghosts;
    }

    pub(super) fn turn_to_track(&mut self) {
        self.list.page = Page::Track;
    }

    /// The table that was saved last, with its name.
    pub(super) fn list_saved(&self) -> Option<(String, Vec<u8>)> {
        self.list.saver.saved.last().cloned()
    }

    /// As if this file had been chosen in the dialog.
    pub(super) fn open_table(&mut self, ctx: &egui::Context, path: std::path::PathBuf) {
        self.list.loader.picked(ctx, path);
    }
}
