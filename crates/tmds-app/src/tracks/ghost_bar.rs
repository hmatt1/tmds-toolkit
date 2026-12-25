//! The bar under the picture: play, the timeline, which ghosts are shown, and the race's numbers. It reads the session's state and
//! sends commands, and does nothing else: egui's own widgets and input are forbidden here.

#![forbid(clippy::disallowed_methods)]

use eframe::egui;
use tmds_core::ghosts::{Split, TICK};
use tmds_session::{
    Driver, GhostKey, GhostsFollow, GhostsSet, Live, Moment, PlaybackPause, PlaybackSeek,
    PlaybackSet, PlaybackStep, Race, SPEEDS, point_name, retries_text,
};

use super::ghost_ui::{gap_text, goal, raw_time};
use super::{TracksView, scene};
use crate::viewers::swatch;
use crate::widgets::{Choice, Widgets};

/// The timeline's id, which decides what the arrow keys do.
pub fn timeline_id() -> egui::Id {
    egui::Id::unique("tracks_timeline")
}

/// The box in the bar that shows a ghost.
pub fn box_id(ghost: GhostKey) -> egui::Id {
    egui::Id::unique(("tracks_shown", ghost))
}

/// The bar's width from which everything but the timeline fits one row, and from which the live line needs one row only.
const ONE_ROW: f32 = 1155.0;
const TWO_ROWS: f32 = 640.0;
/// The room for the speed, whichever it is: on a phone and elsewhere. And for the box that shows a ghost.
const SPEED: [f32; 2] = [40.0, 46.0];
const SWITCH: f32 = 20.0;
/// How wide **Play** is for a finger, which is also **Pause**.
pub(super) const PLAY_FOR_FINGERS: f32 = 84.0;
/// The room at the right end of the ghosts' line for **Edit**.
const EDIT: f32 = 72.0;
/// The timeline's height; higher where the bar is as narrow as on a phone, for a finger.
const TIMELINE_HEIGHT: [f32; 2] = [24.0, 40.0];

/// A part of the live line.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum LinePart {
    /// Clock, speed and lap.
    Now,
    /// The last checkpoint and the gap there.
    Last,
}

/// The sign for play, or for pause, at the left of a button.
fn play_symbol(ui: &egui::Ui, button: egui::Rect, left: f32, (playing, enabled): (bool, bool)) {
    let mut color = ui.visuals().strong_text_color();
    if !enabled {
        color = ui.visuals().disable(color);
    }
    let c = egui::pos2(button.left() + left, button.center().y);
    let at = |x: f32, y: f32| egui::pos2(c.x + x, c.y + y);
    if playing {
        for x in [-6.0, 1.0] {
            let bar = egui::Rect::from_min_max(at(x, -7.0), at(x + 4.0, 7.0));
            ui.painter().rect_filled(bar, 1.0, color);
        }
    } else {
        let triangle = vec![at(-5.0, -8.0), at(8.0, 0.0), at(-5.0, 8.0)];
        let none = egui::Stroke::NONE;
        ui.painter()
            .add(egui::Shape::convex_polygon(triangle, color, none));
    }
}

/// How wide a ghost's box, its colour and its name with this text are beside each other.
fn ghost_width(ui: &egui::Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let white = egui::Color32::WHITE;
    let text = ui.painter().layout_no_wrap(text.to_owned(), font, white);
    let space = ui.spacing();
    // The square is not as high as a line.
    let square = ui.text_style_height(&egui::TextStyle::Body);
    let name = text.size().x + 2.0 * space.button_padding.x;
    crate::phone::at_least(ui, SWITCH) + square + name + 2.0 * space.item_spacing.x + 1.0
}

/// What the timeline says at a place: a time that the followed ghost has there, or else the timeline's own. With an offset the two are not
/// the same clock, so it says which one it means.
fn said_at(split: Option<&Split>, ticks: f64, has_offset: bool) -> String {
    let (text, whose) = match split {
        Some(s) => (
            format!("{}: {}", point_name(s.point), raw_time(s.time_raw)),
            "of this ghost's own time",
        ),
        None => {
            let text = scene::time_text((ticks.abs() as i32).saturating_mul(TICK));
            let sign = if ticks <= -1.0 { "-" } else { "" };
            (format!("{sign}{text}"), "on the timeline")
        }
    };
    if has_offset {
        format!("{text} {whose}")
    } else {
        text
    }
}

