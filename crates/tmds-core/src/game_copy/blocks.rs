//! Blocks of one's own in a copy of the game: which of its files they replace.

use std::sync::Arc;

use super::{Change, CopyError};
use crate::blocks::{BlockFile, BlockName, Licence, OwnBlock};
use crate::pieces::{Catalog, collision_file, low_model, model_file};
use crate::vfs::Vfs;

/// A block for a copy of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForTheGame {
    pub block: Arc<OwnBlock>,
    pub looks: DsLooks,
}

/// The looks of a block in the DS's own form, as `.nsbmd` files: on the ground and raised, near and in the distance each. **Nothing here makes them:** `tmds_models` does.
/// `None`: the game's stays.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct DsLooks(pub [[Option<Arc<[u8]>>; 2]; 2]);

/// Not every byte.
impl std::fmt::Debug for DsLooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let len = |l: &Option<Arc<[u8]>>| l.as_ref().map(|b| b.len());
        let all = self.0.each_ref().map(|two| two.each_ref().map(len));
        write!(f, "{all:?} bytes")
    }
}

impl ForTheGame {
    /// It is seen as the game's block, whatever look it has.
    pub fn without_looks(block: Arc<OwnBlock>) -> Self {
        let looks = DsLooks::default();
        Self { block, looks }
    }

    pub(super) fn look(&self, is_raised: bool, is_far: bool) -> Option<Vec<u8>> {
        let look = self.looks.0[usize::from(is_raised)][usize::from(is_far)].as_ref();
        look.map(|b| b.to_vec())
    }
}

/// The game's files that these blocks replace. What a block has nothing of its own for stays the game's, and where the game has no model for the distance there comes none.
///
/// # Errors
/// [`CopyError::NoSuchBlock`], and [`CopyError::SameBlock`]: two of them stand for one block of the game.
pub fn changes(
    blocks: &[ForTheGame],
    vfs: &Vfs<'_>,
    catalog: &Catalog,
) -> Result<Vec<Change>, CopyError> {
    let mut out: Vec<Change> = Vec::new();
    let mut seen = Vec::new();
    for one in blocks {
        let block = &one.block;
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
            vec![(false, piece.models(environment))]
        } else {
            let ground = piece.ground_model(environment).into_iter().collect();
            vec![(false, ground), (true, piece.raised_models(environment))]
        };
        for (is_raised, models) in heights {
            let shape = block.part(is_raised).shape.as_ref();
            for model in models {
                let low = model_file(&low_model(&model));
                let far = one.look(is_raised, true);
                let far = far.filter(|_| vfs.find(&low).is_some());
                let files = [
                    (collision_file(&model), shape.map(|s| s.bytes().to_vec())),
                    (model_file(&model), one.look(is_raised, false)),
                    (low, far),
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
pub(super) fn remark<'a>(blocks: impl Iterator<Item = &'a BlockFile>) -> String {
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
