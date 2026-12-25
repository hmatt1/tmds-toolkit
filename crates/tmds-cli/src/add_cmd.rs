//! `tmds blocks add-to-game`: a copy of the person's game with blocks of one's own **beside** the game's (`docs/studio/own-blocks.md` 7.7 to 7.9). Hidden: it is not offered yet.

use std::fmt::Write as _;
use std::path::PathBuf;

use tmds_core::blocks::{BlockFile, BlockName};
use tmds_core::game_copy::numbers::{
    Numbered, Numbers, NumbersError, add_to_game as make, replaced_in,
};
use tmds_core::game_copy::{SAVE, TRIED};
use tmds_core::pieces::Catalog;
use tmds_core::rom::{Rom, SUPPORTED_SIZE};
use tmds_core::vfs::Vfs;

use tmds_models::into_game::shown;

use crate::blocks_cmd::{open, read};
use crate::into_game_cmd::may_be_called;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(clap::Args)]
pub struct AddToGameArgs {
    /// The blocks, files like `hill.tmdsblock`: each gets a number of its own, beside the game's block that it stands for.
    #[arg(required = true)]
    blocks: Vec<PathBuf>,
    /// Your ROM. It is only read.
    #[arg(long, value_name = "ROM")]
    game: PathBuf,
    /// The copy that you had before, if there is one: every block keeps its number, and so do your tracks. It is only read. Give all blocks again that you still need.
    #[arg(long, value_name = "OLD-COPY")]
    like: Option<PathBuf>,
    /// The new copy. It must not be there yet, and needs a name of its own. Without this it is only said what would happen.
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,
}

fn by(author: Option<&str>) -> String {
    author.map_or_else(String::new, |a| format!(" by {}", shown(a)))
}

fn all(names: &[BlockName]) -> String {
    let names: Vec<String> = names.iter().map(BlockName::to_string).collect();
    names.join(", ")
}

pub fn add_to_game(args: &AddToGameArgs) -> Result<String> {
    let data = read(&args.game, "the ROM", SUPPORTED_SIZE)?;
    let rom = Rom::open(&data)?;
    let vfs = Vfs::from_rom(&rom)?;
    let catalog = Catalog::from_rom(&rom, &vfs)?;
    let mut files: Vec<BlockFile> = Vec::new();
    for path in &args.blocks {
        let file = open(path)?;
        file.fits(&catalog)
            .map_err(|e| format!("{}: {e}", shown(&file.name)))?;
        files.push(file);
    }
    if let Some(copy) = &args.output {
        may_be_called(copy, &args.game)?;
        if args
            .like
            .as_ref()
            .is_some_and(|l| tmds_files::belongs_to(copy, l))
        {
            return Err("the new copy cannot be called like the old one: they would have one save. Give it another name, then copy the old copy's save and call that the same".into());
        }
    }
    let old = args
        .like
        .as_ref()
        .map(|p| read(p, "the old copy", SUPPORTED_SIZE))
        .transpose()?;
    let numbers = match &old {
        Some(old) => Numbers::of_copy(old, &rom)?,
        None => Numbers::default(),
    };
    let named = |id| {
        let file = files.iter().find(|f| f.id == id);
        file.map_or_else(String::new, |f| shown(&f.name))
    };
    let (copy, given) = make(&rom, &catalog, &files, &numbers).map_err(|e| match e {
        NumbersError::Twice(id) => format!("{} is there twice", named(id)),
        NumbersError::AnotherBlock { id, .. } => format!("{}: {e}", named(id)),
        e => e.to_string(),
    })?;

    let mut t = String::new();
    for (file, number) in files.iter().zip(&given.numbers) {
        let was = numbers.list().iter().find(|n| n.id == file.id);
        let since = match was {
            Some(n) if n.is_there => "as in the old copy",
            Some(_) => "its number from before; it was not in the old copy",
            None => "new",
        };
        let _ = writeln!(
            t,
            "{number}: {}, version {}{}, beside {} ({since})",
            shown(&file.name),
            file.revision,
            by(file.author.as_deref()),
            file.stands_for()
        );
        if let Some(c) = given.changed.iter().find(|c| c.number == *number) {
            let _ = writeln!(
                t,
                "  Its shape is not that of version {} in the old copy. Tracks with it are other tracks now: times and ghosts on them no longer count.",
                c.revisions[0]
            );
        }
    }
    let line = |n: &Numbered| {
        format!(
            "  {}: {}, version {}{}\n",
            n.number,
            shown(&n.name),
            n.revision,
            by(n.author.as_deref())
        )
    };
    if !given.missing.is_empty() {
        let _ = writeln!(
            t,
            "\nMISSING: these are in the old copy and not among the blocks you gave. A track that has one of them cannot be used in the new copy: the game knows no such block and may stop."
        );
        given.missing.iter().for_each(|n| t += &line(n));
        let _ = writeln!(
            t,
            "  If you need those tracks, give these blocks, too. Their numbers are never given to other blocks."
        );
    }
    if let Some(old) = &old {
        let replaced = replaced_in(old, &rom, &catalog)?;
        if !replaced.is_empty() {
            let _ = writeln!(
                t,
                "\nIn the old copy some of the game's own blocks were replaced: {}. In the new one they are the game's again, so tracks with them are other tracks there, and nothing in the game says so.",
                all(&replaced)
            );
        }
    } else {
        let _ = writeln!(
            t,
            "\nThese numbers go by no older copy. If you have one, and tracks with added blocks, give it with --like: a track knows only the numbers, and in this copy they can be other blocks."
        );
    }
    let _ = writeln!(
        t,
        "\nTracks with these blocks belong to this copy and to those that are made like it. Never put such a save into your real game, and don't send such a track to somebody's game: there the number is no block, or another one. To share a track, share it out of this program.\nA block is given away as its file. There is no patch for added blocks, and a copy is for yourself.\nFor now they look like the blocks they stand beside, with a figure on the icon.\nRoom in the game: {} KB are left.",
        copy.room_left / 1024
    );
    let Some(path) = &args.output else {
        let _ = writeln!(
            t,
            "\nNothing was written. For the copy say where: -o my-blocks.nds"
        );
        return Ok(t);
    };
    tmds_files::write_new(path, copy.bytes(), &|| Ok(()))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let _ = writeln!(
        t,
        "\nWritten:    {}. Keep it: the next copy needs it, for --like\n{TRIED}\n{SAVE}",
        path.display()
    );
    if args.like.is_some() {
        let _ = writeln!(
            t,
            "Your tracks with added blocks are in the save of the old copy: that is the one to copy."
        );
    }
    Ok(t)
}
