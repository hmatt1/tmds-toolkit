//! What can be chosen for the driven lines, beside the picture: none, lines or trails, how thick, and the colours; everything else under **More**. It reads
//! the session's state and sends `lines.set`, and does nothing else. Whose line it changes and whether **More** is open is this window's.

#![forbid(clippy::disallowed_methods)]

use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId};
use tmds_session::{
    Change, Fixed, GhostKey, Ghosts, Gradient, LineBy, LineColour, LineLook, LinePart, LineRange,
    LinesSet, NEXT_S, OPACITIES, PRESETS, Rgb, STOPS, Studio, TRAIL_S, Through, Which, Whose,
    WidthIn,
};

use super::super::TracksView;
use super::{Before, LinesScale};
use crate::widgets::{Choice, Scale, Widgets};

/// A button with ready-made colours: two beside each other in the panel, and three on a phone.
const PRESET: egui::Vec2 = egui::vec2(116.0, 34.0);
/// The scale: its size, how much higher it is with a name, and how high its colours are.
const LEGEND: egui::Vec2 = egui::vec2(210.0, 32.0);
const NAME: f32 = 15.0;
const BAR: f32 = 9.0;

/// What the colours of a line say.
fn meaning_of(by: LineBy) -> &'static str {
    match by {
        LineBy::Speed => "The colour shows how fast the car was at each place",
        LineBy::Acceleration => "The colour shows where the car got faster and where it lost speed",
        LineBy::Slide => "The colour shows where the car slid, and how much",
        LineBy::Height => "The colour shows how high the car was at each place",
    }
}

/// What a value is called.
fn name_of(by: LineBy) -> &'static str {
    match by {
        LineBy::Speed => "Speed",
        LineBy::Acceleration => "Speed-up",
        LineBy::Slide => "Slide",
        LineBy::Height => "Height",
    }
}

fn hover_of(by: LineBy) -> &'static str {
    match by {
        LineBy::Speed => "How fast the car is, as the speedometer shows it",
        LineBy::Acceleration => {
            "How quickly the car gets faster. Below 0 it brakes or loses speed."
        }
        LineBy::Slide => "How far the car looks to the side of where it goes",
        LineBy::Height => "How high the car is",
    }
}

fn unit_of(by: LineBy) -> &'static str {
    match by {
        LineBy::Speed => " km/h",
        LineBy::Acceleration => " km/h per second",
        LineBy::Slide => "°",
        LineBy::Height => " m",
    }
}

/// Where a fixed range can begin and end.
fn limits_of(by: LineBy) -> (f64, f64) {
    match by {
        LineBy::Speed => (0.0, 600.0),
        LineBy::Acceleration => (-300.0, 300.0),
        LineBy::Slide => (0.0, 90.0),
        LineBy::Height => (-20.0, 200.0),
    }
}

/// A word beside something, which is only read.
fn word(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(egui::RichText::new(text).weak()).selectable(false));
}

/// The colours of a gradient, the lowest at the left.
fn paint_colours(painter: &egui::Painter, rect: egui::Rect, g: &Gradient) {
    let ramp = g.ramp();
    let mut mesh = egui::Mesh::default();
    let last = (ramp.len() - 1) as f32;
    for (i, [r, g, b]) in ramp.into_iter().enumerate() {
        let x = rect.left() + rect.width() * i as f32 / last;
        let c = Color32::from_rgb(r, g, b);
        mesh.colored_vertex(egui::pos2(x, rect.top()), c);
        mesh.colored_vertex(egui::pos2(x, rect.bottom()), c);
        if i > 0 {
            let n = 2 * i as u32;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    painter.add(mesh);
}

/// A number of the scale, without decimals that say nothing.
fn number(v: f32) -> String {
    if (v - v.round()).abs() < 0.005 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    }
}

/// A row of choices, each with what it says when it is pointed at.
fn choices<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    studio: &Studio,
    title: &str,
    now: T,
    all: &[(T, &str, &str)],
    make: impl Fn(T) -> LinesSet,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(title);
        let w = &mut Widgets::new(ui, studio);
        for (value, text, hover) in all {
            let choice = Choice {
                text,
                chosen: *value == now,
                disabled: None,
                hover: Some(hover),
            };
            w.choice(choice, || make(*value));
        }
    });
}

