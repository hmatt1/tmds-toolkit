//! Beside the clock of whoever drives: which try it is and what there is to beat, and at a new start how far the one before has got
//! (`docs/studio/hunting.md` 6).

#![forbid(clippy::disallowed_methods)]

use std::sync::Arc;

use eframe::egui::{self, Color32, FontId, Galley};
use tmds_session::State;

use super::TracksView;
use super::drive::NARROW;

/// How far the one before has got stays so many steps after the start: about two seconds.
const LAST_SHOWN: i64 = 120;
/// Around the letters, and between the ground and the edge of the picture.
const FRAME: egui::Vec2 = egui::vec2(8.0, 3.0);
const EDGE: f32 = 6.0;

/// The lines from above. The last one stays, and is above the clock.
fn lines(s: &State) -> Vec<String> {
    let Some(number) = s.this_try() else {
        return Vec::new();
    };
    let best = s
        .my_best()
        .map(|b| format!(" \u{b7} best {}", b.score.text()));
    let now = format!("Try {number}{}", best.unwrap_or_default());
    let is_new = s.drive.wheel().is_some_and(|w| w.step_now() < LAST_SHOWN);
    let last = s.last_try().filter(|_| is_new).map(|l| l.text());
    last.into_iter().chain([now]).collect()
}

impl TracksView {
    /// Broken where the picture ends, so that nothing is cut off on a phone.
    fn tries(&self, ctx: &egui::Context, rect: egui::Rect) -> Option<Arc<Galley>> {
        let lines = lines(&self.playback.state());
        if lines.is_empty() {
            return None;
        }
        let size = if rect.width() < NARROW { 13.0 } else { 15.0 };
        let wide = rect.width() - 2.0 * (FRAME.x + EDGE);
        let font = FontId::proportional(size);
        let p = ctx.layer_painter(egui::LayerId::background());
        Some(p.layout(lines.join("\n"), font, Color32::from_gray(235), wide))
    }

    /// What that takes above the clock.
    pub(super) fn tries_height(&self, ctx: &egui::Context, rect: egui::Rect) -> f32 {
        let text = self.tries(ctx, rect);
        text.map_or(0.0, |t| t.size().y + 2.0 * FRAME.y)
    }

    pub(super) fn show_tries(&self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(text) = self.tries(ui.ctx(), rect) else {
            return;
        };
        let p = ui.painter().with_clip_rect(rect);
        let high = self.display_edge(rect)[2];
        let low = egui::pos2(rect.left() + EDGE, rect.bottom() - high);
        let ground = egui::Align2::LEFT_BOTTOM.anchor_size(low, text.size() + 2.0 * FRAME);
        p.rect_filled(ground, 5.0, Color32::from_black_alpha(130));
        p.galley(ground.min + FRAME, text, Color32::WHITE);
    }
}
