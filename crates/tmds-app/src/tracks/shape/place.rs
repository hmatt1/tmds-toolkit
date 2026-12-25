//! The picture of the block editor: the block between plain roads, its points to pull, the ends that stay, and the ways of the trial cars.

#![forbid(clippy::disallowed_methods)]

use eframe::egui::{self, Color32};
use tmds_core::blocks::lift::HIGHEST;
use tmds_render::{Camera, LineOverlay};
use tmds_sim::trial::{HARD, Moment, Trial, Verdict};

use super::super::camera::keep_above_ground;
use super::super::held_lines::{LineDraw, LineId};
use super::super::over::project;
use super::super::picture::Frame;
use super::{Act, Held, SMALL_STEP, STEP, Tool, TracksView, Work, words};
use crate::model_view::camera::{Orbit, Pointer, focus_ring};
use crate::widgets::{Over, Widgets, before_the_picture};

/// The net over the block, and what shows through everything. No ghost's line has such a number, nor one of the builder's.
const NET: LineId = LineId(u64::MAX - 10);
const WAYS: LineId = LineId(u64::MAX - 11);

/// The trial cars' colours, from the slowest one on. On their sentences as well.
pub const CARS: [Color32; 3] = [
    Color32::from_rgb(120, 200, 255),
    Color32::from_rgb(255, 214, 92),
    Color32::from_rgb(255, 140, 210),
];
const HIT: [u8; 4] = [255, 60, 50, 255];
const END: [u8; 4] = [90, 255, 130, 255];
const POINT: Color32 = Color32::from_rgb(255, 255, 255);
const CHOSEN: Color32 = Color32::from_rgb(255, 170, 40);
/// A point is hit from so many points of the window away: with the mouse, and with a finger.
const NEAR: [f32; 2] = [13.0, 26.0];
/// How near and how far the camera goes.
const DISTANCE: (f32, f32) = (14.0, 400.0);
/// How high the buttons for a finger are.
const BUTTON: f32 = 48.0;

/// What the lines were drawn for.
#[derive(Clone, Copy, PartialEq)]
pub struct Drawn {
    speed: usize,
}

impl Work {
    /// From behind and beside: a hill is seen from its side, and the road goes away from whoever looks.
    fn show_all(&mut self, view: egui::Vec2) {
        let Some(Ok(stand)) = &self.stand else { return };
        self.turned = None;
        self.orbit = Orbit {
            yaw: 0.85,
            pitch: 0.42,
            // In a small picture the block fills it: its points are to be hit there.
            distance: if view.min_elem() < 420.0 { 47.0 } else { 62.0 }
                / (view.x / view.y).clamp(0.75, 1.0),
            radius: 40.0,
            target: stand.middle(),
            ..Orbit::default()
        };
    }

    /// Turns, moves and zooms. Whether anything did.
    fn look(&mut self, ui: &egui::Ui, over: &Over, rect: egui::Rect) -> bool {
        let size = rect.width().min(rect.height());
        let before = self.orbit;
        let keys = self.orbit.apply_keys(ui, &over.response);
        self.drove &= crate::keys::is_any_down(ui.ctx());
        if self.drove {
            self.orbit = before;
        }
        let o = &mut self.orbit;
        let is_pulled = self.pull.is_some() || self.brush.is_some();
        if over.turn != egui::Vec2::ZERO && !is_pulled {
            let p = Pointer {
                drag: over.turn,
                turning: true,
                ..Pointer::default()
            };
            o.apply(&p, 0.5, size);
            self.turned = None;
        }
        if over.pan != egui::Vec2::ZERO && !is_pulled {
            o.pan(over.pan.x, over.pan.y, size);
        }
        if over.zoom != 0.0 {
            o.zoom(over.zoom);
            o.distance = o.distance.clamp(DISTANCE.0, DISTANCE.1);
        }
        let any = [over.turn, over.pan].iter().any(|v| *v != egui::Vec2::ZERO);
        let any = any && !is_pulled || over.zoom != 0.0;
        if any || keys.turned || keys.zoomed {
            keep_above_ground(o);
            return true;
        }
        false
    }

