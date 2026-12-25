//! `tmds blocks into-game`: a copy of the person's game with blocks of one's own in it (`docs/studio/own-blocks.md` 7).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tmds_core::blocks::{
    BlockFile, BlockName, Finding, Footprint, GamesShapes, Licence, OwnBlock, Part, findings,
};
use tmds_core::game_copy::{Change, CopyError, GameCopy, SAVE, TRIED, changes, size_with};
use tmds_core::pieces::{Catalog, Environment, PieceList, collision_file, low_model, model_file};
use tmds_core::rom::{Rom, SUPPORTED_SIZE};
use tmds_core::tracks::{GameMemory, PlaceOptions, TrackLibrary, TrackSource, WARN_BELOW_KB};
use tmds_core::vfs::Vfs;

use crate::blocks_cmd::{open, read, shown};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(clap::Args)]
pub struct IntoGameArgs {
    /// The blocks, files like `hill.tmdsblock`: each takes the place of the game's block that it stands for, on every track.
    #[arg(required = true)]
    blocks: Vec<PathBuf>,
    /// Your ROM. It is only read.
    #[arg(long, value_name = "ROM")]
    game: PathBuf,
    /// The copy, like `my-blocks.nds`. It must not be there yet, and needs a name of its own: a copy that is called like your game, or like a save beside it, would write over that save. Without this it is only said what would happen.
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// The difference as a patch in the BPS form, like `my-blocks.bps`: small, and nothing of the game is in it. Whoever applies it needs the same game. It must not be there yet.
    #[arg(long, value_name = "FILE")]
    patch: Option<PathBuf>,
}

/// How many KB the fullest of the game's 30 races of an environment leaves, with its three ghosts: measured in all of them (`docs/studio/real-ds.md` 3.3).
/// [`tmds_core::tracks::GameMemory`] would say too much for those: it is for tracks without ghosts, and in these races 37 to 457 KB too high.
const LEAST_LEFT_KB: [i32; 3] = [150, 374, 182];

/// One of the game's tracks that has one of the blocks.
pub struct OnTrack {
    pub name: String,
    /// It stands there at a height for which the block has something.
    pub is_changed: bool,
    pub environment: Environment,
    /// So many KB more than with the game's own blocks does the real game need there.
    pub more_kb: i32,
}

/// The game's tracks that have one of these blocks, and every block that any track has.
pub fn on_tracks(
    library: &TrackLibrary,
    vfs: &Vfs<'_>,
    blocks: &[Arc<OwnBlock>],
    changes: &[Change],
) -> Result<(Vec<OnTrack>, BTreeSet<String>)> {
    let (is, was) = (size_with(vfs, changes), size_with(vfs, &[]));
    let (mut tracks, mut used) = (Vec::new(), BTreeSet::new());
    for source in TrackSource::with_track_table() {
        let track = library.load(vfs, &source, PlaceOptions::default())?;
        let p = &track.placement;
        let environment = p.environment;
        let (mut is_there, mut is_changed) = (false, false);
        for q in &p.pieces {
            let id = q.id;
            used.insert(BlockName { environment, id }.to_string());
            let own = blocks
                .iter()
                .find(|b| (b.environment, b.stands_for) == (environment, id));
            is_there |= own.is_some();
            is_changed |= own.is_some_and(|b| *b.part(q.is_on_raised_shape) != Part::default());
        }
        if is_there {
            let more_kb = p.game_memory(&was).left_kb - p.game_memory(&is).left_kb;
            tracks.push(OnTrack {
                name: source.name(),
                is_changed,
                environment,
                more_kb,
            });
        }
    }
    Ok((tracks, used))
}

/// Whether the real game has room for it, on its card and in its memory.
pub fn room(copy: &std::result::Result<GameCopy, CopyError>, tracks: &[OnTrack]) -> String {
    let mut t = String::new();
    let _ = match copy {
        Ok(copy) => writeln!(
            t,
            "Room in the game: it fits, and {} KB are left for more.",
            copy.room_left / 1024
        ),
        Err(e) => writeln!(t, "Room in the game: {e}."),
    };
    let changed = tracks.iter().filter(|t| t.is_changed);
    let Some(most) = changed.max_by_key(|t| t.more_kb - LEAST_LEFT_KB[t.environment.index()])
    else {
        return t;
    };
    let least = LEAST_LEFT_KB[most.environment.index()];
    let _ = if most.more_kb > 0 {
        writeln!(
            t,
            "Its memory: up to {} KB more than before are needed on a track that changes ({}). The fullest of the game's races in {} has about {least} KB left.",
            most.more_kb,
            most.name,
            most.environment.name()
        )
    } else {
        writeln!(t, "Its memory: no more than before.")
    };
    if least - most.more_kb < WARN_BELOW_KB {
        let _ = writeln!(
            t,
            "  That may be too much for the real game: it can freeze, also at the finish. Simpler shapes need less."
        );
    }
    t
}

