//! `tmds saves show|track|packed`: the custom tracks of a save file (`docs/formats/save.md`,
//! `docs/formats/custom-tracks.md`). Files are only read.
//!
//! A save holds personal data. Messages never name the file's path, which can contain the visitor's name, and JSON holds
//! track and author names only when asked for them.

use std::fmt::Write as _;
use std::io::Read as _;
use std::path::Path;

use clap::error::{ContextKind, ContextValue, ErrorKind};
use tmds_core::custom::{
    CustomError, CustomTrack, MAX_PACKED_LEN, Note, PackedTrack, Problem, RetryGoals, StoredName,
    TimeGoals, TrackHeader,
};
use tmds_core::lua::fx32_decimal;
use tmds_core::rom::Rom;
use tmds_core::save::{Check, MAX_FILE_LEN, SaveFile, Slot};
use tmds_core::tracks::{CustomSource, PlaceOptions, TimeOfDay, TrackLibrary};
use tmds_core::vfs::Vfs;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// What to print for a mistake on the command line of `saves`. clap repeats the argument it did not expect, and here
/// that is easily a file's path, so this names only what the command itself defines.
pub fn usage_error(e: &clap::Error) -> String {
    // The names of options and arguments, but not for an unexpected argument: there it is what was typed.
    let known = match e.kind() {
        ErrorKind::InvalidValue
        | ErrorKind::ValueValidation
        | ErrorKind::MissingRequiredArgument => match e.get(ContextKind::InvalidArg) {
            Some(ContextValue::String(s)) => s.clone(),
            Some(ContextValue::Strings(v)) => v.join(" "),
            _ => String::new(),
        },
        _ => String::new(),
    };
    let what = match e.kind() {
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => "a value does not fit",
        ErrorKind::MissingRequiredArgument => "something is missing",
        ErrorKind::UnknownArgument => "there is an argument too many, or an unknown one",
        ErrorKind::InvalidSubcommand => "there is no such command",
        _ => "the command line cannot be read",
    };
    let known = if known.is_empty() {
        known
    } else {
        format!(": {known}")
    };
    format!(
        "error: {what}{known}\n\n  tmds saves show <SAVE>\n  tmds saves track <ROM> <SAVE> <SLOT>\n  \
         tmds saves packed <ROM> <FILE>\n\nSlots are numbered 0 to 59. For more, try 'tmds saves --help'."
    )
}

/// Reads a file of at most `max` bytes. `what` names it in errors, which leave its path out.
fn read(path: &Path, what: &str, max: usize) -> Result<Vec<u8>> {
    let fail = |e: std::io::Error| format!("reading {what}: {e}");
    let file = std::fs::File::open(path).map_err(fail)?;
    let len = file.metadata().map_err(fail)?.len();
    let too_long = |len: u64| format!("{what} has {len} bytes, more than the {max} it can have");
    if len > max as u64 {
        return Err(too_long(len).into());
    }
    let mut out = Vec::new();
    // The file can have grown since.
    file.take(max as u64 + 1)
        .read_to_end(&mut out)
        .map_err(fail)?;
    if out.len() > max {
        return Err(too_long(out.len() as u64).into());
    }
    Ok(out)
}

pub fn open(path: &Path) -> Result<SaveFile> {
    Ok(SaveFile::parse(&read(
        path,
        "the save file",
        MAX_FILE_LEN,
    )?)?)
}

pub fn time_of_day(name: &str) -> Result<TimeOfDay> {
    TimeOfDay::parse(name)
        // Not what was typed: it could be a path.
        .ok_or_else(|| "--time-of-day is one of rise, day and set".into())
}

/// A track with what its slot has to tell about itself ([`Slot::notes`]; nothing for a bare packed track).
pub struct Shown {
    pub track: CustomTrack,
    pub slot_notes: Vec<String>,
}

