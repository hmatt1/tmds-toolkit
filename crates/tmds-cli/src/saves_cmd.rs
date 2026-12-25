//! `tmds saves show|track|packed`: the custom tracks of a save file (`docs/formats/save.md`,
//! `docs/formats/custom-tracks.md`). `tmds saves add-track|remove-track`: copies of a save (`docs/studio/into-the-game.md`).
//! Files that are there are only read; a copy is always a new one.
//!
//! A save holds personal data. Messages never name the file's path, which can contain the visitor's name, and JSON holds
//! track and author names only when asked for them.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::error::{ContextKind, ContextValue, ErrorKind};
use tmds_core::build::shared::GameTrack;
use tmds_core::cars::CarLibrary;
use tmds_core::custom::{
    CustomError, CustomTrack, GameName, MAX_PACKED_LEN, Missing, NameProblem, Named, Note,
    PackedTrack, Problem, Ready, RetryGoals, SavedDate, StoredName, TimeGoals, TrackHeader,
};
use tmds_core::lua::fx32_decimal;
use tmds_core::rom::Rom;
use tmds_core::save::{Check, Container, CopyError, MAX_FILE_LEN, SaveFile, Slot};
use tmds_core::tracks::{CustomSource, PlaceOptions, TimeOfDay, TrackLibrary};
use tmds_core::vfs::Vfs;
use tmds_files::{NewFileError, OwnSave, StoreError, Written, read};
use tmds_session::build::{
    BlockKit, DrivenHere, ForASave, GameFiles, MAX_SHARED_FILE, can_be_read,
};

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
         tmds saves packed <ROM> <FILE>\n  \
         tmds saves add-track <ROM> <SAVE> --out <NEW> (--track <FILE.tmdstrack> | --packed <FILE> | --from-save <SAVE> --from-slot <SLOT>)\n  \
         tmds saves remove-track <SAVE> <SLOT> --out <NEW>\n\nSlots are numbered 0 to 59. For more, try 'tmds saves --help'."
    )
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
    check(source, track, time)?;
    with_game(rom, |lib, vfs| {
        let options = PlaceOptions::default();
        Ok(CustomTrack::load(&lib, vfs, source, track, time, options)?)
    })
}

/// What is wrong with the track itself.
fn check(source: CustomSource, track: &PackedTrack, time: Option<TimeOfDay>) -> Result<()> {
    track.table(&source.name(), time).map_err(|e| match &e {
        CustomError::Refused { problems, .. } if problems == &[Problem::TimeOfDay] => {
            format!("{e} (pick one with --time-of-day: rise, day or set)")
        }
        _ => e.to_string(),
    })?;
    Ok(())
}

