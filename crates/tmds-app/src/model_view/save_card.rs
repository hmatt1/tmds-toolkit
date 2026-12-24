//! **Save as 3D model…**: the button beside what one looks at, and its small card (`docs/studio/models.md` 5). The views say what they show; everything
//! else is here and in `tmds-models`.

use eframe::egui;
use tmds_models::{Light, Thing};
use tmds_render::Camera;

use crate::save::{Kind, Saver};

/// What there is to choose for what is shown, and what a file of it cannot have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Has {
    pub collision: bool,
    /// Simpler models for the distance, unless it is one of those that is shown.
    pub distance: bool,
    /// Goes on after "Light and reflections stay as you see them now".
    pub not_in_it: &'static str,
}

/// What somebody has chosen, as far as there is a choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub collision: bool,
    pub distance: bool,
}

pub struct SaveCard {
    is_open: bool,
    light: Light,
    collision: bool,
    distance: bool,
    saver: Saver,
}

impl Default for SaveCard {
    fn default() -> Self {
        Self {
            is_open: false,
            light: Light::Game,
            collision: false,
            distance: false,
            saver: Saver::default(),
        }
    }
}

impl SaveCard {
    /// The button, and the card while it is open. `make`: puts together what is shown, and says from where one looks at it.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        has: Has,
        make: impl FnOnce(Chosen) -> Result<(Thing, Camera), String>,
    ) {
        let button = egui::Button::new("Save as 3D model\u{2026}").selected(self.is_open);
        let hover = "Save this as a file for Blender and other 3D programs";
        if ui.add(button).on_hover_text(hover).clicked() {
            self.is_open = !self.is_open;
            self.saver.clear();
        }
        if !self.is_open {
            return;
        }
        if crate::keys::leaves_card(ui.ctx()) {
            self.is_open = false;
            return;
        }
        let name = "save_3d_model";
        let room = ui.ctx().content_rect().shrink(8.0);
        let mut saves = false;
        egui::Area::new(egui::Id::unique(name))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(room.center())
            .constrain_to(room)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width((room.width() - 24.0).clamp(200.0, 380.0));
                    saves = self.card(ui, has);
                    if crate::touch::waits_for_fingers(ui.ctx(), name) {
                        crate::widgets::cover(ui);
                    }
                });
            });
        if saves {
            self.save(ui.ctx(), has, make);
        }
    }

    /// Whether it is to be saved.
    fn card(&mut self, ui: &mut egui::Ui, has: Has) -> bool {
        ui.label(egui::RichText::new("Save as 3D model").size(20.0).strong());
        ui.label("One .glb file, which Blender and most other 3D programs open.");
        ui.add_space(6.0);
        ui.radio_value(&mut self.light, Light::Game, "Light as in the game")
            .on_hover_text("The light is in the colours, so it looks like here everywhere.");
        ui.radio_value(
            &mut self.light,
            Light::Program,
            "Light of the other program",
        )
        .on_hover_text("For a scene with lamps of your own. Until it has some, it may be dark.");
        if has.collision {
            ui.checkbox(&mut self.collision, "With its collision shape")
                .on_hover_text(
                    "A second object: the simpler shape that cars really drive on. Most programs don't show it at \
                     first; in Blender, tick its collection.",
                );
        }
        if has.distance {
            ui.checkbox(&mut self.distance, "The simple model for the distance")
                .on_hover_text("The one with fewer details that the game shows from far away.");
        }
        ui.add_space(6.0);
        let what = match self.light {
            Light::Game => "Light and reflections",
            Light::Program => "Reflections",
        };
        ui.weak(format!("{what} stay as you see them now{}.", has.not_in_it));
        ui.weak("The models belong to the makers of the game.");
        ui.add_space(6.0);
        let mut saves = false;
        ui.horizontal(|ui| {
            saves = self.saver.button(ui, "Save\u{2026}", true);
            self.is_open = !ui.button("Close").clicked();
        });
        self.saver.show_message(ui);
        saves
    }

    fn save(
        &mut self,
        ctx: &egui::Context,
        has: Has,
        make: impl FnOnce(Chosen) -> Result<(Thing, Camera), String>,
    ) {
        let chosen = Chosen {
            collision: self.collision && has.collision,
            distance: self.distance && has.distance,
        };
        let made = make(chosen).and_then(|(thing, from)| {
            // Never a file with something missing that nobody was told of.
            if let Some(p) = thing.problems.first() {
                return Err(p.clone());
            }
            let file = thing.write(self.light, from).map_err(|e| e.to_string())?;
            // "Rally_car_skin_3", not "Rally_car__skin_3".
            Ok((thing.name.replace([',', '(', ')'], ""), file.bytes))
        });
        match made {
            Ok((name, bytes)) => {
                self.saver.start(ctx, &name, Kind::Model, bytes);
                #[cfg(test)]
                SAVED.with(|s| s.borrow_mut().append(&mut self.saver.saved));
            }
            Err(e) => self.saver.fail(format!("It could not be saved: {e}")),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// What was saved, whichever view it was: they are behind `dyn`.
    static SAVED: std::cell::RefCell<Vec<(String, Vec<u8>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub fn take_saved() -> Vec<(String, Vec<u8>)> {
    SAVED.with(std::cell::RefCell::take)
}
