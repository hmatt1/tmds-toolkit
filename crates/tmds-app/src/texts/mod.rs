//! Texts view: everything the game writes, in its six languages side by side, with a search over all of them.
//!
//! A whole-ROM view ([`crate::viewers::SOURCE_VIEWS`]). The 19 files are read once, when the view is first shown. The
//! search runs only when its words change, over texts prepared for it, and only the rows in view are drawn. In a narrow
//! window, as on a phone, one or two languages are shown, one below the other ([`TextsView::is_narrow`]).

#[cfg(all(test, not(target_arch = "wasm32")))]
mod rom_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod view_tests;

use std::rc::Rc;

use eframe::egui;
use tmds_core::strings::{Language, Part, latin1};

use crate::blocks::scene::Texts;
use crate::data_source::DataSource;
use crate::model_view::Library;
use crate::stays::Stays;
use crate::viewers::{Panels, SourceContext, SourceView};

/// The languages in the order of the columns: the one this version of the game starts in, the other ones it offers, then
/// those of the European version.
const LANGUAGES: [Language; 6] = [
    Language::Us,
    Language::Fr,
    Language::Es,
    Language::De,
    Language::It,
    Language::Gb,
];
/// Those a player of this version of the game can choose (`LanguageSelectScreen::makeMenus`), also the only ones it picks by
/// itself.
const OFFERED: [Language; 3] = [Language::Us, Language::Fr, Language::Es];
/// Narrowest column, and the width of the column with the names, in points.
const COLUMN: f32 = 170.0;
const NAMES: f32 = 190.0;
/// What the buttons of the side panels say when pointed at. The table is the view itself, not a panel.
const PANELS: [&str; 2] = [
    Panels::NO_LIST,
    "Show or hide the chosen text in all languages",
];

pub fn open(cx: &SourceContext) -> Box<dyn SourceView> {
    Box::new(TextsView::new(Rc::clone(&cx.source)))
}

/// One text in all languages.
struct Row {
    name: String,
    part: Part,
    /// In the order of [`LANGUAGES`]; empty where a language could not be read.
    texts: [String; 6],
    /// Name and texts as the search compares them.
    folded: String,
    /// The game looks texts up by name and finds another one of the same name first.
    hidden: bool,
}

struct Data {
    rows: Vec<Row>,
    /// Languages that could not be read, with the reason.
    errors: Vec<(Language, String)>,
}

enum State {
    NotRead,
    Ready(Data),
    Failed(String),
}

struct TextsView {
    source: Rc<dyn DataSource>,
    state: State,
    search: String,
    /// The rows found, and the words they were found with.
    found: Vec<usize>,
    found_for: Option<String>,
    /// Columns that are shown; unset until the table's first frame shows how much room there is.
    columns: Option<[bool; 6]>,
    /// Somebody has shown or hidden one.
    columns_chosen: bool,
    /// The one or two languages of a narrow window.
    pair: (usize, Option<usize>),
    selected: Option<usize>,
    /// What was copied last.
    copied: Option<String>,
    panels: Option<Panels>,
    /// The view's width in the last frame.
    width: f32,
    /// Bring the chosen text into view (it was not chosen by clicking it).
    reveal: bool,
    /// Other texts were found: show the first of them.
    to_top: bool,
    /// The height of a row in the last frame, and which ones were in view.
    seen: (f32, std::ops::Range<usize>),
}

impl Data {
    fn read(source: &Rc<dyn DataSource>) -> Result<Self, String> {
        let library = Library::new(Some(Rc::clone(source)));
        let read = |p: &str| library.read(p);
        let mut texts = Texts::load(&read)?;
        let mut rows: Vec<Row> = Vec::new();
        let mut errors = Vec::new();
        for (column, language) in LANGUAGES.into_iter().enumerate() {
            let table = match texts.table(language, &read) {
                Ok(t) => t,
                Err(e) => {
                    errors.push((language, e));
                    continue;
                }
            };
            if rows.is_empty() {
                let records = table.tokens().records.iter().enumerate();
                rows = records
                    .map(|(id, r)| Row {
                        name: latin1(&r.name),
                        part: r.part,
                        texts: Default::default(),
                        folded: String::new(),
                        hidden: table.tokens().find_id(&r.name) != Some(id),
                    })
                    .collect();
            }
            for (id, row) in rows.iter_mut().enumerate() {
                row.texts[column] = latin1(table.text(id));
            }
        }
        if rows.is_empty() {
            let first = errors.into_iter().next();
            return Err(first.map_or_else(|| "there are none".to_owned(), |e| e.1));
        }
        for row in &mut rows {
            row.folded = fold(&row.name);
            for t in &row.texts {
                // Nobody types it, so nothing is found across two texts.
                row.folded.push('\n');
                row.folded.push_str(&fold(t));
            }
        }
        // The files have them in the order of a checksum. Of two with one name the first stays first.
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Self { rows, errors })
    }
}