/// What the panel changes: the lines of all, or one.
struct Target {
    whose: Option<GhostKey>,
    look: LineLook,
    /// What it had before, of both kinds of colours.
    before: Before,
}

impl Target {
    /// A command with nothing in it yet.
    fn set(&self) -> LinesSet {
        LinesSet {
            ghosts: self.whose.map(Into::into),
            ..LinesSet::of()
        }
    }

    fn colours(&self, g: Gradient) -> LinesSet {
        LinesSet {
            colour: LineColour::By(Arc::new(g)).into(),
            ..self.set()
        }
    }
}

impl TracksView {
    /// The choices beside the picture. While lines are off there is only the switch.
    pub(in super::super) fn lines_option(&mut self, ui: &mut egui::Ui) {
        self.follow_the_choice();
        self.measure(ui.ctx());
        let on = self.playback.state().doc.lines_shown();
        let studio = self.playback.studio.clone();
        self.lines_or_trails(ui, &studio, on);
        if !on {
            self.still_shown(ui, &studio);
            return;
        }
        let list = self.playback.list();
        let whose = self.line_target();
        let look = match whose {
            Some(key) => self.playback.state().line(key),
            None => self.playback.state().doc.line(None),
        };
        let before = self.remember(whose, &look);
        let target = Target {
            whose,
            look,
            before,
        };
        ui.indent("tracks_lines", |ui| {
            if let Some(key) = whose {
                ui.strong(format!("The line of {}", self.playback.name_inside(key)));
            }
            thickness(ui, &studio, &target);
            if target.look.part == LinePart::Trail {
                length(ui, &studio, &target);
            }
            self.colours(ui, &studio, &target);
            let is_open = self.lines.is_open;
            let text = if is_open { "Less" } else { "More" };
            let hover = "Everything else that can be chosen for the lines";
            let button = egui::Button::new(text);
            if Widgets::new(ui, &studio).button_here(button, hover) {
                self.lines.is_open = !is_open;
            }
            if is_open {
                self.more(ui, &studio, &target, &list);
            }
        });
    }

    /// What all have: nothing, lines, or trails.
    fn lines_or_trails(&mut self, ui: &mut egui::Ui, studio: &Studio, on: bool) {
        let look = self.playback.state().doc.line(None);
        let before = self.remember(None, &look);
        let is_trail = look.part == LinePart::Trail;
        let shown = |part| LinesSet {
            shown: true.into(),
            part,
            ..LinesSet::of()
        };
        ui.horizontal_wrapped(|ui| {
            ui.label("Driven lines");
            let w = &mut Widgets::new(ui, studio);
            let mut choice = |text, chosen, hover, set: LinesSet| {
                let choice = Choice {
                    text,
                    chosen,
                    disabled: None,
                    hover: Some(hover),
                };
                w.choice(choice, || set.clone());
            };
            let off = LinesSet {
                shown: false.into(),
                ..LinesSet::of()
            };
            choice("Off", !on, "Nothing shows where the cars drive", off);
            let part = if is_trail {
                before.part.into()
            } else {
                Change::Keep
            };
            let hover = "The way each ghost takes, from the start to the end";
            choice("Lines", on && !is_trail, hover, shown(part));
            let hover = "A ribbon behind each car that thins and fades out. Your own car has one, too, when you drive.";
            choice("Trails", on && is_trail, hover, shown(LinePart::Trail.into()));
        });
    }