    /// The point that somebody means, and never one that stays where it is unless there is no other.
    fn point_at(&self, rect: egui::Rect, c: &Camera, p: egui::Pos2, near: f32) -> Option<usize> {
        let (Some(Ok(stand)), Some(ends)) = (&self.stand, &self.ends) else {
            return None;
        };
        let all = stand.points(&self.block).into_iter().enumerate();
        let away = all.filter_map(|(n, at)| {
            let away = project(rect, c, at)?.distance(p);
            (away < near).then_some((ends.has(n), away, n))
        });
        let nearest = away.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        nearest.map(|(_, _, n)| n)
    }

    /// How many points of the window one metre up is at a point of the block. From above it can't be seen, and then it is as from the side.
    fn metre(&self, rect: egui::Rect, c: &Camera, point: usize) -> f32 {
        let Some(Ok(stand)) = &self.stand else {
            return 10.0;
        };
        let at = stand.points(&self.block)[point];
        let away = (0..3).map(|k| (at[k] - c.eye[k]).powi(2)).sum::<f32>();
        let whole = rect.height() * 0.5 / (c.fov_y * 0.5).tan() / away.sqrt().max(1.0);
        let up = stand.up();
        let top = std::array::from_fn(|k| at[k] + up[k]);
        let seen = project(rect, c, at).zip(project(rect, c, top));
        let seen = seen.map_or(0.0, |(a, b)| a.y - b.y);
        seen.max(whole * 0.4)
    }

    fn net(&self, speed: usize) -> [LineOverlay; 2] {
        let mut out = [LineOverlay::new(), LineOverlay::new()];
        let (Some(Ok(stand)), Some(ends)) = (&self.stand, &self.ends) else {
            return out;
        };
        let up = stand.up();
        let above =
            |p: [f32; 3], by: f32| -> [f32; 3] { std::array::from_fn(|k| p[k] + by * up[k]) };
        let points = stand.points(&self.block);
        let [net, through] = &mut out;
        for (a, b, is_end) in stand.net(ends) {
            let (a, b) = (points[a], points[b]);
            if is_end {
                for by in [0.10, 0.16, 0.22, 0.28] {
                    through.push(above(a, by), above(b, by), END);
                }
            } else {
                net.push(above(a, 0.07), above(b, 0.07), [255, 255, 255, 110]);
            }
        }
        let Some(Ok(tried)) = &self.tried else {
            return out;
        };
        for (n, (_, trial)) in tried.cars.iter().enumerate() {
            // All three drive in the middle of the road. They are drawn beside each other, or only the last one would be seen.
            let aside = (n as f32 - 1.0) * 0.5;
            let beside = |m: &Moment| {
                let mut p = stand.on_its_way(m);
                p[0] += aside;
                p
            };
            let [r, g, b, _] = CARS[n % 3].to_array();
            let alpha = if n == speed { 255 } else { 150 };
            let thick: &[f32] = if n == speed {
                &[0.0, 0.05, 0.1, 0.15]
            } else {
                &[0.0, 0.05]
            };
            for (i, pair) in trial.way.windows(2).enumerate() {
                // Dashed where it flies.
                if pair[1].is_in_the_air && i / 3 % 2 == 1 {
                    continue;
                }
                let [from, to] = [0, 1].map(|k| beside(&pair[k]));
                for by in thick {
                    out[1].push(above(from, *by), above(to, *by), [r, g, b, alpha]);
                }
            }
            for hit in trial.hits.iter().filter(|h| h.speed >= HARD) {
                let at = beside(&Moment {
                    at: hit.at,
                    is_in_the_air: false,
                });
                for (x, z) in [(1.0, 1.0), (1.0, -1.0)] {
                    for by in [0.0, 0.06, 0.12] {
                        let p = |s: f32| [at[0] + s * x * 0.9, at[1] + by, at[2] + s * z * 0.9];
                        out[1].push(p(-1.0), p(1.0), HIT);
                    }
                }
            }
        }
        out
    }
}

