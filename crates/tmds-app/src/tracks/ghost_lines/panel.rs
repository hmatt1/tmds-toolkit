//! What can be chosen for the driven lines, beside the picture: a switch, how thick, and the colours; everything else under **More**. It reads
//! the session's state and sends `lines.set`, and does nothing else. Whose line it changes and whether **More** is open is this window's.

#![forbid(clippy::disallowed_methods)]

use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId};
use tmds_session::{
    Change, Fixed, GhostKey, Gradient, Legend, LineBy, LineColour, LineLook, LinePart, LineRange,
    LinesSet, NEXT_S, OPACITIES, PRESETS, Rgb, STOPS, Studio, Through, WidthIn,
};

use super::super::TracksView;
use super::super::ghost_ui::color;
use super::controls::{Scale, colour, slider};
use crate::widgets::{Choice, Widgets};

/// A button with ready-made colours: two beside each other in the panel, and three on a phone.
const PRESET: egui::Vec2 = egui::vec2(116.0, 34.0);
/// The scale: its size, and how high its colours are.
const LEGEND: egui::Vec2 = egui::vec2(210.0, 32.0);
const BAR: f32 = 9.0;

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
        let text = "Driven lines".to_owned();
        let studio = self.playback.studio.clone();
        Widgets::new(ui, &studio).checkbox(on, text, |on| LinesSet {
            shown: on.into(),
            ..LinesSet::of()
        });
        if !on {
            return;
        }
        // A ghost that has gone meanwhile.
        let list = self.playback.list();
        let whose = self.lines.whose.filter(|k| list.contains(k));
        let look = match whose {
            Some(key) => self.playback.state().line(key),
            None => self.playback.state().doc.line(None),
        };
        let target = Target { whose, look };
        ui.indent("tracks_lines", |ui| {
            if let Some(key) = whose {
                ui.strong(format!("The line of {}", self.playback.name_inside(key)));
            }
            thickness(ui, &studio, &target);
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

    /// How many pixels a point has, for widths on the screen. Another number needs another picture.
    fn measure(&self, ctx: &egui::Context) {
        let pixels = ctx.pixels_per_point();
        if self.lines.pixels.replace(pixels) != pixels {
            ctx.request_repaint();
        }
    }

    /// One colour, or colours by a value.
    fn colours(&self, ui: &mut egui::Ui, studio: &Studio, t: &Target) {
        let gradient = t.look.gradient();
        ui.horizontal_wrapped(|ui| {
            let w = &mut Widgets::new(ui, studio);
            let one = Choice {
                text: "One colour",
                chosen: gradient.is_none(),
                disabled: None,
                hover: Some("Each ghost has a colour of its own, the one of its name"),
            };
            w.choice(one, || LinesSet {
                colour: LineColour::Own.into(),
                ..t.set()
            });
            // It says what it does, also when the colours stand for something else now.
            let by = gradient.map_or(LineBy::Speed, |g| g.by);
            let text = match by {
                LineBy::Speed => "By speed",
                LineBy::Acceleration => "By speed-up",
                LineBy::Slide => "By slide",
                LineBy::Height => "By height",
            };
            let by = Choice {
                text,
                chosen: gradient.is_some(),
                disabled: None,
                hover: Some("The colour shows how fast the car was at each place"),
            };
            let now = gradient.map_or_else(Gradient::default, |g| (**g).clone());
            w.choice(by, || t.colours(now.clone()));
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
                colour(ui, studio, hover, g.stops[i].colour.0, |c| {
                    let mut g = (**g).clone();
                    g.stops[i].colour = Rgb(c);
                    t.colours(g)
                });
            }
            word(ui, "High");
        });
        if self.playback.state().doc.legend_shown() {
            let (rect, _) = ui.allocate_exact_size(LEGEND, egui::Sense::hover());
            self.lines_legend(ui, rect);
        }
    }

    /// The scale of the colours, at the upper right of `place`: of the line that is being changed in the panel, or else of the followed
    /// ghost. For the panel, and for any other place where it is wanted, as over the picture. Nothing if it is hidden or there is none.
    pub(in super::super) fn lines_legend(&self, ui: &egui::Ui, place: egui::Rect) {
        self.measure(ui.ctx());
        let s = self.playback.state();
        let key = self.lines.whose.or(s.focus().map(|f| f.0));
        let Some(key) = key.filter(|_| self.lines.on && s.doc.legend_shown()) else {
            return;
        };
        let legend = s.legend(key, &mut self.lines.drawn.borrow_mut().spreads);
        let Some(legend) = legend else { return };
        let size = LEGEND.min(place.size());
        let rect = egui::Rect::from_min_size(egui::pos2(place.right() - size.x, place.top()), size);
        paint_legend(ui, rect, &legend);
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
        slider(ui, studio, ("Strength", hover), now, &strength, |v| {
            LinesSet {
                opacity: (v / 100.0).into(),
                ..t.set()
            }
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
            slider(
                ui,
                studio,
                ("Seconds", hover),
                t.look.next_s,
                &seconds,
                |v| LinesSet {
                    next_s: v.into(),
                    ..t.set()
                },
            );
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
            let names = list.iter().map(|k| (Some(*k), self.playback.name(*k)));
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
            w.checkbox(shown, "Show this line".to_owned(), |on| LinesSet {
                shown: on.into(),
                ..t.set()
            });
            let s = self.playback.state();
            let whose = s.race.as_ref();
            let whose = whose.map(|r| tmds_session::Whose::of(r.source, key));
            w.enabled = whose.is_some_and(|w| s.doc.has_own_line(w));
            let hover = "Forgets what was chosen for this ghost alone";
            w.button(egui::Button::new("Same as all"), hover, || LinesSet {
                shown: Change::Reset,
                width: Change::Reset,
                width_in: Change::Reset,
                opacity: Change::Reset,
                through: Change::Reset,
                part: Change::Reset,
                next_s: Change::Reset,
                colour: Change::Reset,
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
            let own = t.whose.or(followed).map_or([255; 3], color);
            let hover = "Click to choose a colour";
            colour(ui, studio, hover, chosen.unwrap_or(own), |c| LinesSet {
                colour: LineColour::One(Rgb(c)).into(),
                ..t.set()
            });
            if chosen.is_none() {
                word(ui, "Each ghost has its own.");
            }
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
            slider(ui, studio, ("Lowest", hover), min, &scale, |v| {
                let min = at(v);
                with(LineRange::Fixed(Fixed {
                    min,
                    max: f.max.max(min + APART),
                }))
            });
            let hover = "Everything above has the last colour";
            let max = f64::from(f.max) / 100.0;
            slider(ui, studio, ("Highest", hover), max, &scale, |v| {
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
            let now = low + (high - low) * f64::from(g.stops[i].at) / 1000.0;
            let name = format!("Colour {}", i + 1);
            let hover = "Where this colour is on the scale";
            slider(ui, studio, (&name, hover), now, &scale, |v| {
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
    slider(
        ui,
        studio,
        ("Thickness", hover),
        t.look.width.value(),
        &scale,
        |v| LinesSet {
            width: v.into(),
            ..t.set()
        },
    );
}

fn paint_legend(ui: &egui::Ui, rect: egui::Rect, legend: &Legend) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, 4.0, Color32::from_black_alpha(170));
    let inside = rect.shrink2(egui::vec2(8.0, 5.0));
    let bar = egui::Rect::from_min_size(inside.min, egui::vec2(inside.width(), BAR));
    paint_colours(&p, bar, &legend.gradient);
    let [low, high] = legend.range.map(number);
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