    /// While lines are off, those that are shown all the same: a program can switch on the line of one ghost alone.
    fn still_shown(&self, ui: &mut egui::Ui, studio: &Studio) {
        let some: Vec<GhostKey> = {
            let s = self.playback.state();
            let shown = s.race.iter().flat_map(|r| r.shown(&s.doc));
            let own = shown.filter(|(k, _)| s.line(*k).shown == Some(true));
            own.map(|(k, _)| k).collect()
        };
        let (text, button) = match some.len() {
            0 => return,
            1 => ("1 line is still shown.".to_owned(), "Hide it"),
            n => (format!("{n} lines are still shown."), "Hide them"),
        };
        ui.horizontal_wrapped(|ui| {
            word(ui, &text);
            let hover = "A line can be switched on for one ghost alone";
            Widgets::new(ui, studio).button(egui::Button::new(button), hover, || LinesSet {
                ghosts: Some(Ghosts(
                    some.iter().map(|k| Which::One((*k).into())).collect(),
                )),
                shown: Change::Reset,
                ..LinesSet::of()
            });
        });
    }

    /// Keeps the colours and the part that a line has now, and tells which ones of the other kind it had last. A ghost that never had any goes with all.
    fn remember(&mut self, whose: Option<GhostKey>, look: &LineLook) -> Before {
        let source = self.playback.state().race.as_ref().map(|r| r.source);
        let id = whose.and_then(|k| source.map(|s| Whose::of(s, k)));
        let of_all = self.lines.before.get(&None).cloned().unwrap_or_default();
        let b = self.lines.before.entry(id).or_insert(of_all);
        match &look.colour {
            LineColour::By(g) => b.gradient = Some(Arc::clone(g)),
            LineColour::One(c) => b.one = Some(*c),
            LineColour::Own => b.one = None,
        }
        if look.part != LinePart::Trail {
            b.part = look.part;
        }
        b.clone()
    }

    /// How many pixels a point has, for widths on the screen. Another number needs another picture.
    fn measure(&self, ctx: &egui::Context) {
        let pixels = ctx.pixels_per_point() * self.screen.fewer.share();
        if self.lines.pixels.replace(pixels) != pixels {
            ctx.request_repaint();
        }
    }