impl TracksView {
    /// The picture, and what somebody does in it.
    pub(super) fn shaping_place(&mut self, ui: &mut egui::Ui, acts: Vec<Act>) {
        let size = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let studio = self.playback.studio.clone();
        let id = egui::Id::unique("shaper_place");
        let over = Widgets::new(ui, &studio).building_place((id, rect), "The block to change");
        self.view_id = Some(id);
        self.aspect = rect.width() / rect.height();
        for act in acts {
            self.shape_act(act);
        }
        let ctx = ui.ctx();
        self.shaper.by_finger =
            over.by_touch || crate::touch::is_used(ctx) || crate::phone::is_for_fingers(ctx);
        self.read_swatches(ui.ctx());
        self.paint_fields(&over, rect);
        if let Some(w) = &mut self.shaper.work {
            self.screen.render_needed |= w.look(ui, &over, rect);
        }
        self.pull_a_point(&over, rect);
        before_the_picture(ui, &studio);
        self.follow_the_shaper();
        self.try_the_block();
        if let Some(w) = &mut self.shaper.work
            && w.shows_all
            && matches!(w.stand, Some(Ok(_)))
        {
            w.shows_all = false;
            w.show_all(rect.size());
            self.screen.render_needed = true;
        }
        self.screen.load(super::super::LOAD_BUDGET);
        if self.screen.picture.loading.is_some() && !self.screen.device_lost() {
            ui.ctx().request_repaint();
        }
        self.draw_the_block(ui, rect);
        self.tell_picture();
        let by_finger = self.shaper.by_finger;
        self.points_over(ui, rect, by_finger);
        self.shaper_buttons(ui, rect, by_finger);
        super::super::drive::tell_picture_place(ui, rect, true);
        focus_ring(ui, rect, &over.response);
    }

    /// Takes a point, pulls at it, and lets it go. All of that is one step.
    fn pull_a_point(&mut self, over: &Over, rect: egui::Rect) {
        let width = self.shaper.width();
        let studio = &self.playback.studio;
        let Some(w) = self.shaper.work.as_mut().filter(|w| w.tool == Tool::Shape) else {
            return;
        };
        let camera = w.orbit.camera_for(rect.width() / rect.height());
        let near = NEAR[usize::from(over.by_touch)];
        let at =
            |w: &Work, p: Option<egui::Pos2>| p.and_then(|p| w.point_at(rect, &camera, p, near));
        let before = (w.over, w.chosen);
        if w.pull.is_none() {
            w.over = at(w, over.pointer);
        }
        let stays = |w: &Work, n: usize| w.ends.as_ref().is_some_and(|e| e.has(n));
        if let Some(p) = over.clicked {
            let found = at(w, Some(p));
            let shut = found.filter(|n| stays(w, *n));
            w.said = shut.map(|_| words::SHUT.to_owned());
            w.chosen = found.filter(|_| shut.is_none());
        }
        match (over.held, &w.pull) {
            (Some([from, _]), None) => {
                let found = at(w, Some(from)).filter(|n| !stays(w, *n));
                // Only one that was there when the button went down, and not one that the drag has come upon.
                if let Some(point) = found.filter(|_| w.over.is_some()) {
                    studio.begin_drag();
                    w.pull = Some(Held {
                        point,
                        from: w.block.clone(),
                        to: w.block.heights[point].into(),
                        has_moved: false,
                    });
                }
            }
            (None, Some(_)) => w.pull = None,
            _ => {}
        }
        if let (Some([from, now]), Some(held)) = (over.held, &w.pull) {
            let metre = w.metre(rect, &camera, held.point);
            let step = if over.shift { SMALL_STEP } else { STEP };
            let start = i32::from(held.from.heights[held.point]);
            let by = (from.y - now.y) / metre * 100.0;
            let to = if by.abs() < step as f32 * 0.5 {
                start
            } else {
                ((start as f32 + by) / step as f32).round() as i32 * step
            };
            let to = to.clamp(w.lowest().into(), HIGHEST.into());
            if to != held.to {
                let lift = w.pulled(&held.from, held.point, to, width);
                let point = held.point;
                if let Some(lift) = lift {
                    studio.send_drag(lift);
                }
                w.chosen = Some(point);
                if let Some(held) = &mut w.pull {
                    (held.to, held.has_moved) = (to, true);
                }
            }
        }
        self.screen.render_needed |= before != (w.over, w.chosen);
    }