/// The track in a slot of a save.
pub fn load_slot(rom: &Path, save: &Path, slot: u8, time: Option<TimeOfDay>) -> Result<Shown> {
    let save = open(save)?;
    if let Some(w) = save.warning() {
        eprintln!("warning: {w}");
    }
    let track = save.track(slot).map_err(|e| format!("slot {slot}: {e}"))?;
    let slot_notes = save.slots().get(usize::from(slot)).map(Slot::notes);
    Ok(Shown {
        track: place(rom, CustomSource::Slot(slot), track, time)?,
        slot_notes: slot_notes.unwrap_or_default(),
    })
}

/// A packed track, not placed yet.
pub fn read_packed(file: &Path) -> Result<PackedTrack> {
    let bytes = read(file, "the packed track", MAX_PACKED_LEN)?;
    Ok(PackedTrack::decode(&bytes).map_err(|e| format!("packed track: {e}"))?)
}

/// The track in a file that holds nothing but a packed track.
pub fn load_packed(rom: &Path, file: &Path, time: Option<TimeOfDay>) -> Result<Shown> {
    let track = read_packed(file)?;
    Ok(Shown {
        track: place(rom, CustomSource::PackedFile, &track, time)?,
        slot_notes: Vec::new(),
    })
}

fn place(
    rom: &Path,
    source: CustomSource,
    track: &PackedTrack,
    time: Option<TimeOfDay>,
) -> Result<CustomTrack> {
    // What is wrong with the track itself comes before the ROM.
    track.table(&source.name(), time).map_err(|e| match &e {
        CustomError::Refused { problems, .. } if problems == &[Problem::TimeOfDay] => {
            format!("{e} (pick one with --time-of-day: rise, day or set)")
        }
        _ => e.to_string(),
    })?;
    let data = read(rom, "the ROM", usize::MAX - 1)?;
    // The error's own details are bytes of the file, which can be a save given in the ROM's place.
    let rom = Rom::open(&data)
        .map_err(|_| "the file given as the ROM is not the supported one, TrackMania DS (USA)")?;
    let vfs = Vfs::from_rom(&rom)?;
    let lib = TrackLibrary::from_rom(&rom, &vfs)?;
    let options = PlaceOptions::default();
    Ok(CustomTrack::load(&lib, &vfs, source, track, time, options)?)
}

// ---- Shared. ----

fn kind(h: &TrackHeader) -> &'static str {
    if h.is_platform { "platform" } else { "race" }
}

fn time(raw: i32) -> String {
    TimeGoals::shown(raw).map_or_else(|| "none".to_owned(), |t| t.to_string())
}

fn retries(count: u8) -> String {
    RetryGoals::shown(count).map_or_else(|| "none".to_owned(), |n| n.to_string())
}

fn environment(h: &TrackHeader) -> &'static str {
    h.environment.map_or("unknown", |e| e.name())
}

fn time_name(t: Option<TimeOfDay>) -> &'static str {
    t.map_or("unknown", TimeOfDay::name)
}

fn v3(v: [i32; 3]) -> String {
    let [x, y, z] = v.map(fx32_decimal);
    format!("({x}, {y}, {z})")
}

// ---- JSON pieces: each returns a complete value. ----

fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn array(items: impl IntoIterator<Item = String>) -> String {
    let v: Vec<String> = items.into_iter().collect();
    format!("[{}]", v.join(", "))
}

fn object(fields: &[(&str, String)]) -> String {
    let v: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("{}: {v}", quoted(k)))
        .collect();
    format!("{{{}}}", v.join(", "))
}

fn or_null(v: Option<impl ToString>) -> String {
    v.map_or_else(|| "null".to_owned(), |v| v.to_string())
}

fn texts<T: ToString>(items: &[T]) -> String {
    array(items.iter().map(|n| quoted(&n.to_string())))
}

fn numbers<T: ToString>(items: &[T]) -> String {
    array(items.iter().map(T::to_string))
}

