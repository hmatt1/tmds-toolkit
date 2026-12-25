//! `tmds blocks check|make` (`lift` is in `lift_cmd.rs`): blocks of one's own (`docs/studio/own-blocks.md`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use tmds_core::blocks::{
    At, BlockFile, BlockId, BlockName, Day, Finding, Footprint, FromTheGame, GamesShapes,
    HALF_HAVE, Licence, Look, MAX_FILE, MAX_LOOK, MOST_TRIANGLES, Origin, OwnBlock, Part, Shape,
    Thing, apart, games_shapes, triangles_of,
};
use tmds_core::game_copy::{ForTheGame, GameCopy, changes};
use tmds_core::hzc::SurfaceType;
use tmds_core::pieces::Catalog;
use tmds_core::rom::{Rom, SUPPORTED_SIZE};
use tmds_core::tracks::{PILLARS_NOTE, TrackLibrary};
use tmds_core::vfs::Vfs;
use tmds_models::open::{FromGame, Whose, ds_looks, is_lifted};

use crate::block_looks::{
    AboutLooks, Looks, Seen, about_looks, compared, from_the_game, looks_of, of_shape, on_the_ds,
    other_ground_of, sentences, together, unseen_paint, why_not,
};
use crate::into_game_cmd::{OnTrack, medals, on_tracks, room, too_full};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// So many names out of the looks are shown.
const NAMES: usize = 50;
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
    /// Your ROM: it says how large the block is that yours stands for, and whether something of the game is in yours. Without it say the size yourself: `"size": [1, 1, 1]`.
    #[arg(long, value_name = "ROM")]
    game: Option<PathBuf>,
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
    /// Leave this out of the new version: then it is the game's again. For several give this several times.
    #[arg(long, value_name = "PART", value_enum)]
    without: Vec<Out>,
    /// The day that is written into the file, like 2026-12-24. Default: today, in UTC.
    #[arg(long)]
    date: Option<String>,
}

/// What can be taken out of a block again.
#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Out {
    GroundShape,
    RaisedShape,
    GroundLook,
    RaisedLook,
    GroundFar,
    RaisedFar,
}

// ---- files ----

