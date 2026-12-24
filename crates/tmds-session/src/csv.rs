//! The list of ghosts as a table, out and in again (`docs/studio/ghost-list.md` 4). A table can come from a stranger, or has been through a
//! spreadsheet: so everything in it is checked, nothing of it is repeated in a message, and nothing changes before all of it is sound.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use tmds_core::ghosts::Medal;
use tmds_core::tracks::TrackSource;

use crate::clock::Sight;
use crate::commands::{
    Around, Edit, GhostsExportCsv, GhostsImportCsv, GhostsPreviewCsv, GhostsSet, LinesSet, Meant,
    Target, listed, meant, resolve,
};
use crate::document::{Document, EditCx, Part, Value, Whose};
use crate::error::{Error, Kind};
use crate::lines::{LineColour, LineField, LineValue, Rgb};
use crate::names::{Change, GhostKey, GhostRef};
use crate::own::{MAX_SHOWN, clean_text, lasting_id};
use crate::race::Race;
use crate::score;
use crate::session::{Session, State};

const MAX_BYTES: usize = 1 << 20;
const MAX_ROWS: usize = 2000;
const MAX_COLUMNS: usize = 64;
const MAX_CELL: usize = 1000;
/// Bad rows that are told of. Whoever has more has the wrong table.
const MAX_TOLD: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Column {
    Ghost,
    /// Where it is, and which drive it is, whatever number it has the next time.
    Track,
    Id,
    Name,
    /// Only for whoever reads the table.
    Kind,
    Time,
    /// On a platform track.
    Retries,
    Shown,
    Skin,
    Colour,
    Opacity,
    NameTag,
    Start,
    Tags,
    Locked,
    Line,
    LineColour,
}

const COLUMNS: [(Column, &str); 17] = [
    (Column::Ghost, "ghost"),
    (Column::Track, "track"),
    (Column::Id, "id"),
    (Column::Name, "name"),
    (Column::Kind, "kind"),
    (Column::Time, "time"),
    (Column::Retries, "retries"),
    (Column::Shown, "shown"),
    (Column::Skin, "skin"),
    (Column::Colour, "colour"),
    (Column::Opacity, "opacity"),
    (Column::NameTag, "name_tag"),
    (Column::Start, "start_steps"),
    (Column::Tags, "tags"),
    (Column::Locked, "locked"),
    (Column::Line, "line"),
    (Column::LineColour, "line_colour"),
];

/// What puts a part back.
const DEFAULT: &str = "default";
/// Colours by a value have no place in a cell: they stay as they are.
const GRADIENT: &str = "gradient";
const OWN: &str = "own";

// --- cells --------------------------------------------------------------------------------------------------

/// What a spreadsheet takes for the beginning of a formula, in both widths.
fn begins_a_formula(c: char) -> bool {
    matches!(
        c,
        '=' | '+' | '-' | '@' | '\u{ff1d}' | '\u{ff0b}' | '\u{ff0d}' | '\u{ff20}'
    )
}

/// What can end a cell for a spreadsheet that is set to another language.
fn ends_a_cell(c: char) -> bool {
    matches!(c, ',' | ';' | '\t' | '|')
}

/// Where in a text a spreadsheet could see the beginning of a cell: before its first letter, and behind each separator.
fn walk(text: &str, mut each: impl FnMut(char, bool)) {
    let mut at_start = true;
    for c in text.chars() {
        each(c, at_start);
        at_start = ends_a_cell(c) || at_start && matches!(c, ' ' | '"');
    }
}

/// A text that no spreadsheet runs: with `'` before what it would take for a formula. [`plain`] takes that away again.
fn safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    walk(text, |c, at_start| {
        if at_start && (begins_a_formula(c) || c == '\'') {
            out.push('\'');
        }
        out.push(c);
    });
    out
}

fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut held = false;
    walk(text, |c, at_start| {
        if std::mem::take(&mut held) {
            if !begins_a_formula(c) && c != '\'' {
                out.push('\'');
            }
            out.push(c);
        } else if at_start && c == '\'' {
            held = true;
        } else {
            out.push(c);
        }
    });
    if held {
        out.push('\'');
    }
    out
}

/// A text for a cell. One that is the word for putting back gets a `'` as well.
fn text_cell(text: &str) -> String {
    if text.eq_ignore_ascii_case(DEFAULT) {
        return format!("'{text}");
    }
    safe(text)
}

/// The text that [`text_cell`] has written.
fn text_of(cell: &str) -> String {
    let word = cell.strip_prefix('\'');
    let word = word.filter(|w| w.eq_ignore_ascii_case(DEFAULT));
    word.map_or_else(|| plain(cell), str::to_owned)
}

fn write_cell(out: &mut String, cell: &str) {
    let is_plain = |c: char| !matches!(c, '"' | '\r' | '\n' | '\'') && !ends_a_cell(c);
    if cell.chars().all(is_plain) && cell.trim() == cell {
        out.push_str(cell);
    } else {
        out.push('"');
        out.push_str(&cell.replace('"', "\"\""));
        out.push('"');
    }
}

