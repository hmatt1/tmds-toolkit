//! **Save as video**: the button beside the playback bar, and its card over the picture. What is chosen becomes an order for [`crate::films`].

use std::cell::Cell;

use eframe::egui;
use tmds_session::{COUNTDOWN, Effect, PlaybackPause, track_title};
use tmds_video::{Quality, Ratio};

use super::TracksView;
use super::camera::Mode;
use super::drive::card;
use super::film::Shown;
use crate::films::{Ends, Order, To, Whose, length, sentence};
use crate::stays::Stays;
use crate::widgets::Widgets;

/// Where a film begins or ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Start,
    /// A moment after the followed ghost has finished.
    Finish,
    /// When the last ghost stops.
    End,
    /// Where the race stands now.
    Here,
}

impl Place {
    fn label(self) -> &'static str {
        match self {
            Self::Start => "the start",
            Self::Finish => "the finish",
            Self::End => "the end of all ghosts",
            Self::Here => "here, where the race stands",
        }
    }
}

/// Sizes with their names.
const SIZES: [(&str, (u32, u32)); 5] = [
    ("1920 x 1080", (1920, 1080)),
    ("1280 x 720", (1280, 720)),
    ("3840 x 2160 (4K)", (3840, 2160)),
    ("1080 x 1920, tall for phones", (1080, 1920)),
    ("1080 x 1080, square", (1080, 1080)),
];
const SMOOTH: Ratio = Ratio { num: 60, den: 1 };
const HALF: Ratio = Ratio { num: 30, den: 1 };
const RATES: [(&str, Ratio); 2] = [("60", SMOOTH), ("30", HALF)];
/// Many TVs and phones play videos up to level 5.1 of H.264: 4K at 30 pictures a second.
const MOST_LEVEL: u8 = 51;
const QUALITIES: [(&str, Quality); 3] = [
    ("Small file", Quality::Small),
    ("Good", Quality::Good),
    ("Best", Quality::Best),
];
const SPEEDS: [(&str, Ratio); 4] = [
    ("1/4x", Ratio { num: 1, den: 4 }),
    ("1/2x", Ratio { num: 1, den: 2 }),
    ("1x", Ratio { num: 1, den: 1 }),
    ("2x", Ratio { num: 2, den: 1 }),
];

/// What is chosen in the card. It stays for the next film.
pub struct FilmCard {
    pub(super) is_open: Cell<bool>,
    from: Place,
    to: Place,
    size: (u32, u32),
    rate: Ratio,
    quality: Quality,
    speed: Ratio,
    sound: bool,
    /// `None`: as somebody hears the race.
    music: Option<bool>,
    countdown: bool,
    shown: Shown,
    as_pictures: bool,
    /// Why the last one did not begin.
    trouble: Option<String>,
}

impl Default for FilmCard {
    fn default() -> Self {
        Self {
            is_open: Cell::new(false),
            from: Place::Start,
            to: Place::Finish,
            size: SIZES[0].1,
            rate: RATES[0].1,
            quality: Quality::Good,
            speed: Ratio::ONE,
            sound: true,
            music: None,
            countdown: false,
            shown: Shown::default(),
            as_pictures: false,
            trouble: None,
        }
    }
}

/// A list of which one is chosen.
fn choose<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    now: &mut T,
    all: impl IntoIterator<Item = (&'static str, T)> + Clone,
) {
    let label = all.clone().into_iter().find(|(_, v)| v == now);
    egui::ComboBox::from_id_salt(id)
        .selected_text(label.map_or("", |(l, _)| l))
        .show_ui(ui, |ui| {
            for (label, v) in all {
                ui.selectable_value(now, v, label);
            }
        });
}

impl FilmCard {
    /// How somebody likes their films. Which part of a race it was, how fast, and whether they were pictures belongs to one film.
    pub fn choices(&mut self, s: &mut Stays<'_>) {
        const SIZES: [(&str, (u32, u32)); 5] = [
            ("1080p", (1920, 1080)),
            ("720p", (1280, 720)),
            ("4k", (3840, 2160)),
            ("tall", (1080, 1920)),
            ("square", (1080, 1080)),
        ];
        const WORDS: [(&str, Quality); 3] = [
            ("small", Quality::Small),
            ("good", Quality::Good),
            ("best", Quality::Best),
        ];
        let usual = Self::default();
        s.one_of("tracks.video_size", &mut self.size, usual.size, &SIZES);
        s.one_of("tracks.video_rate", &mut self.rate, usual.rate, &RATES);
        let quality = &mut self.quality;
        s.one_of("tracks.video_quality", quality, usual.quality, &WORDS);
        s.flag("tracks.video_sound", &mut self.sound, true);
        let music = [("with", Some(true)), ("without", Some(false))];
        s.one_of("tracks.video_music", &mut self.music, None, &music);
        let shown = &mut self.shown;
        s.flag("tracks.video_display", &mut shown.race_display, true);
        s.flag("tracks.video_names", &mut shown.names, true);
        s.flag("tracks.video_lines", &mut shown.lines, true);
        s.flag("tracks.video_markers", &mut shown.markers, true);
    }

