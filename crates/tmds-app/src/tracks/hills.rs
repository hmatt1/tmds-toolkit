//! How the blocks of one's own look that a track carries with it (`docs/studio/track-builder.md` 9): the game's block, lifted by the recipe that the track has. **Wherever such a track is seen its
//! stage is dressed here:** in the builder, in a test drive, in a race, in a film, at each time of day.
//!
//! The models belong to the [`Stage`], and not to the picture: a stage that is still being loaded has other pieces and perhaps another light.

use std::rc::Rc;
use std::sync::Arc;

use tmds_core::blocks::BlockName;
use tmds_core::build::{Block, Carried, Layout, OwnKey};
use tmds_core::pieces::{Catalog, model_file};
use tmds_core::tracks::Track;
use tmds_models::lifted::LiftedBase;
use tmds_render::presets::RaceConfig;
use tmds_render::{Renderer, Rgb5};

use super::TracksView;
use super::in_place::{OwnModel, Worn};
use super::stage::Stage;
use crate::cars::draw::Read;

/// So many models are kept, for the way back to a track or a time of day. A track has 32 different blocks at most, each on the ground and raised.
const KEPT: usize = 96;

/// Which of a track's blocks are somebody's own, in the order of its file.
#[derive(Clone, Default)]
pub struct Hills(Rc<[Option<Arc<Carried>>]>);

impl Hills {
    pub fn of(layout: &Layout) -> Self {
        Self::with(layout, None, &|_| None)
    }

    /// With the block in the hand behind all others. `known`: those of one's own that the track does not have yet.
    pub fn with(
        layout: &Layout,
        hand: Option<Block>,
        known: &dyn Fn(OwnKey) -> Option<Arc<Carried>>,
    ) -> Self {
        let blocks = layout.blocks().map(|(_, b)| b).chain(hand);
        let own = |b: Block| {
            let key = b.own?;
            layout.carried(key).cloned().or_else(|| known(key))
        };
        let all: Vec<_> = blocks.map(own).collect();
        match all.iter().any(Option::is_some) {
            true => Self(all.into()),
            false => Self::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn iter(&self) -> impl Iterator<Item = &Arc<Carried>> {
        self.0.iter().flatten()
    }
}

/// What the materials of a model are made for.
pub type Light = (RaceConfig, Rgb5);

/// The models that were made, and what they are made from. Whoever builds needs the same ones again with each move of the hand.
#[derive(Default)]
pub struct Looks {
    bases: Vec<(BlockName, bool, Light, LiftedBase)>,
    made: Vec<(OwnKey, bool, Light, Rc<OwnModel>)>,
}

impl Looks {
    /// The look of a block in this light, on the ground or raised. `turn`: the way its road goes.
    ///
    /// # Errors
    /// In words: it can't be made, or there is no room for it.
    pub fn model(
        &mut self,
        (own, is_raised, turn): (&Carried, bool, u8),
        light: Light,
        catalog: &Catalog,
        read: Read<'_>,
        renderer: &mut Renderer,
    ) -> Result<Rc<OwnModel>, String> {
        let key = own.key();
        let is_it = |m: &&(OwnKey, bool, Light, Rc<OwnModel>)| {
            (m.0, m.1) == (key, is_raised) && m.2 == light && m.3.error().is_none()
        };
        if let Some((.., model)) = self.made.iter().find(is_it) {
            return Ok(Rc::clone(model));
        }
        let made = self.look((own, is_raised, turn), light, catalog, read)?;
        let model = Rc::new(OwnModel::new(&made, renderer)?);
        if self.made.len() >= KEPT {
            self.made.remove(0);
        }
        self.made.push((key, is_raised, light, Rc::clone(&model)));
        Ok(model)
    }

    /// The same before it is on the graphics card.
    ///
    /// # Errors
    /// In words: it can't be made.
    fn look(
        &mut self,
        (own, is_raised, turn): (&Carried, bool, u8),
        light: Light,
        catalog: &Catalog,
        read: Read<'_>,
    ) -> Result<tmds_render::RenderModel, String> {
        let name = own.stands_for();
        let is_it = |b: &(BlockName, bool, Light, LiftedBase)| {
            (b.0, b.1) == (name, is_raised) && b.2 == light
        };
        let at = match self.bases.iter().position(is_it) {
            Some(at) => at,
            None => {
                let base = LiftedBase::new(name, is_raised, catalog, light, read)?;
                if self.bases.len() >= KEPT {
                    self.bases.remove(0);
                }
                self.bases.push((name, is_raised, light, base));
                self.bases.len() - 1
            }
        };
        let base = &mut self.bases[at].3;
        base.turn = turn;
        base.model(own.recipe(), read)
    }
}

/// What is said where the game's flat block is seen and somebody's own is driven on.
pub const FLAT: &str = "A block of your own can't be drawn here, so the game's flat one is shown in its place. Cars drive on yours all the same.";

impl TracksView {
    /// Puts the looks of a track's own blocks on its stage. What can't be made is said over the picture.
    pub(super) fn dress(&mut self, stage: &mut Stage, track: &Track, hills: &Hills) {
        if hills.is_empty() || self.screen.device_lost() {
            return;
        }
        // Only the arrows of a boost need the way of the road.
        let mut ways: Vec<(BlockName, u8)> = Vec::new();
        for own in hills.iter().filter(|o| o.recipe().grounds.is_some()) {
            let of = own.stands_for();
            if !ways.iter().any(|w| w.0 == of) {
                ways.push((of, self.way_of(of)));
            }
        }
        let super::DataState::Ready(data) = &self.state else {
            return;
        };
        let Some(gpu) = &self.screen.gpu else { return };
        let mut renderer = gpu.shared.renderer.borrow_mut();
        let picture = &self.screen.picture;
        let read = |p: &str| picture.read(p);
        let light = stage.plan.colours();
        let (mut worn, mut why): (Vec<(OwnKey, Worn, Vec<usize>)>, _) = (Vec::new(), None);
        for (i, p) in track.placement.pieces.iter().enumerate() {
            let own = hills.0.get(p.file_index).and_then(Option::as_ref);
            let Some(own) = own else { continue };
            let instead_of = model_file(p.games_models().0).to_ascii_lowercase();
            let same = worn
                .iter_mut()
                .find(|(key, w, _)| *key == own.key() && w.instead_of == instead_of);
            if let Some((_, _, pieces)) = same {
                pieces.push(i);
                continue;
            }
            let turn = ways.iter().find(|w| w.0 == own.stands_for());
            let what = (&**own, p.is_on_raised_shape, turn.map_or(1, |w| w.1));
            let catalog = &data.library.catalog;
            match self.looks.model(what, light, catalog, &read, &mut renderer) {
                Ok(model) => {
                    let new = Worn {
                        pieces: Rc::from([]),
                        instead_of,
                        model,
                    };
                    worn.push((own.key(), new, vec![i]));
                }
                Err(e) => why = Some(e),
            }
        }
        if let Some(e) = why {
            log::warn!("the look of a block of somebody's own on a track: {e}");
            stage.unworn = Some(FLAT.into());
        }
        let with_pieces = |(_, w, pieces): (OwnKey, Worn, Vec<usize>)| Worn {
            pieces: pieces.into(),
            ..w
        };
        stage.worn = worn.into_iter().map(with_pieces).collect();
    }
}