/// The rows of a table, each with the line it begins in.
fn parse(text: &str) -> Result<Vec<(usize, Vec<String>)>, Error> {
    let bad = |line: usize, what: &str| {
        let e = Error::new(Kind::RefusedFile, format!("line {line} {what}"));
        e.with("why", "not_a_table").with("line", line)
    };
    let first = text.split(['\r', '\n']).next().unwrap_or_default();
    // The one that is there most often outside of quotes: spreadsheets write what their language has.
    let count = |c: char| {
        first
            .split('"')
            .step_by(2)
            .flat_map(str::chars)
            .filter(|x| *x == c)
            .count()
    };
    let between = [',', ';', '\t']
        .into_iter()
        .rev()
        .max_by_key(|c| count(*c))
        .unwrap_or(',');
    let mut rows = Vec::new();
    let (mut row, mut cell) = (Vec::new(), String::new());
    let (mut line, mut begins) = (1, 1);
    let (mut quoted, mut closed) = (false, false);
    let mut letters = 0;
    let mut chars = text.chars().peekable();
    loop {
        let c = chars.next();
        // A few programs still end their lines with `\r` alone.
        let is_lone = c == Some('\r') && chars.peek() != Some(&'\n');
        let ends_row = (matches!(c, None | Some('\n')) || is_lone) && !quoted;
        if quoted {
            match c {
                None => return Err(bad(begins, "has a quotation mark that is never closed")),
                Some('"') if chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                    letters += 1;
                }
                Some('"') => (quoted, closed) = (false, true),
                Some(c) => {
                    cell.push(c);
                    letters += 1;
                }
            }
        } else if ends_row || c == Some(between) {
            row.push(std::mem::take(&mut cell));
            (closed, letters) = (false, 0);
            if row.len() > MAX_COLUMNS {
                return Err(Error::too_large("columns in a table", MAX_COLUMNS));
            }
        } else {
            match c {
                Some('"') if cell.trim().is_empty() && !closed => {
                    cell.clear();
                    quoted = true;
                }
                // Its line ends with the next one.
                Some('\r') => {}
                Some(' ') if closed => {}
                Some(_) if closed => {
                    return Err(bad(line, "has text behind a closing quotation mark"));
                }
                Some(c) => {
                    cell.push(c);
                    letters += 1;
                }
                None => {}
            }
        }
        if letters > MAX_CELL {
            return Err(Error::too_large("letters in a cell", MAX_CELL).with("line", line));
        }
        if c == Some('\n') || is_lone {
            line += 1;
        }
        if ends_row {
            let whole = std::mem::take(&mut row);
            if whole.iter().any(|c| !c.trim().is_empty()) {
                rows.push((begins, whole));
            }
            begins = line;
            // And the names of the columns.
            if rows.len() > MAX_ROWS + 1 {
                return Err(Error::too_large("rows in a table", MAX_ROWS));
            }
            if c.is_none() {
                return Ok(rows);
            }
        }
    }
}

// --- out ----------------------------------------------------------------------------------------------------

fn yes(on: bool) -> &'static str {
    if on { "yes" } else { "no" }
}

