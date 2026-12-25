//! `tmds gbx check`: how much of a track of TrackMania Nations Forever there is here (`docs/studio/tmnf-import.md` 6). It reads and counts, and writes nothing. `tmds gbx open` makes a track
//! for the builder out of one (8).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use serde_json::{Value, json};
use tmds_core::build::{Fits, MOST_FOLLOWED};
use tmds_core::gbx::{self, Challenge};
use tmds_core::nations::{
    self, Converted, Counted, Gap, Here, Kind, Left, MOST_BLOCKS, RoadFound, Turns,
};
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{GRID_SIZE, TrackLibrary};
use tmds_core::vfs::Vfs;
use tmds_session::build::{BlockKit, TrackFromFile};

use tmds_models::into_game::shown;

use crate::blocks_cmd::read;
use crate::writing::Writer;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// So many files are read in one go, and folders are looked into so deep.
const MOST_FILES: usize = 10_000;
const DEEPEST: usize = 8;
/// Which way blocks look is worked out from so many tracks at most. That is far more than it takes.
const MOST_TO_LEARN: usize = 1000;
/// So much memory all tracks together may take, in bytes. Ten thousand usual ones take half of it.
const MOST_AT_ONCE: usize = 1 << 30;
/// So many names are listed of each kind, in what people read.
const NAMES: usize = 5;

#[derive(clap::Args)]
pub struct CheckArgs {
    /// Tracks, files like `Hills.Challenge.Gbx`. Of a folder all files that end so, also in the folders in it. They are only read.
    #[arg(required = true, value_name = "FILE")]
    files: Vec<PathBuf>,
    /// Your ROM of the DS game. `TMDS_GAME` can name it instead. With it the size is exact, and it is said how far the road goes.
    #[arg(long, value_name = "ROM")]
    game: Option<PathBuf>,
    /// Print JSON instead of text, without the names of tracks and people.
    #[arg(long)]
    json: bool,
    /// Put the names of the tracks and of those who built them into the JSON. Others have written them.
    #[arg(long, requires = "json")]
    names: bool,
}

#[derive(clap::Args)]
pub struct OpenArgs {
    /// The track, a file like `Hills.Challenge.Gbx`. It is only read.
    #[arg(value_name = "FILE")]
    file: PathBuf,
    /// Your ROM of the DS game, which has the blocks. `TMDS_GAME` can name it instead.
    #[arg(long, value_name = "ROM")]
    game: Option<PathBuf>,
    /// The new file, like `Hills.tmdstrack`. It must not be there yet. Without it nothing is written.
    #[arg(short, long, value_name = "TRACK")]
    output: Option<PathBuf>,
    /// Which part of a track that is too large, from 1 on.
    #[arg(long, default_value_t = 1)]
    part: usize,
    /// Put the nearest block wherever one of this name is missing, like `StadiumRoadDirt`. It drives differently. Can be said several times.
    #[arg(long, value_name = "BLOCK")]
    close: Vec<String>,
    /// More tracks of that game, files or folders: they help to tell which way its blocks look.
    #[arg(long, value_name = "FILE", num_args = 1..)]
    with: Vec<PathBuf>,
    /// Print JSON instead of text, without the names of the track and its author.
    #[arg(long)]
    json: bool,
}

/// One file: what came of it.
struct Looked {
    file: String,
    track: std::result::Result<(Challenge, Option<Counted>), String>,
}