/// Small letters without accents, so that "francais" finds "Français".
fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = match c {
            // An accent of its own, after its letter.
            '\u{300}'..='\u{36F}' => continue,
            // As phones and word processors write it.
            '\u{2018}' | '\u{2019}' | '\u{2BC}' => '\'',
            'à'..='å' => 'a',
            'ç' => 'c',
            'è'..='ë' => 'e',
            'ì'..='ï' => 'i',
            'ñ' => 'n',
            'ò'..='ö' => 'o',
            'ù'..='ü' => 'u',
            'ý' | 'ÿ' => 'y',
            'ß' => {
                out.push('s');
                's'
            }
            c => c,
        };
        out.push(c);
    }
    out
}

/// When the game has a text at hand (strings.md 4), which is not to say that it shows it.
fn part_label(p: Part) -> &'static str {
    match p {
        Part::Common => "Always loaded.",
        Part::FrontEnd => "Loaded with the menus' texts.",
        Part::BackEnd => "Loaded with the texts of races and the track editor.",
    }
}

/// Whether a text has a place for a number or a word: a `%`, digits if any, and the letter for what goes there. "100 %" has
/// none.
fn has_placeholder(text: &str) -> bool {
    text.split('%').skip(1).any(|after| {
        let after = after.trim_start_matches(|c: char| c.is_ascii_digit());
        after.starts_with(['d', 'i', 'u', 's', 'c', 'x'])
    })
}

impl TextsView {
    fn new(source: Rc<dyn DataSource>) -> Self {
        Self {
            source,
            state: State::NotRead,
            search: String::new(),
            found: Vec::new(),
            found_for: None,
            columns: None,
            columns_chosen: false,
            pair: (0, Some(1)),
            selected: None,
            copied: None,
            panels: None,
            width: 0.0,
            reveal: false,
            to_top: false,
            seen: (0.0, 0..0),
        }
    }

    fn read(&mut self) {
        self.state = match Data::read(&self.source) {
            Ok(d) => State::Ready(d),
            Err(e) => State::Failed(format!("The texts cannot be read: {e}")),
        };
    }

    fn data(&self) -> Option<&Data> {
        match &self.state {
            State::Ready(d) => Some(d),
            _ => None,
        }
    }

    fn row(&self) -> Option<&Row> {
        self.data()?.rows.get(self.selected?)
    }

    fn choose(&mut self, row: usize) {
        if self.selected != Some(row) {
            self.selected = Some(row);
            self.copied = None;
        }
    }

    /// Looks for the words again if they changed. All of them must be in the name or in one of the languages.
    fn find(&mut self) {
        if self.found_for.as_ref() == Some(&self.search) {
            return;
        }
        let State::Ready(data) = &self.state else {
            return;
        };
        let needle = fold(self.search.trim());
        let rows = data.rows.iter().enumerate();
        self.found = rows
            .filter(|(_, r)| r.folded.contains(&needle))
            .map(|(i, _)| i)
            .collect();
        // What was in view says nothing about the new ones.
        self.to_top = self.found_for.is_some();
        self.found_for = Some(self.search.clone());
    }

    // --- above the list -----------------------------------------------------------------------------------------

    /// Whether there is no room for a table.
    fn is_narrow(&self) -> bool {
        self.width < Panels::ONE
    }

    /// The languages that are shown, as indices into [`LANGUAGES`].
    fn shown(&self) -> Vec<usize> {
        if self.is_narrow() {
            let (first, second) = self.pair;
            let second = second.filter(|s| *s != first);
            return std::iter::once(first).chain(second).collect();
        }
        let columns = self.columns.unwrap_or_default();
        (0..LANGUAGES.len()).filter(|c| columns[*c]).collect()
    }