fn hex(Rgb([r, g, b]): Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// What names a ghost the next time, too: its number is given anew with every visit, and `gold` is on every track. Copies have that of what they are copies of.
fn id_of(doc: &Document, track: TrackSource, key: GhostKey) -> String {
    let medal = |track: TrackSource, m: Medal| {
        lasting_id(format!("{}:{}", track.name(), m.name()).as_bytes()).to_string()
    };
    let n = match key {
        GhostKey::Medal(m) => return medal(track, m),
        GhostKey::Number(n) => n,
    };
    if let Some((track, m)) = doc.copy_of(n) {
        return medal(track, m);
    }
    if let Some(run) = doc.run(n) {
        // It is not kept anywhere, but another ghost can have its number another time.
        return lasting_id(format!("{key} of {}", run.original.id).as_bytes()).to_string();
    }
    doc.file(n).map_or(String::new(), |f| f.id.to_string())
}

/// What a cell says of a ghost now. Empty where nobody has chosen.
fn cell(doc: &Document, race: &Race, key: GhostKey, column: Column) -> String {
    let time = race.driver(key).and_then(|d| d.time_raw());
    let skin = race.entry(key).map_or(0, |e| e.skin);
    let retries = score::retries_of(doc, race.driver(key).map(AsRef::as_ref), key);
    cell_on(doc, race.source, (time, retries, skin), key, column)
}

/// The same for a ghost of any track, with its time, its retries and the paint that it wears.
fn cell_on(
    doc: &Document,
    track: TrackSource,
    (time, retries, skin): (Option<u32>, Option<u32>, u8),
    key: GhostKey,
    column: Column,
) -> String {
    let whose = Whose::of(track, key);
    match column {
        Column::Ghost => key.to_string(),
        Column::Track => track.name(),
        Column::Id => id_of(doc, track, key),
        Column::Name => doc.name(key).map_or_else(|| key.to_string(), str::to_owned),
        Column::Kind => doc.kind(key).name().to_owned(),
        Column::Time => {
            let raw = time.map(|t| i32::try_from(t).unwrap_or(i32::MAX));
            raw.map_or(String::new(), |t| {
                tmds_core::tracks::HudTime::from_raw(t).to_string()
            })
        }
        Column::Retries => retries.map(|n| n.to_string()).unwrap_or_default(),
        Column::Shown => yes(Race::is_on(doc, key)).to_owned(),
        Column::Skin => skin.to_string(),
        Column::Colour => doc.colour(whose).map(hex).unwrap_or_default(),
        Column::Opacity => doc.solid(whose).to_string(),
        Column::NameTag => yes(doc.name_tag(whose)).to_owned(),
        Column::Start => doc.offset(whose).to_string(),
        Column::Tags => doc.tags(whose).join(" "),
        Column::Locked => yes(doc.locked(whose)).to_owned(),
        Column::Line => match doc.get(Part::Line(Some(whose), LineField::Shown)) {
            Some(Value::Flag(on)) => yes(*on).to_owned(),
            _ => String::new(),
        },
        Column::LineColour => match doc.get(Part::Line(Some(whose), LineField::Colour)) {
            Some(Value::Line(LineValue::Colour(LineColour::One(c)))) => hex(*c),
            Some(Value::Line(LineValue::Colour(LineColour::Own))) => OWN.to_owned(),
            Some(_) => GRADIENT.to_owned(),
            None => String::new(),
        },
    }
}

#[derive(Serialize)]
pub struct Table {
    /// With a mark at the beginning by which spreadsheets know that it is UTF-8.
    pub text: String,
    pub rows: usize,
}

impl GhostsExportCsv {
    pub(crate) fn get(self, s: &Session) -> Result<Table, Error> {
        let Target::Return = self.to;
        self.table(s.state())
    }

    fn table(self, s: &State) -> Result<Table, Error> {
        let sight = s.sight();
        let mut keys = listed(s, self.all_tracks)?;
        if let Some(ghosts) = &self.ghosts {
            let chosen = meant(ghosts, &sight)?;
            if !self.all_tracks {
                for key in &chosen {
                    resolve(&sight, (*key).into())?;
                }
                keys = chosen;
            } else {
                // Those that are meant are of the open track; the others come besides.
                let here = |k: &GhostKey| resolve(&sight, (*k).into()).is_ok();
                keys.retain(|k| !here(k));
                keys = chosen.into_iter().filter(here).chain(keys).collect();
            }
        }
        let mut text = String::from("\u{feff}");
        let names: Vec<&str> = COLUMNS.iter().map(|(_, name)| *name).collect();
        text.push_str(&names.join(","));
        text.push_str("\r\n");
        for key in &keys {
            let race = s.race.as_ref().filter(|r| r.entry(*key).is_some());
            let track = match (race, *key) {
                (Some(r), _) => Some(r.source),
                (None, GhostKey::Number(n)) => s.doc.track_of(n),
                (None, GhostKey::Medal(_)) => None,
            };
            let Some(track) = track else { continue };
            for (i, (column, _)) in COLUMNS.into_iter().enumerate() {
                if i > 0 {
                    text.push(',');
                }
                let now = match (race, *key) {
                    (Some(race), _) => cell(&s.doc, race, *key, column),
                    (None, key) => {
                        let file = match key {
                            GhostKey::Number(n) => s.doc.file(n),
                            GhostKey::Medal(_) => None,
                        };
                        let time = file.and_then(|f| f.time_raw());
                        let skin = s.doc.skin(Whose::of(track, key)).unwrap_or(0);
                        cell_on(&s.doc, track, (time, s.retries_of(key), skin), key, column)
                    }
                };
                // Numbers are ours, and one below 0 is no formula.
                let is_text = matches!(column, Column::Name | Column::Tags);
                write_cell(&mut text, &if is_text { text_cell(&now) } else { now });
            }
            text.push_str("\r\n");
        }
        Ok(Table {
            text,
            rows: keys.len(),
        })
    }
}

/// A table of ours without the columns that have texts of others, and how many texts that were. It can be read again as it is.
pub fn without_names(table: &str) -> (String, usize) {
    let Ok(rows) = parse(table.trim_start_matches('\u{feff}')) else {
        return (String::new(), 0);
    };
    let theirs = [name_of(Column::Name), name_of(Column::Tags)];
    let head = rows.first().map_or(&[][..], |(_, r)| &r[..]);
    let stays: Vec<bool> = head.iter().map(|n| !theirs.contains(&n.as_str())).collect();
    let (mut out, mut count) = (String::from("\u{feff}"), 0);
    for (i, (_, row)) in rows.iter().enumerate() {
        let mut first = true;
        for (cell, stays) in row.iter().zip(&stays) {
            if !stays {
                // A name that is only its number is nobody's.
                count += usize::from(i > 0 && !cell.is_empty() && *cell != row[0]);
                continue;
            }
            if !std::mem::take(&mut first) {
                out.push(',');
            }
            write_cell(&mut out, cell);
        }
        out.push_str("\r\n");
    }
    (out, count)
}

// --- in -----------------------------------------------------------------------------------------------------

/// One value that a row changes, as the table writes it. Texts can be somebody else's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CsvChange {
    pub column: &'static str,
    /// Empty where nobody has chosen.
    pub from: String,
    /// `default` puts it back.
    pub to: String,
}