    /// `counts_down`: whether the race on the screen begins with the countdown. `has_music`: whether somebody hears it there.
    fn order(&self, ends: Ends, here: i64, counts_down: bool, has_music: bool) -> Order {
        let place = |p: Place| match p {
            Place::Start => ends.start,
            Place::Finish => ends.finish,
            Place::End => ends.end,
            Place::Here => here,
        };
        let from = match self.from {
            Place::Start if self.countdown => ends.start.min(-COUNTDOWN),
            p => place(p),
        };
        // The step that is seen now is in it, too.
        let to = place(self.to) + i64::from(self.to == Place::Here);
        Order {
            from,
            to: to.min(ends.end),
            // From here on it is as on the screen. A ghost with a head start brings no countdown with it.
            countdown: match self.from {
                Place::Start => self.countdown,
                _ => counts_down,
            },
            size: self.size,
            rate: self.rate,
            quality: self.quality,
            speed: self.speed,
            sound: self.sound && self.speed == Ratio::ONE,
            music: self.music.unwrap_or(has_music),
            shown: self.shown,
            as_pictures: self.as_pictures,
        }
    }

    fn main_choices(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("film_choices")
            .num_columns(2)
            .show(ui, |ui| {
                let named = |all: &'static [Place]| all.iter().map(|p| (p.label(), *p));
                ui.label("From");
                choose(
                    ui,
                    "film_from",
                    &mut self.from,
                    named(&[Place::Start, Place::Here]),
                );
                ui.end_row();
                ui.label("To");
                let ends = named(&[Place::Finish, Place::End, Place::Here]);
                choose(ui, "film_to", &mut self.to, ends);
                ui.end_row();
                ui.label("Size");
                choose(ui, "film_size", &mut self.size, SIZES);
                ui.end_row();
            });
    }

    fn more(&mut self, ui: &mut egui::Ui, has_music: bool) {
        egui::Grid::new("film_more").num_columns(2).show(ui, |ui| {
            ui.label("Pictures a second");
            choose(ui, "film_rate", &mut self.rate, RATES);
            ui.end_row();
            ui.label("Quality");
            choose(ui, "film_quality", &mut self.quality, QUALITIES);
            ui.end_row();
            ui.label("Speed");
            choose(ui, "film_speed", &mut self.speed, SPEEDS);
            ui.end_row();
        });
        if self.from == Place::Start {
            ui.checkbox(&mut self.countdown, "With the countdown");
        }
        ui.add_enabled_ui(self.sound && self.speed == Ratio::ONE, |ui| {
            let mut music = self.music.unwrap_or(has_music);
            let hover = "The game's own music. It belongs to those who made the game, and some video sites object to that.";
            let r = ui.checkbox(&mut music, "With music").on_hover_text(hover);
            if r.changed() {
                self.music = (music != has_music).then_some(music);
            }
        });
        ui.checkbox(&mut self.shown.race_display, "The game's race display");
        ui.checkbox(&mut self.shown.names, "Names over the ghosts");
        ui.checkbox(&mut self.shown.lines, "Driven lines and trails");
        ui.checkbox(&mut self.shown.markers, "Start, checkpoints, finish");
        ui.weak("Only what is on the screen now can be in the video.");
        // `docs/studio/video.md`, *Licences and patents*.
        if !self.as_pictures {
            ui.weak("The video encoders of Windows and of browsers are often licensed for personal use only. Read their terms before you earn money with a video.");
        }
    }
}

impl TracksView {
    /// Beside the playback bar's other buttons. Not while somebody drives: that bar has no such button.
    pub(super) fn film_button(&self, w: &mut Widgets<'_>, text: &str, height: f32) {
        let is_open = self.film_card.is_open.get();
        // Without a ghost there is nothing to see.
        w.enabled = self.playback.focus().is_some();
        let button = egui::Button::new(text)
            .selected(is_open)
            .min_size(egui::vec2(0.0, height));
        if w.button_here(
            button,
            "Save this race as an .mp4 file, as you see and hear it",
        ) {
            self.film_card.is_open.set(!is_open);
            self.sound_open.set(false);
            // Whoever chooses "here" means what they see.
            self.playback.studio.send(PlaybackPause {});
        }
    }