/// Blocks that are as large as this one and could stand for it, and that no track of the game has.
fn unused_like(catalog: &Catalog, used: &BTreeSet<String>, block: &OwnBlock) -> Vec<String> {
    let of = catalog.env(block.environment);
    let Some(mine) = of.pieces.get(&block.stands_for) else {
        return Vec::new();
    };
    let shape = |p| catalog.shape(p).map(|s| (s.size, s.grid.clone()));
    let all = of.pieces.values().filter(|p| {
        p.list == PieceList::TopFolder
            && shape(p) == shape(mine)
            && of.roles_of(p.id).is_empty()
            && (block.raised == Part::default() || !p.has_one_shape())
    });
    let name = |id| {
        BlockName {
            environment: block.environment,
            id,
        }
        .to_string()
    };
    all.map(|p| name(p.id))
        .filter(|n| !used.contains(n))
        .collect()
}

/// **Refused, and not only warned of:** another name costs nothing, and a save that was written over does not come back.
pub fn may_be_called(copy: &Path, game: &Path) -> Result<()> {
    let then =
        "Give the copy a name of its own, and only then copy your save and call that the same";
    if tmds_files::belongs_to(copy, game) {
        return Err(format!(
            "the copy cannot be called like your game, also not in another folder: emulators and flash cards find a save by the name of the game, and times on changed tracks would go over your real ones. {then}"
        )
        .into());
    }
    if let Some(save) = tmds_files::saves_of(copy).first() {
        return Err(format!(
            "{}: this save would belong to the copy, since emulators and flash cards find a save by the name of the game, and the copy would write over it. {then}",
            save.display()
        )
        .into());
    }
    Ok(())
}

/// Two ways to say one file: `x.nds` and `./X.nds`.
fn is_one_file(a: &Path, b: &Path) -> bool {
    let place = |p: &Path| {
        let folder = p
            .parent()
            .filter(|f| *f != Path::new(""))
            .unwrap_or(Path::new("."));
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        (
            folder.canonicalize().unwrap_or_else(|_| folder.to_owned()),
            name,
        )
    };
    place(a) == place(b)
}

/// Somebody else's words within a longer sentence of ours.
fn shown_long(s: &str) -> String {
    let never = tmds_core::names::is_never_in_a_name;
    s.chars().map(|c| if never(c) { '?' } else { c }).collect()
}

/// What a block takes of the real game's memory, wherever it stands. Its look stays the game's, so that counts as it is there.
fn needs(file: &BlockFile, catalog: &Catalog, vfs: &Vfs<'_>, changed: &[Change]) -> String {
    let name = file.stands_for();
    let Some(piece) = catalog.env(name.environment).pieces.get(&name.id) else {
        return String::new();
    };
    let size = size_with(vfs, changed);
    let raised = piece.raised_models(name.environment);
    let heights = [
        piece.ground_model(name.environment),
        raised.first().cloned(),
    ];
    let mut models: Vec<String> = heights.into_iter().flatten().collect();
    models.dedup();
    let shape = |m: &String| GameMemory::kb_of(size(&collision_file(m)));
    let all: Vec<usize> = models
        .iter()
        .map(|m| {
            shape(m) + GameMemory::kb_of(size(&model_file(m)) + size(&model_file(&low_model(m))))
        })
        .collect();
    let (one, more) = (
        all.iter().max().unwrap_or(&0),
        models.iter().map(shape).max().unwrap_or(0),
    );
    let both = if all.len() > 1 {
        format!(
            ", {} KB if it stands there on the ground and raised",
            all.iter().sum::<usize>()
        )
    } else {
        String::new()
    };
    format!(
        "  Memory: about {one} KB on a track that has it{both}. If several touch each other, {more} KB more for each, up to nine.\n"
    )
}

/// What `check` finds in its shapes. Nobody should have to ask for it twice: a car can fall through.
fn found(file: &BlockFile, catalog: &Catalog) -> String {
    let name = file.stands_for();
    let piece = catalog.env(name.environment).pieces.get(&name.id);
    let on = piece.and_then(|p| Footprint::of(catalog, p));
    let on = on.unwrap_or_else(|| Footprint::of_size(file.size));
    let mut out = String::new();
    for (part, height) in [
        (&file.block.ground, "On the ground"),
        (&file.block.raised, "Raised"),
    ] {
        let shape = part.shape.as_ref();
        let mut all = shape.map_or_else(Vec::new, |s| findings(s, &on, name.environment));
        // First what a car falls through.
        all.sort_by_key(|f| !matches!(f, Finding::NotInGrid { .. }));
        for f in &all {
            out += &format!("  - {height}: {f}.\n");
        }
    }
    out
}