/// A row that changes something, or is wrong.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CsvRow {
    /// The line of the table it begins in; the names of the columns are in line 1.
    pub line: usize,
    /// The ghost it is about, which can have another number in the table.
    pub ghost: Option<String>,
    /// What that one is called now.
    pub name: Option<String>,
    pub changes: Vec<CsvChange>,
    /// What is wrong with it, and in which column.
    pub problem: Option<String>,
    pub column: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CsvPreview {
    /// Rows with ghosts.
    pub rows: usize,
    /// How many ghosts would change, and how many rows are wrong.
    pub changing: usize,
    pub wrong: usize,
    /// Rows of other tracks, in a table that has this one's as well. They are left alone.
    pub elsewhere: usize,
    /// How many of those that would change are named by nothing but their number or their medal: the table does not say which drive or which track it means.
    pub unsure: usize,
    /// All that change something, and the first hundred that are wrong.
    pub list: Vec<CsvRow>,
}

struct Plan {
    preview: CsvPreview,
    sets: Vec<(GhostsSet, Option<LinesSet>)>,
}

type Bad = (Column, &'static str);

/// What a row changes, and each of it for whoever looks at it first.
struct Changes {
    set: GhostsSet,
    line: Option<LinesSet>,
    each: Vec<(Column, CsvChange)>,
}

fn yes_or_no(column: Column, text: &str) -> Result<Change<bool>, Bad> {
    Ok(match text.to_lowercase().as_str() {
        DEFAULT => Change::Reset,
        "yes" | "true" | "1" => true.into(),
        "no" | "false" | "0" => false.into(),
        _ => return Err((column, "say yes, no or default")),
    })
}

fn number(
    column: Column,
    text: &str,
    (least, most): (i32, i32),
    why: &'static str,
) -> Result<Change<i32>, Bad> {
    if text.eq_ignore_ascii_case(DEFAULT) {
        return Ok(Change::Reset);
    }
    // As a spreadsheet may have written it.
    let digits = text.trim_end_matches('%').trim_end();
    let whole = digits.strip_suffix(".0").unwrap_or(digits);
    let found = whole.parse::<i32>().ok();
    let found = found.filter(|n| (least..=most).contains(n));
    found.map(Change::To).ok_or((column, why))
}

fn colour(column: Column, text: &str) -> Result<Rgb, Bad> {
    Rgb::parse(&text.to_lowercase()).ok_or((column, "a colour is written like #ff8800"))
}

/// What a row changes. Cells that say what is so already are left out, and with them their column.
fn read_row(
    sight: &Sight<'_>,
    race: &Race,
    key: GhostKey,
    cells: &[(Column, String)],
) -> Result<Changes, Bad> {
    let doc = sight.doc;
    let whose = Whose::of(race.source, key);
    let mut set = GhostsSet::of(key);
    let mut line = LinesSet {
        ghosts: Some(key.into()),
        ..LinesSet::of()
    };
    let mut each = Vec::new();
    for (column, text) in cells {
        let column = *column;
        let text = text.trim();
        let only_read = matches!(
            column,
            Column::Ghost
                | Column::Track
                | Column::Id
                | Column::Kind
                | Column::Time
                | Column::Retries
        );
        if text.is_empty() || only_read {
            continue;
        }
        let is_default = text.eq_ignore_ascii_case(DEFAULT);
        let now = cell(doc, race, key, column);
        let has = |part: Part| doc.get(part).is_some();
        // Whether it is another value than now, or a default where somebody has chosen.
        let is_new = match column {
            Column::Name => {
                let name = text_of(text);
                if key.medal().is_some() {
                    if is_default || name.eq_ignore_ascii_case(&now) {
                        continue;
                    }
                    return Err((column, "a medal keeps its name: leave this empty"));
                }
                if !is_default {
                    crate::own::clean_name(&name)
                        .map_err(|_| (column, "a name has 1 to 64 letters"))?;
                }
                let to = if is_default {
                    key.to_string()
                } else {
                    clean_text(&name)
                };
                set.name = if is_default {
                    Change::Reset
                } else {
                    name.into()
                };
                to != now
            }
            Column::Shown => {
                set.shown = yes_or_no(column, text)?;
                match set.shown {
                    Change::To(on) => on != Race::is_on(doc, key),
                    _ => match key {
                        GhostKey::Medal(m) => has(Part::MedalShown(m)),
                        GhostKey::Number(n) => has(Part::Shown(n)),
                    },
                }
            }
            Column::Skin => {
                set.skin = number(column, text, (0, 15), "a skin is a number from 0 to 15")?;
                match set.skin {
                    Change::To(n) => n.to_string() != now,
                    _ => has(Part::Skin(whose)),
                }
            }
            Column::Colour => {
                set.colour = match is_default {
                    true => Change::Reset,
                    false => colour(column, text)?.into(),
                };
                match set.colour {
                    Change::To(c) => hex(c) != now,
                    _ => has(Part::Colour(whose)),
                }
            }
            Column::Opacity => {
                let why = "how solid a car is, in percent, from 5 to 100";
                let to = number(column, text, (5, 100), why)?;
                set.opacity = match to {
                    Change::To(n) => (f64::from(n) / 100.0).into(),
                    _ => Change::Reset,
                };
                match to {
                    Change::To(n) => n.to_string() != now,
                    _ => has(Part::Opacity(whose)),
                }
            }
            Column::NameTag => {
                set.name_tag = yes_or_no(column, text)?;
                match set.name_tag {
                    Change::To(on) => yes(on) != now,
                    _ => has(Part::NameTag(whose)),
                }
            }
            Column::Start => {
                let most = crate::own::MAX_OFFSET;
                let why = "whole steps from -108000 to 108000; 60 are about a second";
                set.offset_steps = number(column, &plain(text), (-most, most), why)?;
                match set.offset_steps {
                    Change::To(n) => n.to_string() != now,
                    _ => has(Part::Offset(whose)),
                }
            }
            Column::Tags => {
                let why = "up to 8 tags with spaces between them, each of 1 to 24 letters";
                let tags: Vec<String> = match is_default {
                    true => Vec::new(),
                    false => text_of(text)
                        .split_whitespace()
                        .map(clean_text)
                        .filter(|t| !t.is_empty())
                        .collect(),
                };
                let fits = |t: &String| {
                    let is_word = !t.contains([',', ';']);
                    is_word && t.chars().count() <= crate::ghost_looks::MAX_TAG
                };
                if tags.len() > crate::ghost_looks::MAX_TAGS || !tags.iter().all(fits) {
                    return Err((column, why));
                }
                let low = |t: &str| t.to_lowercase();
                let old: BTreeSet<String> = doc.tags(whose).iter().map(|t| low(t)).collect();
                let new: BTreeSet<String> = tags.iter().map(|t| low(t)).collect();
                set.tags = if is_default {
                    Change::Reset
                } else {
                    tags.into()
                };
                old != new
            }
            Column::Locked => {
                set.locked = yes_or_no(column, text)?;
                (set.locked == Change::To(true)) != doc.locked(whose)
            }
            Column::Line => {
                line.shown = yes_or_no(column, text)?;
                match line.shown {
                    Change::To(on) => yes(on) != now,
                    _ => has(Part::Line(Some(whose), LineField::Shown)),
                }
            }
            Column::LineColour => {
                if text.eq_ignore_ascii_case(GRADIENT) {
                    if now == GRADIENT {
                        continue;
                    }
                    return Err((
                        column,
                        "a gradient cannot be made in a table: say own or a colour",
                    ));
                }
                line.colour = if is_default {
                    Change::Reset
                } else if text.eq_ignore_ascii_case(OWN) {
                    LineColour::Own.into()
                } else {
                    LineColour::One(colour(column, text)?).into()
                };
                match &line.colour {
                    Change::To(LineColour::One(c)) => hex(*c) != now,
                    Change::To(_) => now != OWN,
                    _ => has(Part::Line(Some(whose), LineField::Colour)),
                }
            }
            Column::Ghost
            | Column::Track
            | Column::Id
            | Column::Kind
            | Column::Time
            | Column::Retries => false,
        };
        if is_new {
            // As it will be, not as it was written: what cannot be seen is not told either.
            let to = match column {
                _ if is_default => DEFAULT.to_owned(),
                Column::Name | Column::Tags | Column::Start => clean_text(&text_of(text)),
                _ => clean_text(text),
            };
            let change = CsvChange {
                column: name_of(column),
                from: now,
                to,
            };
            each.push((column, change));
            continue;
        }
        // It says what is so: then nobody has chosen anything here.
        match column {
            Column::Name => set.name = Change::Keep,
            Column::Shown => set.shown = Change::Keep,
            Column::Skin => set.skin = Change::Keep,
            Column::Colour => set.colour = Change::Keep,
            Column::Opacity => set.opacity = Change::Keep,
            Column::NameTag => set.name_tag = Change::Keep,
            Column::Start => set.offset_steps = Change::Keep,
            Column::Tags => set.tags = Change::Keep,
            Column::Locked => set.locked = Change::Keep,
            Column::Line => line.shown = Change::Keep,
            Column::LineColour => line.colour = Change::Keep,
            Column::Ghost
            | Column::Track
            | Column::Id
            | Column::Kind
            | Column::Time
            | Column::Retries => {}
        }
    }
    let changes: Vec<Column> = each.iter().map(|(c, _)| *c).collect();
    if doc.locked(whose) && !changes.contains(&Column::Locked) {
        let touched = changes.iter().find(|c| **c != Column::Shown);
        if let Some(column) = touched {
            return Err((
                *column,
                "this ghost is locked: say no under locked to change it",
            ));
        }
    }
    let has_line = changes
        .iter()
        .any(|c| matches!(c, Column::Line | Column::LineColour));
    Ok(Changes {
        set,
        line: has_line.then_some(line),
        each,
    })
}

fn name_of(column: Column) -> &'static str {
    let found = COLUMNS.iter().find(|(c, _)| *c == column);
    found.map_or("", |(_, name)| *name)
}