fn header_json(h: &TrackHeader, names: bool) -> String {
    let mut f = Vec::new();
    if names {
        f.push(("track_name", quoted(h.track_name.text())));
        f.push(("author_name", quoted(h.author_name.text())));
    }
    let leftover = [&h.track_name, &h.author_name]
        .into_iter()
        .any(StoredName::has_leftover_bytes);
    // A stored "none" is null: 0 for a time, 255 for retries.
    let time = |raw: i32| or_null((raw != 0).then_some(raw));
    let retries = |n: u8| or_null(RetryGoals::shown(n));
    f.extend([
        ("leftover_bytes_after_names", leftover.to_string()),
        ("type", quoted(kind(h))),
        (
            "environment",
            or_null(h.environment.map(|e| quoted(e.name()))),
        ),
        (
            "time_of_day",
            or_null(h.time_of_day.map(|t| quoted(t.name()))),
        ),
        ("stored_laps", h.lap_count.to_string()),
        ("pieces", h.piece_count.to_string()),
        (
            "difficulty",
            or_null(h.difficulty().map(|d| quoted(d.name()))),
        ),
        ("last_saved", or_null(h.date.text().map(|t| quoted(&t)))),
        ("author_run", h.has_author_run().to_string()),
        ("author_time_raw", time(h.times.author)),
        ("gold_time_raw", time(h.times.gold)),
        ("silver_time_raw", time(h.times.silver)),
        ("bronze_time_raw", time(h.times.bronze)),
        ("author_retries", retries(h.retries.author)),
        ("gold_retries", retries(h.retries.gold)),
        ("silver_retries", retries(h.retries.silver)),
        ("bronze_retries", retries(h.retries.bronze)),
    ]);
    object(&f)
}

// ---- show ----

fn check_name(c: Check) -> &'static str {
    match c {
        Check::Good => "good",
        Check::Bad => "damaged",
        Check::CutOff => "cut off",
    }
}

/// What a list says about a track that can be shown.
fn state(s: &Slot) -> String {
    let mut out = match (s.problem_text(), s.header()) {
        (Some(p), _) => vec![p],
        (None, Some(h)) if !h.has_author_run() => {
            vec!["the author has not finished it yet".to_owned()]
        }
        // The blocks are only known with the ROM: `saves track` checks them, and start and finish.
        _ => vec!["readable".to_owned()],
    };
    out.extend(s.notes());
    if let Some(t) = s.track() {
        out.extend(t.notes().iter().map(Note::to_string));
    }
    out.join("; ")
}

fn count_text(n: usize) -> String {
    match n {
        0 => "This save has no custom tracks".to_owned(),
        1 => "1 custom track".to_owned(),
        n => format!("{n} custom tracks"),
    }
}

pub fn show_text(save: &SaveFile) -> String {
    let mut o = String::new();
    let _ = writeln!(
        o,
        "A save of TrackMania DS ({}), {} bytes",
        save.container().name(),
        save.data_len()
    );
    if let Some(w) = save.warning() {
        let _ = writeln!(o, "Warning: {w}");
        let bad: Vec<String> = save
            .tables()
            .iter()
            .filter(|t| t.check != Check::Good)
            .map(|t| format!("{} ({})", t.kind.name(), check_name(t.check)))
            .collect();
        let _ = writeln!(
            o,
            "{} of {} tables are good. Not: {}",
            save.good_tables(),
            save.tables().len(),
            bad.join(", ")
        );
    }
    for n in save.notes() {
        let _ = writeln!(o, "Note: {n}");
    }
    if let Some(p) = save.list_problem() {
        let _ = writeln!(o, "No tracks can be shown: {p}");
        return o;
    }
    let used = save.used_slots().count();
    let _ = writeln!(o, "{}", count_text(used));
    if used == 0 {
        return o;
    }
    let _ = writeln!(
        o,
        "{:>4}  {:<11}  {:<11}  {:<8}  {:<11}  {:<11}  {:>6}  {:<10}  {:<16}  state",
        "slot",
        "track",
        "author",
        "type",
        "environment",
        "time of day",
        "blocks",
        "author's",
        "last saved"
    );
    for s in save.used_slots() {
        let line = match s.header() {
            Some(h) => {
                let best = if h.is_platform {
                    RetryGoals::shown(h.retries.author)
                        .map_or_else(|| "none".to_owned(), |n| format!("{n} retries"))
                } else {
                    time(h.times.author)
                };
                format!(
                    "{:>4}  {:<11}  {:<11}  {:<8}  {:<11}  {:<11}  {:>6}  {:<10}  {:<16}  {}",
                    s.number,
                    h.track_name.shown(),
                    h.author_name.shown(),
                    kind(h),
                    environment(h),
                    time_name(h.time_of_day),
                    h.piece_count,
                    best,
                    h.date.text().unwrap_or_else(|| "not set".to_owned()),
                    state(s)
                )
            }
            None => format!("{:>4}  {}", s.number, state(s)),
        };
        let _ = writeln!(o, "{line}");
    }
    o
}