    /// One colour, or colours by a value.
    fn colours(&self, ui: &mut egui::Ui, studio: &Studio, t: &Target) {
        let gradient = t.look.gradient();
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, studio);
            let hover = match (t.before.one, t.whose) {
                (Some(_), None) => "All lines have the colour you chose",
                (Some(_), Some(_)) => "The line has the colour you chose",
                (None, None) => "Each ghost has a colour of its own, the one of its name",
                (None, Some(_)) => "The line has the colour of the ghost's name",
            };
            let one = Choice {
                text: "One colour",
                chosen: gradient.is_none(),
                disabled: None,
                hover: Some(hover),
            };
            w.choice(one, || LinesSet {
                colour: t.before.one.map_or(LineColour::Own, LineColour::One).into(),
                ..t.set()
            });
            // It says what it does, also when the colours stand for something else now or did last.
            let last = gradient.or(t.before.gradient.as_ref());
            let last = last.map_or_else(Gradient::default, |g| (**g).clone());
            let text = match last.by {
                LineBy::Speed => "By speed",
                LineBy::Acceleration => "By speed-up",
                LineBy::Slide => "By slide",
                LineBy::Height => "By height",
            };
            let by = Choice {
                text,
                chosen: gradient.is_some(),
                disabled: None,
                hover: Some(meaning_of(last.by)),
            };
            w.choice(by, || t.colours(last.clone()));
        });
        let Some(g) = gradient else { return };
        ui.horizontal_wrapped(|ui| {
            for p in &PRESETS {
                let with = Gradient {
                    stops: p.stops(),
                    ..(**g).clone()
                };
                let hover = if p.for_all_eyes {
                    "Also for people who see red and green alike"
                } else {
                    "Red is the highest"
                };
                // The name is in the lower half; the colours are painted above it.
                let name = egui::RichText::new(format!("\n{}", p.name)).size(11.0);
                let button = egui::Button::selectable(g.stops == with.stops, name).min_size(PRESET);
                let make = || t.colours(with.clone());
                let at = Widgets::new(ui, studio).button(button, hover, make);
                let bar = egui::Rect::from_min_size(
                    at.min + egui::vec2(8.0, 6.0),
                    egui::vec2(at.width() - 16.0, BAR),
                );
                paint_colours(ui.painter(), bar, &with);
            }
        });
        ui.horizontal_wrapped(|ui| {
            word(ui, "Low");
            for i in 0..g.stops.len() {
                let hover = "Click to choose another colour";
                Widgets::new(ui, studio).colour(hover, g.stops[i].colour.0, |c| {
                    let mut g = (**g).clone();
                    g.stops[i].colour = Rgb(c);
                    t.colours(g)
                });
            }
            word(ui, "High");
        });
        if let Some(scale) = self.lines_scale() {
            let (rect, _) = ui.allocate_exact_size(size_of(&scale), egui::Sense::hover());
            self.lines_legend(ui, rect, true);
        }
    }

    /// The scale of the colours, at the upper right of `place`: of what is being changed in the panel. If it does not hold for all lines that
    /// are drawn, it says whose it is. For the panel, and for any other place where it is wanted, as over the picture. Nothing if it is
    /// hidden or there is none. `named`: over a picture without names it says nobody's either.
    pub(in super::super) fn lines_legend(&self, ui: &egui::Ui, place: egui::Rect, named: bool) {
        self.measure(ui.ctx());
        let Some(mut scale) = self.lines_scale() else {
            return;
        };
        scale.whose = scale.whose.filter(|_| named);
        let size = size_of(&scale).min(place.size());
        let rect = egui::Rect::from_min_size(egui::pos2(place.right() - size.x, place.top()), size);
        let whose = scale.whose.map(|k| self.playback.name_inside(k));
        paint_legend(ui, rect, &scale, whose);
    }

    fn more(&mut self, ui: &mut egui::Ui, studio: &Studio, t: &Target, list: &[GhostKey]) {
        self.whose_line(ui, studio, t, list);
        let strength = Scale {
            limits: (OPACITIES.0 * 100.0, OPACITIES.1 * 100.0),
            logarithmic: false,
            decimals: 0,
            unit: " %",
        };
        let hover = "Less than 100 % lets what is behind the line shine through";
        let now = (f64::from(t.look.opacity) * 100.0).round();
        Widgets::new(ui, studio).slider(("Strength", hover), now, &strength, |v| LinesSet {
            opacity: (v / 100.0).into(),
            ..t.set()
        });
        // As it is drawn while nobody has chosen.
        let usual = if self.on_top {
            Through::Faint
        } else {
            Through::Hidden
        };
        let through = [
            (
                Through::Hidden,
                "Hidden",
                "Hills, blocks and cars cover the line",
            ),
            (Through::Faint, "Faint", "You can still see a little of it"),
            (Through::Full, "Full", "The line covers everything"),
        ];
        let now = t.look.through.unwrap_or(usual);
        choices(ui, studio, "Behind things", now, &through, |v| LinesSet {
            through: v.into(),
            ..t.set()
        });
        let parts = [
            (LinePart::Whole, "All", "From the start to the end"),
            (LinePart::Driven, "So far", "It grows behind the car"),
            (LinePart::Next, "Ahead", "It runs ahead of the car"),
            (
                LinePart::Trail,
                "Trail",
                "Only the last seconds behind the car",
            ),
        ];
        choices(ui, studio, "Show", t.look.part, &parts, |v| LinesSet {
            part: v.into(),
            ..t.set()
        });
        if t.look.part == LinePart::Next {
            let seconds = Scale {
                limits: NEXT_S,
                logarithmic: true,
                decimals: 1,
                unit: " s",
            };
            let hover = "How far ahead of the car the line is shown";
            Widgets::new(ui, studio).slider(("Seconds", hover), t.look.next_s, &seconds, |v| {
                LinesSet {
                    next_s: v.into(),
                    ..t.set()
                }
            });
        }
        let kinds = [
            (WidthIn::Screen, "Line", "As thick far away as close by"),
            (
                WidthIn::World,
                "Ribbon on the road",
                "It lies on the track, and is thinner far away. A car is about 2 m wide.",
            ),
        ];
        choices(ui, studio, "Kind", t.look.width.of, &kinds, |v| LinesSet {
            width_in: v.into(),
            ..t.set()
        });
        match t.look.gradient() {
            Some(g) => self.more_colours(ui, studio, t, g),
            None => self.one_colour(ui, studio, t),
        }
    }

    /// Whose line is changed, and whether one ghost goes with the others.
    fn whose_line(&mut self, ui: &mut egui::Ui, studio: &Studio, t: &Target, list: &[GhostKey]) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Change");
            // Of many, the one that is changed and the one that is followed; every other one from the list.
            let followed = self.playback.focus().map(|f| f.0);
            let is_long = list.len() > super::super::ghost_list::FEW;
            let near = |k: &&GhostKey| !is_long || Some(**k) == t.whose || Some(**k) == followed;
            let names = list.iter().filter(near);
            let names = names.map(|k| (Some(*k), self.playback.name(*k)));
            let all = std::iter::once((None, "All".to_owned())).chain(names);
            for (key, name) in all {
                let button = egui::Button::selectable(t.whose == key, name);
                let hover = "Whose line you change here";
                if Widgets::new(ui, studio).button_here(button, hover) {
                    self.lines.whose = key;
                }
            }
        });
        let Some(key) = t.whose else { return };
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, studio);
            let shown = t.look.shown.unwrap_or(true);
            // Lines are on, so one that is shown goes with all others, also when they are switched off.
            w.checkbox(shown, "Show this line".to_owned(), |on| LinesSet {
                shown: if on { Change::Reset } else { false.into() },
                ..t.set()
            });
            let s = self.playback.state();
            let whose = s.race.as_ref();
            let whose = whose.map(|r| tmds_session::Whose::of(r.source, key));
            w.enabled = whose.is_some_and(|w| s.doc.has_own_line(w));
            let hover = "Forgets what was chosen for this ghost alone";
            w.button(egui::Button::new("Same as all"), hover, || LinesSet {
                as_all_others: true.into(),
                ..t.set()
            });
        });
    }

    fn one_colour(&self, ui: &mut egui::Ui, studio: &Studio, t: &Target) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Colour");
            let chosen = match &t.look.colour {
                LineColour::One(c) => Some(c.0),
                _ => None,
            };
            let followed = self.playback.focus().map(|f| f.0);
            let own = t
                .whose
                .or(followed)
                .map_or([255; 3], |k| self.playback.color(k));
            let hover = "Click to choose a colour";
            Widgets::new(ui, studio).colour(hover, chosen.unwrap_or(own), |c| LinesSet {
                colour: LineColour::One(Rgb(c)).into(),
                ..t.set()
            });
            if chosen.is_none() {
                word(ui, "Each ghost has its own.");
                return;
            }
            let (text, hover) = match t.whose {
                None => (
                    "Each its own",
                    "Each ghost gets the colour of its name again",
                ),
                Some(_) => (
                    "Its own",
                    "The line gets the colour of the ghost's name again",
                ),
            };
            Widgets::new(ui, studio).button(egui::Button::new(text), hover, || LinesSet {
                colour: LineColour::Own.into(),
                ..t.set()
            });
        });
    }

    /// Everything about colours by a value: which one, where the colours are, and what range they are spread over.
    fn more_colours(&self, ui: &mut egui::Ui, studio: &Studio, t: &Target, g: &Arc<Gradient>) {
        let all = LineBy::ALL.map(|by| (by, name_of(by), hover_of(by)));
        choices(ui, studio, "Colour by", g.by, &all, |by| {
            // Numbers of a fixed range would mean something else.
            let range = match g.range {
                LineRange::Fixed(_) if by != g.by => LineRange::Shown,
                r => r,
            };
            t.colours(Gradient {
                by,
                range,
                ..(**g).clone()
            })
        });
        let now = {
            let s = self.playback.state();
            let key = t.whose.or(s.focus().map(|f| f.0));
            let spreads = &mut self.lines.drawn.borrow_mut().spreads;
            key.map_or([0.0, 100.0], |k| s.line_range(k, g, spreads))
        };
        let fixed = Fixed {
            min: (now[0] * 100.0).round() as i32,
            max: (now[1] * 100.0).round() as i32,
        };
        let is_fixed = matches!(g.range, LineRange::Fixed(_));
        let ranges = [
            (
                LineRange::Shown,
                "All ghosts",
                "Equal colours are equal values, whoever drives. The very lowest and highest values share the end colours.",
            ),
            (
                LineRange::Ghost,
                "Each one",
                "Every ghost uses all the colours. The same colour can be another value for another ghost.",
            ),
            (
                if is_fixed {
                    g.range
                } else {
                    LineRange::Fixed(fixed)
                },
                "My own",
                "Choose what the first and the last colour stand for",
            ),
        ];
        let with = |range| {
            t.colours(Gradient {
                range,
                ..(**g).clone()
            })
        };
        choices(ui, studio, "Numbers from", g.range, &ranges, with);
        if let LineRange::Fixed(f) = g.range {
            let scale = Scale {
                limits: limits_of(g.by),
                logarithmic: false,
                decimals: 0,
                unit: unit_of(g.by),
            };
            // The two never meet: a range has to have a length.
            const APART: i32 = 100;
            let at = |v: f64| (v * 100.0).round() as i32;
            let hover = "Everything below has the first colour";
            let min = f64::from(f.min) / 100.0;
            Widgets::new(ui, studio).slider(("Lowest", hover), min, &scale, |v| {
                let min = at(v);
                with(LineRange::Fixed(Fixed {
                    min,
                    max: f.max.max(min + APART),
                }))
            });
            let hover = "Everything above has the last colour";
            let max = f64::from(f.max) / 100.0;
            Widgets::new(ui, studio).slider(("Highest", hover), max, &scale, |v| {
                let max = at(v);
                with(LineRange::Fixed(Fixed {
                    min: f.min.min(max - APART),
                    max,
                }))
            });
        }
        self.places(ui, studio, t, g, now);
        let legend = self.playback.state().doc.legend_shown();
        let w = &mut Widgets::new(ui, studio);
        w.checkbox(legend, "Show the scale".to_owned(), |on| LinesSet {
            legend: on.into(),
            ..LinesSet::of()
        });
    }

    /// The colours between the first and the last: where they are, more of them, or fewer.
    fn places(
        &self,
        ui: &mut egui::Ui,
        studio: &Studio,
        t: &Target,
        g: &Gradient,
        range: [f32; 2],
    ) {
        let [low, high] = range.map(f64::from);
        let scale = Scale {
            limits: (low, high),
            logarithmic: false,
            decimals: 0,
            unit: unit_of(g.by),
        };
        let last = g.stops.len() - 1;
        for i in 1..last {
            // Its place is kept in thousandths of the scale, which nobody has chosen to the last decimal.
            let now = (low + (high - low) * f64::from(g.stops[i].at) / 1000.0).round();
            let name = format!("Colour {}", i + 1);
            let hover = "Where this colour is on the scale";
            Widgets::new(ui, studio).slider((&name, hover), now, &scale, |v| {
                let mut g = g.clone();
                // It stays between its neighbours.
                let at = ((v - low) / (high - low).max(1.0e-6) * 1000.0).round() as u16;
                g.stops[i].at = at.clamp(g.stops[i - 1].at, g.stops[i + 1].at);
                t.colours(g)
            });
        }
        ui.horizontal_wrapped(|ui| {
            let (least, most) = STOPS;
            let w = &mut Widgets::new(ui, studio);
            w.enabled = g.stops.len() < most;
            w.button(
                egui::Button::new("Add a colour"),
                "Before the last one",
                || {
                    let mut g = g.clone();
                    let (a, b) = (g.stops[last - 1].at, g.stops[last].at);
                    let at = a.midpoint(b);
                    let colour = g.colour_at(f32::from(at) / 1000.0);
                    g.stops.insert(last, tmds_session::Stop { at, colour });
                    t.colours(g)
                },
            );
            w.enabled = g.stops.len() > least;
            w.button(
                egui::Button::new("Take one away"),
                "The one before the last",
                || {
                    let mut g = g.clone();
                    g.stops.remove(last - 1);
                    t.colours(g)
                },
            );
        });
    }
}

