//! Orbit camera for the model viewer: yaw/pitch around a target, distance, fit to bounds. And the mouse and touch input
//! that moves it ([`Pointer`]).

use eframe::egui;
use tmds_render::Camera;
use tmds_render::math::{cross, normalize, sub};

/// Orbit state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    /// Radians around +Y; 0 looks from +Z towards −Z.
    pub yaw: f32,
    /// Radians above the horizon.
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
    /// Bounding radius the camera was fitted to (near/far planes, zoom limits).
    pub radius: f32,
    /// Radians; of the narrower direction in a view that is higher than wide ([`Orbit::camera_for`]).
    pub fov_y: f32,
}

/// A pinch in wheel points, per natural logarithm of its factor: [`Orbit::zoom`] then zooms by exactly that factor.
const PINCH_AS_WHEEL: f32 = 500.0;

const RADIANS_PER_PIXEL: f32 = 0.01;

/// What the mouse or the fingers do over a 3D view in this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pointer {
    /// In points.
    pub drag: egui::Vec2,
    /// Dragging with the main button.
    pub turning: bool,
    /// Dragging with another one.
    pub panning: bool,
    /// Wheel and pinch, in wheel points.
    pub scroll: f32,
}

impl Pointer {
    pub fn read(ui: &egui::Ui, response: &egui::Response) -> Self {
        let drag = response.drag_delta();
        let moved = drag != egui::Vec2::ZERO;
        let by = |button| moved && response.dragged_by(button);
        let scroll = if response.hovered() {
            ui.input(|i| {
                // Shift turns the wheel sideways; a pinch (or Ctrl + wheel) is a zoom factor.
                let d = i.smooth_scroll_delta;
                let wheel = if d.y != 0.0 { d.y } else { d.x };
                wheel + i.zoom_delta().max(1e-3).ln() * PINCH_AS_WHEEL
            })
        } else {
            0.0
        };
        Self {
            drag,
            turning: by(egui::PointerButton::Primary),
            panning: by(egui::PointerButton::Secondary) || by(egui::PointerButton::Middle),
            scroll,
        }
    }
}

/// How fast a held key turns, in radians per second, and zooms, in natural logarithms of the distance per second.
const KEY_TURN: f32 = 1.5;
const KEY_ZOOM: f32 = 1.2;

/// What the keyboard did to an orbit in this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub turned: bool,
    pub zoomed: bool,
}

/// A thin line around a view that has the keyboard.
pub fn focus_ring(ui: &egui::Ui, rect: egui::Rect, response: &egui::Response) {
    if response.has_focus() {
        let stroke = ui.visuals().selection.stroke;
        ui.painter()
            .rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
    }
}

const DEFAULT_YAW: f32 = 0.6;
const DEFAULT_PITCH: f32 = 0.35;

impl Default for Orbit {
    fn default() -> Self {
        Self {
            yaw: DEFAULT_YAW,
            pitch: DEFAULT_PITCH,
            distance: 4.0,
            target: [0.0; 3],
            radius: 1.0,
            fov_y: 45f32.to_radians(),
        }
    }
}

impl Orbit {
    /// A camera looking at the bounds' centre from the default angle, the whole box in view.
    pub fn fitted(bounds: Option<([f32; 3], [f32; 3])>) -> Self {
        let mut o = Self::default();
        o.fit(bounds);
        o
    }

