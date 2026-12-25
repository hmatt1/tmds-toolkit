//! The trial cars over a changed block (`docs/studio/block-editor.md` 4.1): at three speeds, on the small track that [`Course`] makes. Whoever has the game's files
//! calls [`try_out`]; the session has none.

use std::sync::Arc;

use tmds_core::blocks::lift::{Told, lift_block};
use tmds_core::blocks::{BlockName, Look, OwnBlock, Part, Recipe};
use tmds_core::pieces::Catalog;
use tmds_core::vfs::Vfs;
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

/// A changed block, made out of the game.
#[derive(Clone)]
pub struct Made {
    /// As a track wears it.
    pub own: Arc<OwnBlock>,
    /// For its file, with the sums of what came out.
    pub recipe: Recipe,
    /// What there is to know about its shape.
    pub told: Told,
}

impl Made {
    /// With its looks on the ground and raised, as they came out of this very recipe. Where it has no shape there is nothing of its own to be seen either.
    #[must_use]
    pub fn with_looks(mut self, looks: [Option<Look>; 2]) -> Self {
        let mut own = OwnBlock::clone(&self.own);
        let parts = [(false, &mut own.ground), (true, &mut own.raised)];
        for ((is_raised, part), look) in parts.into_iter().zip(looks) {
            part.look = look.filter(|_| part.shape.is_some());
            self.recipe.note_look(is_raised, part.look.as_ref());
        }
        self.own = Arc::new(own);
        self
    }
}

/// [`try_out`] for whoever has the game's files: a block, whether it stands one level up, and the way of its road ([`super::Ends::way`]).
pub type TryOut =
    Box<dyn Fn(&MadeBlock, bool, Option<u8>) -> Result<TriedOut, String> + Send + Sync>;

impl MadeBlock {
    /// What comes of it. `None`: it is as the game has it, at least where it has a form at all.
    ///
    /// # Errors
    /// What is wrong with it, in words: it may have too many pieces.
    pub fn made(&self, catalog: &Catalog, vfs: &Vfs<'_>) -> Result<Option<Made>, String> {
        if self.is_level() {
            return Ok(None);
        }
        self.made_for_a_file(catalog, vfs).map(Some)
    }

    /// The same for its file, which always has a shape: of a level block that is the game's own, made by the lifting rule.
    ///
    /// # Errors
    /// As [`MadeBlock::made`].
    pub fn made_for_a_file(&self, catalog: &Catalog, vfs: &Vfs<'_>) -> Result<Made, String> {
        let BlockName { environment, id } = self.base;
        let read = |path: &str| match vfs.read_path(path) {
            Ok(b) => Ok(b.into_owned()),
            Err(e) => Err(e.to_string()),
        };
        let mut recipe = self.recipe();
        let lifted = match self.is_level() {
            // The recipe alone would say that it changes nothing.
            true => lift_block(
                recipe.lift_rule,
                catalog,
                environment,
                id,
                &recipe.heights,
                &read,
            )
            .map_err(|e| e.to_string())?,
            false => recipe.make(catalog, &read).map_err(|e| e.to_string())?,
        };
        recipe.note(&lifted);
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
        Ok(Made {
            own: Arc::new(own),
            recipe,
            told: lifted.told,
        })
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
    let made = block.made(&game.tracks.catalog, game.vfs)?;
    let (own, told) = made.map_or((None, Told::default()), |m| (Some(m.own), m.told));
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
