//! `tmds blocks into-game`: a copy of the person's game with blocks of one's own in it (`docs/studio/own-blocks.md` 7).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tmds_core::blocks::{
    BlockFile, BlockName, Finding, Footprint, GamesShapes, Licence, OwnBlock, Part,
};
use tmds_core::game_copy::{Change, CopyError, GameCopy, SAVE, TRIED, size_with};
use tmds_core::pieces::{Catalog, Environment, PieceList, collision_file, low_model, model_file};
use tmds_core::rom::{Rom, SUPPORTED_SIZE};
use tmds_core::tracks::{GameMemory, TrackLibrary, WARN_BELOW_KB};
use tmds_core::vfs::Vfs;
use tmds_models::into_game::{
    ForACopy, for_a_copy, looks_of, medals, other_ground_of, pictures, room, shown, shown_long,
    why_not,
};
use tmds_models::open::{PicturesTogether, ds_looks, is_lifted};

use crate::block_looks::{of_shape, on_the_ds, seen_of, sentences, unseen_paint};
use crate::blocks_cmd::{open, read};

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

/// How large the files of a block are, on the ground and raised: what is driven on, and what is seen, near and in the distance.
fn bytes_at_heights(
    name: BlockName,
    catalog: &Catalog,
    vfs: &Vfs<'_>,
    changed: &[Change],
) -> Vec<[usize; 2]> {
    let Some(piece) = catalog.env(name.environment).pieces.get(&name.id) else {
        return Vec::new();
    };
    let size = size_with(vfs, changed);
    let raised = piece.raised_models(name.environment);
    let heights = [
        piece.ground_model(name.environment),
        raised.first().cloned(),
    ];
    let mut models: Vec<String> = heights.into_iter().flatten().collect();
    models.dedup();
    let look = |m: &String| size(&model_file(m)) + size(&model_file(&low_model(m)));
    let both = models.iter().map(|m| [size(&collision_file(m)), look(m)]);
    both.collect()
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

/// At which heights something is the block's own. `None`: at none.
fn whose(ground: bool, raised: bool, has_one: bool) -> Option<&'static str> {
    match (ground, raised) {
        (false, false) => None,
        (true, true) => Some("yours"),
        (true, false) if has_one => Some("yours"),
        (true, false) => Some("yours on the ground; the game's at the other height"),
        (false, true) => Some("yours raised; the game's at the other height"),
    }
}

/// What one sees, and whether that is what one drives on.
fn seen(file: &BlockFile, has_one: bool) -> String {
    let block = &file.block;
    // The toolkit's window shows such a block lifted, so nobody would expect it.
    let has_heights = file.recipe().and_then(|r| r.ok());
    let has_heights = has_heights.is_some_and(|r| r.heights.iter().any(|h| *h != 0));
    let is_flat = has_heights && [false, true].iter().any(|r| is_lifted(file, *r));
    let parts = [&block.ground, &block.raised];
    let [ground, raised] = parts.map(|p| p.look.is_some());
    let not_both = "You drive over your shape, but see the game's";
    let differ = "where they differ the car floats or sinks in.";
    let mut t = match whose(ground, raised, has_one) {
        None => format!(
            "  Seen: the game's block, since yours has no look{}.",
            if parts.iter().any(|p| p.far.is_some()) {
                " but for the distance"
            } else {
                ""
            }
        ),
        Some(w) => format!("  Seen: {w}."),
    };
    let is_bare = |p: &&&Part| p.shape.is_some() && p.look.is_none();
    if parts.iter().any(|p| is_bare(&p)) {
        let at = if ground || raised {
            " where yours has no look"
        } else {
            ""
        };
        t += &match is_flat {
            true => format!(
                " The real game does not show what you have lifted{at}: one sees its own block as it was, and the car drives over your hill as if through the air."
            ),
            false => format!(" {not_both}{at}: {differ}"),
        };
    }
    if parts.iter().any(|p| p.shape.is_none() && p.look.is_some()) {
        t += " Where you see yours but drive on the game's, the two were compared: what they differ in is below.";
    }
    t + "\n"
}

