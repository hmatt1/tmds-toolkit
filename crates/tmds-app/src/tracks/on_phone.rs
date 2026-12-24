//! A race in a window as small as a phone's (`docs/studio/touch.md`): the picture first, and around it only what a thumb needs. Upright that is above
//! and below it, on its side beside it. A list never covers all of the picture.

use eframe::egui;
use tmds_session::{Moment, PlaybackSeek, PlaybackSet, PlaybackStep, SPEEDS};

use super::camera::Mode;
use super::ghost_bar::LinePart;
use super::{LOAD_BUDGET, TracksView};
use crate::phone::{FINGER, Held};
use crate::viewers::Panels;
use crate::widgets::{Choice, Widgets};

/// What a list takes of the height, upright.
const BELOW: f32 = 0.62;
/// How wide it is on its side, at most this share of the width.
const BESIDE: f32 = 320.0;
const MOST_BESIDE: f32 = 0.55;
/// How wide the buttons beside the picture are.
const COLUMN: f32 = 124.0;

/// Where a list is: below the picture, or beside it.
fn sheet(ui: &mut egui::Ui, held: Held, id: &'static str, add: impl FnOnce(&mut egui::Ui)) {
    let room = ui.available_size();
    let panel = if held == Held::Lying {
        egui::Panel::right(id).exact_size(BESIDE.min(room.x * MOST_BESIDE))
    } else {
        egui::Panel::bottom(id).exact_size(room.y * BELOW)
    };
    panel.resizable(false).show(ui, add);
}

impl TracksView {
    pub(super) fn on_phone(&mut self, ui: &mut egui::Ui, held: Held) {
        let panels = Panels::begin_on_phone(&mut self.panels, &mut self.width, ui);
        if held == Held::Upright {
            let row = egui::Panel::top("tracks_controls");
            row.show(ui, |ui| ui.horizontal(|ui| self.ways(ui)));
        }
        if panels.list {
            let mut is_chosen = false;
            sheet(ui, held, "tracks_list_sheet", |ui| {
                is_chosen = self.list(ui)
            });
            if is_chosen {
                // It was the list's turn; now the track's, also of one that is open already.
                self.panels = Some(Panels::CLOSED);
                ui.ctx().request_repaint();
            }
        }
        self.refresh_names();
        // The list may have opened another track.
        self.screen.load(LOAD_BUDGET);
        if self.screen.picture.loading.is_some() && !self.screen.device_lost() {
            ui.ctx().request_repaint();
        }
        self.ghost_keys(ui);
        if panels.info {
            sheet(ui, held, "tracks_info_sheet", |ui| self.info(ui));
        } else if !panels.list && self.playback.has_race() {
            if held == Held::Lying {
                egui::Panel::right("tracks_ghosts_beside")
                    .exact_size(COLUMN)
                    .resizable(false)
                    .show(ui, |ui| self.beside_the_picture(ui));
            }
            egui::Panel::bottom("tracks_ghosts").show(ui, |ui| self.below_the_picture(ui, held));
            self.kept_line(ui);
        }
        self.picture_and_cards(ui);
    }

    /// The ways to other races, to what is known about this one, and to other cameras.
    pub(super) fn ways(&mut self, ui: &mut egui::Ui) {
        let mut p = *self.panels.get_or_insert(Panels::CLOSED);
        // What is open is also the way to the others.
        let name = self.open_name().unwrap_or_else(|| "Tracks".to_owned());
        let is_column = ui.layout().main_dir().is_vertical();
        let most = if is_column {
            ui.available_width()
        } else {
            (ui.available_width() * 0.42).min(200.0)
        };
        let list = crate::widgets::opens(ui, &name, p.list, most);
        if list.on_hover_text("Other tracks").clicked() {
            (p.list, p.info) = (!p.list, false);
        }
        let details = egui::Button::new("Details").selected(p.info);
        if ui.add(details).clicked() {
            (p.list, p.info) = (false, !p.info);
        }
        self.panels = Some(p);
        self.camera_list(ui);
    }

