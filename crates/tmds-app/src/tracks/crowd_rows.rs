//! Trainings in the list of ghosts (`docs/studio/crowds.md`): one row for each, with how many of how many tries can be seen, and below the list a card with
//! what they look like, which of them are seen, and the best ones.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_session::{
    CROWD_BY, Crowd, CrowdBy, CrowdCount, CrowdsKeep, CrowdsRemove, CrowdsSet, MAX_TRIES_SHOWN,
    TryIs, USUAL_TRIES,
};

use super::TracksView;
use super::ghost_ui::raw_time;
use crate::widgets::{Choice, Scale, Widgets};

/// The numbers of tries that are offered, as far as there are more than that.
const MANY: [usize; 6] = [100, 500, 1000, 2000, 5000, 10_000];
/// So many of the best tries are on the card.
const BEST: usize = 5;

/// "12,480"
pub fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + 3);
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

/// What to know before asking for more than usual of so many tries. `None`: there are no more.
fn before_more(all: usize, in_a_browser: bool) -> Option<String> {
    if all <= USUAL_TRIES {
        return None;
    }
    let mut out = match in_a_browser {
        true => format!(
            "In a browser more than {} take a while to come in, on a slow computer a minute or more.",
            grouped(USUAL_TRIES)
        ),
        false => format!(
            "More than {} need a fast graphics card to move smoothly.",
            grouped(USUAL_TRIES)
        ),
    };
    if all > MAX_TRIES_SHOWN {
        out += &format!(" No more than {} can be shown", grouped(MAX_TRIES_SHOWN));
        out += match in_a_browser {
            true => " here. The app for Windows shows up to 10,000, and is much quicker.",
            false => ".",
        };
    }
    Some(out)
}

/// Under its name in the list.
fn state_words(c: &Crowd) -> String {
    let count = c.count();
    match c.trouble() {
        Some(why) => why.to_owned(),
        None if !c.on => "training, switched off".to_owned(),
        None if count.coming > 0 => {
            format!("training, {} still to come", grouped(count.coming))
        }
        None if count.shown == 0 && count.no_room > 0 => {
            "training, no room for it in memory".to_owned()
        }
        None => format!("training, {} finished", grouped(c.finished())),
    }
}

/// What the person has to know about how many are there. `is_of_another`: it was made with another version of the physics.
fn count_words(c: &CrowdCount, is_of_another: bool) -> String {
    let mut out = format!(
        "{} of {} tries are shown.",
        grouped(c.shown),
        grouped(c.all)
    );
    if c.coming > 0 {
        out += &format!(" {} more are being driven.", grouped(c.coming));
    }
    if c.other > 0 {
        let (are, they) = match c.other {
            1 => ("1 try".to_owned(), "is"),
            n => (format!("{} tries", grouped(n)), "are"),
        };
        out += &format!(" {are} did not come out as in the training, and {they} left out.");
        if is_of_another {
            out += " They were made with another version of the toolkit.";
        }
    }
    if c.no_room > 0 {
        out += &format!(
            " There is no room in memory for {} more.",
            grouped(c.no_room)
        );
    }
    out
}

/// What a try has come to.
fn result(t: &TryIs) -> String {
    let retries = match t.retries {
        0 => String::new(),
        1 => ", 1 retry".to_owned(),
        n => format!(", {n} retries"),
    };
    match (t.finish_time_raw, t.to_finish_m) {
        (Some(raw), _) => format!("{}{retries}", raw_time(raw.max(0) as u32)),
        (None, Some(left)) => format!("{left:.0} m left{retries}"),
        (None, None) => format!("not finished{retries}"),
    }
}

/// The colours from the lowest value to the highest, with words at both ends.
fn scale(ui: &mut egui::Ui, by: CrowdBy) {
    let Some([low, high]) = by.ends() else {
        return;
    };
    ui.horizontal(|ui| {
        let text = |t: &str| egui::Label::new(egui::RichText::new(t).size(11.0)).selectable(false);
        ui.add(text(low));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(120.0, 10.0), egui::Sense::hover());
        let ramp = CrowdBy::ramp();
        let wide = rect.width() / ramp.len() as f32;
        for (i, [r, g, b]) in ramp.into_iter().enumerate() {
            let left = rect.left() + wide * i as f32;
            let one = egui::Rect::from_min_size(
                egui::pos2(left, rect.top()),
                // A little into the next one, or there would be gaps.
                egui::vec2(wide + 0.5, rect.height()),
            );
            let color = egui::Color32::from_rgb(r, g, b);
            ui.painter().rect_filled(one, 0.0, color);
        }
        ui.add(text(high));
    });
}

