//! All looks of a block's file in the game's own form, for a copy of the game (`docs/studio/own-blocks.md` 7).

use std::sync::Arc;

use tmds_core::blocks::BlockFile;
use tmds_core::game_copy::DsLooks;
use tmds_core::nsbmd::Nsbmd;

use super::nsbmd::{game_look_of, place_of};
use super::{ByName, Game, LOOK_WRITER, LookAt, Opened, OwnPictures, StandsFor, Subject};

/// One look of a block as a file of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockLook {
    pub raised: bool,
    pub far: bool,
    pub bytes: Arc<[u8]>,
    /// Which writer made it: this one, or a newer one whose work is in the block's file.
    pub writer: u32,
    /// What is different there, in sentences. **Names can be a stranger's.**
    pub said: Vec<String>,
    /// As [`super::GameLook::has_the_games_lamps`].
    pub has_the_games_lamps: bool,
}

/// Why there is none, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoLook {
    pub raised: bool,
    pub far: bool,
    /// Goes on after "It can't be put into the game: ". **Names can be a stranger's.**
    pub why: String,
}

/// Makes every look that the file has: near ones, and one for the distance wherever the game has a model for that. **A ready one in the file is only taken if a newer writer made it:** what
/// this writer would make is made here, so nobody has to believe a stranger's file.
///
/// # Errors
/// [`NoLook`]: the first one that cannot be made.
pub fn block_looks(file: &BlockFile, game: &Game<'_>) -> Result<Vec<BlockLook>, NoLook> {
    let block = &file.block;
    let mut out = Vec::new();
    for (raised, far) in [(false, false), (false, true), (true, false), (true, true)] {
        let Some(look) = block.look_at(raised, far) else {
            continue;
        };
        let at = LookAt {
            environment: block.environment,
            id: block.stands_for,
            raised,
            far,
        };
        let is_only_far = far && block.part(raised).far.is_some();
        let own = OwnPictures::default();
        let made = game_look_of(look.bytes(), at, game, own, is_only_far);
        let newer = file.ready_look(raised, far);
        let newer = newer.filter(|(w, b)| *w > LOOK_WRITER && is_whole(b));
        if let Some((writer, bytes)) = newer {
            // Where the game has no model for the distance, it has a use for none.
            if made.as_ref().is_ok_and(|l| l.replaces.is_empty()) {
                continue;
            }
            out.push(BlockLook {
                raised,
                far,
                bytes: bytes.clone(),
                writer,
                said: vec![
                    "A newer version of the toolkit has made it ready, and it is taken as it is."
                        .into(),
                ],
                has_the_games_lamps: false,
            });
            continue;
        }
        let made = made.map_err(|why| NoLook { raised, far, why })?;
        if made.replaces.is_empty() {
            continue;
        }
        out.push(BlockLook {
            raised,
            far,
            bytes: made.bytes.into(),
            writer: LOOK_WRITER,
            said: made.said,
            has_the_games_lamps: made.has_the_games_lamps,
        });
    }
    Ok(out)
}

/// For which block of the game a look of a block's file is there, and from where it is seen in that file: in the same place as [`super::game_look`] has it. `None`: the game has no such
/// block, or not at this height.
pub fn look_stands_for(o: &Opened, at: LookAt, game: &Game<'_>) -> Option<StandsFor> {
    let block = Subject::Block {
        environment: at.environment,
        id: at.id,
        turn: 0,
        raised: at.raised.then_some(0),
    };
    let there = StandsFor::new(&block, game.catalog).filter(|s| !s.models.is_empty())?;
    let made_from = o.subject().or_else(|| match o.subject_by_name(game) {
        ByName::One(s) => Some(s),
        ByName::No | ByName::Several(_) => None,
    });
    let place = place_of(made_from.as_ref(), &there, game);
    Some(there.seen_from(place))
}

/// The same for [`tmds_core::game_copy::changes`].
pub fn ds_looks(all: &[BlockLook]) -> DsLooks {
    let mut out = DsLooks::default();
    for l in all {
        out.0[usize::from(l.raised)][usize::from(l.far)] = Some(l.bytes.clone());
    }
    out
}

/// The game reads such a file without looking whether it is one.
fn is_whole(bytes: &[u8]) -> bool {
    let file = Nsbmd::parse(bytes);
    file.is_ok_and(|f| f.model().is_ok() && f.accounting().is_complete())
}
