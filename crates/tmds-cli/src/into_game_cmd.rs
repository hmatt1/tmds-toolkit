//! `tmds blocks into-game`: a copy of the person's game with blocks of one's own in it (`docs/studio/own-blocks.md` 7).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use tmds_core::blocks::{BlockFile, BlockName, FromTheGame, GamesShapes, OwnBlock, Part};
use tmds_core::game_copy::{Change, CopyError, GameCopy, changes, size_with};
use tmds_core::pieces::{Catalog, Environment, PieceList};
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TrackLibrary, TrackSource, WARN_BELOW_KB};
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
    /// The copy, like `my-blocks.nds`. It must not be there yet. Without this it is only said what would happen.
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

pub fn into_game(args: &IntoGameArgs) -> Result<String> {
    let data = read(&args.game, "the ROM", usize::MAX - 1)?;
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
    if args.patch.is_some() {
        let games = GamesShapes::read(&vfs, catalog);
        for file in &files {
            let why = match file.origin(Some(&games)).answer() {
                FromTheGame::NothingFound => continue,
                FromTheGame::Yes => {
                    "something of the game is in it, and a patch is for giving away"
                }
                FromTheGame::NobodyCanSay => {
                    "nobody can say whether something of the game is in it, and a patch is for giving away"
                }
            };
            return Err(format!("no patch with {}: {why}. A copy for yourself is possible: leave out --patch. `tmds blocks check` says more", shown(&file.name)).into());
        }
    }

    let changed = changes(&blocks, catalog)?;
    let (tracks, used) = on_tracks(&library, &vfs, &blocks, &changed)?;
    let mut t = String::new();
    for file in &files {
        let name = file.stands_for();
        let _ = writeln!(
            t,
            "{}, version {}, takes the place of {name}.",
            shown(&file.name),
            file.revision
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
            "  Seen: the game's block{}",
            if file.looks().next().is_some() {
                ". This version cannot bring its look into the real game yet"
            } else {
                ", since it has no look of its own"
            }
        );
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
    if args.output == args.patch {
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
        let patch = copy.patch(rom.data())?;
        write(path, &patch)?;
        let _ = writeln!(
            t,
            "Patch:      {} ({} bytes). It has the blocks in it and nothing of the game, and fits only the same game as yours",
            path.display(),
            patch.len()
        );
    }
    if let Some(path) = &args.output {
        write(path, copy.bytes())?;
        let _ = writeln!(
            t,
            "Written:    {}. It is a whole game: for yourself, not for giving away",
            path.display()
        );
        let _ = writeln!(
            t,
            "Everything else in it is as in your game, compared byte for byte. Use a copy of your save with it: times driven there are not times of the game's own tracks."
        );
        let _ = writeln!(
            t,
            "Such copies were tried in emulators only, never on a DS, DSi or 3DS."
        );
    }
    Ok(t)
}