/// The ROM's files.
fn with_game<T>(rom: &Path, then: impl FnOnce(TrackLibrary, &Vfs<'_>) -> Result<T>) -> Result<T> {
    let data = read(rom, "the ROM", tmds_core::rom::SUPPORTED_SIZE)?;
    // The error's own details are bytes of the file, which can be a save given in the ROM's place.
    let rom = Rom::open(&data)
        .map_err(|_| "the file given as the ROM is not the supported one, TrackMania DS (USA)")?;
    let vfs = Vfs::from_rom(&rom)?;
    then(TrackLibrary::from_rom(&rom, &vfs)?, &vfs)
}

// ---- add-track, remove-track ----

#[derive(clap::Args)]
pub struct AddTrack {
    rom: PathBuf,
    /// The save to begin with. It is only read.
    save: PathBuf,
    /// The new file. It must not be there yet. DeSmuME's saves end in .dsv, all others in .sav.
    #[arg(long)]
    out: PathBuf,
    /// The track: one that you have built in the toolkit, or that somebody has shared with you, as a .tmdstrack file. Your best time goes along if it was driven in one go on the
    /// track as it is.
    #[arg(
        long,
        value_name = "FILE",
        required_unless_present_any = ["packed", "from_save"],
        conflicts_with_all = ["packed", "from_save"]
    )]
    track: Option<PathBuf>,
    /// The track: a file that holds nothing but the packed track. Such files cannot be recognised: only use this when you know that
    /// it is one.
    #[arg(long, value_name = "FILE", conflicts_with = "from_save")]
    packed: Option<PathBuf>,
    /// The track: one of another save, or of the same.
    #[arg(long, value_name = "SAVE", requires = "from_slot")]
    from_save: Option<PathBuf>,
    /// Its slot there.
    #[arg(long, value_name = "SLOT", requires = "from_save", value_parser = clap::value_parser!(u8).range(0..60))]
    from_slot: Option<u8>,
    /// Its name in the game: 1 to 10 capital letters, digits, spaces, ' ! , . ? and accented capitals. Without this it keeps the one
    /// it has.
    #[arg(long)]
    name: Option<String>,
    /// The author the game shows, with the same letters. Without this there is none. The game puts the profile's name there when the
    /// track is saved in its editor.
    #[arg(long)]
    author: Option<String>,
    /// Put it in the place of the track in this slot, instead of the first free one.
    #[arg(long, value_name = "SLOT", value_parser = clap::value_parser!(u8).range(0..60))]
    replace: Option<u8>,
    /// Another time of day than the track's own: rise, day or set.
    #[arg(long)]
    time_of_day: Option<String>,
    /// The date the game shows: "2026-12-24 11:05". Without this it is now, in UTC.
    #[arg(long)]
    date: Option<String>,
}

/// A name for the game. What was typed may be said again, what a file holds may not.
fn game_name(text: &str, option: &str, typed: bool) -> Result<GameName> {
    GameName::new(text).map_err(|e| {
        let mut out = format!("{option}: {e}");
        if matches!(e, NameProblem::Character(_)) {
            out.push_str(
                ". It has capital letters, also accented ones, digits, spaces and ' ! , . ?",
            );
        }
        if let Some(near) = GameName::suggest(text).filter(|_| typed) {
            let _ = write!(out, ". Near to it: {}", near.text());
        }
        out.into()
    })
}

fn date(text: Option<&str>) -> Result<SavedDate> {
    if let Some(t) = text {
        return SavedDate::parse(t)
            .ok_or_else(|| "--date looks like this: \"2026-12-24 11:05\"".into());
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let seconds = now.ok().and_then(|d| i64::try_from(d.as_secs()).ok());
    seconds
        .and_then(SavedDate::at)
        .ok_or_else(|| "this computer's clock is not right: give the date with --date".into())
}

fn copy_error(e: CopyError) -> String {
    match e {
        CopyError::NameTaken(slot) => format!(
            "{e}. Put yours in its place with --replace {slot}, or give yours another name with --name"
        ),
        CopyError::Full => format!("{e}. Put yours in the place of another one with --replace"),
        e => e.to_string(),
    }
}

fn store_error(e: StoreError) -> String {
    match e {
        StoreError::Copy(e) => copy_error(e),
        StoreError::NewFile(e @ NewFileError::NoGood { .. }) => {
            format!("{e}. Your own save was not changed by this")
        }
        StoreError::NewFile(e) => format!("--out: {e}"),
        e => e.to_string(),
    }
}

/// What the person should know about the copy that was stored, and do with it.
fn what_now(save: &OwnSave, out: &Path) -> String {
    let mut o = String::new();
    for n in save.copy.notes() {
        let _ = writeln!(o, "Note: {n}");
    }
    let ending = match save.copy.container() {
        Container::Raw => "sav",
        Container::Desmume => "dsv",
    };
    if !out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ending))
    {
        let _ = writeln!(
            o,
            "Warning: the new file is of the same kind as your save, and such a file ends in .{ending}"
        );
    }
    let when = match save.written() {
        Written::LongAgo => None,
        Written::JustNow => Some("your save was written only minutes ago"),
        Written::NoTelling => Some(
            "your save's date is in the future or missing, so it may have been written just now",
        ),
    };
    if let Some(when) = when {
        let _ = writeln!(
            o,
            "Warning: {when}. If the game is still running, close it and make the copy again"
        );
    }
    let _ = write!(
        o,
        "The new file was read again, and all else in it is as before. Your own save was not changed.\n\n\
         Now, with the game closed:\n  \
         1. Rename your old save, to \"game old.{ending}\" for example, and keep it.\n  \
         2. Put the new file where it was, with the name it had.\n  \
         3. Start the game anew. Don't load a save state from before: your old save is in it.\n\
         On a flash card: eject the card properly before you take it out.\n\n\
         The new file holds all that your save does, also the names of all players. Think of that before you pass it on.\n"
    );
    o
}