fn plan(bytes: &[u8], sight: &Sight<'_>) -> Result<Plan, Error> {
    let race = sight.race;
    let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
    if bytes.len() > MAX_BYTES {
        return Err(Error::too_large("bytes in a table", MAX_BYTES));
    }
    let refuse =
        |why: &'static str, text: &str| Error::new(Kind::RefusedFile, text).with("why", why);
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let not_utf8 = "This is not a table in UTF-8. In a spreadsheet, save it as \"CSV UTF-8\".";
    let text = std::str::from_utf8(bytes).map_err(|_| refuse("not_utf8", not_utf8))?;
    if text.contains('\0') {
        return Err(refuse("not_utf8", not_utf8));
    }
    let mut rows = parse(text)?.into_iter();
    let (_, head) = rows
        .next()
        .ok_or_else(|| refuse("empty", "This table is empty."))?;
    let mut columns = Vec::new();
    for (i, name) in head.iter().enumerate() {
        let name = name.trim().to_lowercase();
        let found = COLUMNS.iter().find(|(_, n)| *n == name).map(|(c, _)| *c);
        // As the field of `ghosts.set` is called.
        let found = found.or((name == "offset_steps").then_some(Column::Start));
        // One without a name and without anything in it is a spreadsheet's.
        if found.is_none() && !name.is_empty() || found.is_some() && columns.contains(&found) {
            let known: Vec<&str> = COLUMNS.iter().map(|(_, n)| *n).collect();
            let what = if found.is_some() {
                "is there twice"
            } else {
                "is none of ours"
            };
            let text = format!("Column {} {what}. There are: {}.", i + 1, known.join(", "));
            return Err(refuse("columns", &text).with("column", i + 1));
        }
        columns.push(found);
    }
    if !columns.contains(&Some(Column::Ghost)) {
        let text = "The first line has to name the columns, and one of them is \"ghost\".";
        return Err(refuse("columns", text));
    }
    let mut all = Vec::new();
    for (line, cells) in rows {
        let is_long = cells
            .iter()
            .skip(columns.len())
            .any(|c| !c.trim().is_empty());
        let cells: Vec<(Column, String)> = columns
            .iter()
            .zip(cells)
            .filter_map(|(c, text)| Some(((*c)?, text)))
            .collect();
        all.push((line, is_long, cells));
    }
    // A table of all tracks has rows of others: they are for when those are open.
    let of_another = |cells: &[(Column, String)]| {
        let track = TrackSource::parse(&cell_of(cells, Column::Track).to_lowercase());
        track.is_some_and(|t| t != race.source)
    };
    let count = all.len();
    if all.iter().any(|(_, _, cells)| !of_another(cells)) {
        all.retain(|(_, _, cells)| !of_another(cells));
    }
    let elsewhere = count - all.len();
    let mut finder = Finder::new(sight, race, all.iter().map(|(_, _, cells)| &cells[..]));
    let mut read = Vec::new();
    for (line, is_long, cells) in &all {
        let found = if *is_long {
            Err((
                Column::Ghost,
                "this row has more cells than there are columns",
            ))
        } else {
            finder.find(cells)?
        };
        let key = found.as_ref().ok().map(|(k, _)| *k);
        let changes =
            found.and_then(|(k, is_sure)| Ok((read_row(sight, race, k, cells)?, is_sure)));
        read.push((*line, key, changes));
    }
    hold_the_limit(sight, race, &mut read);

    let mut out = Plan {
        preview: CsvPreview {
            rows: read.len(),
            changing: 0,
            wrong: 0,
            elsewhere,
            unsure: 0,
            list: Vec::new(),
        },
        sets: Vec::new(),
    };
    for (line, key, changes) in read {
        let p = &mut out.preview;
        let mut row = CsvRow {
            line,
            ghost: key.map(|k| k.to_string()),
            name: key.and_then(|k| Some(sight.doc.name(k)?.to_owned())),
            changes: Vec::new(),
            problem: None,
            column: None,
        };
        match changes {
            Err((column, why)) => {
                p.wrong += 1;
                (row.problem, row.column) = (Some(why.to_owned()), Some(name_of(column)));
                if p.wrong <= MAX_TOLD {
                    p.list.push(row);
                }
            }
            Ok((c, _)) if c.each.is_empty() => {}
            Ok((c, is_sure)) => {
                p.changing += 1;
                p.unsure += usize::from(!is_sure);
                out.sets.push((c.set, c.line));
                row.changes = c.each.into_iter().map(|(_, change)| change).collect();
                p.list.push(row);
            }
        }
    }
    Ok(out)
}