    fn camera_list(&mut self, ui: &mut egui::Ui) {
        let studio = self.playback.studio.clone();
        let now = self.camera_label(self.mode);
        let (mut picked, mut resets) = (None, false);
        Widgets::new(ui, &studio).list(now, "Choose another camera", true, |w| {
            picked = self.cameras(w.ui, self.has_start_camera(), true);
            let can_reset = matches!(self.mode, Mode::Overview | Mode::Follow | Mode::Above);
            if can_reset && self.is_turned() {
                resets = w.button_here(egui::Button::new("Reset view"), "");
            }
        });
        if let Some(m) = picked {
            self.pick_camera(m);
        }
        if resets {
            self.reset_view();
        }
    }

    /// On its side, from the top: what is done most.
    fn beside_the_picture(&self, ui: &mut egui::Ui) {
        let layout = egui::Layout::top_down_justified(egui::Align::Center);
        ui.with_layout(layout, |ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            self.play_button(w, false);
            self.drive_button(w, false);
            self.less_often(w);
            self.to_the_ghosts(w);
        });
        ui.horizontal(|ui| {
            let w = &mut Widgets::new(ui, &self.playback.studio);
            self.sound_buttons(w, FINGER);
        });
    }

    fn below_the_picture(&self, ui: &mut egui::Ui, held: Held) {
        if held == Held::Lying {
            self.timeline(ui);
            self.live_line(ui, &[LinePart::Now, LinePart::Last]);
            return;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // With *Pause*, which is wider than *Play*, all of it fits the narrowest phone.
            ui.spacing_mut().button_padding.x = 7.0;
            let w = &mut Widgets::new(ui, &self.playback.studio);
            self.play_button(w, false);
            self.drive_button(w, false);
            self.sound_buttons(w, FINGER);
            self.less_often(w);
        });
        self.timeline(ui);
        self.live_line(ui, &[LinePart::Now]);
        self.live_line(ui, &[LinePart::Last]);
        self.whom(ui);
        ui.add_space(2.0);
    }

    /// The way to the ghosts, where there is no room to say who is followed.
    fn to_the_ghosts(&self, w: &mut Widgets<'_>) {
        let list = self.playback.list();
        let on = list.iter().filter(|k| self.playback.is_on(**k)).count();
        let text = format!("Ghosts: {on} of {}", list.len());
        if w.button_here(egui::Button::new(text), "The list of all ghosts") {
            self.list.asked.set(true);
        }
    }

    /// What is wanted less often.
    fn less_often(&self, w: &mut Widgets<'_>) {
        let (start, _) = self.playback.ends();
        let (speed, playing) = {
            let t = &self.playback.state().stage.transport;
            (t.speed, t.playing)
        };
        let is_usual = (speed - 1.0).abs() < f64::EPSILON;
        let name = SPEEDS.iter().find(|(s, _)| *s == speed);
        let text = match name {
            Some((_, name)) if !is_usual => format!("More, {name}"),
            _ => "More".to_owned(),
        };
        let anyone = self.playback.focus().is_some();
        w.list(&text, "Speed, single moments, and a video", false, |w| {
            w.enabled = anyone;
            w.button(egui::Button::new("Back to the start"), "", || {
                PlaybackSeek::of(Moment::Step(start))
            });
            self.film_button(w, "Save as video\u{2026}", FINGER);
            let studio = &self.playback.studio;
            w.ui.horizontal(|ui| {
                let w = &mut Widgets::new(ui, studio);
                w.enabled = anyone;
                for (each, text) in SPEEDS {
                    let choice = Choice {
                        text,
                        chosen: each == speed,
                        disabled: None,
                        hover: None,
                    };
                    w.choice(choice, || PlaybackSet {
                        speed: Some(each),
                        ..PlaybackSet::of()
                    });
                }
            });
            w.ui.horizontal(|ui| {
                ui.label("One moment");
                let w = &mut Widgets::new(ui, studio);
                w.enabled = anyone && !playing;
                for (text, steps) in [("back", -1), ("on", 1)] {
                    let button = egui::Button::new(text).min_size(egui::vec2(FINGER, 0.0));
                    w.button(button, "", || PlaybackStep { steps });
                }
            });
        });
    }
}
