//! `tmds saves show|track|packed`: the custom tracks of a save file (`docs/formats/save.md`,
//! `docs/formats/custom-tracks.md`). `tmds saves add-track|remove-track`: copies of a save (`docs/studio/into-the-game.md`).
//! Files that are there are only read; a copy is always a new one.
//!
//! A save holds personal data. Messages never name the file's path, which can contain the visitor's name, and JSON holds
//! track and author names only when asked for them.

use std::cell::Cell;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{Read as _, Seek};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use clap::error::{ContextKind, ContextValue, ErrorKind};
use tmds_core::custom::{
    CustomError, CustomTrack, GameName, MAX_PACKED_LEN, Missing, NameProblem, NewTrack, Note,
    PackedTrack, Problem, RetryGoals, SavedDate, StoredName, TimeGoals, TrackHeader,
};
use tmds_core::lua::fx32_decimal;
use tmds_core::rom::Rom;
use tmds_core::save::{Check, Container, CopyError, MAX_FILE_LEN, SaveCopy, SaveFile, Slot};
use tmds_core::tracks::{CustomSource, GameMemory, PlaceOptions, TimeOfDay, TrackLibrary};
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
         tmds saves packed <ROM> <FILE>\n  \
         tmds saves add-track <ROM> <SAVE> --out <NEW> (--packed <FILE> | --from-save <SAVE> --from-slot <SLOT>)\n  \
         tmds saves remove-track <SAVE> <SLOT> --out <NEW>\n\nSlots are numbered 0 to 59. For more, try 'tmds saves --help'."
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
    place_and(rom, source, track, time, |placed, _, _| Ok(placed))
}

/// Places a track, and goes on with the ROM's files at hand.
fn place_and<T>(
    rom: &Path,
    source: CustomSource,
    track: &PackedTrack,
    time: Option<TimeOfDay>,
    then: impl FnOnce(CustomTrack, &TrackLibrary, &Vfs<'_>) -> Result<T>,
) -> Result<T> {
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
    let placed = CustomTrack::load(&lib, &vfs, source, track, time, options)?;
    then(placed, &lib, &vfs)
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
    /// The track: a file that holds nothing but the packed track. Such files cannot be recognised: only use this when you know that
    /// it is one.
    #[arg(
        long,
        value_name = "FILE",
        required_unless_present = "from_save",
        conflicts_with = "from_save"
    )]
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

/// A person's own save, of which a copy is made. It is only read, at the beginning and once more at the end.
struct OwnSave<'a> {
    path: &'a Path,
    bytes: Vec<u8>,
    copy: SaveCopy,
}

/// So long after the save was written somebody may still be playing.
const JUST_NOW: Duration = Duration::from_secs(10 * 60);

impl<'a> OwnSave<'a> {
    fn open(path: &'a Path) -> Result<Self> {
        let bytes = read(path, "the save file", MAX_FILE_LEN)?;
        let copy = SaveCopy::open(&bytes)?;
        Ok(Self { path, bytes, copy })
    }

    /// Stores the finished copy. Returns what the person should know about it and do with it.
    fn store(&self, out: &Path) -> Result<String> {
        let file = self.copy.finish()?;
        let still = || unchanged(self.path, &self.bytes);
        // Once before there is a file, and once more when it is written.
        still()?;
        write_new(out, &file, &still)?;
        Ok(self.what_now(out))
    }