/// Finds the ghosts that rows are about.
struct Finder<'a> {
    sight: &'a Sight<'a>,
    race: &'a Race,
    /// Those of the track by their lasting ids.
    here: BTreeMap<String, Vec<GhostKey>>,
    /// The ids that the table has more than once, for copies, though not each of those rows has the number that such a ghost has here. So the numbers are those
    /// of another visit, and nothing tells the copies apart.
    mixed: BTreeSet<String>,
    seen: BTreeSet<GhostKey>,
}

fn cell_of(cells: &[(Column, String)], column: Column) -> &str {
    let found = cells.iter().find(|(c, _)| *c == column);
    found.map_or("", |(_, t)| t.trim())
}

impl<'a> Finder<'a> {
    fn new<'t>(
        sight: &'a Sight<'a>,
        race: &'a Race,
        rows: impl Iterator<Item = &'t [(Column, String)]>,
    ) -> Self {
        let mut here: BTreeMap<String, Vec<GhostKey>> = BTreeMap::new();
        for e in &race.ghosts {
            let id = id_of(sight.doc, race.source, e.key);
            here.entry(id).or_default().push(e.key);
        }
        let mut told: BTreeMap<String, (usize, bool)> = BTreeMap::new();
        for cells in rows {
            let id = cell_of(cells, Column::Id).to_lowercase();
            let key = GhostRef::parse(cell_of(cells, Column::Ghost)).map(|g| g.key);
            let with_id = here.get(&id).map_or(&[][..], |all| &all[..]);
            let fits = key.is_some_and(|k| with_id.contains(&k));
            let (count, all_fit) = told.entry(id).or_insert((0, true));
            *count += 1;
            *all_fit &= fits;
        }
        let mixed = told.into_iter().filter(|(_, (n, fit))| *n > 1 && !fit);
        let mixed = mixed.map(|(id, _)| id).collect();
        Self {
            sight,
            race,
            here,
            mixed,
            seen: BTreeSet::new(),
        }
    }

    /// The ghost of a row, and whether it is that one for certain. The outer error is about the whole table.
    fn find(&mut self, cells: &[(Column, String)]) -> Result<Result<(GhostKey, bool), Bad>, Error> {
        let track = cell_of(cells, Column::Track);
        if !track.is_empty() {
            match TrackSource::parse(&track.to_lowercase()) {
                None => return Ok(Err((Column::Track, "a track is written like sta/easy/0"))),
                Some(t) if t != self.race.source => {
                    let name = t.name();
                    let text =
                        format!("This table is of another track: {name}. Open that one first.");
                    let e = Error::new(Kind::RefusedFile, text).with("why", "another_track");
                    return Err(e.with("track", name));
                }
                Some(_) => {}
            }
        }
        let key = GhostRef::parse(cell_of(cells, Column::Ghost));
        let key = key.filter(|g| resolve(self.sight, *g).is_ok());
        let key = key.map(|g| g.key).filter(|k| self.race.entry(*k).is_some());
        let id = cell_of(cells, Column::Id).to_lowercase();
        let with_id = self.here.get(&id).map_or(&[][..], |all| &all[..]);
        let gone =
            "this ghost is not on this track any more: delete this row, or bring the ghost back";
        let copies = "this is one of several copies, and which one cannot be told: delete this row";
        let found = match (key, with_id) {
            (Some(k), _) if id.is_empty() => Ok((k, k.medal().is_some() && !track.is_empty())),
            // It is this track's, and there is only one.
            (Some(k @ GhostKey::Medal(_)), all) if all.contains(&k) => Ok((k, true)),
            (_, [_, ..]) if self.mixed.contains(&id) => Err((Column::Id, copies)),
            (Some(k), all) if all.contains(&k) => Ok((k, true)),
            (_, [_, _, ..]) => Err((Column::Id, copies)),
            // It has another number now.
            (_, [k]) => Ok((*k, true)),
            (_, []) => Err((Column::Ghost, gone)),
        };
        Ok(found.and_then(|(k, is_sure)| {
            let is_first = self.seen.insert(k);
            is_first
                .then_some((k, is_sure))
                .ok_or((Column::Ghost, "this ghost is in the table twice"))
        }))
    }
}