impl TracksView {
    /// Above the ghosts: a row for each training on this track.
    pub(super) fn crowd_rows(&mut self, ui: &mut egui::Ui) {
        let studio = self.playback.studio.clone();
        let s = self.playback.state();
        let open = &mut self.list.crowd;
        if s.crowds().is_empty() {
            *open = None;
            return;
        }
        for c in s.crowds() {
            let count = c.count();
            let number = c.number;
            ui.horizontal(|ui| {
                let side = crate::phone::at_least(ui, 24.0);
                let size = egui::vec2(side, side);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let w = &mut Widgets::new(ui, &studio);
                let id = egui::Id::unique(("tracks_crowd", number));
                w.switch((id, rect), c.on, &format!("Show {}", c.name), |on| {
                    CrowdsSet {
                        shown: Some(on),
                        ..CrowdsSet::of(number)
                    }
                });
                let is_open = *open == Some(number);
                let right = format!("{} of {}", grouped(count.shown), grouped(count.all));
                let font = egui::TextStyle::Body.resolve(w.ui.style());
                let color = w.ui.visuals().text_color();
                let wide = w.ui.painter().layout_no_wrap(right.clone(), font, color);
                let room = w.ui.available_width() - wide.size().x - 24.0;
                let text = egui::RichText::new(&*c.name).strong();
                let button = egui::Button::selectable(is_open, text)
                    .truncate()
                    .min_size(egui::vec2(0.0, side));
                let hover = "Its colours and lines, which tries are shown, and the best ones";
                let mut pressed = false;
                w.ui.scope(|ui| {
                    ui.set_max_width(room.max(60.0));
                    pressed = Widgets::new(ui, &studio).button_here(button, hover);
                });
                if pressed {
                    *open = (!is_open).then_some(number);
                }
                w.ui.add(egui::Label::new(right).selectable(false));
            });
            let small = egui::RichText::new(state_words(c)).size(11.0);
            let small = match c.trouble() {
                Some(_) => small.color(ui.visuals().warn_fg_color),
                None => small.weak(),
            };
            ui.add(egui::Label::new(small).wrap().selectable(false));
        }
        ui.add_space(2.0);
        ui.separator();
    }

    /// Below the list: what can be done with the training that is open there.
    pub(super) fn crowd_card(&self, ui: &mut egui::Ui) {
        let studio = self.playback.studio.clone();
        let s = self.playback.state();
        let open = self.list.crowd;
        let Some(c) = s.crowds().iter().find(|c| Some(c.number) == open) else {
            return;
        };
        ui.add(egui::Label::new(egui::RichText::new(&*c.name).strong().size(15.0)).truncate());
        let words = count_words(&c.count(), c.is_of_another_version());
        ui.add(egui::Label::new(words).wrap());
        Self::crowd_looks(ui, &studio, c);
        Self::crowd_choice(ui, &studio, c);
        Self::crowd_best(ui, &studio, c);
        let w = &mut Widgets::new(ui, &studio);
        let hover = "The file stays, and so do tries that you have kept as ghosts";
        w.button(egui::Button::new("Take it off this track"), hover, || {
            CrowdsRemove::of(c.number)
        });
        ui.separator();
    }