    fn what_now(&self, out: &Path) -> String {
        let mut o = String::new();
        for n in self.copy.notes() {
            let _ = writeln!(o, "Note: {n}");
        }
        let ending = match self.copy.container() {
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
        let written = std::fs::metadata(self.path).and_then(|m| m.modified());
        let age = written.ok().and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a < JUST_NOW) {
            let _ = writeln!(
                o,
                "Warning: your save was written only minutes ago. If the game is still running, close it and make the copy again"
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
}

/// Whether the save is still what was read of it.
fn unchanged(path: &Path, bytes: &[u8]) -> Result<()> {
    if read(path, "the save file", MAX_FILE_LEN)? == bytes {
        return Ok(());
    }
    Err(
        "your save was changed while the copy was made. Close the game, then make the copy again"
            .into(),
    )
}

/// On Windows `my.sav:x` is not a file of its own but a hidden part of `my.sav`, which can be the person's own save.
fn check_out(out: &Path) -> Result<()> {
    let hidden =
        |c: Component<'_>| matches!(c, Component::Normal(n) if n.to_string_lossy().contains(':'));
    if cfg!(windows) && out.components().any(hidden) {
        return Err("--out: a file's name cannot have a colon".into());
    }
    Ok(())
}

/// `tmds saves add-track`. What to tell when it has worked.
pub fn add_track(a: &AddTrack) -> Result<String> {
    let time = a.time_of_day.as_deref().map(time_of_day).transpose()?;
    let date = date(a.date.as_deref())?;
    let author = a.author.as_deref();
    let author = author.map(|t| game_name(t, "--author", true)).transpose()?;
    check_out(&a.out)?;
    // Everything that can be wrong without the ROM comes first.
    let mut save = OwnSave::open(&a.save)?;
    let (source, mut track) = match (&a.packed, &a.from_save, a.from_slot) {
        (Some(file), ..) => (CustomSource::PackedFile, read_packed(file)?),
        (None, Some(file), Some(slot)) => {
            let other = open(file).map_err(|e| format!("the save the track is from: {e}"))?;
            let track = other.track(slot);
            let track = track.map_err(|e| format!("--from-slot {slot}: {e}"))?;
            (CustomSource::Slot(slot), track.clone())
        }
        // clap asks for one of them.
        _ => return Err("the track is missing: --packed, or --from-save with --from-slot".into()),
    };
    if time.is_some() {
        track.header.time_of_day = time;
    }
    let name = match &a.name {
        Some(n) => game_name(n, "--name", true)?,
        None => game_name(track.header.track_name.text(), "the track's name", false)
            .map_err(|e| format!("{e}. Give it another one with --name"))?,
    };

    place_and(&a.rom, source, &track, None, |placed, lib, vfs| {
        let p = &placed.track.placement;
        if p.has_block_without_shape() {
            return Err("more than nine blocks of one kind are around one of theirs. The game cannot load that".into());
        }
        let new = NewTrack::of_packed(&track, &lib.catalog, name, author, date)?;
        let is_unread = Cell::new(false);
        let size = |path: &str| {
            vfs.read_path(path).map_or_else(
                |_| {
                    is_unread.set(true);
                    0
                },
                |b| b.len(),
            )
        };
        let memory = p.game_memory(&size);
        if is_unread.get() {
            return Err("a file of the game that the track needs cannot be read".into());
        }
        let before = a.replace.and_then(|slot| save.copy.track_at(slot));
        let slot = match a.replace {
            Some(slot) => save.copy.replace(slot, &new).map(|()| slot),
            None => save.copy.add(&new),
        };
        let slot = slot.map_err(copy_error)?;
        let what_now = save.store(&a.out)?;

        let mut o = String::new();
        // A name that nobody has typed here is out of a file.
        let called = a.name.as_ref().map_or("The track", |_| new.name.text());
        let _ = writeln!(
            o,
            "{called} is in slot {slot} of the new file: {} blocks, {}",
            new.pieces.len(),
            new.environment.name()
        );
        if let Some(t) = before {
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
        let had_goals = track.header.has_author_run();
        o.push_str(&where_it_is(&new, had_goals, &placed.missing, memory));
        Ok(o + &what_now)
    })
}

/// Where the track is in the game, and what may go wrong there.
fn where_it_is(
    track: &NewTrack,
    had_goals: bool,
    missing: &[Missing],
    memory: GameMemory,
) -> String {
    let mut o = String::new();
    if track.is_driven() {
        let _ = writeln!(o, "In the game: Solo, Custom");
    } else {
        let _ = writeln!(
            o,
            "In the game: Editor, Load. Drive it to the finish there, without cheats, and save it; then it is under Solo, Custom, too"
        );
    }
    let lacks: Vec<String> = missing
        .iter()
        .filter(|m| **m != Missing::AuthorRun)
        .map(Missing::to_string)
        .collect();
    if !lacks.is_empty() {
        let _ = writeln!(o, "Before that is possible: {}", lacks.join("; "));
        if had_goals {
            let _ = writeln!(
                o,
                "Its goals were left out: as it is, nobody can have reached the finish"
            );
        }
    }
    if let Some(w) = memory.warning(track.is_driven()) {
        let _ = writeln!(o, "Warning: {w}");
    }
    o
}

/// `tmds saves remove-track`.
pub fn remove_track(save: &Path, slot: u8, out: &Path) -> Result<String> {
    check_out(out)?;
    let mut save = OwnSave::open(save)?;
    save.copy.remove(slot)?;
    let what_now = save.store(out)?;
    Ok(format!(
        "Slot {slot} of the new file is free. As when the game deletes a track, its bytes are still in there until another \
         track is saved in that slot\n{what_now}"
    ))
}

/// A file that was made a moment ago and is still open.
trait NewFile: std::io::Read + std::io::Write + Seek {
    /// Waits until all of it is on the disk.
    fn sync(&mut self) -> std::io::Result<()>;
    /// Takes everything out of it.
    fn empty(&mut self) -> std::io::Result<()>;
}

impl NewFile for File {
    fn sync(&mut self) -> std::io::Result<()> {
        self.sync_all()
    }

    fn empty(&mut self) -> std::io::Result<()> {
        self.set_len(0)?;
        self.sync_all()
    }
}

/// Makes a file that is not there yet. Nothing that exists is ever opened for writing. On Windows nobody else can write to it, rename or delete it
/// as long as it is open here.
fn create_new(path: &Path) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(windows)]
    {
        const FILE_SHARE_READ: u32 = 1;
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, FILE_SHARE_READ);
    }
    options.open(path)
}

/// Stores a file that is not there yet and reads it again. `still`: whether it is still wanted then.
fn write_new(path: &Path, bytes: &[u8], still: &dyn Fn() -> Result<()>) -> Result<()> {
    let mut file = create_new(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => {
            "--out: there is something of that name already, and nothing is ever overwritten"
                .to_owned()
        }
        _ => format!("--out: {e}"),
    })?;
    fill(&mut file, bytes, still)
}

