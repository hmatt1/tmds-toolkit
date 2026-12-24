//! The drive's window for whoever drives with two thumbs (`docs/studio/touch.md`): the picture, the fields around it, and while the race stands a bar with
//! what they don't have. The fields themselves are in [`crate::touch`].

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_session::{Does, DrivePause, DriveStop, Status, Wheel};

use super::drive::TO_THE;
use super::{TracksView, drive_hint};
use crate::touch::{Layout, Now, SMALL};
use crate::widgets::Widgets;

impl TracksView {
    pub(super) fn drive_by_touch(&mut self, ui: &mut egui::Ui) {
        let is_test = self.is_testing();
        let layout = Layout::with(ui.available_rect_before_wrap(), is_test);
        let (stands, status, held, to_start, finished, refused) = {
            let s = self.playback.state();
            let w = s.drive.wheel();
            (
                w.is_some_and(|w| w.has_begun() && !w.is_running()),
                w.map(Wheel::status),
                w.map(Wheel::held).unwrap_or_default(),
                w.is_none_or(drive_hint::goes_to_start),
                w.is_some_and(|w| w.finish_raw().is_some()),
                w.is_some_and(|w| w.refused().is_some()),
            )
        };
        if self.screen.device_lost() && status == Some(Status::Driving) {
            // Nobody can drive what they don't see.
            self.playback.studio.send(DrivePause {});
        }
        let mut stop = None;
        let place = egui::UiBuilder::new().max_rect(layout.picture);
        ui.scope_builder(place, |ui| {
            if stands || self.driving.stopping {
                let bar = egui::Panel::bottom("tracks_drive_by_touch");
                stop = bar.show(ui, |ui| self.bar_by_touch(ui)).inner;
            }
            self.drive_picture(ui);
        });
        let paused = stands && status == Some(Status::Paused);
        // Whoever has keys is told which one helps. Here it is the button itself.
        let helps = self.driving.hint.is_there();
        let if_it_can = |can| if can { Now::Usual } else { Now::Pale };
        // Each stays where it is. What does nothing now is only paler.
        crate::touch::show(ui, layout, held, (stands, stop), |d| match d {
            Does::Pause if paused => ("Resume", if_it_can(!refused)),
            Does::Pause => ("Pause", if_it_can(!stands)),
            Does::Restart => ("Restart", Now::Usual),
            Does::Back => ("Back 2 s", Now::Usual),
            Does::Respawn => {
                let now = match !stands && !finished {
                    true if helps => Now::Lit,
                    can => if_it_can(can),
                };
                (TO_THE[usize::from(!to_start)], now)
            }
            Does::Camera => ("Camera", Now::Usual),
            _ => ("Horn", if_it_can(!stands)),
        });
        if is_test && crate::touch::stops(ui.ctx()) {
            self.playback.studio.send(DriveStop::of());
        }
    }

    /// While the race stands. Where *Stop* is: any finger may press it, also while a thumb is still on the gas. A test drive has its way back among the small
    /// buttons instead, also while it runs.
    fn bar_by_touch(&mut self, ui: &mut egui::Ui) -> Option<egui::Rect> {
        let is_test = self.is_testing();
        ui.add_space(4.0);
        let (mut at, mut stop, mut open_sound) = (None, false, false);
        ui.horizontal(|ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let hover = "Stop driving, and choose what becomes of this drive";
            let button = egui::Button::new("Stop").min_size(egui::vec2(96.0, SMALL));
            if !is_test {
                let (place, pressed) = w.button_at(button, hover);
                (at, stop) = (Some(place), pressed);
            }
            let (studio, is_open) = (&self.playback.studio, self.sound_open.get());
            open_sound = crate::sounds::panel::button_with_card(w, studio, is_open, SMALL);
        });
        ui.add_space(4.0);
        if !is_test && (stop | crate::touch::stops(ui.ctx())) {
            self.driving.stopping = true;
        }
        if open_sound {
            self.sound_open.set(!self.sound_open.get());
        }
        at
    }
}