pub fn show_json(save: &SaveFile, names: bool) -> String {
    let tables = save.tables().iter().map(|t| {
        object(&[
            ("name", quoted(&t.kind.name())),
            ("offset_bytes", t.offset.to_string()),
            ("size_bytes", t.len.to_string()),
            ("check", quoted(check_name(t.check))),
        ])
    });
    let slots = save.used_slots().map(|s| {
        object(&[
            ("slot", s.number.to_string()),
            ("problem", or_null(s.problem_text().map(|p| quoted(&p)))),
            ("copy_used", or_null(s.copy_used())),
            ("copies_differ", s.copies_differ.to_string()),
            ("wrong_markers", s.wrong_markers.to_string()),
            (
                "notes",
                texts(&s.track().map(PackedTrack::notes).unwrap_or_default()),
            ),
            ("header", or_null(s.header().map(|h| header_json(h, names)))),
        ])
    });
    let slots: Vec<String> = slots.collect();
    let list = save.list_problem();
    let fields = [
        ("container", quoted(save.container().name())),
        ("size_bytes", save.data_len().to_string()),
        ("damaged", save.is_damaged().to_string()),
        ("warning", or_null(save.warning().map(quoted))),
        ("notes", texts(save.notes())),
        (
            "track_list_problem",
            or_null(list.map(|p| quoted(&p.to_string()))),
        ),
        ("tables", array(tables)),
        ("slots", format!("[\n  {}\n ]", slots.join(",\n  "))),
    ];
    let v: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("{}: {v}", quoted(k)))
        .collect();
    format!("{{{}}}\n", v.join(",\n "))
}

// ---- track, packed ----

/// The stored number of the start piece. The race can have another order (Rally puts every piece 57 first).
fn start_index(c: &CustomTrack) -> Option<usize> {
    let p = &c.track.placement;
    p.start.and_then(|i| p.pieces.get(i)).map(|x| x.file_index)
}

