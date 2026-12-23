//! The picture of the Tracks view in its window: a target of the size it has there, drawn again only when something has changed.

use std::cell::RefMut;

use eframe::egui;
use tmds_render::Renderer;
use web_time::Duration;

use super::picture::{Frame, LineId, TrackPicture};
use super::stage::Stage;
use crate::model_view::{GpuView, Library, repaint_waker, target_size};

/// Largest offscreen target side, in pixels (as the model viewer).
const MAX_VIEW_SIDE: u32 = 4096;

pub struct Screen {
    /// `None` without a graphics device.
    pub gpu: Option<GpuView>,
    pub picture: TrackPicture,
    /// Something has changed since the last frame was drawn.
    pub render_needed: bool,
}

impl Screen {
    pub fn new(gpu: Option<GpuView>, library: Library) -> Self {
        Self {
            gpu,
            picture: TrackPicture::new(library),
            render_needed: true,
        }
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
        self.picture.start(stage, beside);
        self.render_needed = true;
    }

    /// See [`TrackPicture::load`]. Not at all on a lost device.
    pub fn load(&mut self, budget: Duration) {
        if self.device_lost() {
            return;
        }
        let mut renderer = Self::renderer(&self.gpu);
        self.render_needed |= self.picture.load(renderer.as_deref_mut(), budget);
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

    /// See [`TrackPicture::put_line`]. Whether there is a device for it.
    pub fn put_line(&mut self, id: LineId, line: &tmds_render::LineOverlay) -> bool {
        let Some(mut renderer) = Self::renderer(&self.gpu) else {
            return false;
        };
        self.picture.put_line(&mut renderer, id, line);
        true
    }

    /// The clouds move on while there is a picture of them.
    pub fn turn_sky(&mut self, ui: &egui::Ui) {
        if self.is_stuck() {
            return;
        }
        let dt = ui.input(|i| i.stable_dt);
        if let Some(moved) = self.picture.turn_sky(dt) {
            self.render_needed |= moved;
            ui.ctx().request_repaint();
        }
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
            // The status bar says what happened.
            return;
        }
        let Some(gpu) = &mut self.gpu else { return };
        let uploaded = self
            .picture
            .upload_overlays(&mut gpu.shared.renderer.borrow_mut(), frame.overlays);
        let ppp = ui.ctx().pixels_per_point();
        let max_side = MAX_VIEW_SIDE.min(gpu.shared.rs.device.limits().max_texture_dimension_2d);
        let resized = gpu.prepare(target_size(rect.size(), ppp, max_side), ui.ctx());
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
        gpu.paint(ui, rect, &[&e.overlay, &e.lines, &e.render, &more]);
    }
}
