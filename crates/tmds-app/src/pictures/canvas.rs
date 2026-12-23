//! A picture large: every pixel of it a sharp square, zoomed in whole steps, moved by dragging, with a pattern behind
//! what is transparent.

use eframe::egui;

/// Screen pixels per pixel of the picture. Whole numbers, so that all of its pixels come out the same size.
const STEPS: [f32; 11] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0];
/// Wheel points for one step: a notch of a usual mouse wheel.
const WHEEL_STEP: f32 = 40.0;
/// A pinch in wheel points, per natural logarithm of its factor.
const PINCH_AS_WHEEL: f32 = 150.0;
/// Side of a field of the pattern, in points.
const FIELD: f32 = 8.0;

/// What is behind the transparent pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Background {
    #[default]
    Checkerboard,
    White,
    Black,
}

impl Background {
    pub const ALL: [Self; 3] = [Self::Checkerboard, Self::White, Self::Black];

    pub fn label(self) -> &'static str {
        match self {
            Self::Checkerboard => "a pattern",
            Self::White => "white",
            Self::Black => "black",
        }
    }
}

#[derive(Default)]
pub struct Canvas {
    /// `None`: as large as fits.
    zoom: Option<f32>,
    /// From the middle of the view to the middle of the picture, in points.
    offset: egui::Vec2,
    wheel: f32,
    pub background: Background,
    pattern: Option<egui::TextureHandle>,
    /// What the last frame used, for the label and the buttons.
    shown_zoom: f32,
}

/// Where the picture is, and what the pointer does on it.
pub struct Shown {
    pub response: egui::Response,
    /// The whole picture, also what is outside the view.
    pub rect: egui::Rect,
    /// Points per pixel of the picture.
    pub scale: f32,
    /// The picture's pixel under the pointer.
    pub pixel: Option<[u32; 2]>,
}

impl Canvas {
    /// Another picture: whole and in the middle again.
    pub fn reset(&mut self) {
        self.zoom = None;
        self.offset = egui::Vec2::ZERO;
        self.wheel = 0.0;
    }

    /// Frees the pattern.
    pub fn release(&mut self) {
        self.pattern = None;
    }

    /// The next step up or down from what is shown, keeping `fixed` (from the view's middle) where it is.
    fn step(&mut self, up: bool, fixed: egui::Vec2) {
        let now = self.shown_zoom;
        let next = if up {
            STEPS.into_iter().find(|s| *s > now + 0.01)
        } else {
            STEPS.into_iter().rev().find(|s| *s < now - 0.01)
        };
        if let Some(next) = next.filter(|_| now > 0.0) {
            self.offset = fixed + (self.offset - fixed) * (next / now);
            self.zoom = Some(next);
            self.shown_zoom = next;
        }
    }

    /// The wheel was turned by so many points, with the pointer at `fixed` (from the view's middle).
    fn turn(&mut self, points: f32, fixed: egui::Vec2) {
        self.wheel += points;
        while self.wheel.abs() >= WHEEL_STEP {
            self.step(self.wheel > 0.0, fixed);
            self.wheel -= WHEEL_STEP.copysign(self.wheel);
        }
    }

    /// The buttons and the size as a number.
    pub fn controls(&mut self, ui: &mut egui::Ui) {
        ui.label("Zoom");
        if ui.button("-").on_hover_text("Smaller").clicked() {
            self.step(false, egui::Vec2::ZERO);
        }
        ui.label(zoom_text(self.shown_zoom));
        if ui.button("+").on_hover_text("Larger").clicked() {
            self.step(true, egui::Vec2::ZERO);
        }
        if ui
            .button("Fit")
            .on_hover_text("The whole picture")
            .clicked()
        {
            self.reset();
        }
    }

