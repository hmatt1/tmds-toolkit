//! The switches for the sound of the race: one button that is always there ([`button`]), and everything else ([`panel`]). Both only read
//! the session's state and send commands, so they can be put wherever there is room.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_session::{
    Effect, EffectChange, EffectsSet, ForWhom, How, PlaybackSet, Preset, SoundHorn, SoundSet,
    State, Studio, Switch,
};

use super::output::about_to_play;
use crate::widgets::{Choice, Scale, Widgets};

/// Sound on or off: pressed while it is on. Of one width, so that nothing beside it moves.
pub fn button(w: &mut Widgets<'_>, studio: &Studio) {
    let on = studio.read().stage.sound.on;
    let does = if on {
        "The sound is on. Click to switch it off."
    } else {
        "The sound is off. Click to switch it on."
    };
    let button = egui::Button::new("Sound")
        .selected(on)
        .min_size(egui::vec2(80.0, 30.0));
    let is_near = w.button_near(button, does, || SoundSet {
        on: (!on).into(),
        ..SoundSet::of()
    });
    about_to_play(is_near && !on);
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
    if s.race.is_none() {
        return Some("There is sound when a race with ghosts is open.");
    }
    let stands = match s.drive.wheel() {
        Some(w) if !w.is_running() => Some("There is sound while you drive."),
        Some(_) => None,
        None if s.drive.is_on() => Some("There is sound while you drive."),
        None if !t.playing => Some("There is sound while the race plays."),
        None if t.speed != 1.0 => Some(OTHER_SPEED),
        None if s.waiting() == Some("loading") => {
            Some("The sound begins when everything is loaded.")
        }
        None => None,
    };
    stands.or_else(|| is_off(s))
}

const OTHER_SPEED: &str = "There is sound only at 1x speed.";

/// Whether somebody has turned everything down, in words.
fn is_off(s: &State) -> Option<&'static str> {
    let mut sounds = Effect::ALL.into_iter().filter(|e| e.is_sound());
    if s.stage.sound.volume <= 0.0 {
        Some("The volume is at 0.")
    } else if !sounds.any(|e| s.doc.effect(e).on) {
        Some("Every sound is switched off.")
    } else {
        None
    }
}

/// The same for whoever has not opened the card: only what they might wonder about while the race goes on.
pub fn why_silent_now(s: &State) -> Option<&'static str> {
    if !s.stage.sound.on || s.race.is_none() {
        return None;
    }
    match s.drive.wheel() {
        Some(w) => w.is_running().then(|| is_off(s)).flatten(),
        None if s.drive.is_on() || !s.stage.transport.playing => None,
        None if s.stage.transport.speed != 1.0 => Some(OTHER_SPEED),
        None => is_off(s),
    }
}

/// What there is to know about an effect of the followed ghost, in a word and in a sentence.
fn words(how: How) -> Option<(&'static str, &'static str)> {
    match how {
        How::Exact => None,
        How::WorkedOut => Some((
            "estimated",
            "This ghost doesn't hold which buttons were pressed, so this is estimated from where the car was.",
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
        let percent = (sound.volume * 100.0).round();
        let scale = Scale {
            limits: (0.0, 100.0),
            logarithmic: false,
            decimals: 0,
            unit: " %",
        };
        let hover = "How loud all of it is";
        w.slider(("Volume", hover), percent, &scale, |to| SoundSet {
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
                Preset::Quiet => "Only the countdown and the checkpoints",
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
    for (e, now, how) in rows.into_iter().filter(|(e, ..)| e.is_sound()) {
        row(ui, studio, (e, now, how), driving);
    }
    ui.add_space(4.0);
    ui.weak("At the start you can also see:");
    for (e, now, how) in rows.into_iter().filter(|(e, ..)| !e.is_sound()) {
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
