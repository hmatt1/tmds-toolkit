//! The drive's window for whoever drives with two thumbs (`docs/studio/touch.md`): the picture, the fields around it, and while the race stands a bar with
//! what they don't have. The fields themselves are in [`crate::touch`].

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_session::{Does, DrivePause, DriveStop, Status, Wheel};

use super::drive::{TO_THE, against_list};
use super::finish_line::{needs_no_card, what_became_of_it};
use super::{TracksView, drive_hint};
use crate::touch::{Layout, Now, Part, SMALL};
use crate::widgets::Widgets;

/// So long behind the line a thumb on the pedals' field means the gas.
const STILL_GAS: f64 = 1.0;

impl TracksView {
    pub(super) fn drive_by_touch(&mut self, ui: &mut egui::Ui) {
        let is_test = self.is_testing();
        let mut layout = Layout::with(ui.available_rect_before_wrap(), is_test);
        if self.shaper.drive.is_some() {
            layout.leaves = "Back to\nthe block";
        }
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
        // whoever comes over the line still means the other ones, and a thumb taps the gas once more than a mouse clicks. Only a finger that comes down after
        // that restarts: a field takes what begins on it.
        let too_soon = self.has_just_finished(ui.ctx());
        let is_stored = needs_no_card(&self.playback.state());
        if self.playback.gas_by_itself.get() {
            layout.has_gas_by_itself(!finished);
        }
        let mut watch = None;
        if is_stored {
            watch = layout.gives_up(Part::Button(Does::Pause));
            if !self.has_finished_within(ui.ctx(), STILL_GAS) {
                layout.is_all_restart();
            }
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
        if let Some(rect) = watch {
            let middle = egui::Layout::centered_and_justified(egui::Direction::TopDown);
            let place = egui::UiBuilder::new().max_rect(rect).layout(middle);
            ui.scope_builder(place, |ui| {
                // In one line, however narrow the place is.
                ui.spacing_mut().button_padding.x = 2.0;
                let w = &mut Widgets::new(ui, &self.playback.studio);
                let button = egui::Button::new("Watch it").min_size(rect.size());
                self.watch_it(w, button, too_soon);
            });
        }
    }

    /// While the race stands. Where *Stop* is: any finger may press it, also while a thumb is still on the gas. A test drive has its way back among the small
    /// buttons instead, also while it runs.
    fn bar_by_touch(&mut self, ui: &mut egui::Ui) -> Option<egui::Rect> {
        let is_test = self.is_testing();
        ui.add_space(4.0);
        let is_stored = needs_no_card(&self.playback.state());
        let (mut at, mut stop, mut open_sound) = (None, false, false);
        ui.horizontal(|ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            let hover = if is_stored {
                let became = what_became_of_it(&self.playback.state());
                format!("Stop driving. {became}")
            } else {
                "Stop driving, and choose what becomes of this drive".into()
            };
            // Upright, whom one races has to fit beside it.
            let wide = if w.ui.available_width() < 400.0 {
                80.0
            } else {
                96.0
            };
            let button = egui::Button::new("Stop").min_size(egui::vec2(wide, SMALL));
            if !is_test {
                let (place, pressed) = w.button_at(button, &hover);
                (at, stop) = (Some(place), pressed);
            }
            let (studio, is_open) = (&self.playback.studio, self.sound_open.get());
            open_sound = crate::sounds::panel::button_with_card(w, studio, is_open, SMALL);
            if !is_test {
                against_list(&self.playback, w, SMALL);
            }
        });
        ui.add_space(4.0);
        if !is_test && (stop | crate::touch::stops(ui.ctx())) {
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