    /// Shows the picture in all the room that is left.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        texture: egui::TextureId,
        size: [u32; 2],
        see_through: bool,
    ) -> Shown {
        let room = ui.available_size().max(egui::vec2(32.0, 32.0));
        let (view, response) = ui.allocate_exact_size(room, egui::Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        self.shown_zoom = self.zoom.unwrap_or_else(|| fit(view.size() * ppp, size));
        if response.dragged() {
            self.offset += response.drag_delta();
        }
        if response.double_clicked() {
            self.reset();
        }
        if let Some(at) = response.hover_pos() {
            let turned = ui.input(|i| wheel_points(i.smooth_scroll_delta.y, i.zoom_delta()));
            self.turn(turned, at - view.center());
        }
        let scale = self.shown_zoom / ppp;
        let picture = egui::vec2(size[0] as f32, size[1] as f32) * scale;
        // No further than to its edges; one that fits stays in the middle.
        let most = ((picture - view.size()) / 2.0).max(egui::Vec2::ZERO);
        self.offset = self.offset.clamp(-most, most);
        // On whole pixels of the screen, or some of the picture's would come out larger than others.
        let corner = view.center() + self.offset - picture / 2.0;
        let corner = ((corner.to_vec2() * ppp).round() / ppp).to_pos2();
        let rect = egui::Rect::from_min_size(corner, picture);

        let painter = ui.painter().with_clip_rect(view.intersect(ui.clip_rect()));
        if see_through {
            self.paint_background(ui.ctx(), &painter, rect.intersect(view));
        }
        let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(texture, rect, whole, egui::Color32::WHITE);
        let frame = ui.visuals().weak_text_color().gamma_multiply(0.4);
        painter.rect_stroke(rect, 0.0, (1.0, frame), egui::StrokeKind::Outside);

        let pixel = response
            .hover_pos()
            .filter(|p| rect.contains(*p))
            .map(|p| {
                let at = (p - rect.min) / scale;
                [at.x as u32, at.y as u32]
            })
            .filter(|p| p[0] < size[0] && p[1] < size[1]);
        Shown {
            response,
            rect,
            scale,
            pixel,
        }
    }

    fn paint_background(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: egui::Rect) {
        let color = match self.background {
            Background::White => egui::Color32::WHITE,
            Background::Black => egui::Color32::BLACK,
            Background::Checkerboard => {
                let pattern = self.pattern.get_or_insert_with(|| {
                    let [a, b] = [0x99, 0xCC].map(egui::Color32::from_gray);
                    let image = egui::ColorImage::new([2, 2], vec![a, b, b, a]);
                    ctx.load_texture("pattern", image, egui::TextureOptions::NEAREST_REPEAT)
                });
                let fields = rect.size() / (2.0 * FIELD);
                let uv = egui::Rect::from_min_size(egui::Pos2::ZERO, fields);
                painter.image(pattern.id(), rect, uv, egui::Color32::WHITE);
                return;
            }
        };
        painter.rect_filled(rect, 0.0, color);
    }
}

/// Wheel and pinch together, never more than from one end of the steps to the other: what a device reports can be any number.
fn wheel_points(scroll: f32, pinch: f32) -> f32 {
    let most = WHEEL_STEP * STEPS.len() as f32;
    let pinch = pinch.clamp(1e-3, 1e3).ln() * PINCH_AS_WHEEL;
    let sum: f32 = [scroll, pinch].into_iter().filter(|v| v.is_finite()).sum();
    sum.clamp(-most, most)
}

/// The largest whole step at which all of the picture is in view, or less than 1 if there is none.
fn fit(view: egui::Vec2, size: [u32; 2]) -> f32 {
    let ratio = view / egui::vec2(size[0].max(1) as f32, size[1].max(1) as f32);
    let ratio = ratio.min_elem();
    let step = STEPS.into_iter().rev().find(|s| *s <= ratio);
    step.unwrap_or(ratio.max(0.01))
}

