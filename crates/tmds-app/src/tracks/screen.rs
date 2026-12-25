//! The picture of the Tracks view in its window: a target of the size it has there, drawn again only when something has changed.

use std::cell::RefMut;

use eframe::egui;
use tmds_render::Renderer;
use web_time::Duration;

use super::fewer::Fewer;
use super::held_lines::LineId;
use super::held_over::PictureId;
use super::physics::held::Layer;
use super::picture::{Frame, TrackPicture};
use super::stage::Stage;
use crate::model_view::{GpuView, Library, repaint_waker, target_size};

/// Largest offscreen target side, in pixels (as the model viewer).
const MAX_VIEW_SIDE: u32 = 4096;
/// The game's frame rate: the sky turns once per frame.
const FRAMES_PER_SECOND: f32 = 60.0;

/// How far the clouds have moved on while somebody was looking.
#[derive(Default)]
struct Sky {
    /// `None` until they move.
    angle: Option<i32>,
    /// Fraction of a game frame that is still to come.
    clock: f32,
}

impl Sky {
    /// Goes on for `dt` seconds. `start` and `spin`: see [`TrackPicture::sky`]. Whether that changes the picture.
    fn turn(&mut self, (start, spin): (i32, i32), dt: f32) -> bool {
        self.clock += dt.clamp(0.0, 0.25) * FRAMES_PER_SECOND;
        let frames = self.clock.floor();
        self.clock -= frames;
        let angle = self.angle.get_or_insert(start);
        for _ in 0..frames as u32 {
            *angle = tmds_render::track::advance_sky_angle(*angle, spin);
        }
        frames >= 1.0
    }
}

pub struct Screen {
    /// `None` without a graphics device.
    pub gpu: Option<GpuView>,
    pub picture: TrackPicture,
    sky: Sky,
    /// Whether the race has to do with fewer pixels.
    pub fewer: Fewer,
    /// Something has changed since the last frame was drawn.
    pub render_needed: bool,
}

impl Screen {
    pub fn new(gpu: Option<GpuView>, library: Library) -> Self {
        Self {
            gpu,
            picture: TrackPicture::new(library),
            sky: Sky::default(),
            fewer: Fewer::default(),
            render_needed: true,
        }
    }

    /// The same track for a film, drawn with `gpu`. `None`: there is none, or not all of it yet.
    pub fn for_film(&self, gpu: GpuView) -> Option<Self> {
        // A new field does not compile until somebody has decided about it.
        let Self {
            gpu: _,
            picture,
            sky,
            // A film has all of them, however long that takes.
            fewer: _,
            render_needed: _,
        } = self;
        let Sky { angle, clock: _ } = sky;
        Some(Self {
            gpu: Some(gpu),
            picture: picture.for_film()?,
            sky: Sky {
                angle: *angle,
                clock: 0.0,
            },
            fewer: Fewer::default(),
            render_needed: true,
        })
    }

    /// Whether there is a device and it is lost: nothing can be uploaded or drawn any more.
    pub fn device_lost(&self) -> bool {
        self.gpu
            .as_ref()
            .is_some_and(|g| g.shared.health.device_lost().is_some())
    }

    /// Whether there is no room for a picture, and will be none until something changes.
    pub fn is_stuck(&self) -> bool {
        self.gpu.as_ref().is_some_and(GpuView::is_stuck)
    }