    /// Re-centres on the bounds and sets the distance so the bounding sphere fills the view; keeps the angles.
    pub fn fit(&mut self, bounds: Option<([f32; 3], [f32; 3])>) {
        let (lo, hi) = bounds.unwrap_or(([-1.0; 3], [1.0; 3]));
        self.target = std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5);
        let d = sub(hi, lo);
        let r = (0.5 * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()).max(1e-3);
        self.radius = if r.is_finite() { r } else { 1.0 };
        self.distance = self.radius / (self.fov_y * 0.5).sin() * 1.05;
    }

    /// Back to the default angles, fitted to the bounds.
    pub fn reset(&mut self, bounds: Option<([f32; 3], [f32; 3])>) {
        self.yaw = DEFAULT_YAW;
        self.pitch = DEFAULT_PITCH;
        self.fit(bounds);
    }

    /// Unit vector from the target to the eye.
    fn back(&self) -> [f32; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [cp * sy, sp, cp * cy]
    }

    pub fn eye(&self) -> [f32; 3] {
        let b = self.back();
        std::array::from_fn(|i| self.target[i] + b[i] * self.distance)
    }

    /// Drag rotation (pixels).
    pub fn rotate(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * RADIANS_PER_PIXEL;
        self.pitch = (self.pitch + dy * RADIANS_PER_PIXEL).clamp(-1.55, 1.55);
    }

    /// Mouse-wheel zoom (`scroll` in points, positive = zoom in).
    pub fn zoom(&mut self, scroll: f32) {
        let f = (-scroll * 0.002).exp();
        self.distance = (self.distance * f).clamp(self.radius * 0.05, self.radius * 200.0);
    }

    /// Moves by what the pointer does: turning at `speed` (1 = the model viewer's), panning as [`Orbit::pan`]. Whether
    /// anything changed.
    pub fn apply(&mut self, p: &Pointer, speed: f32, size: f32) -> bool {
        if p.turning {
            self.rotate(p.drag.x * speed, p.drag.y * speed);
        }
        if p.panning {
            self.pan(p.drag.x, p.drag.y, size);
        }
        if p.scroll != 0.0 {
            self.zoom(p.scroll);
        }
        p.turning || p.panning || p.scroll != 0.0
    }

    /// Turns with the arrow keys (left and right as a drag does, up to look from higher up) and zooms with + and -, while the
    /// view has the keyboard: after a click on it, or by the Tab key.
    pub fn apply_keys(&mut self, ui: &egui::Ui, response: &egui::Response) -> Keys {
        use egui::Key;
        if response.is_pointer_button_down_on() {
            response.request_focus();
        }
        if !response.has_focus() {
            return Keys::default();
        }
        // Else the arrow keys move the focus away.
        let arrows = egui::EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, arrows));
        let (right, up, closer, dt) = ui.input(|i| {
            // Ctrl and + or - change the size of the whole window's contents.
            let free = !(i.modifiers.command || i.modifiers.ctrl || i.modifiers.alt);
            let down = |k| free && (i.key_down(k) || i.key_pressed(k));
            let axis = |plus, minus| f32::from(i8::from(plus) - i8::from(minus));
            (
                axis(down(Key::ArrowRight), down(Key::ArrowLeft)),
                axis(down(Key::ArrowUp), down(Key::ArrowDown)),
                // + is on the key of = on some keyboards.
                axis(down(Key::Plus) || down(Key::Equals), down(Key::Minus)),
                i.stable_dt.clamp(0.0, 0.1),
            )
        });
        let used = Keys {
            turned: right != 0.0 || up != 0.0,
            zoomed: closer != 0.0,
        };
        if used.turned {
            let pixels = KEY_TURN * dt / RADIANS_PER_PIXEL;
            self.rotate(right * pixels, up * pixels);
        }
        if used.zoomed {
            self.zoom(closer * KEY_ZOOM * dt * PINCH_AS_WHEEL);
        }
        if used != Keys::default() {
            ui.ctx().request_repaint();
        }
        used
    }

    /// Pan by a drag of (dx, dy) pixels: the target follows the cursor. `size`: how many pixels of the view the field of
    /// view spans, its height, or its shorter side with [`Orbit::camera_for`].
    pub fn pan(&mut self, dx: f32, dy: f32, size: f32) {
        let b = self.back();
        let right = normalize(cross([0.0, 1.0, 0.0], b));
        let up = cross(b, right);
        let per_px = 2.0 * self.distance * (self.fov_y * 0.5).tan() / size.max(1.0);
        for i in 0..3 {
            self.target[i] += (-dx * right[i] + dy * up[i]) * per_px;
        }
    }

    /// The renderer's camera for a view `aspect` times as wide as high: in one that is higher than wide, what was fitted
    /// fits its width.
    pub fn camera_for(&self, aspect: f32) -> Camera {
        let mut c = self.camera();
        if aspect < 1.0 {
            c.fov_y = 2.0 * ((self.fov_y * 0.5).tan() / aspect.max(0.02)).atan();
        }
        c
    }

    /// The renderer's camera, its field of view spanning the view's height.
    pub fn camera(&self) -> Camera {
        let near = (self.distance - 4.0 * self.radius)
            .max(self.distance * 0.01)
            .max(1e-3);
        Camera {
            eye: self.eye(),
            target: self.target,
            up: [0.0, 1.0, 0.0],
            fov_y: self.fov_y,
            near,
            far: self.distance + 4.0 * self.radius + 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_centres_and_frames() {
        let o = Orbit::fitted(Some(([-1.0, 0.0, -2.0], [1.0, 2.0, 2.0])));
        assert_eq!(o.target, [0.0, 1.0, 0.0]);
        let r = (4.0f32 + 4.0 + 16.0).sqrt() * 0.5;
        assert!((o.radius - r).abs() < 1e-5);
        assert!(o.distance > r);
        let c = o.camera();
        assert!(c.near > 0.0 && c.far > o.distance + o.radius);
    }

    #[test]
    fn a_fitted_box_is_in_view_whatever_the_views_shape() {
        use tmds_render::math::{look_at, mul4, perspective, transform_point};
        let (lo, hi) = ([-16.0f32, 0.0, -16.0], [16.0f32, 8.0, 48.0]);
        let o = Orbit::fitted(Some((lo, hi)));
        for aspect in [0.2, 0.35, 0.8, 1.0, 1.7, 4.0] {
            let c = o.camera_for(aspect);
            let m = mul4(
                &look_at(c.eye, c.target, c.up),
                &perspective(c.fov_y, aspect, c.near, c.far),
            );
            let mut reach = [0.0f32; 2];
            for i in 0..8 {
                let p = std::array::from_fn(|k| if i >> k & 1 != 0 { hi[k] } else { lo[k] });
                let q = transform_point(p, &m);
                for k in 0..2 {
                    reach[k] = reach[k].max((q[k] / q[3]).abs());
                }
            }
            assert!(reach[0] < 1.0 && reach[1] < 1.0, "{aspect}: {reach:?}");
            assert!(reach[0] > 0.6 || reach[1] > 0.4, "{aspect}: {reach:?}");
        }
        // The point under the pointer stays there: a drag across the shorter side moves the target by what that shows.
        let mut o = Orbit::fitted(None);
        let before = o.target;
        o.pan(300.0, 0.0, 300.0);
        let moved = tmds_render::math::length(sub(o.target, before));
        let shown = 2.0 * o.distance * (o.fov_y * 0.5).tan();
        assert!((moved / shown - 1.0).abs() < 1e-3, "{moved} {shown}");
    }

    #[test]
    fn a_pinch_zooms_by_its_factor() {
        let mut o = Orbit::fitted(None);
        let d = o.distance;
        o.zoom(2f32.ln() * PINCH_AS_WHEEL);
        assert!((d / o.distance - 2.0).abs() < 1e-3);
    }

    #[test]
    fn controls_stay_bounded() {
        let mut o = Orbit::fitted(None);
        o.rotate(0.0, 10_000.0);
        assert!(o.pitch <= 1.55);
        let d = o.distance;
        o.zoom(1e6);
        assert!(o.distance >= o.radius * 0.05 && o.distance < d);
        let t = o.target;
        o.pan(10.0, 0.0, 100.0);
        assert_ne!(o.target, t);
        o.reset(None);
        assert_eq!((o.yaw, o.pitch), (DEFAULT_YAW, DEFAULT_PITCH));
    }
}