pub fn track_text(shown: &Shown) -> String {
    let c = &shown.track;
    let (h, t) = (&c.header, &c.track);
    let p = &t.placement;
    let mut o = String::new();
    let _ = writeln!(
        o,
        "{}: {} by {}",
        t.source.name(),
        h.track_name.shown(),
        h.author_name.shown()
    );
    let _ = writeln!(
        o,
        "  type:        {}   environment: {}   time of day: {}   laps: {}",
        kind(h),
        environment(h),
        t.table.time_of_day.name(),
        c.laps
    );
    let _ = writeln!(
        o,
        "  difficulty:  {}   last saved: {}",
        h.difficulty().map_or("unknown", |d| d.name()),
        h.date.text().unwrap_or_else(|| "not set".to_owned())
    );
    let goals = if h.is_platform {
        let r = &h.retries;
        format!(
            "retries: author's best {}, gold {}, silver {}, bronze {}",
            retries(r.author),
            retries(r.gold),
            retries(r.silver),
            retries(r.bronze)
        )
    } else {
        let t = &h.times;
        format!(
            "author {}, gold {}, silver {}, bronze {}",
            time(t.author),
            time(t.gold),
            time(t.silver),
            time(t.bronze)
        )
    };
    let _ = writeln!(o, "  goals:       {goals}");
    if c.is_raceable() {
        let _ = writeln!(
            o,
            "  Start, finish and checkpoints are as the editor wants them, and the author has finished it"
        );
    } else {
        let _ = writeln!(o, "  Before it can be raced to the end:");
        for m in &c.missing {
            let _ = writeln!(o, "    - {m}");
        }
    }
    let notes = c.notes.iter().map(Note::to_string);
    for n in shown.slot_notes.iter().cloned().chain(notes) {
        let _ = writeln!(o, "  Note: {n}");
    }
    match (&t.start, start_index(c)) {
        (Some(s), Some(i)) => {
            let _ = writeln!(o, "Start: piece {}, car at {}", i, v3(s.drop.point));
        }
        _ => {
            let _ = writeln!(o, "Start: none");
        }
    }
    let _ = writeln!(
        o,
        "Checkpoints: {}   finish lines: {}",
        p.checkpoints.len(),
        p.finish.len()
    );
    let _ = writeln!(
        o,
        "Pieces: {} (as stored: number, id, quarter turns, cell; position in world units, model, roles)",
        p.pieces.len()
    );
    for x in &p.pieces {
        let [a, b, c] = x.cell;
        let roles: Vec<&str> = x.roles.iter().map(|r| r.name()).collect();
        let line = format!(
            "  {:>3} {:>4} {:>2}  {:<9} {:<34} {:<34} {}",
            x.file_index,
            x.id,
            x.rotation,
            format!("{a},{b},{c}"),
            v3(x.position),
            x.model,
            roles.join(",")
        );
        let _ = writeln!(o, "{}", line.trim_end());
    }
    o
}

pub fn track_json(shown: &Shown, names: bool) -> String {
    let c = &shown.track;
    let t = &c.track;
    let p = &t.placement;
    let start = t.start.as_ref().map(|s| {
        object(&[
            ("stored_index", or_null(start_index(c))),
            ("position_raw", numbers(&s.drop.point)),
            ("direction_raw", numbers(&s.point.direction)),
        ])
    });
    let pieces: Vec<String> = p
        .pieces
        .iter()
        .map(|x| {
            let roles: Vec<&str> = x.roles.iter().map(|r| r.name()).collect();
            object(&[
                ("stored_index", x.file_index.to_string()),
                ("id", x.id.to_string()),
                ("quarter_turns", x.rotation.to_string()),
                ("cell", numbers(&x.cell)),
                ("position_raw", numbers(&x.position)),
                ("model", quoted(&x.model)),
                ("roles", texts(&roles)),
                ("checkpoint_number", or_null(x.checkpoint_number)),
            ])
        })
        .collect();
    let fields = [
        ("source", quoted(&t.source.name())),
        ("header", header_json(&c.header, names)),
        ("shown_time_of_day", quoted(t.table.time_of_day.name())),
        ("laps", c.laps.to_string()),
        ("missing", texts(&c.missing)),
        ("slot_notes", texts(&shown.slot_notes)),
        ("notes", texts(&c.notes)),
        ("start", or_null(start)),
        ("checkpoints", p.checkpoints.len().to_string()),
        ("finish_lines", p.finish.len().to_string()),
        ("pieces", format!("[\n  {}\n ]", pieces.join(",\n  "))),
    ];
    let v: Vec<String> = fields
        .iter()
        .map(|(k, v)| format!("{}: {v}", quoted(k)))
        .collect();
    format!("{{{}}}\n", v.join(",\n "))
}
