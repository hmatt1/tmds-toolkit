//! The drive's window for whoever drives with two thumbs (`docs/studio/touch.md`): the picture, the fields around it, and while the race stands a bar with
//! what they don't have. The fields themselves are in [`crate::touch`].

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_session::{Does, DrivePause, DriveStop, Status, Wheel};

use super::drive::{TO_THE, against_list};
use super::finish_line::needs_no_card;
use super::{TracksView, drive_hint};
use crate::touch::{Layout, Part, SMALL};
use crate::widgets::Widgets;

impl TracksView {
    pub(super) fn drive_by_touch(&mut self, ui: &mut egui::Ui) {
        let mut layout = Layout::of(ui.available_rect_before_wrap());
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
        // Behind the line nothing has to be decided: the thumb that was on the gas drives again, and where *Pause* was is what there is to see. Not at once:
        // whoever comes over the line still means the other ones.
        let too_soon = self.has_just_finished(ui.ctx());
        let is_stored = needs_no_card(&self.playback.state());
        let mut watch = None;
        if is_stored {
            watch = layout.gives_up(Part::Button(Does::Pause));
            if !too_soon {
                layout.is_all_restart();
            }
        }
        let mut stop = None;
        let place = egui::UiBuilder::new().max_rect(layout.picture);
        ui.scope_builder(place, |ui| {
            if stands || self.driving.stopping {
                let bar = egui::Panel::bottom("tracks_drive_by_touch");
                stop = Some(bar.show(ui, |ui| self.bar_by_touch(ui)).inner);
            }
            self.drive_picture(ui);
        });
        let paused = stands && status == Some(Status::Paused);
        // Each stays where it is. What does nothing now is only paler.
        crate::touch::show(ui, layout, held, (stands, stop), |d| match d {
            Does::Pause if paused => ("Resume", !refused),
            Does::Pause => ("Pause", !stands),
            Does::Restart => ("Restart", true),
            Does::Back => ("Back 2 s", true),
            Does::Respawn => (TO_THE[usize::from(!to_start)], !stands && !finished),
            Does::Camera => ("Camera", true),
            _ => ("Horn", !stands),
        });
        if let Some(rect) = watch {
            let middle = egui::Layout::centered_and_justified(egui::Direction::TopDown);
            let place = egui::UiBuilder::new().max_rect(rect).layout(middle);
            ui.scope_builder(place, |ui| {
                let w = &mut Widgets::new(ui, &self.playback.studio);
                let button = egui::Button::new("Watch it").min_size(rect.size());
                self.watch_it(w, button, too_soon);
            });
        }
    }

    /// While the race stands. Where *Stop* is: any finger may press it, also while a thumb is still on the gas.
    fn bar_by_touch(&mut self, ui: &mut egui::Ui) -> egui::Rect {
        ui.add_space(4.0);
        let is_stored = needs_no_card(&self.playback.state());
        let (mut at, mut stop, mut open_sound) = (egui::Rect::NOTHING, false, false);
        ui.horizontal(|ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let hover = if is_stored {
                "Stop driving. This drive is stored."
            } else {
                "Stop driving, and choose what becomes of this drive"
            };
            let button = egui::Button::new("Stop").min_size(egui::vec2(96.0, SMALL));
            (at, stop) = w.button_at(button, hover);
            let (studio, is_open) = (&self.playback.studio, self.sound_open.get());
            open_sound = crate::sounds::panel::button_with_card(w, studio, is_open, SMALL);
            against_list(&self.playback, w, SMALL);
        });
        ui.add_space(4.0);
        if stop | crate::touch::stops(ui.ctx()) {
            if is_stored {
                self.playback.studio.send(DriveStop::of());
            } else {
                self.driving.stopping = true;
            }
        }
        if open_sound {
            self.sound_open.set(!self.sound_open.get());
        }
        at
    }
}