type Read = (usize, Option<GhostKey>, Result<(Changes, bool), Bad>);

/// There can only be so many on a track at once. Those that go make room for the others, wherever they are in the table.
fn hold_the_limit(sight: &Sight<'_>, race: &Race, rows: &mut [Read]) {
    let mut shown = sight.doc.shown_on(race.source);
    let turns = |(_, key, changes): &Read| {
        let (Some(GhostKey::Number(_)), Ok((c, _))) = (key, changes) else {
            return None;
        };
        match c.set.shown {
            Change::Keep => None,
            Change::To(on) => Some(on),
            // As a ghost comes in. It was off, or there would be nothing to change.
            Change::Reset => Some(true),
        }
    };
    shown = shown.saturating_sub(rows.iter().filter(|r| turns(r) == Some(false)).count());
    for row in rows {
        if turns(row) != Some(true) {
            continue;
        }
        if shown >= MAX_SHOWN {
            let why =
                "more than 500 ghosts would be shown on this track: say no here, or in other rows";
            row.2 = Err((Column::Shown, why));
        } else {
            shown += 1;
        }
    }
}

impl GhostsPreviewCsv {
    pub(crate) fn get(self, s: &Session) -> Result<CsvPreview, Error> {
        Ok(plan(&self.from.0, &s.state().sight())?.preview)
    }
}

