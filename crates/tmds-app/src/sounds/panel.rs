//! The switches for what is heard and seen of a race: one button that is always there ([`button`]), and everything else ([`panel`]). Both only read
//! the session's state and send commands, so they can be put wherever there is room.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_core::tracks::TrackKind;
use tmds_session::{
    Effect, EffectChange, EffectsSet, ForWhom, How, Loudness, PlaybackSet, Preset, SeenPreset,
    SoundHorn, SoundSet, State, Studio, Switch,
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
    if s.stage.sound.volume <= 0.0 {
        Some("The volume is at 0.")
    } else if !Effect::sounds().any(|e| s.doc.effect(e).on) {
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

/// What the words about an effect depend on besides how sure it is.
#[derive(Clone, Copy)]
struct Scene {
    driving: bool,
    /// A track that somebody has built.
    own_track: bool,
    platform: bool,
    /// Whoever drives is compared with a ghost that is no medal.
    against_own: bool,
    /// Other cars smoke or have their lamps lit, too.
    adds_to_others: bool,
}

impl Scene {
    fn of(s: &State) -> Self {
        let track = s.race.as_ref().map(|r| r.source);
        let against = s.drive.wheel().and_then(|w| w.against);
        Self {
            driving: s.drive.is_on(),
            own_track: track.is_some_and(|t| t.as_custom().is_some()),
            platform: track.is_some_and(|t| t.kind == TrackKind::Platform),
            against_own: against.is_some_and(|k| k.medal().is_none()),
            adds_to_others: Effect::sights().any(|e| s.doc.effect(e).on && s.is_of_others(e)),
        }
    }
}

/// What there is to know about an effect of the followed ghost or of whoever drives, in a word and in sentences: how sure it is. That the game does
/// not show it for a ghost at all is said once, for all of them.
/// `of_others`: other cars have it, too.
fn words(e: Effect, how: How, now: Scene, of_others: bool) -> Option<(&'static str, String)> {
    let (word, sentence) = match (how, e) {
        (How::Exact, Effect::NearestEngine) => return None,
        (How::Exact, _) if now.driving && of_others => (
            "ours for other cars",
            "In the game only your own car has this. That other cars have it, too, is our addition.",
        ),
        (How::Exact, _) => return None,
        (How::WorkedOut, Effect::CarLights) if of_others => (
            "not for every ghost",
            "Some of these ghosts don't hold which buttons were pressed, and braking can hardly be seen from where a car was. \"Guessed braking, too\" shows a guess.",
        ),
        (How::WorkedOut, Effect::CarLights) => (
            "not for this ghost",
            "This ghost doesn't hold which buttons were pressed, and braking can hardly be seen from where a car was. \"Guessed braking, too\" shows a guess.",
        ),
        (How::WorkedOut, Effect::GuessedBraking) => (
            "often wrong",
            "For ghosts that don't hold which buttons were pressed: their lights, and the smoke of their front tyres. In our tests a third of \
             the braking was found at best, and often it was shown where there was none.",
        ),
        (How::WorkedOut, _) if of_others => (
            "partly estimated",
            "Some of these ghosts don't hold which buttons were pressed, so for them this is estimated from where the car was. In the game only the car you \
             drive has this.",
        ),
        (How::WorkedOut, _) => (
            "estimated",
            "This ghost doesn't hold which buttons were pressed, so this is estimated from where the car was.",
        ),
        (_, Effect::RaceDisplay) => ("partly ours", about_display(now)),
        (_, Effect::Fades) if now.driving => (
            "partly ours",
            "After your race the picture goes to white as in the game. There it comes back with a replay behind the results, here with your last picture.",
        ),
        (_, Effect::Fades) => (
            "partly ours",
            "The game's replay after your race comes from white like this, only quicker.",
        ),
        (_, Effect::TurningSky) => (
            "partly ours",
            "How fast it turns is the game's. Where it stands is ours: in the game it also turns while you choose your ghosts.",
        ),
        _ => (
            "our addition",
            "The game has this for your own car only, not for ghosts.",
        ),
    };
    let mut all = sentence.to_owned();
    if e == Effect::RaceDisplay {
        for (is_so, more) in [
            (
                now.platform,
                " On a platform track the game counts your retries instead of the time.",
            ),
            (
                now.own_track,
                " On a track of somebody's own the game shows no difference to a ghost at the checkpoints; here you see it.",
            ),
            (
                now.against_own && !now.own_track,
                " The game compares you with a medal's ghost only, not with one of your own.",
            ),
        ] {
            if is_so {
                all.push_str(more);
            }
        }
    }
    Some((word, all))
}

fn about_display(now: Scene) -> &'static str {
    if now.driving {
        "Speed, laps and checkpoint times are the game's. It has the clock on its lower screen, in other digits: its place here is ours."
    } else {
        "The numbers are what the game would show for this drive, against the ghost you choose. The clock's place is ours: the game has it on its \
         lower screen."
    }
}

/// The two sides of the card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Side {
    #[default]
    Hear,
    See,
}