/// How many tries of trainings are shown. `None`: none.
pub fn tries_in_words(s: &tmds_session::State) -> Option<String> {
    match s.crowds().iter().map(|c| c.count().shown).sum() {
        0 => None,
        1 => Some("1 try".to_owned()),
        n => Some(format!("{} tries", super::crowd_rows::grouped(n))),
    }
}

impl TracksView {
    /// Under the picture: play, the timeline, and which ghosts are shown. Its height and the places of its buttons depend on
    /// the width alone, or a click would miss the button that has just moved, and the picture would change its size.
    pub(super) fn ghost_bar(&self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        // In one row where there is room for all of it, else in two. More ghosts than the medals have a list of their own beside the picture, and only
        // one row here, however many they are.
        let only_medals = self.playback.list().iter().all(|k| k.medal().is_some());
        let whom = |ui: &mut egui::Ui| match only_medals {
            true => self.medals(ui),
            false => self.whom(ui),
        };
        if ui.available_width() >= ONE_ROW {
            ui.horizontal(|ui| {
                self.transport(ui, true);
                ui.separator();
                whom(ui);
            });
        } else {
            let has_room = ui.available_width() >= TWO_ROWS;
            ui.horizontal_wrapped(|ui| self.transport(ui, has_room));
            ui.horizontal_wrapped(|ui| {
                whom(ui);
                if !has_room {
                    // On a phone there is room beside the last medal.
                    self.film_button(
                        &mut Widgets::new(ui, &self.playback.studio),
                        "Video\u{2026}",
                        0.0,
                    );
                }
            });
        }
        self.timeline(ui);
        // Where it is too long for one line it has two.
        if ui.available_width() >= TWO_ROWS {
            self.live_line(ui, &[LinePart::Now, LinePart::Last]);
        } else {
            self.live_line(ui, &[LinePart::Now]);
            self.live_line(ui, &[LinePart::Last]);
        }
        ui.add_space(2.0);
    }

    /// What changes while a ghost drives: it never wraps.
    pub(super) fn live_line(&self, ui: &mut egui::Ui, parts: &[LinePart]) {
        let size = egui::vec2(ui.available_width(), 24.0);
        let (row, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let mut line = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(layout));
        line.set_clip_rect(row.intersect(ui.clip_rect()));
        for part in parts {
            self.live_text(&mut line, *part);
        }
    }

    /// Play or pause.
    pub(super) fn play_button(&self, w: &mut Widgets<'_>, has_room: bool) {
        // Without a ghost there is nothing to play, but there is a track to drive on.
        let anyone = self.playback.anyone();
        w.enabled = anyone;
        let playing = self.playback.state().stage.transport.playing;
        let text = if playing { "Pause" } else { "Play" };
        // Room for the symbol, which egui's fonts do not have.
        let (size, wide) = if has_room {
            (18.0, 112.0)
        } else {
            (16.0, 72.0)
        };
        let room = if has_room { "      " } else { "     " };
        let text = egui::RichText::new(format!("{room}{text}")).size(size);
        // As wide as the longer word needs it with the room that a finger gets.
        let wide = match crate::phone::is_for_fingers(w.ui.ctx()) {
            true => f32::max(wide, PLAY_FOR_FINGERS),
            false => wide,
        };
        let play = egui::Button::new(text.strong()).min_size(egui::vec2(wide, 30.0));
        let at = if playing {
            w.button(play, "Space", || PlaybackPause {})
        } else {
            w.button(play, "Space", crate::keys::play)
        };
        let left = if has_room { 20.0 } else { 14.0 };
        play_symbol(w.ui, at, left, (playing, anyone));
        w.enabled = true;
    }

