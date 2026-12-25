//! The tool *Ground* of the block editor (`docs/studio/block-editor.md` 7.3): fields of 4 x 4 m that are painted with a click, a drag or a finger. What is seen there is also
//! what is driven on.

#![forbid(clippy::disallowed_methods)]

use std::collections::{BTreeSet, HashMap};

use eframe::egui::{self, Color32};
use tmds_core::blocks::lift::GroundPicture;
use tmds_core::pieces::{Environment, model_file};
use tmds_models::lifted::cut_out;
use tmds_render::Camera;
use tmds_session::own_blocks::{FieldAt, GroundName};
use tmds_session::{OwnGround, Studio};

use super::super::over::project;
use super::super::scene::{Converter, Spec, Use};
use super::stand::Stand;
use super::{Act, Tool, TracksView, Work, words};
use crate::widgets::{Over, Widgets};

/// Between two frames a quick hand goes over several fields: it is looked every so many points of the window.
const STEP: f32 = 5.0;

/// Fields that somebody goes over with the mouse. All of it is one step.
pub struct Brush {
    /// Where the hand was in the last frame.
    last: egui::Pos2,
    done: BTreeSet<usize>,
}

/// The pictures on the buttons, out of the person's own game. `None`: it can't be read, and there is only the name.
pub type Swatches = HashMap<(Environment, GroundName), Option<egui::TextureHandle>>;

impl Stand {
    /// The corners of a field among the points of the block, one after the other around it.
    fn corners(&self, field: usize) -> [usize; 4] {
        let wide = self.wide();
        let (i, j) = (field / (wide - 1), field % (wide - 1));
        let a = i * wide + j;
        [a, a + 1, a + wide + 1, a + wide]
    }
}

/// The sign for a field without paint: an empty one, crossed out.
fn nothing(p: &egui::Painter, rect: egui::Rect) {
    let line = egui::Stroke::new(1.5, Color32::from_gray(150));
    let field = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(rect.height()));
    p.rect_stroke(field, 2.0, line, egui::StrokeKind::Inside);
    p.line_segment([field.left_bottom(), field.right_top()], line);
}

/// Whether a point lies in a field as it is seen. Lifted it can be a bent one, so its two halves are looked at.
fn is_in(c: &[egui::Pos2; 4], p: egui::Pos2) -> bool {
    let is_in = |a: egui::Pos2, b: egui::Pos2, c: egui::Pos2| {
        let side = |a: egui::Pos2, b: egui::Pos2| (b - a).x * (p - a).y - (b - a).y * (p - a).x;
        let all = [side(a, b), side(b, c), side(c, a)];
        all.iter().all(|s| *s >= 0.0) || all.iter().all(|s| *s <= 0.0)
    };
    is_in(c[0], c[1], c[2]) || is_in(c[0], c[2], c[3])
}

impl Work {
    /// A field as it is seen in the window, and how far away it is.
    fn seen(
        &self,
        rect: egui::Rect,
        c: &Camera,
        points: &[[f32; 3]],
        field: usize,
    ) -> Option<([egui::Pos2; 4], f32)> {
        let Some(Ok(stand)) = &self.stand else {
            return None;
        };
        let corners = stand.corners(field).map(|n| points[n]);
        let [a, b, d, e] = corners.map(|p| project(rect, c, p));
        let away = |p: [f32; 3]| (0..3).map(|k| (p[k] - c.eye[k]).powi(2)).sum::<f32>();
        Some(([a?, b?, d?, e?], corners.map(away).iter().sum()))
    }