pub fn into_game(args: &IntoGameArgs) -> Result<String> {
    let data = read(&args.game, "the ROM", SUPPORTED_SIZE)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let library = TrackLibrary::from_rom(&rom, &vfs)?;
    let catalog = &library.catalog;

    let mut files: Vec<BlockFile> = Vec::new();
    for path in &args.blocks {
        let file = open(path)?;
        file.fits(catalog)
            .map_err(|e| format!("{}: {e}", shown(&file.name)))?;
        if let Some(other) = files.iter().find(|f| f.stands_for() == file.stands_for()) {
            return Err(format!(
                "{} and {} both stand for {}: a copy of the game can have only one of them",
                shown(&other.name),
                shown(&file.name),
                file.stands_for()
            )
            .into());
        }
        if file.block.ground.shape.is_none() && file.block.raised.shape.is_none() {
            return Err(format!(
                "{} has a look only, and this version cannot bring looks into the real game yet: it would change nothing there",
                shown(&file.name)
            )
            .into());
        }
        files.push(file);
    }
    let blocks: Vec<Arc<OwnBlock>> = files.iter().map(|f| f.block.clone()).collect();
    if let Some(copy) = &args.output {
        may_be_called(copy, &args.game)?;
    }

    let changed = changes(&blocks, catalog)?;
    let (tracks, used) = on_tracks(&library, &vfs, &blocks, &changed)?;
    let mut t = String::new();
    for file in &files {
        let name = file.stands_for();
        let by = file.author.as_deref().map(|a| format!(" by {}", shown(a)));
        let licence = file
            .licence
            .as_ref()
            .map_or("no licence said", Licence::name);
        let _ = writeln!(
            t,
            "{}, version {}{}, {licence}, takes the place of {name}.",
            shown(&file.name),
            file.revision,
            by.unwrap_or_default()
        );
        let heights = [
            (&file.block.ground, "on the ground"),
            (&file.block.raised, "raised"),
        ];
        let has: Vec<&str> = heights
            .iter()
            .filter(|h| h.0.shape.is_some())
            .map(|h| h.1)
            .collect();
        let is_both = catalog
            .env(name.environment)
            .pieces
            .get(&name.id)
            .is_some_and(|p| p.has_one_shape());
        let _ = writeln!(
            t,
            "  Driven on: yours{}",
            if is_both || has.len() == 2 {
                String::new()
            } else {
                format!(" {}; the game's at the other height", has.join(", "))
            }
        );
        let _ = writeln!(
            t,
            "  Seen: the game's block{} You drive over your shape, but see the game's: where they differ the car floats or sinks in.",
            if file.looks().next().is_some() {
                ". This version cannot bring the look of yours into the real game yet."
            } else {
                ", since yours has no look."
            }
        );
        t += &needs(file, catalog, &vfs, &changed);
        t += &found(file, catalog);
        let free = unused_like(catalog, &used, &file.block);
        if !used.contains(&name.to_string()) {
            let _ = writeln!(
                t,
                "  None of the game's tracks has {name}, so they all stay as they are."
            );
        } else if !free.is_empty() {
            let _ = writeln!(
                t,
                "  Blocks of the same size that none of the game's tracks has: {}. One made for these changes no track of the game.",
                free.join(", ")
            );
        }
    }
    let names: Vec<&str> = tracks
        .iter()
        .filter(|t| t.is_changed)
        .map(|t| &t.name[..])
        .collect();
    if names.is_empty() {
        let _ = writeln!(t, "\nNo track of the game changes.");
    } else {
        let _ = writeln!(
            t,
            "\n{} of the game's 123 tracks change: {}",
            names.len(),
            names.join(", ")
        );
        let _ = writeln!(
            t,
            "  Their medals and ghosts were driven on the game's blocks and no longer fit."
        );
    }
    let _ = writeln!(
        t,
        "Tracks of your own in the save that have these blocks change as well."
    );
    let environments: BTreeSet<usize> = blocks.iter().map(|b| b.environment.index()).collect();
    for e in Environment::ALL
        .into_iter()
        .filter(|e| environments.contains(&e.index()))
    {
        let _ = writeln!(
            t,
            "On a track of your own in {} the memory comes on top of that of its other blocks. It has to be driven in the game's editor first, which has {} KB less than a race. With too much the game freezes.",
            e.name(),
            GameMemory::taken_by_the_editor(e)
        );
    }
    let copy = GameCopy::of(&rom, &changed);
    t += &room(&copy, &tracks);
    let copy = copy?;

    if args.output.is_none() && args.patch.is_none() {
        let _ = writeln!(
            t,
            "\nNothing was written. For the copy say where: -o my-blocks.nds"
        );
        return Ok(t);
    }
    // Said before the first one is written, so that there is no half of it.
    if let (Some(a), Some(b)) = (&args.output, &args.patch)
        && is_one_file(a, b)
    {
        return Err("the copy and the patch need two names".into());
    }
    for path in args.output.iter().chain(&args.patch) {
        if path.symlink_metadata().is_ok() {
            return Err(format!(
                "{}: there is something of that name already, and nothing is ever overwritten",
                path.display()
            )
            .into());
        }
    }
    let write = |path: &PathBuf, bytes: &[u8]| {
        tmds_files::write_new(path, bytes, &|| Ok(()))
            .map_err(|e| format!("{}: {e}", path.display()))
    };
    t.push('\n');
    if let Some(path) = &args.patch {
        let games = GamesShapes::read(&vfs, catalog);
        let patch = copy.patch(rom.data(), &files, catalog, &games);
        let patch = patch.map_err(|e| match e {
            CopyError::NotForAPatch { .. } => format!(
                "{}. A copy for yourself is possible: leave out --patch. `tmds blocks check` says more",
                shown_long(&e.to_string())
            ),
            e => e.to_string(),
        })?;
        write(path, &patch)?;
        let _ = writeln!(
            t,
            "Patch:      {} ({} bytes). It has the blocks in it, and nothing of the game was found in them. It fits only the same game as yours",
            path.display(),
            patch.len()
        );
        let _ = writeln!(
            t,
            "Everybody who gets it can read the names, authors and licences above."
        );
        for file in &files {
            let why = match &file.licence {
                None => "nobody has said a licence for it",
                Some(Licence::Ask) => "its licence says to ask first",
                Some(Licence::Other(_)) => "this version doesn't know its licence",
                Some(_) => continue,
            };
            let _ = writeln!(
                t,
                "  {}: {why}. If it isn't yours, ask {} before you give the patch to anybody.",
                shown(&file.name),
                file.author
                    .as_deref()
                    .map_or("whoever made it".into(), shown)
            );
        }
    }
    if let Some(path) = &args.output {
        if let Err(e) = write(path, copy.bytes()) {
            let patch = args.patch.as_ref();
            let patch =
                patch.map(|p| format!(". The patch is there, and it is good: {}", p.display()));
            return Err(format!("{e}{}", patch.unwrap_or_default()).into());
        }
        let _ = writeln!(
            t,
            "Written:    {}. It is a whole game: for yourself, not for giving away",
            path.display()
        );
        let _ = writeln!(
            t,
            "Everything else in it is as in your game, compared byte for byte."
        );
    }
    let _ = writeln!(t, "{TRIED}\n{SAVE}");
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Below 40 KB the game was seen to freeze. What counts is how much each environment has, not only how much more is needed.
    #[test]
    fn too_much_for_the_games_memory_is_said() {
        let on = |environment, more_kb, is_changed| OnTrack {
            name: format!("{more_kb}"),
            is_changed,
            environment,
            more_kb,
        };
        let say = |all: &[OnTrack]| room(&Err(CopyError::NoRoom { missing: 7 }), all);
        let warns = |all: &[OnTrack]| say(all).contains("it can freeze, also at the finish");
        use Environment::{Desert, Rally, Stadium};
        for (e, most) in [(Stadium, 110), (Desert, 334), (Rally, 142)] {
            assert!(!warns(&[on(e, most, true)]), "{e:?}");
            assert!(warns(&[on(e, most + 1, true)]), "{e:?}");
        }
        // 120 KB more are too much in Stadium, 200 in Desert are not.
        let text = say(&[
            on(Desert, 200, true),
            on(Stadium, 120, true),
            on(Rally, 400, false),
        ]);
        assert!(
            text.contains("up to 120 KB more") && text.contains("Stadium has about 150 KB"),
            "{text}"
        );
        assert!(text.contains("7 bytes are missing"), "{text}");
        assert!(say(&[on(Stadium, -3, true)]).contains("no more than before"));
        assert!(!say(&[on(Stadium, 500, false)]).contains("Its memory"));
    }

    #[test]
    fn one_file_in_two_ways() {
        let one = |a: &str, b: &str| is_one_file(Path::new(a), Path::new(b));
        assert!(one("x.nds", "./x.nds") && one("x.nds", "X.NDS") && one("src/../x.nds", "x.nds"));
        assert!(!one("x.nds", "x.bps") && !one("src/x.nds", "x.nds"));
    }
}
