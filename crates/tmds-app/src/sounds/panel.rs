//! The switches for the sound of the race: one button that is always there ([`button`]), and everything else ([`panel`]). Both only read
//! the session's state and send commands, so they can be put wherever there is room.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_session::{
    Effect, EffectChange, EffectsSet, ForWhom, How, PlaybackSet, Preset, SoundHorn, SoundSet,
    State, Studio, Switch,
};

use crate::widgets::{Choice, Widgets};

/// Sound on or off. Of one width, so that nothing beside it moves.
pub fn button(w: &mut Widgets<'_>, studio: &Studio) {
    let on = studio.read().stage.sound.on;
    let (text, does) = if on {
        ("Sound on", "Switches the sound off")
    } else {
        ("Sound off", "Switches the sound on")
    };
    let button = egui::Button::new(text)
        .selected(on)
        .min_size(egui::vec2(80.0, 30.0));
    w.button(button, does, || SoundSet {
        on: (!on).into(),
        ..SoundSet::of()
    });
}

/// The horn of the ghost that is followed.
pub fn horn(w: &mut Widgets<'_>, studio: &Studio) {
    let can = {
        let s = studio.read();
        s.stage.sound.on && why_silent(&s).is_none()
    };
    let was = std::mem::replace(&mut w.enabled, can);
    let hover =
        "Sounds the horn of the ghost you follow. It works while the race plays with sound.";
    w.button(egui::Button::new("Horn"), hover, SoundHorn::of);
    w.enabled = was;
}

/// Why nothing is heard although the sound is on; `None` if there is something to be heard.
fn why_silent(s: &State) -> Option<&'static str> {
    let t = &s.stage.transport;
    if let Some(w) = s.drive.wheel() {
        return (!w.is_running()).then_some("There is sound while you drive.");
    }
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

/// What there is to know about an effect of the followed ghost, in a word and in a sentence.
fn words(how: How) -> Option<(&'static str, &'static str)> {
    match how {
        How::Exact => None,
        How::WorkedOut => Some((
            "worked out",
            "This ghost doesn't hold which buttons were pressed, so this is worked out from where the car was.",
        )),
        How::Ours => Some((
            "our addition",
            "The game has this sound for your own car only, not for ghosts.",
        )),
    }
}

/// `trouble`: why the device does not play, and whether that is a fault ([`super::race::RaceSound::trouble`]).
pub fn panel(ui: &mut egui::Ui, studio: &Studio, trouble: Option<&(String, bool)>) {
    let (sound, preset, rows, silent, driving, countdown) = {
        let s = studio.read();
        (
            s.stage.sound,
            s.doc.preset(),
            Effect::ALL.map(|e| (e, s.doc.effect(e), s.how(e))),
            why_silent(&s),
            s.drive.is_on(),
            s.stage.transport.countdown,
        )
    };
    ui.horizontal_wrapped(|ui| {
        let w = &mut Widgets::new(ui, studio);
        button(w, studio);
        w.ui.label("Volume");
        let percent = (sound.volume * 100.0).round();
        w.slider(percent, 0.0..=100.0, " %", "Volume", |to| SoundSet {
            volume: (to / 100.0).into(),
            ..SoundSet::of()
        });
    });
    match trouble.filter(|_| sound.on) {
        Some((why, true)) => {
            ui.colored_label(ui.visuals().error_fg_color, why);
            ui.label("Switch the sound off and on to try again.");
        }
        Some((why, false)) => {
            ui.colored_label(ui.visuals().warn_fg_color, why);
        }
        // There always is a line: without one the buttons would move away from under the pointer.
        None if !sound.on => {
            ui.weak("The sound is off.");
        }
        None => {
            ui.weak(silent.unwrap_or("The sound is playing."));
        }
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let w = &mut Widgets::new(ui, studio);
        for p in Preset::ALL {
            let hover = match p {
                Preset::AsInTheGame => {
                    "You hear the car you follow or drive, and of the others the nearest one's engine."
                }
                Preset::Everything => "Every sound of every ghost",
                Preset::Quiet => "Only checkpoints and the countdown",
            };
            let choice = Choice {
                text: p.title(),
                chosen: preset == Some(p),
                disabled: None,
                hover: Some(hover),
            };
            w.choice(choice, || EffectsSet {
                preset: Some(p),
                ..EffectsSet::of()
            });
        }
    });
    if preset == Some(Preset::AsInTheGame) {
        ui.weak("The game's music is missing: this app can't play it yet.");
    }
    ui.add_space(4.0);
    for (e, now, how) in rows {
        row(ui, studio, (e, now, how), driving);
    }
    if !driving {
        ui.add_space(4.0);
        let w = &mut Widgets::new(ui, studio);
        let hover = "3, 2, 1, go, as before every race of the game";
        w.checkbox_with(countdown, "Begin with the countdown".into(), hover, |on| {
            PlaybackSet {
                countdown: Some(on),
                ..PlaybackSet::of()
            }
        });
    }
}

fn row(ui: &mut egui::Ui, studio: &Studio, (e, now, how): (Effect, Switch, How), driving: bool) {
    ui.horizontal_wrapped(|ui| {
        let w = &mut Widgets::new(ui, studio);
        w.checkbox(now.on, e.title().into(), |on| {
            let change = EffectChange {
                on: Some(on),
                ..EffectChange::default()
            };
            EffectsSet::one(e, change)
        });
        if e.has_whose() {
            w.enabled = now.on;
            let mine = if driving { "My car" } else { "Followed" };
            for (whose, text, hover) in [
                (ForWhom::Followed, mine, "Only of this car"),
                (ForWhom::All, "All", "Of every ghost that is shown"),
            ] {
                let choice = Choice {
                    text,
                    chosen: now.whose == whose,
                    disabled: None,
                    hover: Some(hover),
                };
                w.choice(choice, || {
                    let change = EffectChange {
                        whose: Some(whose),
                        ..EffectChange::default()
                    };
                    EffectsSet::one(e, change)
                });
            }
        }
        if let Some((word, sentence)) = words(how).filter(|_| now.on) {
            ui.weak(word).on_hover_text(sentence);
        }
    });
}