/// Writes a new file and reads it back **through the same handle**. If something is wrong, the file is emptied through it and stays there: by its
/// name one could hit a file that somebody else has put there meanwhile.
fn fill(file: &mut impl NewFile, bytes: &[u8], still: &dyn Fn() -> Result<()>) -> Result<()> {
    let mut store = || -> std::io::Result<bool> {
        file.write_all(bytes)?;
        file.sync()?;
        file.rewind()?;
        let mut there = Vec::with_capacity(bytes.len() + 1);
        file.take(bytes.len() as u64 + 1).read_to_end(&mut there)?;
        Ok(there == bytes)
    };
    let problem = match store() {
        Ok(true) => match still() {
            Ok(()) => return Ok(()),
            Err(e) => e.to_string(),
        },
        Ok(false) => "the new file is not what was written".to_owned(),
        Err(e) => format!("the new file could not be written: {e}"),
    };
    let left = match file.empty() {
        Ok(()) => "The new file is no good and was emptied; you can delete it",
        Err(_) => "The new file is no good: don't use it, delete it",
    };
    Err(format!("{problem}. {left}. Your own save was not changed by this").into())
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A disk that gives back something else than what was written, or fails, and what others try to do with the file meanwhile.
    struct Bad<'a> {
        file: File,
        path: &'a Path,
        what: &'static str,
    }

    impl std::io::Read for Bad<'_> {
        fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
            if cfg!(windows) {
                let write = std::fs::OpenOptions::new().write(true).open(self.path);
                assert!(write.is_err(), "somebody else can write to it");
                assert!(std::fs::remove_file(self.path).is_err());
                assert!(std::fs::rename(self.path, self.path.with_extension("x")).is_err());
            }
            let n = self.file.read(to)?;
            match self.what {
                "read" => Err(std::io::Error::other("a bad disk")),
                "other" if n > 0 => {
                    to[0] ^= 1;
                    Ok(n)
                }
                _ => Ok(n),
            }
        }
    }

    impl std::io::Write for Bad<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let n = self.file.write(&bytes[..bytes.len().min(100)])?;
            if self.what == "write" {
                return Err(std::io::Error::other("a full disk"));
            }
            Ok(n)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.file.flush()
        }
    }

    impl Seek for Bad<'_> {
        fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
            self.file.seek(to)
        }
    }

    impl NewFile for Bad<'_> {
        fn sync(&mut self) -> std::io::Result<()> {
            NewFile::sync(&mut self.file)
        }

        fn empty(&mut self) -> std::io::Result<()> {
            if self.what == "stuck" {
                return Err(std::io::Error::other("a bad disk"));
            }
            NewFile::empty(&mut self.file)
        }
    }

    fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tmds-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        dir
    }

    #[test]
    fn a_copy_that_is_no_good_is_emptied_and_never_deleted() {
        let dir = folder("no-good");
        let bytes: Vec<u8> = (0..1000u32).map(|k| k as u8).collect();
        let good = || Ok(());
        let changed = || Err("your save was changed".into());
        for (what, still, says) in [
            (
                "read",
                &good as &dyn Fn() -> Result<()>,
                "could not be written: a bad disk. The new file is no good and was emptied",
            ),
            (
                "write",
                &good,
                "could not be written: a full disk. The new file is no good and was emptied",
            ),
            (
                "other",
                &good,
                "is not what was written. The new file is no good and was emptied",
            ),
            (
                "nothing",
                &changed,
                "your save was changed. The new file is no good and was emptied",
            ),
            (
                "stuck",
                &changed,
                "your save was changed. The new file is no good: don't use it",
            ),
        ] {
            let path = dir.join(format!("{what}.sav"));
            let file = create_new(&path).expect("a new file");
            let mut bad = Bad {
                file,
                path: &path,
                what,
            };
            let error = fill(&mut bad, &bytes, still).expect_err(what).to_string();
            assert!(error.contains(says), "{what}: {error}");
            drop(bad);
            let len = std::fs::metadata(&path).expect("it is still there").len();
            assert_eq!(len, if what == "stuck" { 1000 } else { 0 }, "{what}");
            // It is in nobody's way, but it is not written a second time either.
            let again = write_new(&path, &bytes, &good).expect_err(what);
            assert!(again.to_string().contains("nothing is ever overwritten"));
        }
        // A disk that takes little at a time is a good one.
        let path = dir.join("less.sav");
        let file = create_new(&path).expect("a new file");
        let mut slow = Bad {
            file,
            path: &path,
            what: "nothing",
        };
        fill(&mut slow, &bytes, &good).expect("a good file");
        drop(slow);
        assert!(std::fs::read(&path).expect("a file") == bytes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_that_changes_meanwhile_is_noticed() {
        let dir = folder("changes");
        let path = dir.join("a.sav");
        std::fs::write(&path, [1, 2, 3]).expect("a file");
        assert!(unchanged(&path, &[1, 2, 3]).is_ok());
        for other in [&[1, 2, 4][..], &[1, 2], &[1, 2, 3, 4], &[]] {
            std::fs::write(&path, other).expect("a file");
            let e = unchanged(&path, &[1, 2, 3])
                .expect_err("changed")
                .to_string();
            assert!(e.contains("Close the game, then make the copy again"));
        }
        std::fs::remove_file(&path).expect("a file");
        assert!(unchanged(&path, &[1, 2, 3]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