    fn renderer(gpu: &Option<GpuView>) -> Option<RefMut<'_, Renderer>> {
        gpu.as_ref().map(|g| g.shared.renderer.borrow_mut())
    }

    /// See [`TrackPicture::start`].
    pub fn start(&mut self, stage: Stage, beside: bool) {
        if let Some(gpu) = &mut self.gpu {
            gpu.retry_target();
        }
        if !beside || self.picture.shown.is_none() {
            self.sky = Sky::default();
        }
        self.picture.start(stage, beside);
        self.render_needed = true;
    }

    /// See [`TrackPicture::load`]. Not at all on a lost device.
    pub fn load(&mut self, budget: Duration) {
        if self.device_lost() {
            return;
        }
        let mut renderer = Self::renderer(&self.gpu);
        let replaces = self.picture.shown.is_some();
        let any = self.picture.load(renderer.as_deref_mut(), budget);
        if any && replaces && self.picture.loading.is_none() {
            // Another time of day, whose sky begins somewhere else.
            self.sky = Sky::default();
        }
        self.render_needed |= any;
    }

    /// See [`TrackPicture::load_car`].
    pub fn load_car(
        &mut self,
        env: tmds_core::pieces::Environment,
        detailed: bool,
        skins: impl IntoIterator<Item = u8>,
    ) -> bool {
        let mut renderer = Self::renderer(&self.gpu);
        self.picture
            .load_car(renderer.as_deref_mut(), env, detailed, skins)
    }

    /// See [`super::held_lines::HeldLines::put`]. Whether there is a device for it.
    pub fn put_line(&mut self, id: LineId, line: &tmds_render::LineOverlay) -> bool {
        let Some(mut renderer) = Self::renderer(&self.gpu) else {
            return false;
        };
        self.picture.lines.put(&mut renderer, id, line);
        true
    }

    /// See [`super::physics::held::HeldLab::put`].
    pub fn put_lab(&mut self, layer: Layer, o: &tmds_render::LineOverlay) {
        if let Some(mut renderer) = Self::renderer(&self.gpu) {
            self.picture.lab.put(&mut renderer, layer, o);
        }
    }

    /// The clouds move on while there is a picture of them.
    pub fn turn_sky(&mut self, ui: &egui::Ui) {
        if self.is_stuck() {
            return;
        }
        let dt = ui.input(|i| i.stable_dt);
        if let Some(sky) = self.picture.sky() {
            self.render_needed |= self.sky.turn(sky, dt);
            ui.ctx().request_repaint();
        }
    }

    /// Puts the clouds somewhere, for a film.
    pub fn place_sky(&mut self, angle: i32) {
        self.sky.angle = Some(angle);
    }

    /// For [`Frame::sky_angle`].
    pub fn sky_angle(&self) -> Option<i32> {
        self.sky.angle
    }

    /// Frees the target while the view is not shown.
    pub fn hide(&mut self) {
        if let Some(g) = &mut self.gpu {
            g.release();
        }
    }

    /// Draws the frame if something has changed, and shows it in `rect`. Over it is what went wrong, and what `more` adds once it is
    /// known what could be loaded.
    pub fn show(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        frame: &Frame<'_>,
        more: impl FnOnce(&TrackPicture) -> Option<String>,
    ) {
        ui.painter()
            .rect_filled(rect, 0.0, egui::Color32::from_rgb(16, 16, 20));
        if self.gpu.is_none() {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "No graphics device: the track cannot be drawn.",
                egui::TextStyle::Body.resolve(ui.style()),
                ui.visuals().error_fg_color,
            );
            return;
        }
        if self.device_lost() {
            let text = if cfg!(target_arch = "wasm32") {
                "The graphics card has stopped, so nothing can be drawn. Reload the page."
            } else {
                "The graphics card has stopped, so nothing can be drawn. Start the program again."
            };
            // At the top: a card or *Paused* may be in the middle.
            let font = egui::TextStyle::Body.resolve(ui.style());
            let color = ui.visuals().error_fg_color;
            let text = text.to_owned();
            let text = ui.painter().layout(text, font, color, rect.width() - 24.0);
            let at = rect.min + egui::vec2(12.0, 12.0);
            ui.painter().galley(at, text, color);
            return;
        }
        let Some(gpu) = &mut self.gpu else { return };
        let uploaded = self
            .picture
            .upload_overlays(&mut gpu.shared.renderer.borrow_mut(), frame.overlays);
        let ppp = ui.ctx().pixels_per_point();
        let max_side = MAX_VIEW_SIDE.min(gpu.shared.rs.device.limits().max_texture_dimension_2d);
        let shown = target_size(rect.size(), ppp, max_side);
        let size = match frame.share {
            Some(share) => shown.map(|v| ((v as f32 * share).round() as u32).max(1)),
            None => shown,
        };
        let resized = gpu.prepare_shown(size, shown, ui.ctx());
        self.render_needed |= uploaded || resized;
        if self.picture.drop_failed() {
            self.render_needed = true;
            // The number of missing models is above the picture.
            ui.ctx().request_repaint();
        }
        if self.picture.stage().is_none() {
            // No track: not the last one's picture either.
            return;
        }
        let mut renderer = gpu.shared.renderer.borrow_mut();
        if self.render_needed
            && let Some(target) = &gpu.target
        {
            self.picture.render(&mut renderer, target, frame);
            self.render_needed = false;
        }
        renderer.poll_errors(&repaint_waker(ui.ctx()));
        drop(renderer);
        let more = more(&self.picture);
        let e = &self.picture.errors;
        let unworn = self.picture.stage().and_then(|s| s.unworn.clone());
        gpu.paint(
            ui,
            rect,
            &[
                &e.overlay,
                &self.picture.lines.error,
                &self.picture.strands.error,
                &self.picture.lab.error,
                &e.render,
                &unworn,
                &more,
            ],
        );
    }
}

impl super::foreground::Holder for Screen {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.picture.read(path)
    }

    fn hold(&mut self, id: PictureId, image: &tmds_render::RgbaTexture) -> bool {
        let Some(mut renderer) = Self::renderer(&self.gpu) else {
            return false;
        };
        self.picture.over.put(&mut renderer, id, image);
        self.picture.over.error.is_none()
    }

    fn has_failed(&self) -> bool {
        self.picture.over.error.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_turns_at_sixty_frames_per_second() {
        let mut s = Sky::default();
        // 120 pictures a second: the sky moves on every second one.
        assert!(!s.turn((100, 2), 1.0 / 120.0));
        assert!(s.turn((100, 2), 1.0 / 120.0));
        assert_eq!(s.angle, Some(102));
    }
}