/// What a block takes of the real game's memory, wherever it stands, with its looks.
fn needs(file: &BlockFile, catalog: &Catalog, vfs: &Vfs<'_>, changed: &[Change]) -> String {
    let heights = bytes_at_heights(file.stands_for(), catalog, vfs, changed);
    let kb = heights.iter().map(|two| two.map(GameMemory::kb_of));
    let all: Vec<usize> = kb.clone().map(|[shape, look]| shape + look).collect();
    let (one, more) = (
        all.iter().max().unwrap_or(&0),
        kb.map(|k| k[0]).max().unwrap_or(0),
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

/// What `check` finds in its shapes, and between what is seen and driven on. Nobody should have to ask for it twice: a car can fall through.
fn found(file: &BlockFile, vfs: &Vfs<'_>, catalog: &Catalog) -> Result<String> {
    let name = file.stands_for();
    let piece = catalog.env(name.environment).pieces.get(&name.id);
    let on = piece.and_then(|p| Footprint::of(catalog, p));
    let on = on.unwrap_or_else(|| Footprint::of_size(file.size));
    let mut out = String::new();
    let seen = seen_of(file, vfs, catalog)?;
    let mut other = other_ground_of(file, vfs, catalog).into_iter();
    for (part, height, seen) in [
        (&file.block.ground, "On the ground", &seen[0]),
        (&file.block.raised, "Raised", &seen[1]),
    ] {
        let mut all = of_shape(file, height == "Raised", &on);
        // The look alone: whoever only lifted a block sees the game's there, and that is said above.
        if let Some(Ok(more)) = seen.as_ref().filter(|_| part.look.is_some()) {
            all.extend(more.iter().cloned());
        }
        all.extend(other.next().flatten());
        // First what a car falls through.
        all.sort_by_key(|f| !matches!(f, Finding::NotInGrid { .. }));
        for f in &all {
            out += &format!("  - {height}: {f}.\n");
        }
    }
    Ok(out)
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
        files.push(file);
    }
    let blocks: Vec<Arc<OwnBlock>> = files.iter().map(|f| f.block.clone()).collect();
    if let Some(copy) = &args.output {
        may_be_called(copy, &args.game)?;
    }

    let mut looks = Vec::new();
    for (file, made) in
        files
            .iter()
            .zip(looks_of(&files.iter().collect::<Vec<_>>(), &vfs, catalog)?)
    {
        looks.push(made.map_err(|no| {
            let part = match (no.raised, no.far && file.block.part(no.raised).far.is_some()) {
                (false, false) => "ground-look",
                (true, false) => "raised-look",
                (false, true) => "ground-far",
                (true, true) => "raised-far",
            };
            format!(
                "{}: {}. Make it simpler, or leave it out: `tmds blocks make --new-version-of` with `--without {part}`",
                shown(&file.name),
                why_not(&no)
            )
        })?);
    }
    for file in &files {
        let other = other_ground_of(file, &vfs, catalog);
        if let Some(why) = unseen_paint(file, &other) {
            return Err(format!("{}: {why}", shown(&file.name)).into());
        }
    }
    let all: Vec<_> = files.iter().zip(looks.iter().map(Vec::as_slice)).collect();
    let ForACopy {
        changes: changed,
        tracks,
        used,
        pictures: own_pictures,
    } = for_a_copy(&all, &library, &vfs)?;
    let mut t = String::new();
    for (file, looks) in files.iter().zip(&looks) {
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
        let [ground, raised] = [&file.block.ground, &file.block.raised].map(|p| p.shape.is_some());
        let has_one = catalog
            .env(name.environment)
            .pieces
            .get(&name.id)
            .is_some_and(|p| p.has_one_shape());
        let _ = writeln!(
            t,
            "  Driven on: {}",
            whose(ground, raised, has_one)
                .unwrap_or("the game's block, since yours is only a look")
        );
        t += &seen(file, has_one);
        if let Some(what) = on_the_ds(looks) {
            let _ = writeln!(t, "  - A DS draws {what}.");
        }
        for s in sentences(looks) {
            let _ = writeln!(t, "  - {s}");
        }
        t += &needs(file, catalog, &vfs, &changed);
        t += &found(file, &vfs, catalog)?;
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
        let _ = writeln!(t, "  {}", medals(&tracks));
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
        let here: Vec<_> = blocks.iter().filter(|b| b.environment == e).collect();
        if here.len() > 1 {
            let of = |b: &&Arc<OwnBlock>| {
                let (environment, id) = (b.environment, b.stands_for);
                bytes_at_heights(BlockName { environment, id }, catalog, &vfs, &changed)
            };
            let bytes = here.iter().flat_map(of).map(|[s, l]| s + l).sum();
            let there = GameMemory::estimate(e, 0, 0, 0).left_in_editor_kb;
            let left = GameMemory::estimate(e, bytes, here.len(), 0).left_in_editor_kb;
            let _ = writeln!(
                t,
                "  All {} of these blocks there on one track, on the ground and raised, take {} KB. The editor has about {there} for all that is on a track.{}",
                here.len(),
                GameMemory::kb_of(bytes),
                match left < WARN_BELOW_KB {
                    true => " So they do not go together on one.",
                    false => "",
                }
            );
        }
        if let Some((_, sum)) = own_pictures.iter().find(|p| p.0 == e) {
            let _ = writeln!(
                t,
                "  They have {}. All of them fit into a race together: it has room for {}.",
                pictures(*sum),
                pictures(PicturesTogether::left(e))
            );
        }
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
        let all = files.iter().cloned().zip(looks.iter().map(|l| ds_looks(l)));
        let patch = copy.patch(rom.data(), &all.collect::<Vec<_>>(), catalog, &games);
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

    #[test]
    fn one_file_in_two_ways() {
        let one = |a: &str, b: &str| is_one_file(Path::new(a), Path::new(b));
        assert!(one("x.nds", "./x.nds") && one("x.nds", "X.NDS") && one("src/../x.nds", "x.nds"));
        assert!(!one("x.nds", "x.bps") && !one("src/x.nds", "x.nds"));
    }
}
