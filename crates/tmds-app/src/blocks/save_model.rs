//! A block as a file for other 3D programs.

use eframe::egui;
use tmds_models::things::{self, BlockLook};

use super::scene::Variant;
use super::{BlocksView, DataState};
use crate::model_view::save_card::Has;

impl BlocksView {
    pub(super) fn save_model(&mut self, ui: &mut egui::Ui) {
        let mut card = std::mem::take(&mut self.save_card);
        if let (DataState::Ready(data), Some(v)) = (&self.state, &self.view) {
            let p = v.placement;
            let has = Has {
                collision: v.collision.is_ok(),
                distance: v.has_low,
                landscape: false,
                not_in_it: ", and the haze of a race is not in the file",
            };
            card.ui(ui, has, |c| {
                let look = BlockLook {
                    raised: match p.variant {
                        Variant::Ground => None,
                        Variant::Raised(i) => Some(i),
                    },
                    distance: c.distance,
                    collision: c.collision,
                };
                let light = self.preset.preset(data.race[p.env.index()]);
                let (what, read) = ((p.env, p.id), self.read());
                let made = things::block(what, look, v.transform, light, &data.catalog, &read);
                Ok((made?, self.orbit.camera()).into())
            });
        }
        self.save_card = card;
    }
}