fn thickness(ui: &mut egui::Ui, studio: &Studio, t: &Target) {
    let of = t.look.width.of;
    let scale = Scale {
        limits: of.limits(),
        logarithmic: true,
        decimals: if of == WidthIn::Screen { 1 } else { 2 },
        unit: match of {
            WidthIn::Screen => " pt",
            WidthIn::World => " m",
        },
    };
    let hover = "From a hair line to a broad ribbon";
    Widgets::new(ui, studio).slider(("Thickness", hover), t.look.width.value(), &scale, |v| {
        LinesSet {
            width: v.into(),
            ..t.set()
        }
    });
}

fn length(ui: &mut egui::Ui, studio: &Studio, t: &Target) {
    let seconds = Scale {
        limits: TRAIL_S,
        logarithmic: true,
        decimals: 1,
        unit: " s",
    };
    let hover = "How long ago the car was where its trail ends";
    Widgets::new(ui, studio).slider(("Length", hover), t.look.trail_s, &seconds, |v| LinesSet {
        trail_s: v.into(),
        ..t.set()
    });
}

/// How much room a scale takes.
fn size_of(scale: &LinesScale) -> egui::Vec2 {
    let name = if scale.whose.is_some() { NAME } else { 0.0 };
    LEGEND + egui::vec2(0.0, name)
}