    fn transport(&self, ui: &mut egui::Ui, has_room: bool) {
        if !has_room {
            // One row also on a phone.
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding.x = 4.0;
        }
        let w = &mut Widgets::new(ui, &self.playback.studio);
        let anyone = self.playback.anyone();
        let (start, _) = self.playback.ends();
        let (playing, speed) = {
            let t = &self.playback.state().stage.transport;
            (t.playing, t.speed)
        };
        self.play_button(w, has_room);
        self.drive_button(w, has_room);
        self.sound_buttons(w, crate::phone::at_least(w.ui, 30.0));
        w.enabled = anyone;
        if has_room {
            self.film_button(w, "Save as video\u{2026}", 30.0);
        }
        let restart = egui::Button::new("Restart").min_size(egui::vec2(0.0, 30.0));
        w.button(restart, "Back to the start", || {
            PlaybackSeek::of(Moment::Step(start))
        });
        self.speed_list(
            w,
            speed,
            crate::phone::at_least(w.ui, SPEED[usize::from(has_room)]),
        );
        // Single moments are for whoever has stopped it. At the end, so that nothing comes after the room they leave.
        for (text, steps, hover) in [
            ("‹", -1, "One moment back (comma)"),
            ("›", 1, "One moment on (full stop)"),
        ] {
            let wide = crate::phone::at_least(w.ui, 18.0);
            let button = egui::Button::new(text).min_size(egui::vec2(wide, 30.0));
            if playing {
                w.room_for(button);
            } else {
                w.button(button, hover, || PlaybackStep { steps });
            }
        }
    }

