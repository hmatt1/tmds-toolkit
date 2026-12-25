//! `tmds blocks check|make`: blocks of one's own (`docs/studio/own-blocks.md`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use tmds_core::blocks::{
    BlockFile, BlockId, BlockName, Day, Finding, Footprint, GamesShapes, Licence, Look, MAX_FILE,
    MAX_LOOK, MadeFrom, Origin, OwnBlock, Part, Shape, apart, findings, games_shapes, triangles_of,
};
use tmds_core::hzc::SurfaceType;
use tmds_core::pieces::Catalog;
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Most triangles of any block of the game, for a check without it.
const MOST: usize = 372;
const HEIGHTS: [&str; 2] = ["ground", "raised"];

#[derive(clap::Args)]
pub struct CheckArgs {
    /// The block, a file like `hill.tmdsblock`.
    file: PathBuf,
    /// Your ROM. With it the block is compared with the one it stands for, and it is said which of the game's tracks have that.
    #[arg(long, value_name = "ROM")]
    game: Option<PathBuf>,
    /// Print JSON instead of text. Each finding has a `code` that never changes. Places are raw: whole numbers of 1/4096 m.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub struct MakeArgs {
    /// Corners and triangles as JSON. Not needed for a new version with the same shapes.
    shapes: Option<PathBuf>,
    /// Your ROM: it says how large the block is that yours stands for.
    #[arg(long, value_name = "ROM")]
    game: PathBuf,
    /// The new file. It must not be there yet.
    #[arg(short, long)]
    output: PathBuf,
    /// Your own block from before, of which this is a new version. What you don't give stays as it was, and drives on a shape that has the same triangles stay valid.
    #[arg(long, value_name = "FILE", conflicts_with = "based_on")]
    new_version_of: Option<PathBuf>,
    /// Somebody else's block that you have changed. Yours is another block then, and says of which one it is a change.
    #[arg(long, value_name = "FILE")]
    based_on: Option<PathBuf>,
    /// How it looks on the ground, a `.glb` file; also for raised where the game has one block for both.
    #[arg(long, value_name = "GLB")]
    ground_look: Option<PathBuf>,
    /// How it looks raised.
    #[arg(long, value_name = "GLB")]
    raised_look: Option<PathBuf>,
    /// How it looks in the distance, on the ground. Without it the near look is shown there, too.
    #[arg(long, value_name = "GLB")]
    ground_far: Option<PathBuf>,
    /// How it looks in the distance, raised.
    #[arg(long, value_name = "GLB")]
    raised_far: Option<PathBuf>,
    /// The day that is written into the file, like 2026-12-24. Default: today, in UTC.
    #[arg(long)]
    date: Option<String>,
}

// ---- files ----

fn read(path: &Path, what: &str, max: usize) -> Result<Vec<u8>> {
    Ok(tmds_files::read(path, what, max)?)
}

pub fn open(path: &Path) -> Result<BlockFile> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let bytes = read(path, &name, MAX_FILE)?;
    Ok(BlockFile::read(&bytes).map_err(|e| format!("{name}: {e}"))?)
}

/// Blocks to drive on, each checked against the game.
pub fn open_all(paths: &[PathBuf], catalog: &Catalog) -> Result<Vec<Arc<OwnBlock>>> {
    let mut out: Vec<Arc<OwnBlock>> = Vec::new();
    for path in paths {
        let file = open(path)?;
        file.fits(catalog)
            .map_err(|e| format!("{}: {e}", file.name))?;
        out.push(file.block);
    }
    Ok(out)
}

// ---- check ----

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn surface(s: i16) -> &'static str {
    SurfaceType::from_value(s).map_or("no surface", SurfaceType::name)
}

fn metres(raw: i32) -> f64 {
    (f64::from(raw) / 4096.0 * 1000.0).round() / 1000.0
}

/// Somebody else's words: without what turns or hides text.
fn shown(s: &str) -> String {
    let never = tmds_core::names::is_never_in_a_name;
    let s = s.chars().take(120);
    s.map(|c| if never(c) { '?' } else { c }).collect()
}

/// What the game says about a block.
struct Beside {
    origin: Origin,
    /// Most triangles in this environment, and what half of its blocks have at most.
    triangles: (usize, usize),
    on: Option<Footprint>,
    /// For each height with a shape but without a look of its own: how far it is from the game's, which is seen there.
    apart: [Option<(i32, [i32; 3])>; 2],
    /// The game's tracks with this block, and whether it stands there at a height for which the file has something.
    tracks: Vec<(String, bool)>,
}

