//! The look of a block out of the block editor, for its file (`docs/studio/block-editor.md` 7.4): made of the same recipe as what is driven on, so that a copy of the game shows
//! the hill and the paint. It takes longer than all the rest of storing, so it is made in pieces, one height for each picture. **It belongs to one recipe:** as soon as somebody changes
//! anything, a new one is begun.

use tmds_core::blocks::{BlockFile, BlockName, Look, Recipe};
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::Catalog;
use tmds_core::vfs::Vfs;
use tmds_models::lifted::{Drawn, drawn_on_the_ds, look_file};
use tmds_models::open::Game;
use tmds_models::race_colours;
use tmds_session::own_blocks::{Made, MadeBlock, OnTheDs};

/// Why a copy of the game shows its own block: nobody has made a look for this one yet.
const NO_LOOK: &str = "This block was stored without its look, by an older version of the toolkit or while there was no room. So a copy of the real game would show its own block there, and one would drive on yours. It gets its look with your next change.";
pub const NO_ROOM: &str = "There was no room for this block's look, so it was stored without. A copy of the real game would show its own block there, and one would drive on yours. Make room in the library, and it gets its look with your next change.";

/// A block on its way into its file.
pub struct MadeLooks {
    base: BlockName,
    recipe: Recipe,
    /// The way its road goes, for the arrows of a boost.
    turn: u8,
    /// What is driven on.
    made: Made,
    looks: [Option<Look>; 2],
    /// The heights whose look is not made yet: the last one comes first.
    left: Vec<bool>,
}

impl MadeLooks {
    /// Makes what is driven on.
    ///
    /// # Errors
    /// In words: the block can't be made.
    pub fn begin(
        block: &MadeBlock,
        turn: u8,
        catalog: &Catalog,
        vfs: &Vfs<'_>,
    ) -> Result<Self, String> {
        let made = block.made_for_a_file(catalog, vfs)?;
        // One that is as the game has it needs none.
        let has = |is_raised: &bool| !block.is_level() && made.own.part(*is_raised).shape.is_some();
        Ok(Self {
            base: block.base,
            recipe: block.recipe(),
            turn,
            left: [true, false].into_iter().filter(has).collect(),
            made,
            looks: [None, None],
        })
    }

    /// Whether it is this block. What it is called makes no difference.
    pub fn is_for(&self, block: &MadeBlock) -> bool {
        self.base == block.base && self.recipe == block.recipe()
    }

    pub fn is_ready(&self) -> bool {
        self.left.is_empty()
    }

    /// The look of one height. One that can't be made is left out, and the DS line says so: nobody loses their block for that.
    pub fn next_piece(&mut self, catalog: &Catalog, vfs: &Vfs<'_>) {
        let Some(is_raised) = self.left.pop() else {
            return;
        };
        let made = with_game(catalog, vfs, |game| {
            look_file(self.base, is_raised, &self.recipe, self.turn, game)
        });
        match made {
            Ok(glb) => self.looks[usize::from(is_raised)] = Some(Look::new(&glb)),
            Err(why) => log::warn!("the look of a block can't be made: {why}"),
        }
    }

    pub fn finished(&self) -> Made {
        self.made.clone().with_looks(self.looks.clone())
    }

    /// Without its look.
    pub fn bare(&self) -> Made {
        self.made.clone()
    }
}

fn with_game<T>(
    catalog: &Catalog,
    vfs: &Vfs<'_>,
    run: impl FnOnce(&Game<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let read = |path: &str| vfs.read_path(path).ok().map(|b| b.into_owned());
    run(&Game {
        catalog,
        cars: &CarLibrary::from_vfs(vfs).map_err(|e| e.to_string())?,
        colours: &race_colours(&read)?,
        read: &read,
    })
}

/// What a copy of the real game shows of a block with this file, and how much of it a DS has to draw at the worse of its heights.
pub fn on_the_ds(file: &BlockFile, catalog: &Catalog, vfs: &Vfs<'_>) -> OnTheDs {
    let parts = [&file.block.ground, &file.block.raised];
    if parts.iter().any(|p| p.shape.is_some() && p.look.is_none()) {
        return OnTheDs::NotSeen(NO_LOOK.into());
    }
    let name = file.stands_for();
    let all = with_game(catalog, vfs, |game| {
        let mut most = [[0; 2]; 2];
        for (is_raised, look) in [false, true].into_iter().zip(parts.map(|p| &p.look)) {
            let Some(look) = look else { continue };
            let (near, far) = drawn_on_the_ds(look.bytes(), name, is_raised, game)?;
            let more = |a: &mut Drawn, b: Drawn| *a = [a[0].max(b[0]), a[1].max(b[1])];
            more(&mut most[0], near);
            more(&mut most[1], far.unwrap_or_default());
        }
        Ok(most)
    });
    match all {
        Ok(most) => OnTheDs::Seen(most),
        Err(why) => OnTheDs::NotSeen(
            format!("Its look can't be put into a copy of the real game: {why}.").into(),
        ),
    }
}
