//! Blocks of one's own in a copy of the game: which of its files they replace.

use std::sync::Arc;

use super::{Change, CopyError};
use crate::blocks::{BlockFile, BlockName, Licence, Look, OwnBlock};
use crate::pieces::{Catalog, collision_file, low_model, model_file};
use crate::vfs::Vfs;

/// The game's files that these blocks replace. What a block has nothing of its own for stays the game's.
///
/// # Errors
/// [`CopyError::NoSuchBlock`], and [`CopyError::SameBlock`]: two of them stand for one block of the game.
pub fn changes(blocks: &[Arc<OwnBlock>], catalog: &Catalog) -> Result<Vec<Change>, CopyError> {
    let mut out: Vec<Change> = Vec::new();
    let mut seen = Vec::new();
    for block in blocks {
        let (environment, id) = (block.environment, block.stands_for);
        let name = BlockName { environment, id };
        if seen.contains(&name) {
            return Err(CopyError::SameBlock(name));
        }
        seen.push(name);
        let piece = catalog.env(environment).pieces.get(&id);
        let piece = piece.ok_or(CopyError::NoSuchBlock(name))?;
        // One shape for both heights, and the balloon with its three: all of them are the one on the ground.
        let heights = if piece.has_one_shape() {
            vec![(&block.ground, piece.models(environment))]
        } else {
            let ground = piece.ground_model(environment).into_iter().collect();
            vec![
                (&block.ground, ground),
                (&block.raised, piece.raised_models(environment)),
            ]
        };
        for (part, models) in heights {
            for model in models {
                let far = part.far.as_ref().or(part.look.as_ref());
                let files = [
                    (
                        collision_file(&model),
                        part.shape.as_ref().map(|s| s.bytes().to_vec()),
                    ),
                    (
                        model_file(&model),
                        part.look.as_ref().and_then(look_for_a_ds),
                    ),
                    (model_file(&low_model(&model)), far.and_then(look_for_a_ds)),
                ];
                for (path, bytes) in files {
                    let is_new = !out.iter().any(|c| c.path.eq_ignore_ascii_case(&path));
                    if let Some(bytes) = bytes.filter(|_| is_new) {
                        out.push(Change { path, bytes });
                    }
                }
            }
        }
    }
    Ok(out)
}

/// A look as the DS needs it, a `.nsbmd` file. **There is no writer for that yet: `None`, and the game's own look stays.** Whoever brings one puts it here; everything
/// else that a copy needs is there.
pub(super) fn look_for_a_ds(_: &Look) -> Option<Vec<u8>> {
    None
}

/// How large a file is in a game with these changes, as [`crate::tracks::Placement::game_memory`] asks for it.
pub fn size_with<'a>(vfs: &'a Vfs<'_>, changes: &'a [Change]) -> impl Fn(&str) -> usize + 'a {
    let new: Vec<_> = changes
        .iter()
        .map(|c| (vfs.find(&c.path), c.bytes.len()))
        .collect();
    move |path| {
        let Some(node) = vfs.find(path) else { return 0 };
        let is = new.iter().find(|n| n.0 == Some(node)).map(|n| n.1);
        let games = || {
            vfs.file_info(node)
                .map_or(0, |i| i.uncompressed_size() as usize)
        };
        is.unwrap_or_else(games)
    }
}

/// What stands in a patch for whoever finds it: each block as its own file names it, and what everybody has to know. Nothing else, and nothing of this computer.
pub(super) fn remark(blocks: &[BlockFile]) -> String {
    let text = |s: &str| {
        let s = s.replace('&', "&amp;").replace('<', "&lt;");
        s.replace('>', "&gt;").replace('"', "&quot;")
    };
    let mut out = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<patch>\n".to_owned();
    for b in blocks {
        out += &format!(
            "  <block name=\"{}\" version=\"{}\" stands-for=\"{}\"",
            text(&b.name),
            b.revision,
            b.stands_for()
        );
        if let Some(author) = &b.author {
            out += &format!(" author=\"{}\"", text(author));
        }
        if let Some(licence) = b.licence.as_ref().map(Licence::name) {
            out += &format!(" licence=\"{}\"", text(licence));
        }
        out += "/>\n";
    }
    out += "  <note>Blocks for TrackMania DS (USA). Nothing of the game was found in them. ";
    out += TRIED;
    out += " ";
    out += SAVE;
    out + "</note>\n</patch>\n"
}

/// For everybody who has a copy, or a patch that makes one.
pub const TRIED: &str =
    "Such copies of the game were tried in emulators only, never on a DS, DSi or 3DS.";

/// The same.
pub const SAVE: &str = "Give the copy a name of its own, copy your save, and call that the same: a game and its save belong together by their name, and times on changed tracks would go over your real ones.";