    /// Two languages to choose, in less room than six buttons.
    fn choose_pair(&mut self, ui: &mut egui::Ui) {
        let (first, second) = &mut self.pair;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("texts_first")
                .selected_text(LANGUAGES[*first].label())
                .show_ui(ui, |ui| {
                    for (i, l) in LANGUAGES.iter().enumerate() {
                        ui.selectable_value(first, i, l.label());
                    }
                });
            ui.label("and");
            let name = second.map_or("no other", |s| LANGUAGES[s].label());
            egui::ComboBox::from_id_salt("texts_second")
                .selected_text(name)
                .show_ui(ui, |ui| {
                    ui.selectable_value(second, None, "no other");
                    for (i, l) in LANGUAGES.iter().enumerate() {
                        ui.selectable_value(second, Some(i), l.label());
                    }
                });
        });
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        if self.is_narrow() {
            self.choose_pair(ui);
        } else if let Some(columns) = &mut self.columns {
            ui.horizontal_wrapped(|ui| {
                if let Some(p) = &mut self.panels
                    && Panels::toggles_beside(self.width)
                {
                    let [list, info] = PANELS;
                    p.toggles(ui, list, info);
                    ui.separator();
                }
                ui.label("Show");
                for (shown, l) in columns.iter_mut().zip(LANGUAGES) {
                    self.columns_chosen |= ui.toggle_value(shown, l.label()).changed();
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search in all languages")
                    .desired_width(260.0),
            );
            if !self.search.is_empty() && ui.button("Clear").clicked() {
                self.search.clear();
            }
        });
        self.find();
        let State::Ready(data) = &self.state else {
            return;
        };
        ui.weak(format!(
            "{} of {} texts. The search also looks in the languages that are not shown, and in the names.",
            self.found.len(),
            data.rows.len()
        ));
        for (language, why) in &data.errors {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("The texts in {} cannot be read.", language.label()),
            )
            .on_hover_text(why);
        }
    }

    // --- the list -----------------------------------------------------------------------------------------------

    fn table(&mut self, ui: &mut egui::Ui) {
        let shown = self.shown();
        let State::Ready(data) = &self.state else {
            return;
        };
        let narrow = self.is_narrow();
        let one = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
        // In a narrow window the name and each language have a line of their own.
        let lines = if narrow { 1 + shown.len() } else { 1 };
        let height = one * lines as f32;
        let step = height + ui.spacing().item_spacing.y;
        let bar = ui.spacing().scroll.bar_width + ui.spacing().scroll.bar_inner_margin;
        let room = ui.available_width() - NAMES - bar;
        let column = (room / shown.len().max(1) as f32).max(COLUMN);
        let line = if narrow {
            egui::vec2(ui.available_width() - bar, height)
        } else {
            egui::vec2(NAMES + column * shown.len() as f32, height)
        };
        let reveal = std::mem::take(&mut self.reveal);
        let (old_height, old_rows) = self.seen.clone();
        let mut rows = 0..0;
        let mut clicked = None;
        // The titles stay above the rows and go sideways with them.
        let room = egui::vec2(ui.available_width(), one);
        let titles = (!narrow).then(|| ui.allocate_exact_size(room, egui::Sense::hover()).0);
        // Sideways when there are more columns than room. Both ways in one, so that both bars are always in view.
        let mut area = egui::ScrollArea::new([!narrow, true])
            .id_salt("texts_rows")
            .auto_shrink([false, false]);
        let at = self.found.iter().position(|i| Some(*i) == self.selected);
        // Rows of another height (the window or the languages changed) would put others in view.
        let resized = old_height > 0.0 && old_height != height;
        let kept = at.filter(|at| old_rows.contains(at));
        let to_top = std::mem::take(&mut self.to_top);
        if let Some(at) = at.filter(|_| reveal || resized && !to_top && kept.is_some()) {
            let middle = (ui.available_height() - step).max(0.0) / 2.0;
            area = area.vertical_scroll_offset((at as f32 * step - middle).max(0.0));
        } else if to_top {
            area = area.vertical_scroll_offset(0.0);
        } else if resized {
            area = area.vertical_scroll_offset(old_rows.start as f32 * step);
        }
        let shown_area = area.show_rows(ui, height, self.found.len(), |ui, range| {
            ui.set_min_width(line.x);
            rows = range.clone();
            for &i in self.found.get(range).unwrap_or(&[]) {
                let Some(row) = data.rows.get(i) else {
                    continue;
                };
                let selected = self.selected == Some(i);
                let texts = shown.iter().map(|c| row.texts[*c].as_str());
                let place = ui.next_widget_position();
                let area = egui::Rect::from_min_size(place, line);
                let id = ui.scope_id().with(("text", i));
                let r = ui.interact(area, id, egui::Sense::click());
                r.widget_info(|| {
                    let label = format!("{}: {}", row.name, row.texts[0]);
                    egui::WidgetInfo::selected(egui::Role::Button, true, selected, label)
                });
                if selected || r.hovered() || r.has_focus() {
                    let v = ui.style().interact_selectable(&r, selected);
                    ui.painter().rect_filled(area, 2.0, v.weak_bg_fill);
                }
                if narrow {
                    stacked(ui, line, one, &row.name, texts);
                } else {
                    cells(ui, line, column, &row.name, texts, |t| t);
                }
                if r.clicked() {
                    clicked = Some(i);
                }
            }
        });
        if let Some(titles) = titles {
            let left = egui::vec2(shown_area.state.unclamped_offset().x, 0.0);
            let place = egui::Rect::from_min_size(titles.min - left, line);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place));
            ui.set_clip_rect(titles.intersect(ui.clip_rect()));
            let names = shown.iter().map(|c| LANGUAGES[*c].label());
            cells(&mut ui, line, column, "Name", names, |t| t.strong());
        }
        self.seen = (height, rows);
        if let Some(i) = clicked {
            self.choose(i);
            if let Some(p) = &mut self.panels {
                p.info = true;
            }
        }
    }

    // --- beside the list ----------------------------------------------------------------------------------------

    fn info(&mut self, ui: &mut egui::Ui) {
        let mut copy = None;
        if self.is_narrow() && ui.button("Back to all texts").clicked() {
            self.panels = Some(Panels::for_width(self.width));
            ui.ctx().request_repaint();
        }
        egui::ScrollArea::vertical()
            .id_salt("texts_info")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let Some(row) = self.row() else {
                    ui.weak("Choose a text to see it in all languages.");
                    return;
                };
                ui.heading(&row.name);
                ui.horizontal_wrapped(|ui| {
                    ui.weak(format!(
                        "The text's name. {} Not every text is shown in the game.",
                        part_label(row.part)
                    ));
                    if ui.small_button("Copy name").clicked() {
                        copy = Some(("the name".to_owned(), row.name.clone()));
                    }
                });
                if row.hidden {
                    ui.weak(
                        "The game has another text of this name and always finds that one, so this one is never seen.",
                    );
                }
                for (text, l) in row.texts.iter().zip(LANGUAGES) {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.strong(l.label());
                        if ui.small_button("Copy").clicked() {
                            copy = Some((l.label().to_owned(), text.clone()));
                        }
                    });
                    ui.add(egui::Label::new(text).selectable(true).wrap());
                    if !OFFERED.contains(&l) {
                        ui.weak("This version of the game does not offer this language.");
                    }
                }
                if row.texts.iter().any(|t| has_placeholder(t)) {
                    ui.add_space(8.0);
                    ui.weak("The game puts a number or a word in the place of what begins with %.");
                }
                ui.add_space(8.0);
                if ui.button("Copy all languages").clicked() {
                    let all = row.texts.iter().zip(LANGUAGES);
                    let lines = all.map(|(t, l)| format!("{}: {t}\n", l.label()));
                    copy = Some(("all languages".to_owned(), lines.collect()));
                }
                if let Some(what) = &self.copied {
                    ui.weak(format!("Copied: {what}."));
                }
            });
        if let Some((what, text)) = copy {
            ui.ctx().copy_text(text);
            self.copied = Some(what);
        }
    }
}