fn beside(rom: &Path, file: &BlockFile) -> Result<Beside> {
    let data = read(rom, "the ROM", usize::MAX - 1)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let library = TrackLibrary::from_rom(&rom, &vfs)?;
    let catalog = &library.catalog;
    file.fits(catalog)?;
    let name = file.stands_for();
    let piece = &catalog.env(name.environment).pieces[&name.id];
    let games = GamesShapes::read(&vfs, catalog);
    let seen = games_shapes(&vfs, piece, name.environment);
    let apart = [false, true].map(|is_raised| {
        let part = file.block.part(is_raised);
        let shape = part.shape.as_ref().filter(|_| part.look.is_none())?;
        let there = seen.iter().find(|s| s.0 == is_raised).or(seen.first())?;
        apart(&triangles_of(shape.mesh()), &triangles_of(&there.1))
    });
    let mut tracks = Vec::new();
    for source in TrackSource::with_track_table() {
        let track = library.load(&vfs, &source, PlaceOptions::default())?;
        let p = &track.placement;
        if p.environment != name.environment {
            continue;
        }
        let mut here = p.pieces.iter().filter(|q| q.id == name.id).peekable();
        if here.peek().is_some() {
            let has = |raised: bool| *file.block.part(raised) != Part::default();
            let changes = here.any(|q| has(q.is_on_raised_shape));
            tracks.push((source.name(), changes));
        }
    }
    Ok(Beside {
        origin: file.origin(Some(&games)),
        triangles: games.triangles(name.environment),
        on: Footprint::of(catalog, piece),
        apart,
        tracks,
    })
}

/// What is said about a block, as text and as JSON.
pub struct Checked {
    pub text: String,
    pub json: String,
}

pub fn check(args: &CheckArgs) -> Result<String> {
    let file = open(&args.file)?;
    let c = look(&file, args.game.as_deref())?;
    Ok(if args.json { c.json } else { c.text })
}