/// `trouble`: why the device does not play, and whether that is a fault ([`super::race::RaceSound::trouble`]).
pub fn panel(ui: &mut egui::Ui, studio: &Studio, trouble: Option<&(String, bool)>) {
    let (sound, preset, seen, rows, silent, scene, countdown) = {
        let s = studio.read();
        (
            s.stage.sound,
            s.doc.preset(),
            s.doc.seen_preset(),
            Effect::ALL.map(|e| (e, s.doc.effect(e), s.how(e), s.is_of_others(e))),
            why_silent(&s),
            Scene::of(&s),
            s.stage.transport.countdown,
        )
    };
    let id = egui::Id::unique("sounds_side");
    let mut side = ui.data(|d| d.get_temp::<Side>(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        let w = &mut Widgets::new(ui, studio);
        for (to, text, hover) in [
            (Side::Hear, "Hear", "The volume and the sounds"),
            (
                Side::See,
                "See",
                "What lies over the picture and on the cars",
            ),
        ] {
            let text = egui::RichText::new(text).size(16.0);
            let button =
                egui::Button::selectable(side == to, text).min_size(egui::vec2(72.0, 28.0));
            if w.button_here(button, hover) {
                side = to;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, side));
    ui.separator();
    match side {
        Side::Hear => hear(ui, studio, trouble, (sound, silent, preset)),
        Side::See => see(ui, studio, seen, scene),
    }
    ui.add_space(4.0);
    let is_heard = side == Side::Hear;
    for one in rows.into_iter().filter(|(e, ..)| e.is_sound() == is_heard) {
        row(ui, studio, one, scene);
    }
    if !scene.driving {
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

/// Above the switches of the sounds: how loud they are, whether they are heard at all, and their presets.
fn hear(
    ui: &mut egui::Ui,
    studio: &Studio,
    trouble: Option<&(String, bool)>,
    (sound, silent, preset): (Loudness, Option<&str>, Option<Preset>),
) {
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
}

/// Above the switches of what is seen: its presets, and what the game has of it.
fn see(ui: &mut egui::Ui, studio: &Studio, preset: Option<SeenPreset>, now: Scene) {
    ui.horizontal_wrapped(|ui| {
        let w = &mut Widgets::new(ui, studio);
        for p in SeenPreset::ALL {
            let hover = match p {
                SeenPreset::AsInTheGame => {
                    "The car you follow or drive shows what your own car shows in the game."
                }
                SeenPreset::Everything => {
                    "Smoke and lights of every car. Guessed braking stays off, because it is often wrong."
                }
                SeenPreset::Nothing => {
                    "Only the race, and at the start 3, 2, 1, go and the lamps. While you drive you see time, speed and checkpoints in this app's own words."
                }
            };
            let choice = Choice {
                text: p.title(),
                chosen: preset == Some(p),
                disabled: None,
                hover: Some(hover),
            };
            w.choice(choice, || EffectsSet {
                seen: Some(p),
                ..EffectsSet::of()
            });
        }
    });
    // There always is a line, so that nothing moves away from under the pointer.
    ui.weak(match preset {
        Some(SeenPreset::Nothing) if now.driving => {
            "You see time, speed and checkpoints in this app's own words."
        }
        Some(SeenPreset::Nothing) => {
            "While you drive you see time, speed and checkpoints in this app's own words."
        }
        _ if now.driving && now.adds_to_others => {
            "In the game your car shows this, and no other car does: this app adds it to them."
        }
        _ if now.driving => "In the game your car shows all of this.",
        _ => {
            "The game shows this only for the car you drive. Its replays have the turning sky and the fade from white, too; the rest this app adds."
        }
    });
}

fn row(
    ui: &mut egui::Ui,
    studio: &Studio,
    (e, now, how, of_others): (Effect, Switch, How, bool),
    scene: Scene,
) {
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
            let mine = if scene.driving {
                "My car"
            } else {
                "Followed"
            };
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
        if e == Effect::RaceDisplay {
            ui.weak("time, speed, laps, checkpoints").on_hover_text(
                "In the corners, as in the game. Without it you see the same in words while you drive.",
            );
        }
        if let Some((word, sentence)) = words(e, how, scene, of_others).filter(|_| now.on) {
            ui.weak(word).on_hover_text(sentence);
        }
    });
}