    pub(super) fn has_film_card(&self) -> bool {
        self.film_card.is_open.get()
    }

    /// Escape closes the card, an open list in it first. Before anything is drawn.
    pub(super) fn leave_the_film_card(&self, ctx: &egui::Context) {
        if self.film_card.is_open.get() && crate::keys::leaves_card(ctx) {
            self.film_card.is_open.set(false);
        }
    }

    /// The card, over the picture.
    pub(super) fn film_over(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let can = self.playback.focus().is_some() && !self.sound_open.get();
        if !self.film_card.is_open.get() || !can {
            self.film_card.is_open.set(false);
            return;
        }
        let is_low = rect.height() < 480.0;
        let rect = if is_low {
            ui.ctx().content_rect().shrink(8.0)
        } else {
            rect
        };
        let (mut close, mut save) = (false, false);
        let mut c = std::mem::take(&mut self.film_card);
        card(ui, rect, "tracks_film", |ui| {
            ui.label(egui::RichText::new("Save as video").size(20.0).strong());
            egui::ScrollArea::vertical()
                .max_height((rect.height() - 110.0).max(60.0))
                .auto_shrink([!is_low, true])
                .show(ui, |ui| {
                    save = self.film_choices(ui, &mut c);
                });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let text = egui::RichText::new("Save video").size(16.0).strong();
                let button = egui::Button::new(text).min_size(egui::vec2(112.0, 32.0));
                save = ui.add_enabled(save, button).clicked();
                close = ui
                    .add(egui::Button::new("Close").min_size(egui::vec2(80.0, 32.0)))
                    .clicked();
            });
        });
        self.film_card = c;
        if save {
            self.save_film(ui.ctx());
        }
        if close {
            self.film_card.is_open.set(false);
        }
    }

    /// What the card's choices come to for the race as it stands now.
    fn film_order(&self, c: &FilmCard) -> Order {
        let s = self.playback.state();
        let t = &s.stage.transport;
        let has_music = s.doc.effect(Effect::Music).on;
        c.order(
            Ends::of(&s),
            t.ticks().floor() as i64,
            t.countdown,
            has_music,
        )
    }

    /// All of the card but its buttons. Whether it can be saved so.
    fn film_choices(&self, ui: &mut egui::Ui, c: &mut FilmCard) -> bool {
        c.main_choices(ui);
        // Numbered pictures are only for where there is no video.
        if c.as_pictures {
            c.as_pictures = false;
            let video = self.film_order(c);
            let works = video.check().is_ok()
                && (self.films.offer(ui.ctx(), &video)).is_some_and(|o| o.video);
            c.as_pictures = !works;
        }
        let order = self.film_order(c);
        let possible = order.check();
        let offer = match &possible {
            Ok(()) => self.films.offer(ui.ctx(), &order),
            Err(_) => None,
        };
        let is_silent = order.speed != Ratio::ONE;
        let alone = order.sound && offer.as_ref().is_some_and(|o| o.video && !o.sound);
        ui.add_enabled_ui(!is_silent, |ui| {
            ui.checkbox(
                &mut c.sound,
                if alone {
                    "With the sound beside it"
                } else {
                    "With sound"
                },
            )
            .on_disabled_hover_text("Videos have sound only at normal speed for now.");
        });
        if is_silent {
            ui.label("At this speed the video will be silent.");
        }
        let level = order.settings().level();
        if !c.as_pictures && order.rate == SMOOTH && level.is_some_and(|l| l > MOST_LEVEL) {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Take 30 a second").clicked() {
                    c.rate = HALF;
                }
                ui.label("Many TVs and phones cannot play this size at 60 pictures a second.");
            });
        }
        let mut can = true;
        let warn = ui.visuals().warn_fg_color;
        match (&possible, &offer) {
            (Err(e), _) => {
                can = false;
                ui.colored_label(warn, sentence(&e.message));
            }
            (Ok(()), None) => {
                can = false;
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Finding out what this computer can do\u{2026}");
                });
            }
            (Ok(()), Some(o)) => {
                can &= o.video;
                if o.video {
                    ui.label(self.in_words(&order));
                }
                if let Some(why) = o.why.as_ref().filter(|_| !o.video || alone) {
                    ui.colored_label(warn, why);
                }
                if alone {
                    ui.label("The sound will be saved as a WAV file, to go with the video.");
                }
                let hover = "PNG files and a WAV file, for programs that make videos of them";
                let pictures = egui::Button::new("Save numbered pictures instead");
                if !o.video && ui.add(pictures).on_hover_text(hover).clicked() {
                    c.as_pictures = true;
                }
                if c.as_pictures {
                    ui.label("Numbered pictures and the sound, as no video can be made here.");
                }
            }
        }
        if self.films.is_busy_for_the_person() {
            can = false;
            ui.label("Another video is being saved. The line at the bottom says how far it is.");
        }
        if let Some(t) = &c.trouble {
            ui.colored_label(ui.visuals().error_fg_color, t);
        }
        let has_music = self.playback.state().doc.effect(Effect::Music).on;
        egui::CollapsingHeader::new("More")
            .id_salt("film_more_open")
            .show(ui, |ui| c.more(ui, has_music));
        can
    }

    fn in_words(&self, order: &Order) -> String {
        let settings = order.settings();
        let long = length(settings.clock().seconds());
        let size = if order.as_pictures {
            format!("{} pictures", settings.clock().pictures())
        } else {
            let mb = (settings.about_bytes() as f64 / 1e6).ceil();
            format!("{mb:.0} MB or less")
        };
        let camera = match self.mode {
            Mode::Follow | Mode::Above => "with the camera you have now",
            Mode::Overview | Mode::Fly | Mode::Start => "from where you look now",
        };
        format!("{long} long, {size}, seen {camera}")
    }

    fn save_film(&mut self, ctx: &egui::Context) {
        let order = self.film_order(&self.film_card);
        // The game's own words, and nobody's name.
        let name = self.playback.race().map(|r| track_title(&r.source));
        let to = To::Ask(name.unwrap_or_else(|| "Race".into()));
        let make = |o: &super::film::FilmOrder| self.race_film(ctx, o);
        match self.films.begin(ctx, order, to, Whose::default(), make) {
            Ok(()) => {
                self.film_card.trouble = None;
                self.film_card.is_open.set(false);
            }
            Err(e) => self.film_card.trouble = Some(sentence(&e.message)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENDS: Ends = Ends {
        start: 0,
        finish: 500,
        end: 620,
    };

    #[test]
    fn places_become_steps() {
        let mut c = FilmCard::default();
        let steps = |c: &FilmCard, here| {
            let o = c.order(ENDS, here, false, true);
            (o.from, o.to)
        };
        assert_eq!(steps(&c, 33), (0, 500));
        c.countdown = true;
        assert_eq!(steps(&c, 33), (-COUNTDOWN, 500));
        (c.from, c.to) = (Place::Here, Place::End);
        assert_eq!(steps(&c, 33), (33, 620), "no countdown there");
        c.to = Place::Here;
        assert_eq!(steps(&c, 33), (33, 34), "one step at least");
        assert_eq!(steps(&c, 620), (620, 620));
        assert!(c.order(ENDS, 620, false, true).check().is_err());
        // In slow motion it is silent without anybody asking for that.
        c.speed = SPEEDS[0].1;
        assert!(!c.order(ENDS, 33, false, true).sound);
        c.order(ENDS, 33, false, true).check().expect("possible");
    }

    /// A ghost with a head start is on its way before step 0. That is no countdown.
    #[test]
    fn the_countdown_is_there_if_somebody_wants_it() {
        let ends = Ends { start: -50, ..ENDS };
        let mut c = FilmCard::default();
        let of = |c: &FilmCard, counts_down| {
            let o = c.order(ends, -20, counts_down, true);
            (o.from, o.countdown)
        };
        for on_the_screen in [false, true] {
            assert_eq!(of(&c, on_the_screen), (-50, false));
        }
        c.countdown = true;
        assert_eq!(of(&c, false), (-COUNTDOWN, true));
        // From here on it is as on the screen.
        c.from = Place::Here;
        for on_the_screen in [false, true] {
            assert_eq!(of(&c, on_the_screen), (-20, on_the_screen));
        }
    }

    /// Music is as on the screen until somebody says otherwise here.
    #[test]
    fn music_is_a_choice_of_its_own() {
        let mut c = FilmCard::default();
        let of = |c: &FilmCard| [false, true].map(|on| c.order(ENDS, 0, false, on).music);
        assert_eq!(of(&c), [false, true]);
        for on in [false, true] {
            c.music = Some(on);
            assert_eq!(of(&c), [on, on]);
        }
    }

    #[test]
    fn errors_are_sentences() {
        assert_eq!(sentence("it is gone"), "It is gone.");
        assert_eq!(sentence("Done."), "Done.");
    }
}