fn paint_legend(ui: &egui::Ui, rect: egui::Rect, scale: &LinesScale, whose: Option<String>) {
    let legend = &scale.legend;
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, 4.0, Color32::from_black_alpha(170));
    let mut inside = rect.shrink2(egui::vec2(8.0, 5.0));
    if let Some(name) = whose {
        let mut job = egui::text::LayoutJob::simple_singleline(
            format!("The line of {name}"),
            FontId::proportional(11.5),
            Color32::WHITE,
        );
        // A ghost can have a long name.
        job.wrap = egui::text::TextWrapping::truncate_at_width(inside.width());
        let text = p.layout_job(job);
        p.galley(inside.min - egui::vec2(0.0, 2.0), text, Color32::WHITE);
        inside.min.y += NAME;
    }
    let bar = egui::Rect::from_min_size(inside.min, egui::vec2(inside.width(), BAR));
    paint_colours(&p, bar, &legend.gradient);
    // What is beyond the ends has their colours.
    let [low, high] = legend.range.map(number);
    let (low, high) = (format!("\u{2264} {low}"), format!("\u{2265} {high}"));
    let font = FontId::proportional(11.5);
    let below = inside.bottom();
    let by = legend.gradient.by;
    let unit = unit_of(by).trim_start();
    let middle = format!("{}, {unit}", name_of(by));
    for (x, anchor, text) in [
        (inside.left(), Align2::LEFT_BOTTOM, low),
        (inside.center().x, Align2::CENTER_BOTTOM, middle),
        (inside.right(), Align2::RIGHT_BOTTOM, high),
    ] {
        p.text(
            egui::pos2(x, below),
            anchor,
            text,
            font.clone(),
            Color32::WHITE,
        );
    }
}