fn look(file: &BlockFile, rom: Option<&Path>) -> Result<Checked> {
    let game = rom.map(|rom| beside(rom, file)).transpose()?;
    let origin = game
        .as_ref()
        .map_or_else(|| file.origin(None), |g| g.origin.clone());
    let (most, half) = game.as_ref().map_or((MOST, 0), |g| g.triangles);
    let on = game.as_ref().and_then(|g| g.on.as_ref());
    let stands_for = file.stands_for();

    let mut t = String::new();
    // First of all whose it is.
    if let Some(c) = &origin.shape {
        let _ = writeln!(
            t,
            "Made by changing the game's block {}: {} of {} triangles are the game's.",
            c.block, c.same, c.of
        );
    }
    if let Some(b) = origin.looks.first() {
        let _ = writeln!(
            t,
            "Its look was made from the game's {b}, as the notes in it say."
        );
    }
    if let (Some(m), true) = (
        &file.made_from,
        origin.shape.is_none() && origin.looks.is_empty(),
    ) {
        let _ = writeln!(
            t,
            "The file says that it was made from the game's block {}.",
            m.block
        );
    }
    if origin.is_the_games() {
        let _ = writeln!(
            t,
            "So something of the game is in it: it is for your own computer, not for giving away.\n"
        );
    }
    let _ = writeln!(t, "Block:      {}, version {}", file.name, file.revision);
    let [x, y, z] = file.size;
    let _ = writeln!(t, "Stands for: {stands_for}, {x} x {y} x {z} cells");
    let _ = writeln!(
        t,
        "Author:     {}",
        file.author.as_deref().unwrap_or("not said")
    );
    let licence = file.licence.as_ref();
    let _ = match licence {
        None => writeln!(
            t,
            "Licence:    not said. Nobody else can know whether they may use it"
        ),
        Some(Licence::Ask) => writeln!(t, "Licence:    nobody may use it without asking"),
        Some(l @ Licence::Other(_)) => writeln!(
            t,
            "Licence:    {}, which this version doesn't know: ask before you use it",
            l.name()
        ),
        Some(l) => writeln!(t, "Licence:    {}", l.name()),
    };
    if let Some(b) = &file.based_on {
        let _ = writeln!(
            t,
            "Based on:   block {}, version {}: ask whose that is before you share this one",
            b.id, b.revision
        );
    }

    let mut parts = Vec::new();
    let mut found = 0;
    for (i, height) in HEIGHTS.into_iter().enumerate() {
        let part = file.block.part(i == 1);
        if *part == Part::default() {
            continue;
        }
        let _ = writeln!(t, "\n{}:", if i == 0 { "On the ground" } else { "Raised" });
        let mut all: Vec<Finding> = Vec::new();
        let mut one = json!({ "height": height });
        if let Some(shape) = &part.shape {
            let mesh = shape.mesh();
            let mut surfaces: BTreeMap<&str, usize> = BTreeMap::new();
            for s in &mesh.surfaces {
                *surfaces.entry(surface(*s)).or_default() += 1;
            }
            let words: Vec<String> = surfaces.iter().map(|(s, n)| format!("{s} {n}")).collect();
            let n = mesh.triangles.len();
            let beside = if half > 0 {
                format!(" (the game's here: half have up to {half}, the largest {most})")
            } else {
                String::new()
            };
            let sum = hex(&shape.sum());
            let _ = writeln!(t, "  Driven on:  {n} triangles{beside}");
            let _ = writeln!(t, "  Surfaces:   {}", words.join(", "));
            let _ = writeln!(t, "  Checksum:   {sum}");
            one["shape"] = json!({ "triangles": n, "surfaces": surfaces, "sha1": sum, "bytes": shape.bytes().len() });
            all = findings(shape, on, most);
        } else {
            let _ = writeln!(t, "  Driven on:  the game's own shape");
        }
        match (&part.look, &part.far) {
            (None, None) => {
                let _ = writeln!(t, "  Look:       the game's block");
            }
            (near, far) => {
                let kb = |l: &Option<Look>, none: &str| {
                    l.as_ref().map_or_else(
                        || none.to_owned(),
                        |l| format!("{} KB", l.bytes().len().div_ceil(1024)),
                    )
                };
                let none = if near.is_some() {
                    "the same"
                } else {
                    "the game's"
                };
                let _ = writeln!(
                    t,
                    "  Look:       {}; in the distance {}",
                    kb(near, "the game's block"),
                    kb(far, none)
                );
            }
        }
        for (key, l) in [("look", &part.look), ("far", &part.far)] {
            if let Some(l) = l {
                one[key] = json!({ "bytes": l.bytes().len() });
            }
        }
        for f in &all {
            let _ = writeln!(t, "  - {f}.");
        }
        found += all.len();
        let mut list: Vec<Value> = all
            .iter()
            .map(|f| json!({ "code": f.code(), "message": f.to_string(), "at_raw": f.place() }))
            .collect();
        // What is seen and what is driven on.
        if let Some((far, at)) = game.as_ref().and_then(|g| g.apart[i]) {
            let [x, y, z] = at.map(metres);
            let text = format!(
                "it has no look of its own, so the game's block is seen, and what is driven on is up to {:.1} m away from that one's ground, at x {x:.1}, y {y:.1}, z {z:.1}",
                metres(far)
            );
            // Five centimetres can be neither seen nor felt.
            if far > 4096 / 20 {
                let _ = writeln!(t, "  - {text}.");
                found += 1;
                list.push(json!({ "code": "not_what_is_seen", "message": text, "at_raw": at, "apart_raw": far }));
            }
        } else if part.shape.is_some() && part.look.is_some() {
            let _ = writeln!(
                t,
                "  Whether that is what is seen: not compared yet. This version cannot look into a .glb."
            );
        }
        one["findings"] = Value::Array(list);
        parts.push(one);
    }

    let mut names = Vec::new();
    let mut unread = false;
    for (_, l) in file.looks() {
        match l.words() {
            Some(w) => names.extend(w.names.iter().map(|n| shown(n))),
            None => unread = true,
        }
    }
    names.sort_unstable();
    names.dedup();
    t.push('\n');
    if !names.is_empty() {
        let _ = writeln!(
            t,
            "Names inside of its looks, which everybody can read who gets the file:\n  {}",
            names.join(", ")
        );
    }
    if unread {
        let _ = writeln!(
            t,
            "The names inside of a look cannot be read, so nobody can say here what stands in it."
        );
    }
    let unknown: Vec<&str> = file.unknown_entries().collect();
    if !unknown.is_empty() {
        let _ = writeln!(
            t,
            "Also in the file, from a newer version, and kept: {}",
            unknown.join(", ")
        );
    }
    let _ = match (&game, found) {
        (None, 0) => writeln!(
            t,
            "Nothing found. Without --game nobody has compared it with the game: neither whether it is made from one of its blocks, nor whether it keeps to its cells."
        ),
        (None, _) => writeln!(
            t,
            "Without --game nobody has compared it with the game: neither whether it is made from one of its blocks, nor whether it keeps to its cells."
        ),
        (Some(_), 0) => writeln!(t, "Nothing found that would be in the way."),
        (Some(_), _) => Ok(()),
    };
    if let Some(g) = &game {
        let changed: Vec<&str> = g.tracks.iter().filter(|t| t.1).map(|t| &t.0[..]).collect();
        let _ = match (g.tracks.len(), changed.len()) {
            (0, _) => writeln!(
                t,
                "In the real game: none of its tracks has {stands_for}. If yours takes its place there, all of them stay as they are."
            ),
            (n, 0) => writeln!(
                t,
                "In the real game: {n} of its 123 tracks have {stands_for}, but none at a height for which this file has something."
            ),
            (n, c) => writeln!(
                t,
                "In the real game: {n} of its 123 tracks have {stands_for}. If yours takes its place there, {c} change: {}",
                changed.join(", ")
            ),
        };
        if file.looks().next().is_some() {
            let _ = writeln!(
                t,
                "Whether the looks are small enough for a DS is not checked yet."
            );
        }
    }

    let copied = origin
        .shape
        .map(|c| json!({ "block": c.block.to_string(), "same_triangles": c.same, "of": c.of }));
    let says = file
        .made_from
        .as_ref()
        .map(|m| json!({ "block": m.block.to_string(), "shape": m.shape, "look": m.look }));
    let based_on = file
        .based_on
        .as_ref()
        .map(|b| json!({ "id": b.id.to_string(), "revision": b.revision }));
    let j = json!({
        "id": file.id.to_string(), "revision": file.revision, "name": file.name, "author": file.author,
        "licence": licence.map(Licence::name), "changed": file.changed.map(|d| d.to_string()),
        "stands_for": stands_for.to_string(), "size": file.size, "based_on": based_on,
        "compared_with_the_game": game.is_some(), "something_of_the_game": origin.is_the_games(),
        "shape_copied_from": copied, "looks_made_from": origin.looks, "says_made_from": says,
        "parts": parts, "names_in_looks": names, "looks_unread": unread, "unknown_entries": unknown,
        "tracks_of_the_game": game.as_ref().map(|g| {
            let one = |t: &(String, bool)| json!({ "track": t.0, "would_change": t.1 });
            g.tracks.iter().map(one).collect::<Vec<_>>()
        }),
    });
    Ok(Checked {
        text: t,
        json: format!("{j:#}\n"),
    })
}