pub fn check(args: &CheckArgs) -> ExitCode {
    match look(args) {
        Ok((text, is_all_read)) => {
            // Whoever has seen enough can close the pipe.
            let _ = std::io::stdout().write_all(text.as_bytes());
            if is_all_read {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn the_game(named: Option<&PathBuf>) -> Result<Option<Vec<u8>>> {
    let known = std::env::var_os("TMDS_GAME").filter(|v| !v.is_empty());
    let named = named.cloned().or(known.map(PathBuf::from));
    let data = named.map(|p| read(&p, "your game file", 64 << 20));
    data.transpose()
}

pub fn open(args: &OpenArgs) -> ExitCode {
    match make(args) {
        Ok(text) => {
            let _ = std::io::stdout().write_all(text.as_bytes());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn make(args: &OpenArgs) -> Result<String> {
    let inputs = std::iter::once(&args.file)
        .chain(&args.game)
        .chain(&args.with);
    let writer = Writer::new(inputs.map(PathBuf::as_path));
    let writes = args.output.as_ref().map(|path| {
        // Never over anything: a track that somebody has built on since would be gone.
        match path.exists() {
            true => Err(format!(
                "{} is there already: name another file",
                clean(path)
            )),
            false => Ok((path, writer)),
        }
    });
    let writes = writes.transpose()?;
    let data = the_game(args.game.as_ref())?;
    let data =
        data.ok_or("the blocks are in your DS game: name it with --game ROM, or in TMDS_GAME")?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let library = TrackLibrary::from_rom(&rom, &vfs)?;
    let fits = Fits::from_game(&library, &vfs, Environment::Stadium)?;
    let kit = BlockKit::new(Arc::new(library));
    kit.set_fits(fits);
    let bytes = read(&args.file, "the file", gbx::MAX_FILE)?;
    let others = read_all(&files(&args.with)?, MOST_AT_ONCE)?;
    let others: Vec<Challenge> = others.into_iter().flatten().take(MOST_TO_LEARN).collect();
    let one = kit.look_at_nations(&bytes, &others)?;
    let told = one.told()?;
    let which = args
        .part
        .checked_sub(1)
        .ok_or("parts are counted from 1 on")?;
    let mut track = kit.part_of_nations(&one, which)?;
    let mut closed = Vec::new();
    for name in &args.close {
        let n = kit.close_gaps(&mut track, name)?;
        closed.push((name.as_str(), n));
    }
    let open = kit.open_gaps_of(&track);
    if let Some((path, writer)) = &writes {
        writer.write(path, &track.to_file())?;
    }
    if args.json {
        let mut out = serde_json::to_value(&told)?;
        // Others have written them.
        for theirs in ["name", "author"] {
            out.as_object_mut().map(|o| o.remove(theirs));
        }
        out["part"] = json!(args.part);
        out["written"] = json!(args.output.is_some());
        out["blocks_on_it"] = json!(track.track.layout.len());
        out["gaps"] = open
            .iter()
            .map(|g| json!({ "block": g.name, "kind": g.kind.code(), "cell": g.cell }))
            .collect();
        out["closed"] = closed
            .iter()
            .map(|(name, n)| json!({ "block": name, "count": n }))
            .collect();
        return Ok(format!("{out:#}\n"));
    }
    let converted = one.converted.as_ref().map_err(Clone::clone)?;
    Ok(what_came(args, &track, converted, &closed, &open))
}

fn what_came(
    args: &OpenArgs,
    track: &TrackFromFile,
    converted: &Converted,
    closed: &[(&str, usize)],
    open: &[Gap],
) -> String {
    let mut t = String::new();
    let is = &converted.counted;
    let by = track
        .author
        .as_deref()
        .map(|a| format!(", by {}", shown(a)));
    let _ = writeln!(t, "{}{}", shown(&track.track.name), by.unwrap_or_default());
    let on_it = plural(track.track.layout.len(), "block", "blocks");
    let _ = writeln!(
        t,
        "  {} of its {} fit here. {on_it} are on this track.",
        is.fit,
        plural(is.blocks, "block", "blocks")
    );
    let many = converted.parts.len();
    if !converted.has_room {
        let [x, y, z] = is.size;
        let _ = writeln!(
            t,
            "  It is too large: {x} x {z} squares and {}, with {}. There is room for {GRID_SIZE} x {GRID_SIZE}, {GRID_SIZE} rows and {MOST_BLOCKS} blocks.",
            plural(y as usize, "row", "rows"),
            plural(is.driven_on, "block", "blocks"),
        );
        let part = &converted.parts[args.part - 1];
        let what = match part.has_start {
            true => "the part that begins at the start".to_owned(),
            false => format!(
                "the part that begins after {} of the road. It has no start: put one there in the builder",
                plural(part.begins_after, "block", "blocks")
            ),
        };
        let _ = match many {
            1 => writeln!(
                t,
                "  This is {what}. The rest is too little for a part of its own."
            ),
            _ => writeln!(t, "  This is part {} of {many}, {what}.", args.part),
        };
        if converted.in_no_part > 0 {
            let n = plural(converted.in_no_part, "block is", "blocks are");
            let _ = writeln!(
                t,
                "  {n} in none of the parts: too few of them have room together."
            );
        }
    }
    for (name, n) in closed {
        let _ = writeln!(
            t,
            "  {} put where {} is missing. It drives differently.",
            plural(*n, "nearest block", "nearest blocks"),
            block(name)
        );
    }
    let mut kinds: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    open.iter()
        .for_each(|g| *kinds.entry((&g.name, g.kind.word())).or_default() += 1);
    for ((name, kind), n) in kinds {
        let _ = writeln!(
            t,
            "  Missing in {}: {name} ({kind}).",
            plural(n, "place", "places")
        );
    }
    if !converted.unsure_ways.is_empty() {
        let all = converted
            .unsure_ways
            .iter()
            .map(|(n, k)| format!("{} {k}", block(n)));
        let _ = writeln!(
            t,
            "  Which way these look is not certain: {}. Turn them in the builder if they are wrong.",
            all.collect::<Vec<_>>().join(", ")
        );
    }
    match &args.output {
        Some(p) => {
            let _ = writeln!(
                t,
                "Written: {}. Add it to the app to build on it. It is its author's work: keep it for yourself.",
                clean(p)
            );
        }
        None => {
            let _ = writeln!(
                t,
                "Nothing was written. With -o Hills.tmdstrack it becomes a track that you can add to the app."
            );
        }
    }
    t
}

fn look(args: &CheckArgs) -> Result<(String, bool)> {
    let data = the_game(args.game.as_ref())?;
    let known = data.as_deref().map(|data| {
        let rom = Rom::open(data)?;
        let vfs = Vfs::from_rom(&rom)?;
        let library = TrackLibrary::from_rom(&rom, &vfs)?;
        let fits = Fits::from_game(&library, &vfs, Environment::Stadium)?;
        Ok::<_, Box<dyn std::error::Error>>((library, fits))
    });
    let known = known.transpose()?;
    let here = known.as_ref().map(|(library, fits)| Here {
        catalog: &library.catalog,
        fits,
    });
    let files = files(&args.files)?;
    let tracks = read_all(&files, MOST_AT_ONCE)?;
    let known = here.map(|here| {
        let good = tracks.iter().filter_map(|t| t.as_ref().ok());
        let good = good.filter(|t| is_of_stadium(t)).take(MOST_TO_LEARN);
        (here, nations::turns(good, here))
    });
    let known = known.as_ref().map(|(here, turns)| (*here, turns));
    let looked = |(file, track): (&PathBuf, Read)| Looked {
        file: file.to_string_lossy().into_owned(),
        track: track.map(|t| {
            let counted = is_of_stadium(&t).then(|| nations::count(&t, known));
            (t, counted)
        }),
    };
    let all: Vec<Looked> = files.iter().zip(tracks).map(looked).collect();
    let is_all_read = all.iter().all(|l| l.track.is_ok());
    let text = match args.json {
        true => as_json(&all, args.names, known.map(|k| k.1)),
        false => as_text(&all, here.is_some()),
    };
    Ok((text, is_all_read))
}

/// The files that are named, and those in folders that are, in the order of their names.
fn files(named: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for path in named {
        if path.is_dir() {
            let before = out.len();
            inside(path, 0, &mut out)?;
            if out.len() == before {
                return Err(format!("{}: no .Challenge.Gbx is in this folder", clean(path)).into());
            }
        } else {
            out.push(path.clone());
        }
    }
    if out.len() > MOST_FILES {
        return Err(format!("these are more than {MOST_FILES} files: name fewer at once").into());
    }
    Ok(out)
}

fn inside(folder: &Path, deep: usize, out: &mut Vec<PathBuf>) -> Result<()> {
    let fail = |e: std::io::Error| format!("{}: {e}", clean(folder));
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(fail)? {
        let entry = entry.map_err(fail)?;
        // A link is neither: it could lead anywhere, also back.
        all.push((entry.path(), entry.file_type().map_err(fail)?));
    }
    all.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, kind) in all {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let is_track = name.to_ascii_lowercase().ends_with(".challenge.gbx");
        if kind.is_file() && is_track {
            out.push(path);
        } else if kind.is_dir() && deep < DEEPEST && out.len() <= MOST_FILES {
            inside(&path, deep + 1, out)?;
        }
    }
    Ok(())
}

type Read = std::result::Result<Challenge, String>;

/// All of them are kept until the last is read, as each helps to understand the others. So there is a limit, `most`: a small file can unpack to a large one.
fn read_all(files: &[PathBuf], most: usize) -> Result<Vec<Read>> {
    let mut out = Vec::new();
    let mut size = 0;
    for file in files {
        let track = one(file);
        let blocks = track.iter().flat_map(|t| &t.blocks);
        size += blocks.map(|b| 64 + b.name.len()).sum::<usize>();
        if size > most {
            return Err("these tracks are too large to be read at once: name fewer".into());
        }
        out.push(track);
    }
    Ok(out)
}

fn one(path: &Path) -> Read {
    let bytes = read(path, "the file", gbx::MAX_FILE).map_err(|e| e.to_string())?;
    gbx::read(&bytes).map_err(|e| e.to_string())
}

fn is_of_stadium(t: &Challenge) -> bool {
    t.environment.as_deref() == Some("Stadium")
}

/// A path without what turns or hides text.
fn clean(path: &Path) -> String {
    text(&path.to_string_lossy())
}

fn text(s: &str) -> String {
    let never = tmds_core::names::is_never_in_a_name;
    s.chars().map(|c| if never(c) { '?' } else { c }).collect()
}

use nations::plain_name as block;

// ---- for people ----

/// "12 dirt (StadiumRoadDirt 8, StadiumDirtHill 4)", for each kind.
fn kinds(all: &[&Left]) -> String {
    let mut by: BTreeMap<Kind, Vec<&Left>> = BTreeMap::new();
    for l in all {
        by.entry(l.kind).or_default().push(l);
    }
    let sum = |v: &[&Left]| v.iter().map(|l| l.count).sum::<usize>();
    let mut by: Vec<_> = by.into_iter().map(|(k, v)| (sum(&v), k, v)).collect();
    by.sort_by_key(|(n, ..)| std::cmp::Reverse(*n));
    let one = |(n, kind, names): (usize, Kind, Vec<&Left>)| {
        format!("{n} {} ({})", kind.words(), listed(&names))
    };
    by.into_iter().map(one).collect::<Vec<_>>().join("; ")
}

fn listed(names: &[&Left]) -> String {
    let some = names.iter().take(NAMES);
    let mut some: Vec<String> = some
        .map(|l| format!("{} {}", block(&l.name), l.count))
        .collect();
    if names.len() > NAMES {
        some.push(format!("{} more names", names.len() - NAMES));
    }
    some.join(", ")
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn as_text(all: &[Looked], has_game: bool) -> String {
    let mut t = String::new();
    for l in all {
        let _ = write!(t, "{}: ", text(&l.file));
        match &l.track {
            Err(why) => {
                let _ = writeln!(t, "not read: {why}.");
            }
            Ok((track, counted)) => about(&mut t, track, counted.as_ref()),
        }
        t.push('\n');
    }
    if all.len() > 1 {
        together(&mut t, all);
        t.push('\n');
    }
    let counted = || all.iter().filter_map(|l| l.track.as_ref().ok()?.1.as_ref());
    if counted().next().is_some() {
        let _ = writeln!(
            t,
            "Blocks are compared by their names only, not by their shapes. Their car is another one: a jump that is made for it can be impossible here."
        );
        if has_game {
            let _ = writeln!(
                t,
                "Which way their blocks look was worked out from how the roads go together in these tracks. The more there are, the surer it is."
            );
        } else {
            let _ = writeln!(
                t,
                "With your DS game it is said as well how far the road goes, and the size is exact: --game ROM, or name it in TMDS_GAME."
            );
        }
    }
    t
}

fn about(t: &mut String, track: &Challenge, counted: Option<&Counted>) {
    let name = match shown(&track.name) {
        n if n.trim().is_empty() => "a track without a name".to_owned(),
        n => n,
    };
    let by = track
        .author
        .as_deref()
        .map(|a| format!(", by {}", shown(a)));
    let _ = writeln!(t, "{name}{}", by.unwrap_or_default());
    let Some(c) = counted else {
        let _ = match &track.environment {
            Some(e) => writeln!(
                t,
                "  It is a track of {}. Only those of Stadium are compared so far.",
                block(e)
            ),
            None => writeln!(
                t,
                "  It doesn't say of which environment it is, so nothing is compared."
            ),
        };
        return notes(t, track, None);
    };
    let unsure = match c.unsure {
        0 => String::new(),
        n => format!(" {n} of them not for certain."),
    };
    let blocks = plural(c.blocks, "block fits", "blocks fit");
    let _ = writeln!(t, "  {} of {blocks}.{unsure}", c.fit);
    let (scenery, missing): (Vec<&Left>, Vec<&Left>) =
        c.left.iter().partition(|l| l.kind == Kind::Scenery);
    if !missing.is_empty() {
        let _ = writeln!(t, "  No partner here: {}.", kinds(&missing));
    }
    if !scenery.is_empty() {
        let _ = writeln!(
            t,
            "  Left out, and nobody drives on it: {}.",
            kinds(&scenery)
        );
    }
    let misplaced: Vec<&Left> = c.misplaced.iter().flatten().collect();
    if !misplaced.is_empty() {
        let n: usize = misplaced.iter().map(|l| l.count).sum();
        let _ = writeln!(
            t,
            "  {n} can't stand here at that height: {}.",
            listed(&misplaced)
        );
    }
    if let Some(road) = &c.road {
        road_in_words(t, road);
    } else if !c.has_start && c.blocks > 0 {
        let _ = writeln!(
            t,
            "  No start with a partner is on it, so the road can't be followed."
        );
    } else if c.driven_on > MOST_FOLLOWED {
        let _ = writeln!(t, "  It has too many blocks for its road to be followed.");
    }
    let [x, y, z] = c.size;
    let at_least = if c.misplaced.is_some() {
        ""
    } else {
        "at least "
    };
    let _ = writeln!(
        t,
        "  Size: {at_least}{x} x {z} squares and {}, with {} that are driven on. There is room for {GRID_SIZE} x {GRID_SIZE}, {GRID_SIZE} rows and {MOST_BLOCKS} blocks.",
        plural(y as usize, "row", "rows"),
        plural(c.driven_on, "block", "blocks"),
    );
    let _ = writeln!(t, "  {}", verdict(c));
    notes(t, track, Some(c));
}

fn verdict(c: &Counted) -> &'static str {
    match (c.is_whole(), c.has_room()) {
        (true, true) => "So it fits as a whole.",
        (true, false) => "So everything that is driven on is there, but it is too large.",
        (false, true) => "So it doesn't fit as a whole. What is there has room.",
        (false, false) => "So it doesn't fit as a whole, and what is there is too large.",
    }
}

fn road_in_words(t: &mut String, r: &RoadFound) {
    let [on, all] = r.checkpoints;
    let checkpoints = match all {
        0 => String::new(),
        _ => format!(
            " {on} of {} on it.",
            plural(all, "checkpoint is", "checkpoints are")
        ),
    };
    let blocks = plural(r.blocks, "block", "blocks");
    let jumps = match r.jumps {
        0 => String::new(),
        n => format!(
            " and {} where nothing stands: a jump, or a large block without a partner",
            plural(n, "place", "places")
        ),
    };
    let _ = match (&r.stop, r.has_finish) {
        (_, true) => writeln!(
            t,
            "  The road goes from the start to the finish, over {blocks}{jumps}.{checkpoints}"
        ),
        (None, false) => writeln!(
            t,
            "  The road goes on for {blocks}{jumps}, and no finish is on it.{checkpoints}"
        ),
        (Some(s), false) => {
            let [x, y, z] = s.last.1;
            let there = s.missing.as_deref().map_or_else(
                || {
                    "Nothing goes on there: a long jump, or a large block without a partner"
                        .to_owned()
                },
                |m| format!("There stands {}, which can't be here", block(m)),
            );
            writeln!(
                t,
                "  The road stops after {}, behind {} at {x}, {y}, {z}. {there}.{checkpoints}",
                plural(s.after, "block", "blocks"),
                block(&s.last.0),
            )
        }
    };
    // As long as nobody has compared the directions, this says whether to believe it.
    if !r.is_likely() {
        let _ = writeln!(
            t,
            "  Don't rely on that: only {} of {} ends of its roads meet those beside them. Blocks may be turned another way here.",
            r.meets,
            r.meets + r.misses
        );
    }
}

/// What it can't say.
fn notes(t: &mut String, track: &Challenge, c: Option<&Counted>) {
    let mut all: Vec<String> = Vec::new();
    if track.is_locked {
        all.push("Its author has locked it with a password. It is only counted here".into());
    }
    if track.is_extended {
        all.push(
            "It was made with TMUnlimiter. What that adds is not in its list of blocks, so most of the track may be missing above".into(),
        );
    }
    if track.has_mod {
        all.push("It has a look of its own (a mod), which is not looked at".into());
    }
    if let Some(n) = c.map(|c| c.skins).filter(|n| *n > 0) {
        all.push(format!(
            "{} a picture of somebody's own, which is not looked at",
            plural(n, "block has", "blocks have")
        ));
    }
    for n in all {
        let _ = writeln!(t, "  {n}.");
    }
}

/// What many files have in common.
struct Sum<'a> {
    read: usize,
    of_stadium: Vec<&'a Counted>,
    /// For each name how many blocks there are in how many files.
    left: Vec<(&'a str, Kind, usize, usize)>,
    /// Names whose roads miss more often than they meet, over all files.
    doubtful: Vec<(&'a str, u32, u32)>,
}

impl<'a> Sum<'a> {
    fn of(all: &'a [Looked]) -> Self {
        let tracks = || all.iter().filter_map(|l| l.track.as_ref().ok());
        let of_stadium: Vec<&Counted> = tracks().filter_map(|(_, c)| c.as_ref()).collect();
        let mut left: BTreeMap<(&str, Kind), [usize; 2]> = BTreeMap::new();
        let mut doubtful: BTreeMap<&str, [u32; 2]> = BTreeMap::new();
        for c in &of_stadium {
            for l in &c.left {
                let of = left.entry((block(&l.name), l.kind)).or_default();
                *of = [of[0] + l.count, of[1] + 1];
            }
            for (name, meets, misses) in c.road.iter().flat_map(|r| &r.doubtful) {
                let of = doubtful.entry(block(name)).or_default();
                *of = [of[0] + meets, of[1] + misses];
            }
        }
        let mut left: Vec<_> = left
            .into_iter()
            .map(|((n, k), [b, f])| (n, k, b, f))
            .collect();
        left.sort_by_key(|(_, _, blocks, files)| std::cmp::Reverse((*files, *blocks)));
        Self {
            read: tracks().count(),
            of_stadium,
            left,
            doubtful: doubtful.into_iter().map(|(n, [a, b])| (n, a, b)).collect(),
        }
    }

    fn how_many(&self, is_so: impl Fn(&Counted) -> bool) -> usize {
        self.of_stadium.iter().filter(|c| is_so(c)).count()
    }

    fn blocks(&self) -> [usize; 2] {
        let sum = |of: fn(&Counted) -> usize| self.of_stadium.iter().map(|c| of(c)).sum();
        [sum(|c| c.fit), sum(|c| c.blocks)]
    }
}

fn together(t: &mut String, all: &[Looked]) {
    let s = Sum::of(all);
    let _ = writeln!(
        t,
        "Together: {}, {} read, {} of Stadium.",
        plural(all.len(), "file", "files"),
        s.read,
        s.of_stadium.len()
    );
    if s.of_stadium.is_empty() {
        return;
    }
    let [fit, blocks] = s.blocks();
    let _ = writeln!(t, "  {fit} of {} fit.", plural(blocks, "block", "blocks"));
    let whole = |c: &Counted| c.is_whole();
    let _ = writeln!(
        t,
        "  {} fit as a whole. {} have everything that is driven on and are too large. Of {} something that is driven on is missing.",
        s.how_many(|c| whole(c) && c.has_room()),
        s.how_many(|c| whole(c) && !c.has_room()),
        s.how_many(|c| !whole(c)),
    );
    if s.of_stadium.iter().any(|c| c.road.is_some()) {
        let n = s.how_many(|c| c.road.as_ref().is_some_and(|r| r.has_finish));
        let _ = writeln!(t, "  On {n} the road goes to the finish.");
    }
    let missing: Vec<_> = s.left.iter().filter(|l| l.1 != Kind::Scenery).collect();
    if !missing.is_empty() {
        let _ = writeln!(t, "  What is missing on most of them:");
        for (name, kind, blocks, files) in missing.iter().take(15) {
            let _ = writeln!(t, "    {name} ({}): {blocks} on {files}", kind.words());
        }
    }
    if !s.doubtful.is_empty() {
        let _ = writeln!(
            t,
            "  Blocks whose roads seldom meet those beside them, so they may be turned another way here:"
        );
        for (name, meets, misses) in s.doubtful.iter().take(15) {
            let _ = writeln!(t, "    {name}: {meets} of {} ends", meets + misses);
        }
    }
}

// ---- for programs ----

fn left_as_json(all: &[Left]) -> Value {
    // Several names that are no names of the game are one here.
    let mut by: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for l in all {
        *by.entry((block(&l.name), l.kind.code())).or_default() += l.count;
    }
    let one = |((name, kind), count)| json!({ "block": name, "kind": kind, "count": count });
    by.into_iter().map(one).collect()
}

fn road_as_json(r: &RoadFound) -> Value {
    let stop = r.stop.as_ref().map(|s| {
        json!({
            "after": s.after, "last": block(&s.last.0), "cell": s.last.1,
            "missing": s.missing.as_deref().map(block),
        })
    });
    json!({
        "blocks": r.blocks, "jumps": r.jumps, "likely": r.is_likely(), "reaches_finish": r.has_finish, "stop": stop,
        "checkpoints": r.checkpoints[0], "checkpoints_on_track": r.checkpoints[1],
        "ends_that_meet": r.meets, "ends_that_miss": r.misses,
    })
}

fn track_as_json(l: &Looked, names: bool) -> Value {
    let (track, counted) = match &l.track {
        Err(why) => return json!({ "file": l.file, "read": false, "error": why }),
        Ok(both) => both,
    };
    let mut out = json!({
        "file": l.file, "read": true,
        "environment": track.environment.as_deref().map(block),
        "laps": track.laps,
        "locked": track.is_locked, "mod": track.has_mod, "tmunlimiter": track.is_extended,
        "compared": counted.is_some(),
    });
    if names {
        out["name"] = json!(shown(&track.name));
        out["author"] = json!(track.author.as_deref().map(shown));
    }
    if let Some(c) = counted {
        out["blocks"] = json!(c.blocks);
        out["added_by_the_game"] = json!(c.added_by_the_game);
        out["fit"] = json!(c.fit);
        out["unsure"] = json!(c.unsure);
        out["left"] = left_as_json(&c.left);
        out["misplaced"] = c.misplaced.as_deref().map_or(Value::Null, left_as_json);
        out["driven_on"] = json!(c.driven_on);
        out["size"] = json!({ "cells": c.size, "exact": c.misplaced.is_some() });
        out["road"] = c.road.as_ref().map_or(Value::Null, road_as_json);
        out["skins"] = json!(c.skins);
        out["whole"] = json!(c.is_whole());
        out["has_room"] = json!(c.has_room());
    }
    out
}

fn as_json(all: &[Looked], names: bool, turns: Option<&Turns>) -> String {
    let s = Sum::of(all);
    let [fit, blocks] = s.blocks();
    let whole = |c: &Counted| c.is_whole();
    let environments: BTreeSet<&str> = all
        .iter()
        .filter_map(|l| l.track.as_ref().ok()?.0.environment.as_deref())
        .map(block)
        .collect();
    // How each block of the DS is turned if its partner is not: `sta/0x02`.
    let turns = turns.map(|t| {
        let one = |(id, rest): (&u8, &u8)| (format!("sta/{id:#04x}"), json!(rest));
        t.iter().map(one).collect::<serde_json::Map<_, _>>()
    });
    let left = s.left.iter();
    let left =
        left.map(|(n, k, b, f)| json!({ "block": n, "kind": k.code(), "count": b, "files": f }));
    let doubtful = s.doubtful.iter();
    let doubtful =
        doubtful.map(|(n, a, b)| json!({ "block": n, "ends_that_meet": a, "ends_that_miss": b }));
    let out = json!({
        "with_game": turns.is_some(),
        "room": { "cells": [GRID_SIZE, GRID_SIZE, GRID_SIZE], "blocks": MOST_BLOCKS },
        "files": all.iter().map(|l| track_as_json(l, names)).collect::<Vec<_>>(),
        "together": {
            "files": all.len(), "read": s.read, "compared": s.of_stadium.len(), "environments": environments,
            "blocks": blocks, "fit": fit,
            "whole_and_with_room": s.how_many(|c| whole(c) && c.has_room()),
            "whole_but_too_large": s.how_many(|c| whole(c) && !c.has_room()),
            "not_whole": s.how_many(|c| !whole(c)),
            "left": left.collect::<Vec<_>>(),
            "doubtful": doubtful.collect::<Vec<_>>(),
            "quarter_turns": turns,
        },
    });
    format!("{out:#}\n")
}

#[cfg(test)]
#[path = "../../tmds-core/tests/common/gbx.rs"]
mod made_up;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_much_at_once_is_refused() {
        let file = std::env::temp_dir().join(format!("tmds-gbx-much-{}", std::process::id()));
        std::fs::write(&file, made_up::Made::default().file()).expect("a temporary file");
        let files = vec![file.clone(); 3];
        // Four blocks each, of a little more than 64 bytes.
        let all = read_all(&files, 2000).map(|t| t.iter().filter(|t| t.is_ok()).count());
        let few = read_all(&files, 600).map(|t| t.len());
        std::fs::remove_file(&file).expect("it is there");
        assert_eq!(all.expect("has room"), 3);
        assert!(
            few.expect_err("too much")
                .to_string()
                .contains("name fewer")
        );
    }
}