pub fn read(path: &Path, what: &str, max: usize) -> Result<Vec<u8>> {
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

/// Somebody else's words: without what turns or hides text.
pub fn shown(s: &str) -> String {
    let never = tmds_core::names::is_never_in_a_name;
    let s = s.chars().take(120);
    s.map(|c| if never(c) { '?' } else { c }).collect()
}

/// What the game says about a block.
struct Beside {
    origin: Origin,
    on: Option<Footprint>,
    /// For each height with a shape but without a look of its own: how far it is from the game's, which is seen there.
    apart: [Option<(i32, [i32; 3])>; 2],
    /// Some of Rally's: the game puts pillars below it.
    has_pillars: bool,
    /// The game's tracks with this block.
    tracks: Vec<OnTrack>,
    /// Whether there is room for it in the real game, and what is said about that.
    fits: bool,
    room: String,
    /// Why it would not be seen as it is, or freeze the game: its pictures or its shape are too much.
    too_much: Option<String>,
    /// Its looks as the real game needs them.
    looks: Looks,
    seen: Seen,
    /// What of the game is in its looks.
    from_game: Vec<(bool, bool, FromGame)>,
    /// Where one drives on another ground than one sees.
    other_ground: [Option<Finding>; 2],
}

fn beside(rom: &Path, file: &BlockFile) -> Result<Beside> {
    let data = read(rom, "the ROM", SUPPORTED_SIZE)?;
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
    let blocks = [file.block.clone()];
    let AboutLooks {
        looks,
        seen: seen_and_driven,
        from_game,
    } = about_looks(file, &vfs, catalog)?;
    let ready = ForTheGame {
        block: file.block.clone(),
        looks: looks.as_ref().map(|l| ds_looks(l)).unwrap_or_default(),
    };
    let changed = changes(&[ready], &vfs, catalog)?;
    let (tracks, _) = on_tracks(&library, &vfs, &blocks, &changed)?;
    let copy = GameCopy::of(&rom, &changed);
    let made = looks.as_ref().map_or(&[][..], Vec::as_slice);
    let pictures = together(&[(file, made)], &vfs, catalog)?;
    let too_much = pictures.err().or_else(|| too_full(&tracks));
    Ok(Beside {
        origin: Origin {
            is_in_a_look: from_game.iter().any(|f| f.2.is_certain()),
            ..file.origin(Some(&games))
        },
        on: Footprint::of(catalog, piece),
        apart,
        room: room(&copy, &tracks),
        fits: copy.is_ok() && too_much.is_none(),
        too_much,
        has_pillars: piece.combo_parts.is_some(),
        tracks,
        looks,
        seen: seen_and_driven,
        from_game,
        other_ground: other_ground_of(file, &vfs, catalog),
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

pub fn look(file: &BlockFile, rom: Option<&Path>) -> Result<Checked> {
    let game = rom.map(|rom| beside(rom, file)).transpose()?;
    let origin = game
        .as_ref()
        .map_or_else(|| file.origin(None), |g| g.origin.clone());
    let environment = file.block.environment;
    let (most, half) = (
        MOST_TRIANGLES[environment.index()],
        HALF_HAVE[environment.index()],
    );
    let on = game.as_ref().and_then(|g| g.on.clone());
    let on = on.unwrap_or_else(|| Footprint::of_size(file.size));
    let stands_for = file.stands_for();

    // First of all whose it is.
    let from_game = game.as_ref().map(|g| &g.from_game[..]);
    let mut t = whose(file, &origin, from_game);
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
    for (i, b) in file.based_on.iter().enumerate() {
        let what = if i == 0 {
            "Based on:   "
        } else {
            "  and that: "
        };
        let name = b.name.as_deref().unwrap_or("a block without a name");
        let by = b.author.as_deref().map(|a| format!(" by {a}"));
        let licence = b.licence.as_ref().map_or("no licence said", Licence::name);
        let _ = writeln!(
            t,
            "{what}{name}, version {}{}, {licence}",
            b.revision,
            by.unwrap_or_default()
        );
    }
    for b in &file.based_on {
        if licence.is_some_and(|l| !l.may_follow(b.licence.as_ref())) {
            let _ = writeln!(
                t,
                "  Its licence allows more than that of the block it is based on, or something else: ask {} first, or take the same one.",
                b.author.as_deref().unwrap_or("its author")
            );
            break;
        }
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
            let beside = format!(
                " ({}'s own blocks: half have up to {half}, the largest {most})",
                environment.name()
            );
            let sum = hex(&shape.sum());
            let _ = writeln!(t, "  Driven on:  {n} triangles{beside}");
            let _ = writeln!(t, "  Surfaces:   {}", words.join(", "));
            let _ = writeln!(t, "  Checksum:   {sum}");
            one["shape"] = json!({ "triangles": n, "surfaces": surfaces, "sha1": sum, "bytes": shape.bytes().len() });
            all = of_shape(file, i == 1, &on);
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
        let is_with_look = part.look.is_some() || is_lifted(file, i == 1);
        let mut unknown = None;
        match game.as_ref().map(|g| &g.seen[i]) {
            None if is_with_look => unknown = Some("that needs --game".to_owned()),
            Some(Some(Ok(more))) => all.extend(more.iter().cloned()),
            Some(Some(Err(why))) => unknown = Some(why.clone()),
            _ => {}
        }
        all.extend(game.as_ref().and_then(|g| g.other_ground[i].clone()));
        for f in &all {
            let _ = writeln!(t, "  - {f}.");
        }
        one["seen_compared_with_driven"] = json!(is_with_look && unknown.is_none());
        found += all.len();
        let mut list: Vec<Value> = all
            .iter()
            .map(|f| {
                let mut one =
                    json!({ "code": f.code(), "message": f.to_string(), "at_raw": f.place() });
                if let Some(spot) = f.spot() {
                    one["apart_raw"] = (spot.by > 0).then_some(spot.by).into();
                    one["area"] = spot.area.into();
                    one["places"] = spot.count.into();
                }
                one
            })
            .collect();
        // What is seen and what is driven on.
        if let Some((far, at)) = game.as_ref().and_then(|g| g.apart[i]) {
            let seen = if is_lifted(file, i == 1) {
                "it has no look of its own: the toolkit shows the game's block, lifted, but in a copy of the game that one is seen as it is, and"
            } else {
                "it has no look of its own, so the game's block is seen, and"
            };
            let text = format!(
                "{seen} what is driven on is up to {:.1} m away from that one's ground, at {}",
                f64::from(far) / 4096.0,
                At(at)
            );
            // Five centimetres can be neither seen nor felt.
            if far > 4096 / 20 {
                let _ = writeln!(t, "  - {text}.");
                found += 1;
                list.push(json!({ "code": "not_what_is_seen", "message": text, "at_raw": at, "apart_raw": far }));
            }
        }
        if let Some(why) = unknown {
            let _ = writeln!(
                t,
                "  Whether one sees what one drives on, nobody can say here: {why}."
            );
            one["seen_not_compared"] = why.into();
        }
        one["findings"] = Value::Array(list);
        parts.push(one);
    }

    if found > 0 {
        let _ = writeln!(
            t,
            "\nPlaces are seen from the middle of the block's first cell: x to the left, y up, z ahead; more cells lie to the right and ahead. In Blender z is up: its z is y here, and its y is z here the other way round."
        );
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
    let more = names.len().saturating_sub(NAMES);
    names.truncate(NAMES);
    if !names.is_empty() {
        let rest = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        let _ = writeln!(
            t,
            "Names inside of its looks, which everybody can read who gets the file:\n  {}{rest}",
            names.join(", ")
        );
    }
    if file.looks().next().is_some() {
        let _ = writeln!(
            t,
            "Pictures can hold more than names: a photo often says where and when it was taken."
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
            "Also in the file, from a newer version or for a look that is no longer there, and kept: {}",
            unknown.join(", ")
        );
    }
    if found == 0 {
        let _ = writeln!(
            t,
            "Nothing found that would be in the way of driving on it."
        );
    }
    if game.is_none() {
        let _ = writeln!(
            t,
            "Without --game nobody has compared it with the game: neither whether there is a block {stands_for} of this size, nor what of the game's tracks would change."
        );
    }
    let made = game.as_ref().and_then(|g| g.looks.as_ref().ok());
    let said = made.map_or_else(Vec::new, |l| sentences(l));
    if let Some(g) = &game {
        let changed: Vec<&str> = g
            .tracks
            .iter()
            .filter(|t| t.is_changed)
            .map(|t| &t.name[..])
            .collect();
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
        if !changed.is_empty() {
            let _ = writeln!(t, "  {}", medals(&g.tracks));
        }
        if !changed.is_empty() || g.tracks.is_empty() {
            t += &g.room;
        }
        if g.has_pillars {
            let _ = writeln!(t, "{PILLARS_NOTE}");
        }
        if file.looks().next().is_some() {
            let _ = match &g.looks {
                Ok(_) => writeln!(t, "  Its look comes along into a copy of the game."),
                Err(no) => writeln!(
                    t,
                    "  It does not come into a copy of the game as it is: {}.",
                    why_not(no)
                ),
            };
            if let Some(what) = g.looks.as_ref().ok().and_then(|l| on_the_ds(l)) {
                let _ = writeln!(t, "  - A DS draws {what}.");
            }
            for s in &said {
                let _ = writeln!(t, "  - {s}");
            }
        }
        if let Some(why) = &g.too_much {
            let _ = writeln!(
                t,
                "  It does not come into a copy of the game as it is: {why}."
            );
        }
        if let Some(why) = unseen_paint(file, &g.other_ground) {
            let _ = writeln!(
                t,
                "  It does not come into a copy of the game as it is: {why}."
            );
        }
    }

    let copied = origin
        .shape
        .map(|c| json!({ "block": c.block.to_string(), "same_triangles": c.same, "of": c.of, "same_corners_from_above": c.corners, "of_corners": c.of_corners }));
    let looks: Vec<String> = origin.looks.iter().map(Thing::to_string).collect();
    // `null`: without the game nobody has.
    let looks_compared = from_game.map(|all| {
        let one = |(raised, far, f): &(bool, bool, FromGame)| {
            let pictures = f.pictures.iter().map(|p| json!({ "picture": shown(&p.name), "of": whose_name(&p.of), "games_picture": p.games_name, "is_the_same": p.is_exact }));
            json!({
                "height": HEIGHTS[usize::from(*raised)], "far": far,
                "pictures": f.count, "pictures_not_read": f.unread, "pictures_of_the_game": pictures.collect::<Vec<_>>(),
                "shapes": f.are_shapes_compared,
                "shape_copied_from": f.shape.as_ref().map(|s| json!({ "of": whose_name(&s.of), "same_triangles": s.same, "of_triangles": s.triangles, "same_corners": s.corners, "of_corners": s.of_corners })),
            })
        };
        all.iter().map(one).collect::<Vec<_>>()
    });
    let says: Vec<Option<String>> = file
        .made_from
        .things()
        .map(|m| m.map(|m| m.to_string()))
        .collect();
    let before = |b: &tmds_core::blocks::Before| json!({ "id": b.id.to_string(), "revision": b.revision, "name": b.name, "author": b.author, "licence": b.licence.as_ref().map(Licence::name) });
    let based_on: Vec<Value> = file.based_on.iter().map(before).collect();
    let j = json!({
        "id": file.id.to_string(), "revision": file.revision, "name": file.name, "author": file.author,
        "licence": licence.map(Licence::name), "changed": file.changed.map(|d| d.to_string()),
        "stands_for": stands_for.to_string(), "size": file.size, "based_on": based_on,
        "compared_with_the_game": game.is_some(), "something_of_the_game": origin.answer().code(),
        "shape_copied_from": copied, "looks_made_from": looks, "looks_made_from_unknown": origin.looks_unknown, "says_made_from": says,
        "parts": parts, "names_in_looks": names, "names_in_looks_more": more, "looks_unread": unread, "unknown_entries": unknown,
        "fits_into_the_game": game.as_ref().map(|g| g.fits), "looks_come_into_the_game": game.as_ref().map(|g| g.looks.as_ref().is_ok_and(|l| !l.is_empty())),
        "looks_compared": looks_compared,
        "looks_on_the_ds": made.map(|all| all.iter().map(|l| json!({ "height": HEIGHTS[usize::from(l.raised)], "far": l.far, "polygons": l.polygons, "corners": l.corners, "bytes": l.bytes.len() })).collect::<Vec<_>>()),
        "looks_in_the_game": said, "looks_not_in_the_game": game.as_ref().and_then(|g| g.looks.as_ref().err()).map(why_not),
        "has_pillars": game.as_ref().map(|g| g.has_pillars),
        "tracks_of_the_game": game.as_ref().map(|g| {
            let one = |t: &OnTrack| json!({ "track": t.name, "would_change": t.is_changed, "other_ground": t.is_other_ground, "memory_more_kb": t.more_kb });
            g.tracks.iter().map(one).collect::<Vec<_>>()
        }),
    });
    Ok(Checked {
        text: t,
        json: format!("{j:#}\n"),
    })
}

/// `sta/0x02`, or the path of another model.
fn whose_name(of: &Whose) -> String {
    match of {
        Whose::Block(b) => b.to_string(),
        Whose::File(path) => path.clone(),
    }
}

/// Whether something of the game is in it, in the first lines.
///
/// `from_game`: what comparing its looks with the game has shown. `None`: without the game.
fn whose(
    file: &BlockFile,
    origin: &Origin,
    from_game: Option<&[(bool, bool, FromGame)]>,
) -> String {
    let mut t = String::new();
    let name = |t: &Thing| match t {
        Thing::Block(b) => format!("the game's block {b}"),
        Thing::Car(..) => format!("the game's car {t}"),
    };
    if let Some(c) = &origin.shape {
        let _ = if c.is_exact() {
            writeln!(
                t,
                "{} of {} triangles are exactly those of the game's block {}.",
                c.same, c.of, c.block
            )
        } else {
            writeln!(
                t,
                "It has corners at {} of the {} places where the game's block {} has them, at other heights: it looks like that one, lifted.",
                c.corners, c.of_corners, c.block
            )
        };
    }
    for l in &origin.looks {
        let _ = writeln!(
            t,
            "Its look was made from {}, as a note in it says.",
            name(l)
        );
    }
    if origin.looks_unknown {
        let _ = writeln!(
            t,
            "Its look was made from something unknown of the game, as a note in it says."
        );
    }
    for s in from_the_game(from_game.unwrap_or_default()) {
        let _ = writeln!(t, "{s}");
    }
    if origin.is_said {
        let said = file.made_from.things();
        let mut said: Vec<String> = said
            .map(|m| {
                m.as_ref()
                    .map_or("something unknown of the game".into(), name)
            })
            .collect();
        said.dedup();
        let _ = writeln!(
            t,
            "The file says that it was made from {}.",
            said.join(", ")
        );
    }
    let _ = match origin.answer() {
        FromTheGame::Yes => writeln!(
            t,
            "So something of the game is in it: it is for your own computer, not for giving away.\n"
        ),
        FromTheGame::NothingFound => writeln!(
            t,
            "Nothing of the game was found in it. A block of the game with other heights would be found, but not one that was moved or turned as a whole.\n"
        ),
        FromTheGame::NobodyCanSay => {
            let block = &file.block;
            let has_shape = block.ground.shape.is_some() || block.raised.shape.is_some();
            let of_looks = match from_game {
                Some(f) => compared(f),
                None => "its look is compared only with --game".into(),
            };
            let why = [
                (
                    from_game.is_none() && has_shape,
                    "its shapes are compared only with --game".to_owned(),
                ),
                (
                    file.has_unknown(),
                    "there is something in it that only a newer version knows".into(),
                ),
                (file.looks().next().is_some(), of_looks),
            ];
            let why: Vec<&str> = why.iter().filter(|w| w.0).map(|w| w.1.as_str()).collect();
            writeln!(
                t,
                "Whether something of the game is in it, nobody can say here: {}.\n",
                why.join("; ")
            )
        }
    };
    t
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
pub fn new_id() -> BlockId {
    let seeded = std::collections::hash_map::RandomState::new();
    BlockId(seeded.build_hasher().finish().to_be_bytes())
}

pub fn today() -> Result<Day> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    let days = u32::try_from(now.as_secs() / 86_400)?;
    Day::parse(&crate::drive_cmd::date_text(days))
        .ok_or_else(|| "the clock of this computer is wrong".into())
}

/// Its looks in the DS's own form go into the file, so that others need no writer for that. Those of other looks go out.
fn keep_ready_looks(file: &mut BlockFile, vfs: &Vfs<'_>, catalog: &Catalog) -> Result<()> {
    // What cannot be made is said by `look`. In the toolkit it is seen all the same.
    let made = looks_of(&[file], vfs, catalog)?.remove(0);
    for l in made.unwrap_or_default() {
        // What is the game's own stays out: whoever has the game can make it again.
        if !l.has_the_games_lamps {
            file.set_ready_look(l.raised, l.far, l.writer, l.bytes);
        }
    }
    Ok(())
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
    const KEYS: [&str; 8] = [
        "stands_for",
        "size",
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

    let size = given.get("size").map(|v| {
        let all: Option<Vec<u8>> = v.as_array().and_then(|a| {
            let one = |n: &Value| u8::try_from(n.as_u64()?).ok();
            a.iter().map(one).collect()
        });
        let all = all.and_then(|a| <[u8; 3]>::try_from(a).ok());
        all.ok_or("size is the block's size in cells, like [1, 1, 1]")
    });
    let size = size.transpose()?;
    let data = args.game.as_deref();
    let data = data.map(|p| read(p, "the ROM", SUPPORTED_SIZE));
    let data = data.transpose()?;
    let rom = data.as_deref().map(Rom::open).transpose()?;
    let vfs = rom.as_ref().map(Vfs::from_rom).transpose()?;
    // The game's blocks, and all their triangles.
    let game = match (&rom, &vfs) {
        (Some(rom), Some(vfs)) => {
            let catalog = Catalog::from_rom(rom, vfs)?;
            let games = GamesShapes::read(vfs, &catalog);
            Some((catalog, games))
        }
        _ => None,
    };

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
            let is = game.as_ref().and_then(|(catalog, _)| {
                let piece = catalog.env(block.environment).pieces.get(&block.id)?;
                Some(catalog.shape(piece)?.size)
            });
            if game.is_none() && size.is_none() {
                return Err("say how large the block is that it stands for, in cells: \"size\": [1, 1, 1]. Or give your ROM with --game, which knows it".into());
            }
            let own = OwnBlock {
                environment: block.environment,
                stands_for: block.id,
                ground: Part::default(),
                raised: Part::default(),
            };
            // One that is not there is refused below.
            BlockFile::new(own, new_id(), name, size.or(is).unwrap_or([1; 3]))
        }
    };
    if stands_for.is_some_and(|b| b != file.stands_for()) {
        return Err(format!(
            "the block from before stands for {}: for another one make a new block",
            file.stands_for()
        )
        .into());
    }
    if size.is_some_and(|s| s != file.size) {
        return Err("the block from before has another size".into());
    }
    if let Some(name) = text("name")? {
        file.name = name.to_owned();
    }
    if let Some(author) = text("author")? {
        if let Some(theirs) = file.author.as_deref().filter(|a| *a != author) {
            return Err(format!(
                "the version before is by {theirs}. If you have changed somebody else's block, make yours with --based-on instead of --new-version-of: it is another block then, and says where it is from"
            )
            .into());
        }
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
    for out in &args.without {
        let (ground, raised) = (&mut block.ground, &mut block.raised);
        match out {
            Out::GroundShape => ground.shape = None,
            Out::RaisedShape => raised.shape = None,
            Out::GroundLook => ground.look = None,
            Out::RaisedLook => raised.look = None,
            Out::GroundFar => ground.far = None,
            Out::RaisedFar => raised.far = None,
        }
    }
    if let Some(old) = before.as_ref().filter(|_| args.new_version_of.is_some()) {
        let shapes = |b: &OwnBlock| [b.ground.shape.clone(), b.raised.shape.clone()];
        if shapes(&old.block) != shapes(&block) {
            notes += "  Drives on the version before don't count on this one. Keep that file: it is needed to look at them and to check them.\n";
        }
    }
    file.block = Arc::new(block);
    file.remove_old_ready_looks();
    if let (Some((catalog, _)), Some(vfs)) = (&game, &vfs) {
        file.fits(catalog)?;
        keep_ready_looks(&mut file, vfs, catalog)?;
    }
    // Written by itself, so that nobody has to think of it. **Only ever more:** what a version before was made from stays said, also when nothing of it is found any more.
    let origin = file.origin(game.as_ref().map(|g| &g.1));
    if let Some(c) = &origin.shape {
        file.made_from.add(Thing::Block(c.block), true, false);
    }
    for thing in &origin.looks {
        file.made_from.add(*thing, false, true);
    }
    if origin.looks_unknown {
        file.made_from.add_unknown();
    }
    if origin.is_said && origin.shape.is_none() && origin.looks.is_empty() && !origin.looks_unknown
    {
        notes += "  It still says that it was made from something of the game, since a version before was. If nothing of that is left in it, make it as a new block.\n";
    }

    let bytes = file.write()?;
    tmds_files::write_new(&args.output, &bytes, &|| Ok(()))
        .map_err(|e| format!("{}: {e}", args.output.display()))?;
    let checked = look(&file, args.game.as_deref())?;
    Ok(format!(
        "{}{notes}Written:    {} ({} bytes)\n",
        checked.text,
        args.output.display(),
        bytes.len()
    ))
}