fn zoom_text(zoom: f32) -> String {
    if zoom >= 1.0 {
        format!("{zoom:.0}x")
    } else {
        format!("{:.0}%", zoom * 100.0)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::test_ui::Window;

    #[test]
    fn a_picture_fits_in_whole_steps() {
        let view = egui::vec2(800.0, 600.0);
        assert_eq!(fit(view, [256, 192]), 3.0);
        assert_eq!(fit(view, [256, 384]), 1.0);
        assert_eq!(fit(view, [8, 8]), 32.0, "no larger than the largest step");
        assert_eq!(fit(view, [1600, 100]), 0.5, "smaller when it must be");
        assert!(fit(view, [0, 0]).is_finite());
        assert_eq!(
            (zoom_text(3.0), zoom_text(0.5)),
            ("3x".into(), "50%".into())
        );
    }

    fn frame(w: &mut Window, c: &mut Canvas, events: Vec<egui::Event>) -> Shown {
        let mut shown = None;
        w.frame(events, |ui| {
            shown = Some(c.show(ui, egui::TextureId::default(), [100, 50], true));
        });
        shown.expect("shown")
    }

    fn wheel(y: f32) -> egui::Event {
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// The wheel zooms towards the pointer, dragging moves, and both stop at the edges.
    #[test]
    fn zooming_and_moving() {
        let mut w = Window::new(None, [416, 216]);
        let mut c = Canvas::default();
        let first = frame(&mut w, &mut c, Vec::new());
        assert_eq!(first.scale, 4.0);
        let at = first.rect.min + egui::vec2(50.0, 30.0);
        let s = frame(&mut w, &mut c, vec![egui::Event::PointerMoved(at)]);
        assert_eq!(s.pixel, Some([12, 7]));
        // One notch, which egui spreads over some frames.
        frame(&mut w, &mut c, vec![wheel(WHEEL_STEP * 1.2)]);
        let mut s = frame(&mut w, &mut c, Vec::new());
        for _ in 0..30 {
            s = frame(&mut w, &mut c, Vec::new());
        }
        assert_eq!(s.scale, 5.0);
        assert_eq!(s.pixel, Some([12, 7]), "what is under the pointer stays");

        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut w, &mut c, vec![button(true)]);
        let far = at + egui::vec2(5000.0, 0.0);
        let s = frame(&mut w, &mut c, vec![egui::Event::PointerMoved(far)]);
        assert!(
            (s.rect.left() - first.response.rect.left()).abs() < 1.0,
            "stops at the edge: {:?}",
            s.rect
        );
        c.reset();
        let s = frame(&mut w, &mut c, Vec::new());
        assert_eq!((s.scale, s.rect), (first.scale, first.rect));
    }

    /// Whatever a device reports, the loop over the steps ends, and the zoom stays one of them.
    #[test]
    fn absurd_input_is_bounded() {
        for scroll in [
            0.0,
            50.0,
            f32::MAX,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
        ] {
            for pinch in [1.0, 0.0, -1.0, 1e30, f32::INFINITY, f32::NAN] {
                let points = wheel_points(scroll, pinch);
                assert!(
                    points.abs() <= WHEEL_STEP * 11.0,
                    "{scroll} {pinch}: {points}"
                );
                let mut c = Canvas {
                    shown_zoom: 4.0,
                    ..Canvas::default()
                };
                c.turn(points, egui::vec2(10.0, 10.0));
                assert!(STEPS.contains(&c.shown_zoom), "{}", c.shown_zoom);
                assert!(c.wheel.abs() < WHEEL_STEP && c.offset.x.is_finite());
            }
        }
        assert!((wheel_points(10.0, 1.0) - 10.0).abs() < 1e-3);
        assert!(wheel_points(0.0, 2.0) > WHEEL_STEP && wheel_points(0.0, 0.5) < -WHEEL_STEP);
    }

    #[test]
    fn the_steps_end() {
        let mut c = Canvas {
            shown_zoom: 1.0,
            ..Canvas::default()
        };
        c.step(false, egui::Vec2::ZERO);
        assert_eq!(c.zoom, None);
        for _ in 0..20 {
            c.step(true, egui::Vec2::ZERO);
        }
        assert_eq!(c.zoom, Some(32.0));
    }
}
