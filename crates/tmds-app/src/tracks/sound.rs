//! The sound of the race in the Tracks view: where the ears are, and the card with the volume and the switches. What is heard is the session's business, the device that of [`crate::sounds::race`].

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_render::Camera;
use tmds_session::listener::seen_from;
use tmds_session::{Behind, Eyes, View};

use super::TracksView;
use super::camera::Mode;
use super::drive::{card, plain_start_sign};
use crate::widgets::Widgets;

/// What the button says that opens the card.
pub const VOLUME: &str = "How loud it is, what you hear and see, and of which cars";

impl TracksView {
    /// Once in every pass that shows the race, after the picture.
    pub(super) fn sound_turn(&mut self, ctx: &egui::Context, camera: &Camera) {
        let turned = self.playback.state().stage.behind != Behind::default();
        let eyes = match self.mode {
            // From up there nothing would be heard. So the ears are behind the car, where the game has them, as they are if nobody has
            // turned the camera there.
            Mode::Overview => None,
            Mode::Follow if !turned => None,
            Mode::Fly | Mode::Start | Mode::Follow | Mode::Above => Some(Eyes {
                camera: seen_from(&View {
                    eye: camera.eye,
                    look: camera.target,
                    up: camera.up,
                }),
                follows: self.mode.needs_ghost(),
            }),
        };
        let studio = self.playback.studio.clone();
        if !crate::sounds::has_clicked(ctx) {
            return self.sound.wait_for_a_click(&studio);
        }
        self.sound.wake_by(ctx);
        let again = self.sound.turn(&studio, self.rom.as_ref(), eyes.as_ref());
        if let Some(later) = again {
            ctx.request_repaint_after(later);
        }
    }

    /// Over the picture while a race is watched.
    pub(super) fn sound_over(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        if let Some(sign) = self.plain_sign() {
            plain_start_sign(&ui.painter().with_clip_rect(rect), rect, sign);
        }
        if self.sound_open.get() && self.playback.has_race() {
            self.sound_card(ui, rect);
        } else {
            self.sound_trouble(ui, rect);
        }
    }

    /// Why nothing is heard although the sound is on, for whoever has not opened the card.
    pub(super) fn sound_trouble(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let why = self.sound.trouble().map(|(why, _)| why);
        let or = || crate::sounds::panel::why_silent_now(&self.playback.state());
        let Some(why) = why.or_else(|| or().map(str::to_owned)) else {
            return;
        };
        let p = ui.painter().with_clip_rect(rect);
        let font = egui::FontId::proportional(14.0);
        let place = rect.shrink(10.0);
        let text = p.layout(why, font, egui::Color32::WHITE, place.width() - 16.0);
        let ground = egui::Rect::from_min_size(place.min, text.size() + egui::vec2(16.0, 12.0));
        p.rect_filled(ground, 4.0, egui::Color32::from_black_alpha(190));
        p.galley(
            ground.min + egui::vec2(8.0, 6.0),
            text,
            egui::Color32::WHITE,
        );
    }

    /// `rect`: the picture, over which the card lies. Where that is low, as on a phone, it may lie over the bars as well.
    pub(super) fn sound_card(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let is_low = rect.height() < 480.0;
        let rect = if is_low {
            ui.ctx().content_rect().shrink(8.0)
        } else {
            rect
        };
        let has_horn = !self.is_driving() && rect.width() < 640.0;
        let trouble = self.sound.trouble();
        let studio = &self.playback.studio;
        let mut close = false;
        card(ui, rect, "tracks_sound", |ui| {
            ui.label(
                egui::RichText::new("What you hear and see")
                    .size(20.0)
                    .strong(),
            );
            egui::ScrollArea::vertical()
                .max_height((rect.height() - 110.0).max(60.0))
                .show(ui, |ui| {
                    crate::sounds::panel::panel(ui, studio, trouble.as_ref());
                    if has_horn {
                        let w = &mut Widgets::new(ui, studio);
                        crate::sounds::panel::horn(w, studio);
                    }
                });
            ui.add_space(6.0);
            let w = &mut Widgets::new(ui, studio);
            let text = egui::RichText::new("Close").size(16.0).strong();
            let button = egui::Button::new(text).min_size(egui::vec2(96.0, 32.0));
            close = w.button_here(button, "");
        });
        if close {
            self.sound_open.set(false);
        }
    }
}