/// `tmds saves add-track`. What to tell when it has worked.
pub fn add_track(a: &AddTrack) -> Result<String> {
    let time = a.time_of_day.as_deref().map(time_of_day).transpose()?;
    let date = date(a.date.as_deref())?;
    let author = a.author.as_deref();
    let author = author.map(|t| game_name(t, "--author", true)).transpose()?;
    // Everything that can be wrong without the ROM comes first.
    let mut save = OwnSave::open(&a.save).map_err(store_error)?;
    let typed = a.name.as_deref();
    let typed = typed.map(|n| game_name(n, "--name", true)).transpose()?;
    if let Some(file) = &a.track {
        let bytes = read(file, "the track", MAX_SHARED_FILE)?;
        can_be_read(&bytes).map_err(|e| format!("--track: {}", e.message))?;
        return with_game(&a.rom, |library, vfs| {
            let (kit, mut track, called) = built(library, vfs, &bytes)?;
            if time.is_some() {
                track.packed.header.time_of_day = time;
            }
            let name = typed.or_else(|| GameName::suggest(&called));
            let name = name
                .ok_or("the track has no name that the game could have. Give it one with --name")?;
            let named = Named { name, author, date };
            let source = CustomSource::PackedFile;
            let ready = Ready::new(kit.library(), vfs, source, &track.packed, named, &[])?;
            put(a, &mut save, &ready, Some(track.driven))
        });
    }
    let (source, mut track) = match (&a.packed, &a.from_save, a.from_slot) {
        (Some(file), ..) => (CustomSource::PackedFile, read_packed(file)?),
        (None, Some(file), Some(slot)) => {
            let other = open(file).map_err(|e| format!("the save the track is from: {e}"))?;
            let track = other.track(slot);
            let track = track.map_err(|e| format!("--from-slot {slot}: {e}"))?;
            (CustomSource::Slot(slot), track.clone())
        }
        // clap asks for one of them.
        _ => {
            return Err(
                "the track is missing: --track, or --packed, or --from-save with --from-slot"
                    .into(),
            );
        }
    };
    if time.is_some() {
        track.header.time_of_day = time;
    }
    let name = match typed {
        Some(n) => n,
        None => game_name(track.header.track_name.text(), "the track's name", false)
            .map_err(|e| format!("{e}. Give it another one with --name"))?,
    };
    check(source, &track, None)?;
    with_game(&a.rom, |library, vfs| {
        let named = Named { name, author, date };
        let ready = Ready::new(&library, vfs, source, &track, named, &[])?;
        put(a, &mut save, &ready, None)
    })
}

/// A track of the builder out of its file, and what it is called there.
fn built(
    library: TrackLibrary,
    vfs: &Vfs<'_>,
    bytes: &[u8],
) -> Result<(BlockKit, ForASave, String)> {
    // Without the puzzles a friend's solution of one would be read as a race of its own.
    let puzzles = library.puzzles(vfs);
    let kit = BlockKit::new(Arc::new(library)).with_puzzles(puzzles);
    // One that somebody has shared can go on from a track of the game.
    kit.set_games_tracks(GameTrack::all(vfs)?);
    // The few that lie below hills of somebody's own, which are made to be checked.
    let shapes = vfs.files().map(|n| vfs.index().path(n));
    let shapes = shapes.filter(|p| p.to_ascii_lowercase().ends_with(".hzc"));
    let shapes: HashMap<String, Vec<u8>> = match tmds_session::build::has_own(bytes) {
        true => shapes
            .filter_map(|p| Some((p.to_ascii_lowercase(), vfs.read_path(&p).ok()?.into_owned())))
            .collect(),
        false => HashMap::new(),
    };
    let kit = kit.with_files(Box::new(move |path| {
        let file = shapes.get(&path.to_ascii_lowercase()).cloned();
        file.ok_or_else(|| "the game has no such file".to_owned())
    }));
    let said = |e: tmds_session::Error| format!("--track: {}", e.message);
    let (track, record) = kit.read_with_times(bytes).map_err(said)?;
    let cars = CarLibrary::from_vfs(vfs)?;
    let game = GameFiles { vfs, cars: &cars };
    let ready = kit.for_a_save(&track, &record, game).map_err(said)?;
    Ok((kit, ready, track.name.to_string()))
}

