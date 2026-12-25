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
    /// Simpler models for the distance.
    pub distance: bool,
    /// Sky, ground and surroundings.
    pub landscape: bool,
    /// Goes on after "Light and reflections stay as you see them now".
    pub not_in_it: &'static str,
}

/// What somebody has chosen, as far as there is a choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub collision: bool,
    pub distance: bool,
    pub landscape: bool,
}

/// What is to be saved.
pub struct Made {
    pub thing: Thing,
    /// From where one looks at it: light and reflections are as seen from there.
    pub from: Camera,
    /// What is on the screen no more than in the file, in sentences.
    pub missing: Vec<String>,
}

impl From<(Thing, Camera)> for Made {
    fn from((thing, from): (Thing, Camera)) -> Self {
        Self {
            thing,
            from,
            missing: Vec::new(),
        }
    }
}

fn open_id() -> egui::Id {
    egui::Id::unique("the card for saving a 3D model is open")
}

/// For a phone's "back", which knows no view: whether the card is open. `does`: close it.
#[cfg(any(target_arch = "wasm32", test))]
pub fn back(ctx: &egui::Context, does: bool) -> bool {
    let last: Option<(u64, bool)> = ctx.data(|d| d.get_temp(open_id()));
    let is_open = last.is_some_and(|(pass, _)| ctx.cumulative_pass_nr() <= pass + 1);
    if let Some((pass, _)) = last.filter(|_| is_open && does) {
        ctx.data_mut(|d| d.insert_temp(open_id(), (pass, true)));
    }
    is_open
}

/// About how high the app's bar is.
const BAR: f32 = 28.0;

pub struct SaveCard {
    is_open: bool,
    light: Light,
    collision: bool,
    distance: bool,
    landscape: bool,
    saver: Saver,
    /// What the last file has not, or has in another way.
    lost: Vec<String>,
}

impl Default for SaveCard {
    fn default() -> Self {
        Self {
            is_open: false,
            light: Light::Game,
            collision: false,
            distance: false,
            landscape: false,
            saver: Saver::default(),
            lost: Vec::new(),
        }
    }
}

impl SaveCard {
    /// The button, and the card while it is open. `make`: puts together what is shown, and says from where one looks at it.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        has: Has,
        make: impl FnOnce(Chosen) -> Result<Made, String>,
    ) {
        let button = egui::Button::new("Save as 3D model\u{2026}").selected(self.is_open);
        let hover = "Save this as a file for 3D programs like Blender and Godot";
        if ui.add(button).on_hover_text(hover).clicked() {
            self.is_open = !self.is_open;
            self.saver.clear();
        }
        if !self.is_open {
            return;
        }
        let last: Option<(u64, bool)> = ui.data(|d| d.get_temp(open_id()));
        ui.data_mut(|d| d.remove::<(u64, bool)>(open_id()));
        let goes_back = last.is_some_and(|(_, closes)| closes);
        if goes_back || crate::keys::leaves_card(ui.ctx()) {
            self.is_open = false;
            return;
        }
        crate::keys::waits_for_an_answer(ui.ctx());
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp(open_id(), (pass, false)));
        let name = "save_3d_model";
        // At the edge: one still sees what is to be saved, and can turn it, since light and reflections stay as they are seen. At its top, below the app's own
        // bar, so that no button moves away when the card gets longer.
        let mut room = ui.ctx().content_rect().shrink(8.0);
        room.min.y = (room.min.y + BAR).min(room.max.y);
        let mut saves = false;
        egui::Area::new(egui::Id::unique(name))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(room.right_top())
            .constrain_to(room)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width((room.width() - 24.0).clamp(200.0, 330.0));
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
        // What is said of a file that was saved comes below the buttons.
        let below = if self.saver.went_well() { 200.0 } else { 130.0 };
        crate::phone::scrolls_above(ui, below, |ui| self.choices(ui, has));
        ui.add_space(6.0);
        let mut saves = false;
        ui.horizontal(|ui| {
            saves = self.saver.button(ui, "Save\u{2026}", true);
            self.is_open = !ui.button("Close").clicked();
        });
        self.saver.show_message(ui);
        if self.saver.went_well() {
            for l in &self.lost {
                ui.weak(l);
            }
        }
        saves
    }

    fn choices(&mut self, ui: &mut egui::Ui, has: Has) {
        ui.label("One .glb file, for programs like Blender and Godot.");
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
                    "The simpler shape that cars really drive on, in a scene of its own. Most programs don't show it at first; in Blender, \
                     tick its collection.",
                );
        }
        if has.distance {
            ui.checkbox(&mut self.distance, "With the simple models for the distance")
                .on_hover_text(
                    "The ones with fewer details that the game shows from far away, in a scene of their own.",
                );
        }
        if has.landscape {
            ui.checkbox(&mut self.landscape, "With sky, ground and surroundings")
                .on_hover_text(
                    "They are far larger than the track, so some programs show a tiny track in the middle of them at first.",
                );
        }
        ui.add_space(6.0);
        let what = match self.light {
            Light::Game => "Light and reflections",
            Light::Program => "Reflections",
        };
        ui.weak(format!("{what} stay as you see them now{}.", has.not_in_it));
        ui.weak("The models belong to the makers of the game they are from.");
    }

    fn save(
        &mut self,
        ctx: &egui::Context,
        has: Has,
        make: impl FnOnce(Chosen) -> Result<Made, String>,
    ) {
        let chosen = Chosen {
            collision: self.collision && has.collision,
            distance: self.distance && has.distance,
            landscape: self.landscape && has.landscape,
        };
        let made = make(chosen).and_then(|made| {
            let Made {
                thing,
                from,
                missing,
            } = made;
            // A block of the game that cannot be read is a mistake, and no file.
            if let Some(p) = thing.problems.first() {
                return Err(p.clone());
            }
            let file = thing.write(self.light, from).map_err(|e| e.to_string())?;
            self.lost = missing;
            self.lost.extend(file.lost);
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