    fn draw_the_block(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let speed = self.shaper.speed();
        let Some(w) = &mut self.shaper.work else {
            return;
        };
        let camera = w.orbit.camera_for(rect.width() / rect.height());
        if w.drawn != Some(Drawn { speed }) {
            let [net, ways] = w.net(speed);
            self.screen.put_line(NET, &net);
            self.screen.put_line(WAYS, &ways);
            w.drawn = Some(Drawn { speed });
            self.screen.render_needed = true;
        }
        let lines = [
            LineDraw {
                id: NET,
                through: false,
            },
            LineDraw {
                id: WAYS,
                through: true,
            },
        ];
        let frame = Frame {
            camera,
            origin: camera.eye,
            lines: &lines,
            ..Frame::default()
        };
        self.screen
            .show(ui, rect, &frame, |p| p.errors.worn.clone());
    }

    /// The points, the height of the one that is held or chosen, and the hints.
    fn points_over(&self, ui: &egui::Ui, rect: egui::Rect, by_finger: bool) {
        let Some(w) = &self.shaper.work else { return };
        let p = ui.painter().with_clip_rect(rect);
        if let Some(l) = &self.screen.picture.loading
            && self.screen.picture.shown.is_none()
        {
            let text = format!("Getting the block… {} of {}", l.next, l.plan.specs.len());
            p.text(
                rect.left_top() + egui::vec2(10.0, 10.0),
                egui::Align2::LEFT_TOP,
                text,
                egui::TextStyle::Body.resolve(ui.style()),
                Color32::WHITE,
            );
        }
        if let Some(e) = &self.open_error {
            let text = format!("This block cannot be shown: {e}");
            sign(&p, rect, rect.center(), &text);
        }
        let (Some(Ok(stand)), Some(ends)) = (&w.stand, &w.ends) else {
            return;
        };
        if w.tool == Tool::Ground {
            self.field_over(&p, rect);
            if !w.block.is_painted() {
                let text = match by_finger {
                    true => words::PAINT_FINGER.to_owned(),
                    false => words::PAINT_MOUSE.join("     "),
                };
                let at = rect.center_bottom() - egui::vec2(0.0, 10.0);
                sign(&p, rect, at, &text);
            }
            return;
        }
        let camera = w.orbit.camera_for(rect.width() / rect.height());
        let held = w.pull.as_ref().map(|h| h.point);
        let dark = egui::Stroke::new(1.0, Color32::from_black_alpha(170));
        let points = stand.points(&w.block);
        for (n, at) in points.iter().enumerate() {
            let Some(at) = project(rect, &camera, *at) else {
                continue;
            };
            if ends.has(n) {
                p.circle_filled(at, 2.0, Color32::from_rgb(90, 220, 120));
                continue;
            }
            let is_chosen = w.chosen == Some(n) || held == Some(n);
            let is_over = w.over == Some(n);
            let (size, color) = match (is_chosen, is_over) {
                (true, _) => (7.0, CHOSEN),
                (_, true) => (6.0, POINT),
                _ if by_finger => (4.0, POINT),
                _ => (3.2, POINT),
            };
            p.circle(at, size, color, dark);
        }
        if let Some(n) = held.or(w.chosen)
            && let Some(at) = project(rect, &camera, points[n])
        {
            let text = words::metres(w.block.heights[n].into());
            sign(&p, rect, at - egui::vec2(0.0, 14.0), &text);
        }
        // Until somebody has pulled at one.
        if w.block.is_level() && held.is_none() && w.chosen.is_none() {
            let text = match by_finger {
                true => words::FINGER.to_owned(),
                false => words::MOUSE.join("     "),
            };
            sign(
                &p,
                rect,
                rect.center_bottom() - egui::vec2(0.0, 10.0),
                &text,
            );
        }
    }