    /// The field under a place in the window: the nearest one, as a hill hides what is behind it.
    fn field_at(&self, rect: egui::Rect, c: &Camera, p: egui::Pos2) -> Option<usize> {
        let Some(Ok(stand)) = &self.stand else {
            return None;
        };
        let points = stand.points(&self.block);
        let all = (0..self.block.grounds.len()).filter_map(|n| {
            let (corners, away) = self.seen(rect, c, &points, n)?;
            is_in(&corners, p).then_some((away, n))
        });
        all.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, n)| n)
    }

    /// To paint these.
    fn painted(&self, fields: impl Iterator<Item = usize>) -> OwnGround {
        let wide = usize::from(self.block.cells[1]) * tmds_core::blocks::lift::FIELDS;
        let at = |n: usize| FieldAt([(n / wide) as i32, (n % wide) as i32]);
        OwnGround {
            fields: Some(fields.map(at).collect()),
            ..OwnGround::of(self.paint)
        }
    }

    /// Goes over to this tool.
    pub(super) fn take(&mut self, tool: Tool, by_finger: bool) {
        if self.tool == tool {
            return;
        }
        (self.tool, self.chosen, self.brush) = (tool, None, None);
        self.drawn = None;
        // On a phone a field is small, and from the side the ones behind are only lines.
        let wants_above = tool == Tool::Ground && by_finger;
        if wants_above && self.turned.is_none() || !wants_above && self.is_above_to_paint {
            self.look_down();
        }
        self.is_above_to_paint = wants_above && self.turned.is_some();
    }
}

impl TracksView {
    /// Paints what is clicked on, or what somebody goes over with the mouse. Beside the block they look around.
    pub(super) fn paint_fields(&mut self, over: &Over, rect: egui::Rect) {
        let studio = &self.playback.studio;
        let Some(w) = self.shaper.work.as_mut().filter(|w| w.tool == Tool::Ground) else {
            return;
        };
        let camera = w.orbit.camera_for(rect.width() / rect.height());
        let before = w.over_field;
        w.over_field = over.pointer.and_then(|p| w.field_at(rect, &camera, p));
        self.screen.render_needed |= before != w.over_field;
        // A mouse has painted with its press already.
        let clicked = over.clicked.filter(|_| w.brush.is_none());
        if let Some(n) = clicked.and_then(|p| w.field_at(rect, &camera, p)) {
            w.said = None;
            if w.block.grounds[n] != w.paint.core() {
                studio.send(w.painted(std::iter::once(n)));
            }
        }
        let Some([from, now]) = over.held else {
            (w.brush, w.looks_around) = (None, false);
            return;
        };
        if w.looks_around {
            return;
        }
        let mut brush = match w.brush.take() {
            Some(brush) => brush,
            // It has to begin on the block, as it does for a point.
            None if w.field_at(rect, &camera, from).is_some() => {
                studio.begin_drag();
                Brush {
                    last: from,
                    done: BTreeSet::new(),
                }
            }
            None => {
                w.looks_around = true;
                return;
            }
        };
        let steps = (brush.last.distance(now) / STEP).ceil().max(1.0) as usize;
        let on_the_way = (0..=steps).map(|k| brush.last.lerp(now, k as f32 / steps as f32));
        let found: BTreeSet<usize> = on_the_way
            .filter_map(|p| w.field_at(rect, &camera, p))
            .filter(|n| !brush.done.contains(n))
            .collect();
        if !found.is_empty() {
            let core = w.paint.core();
            let others = found.iter().copied();
            let others: Vec<usize> = others.filter(|n| w.block.grounds[*n] != core).collect();
            if !others.is_empty() {
                studio.send_drag(w.painted(others.into_iter()));
            }
            brush.done.extend(found);
            w.said = None;
        }
        brush.last = now;
        w.brush = Some(brush);
    }

    /// The field under the mouse, over the picture.
    pub(super) fn field_over(&self, p: &egui::Painter, rect: egui::Rect) {
        let Some(w) = self.shaper.work.as_ref().filter(|w| w.tool == Tool::Ground) else {
            return;
        };
        let (Some(Ok(stand)), Some(n)) = (&w.stand, w.over_field) else {
            return;
        };
        let camera = w.orbit.camera_for(rect.width() / rect.height());
        let seen = w.seen(rect, &camera, &stand.points(&w.block), n);
        if let Some((corners, _)) = seen {
            let edge = egui::Stroke::new(2.0, Color32::WHITE);
            p.add(egui::Shape::closed_line(corners.to_vec(), edge));
        }
    }