    fn crowd_looks(ui: &mut egui::Ui, studio: &tmds_session::Studio, c: &Crowd) {
        let (number, look) = (c.number, c.look());
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Label::new("Colours").selectable(false));
            let w = &mut Widgets::new(ui, studio);
            let hover = "What the colours of the cars and their lines stand for";
            w.list(look.by.name(), hover, false, |w| {
                for by in CROWD_BY {
                    let choice = Choice {
                        text: by.name(),
                        chosen: by == look.by,
                        disabled: None,
                        hover: None,
                    };
                    w.choice(choice, || CrowdsSet {
                        colour: Some(by),
                        ..CrowdsSet::of(number)
                    });
                }
            });
        });
        scale(ui, look.by);
        let hover = "The way that each of them drives. Where many have driven it is denser. Which part of it is seen you choose under Lines, for all lines.";
        let w = &mut Widgets::new(ui, studio);
        w.checkbox_with(look.lines, "Driven lines".into(), hover, |on| CrowdsSet {
            lines: Some(on),
            ..CrowdsSet::of(number)
        });
    }

    /// How many of them, and from when in the training.
    fn crowd_choice(ui: &mut egui::Ui, studio: &tmds_session::Studio, c: &Crowd) {
        let (number, all) = (c.number, c.count().all);
        let most = all.min(MAX_TRIES_SHOWN);
        let mut offered: Vec<usize> = MANY.into_iter().filter(|n| *n < most).collect();
        offered.push(most);
        if offered.len() > 1 {
            if let Some(text) = before_more(all, cfg!(target_arch = "wasm32")) {
                ui.add(egui::Label::new(egui::RichText::new(text).size(11.0).weak()).wrap());
            }
            ui.horizontal_wrapped(|ui| {
                let label = ui.add(egui::Label::new("How many").selectable(false));
                label.on_hover_text(
                    "The best ones are always among them, and the others are spread evenly over the training",
                );
                let now = c.most().min(most);
                let w = &mut Widgets::new(ui, studio);
                for n in offered {
                    let text = match n == all {
                        true => format!("All {}", grouped(n)),
                        false => grouped(n),
                    };
                    let choice = Choice {
                        text: &text,
                        chosen: n == now,
                        disabled: None,
                        hover: None,
                    };
                    w.choice(choice, || CrowdsSet {
                        most: Some(n as u32),
                        ..CrowdsSet::of(number)
                    });
                }
            });
        }
        if all < 2 {
            return;
        }
        let [from, to] = c.part().map(|v| v * 100.0);
        let percent = Scale {
            limits: (0.0, 100.0),
            logarithmic: false,
            decimals: 0,
            unit: " %",
        };
        let label = ui.add(egui::Label::new("Part of the training").selectable(false));
        label.on_hover_text(
            "0 % is where it began and 100 % where it ended. Pull both to see how it learned.",
        );
        let set = |part: [f64; 2]| CrowdsSet {
            part: Some(part.map(|v| (v / 100.0).clamp(0.0, 1.0))),
            ..CrowdsSet::of(number)
        };
        let w = &mut Widgets::new(ui, studio);
        // One end pushes the other one before it.
        w.slider(("From", ""), from, &percent, |v| set([v, to.max(v)]));
        w.slider(("To", ""), to, &percent, |v| set([from.min(v), v]));
    }

    fn crowd_best(ui: &mut egui::Ui, studio: &tmds_session::Studio, c: &Crowd) {
        ui.add(egui::Label::new(egui::RichText::new("The best tries").strong()).selectable(false));
        for t in c.best(BEST) {
            ui.horizontal(|ui| {
                let w = &mut Widgets::new(ui, studio);
                w.enabled = c.trouble().is_none();
                let hover = "Makes an ordinary ghost of this try, with its buttons: to follow it, to race it, and to save it as a file";
                w.button(egui::Button::new("Keep this one"), hover, || {
                    CrowdsKeep::of(c.number, t.number)
                });
                let text = format!("{}  (try {})", result(&t), grouped(t.number as usize));
                ui.add(egui::Label::new(text).truncate().selectable(false));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_easy_to_read() {
        for (n, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (12_480, "12,480"),
            (1_234_567, "1,234,567"),
        ] {
            assert_eq!(grouped(n), text);
        }
    }

    #[test]
    fn whoever_wants_more_knows_before() {
        assert_eq!(before_more(USUAL_TRIES, false), None);
        assert_eq!(before_more(USUAL_TRIES, true), None);
        let all = [USUAL_TRIES + 1, MAX_TRIES_SHOWN + 1];
        let [some, most] = all.map(|n| before_more(n, false).expect("a word"));
        assert_eq!(
            some,
            "More than 5,000 need a fast graphics card to move smoothly."
        );
        assert!(most.starts_with(&some) && most.ends_with("No more than 10,000 can be shown."));
        let here = before_more(MAX_TRIES_SHOWN + 1, true).expect("a word");
        assert!(here.ends_with(
            "can be shown here. The app for Windows shows up to 10,000, and is much quicker."
        ));
    }

    #[test]
    fn it_is_said_how_many_of_how_many() {
        let mut c = CrowdCount {
            shown: 1200,
            coming: 3800,
            other: 1,
            no_room: 0,
            all: 12_480,
        };
        assert_eq!(
            count_words(&c, false),
            "1,200 of 12,480 tries are shown. 3,800 more are being driven. 1 try did not come out as in the training, and is left out."
        );
        c.coming = 0;
        assert!(
            count_words(&c, true)
                .ends_with("left out. They were made with another version of the toolkit.")
        );
        c.other = 0;
        for is_of_another in [false, true] {
            assert_eq!(
                count_words(&c, is_of_another),
                "1,200 of 12,480 tries are shown."
            );
        }
        c.no_room = 3800;
        assert_eq!(
            count_words(&c, false),
            "1,200 of 12,480 tries are shown. There is no room in memory for 3,800 more."
        );
    }
}
