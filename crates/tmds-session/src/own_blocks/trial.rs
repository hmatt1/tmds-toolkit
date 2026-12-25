//! The trial cars over a changed block (`docs/studio/block-editor.md` 4.1): at three speeds, on the small track that [`Course`] makes. Whoever has the game's files
//! calls [`try_out`]; the session has none.

use std::sync::Arc;

use tmds_core::blocks::lift::Told;
use tmds_core::blocks::{BlockName, OwnBlock, Part};
use tmds_sim::trial::{Course, Game, Place, RUN_UPS, Trial};

use super::MadeBlock;

/// What the trial cars have made of a block.
pub struct TriedOut {
    /// How it stands there. `None`: no road goes straight through it, and a car that does not steer can't say anything.
    pub place: Option<Place>,
    /// From the slowest car to the fastest one, each with its track.
    pub cars: Vec<(Course, Trial)>,
    /// The block as the tracks wear it, unless it is as the game has it.
    pub own: Option<Arc<OwnBlock>>,
    /// What there is to know about its shape.
    pub told: Told,
}

/// [`try_out`] for whoever has the game's files: a block, whether it stands one level up, and the way of its road ([`super::Ends::way`]).
pub type TryOut =
    Box<dyn Fn(&MadeBlock, bool, Option<u8>) -> Result<TriedOut, String> + Send + Sync>;

impl MadeBlock {
    /// The block as a track wears it, and what there is to know about it. `None`: it is as the game has it, at least where it has a form at all.
    ///
    /// # Errors
    /// What is wrong with it, in words: it may have too many pieces.
    pub fn driven_on(&self, game: Game<'_>) -> Result<Option<(Arc<OwnBlock>, Told)>, String> {
        let BlockName { environment, id } = self.base;
        if self.is_level() {
            return Ok(None);
        }
        let read = |path: &str| match game.vfs.read_path(path) {
            Ok(b) => Ok(b.into_owned()),
            Err(e) => Err(e.to_string()),
        };
        let lifted = self.recipe().make(&game.tracks.catalog, &read);
        let lifted = lifted.map_err(|e| e.to_string())?;
        let part = |shape| Part {
            shape,
            ..Part::default()
        };
        let own = OwnBlock {
            environment,
            stands_for: id,
            ground: part(lifted.ground),
            raised: part(lifted.raised),
        };
        Ok(Some((Arc::new(own), lifted.told)))
    }
}

/// Drives the three cars over a block. `place`: as [`Course::find_along`] has found it for this block at this height, which takes longer than the drives.
///
/// # Errors
/// In words: the block can't be made, or not be driven on.
pub fn try_out(
    game: Game<'_>,
    block: &MadeBlock,
    place: Option<Place>,
) -> Result<TriedOut, String> {
    let made = block.driven_on(game)?;
    let (own, told) = made.map_or((None, Told::default()), |(own, told)| (Some(own), told));
    let drive = |(place, run_up): (Place, u8)| {
        let course = Course::new(game, place, own.as_ref(), run_up).map_err(|e| e.to_string())?;
        let trial = course.drive();
        Ok::<_, String>((course, trial))
    };
    let all = place.into_iter().flat_map(|p| RUN_UPS.map(|r| (p, r)));
    Ok(TriedOut {
        place,
        cars: all.map(drive).collect::<Result<_, _>>()?,
        told,
        own,
    })
}