/// Puts a track into the copy and stores that. `driven`: whether somebody has driven it here, of one of the builder's.
fn put(
    a: &AddTrack,
    save: &mut OwnSave,
    ready: &Ready,
    driven: Option<DrivenHere>,
) -> Result<String> {
    let new = &ready.track;
    let before = a.replace.and_then(|slot| save.copy.track_at(slot));
    let slot = match a.replace {
        Some(slot) => save.copy.replace(slot, new).map(|()| slot),
        None => save.copy.add(new),
    };
    let slot = slot.map_err(copy_error)?;
    save.store(&a.out).map_err(store_error)?;

    let mut o = String::new();
    // A name that nobody has typed here is out of a file.
    let called = a.name.as_ref().map_or("The track", |_| new.name.text());
    let _ = writeln!(
        o,
        "{called} is in slot {slot} of the new file: {} blocks, {}",
        new.pieces.len(),
        new.environment.name()
    );
    match before {
        Some(t) => {
            let date = t
                .date
                .text()
                .map_or_else(String::new, |d| format!(", saved {d}"));
            let _ = writeln!(
                o,
                "It took the place of a track of {} blocks{date}",
                t.blocks
            );
        }
        None if a.replace.is_some() => {
            let _ = writeln!(o, "It took the place of a track that cannot be read");
        }
        None => {}
    }
    o.push_str(&where_it_is(ready, driven));
    Ok(o + &what_now(save, &a.out))
}

/// Where the track is in the game, and what may go wrong there.
fn where_it_is(ready: &Ready, driven: Option<DrivenHere>) -> String {
    let mut o = String::new();
    if ready.track.is_driven() {
        if let Some(driven) = driven {
            let _ = writeln!(o, "{}", driven.says());
        }
        let _ = writeln!(o, "In the game: Solo, Custom");
    } else {
        // One that lacks something says that below.
        if let Some(driven) = driven.filter(|d| *d != DrivenHere::Yes && ready.missing.is_empty()) {
            let _ = writeln!(o, "{}", driven.says());
        }
        let _ = writeln!(
            o,
            "In the game: Editor, Load. Drive it to the finish there, without cheats, and save it; then it is under Solo, Custom, too"
        );
    }
    if !ready.missing.is_empty() {
        let lacks: Vec<String> = ready.missing.iter().map(Missing::to_string).collect();
        let _ = writeln!(o, "Before that is possible: {}", lacks.join("; "));
        if ready.has_lost_goals {
            let _ = writeln!(
                o,
                "Its goals were left out: as it is, nobody can have reached the finish"
            );
        }
    }
    if let Some(w) = ready.warning() {
        let _ = writeln!(o, "Warning: {w}");
    }
    o
}

/// `tmds saves remove-track`.
pub fn remove_track(save: &Path, slot: u8, out: &Path) -> Result<String> {
    let mut save = OwnSave::open(save).map_err(store_error)?;
    save.copy.remove(slot)?;
    save.store(out).map_err(store_error)?;
    let what_now = what_now(&save, out);
    Ok(format!(
        "Slot {slot} of the new file is free. As when the game deletes a track, its bytes are still in there until another \
         track is saved in that slot\n{what_now}"
    ))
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
