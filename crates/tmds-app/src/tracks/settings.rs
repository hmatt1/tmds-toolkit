//! What holds on every track, for the page *Settings* (`docs/studio/layout.md` 4). Each switch is the one that whoever drives has in the cards over the race: there
//! is only one of it, in two places.

use eframe::egui;
use tmds_session::{Against, PlaybackSet};

use super::{TracksView, drive};
use crate::phone;
use crate::widgets::Widgets;

/// A name above a few settings.
pub fn part(ui: &mut egui::Ui, name: &str) {
    ui.add_space(14.0);
    ui.heading(name);
    ui.add_space(4.0);
}

impl TracksView {
    pub(super) fn settings_part(&mut self, ui: &mut egui::Ui) {
        self.about_driving(ui);
        // Whoever has no keys has nothing to change there.
        if phone::has_mouse(ui.ctx()) {
            part(ui, "Keys");
            self.keys_part(ui);
        }
        part(ui, "Sound, and what is seen in a race");
        self.sound_part(ui);
        part(ui, "Names of tracks");
        super::names_in(ui, &mut self.language);
    }

    fn about_driving(&mut self, ui: &mut egui::Ui) {
        part(ui, "Driving");
        let p = &self.playback;
        let w = &mut Widgets::new(ui, &p.studio);
        let (against, smooth) = {
            let s = p.state();
            (s.against(), s.stage.transport.smooth)
        };
        w.ui.horizontal_wrapped(|ui| {
            ui.label("You race against");
            let w = &mut Widgets::new(ui, &p.studio);
            for (each, text) in [
                (Against::MyBest, "My best"),
                (Against::Gold, "Gold"),
                (Against::Nobody, "Nobody"),
            ] {
                if w.choice_here(each == against, text) {
                    p.studio.race_against(Some(each));
                }
            }
        });
        drive::store_switch(p, w);
        drive::countdown_switch(p, w);
        w.checkbox_with(smooth, "Smoother picture".into(), drive::SMOOTH, |on| {
            PlaybackSet {
                smooth: Some(on),
                ..PlaybackSet::of()
            }
        });
        drive::pixels_switch(p, w, false);
        if phone::has_mouse(w.ui.ctx()) {
            let mut remind = !self.driving.hint.off;
            w.checkbox_here(&mut remind, drive::REMIND, drive::REMINDS);
            self.driving.hint.off = !remind;
        } else {
            drive::gas_switch(p, w);
        }
    }
}