impl State {
    /// What a table would change.
    ///
    /// # Errors
    /// It is no table, or none of ours.
    pub fn preview_csv(&self, bytes: &[u8]) -> Result<CsvPreview, Error> {
        Ok(plan(bytes, &self.sight())?.preview)
    }

    /// The ghosts of the open track as a table.
    ///
    /// # Errors
    /// No race is open.
    pub fn csv(&self) -> Result<String, Error> {
        Ok(GhostsExportCsv::of(Target::Return).table(self)?.text)
    }
}

impl Edit for GhostsImportCsv {
    type Out = Meant;

    fn words(&self) -> String {
        "Change ghosts by a table".to_owned()
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Meant, Error> {
        let plan = plan(&self.from.0, &around.0)?;
        if let Some(bad) = plan.preview.list.iter().find(|r| r.problem.is_some()) {
            let why = bad.problem.clone().unwrap_or_default();
            let text = format!("Nothing was changed. Line {}: {why}.", bad.line);
            let e = Error::invalid(text).with("line", bad.line);
            return Err(e.with("wrong", plan.preview.wrong));
        }
        let count = plan.sets.len();
        for (set, of_line) in plan.sets {
            set.run(cx, around)?;
            if let Some(l) = of_line {
                l.run(cx, around)?;
            }
        }
        Ok(Meant { count })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_text_becomes_a_formula_and_all_come_back() {
        for (text, written) in [
            ("Anna", "Anna"),
            ("=1+1", "'=1+1"),
            ("@SUM(A1)", "'@SUM(A1)"),
            ("-3", "'-3"),
            ("a-b", "a-b"),
            ("  =x", "  '=x"),
            ("'tis", "''tis"),
            ("a;=cmd|' /C calc'!A0", "a;'=cmd|' ''/C calc'!A0"),
            ("\u{ff1d}1", "'\u{ff1d}1"),
            ("a;\"=1+1;b", "a;\"'=1+1;b"),
            ("\"\" =1", "\"\" '=1"),
            ("'", "''"),
            ("", ""),
        ] {
            let now = safe(text);
            if !text.contains("cmd") {
                assert_eq!(now, written, "{text}");
            }
            assert_eq!(plain(&now), text, "{text}");
            // Nowhere at a possible beginning is there a formula.
            for part in now.split(ends_a_cell) {
                let first = part.trim_start_matches([' ', '"']).chars().next();
                assert!(!first.is_some_and(begins_a_formula), "{now}");
            }
        }
        // As somebody types it into a spreadsheet.
        assert_eq!(plain("Anna's"), "Anna's");
        assert_eq!(plain("'tis"), "'tis");
        // The word for putting back is a name like any other.
        for text in [
            "default",
            "Default",
            "'default",
            "''default",
            "default 2",
            "=x",
        ] {
            let cell = text_cell(text);
            assert!(!cell.eq_ignore_ascii_case(DEFAULT), "{text}");
            assert_eq!(text_of(&cell), text);
        }
    }

    #[test]
    fn tables_of_all_kinds_are_read() {
        let rows = |t: &str| {
            let all = parse(t).expect("reads");
            all.into_iter().map(|(_, r)| r).collect::<Vec<_>>()
        };
        let want = [["ghost", "name"], ["g1", "a, \"b\"\nc"]].map(|r| r.map(String::from).to_vec());
        for t in [
            "ghost,name\r\ng1,\"a, \"\"b\"\"\nc\"\r\n",
            "ghost;name\ng1;\"a, \"\"b\"\"\nc\"",
            "ghost\tname\n\n\ng1\t \"a, \"\"b\"\"\nc\" \n\n",
            "ghost,name\rg1,\"a, \"\"b\"\"\nc\"\r",
        ] {
            assert_eq!(rows(t), want, "{t:?}");
        }
        for t in ["a,b\n\n1,2", "a,b\r\n\r\n1,2", "a,b\r\r1,2"] {
            assert_eq!(parse(t).map(|r| r[1].0), Ok(3), "its line: {t:?}");
        }
        for bad in ["a,\"b", "a,\"b\"c"] {
            let e = parse(bad).expect_err("no table");
            assert_eq!(e.kind, Kind::RefusedFile);
        }
        let long = "x".repeat(MAX_CELL + 1);
        for big in [long, "a,".repeat(100), "a\n".repeat(MAX_ROWS + 5)] {
            assert_eq!(parse(&big).map_err(|e| e.kind), Err(Kind::TooLarge));
        }
        // Whatever comes in, it ends.
        let mut seed = 5u32;
        for _ in 0..3000 {
            let text: String = (0..40)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    ['"', ',', '\n', '\r', 'a', ' ', ';', '\'', '='][(seed >> 16) as usize % 9]
                })
                .collect();
            let _ = parse(&text);
            assert_eq!(text_of(&text_cell(&text)), text);
        }
    }
}
