//! The switches for the sound of the race: one button that is always there ([`button`]), and everything else ([`panel`]). Both only read
//! the session's state and send commands, so they can be put wherever there is room.

use eframe::egui;
use tmds_session::{
    Effect, EffectChange, EffectsSet, ForWhom, Preset, SoundSet, State, Studio, Switch,
};

/// Sound on or off.
pub fn button(ui: &mut egui::Ui, studio: &Studio) {
    let on = studio.read().stage.sound.on;
    let (text, does) = if on {
        ("Sound on", "Switch the sound off")
    } else {
        ("Sound off", "Switch the sound on")
    };
    let b = ui.selectable_label(on, text).on_hover_text(does);
    if b.clicked() {
        studio.send(SoundSet {
            on: (!on).into(),
            ..SoundSet::of()
        });
    }
}

/// Why nothing is heard although the sound is on; `None` if there is something to be heard.
fn why_silent(s: &State) -> Option<&'static str> {
    let t = &s.stage.transport;
    if s.race.is_none() {
        Some("There is sound when a race with ghosts is open.")
    } else if !t.playing {
        Some("There is sound while the race plays.")
    } else if t.speed != 1.0 {
        Some("There is sound only at 1x speed.")
    } else {
        None
    }
}

/// `error`: why the device does not play ([`super::race::RaceSound::error`]).
pub fn panel(ui: &mut egui::Ui, studio: &Studio, error: Option<&str>) {
    let (sound, preset, switches, silent) = {
        let s = studio.read();
        let switches = Effect::ALL.map(|e| (e, s.doc.effect(e)));
        let silent = why_silent(&s);
        (s.stage.sound, s.doc.preset(), switches, silent)
    };
    ui.horizontal(|ui| {
        button(ui, studio);
        let mut percent = (sound.volume * 100.0).round();
        let slider = egui::Slider::new(&mut percent, 0.0..=100.0)
            .suffix(" %")
            .text("Volume");
        if ui.add_enabled(sound.on, slider).changed() {
            studio.send(SoundSet {
                volume: (percent / 100.0).into(),
                ..SoundSet::of()
            });
        }
    });
    if let Some(e) = error {
        ui.colored_label(ui.visuals().error_fg_color, e);
        ui.label("Switch the sound off and on to try again.");
    } else if let Some(why) = silent.filter(|_| sound.on) {
        ui.weak(why);
    }
    ui.horizontal_wrapped(|ui| {
        for p in Preset::ALL {
            if ui.selectable_label(preset == Some(p), p.title()).clicked() {
                studio.send(EffectsSet {
                    preset: Some(p),
                    ..EffectsSet::of()
                });
            }
        }
    });
    egui::Grid::new("race sounds")
        .num_columns(2)
        .show(ui, |ui| {
            for (e, now) in switches {
                row(ui, studio, e, now);
                ui.end_row();
            }
        });
}

fn row(ui: &mut egui::Ui, studio: &Studio, e: Effect, now: Switch) {
    let set = |change: EffectChange| studio.send(EffectsSet::one(e, change));
    let mut on = now.on;
    if ui.checkbox(&mut on, e.title()).changed() {
        set(EffectChange {
            on: Some(on),
            ..EffectChange::default()
        });
    }
    if !e.has_whose() {
        return;
    }
    ui.add_enabled_ui(now.on, |ui| {
        ui.horizontal(|ui| {
            for (whose, text) in [
                (ForWhom::Followed, "Followed ghost"),
                (ForWhom::All, "All ghosts"),
            ] {
                let is_it = now.whose == whose;
                if ui.selectable_label(is_it, text).clicked() && !is_it {
                    set(EffectChange {
                        whose: Some(whose),
                        ..EffectChange::default()
                    });
                }
            }
        });
    });
}