    /// The speed there is, and behind it the others.
    fn speed_list(&self, w: &mut Widgets<'_>, now: f64, room: f32) {
        let studio = &self.playback.studio;
        let enabled = w.enabled;
        let size = egui::vec2(room, w.ui.spacing().interact_size.y);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        // Of one width, whichever it is.
        w.ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.set_min_width(room);
            let w = &mut Widgets::new(ui, studio);
            w.enabled = enabled;
            let text = SPEEDS.iter().find(|(s, _)| *s == now);
            let text = text.map_or_else(|| format!("{now}x"), |(_, t)| (*t).to_owned());
            w.chosen_list(&text, "How fast the race plays", |w| {
                for (each, text) in SPEEDS {
                    let slow = "Slow motion. The car glides from one recorded moment to the next, which this viewer adds.";
                    let choice = Choice {
                        text,
                        chosen: each == now,
                        disabled: None,
                        hover: (each < 1.0).then_some(slow),
                    };
                    w.choice(choice, || PlaybackSet {
                        speed: Some(each),
                        ..PlaybackSet::of()
                    });
                }
            });
        });
    }

    /// The sound's switch, and the arrow that opens the card.
    pub(super) fn sound_buttons(&self, w: &mut Widgets<'_>, height: f32) {
        let is_open = self.sound_open.get();
        if crate::sounds::panel::button_with_card(w, &self.playback.studio, is_open, height) {
            self.sound_open.set(!is_open);
        }
    }

    /// The followed ghost's clock, speed, lap and last checkpoint.
    fn live_text(&self, ui: &mut egui::Ui, part: LinePart) {
        let Some((m, d)) = self.playback.focus() else {
            if part == LinePart::Last {
                return;
            }
            let s = self.playback.state();
            let race = s.race.as_ref();
            let waiting = race.is_some_and(|r| r.on(&s.doc).next().is_some());
            let failed = waiting && s.is_ready();
            let is_phone = crate::phone::held(ui.ctx()) != crate::phone::Held::No;
            let nobody = race.is_some_and(|r| r.ghosts.is_empty());
            ui.weak(if nobody && is_phone {
                // The rest would be cut off, and *Drive* is beside it.
                "Nobody has driven here yet."
            } else if nobody {
                "Nobody has driven here yet. Drive this track yourself, or add a ghost."
            } else if failed {
                "This ghost cannot be read. Technical details say why."
            } else if waiting {
                "Loading the ghosts…"
            } else {
                "No ghost is shown."
            });
            return;
        };
        let l = d.live(self.playback.ticks_of(m));
        if part == LinePart::Last {
            self.last_split(ui, m, &d, &l);
            return;
        }
        swatch(ui, self.playback.color(m));
        // Of one width whatever the digits are, so that nothing beside it jumps.
        let clock = egui::RichText::new(l.clock.to_string())
            .monospace()
            .size(18.0);
        let retries = self.playback.state().retries_now(m);
        let is_platform = {
            let s = self.playback.state();
            s.race.as_ref().is_some_and(Race::is_platform)
        };
        ui.label(clock.strong()).on_hover_text(if is_platform {
            "The time of the drive. It stops at the finish, while the car rolls on. The game does not show it on a platform track: there the retries count."
        } else {
            "The race time as the game shows it. It stops at the finish, while the car rolls on."
        });
        if let Some(n) = retries {
            ui.label(retries_text(n))
                .on_hover_text("How often the car was put back to a checkpoint so far. That is what counts on a platform track.");
        }
        ui.monospace(format!("{:3} km/h", l.kmh))
            .on_hover_text("What the game's speedometer would show");
        if l.lap.1 > 1 {
            ui.label(format!("Lap {} of {}", l.lap.0, l.lap.1));
        }
    }

    /// The last checkpoint, the gap there, and whether the race or the recording is over.
    fn last_split(&self, ui: &mut egui::Ui, key: GhostKey, d: &Driver, l: &Live) {
        let last = l.passed.checked_sub(1).and_then(|i| d.splits.get(i));
        if let Some(s) = last {
            let name = if l.finished {
                "Finished".to_owned()
            } else {
                point_name(s.point)
            };
            ui.label(name);
            if let Some((other, _)) = self.playback.versus()
                && let Some(gap) = self.playback.gap(s, key, other)
            {
                gap_text(ui, &gap);
                let whose = match self.playback.state().start_apart(key, other) {
                    false => "",
                    true if self.playback.on_the_timeline => ", on the timeline",
                    true => ", in race time",
                };
                ui.weak(format!("to {}{whose}", self.playback.name_inside(other)));
            }
        }
        if l.ended && !l.finished {
            ui.label("The recording ends here.");
        }
    }

    pub(super) fn timeline(&self, ui: &mut egui::Ui) {
        let narrow = usize::from(ui.available_width() < TWO_ROWS);
        let size = egui::vec2(
            ui.available_width().max(60.0),
            crate::phone::at_least(ui, TIMELINE_HEIGHT[narrow]),
        );
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let (start, end) = self.playback.ends();
        let now = self.playback.ticks();
        let place = (timeline_id(), rect);
        let w = &mut Widgets::new(ui, &self.playback.studio);
        let line = w.timeline(place, now, (start, end), |to| {
            PlaybackSeek::of(Moment::Step(to))
        });
        let (rail, now) = (line.rect, line.at);

        let long = (end - start).max(1.0);
        let x_at = |ticks: f64| rail.left() + ((ticks - start) / long) as f32 * rail.width();
        let ticks_at =
            |x: f32| start + f64::from((x - rail.left()) / rail.width().max(1.0)) * (end - start);
        let v = ui.visuals();
        let painter = ui.painter();
        let bar = |from: f32, to: f32| {
            let y = rect.center().y;
            egui::Rect::from_min_max(egui::pos2(from, y - 3.0), egui::pos2(to, y + 3.0))
        };
        painter.rect_filled(bar(rail.left(), rail.right()), 3.0, v.extreme_bg_color);
        let focus = self.playback.focus();
        // Its own steps, moved by its offset.
        let offset = focus.as_ref().map_or(0.0, |(k, _)| {
            self.playback.ticks() - self.playback.ticks_of(*k)
        });
        let marks = || {
            focus
                .iter()
                .flat_map(|(_, d)| d.splits.iter().map(|s| (s, d.tick_of(s) + offset)))
        };
        if let Some((_, finish)) = marks().last() {
            // The race; what follows is the car rolling out.
            let to = x_at(finish.min(end));
            painter.rect_filled(bar(rail.left(), to), 3.0, v.widgets.inactive.bg_fill);
        }
        painter.rect_filled(bar(rail.left(), x_at(now)), 3.0, v.selection.bg_fill);
        let mark_color = focus.as_ref().map_or(v.text_color(), |(m, _)| {
            let [r, g, b] = self.playback.color(*m);
            egui::Color32::from_rgb(r, g, b)
        });
        for (_, at) in marks() {
            let x = x_at(at);
            if x <= rail.right() + 1.0 {
                let stroke = egui::Stroke::new(2.0, mark_color);
                painter.vline(x, rect.top() + 3.0..=rect.bottom() - 3.0, stroke);
            }
        }
        if end > start {
            let centre = egui::pos2(x_at(now), rect.center().y);
            painter.circle(centre, 7.0, line.look.bg_fill, line.look.fg_stroke);
        }
        if line.focused {
            let stroke = v.selection.stroke;
            painter.rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Inside);
        }
        if let Some(p) = line.pointer().filter(|_| end > start) {
            let near = marks().find(|(_, at)| (x_at(*at) - p.x).abs() < 5.0);
            let near = near.map(|(s, _)| s);
            line.tooltip(said_at(
                near,
                ticks_at(p.x).clamp(start, end),
                offset != 0.0,
            ));
        }
    }

    /// Whom the clock and the camera are about, the way to the list of all ghosts, and to the buttons of this one.
    pub(super) fn whom(&self, ui: &mut egui::Ui) {
        let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y.max(24.0));
        let (row, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let (rest, end) = row.split_left_right_at_x(row.right() - EDIT);
        let place = |ui: &mut egui::Ui, rect: egui::Rect, layout| {
            let mut line = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
            line.set_clip_rect(rect.intersect(ui.clip_rect()));
            line
        };
        let mut line = place(ui, rest, egui::Layout::left_to_right(egui::Align::Center));
        let list = self.playback.list();
        let on = list.iter().filter(|k| self.playback.is_on(**k)).count();
        let text = match tries_in_words(&self.playback.state()) {
            Some(tries) => format!("Ghosts: {on} of {} and {tries}", list.len()),
            None => format!("Ghosts: {on} of {} shown", list.len()),
        };
        // The square and the name say it, where there is no room for the word.
        let has_room = line.available_width() > 290.0;
        let w = &mut Widgets::new(&mut line, &self.playback.studio);
        let hover =
            "The list of all ghosts: show and hide them, follow one, and change how they look";
        if w.button_here(egui::Button::new(text), hover) {
            self.list.asked.set(true);
        }
        let Some((key, _)) = self.playback.focus() else {
            return;
        };
        if has_room {
            line.label("Following").on_hover_text(
                "The ghost the camera, the clock and the details are about. The clock runs for all of them.",
            );
        }
        swatch(&mut line, self.playback.color(key));
        line.add(egui::Label::new(self.playback.name(key)).truncate());
        // At the end of the row, so that nothing moves when another one is followed.
        if self.has_buttons(key) {
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            let mut line = place(ui, end, layout);
            self.edit_button(&mut Widgets::new(&mut line, &self.playback.studio), key);
        }
    }

    /// The medals' ghosts: a box that shows each, and its name, which follows it.
    fn medals(&self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 4.0;
        // Of a whole row.
        let row = ui.available_width();
        let w = &mut Widgets::new(ui, &self.playback.studio);
        let now = self.playback.focus().map(|(k, _)| k);
        for k in self.playback.list() {
            // A medal's is known before its ghost has been read.
            let time = match k {
                GhostKey::Medal(m) => self.opened.as_ref().and_then(|o| goal(&o.track, m)),
                GhostKey::Number(_) => {
                    let ghost = self.playback.driver(k);
                    ghost.map(|d| d.time_raw().map_or("not finished".into(), raw_time))
                }
            };
            let name = self.playback.name(k);
            let text = format!("{name} {}", time.unwrap_or_default());
            // What belongs to a ghost stays in one row.
            if w.ui.available_size_before_wrap().x < ghost_width(w.ui, &text).min(row) {
                w.ui.end_row();
                w.ui.set_row_height(w.ui.spacing().interact_size.y);
            }
            let on = self.playback.is_on(k);
            let wide = crate::phone::at_least(w.ui, SWITCH);
            let size = egui::vec2(wide, w.ui.spacing().interact_size.y);
            let (place, _) = w.ui.allocate_exact_size(size, egui::Sense::hover());
            w.switch((box_id(k), place), on, &format!("Show {name}"), |on| {
                GhostsSet {
                    shown: on.into(),
                    ..GhostsSet::of(k)
                }
            });
            swatch(w.ui, self.playback.color(k));
            let choice = Choice {
                text: &text,
                chosen: now == Some(k),
                disabled: None,
                hover: Some(if on {
                    "Follow this ghost: the camera, the clock and the details are about it. The clock runs for all of them. In the game you race against these recorded drives, and win a medal if you beat its ghost."
                } else {
                    "Show this ghost and follow it"
                }),
            };
            w.choice(choice, || GhostsFollow::of(k));
            w.ui.add_space(6.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use tmds_core::ghosts::SplitPoint;

    use super::*;

    /// A split is in the ghost's own time, the rest of the line in the timeline's.
    #[test]
    fn the_timeline_says_whose_time_it_means() {
        let split = Split {
            point: SplitPoint::Finish,
            time_raw: 60 * TICK as u32,
        };
        assert_eq!(said_at(Some(&split), 90.0, false), "Finish: 0:00.99");
        assert_eq!(said_at(None, 60.0, false), "0:00.99");
        assert_eq!(
            said_at(Some(&split), 90.0, true),
            "Finish: 0:00.99 of this ghost's own time"
        );
        assert_eq!(said_at(None, -60.0, true), "-0:00.99 on the timeline");
    }
}