    /// Reads the pictures for the buttons, once for each environment.
    pub(super) fn read_swatches(&mut self, ctx: &egui::Context) {
        let Some(w) = self.shaper.work.as_ref().filter(|w| w.tool == Tool::Ground) else {
            return;
        };
        let env = w.block.base.environment;
        let picture = &self.screen.picture;
        let stage = picture.shown.as_ref().or(picture.loading.as_ref());
        let Some(colours) = stage.map(|s| s.plan.colours()) else {
            return;
        };
        for name in GroundName::ALL {
            let Some(ground) = name.core() else { continue };
            if self.shaper.swatches.contains_key(&(env, name)) {
                continue;
            }
            let of = GroundPicture::of(env, ground);
            let spec = Spec {
                path: model_file(of.model).to_ascii_lowercase(),
                usage: Use::Model,
            };
            let read = |p: &str| picture.read(p);
            let model = Converter::default().convert(colours, &spec, &read);
            let part = model.ok().and_then(|m| cut_out(&m.model, &of));
            let texture = part.map(|t| {
                let size = [t.width as usize, t.height as usize];
                let image = egui::ColorImage::from_rgba_unmultiplied(size, &t.rgba);
                ctx.load_texture("ground", image, egui::TextureOptions::LINEAR)
            });
            self.shaper.swatches.insert((env, name), texture);
        }
    }

    /// The grounds to choose from, what the chosen one does, and all of the block at once.
    pub(super) fn ground_buttons(
        &self,
        ui: &mut egui::Ui,
        studio: &Studio,
        work: &Work,
        by_finger: bool,
        acts: &mut Vec<Act>,
    ) {
        let env = work.block.base.environment;
        let gap = ui.spacing().item_spacing.x;
        let count = GroundName::ALL.len() as f32;
        let wide = (ui.available_width() - (count - 1.0) * gap) / count;
        ui.horizontal(|ui| {
            let mut w = Widgets::new(ui, studio);
            for name in GroundName::ALL {
                let (text, is_now) = (words::ground(name), work.paint == name);
                let swatch = self.shaper.swatches.get(&(env, name));
                let swatch = swatch.and_then(Option::as_ref);
                let paint = |p: &egui::Painter, rect: egui::Rect| {
                    let mut picture = rect.shrink(5.0);
                    picture.max.y -= 16.0;
                    if name == GroundName::AsItWas {
                        nothing(p, picture);
                    }
                    if let Some(t) = swatch {
                        // As much of it as has the form of the button, so that nothing is drawn out.
                        let [w, h] = t.resolution().map(|n| n as f32);
                        let high = (picture.height() / picture.width() * w / h).min(1.0);
                        let part =
                            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, high));
                        p.image(t.id(), picture, part, Color32::WHITE);
                    }
                    let color = match is_now {
                        true => Color32::WHITE,
                        false => Color32::from_gray(200),
                    };
                    let at = egui::pos2(rect.center().x, rect.bottom() - 11.0);
                    let font = egui::FontId::proportional(12.0);
                    p.text(at, egui::Align2::CENTER_CENTER, text, font, color);
                };
                let size = egui::vec2(wide.floor(), 58.0);
                if w.picture_here(size, is_now, text, words::ground_does(name), paint) {
                    acts.push(Act::Paint(name));
                }
            }
        });
        ui.add_space(2.0);
        let does = egui::RichText::new(words::ground_does(work.paint)).weak();
        ui.add(egui::Label::new(does).wrap());
        ui.add_space(2.0);
        let least = egui::vec2(0.0, crate::phone::at_least(ui, 0.0));
        let mut w = Widgets::new(ui, studio);
        let core = work.paint.core();
        w.enabled = work.block.grounds.iter().any(|g| *g != core);
        let all = egui::Button::new("The whole block").min_size(least);
        let hover = match by_finger {
            true => "Paints every field at once",
            false => "Paints every field at once. Or drag over the block",
        };
        if w.button_here(all, hover) {
            acts.push(Act::PaintAll);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_hit_where_it_is_seen() {
        let p = egui::pos2;
        let flat = [p(0.0, 0.0), p(10.0, 0.0), p(12.0, 8.0), p(2.0, 8.0)];
        assert!(is_in(&flat, p(6.0, 4.0)) && is_in(&flat, p(11.0, 7.0)));
        assert!(!is_in(&flat, p(0.5, 7.0)) && !is_in(&flat, p(13.0, 4.0)));
        // Seen from the other side.
        let back = [flat[3], flat[2], flat[1], flat[0]];
        assert!(is_in(&back, p(6.0, 4.0)) && !is_in(&back, p(0.5, 7.0)));
    }
}