// ---- make ----

/// `{"corners": [[x, y, z], ...], "triangles": [[a, b, c, surface], ...]}`
fn shape_of(v: &Value, unit: f64, last: Option<&Shape>, height: &str) -> Result<(Shape, String)> {
    let wrong = |what: String| format!("{height}: {what}");
    let o = v
        .as_object()
        .ok_or_else(|| wrong("give corners and triangles".into()))?;
    if let Some(k) = o
        .keys()
        .find(|k| !matches!(&k[..], "corners" | "triangles"))
    {
        return Err(wrong(format!(
            "{k:?} is not known here; there are corners and triangles"
        ))
        .into());
    }
    let list = |key: &str| {
        let list = o.get(key).and_then(Value::as_array);
        list.ok_or_else(|| wrong(format!("{key} is not a list")))
    };
    let mut corners = Vec::new();
    for (i, c) in list("corners")?.iter().enumerate() {
        let numbers: Option<Vec<f64>> = c
            .as_array()
            .and_then(|c| c.iter().map(Value::as_f64).collect());
        let Some([x, y, z]) = numbers
            .as_deref()
            .and_then(|n| <[f64; 3]>::try_from(n).ok())
        else {
            return Err(wrong(format!("corner {i} is not three numbers")).into());
        };
        // Cut off at the end of the numbers, and then refused as too far away.
        corners.push([x, y, z].map(|v| (v * unit).round() as i32));
    }
    let mut triangles = Vec::new();
    for (i, t) in list("triangles")?.iter().enumerate() {
        let bad = || {
            wrong(format!(
                "triangle {i} is not three corners and a surface, like [0, 1, 2, \"tarmac\"]"
            ))
        };
        let t = t.as_array().filter(|t| t.len() == 4).ok_or_else(bad)?;
        let mut names = [0; 3];
        for (to, n) in names.iter_mut().zip(t) {
            *to = n
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(bad)?;
        }
        let surface = match &t[3] {
            Value::Null => -1,
            Value::Number(n) => n
                .as_i64()
                .and_then(|n| i16::try_from(n).ok())
                .ok_or_else(bad)?,
            Value::String(s) => {
                let mut all = SurfaceType::ALL.into_iter();
                let it = all.find(|t| t.name().eq_ignore_ascii_case(s));
                it.map(SurfaceType::value).ok_or_else(|| {
                    let all: Vec<String> = SurfaceType::ALL
                        .iter()
                        .map(|s| s.name().to_ascii_lowercase())
                        .collect();
                    wrong(format!(
                        "triangle {i}: no surface {s:?}. There are {}, and null for none",
                        all.join(", ")
                    ))
                })?
            }
            _ => return Err(bad().into()),
        };
        triangles.push((names, surface));
    }
    let (shape, left_out) =
        Shape::build(&corners, &triangles, last).map_err(|e| wrong(e.to_string()))?;
    let mut note = String::new();
    if last == Some(&shape) {
        note += &format!(
            "  {height}: the same triangles as before, so every drive on it stays valid\n"
        );
    }
    for (n, what) in [
        (left_out.without_area, "without any area"),
        (left_out.twice, "there twice"),
    ] {
        if n > 0 {
            note += &format!("  {height}: left out, since they are {what}: {n}\n");
        }
    }
    Ok((shape, note))
}

