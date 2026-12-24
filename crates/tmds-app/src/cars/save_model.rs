//! A car as a file for other 3D programs. Whatever somebody does to it here, in the file it stands still: there its wheels can be turned.

use eframe::egui;
use tmds_core::cars::Look;
use tmds_models::things::{self, CarLook};

use super::{CarsView, DataState, is_race};
use crate::model_view::save_card::Has;

impl CarsView {
    pub(super) fn save_model(&mut self, ui: &mut egui::Ui) {
        let mut card = std::mem::take(&mut self.save_card);
        if let DataState::Ready(data) = &self.state {
            let has = Has {
                collision: false,
                distance: self.look == Look::RaceNear,
                landscape: false,
                not_in_it: if is_race(self.look) {
                    ", and the shadow is not in the file"
                } else {
                    ""
                },
            };
            card.ui(ui, has, |c| {
                let light = self.preset(self.lit_as_race(self.look));
                let what = (self.car, self.skin, self.look);
                let with = CarLook {
                    stand: self.stand,
                    distance: c.distance,
                };
                let read = |p: &str| self.library.read(p);
                let made = things::car(what, with, light, &data.library, &read);
                Ok((made?, self.orbit.camera()).into())
            });
        }
        self.save_card = card;
    }
}