    /// The buttons over the picture: what the camera does, and beside a chosen point how to pull it without a mouse.
    fn shaper_buttons(&mut self, ui: &mut egui::Ui, rect: egui::Rect, by_finger: bool) {
        let studio = self.playback.studio.clone();
        let Some(work) = &self.shaper.work else {
            return;
        };
        let (is_from_above, has_point) = (work.turned.is_some(), work.chosen.is_some());
        let place = rect.shrink(8.0);
        let mut acts = Vec::new();
        let row = egui::vec2(place.width(), ui.spacing().interact_size.y);
        let row = egui::Rect::from_min_size(place.min, row);
        let right = egui::Layout::right_to_left(egui::Align::Center);
        let above = egui::UiBuilder::new().max_rect(row).layout(right);
        ui.scope_builder(above, |ui| {
            Widgets::new(ui, &studio).menu("View", "What the camera does", |w| {
                let text = match is_from_above {
                    true => "Back from above",
                    false => "From above",
                };
                if w.button_here(egui::Button::new(text), "T") {
                    acts.push(Act::FromAbove);
                }
                if w.button_here(egui::Button::new("Show the block"), "F") {
                    acts.push(Act::ShowAll);
                }
            });
        });
        if has_point && by_finger {
            // Where a thumb is.
            let size = egui::vec2(76.0, 2.0 * BUTTON + 8.0);
            let at = egui::pos2(place.right() - size.x, place.bottom() - size.y);
            let place = egui::Rect::from_min_size(at, size);
            let down = egui::Layout::top_down(egui::Align::Center);
            let thumb = egui::UiBuilder::new().max_rect(place).layout(down);
            ui.scope_builder(thumb, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let mut w = Widgets::new(ui, &studio);
                for (text, by) in [("Higher", STEP), ("Lower", -STEP)] {
                    let text = egui::RichText::new(text).strong();
                    let button = egui::Button::new(text).min_size(egui::vec2(size.x, BUTTON));
                    if w.button_here(button, "Half a metre") {
                        acts.push(Act::Pull(by));
                    }
                }
            });
        }
        for act in acts {
            self.shape_act(act);
        }
    }
}

/// A text on a dark ground, with its lower middle there, and all of it in the picture.
fn sign(p: &egui::Painter, rect: egui::Rect, at: egui::Pos2, text: &str) {
    let font = egui::FontId::proportional(13.0);
    let wide = (rect.width() - 40.0).max(60.0);
    let text = p.layout(text.to_owned(), font, Color32::WHITE, wide);
    let size = text.size() + egui::vec2(16.0, 8.0);
    let place = egui::Align2::CENTER_BOTTOM.anchor_size(at, size);
    let left = place
        .left()
        .min(rect.right() - size.x - 4.0)
        .max(rect.left() + 4.0);
    let top = place.top().max(rect.top() + 4.0);
    let place = egui::Rect::from_min_size(egui::pos2(left, top), size);
    p.rect_filled(place, 6.0, Color32::from_black_alpha(200));
    p.galley(place.min + egui::vec2(8.0, 4.0), text, Color32::WHITE);
}

/// Whether somebody should be warned of what became of this car.
pub fn is_bad(t: &Trial) -> bool {
    t.verdict() >= Verdict::Bumps
}
