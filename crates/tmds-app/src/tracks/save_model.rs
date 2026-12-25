//! A whole track as a file for other 3D programs.

use eframe::egui;
use tmds_models::things::{self, TrackLook};
use tmds_models::wanted::track_name;
use tmds_session::track_title;

use super::{DataState, TracksView};
use crate::model_view::save_card::Has;

impl TracksView {
    pub(super) fn save_model(&mut self, ui: &mut egui::Ui) {
        // Light and reflections are as seen from here.
        let from = self.camera();
        let mut card = std::mem::take(&mut self.save_card);
        if let (DataState::Ready(data), Some(o)) = (&self.state, &self.opened) {
            let has = Has {
                collision: true,
                distance: true,
                landscape: true,
                // It is a file of its own already, and what is made from the game's block is not to go on with a track.
                not_in_it: if !o.hills.is_empty() {
                    ", and haze, ghosts and lines are not in the file. Neither are the blocks of your own on this track: the game's flat ones are in their place"
                } else if self.has_my_block() {
                    ", and haze, ghosts and lines are not in the file. Neither is your own block: the game's is in its place"
                } else {
                    ", and haze, ghosts and lines are not in the file"
                },
            };
            card.ui(ui, has, |c| {
                let env = o.track.table.environment;
                let scene = data.library.scene(env, self.time_of_day);
                let scene = scene.map_err(|e| e.to_string())?;
                let look = TrackLook {
                    distance: c.distance,
                    collision: c.collision,
                    landscape: c.landscape,
                };
                // The game's own words, and nobody's name.
                let name = track_name(&o.track, track_title);
                let read = |p: &str| self.library.read(p);
                let made = things::track(name, &o.track, &scene, look, &read);
                Ok((made, from).into())
            });
        }
        self.save_card = card;
    }
}