/// One line of the table: a name and the texts, each cut to its column.
fn cells<'a>(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    column: f32,
    name: &str,
    texts: impl Iterator<Item = &'a str>,
    style: impl Fn(egui::RichText) -> egui::RichText,
) {
    let widths = std::iter::once(NAMES).chain(std::iter::repeat(column));
    let names = std::iter::once((name, true)).chain(texts.map(|t| (t, false)));
    let (line, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut left = line.left();
    for ((text, weak), width) in names.zip(widths) {
        let cell =
            egui::Rect::from_min_size(egui::pos2(left, line.top()), egui::vec2(width, size.y));
        left += width;
        if !ui.is_rect_visible(cell) {
            continue;
        }
        let mut text = style(egui::RichText::new(text));
        if weak {
            text = text.weak();
        }
        one_line(ui, cell, text);
    }
}

/// The same for a narrow window: the name, and below it a line for each text.
fn stacked<'a>(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    height: f32,
    name: &str,
    texts: impl Iterator<Item = &'a str>,
) {
    let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let names = std::iter::once((name, true)).chain(texts.map(|t| (t, false)));
    let mut top = area.top();
    for (text, weak) in names {
        let line = egui::Rect::from_min_size(
            egui::pos2(area.left(), top),
            egui::vec2(area.width(), height),
        );
        top += height;
        let text = egui::RichText::new(text);
        one_line(ui, line, if weak { text.weak() } else { text });
    }
    ui.painter().hline(
        area.x_range(),
        area.bottom(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}

/// A text in `cell`, cut if it does not fit.
fn one_line(ui: &mut egui::Ui, cell: egui::Rect, text: egui::RichText) {
    let label = egui::Label::new(text).truncate().selectable(false);
    let mut ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(cell.shrink2(egui::vec2(4.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    ui.add(label);
}

impl SourceView for TextsView {
    fn choices(&mut self, s: &mut Stays<'_>) {
        // As many as fit are shown until somebody chooses.
        if s.is_told() && !self.columns_chosen {
            s.cannot_say("texts.languages");
        } else {
            let word = |c: usize| crate::stays::LANGUAGES.iter().find(|l| l.1 == LANGUAGES[c]);
            let word = |c: usize| word(c).map_or("", |l| l.0);
            let shown = self.columns.unwrap_or_default();
            let all = (0..LANGUAGES.len()).filter(|c| shown[*c]).map(word);
            let mut all = all.collect::<Vec<_>>().join(" ");
            let is_word = |w: &str| (0..LANGUAGES.len()).any(|c| word(c) == w);
            let fits = |w: &str| !w.is_empty() && w.split(' ').all(is_word);
            s.word("texts.languages", &mut all, "", fits);
            if s.takes("texts.languages") {
                self.columns_chosen = !all.is_empty();
                let has = |c: usize| all.split(' ').any(|w| w == word(c));
                self.columns = self.columns_chosen.then(|| std::array::from_fn(has));
            }
        }
        let one = |c: usize| {
            let l = crate::stays::LANGUAGES.iter().find(|l| l.1 == LANGUAGES[c]);
            (l.map_or("", |l| l.0), c)
        };
        let all: [(&str, usize); 6] = std::array::from_fn(one);
        s.one_of("texts.first", &mut self.pair.0, 0, &all);
        let second = all.map(|(w, c)| (w, Some(c)));
        let none = [("none", None)];
        let second: Vec<_> = second.into_iter().chain(none).collect();
        s.one_of("texts.second", &mut self.pair.1, Some(1), &second);
        s.panels(
            [None, Some("texts.details")],
            &mut self.panels,
            &mut self.width,
        );
    }

    fn title(&self) -> &str {
        "Texts"
    }

    /// By the text's name; anything else is looked for as the search does.
    #[cfg(not(target_arch = "wasm32"))]
    fn select(&mut self, name: &str) -> Result<(), String> {
        if matches!(self.state, State::NotRead) {
            self.read();
        }
        let rows = match &self.state {
            State::Ready(d) => &d.rows,
            State::Failed(e) => return Err(e.clone()),
            State::NotRead => return Err("not read yet".into()),
        };
        let named = |r: &Row| r.name.eq_ignore_ascii_case(name.trim());
        if let Some(i) = rows.iter().position(named) {
            self.search.clear();
            self.choose(i);
            self.reveal = true;
            return Ok(());
        }
        self.search = name.trim().to_owned();
        self.find();
        match self.found.first() {
            Some(&first) if !self.search.is_empty() => {
                self.choose(first);
                Ok(())
            }
            _ => {
                self.search.clear();
                Err(format!(
                    "no text {name} (e.g. difficultyeasybutton, or a word)"
                ))
            }
        }
    }

    fn hide(&mut self) {}

    fn ui(&mut self, ui: &mut egui::Ui) {
        crate::phone::dress_usual(ui);
        if matches!(self.state, State::NotRead) {
            self.read();
        }
        if let State::Failed(e) = &self.state {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        let panels = Panels::begin(&mut self.panels, &mut self.width, ui, PANELS);
        if panels.covers(self.width) {
            self.info(ui);
            return;
        }
        if !self.is_narrow() {
            let width = self.width;
            self.columns.get_or_insert_with(|| {
                // As many as fit beside the names and the details.
                let details = if panels.info { 320.0 } else { 0.0 };
                let fit = ((width - details - NAMES) / COLUMN).max(1.0) as usize;
                std::array::from_fn(|i| i < fit)
            });
        }
        if panels.info {
            egui::Panel::right("texts_info")
                .resizable(true)
                .default_size(300.0)
                .show(ui, |ui| self.info(ui));
        }
        egui::Panel::top("texts_controls").show(ui, |ui| self.controls(ui));
        self.table(ui);
    }
}