/// Not for secrets: only so that no two blocks have the same one.
fn new_id() -> BlockId {
    let seeded = std::collections::hash_map::RandomState::new();
    BlockId(seeded.build_hasher().finish().to_be_bytes())
}

fn today() -> Result<Day> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    let days = u32::try_from(now.as_secs() / 86_400)?;
    Day::parse(&crate::drive_cmd::date_text(days))
        .ok_or_else(|| "the clock of this computer is wrong".into())
}

/// The largest file with corners and triangles: 2048 of them take a hundredth of it.
const MAX_SHAPES: usize = 16 << 20;

pub fn make(args: &MakeArgs) -> Result<String> {
    let given: Value = match &args.shapes {
        Some(path) => {
            let bytes = read(path, "the file with the shapes", MAX_SHAPES)?;
            serde_json::from_slice(&bytes)
                .map_err(|e| format!("the file with the shapes is not JSON: {e}"))?
        }
        None => json!({}),
    };
    let given = given
        .as_object()
        .ok_or("the file with the shapes has to be an object, {...}")?;
    const KEYS: [&str; 7] = [
        "stands_for",
        "name",
        "author",
        "licence",
        "unit",
        "ground",
        "raised",
    ];
    if let Some(k) = given.keys().find(|k| !KEYS.contains(&&k[..])) {
        return Err(format!("{k:?} is not known here; there are {}", KEYS.join(", ")).into());
    }
    let text = |key: &str| match given.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("{key} is not a text")),
    };
    let unit = match text("unit")? {
        Some("m") => 4096.0,
        Some("raw") => 1.0,
        None if !HEIGHTS.iter().any(|h| given.contains_key(*h)) => 1.0,
        _ => return Err("say in which unit the corners are: \"unit\": \"m\" for metres, or \"raw\" for whole numbers of 1/4096 m".into()),
    };
    let stands_for = text("stands_for")?
        .map(|s| BlockName::parse(s).ok_or_else(|| format!("{s:?} is not a block like sta/0x02")))
        .transpose()?;

    let data = read(&args.game, "the ROM", usize::MAX - 1)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let catalog = Catalog::from_rom(&rom, &vfs)?;

    let before = args.new_version_of.as_ref().or(args.based_on.as_ref());
    let before = before.map(|p| open(p)).transpose()?;
    let mut file = match &before {
        Some(old) if args.based_on.is_some() => old.as_ones_own(new_id()),
        Some(old) => {
            let mut new = old.clone();
            new.revision = old
                .revision
                .checked_add(1)
                .ok_or("it has no higher number")?;
            new
        }
        None => {
            let block =
                stands_for.ok_or("say which block it stands for: \"stands_for\": \"sta/0x02\"")?;
            let name = text("name")?.ok_or("it needs a name: \"name\": \"Small hill\"")?;
            let piece = catalog.env(block.environment).pieces.get(&block.id);
            let size = piece.and_then(|p| Some(catalog.shape(p)?.size));
            let own = OwnBlock {
                environment: block.environment,
                stands_for: block.id,
                ground: Part::default(),
                raised: Part::default(),
            };
            // One that is not there is refused below.
            BlockFile::new(own, new_id(), name, size.unwrap_or([1; 3]))
        }
    };
    if stands_for.is_some_and(|b| b != file.stands_for()) {
        return Err(format!(
            "the block from before stands for {}: for another one make a new block",
            file.stands_for()
        )
        .into());
    }
    if let Some(name) = text("name")? {
        file.name = name.to_owned();
    }
    if let Some(author) = text("author")? {
        file.author = Some(author.to_owned());
    }
    if let Some(l) = text("licence")? {
        file.licence = Some(Licence::parse(l).ok_or_else(|| {
            let all: Vec<String> = Licence::ALL.iter().map(|l| l.name().to_owned()).collect();
            format!("no licence {l:?} here. There are {}", all.join(", "))
        })?);
    }
    file.changed = Some(match &args.date {
        Some(d) => Day::parse(d).ok_or_else(|| format!("{d:?} is not a date like 2026-12-24"))?,
        None => today()?,
    });

    let mut block = OwnBlock::clone(&file.block);
    let mut notes = String::new();
    let looks = [
        [&args.ground_look, &args.ground_far],
        [&args.raised_look, &args.raised_far],
    ];
    for ((height, part), looks) in HEIGHTS
        .into_iter()
        .zip([&mut block.ground, &mut block.raised])
        .zip(looks)
    {
        if let Some(v) = given.get(height).filter(|v| !v.is_null()) {
            let (shape, note) = shape_of(v, unit, part.shape.as_ref(), height)?;
            part.shape = Some(shape);
            notes += &note;
        }
        for (to, path) in [&mut part.look, &mut part.far].into_iter().zip(looks) {
            if let Some(path) = path {
                let bytes = read(path, "the look", MAX_LOOK)?;
                let look = Look::read(&bytes);
                *to = Some(look.ok_or_else(|| {
                    format!(
                        "{}: this is not a 3D model in one .glb file",
                        path.display()
                    )
                })?);
            }
        }
    }
    file.block = Arc::new(block);
    file.fits(&catalog)?;
    // Written by itself, so that nobody has to think of it.
    let origin = file.origin(Some(&GamesShapes::read(&vfs, &catalog)));
    let from = origin.shape.map(|c| c.block);
    let mut noted = origin.looks.iter().filter_map(|b| BlockName::parse(b));
    let from = from.or_else(|| noted.next());
    // A look says it by its notes; one that was there before and stays is what it was.
    let same_look = before.as_ref().is_some_and(|b| {
        let of = |f: &BlockFile| f.looks().map(|(n, l)| (n, l.clone())).collect::<Vec<_>>();
        of(b) == of(&file)
    });
    let is_look =
        !origin.looks.is_empty() || same_look && file.made_from.as_ref().is_some_and(|m| m.look);
    let from = from.or(file.made_from.as_ref().filter(|_| is_look).map(|m| m.block));
    file.made_from = match (from, file.made_from.take()) {
        (Some(block), Some(mut m)) => {
            (m.block, m.shape, m.look) = (block, origin.shape.is_some(), is_look);
            Some(m)
        }
        (Some(block), None) => Some(MadeFrom::new(block, origin.shape.is_some(), is_look)),
        (None, _) => None,
    };

    let bytes = file.write()?;
    tmds_files::write_new(&args.output, &bytes, &|| Ok(()))
        .map_err(|e| format!("{}: {e}", args.output.display()))?;
    let checked = look(&file, Some(&args.game))?;
    Ok(format!(
        "{}{notes}Written:    {} ({} bytes)\n",
        checked.text,
        args.output.display(),
        bytes.len()
    ))
}
