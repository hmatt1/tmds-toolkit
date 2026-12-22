//! Orbit camera for the model viewer: yaw/pitch around a target, distance, fit to bounds.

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
    pub fov_y: f32,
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
        self.yaw -= dx * 0.01;
        self.pitch = (self.pitch + dy * 0.01).clamp(-1.55, 1.55);
    }

    /// Mouse-wheel zoom (`scroll` in points, positive = zoom in).
    pub fn zoom(&mut self, scroll: f32) {
        let f = (-scroll * 0.002).exp();
        self.distance = (self.distance * f).clamp(self.radius * 0.05, self.radius * 200.0);
    }

    /// Pan by a drag of (dx, dy) pixels in a view `height` pixels tall: the target follows the cursor.
    pub fn pan(&mut self, dx: f32, dy: f32, height: f32) {
        let b = self.back();
        let right = normalize(cross([0.0, 1.0, 0.0], b));
        let up = cross(b, right);
        let per_px = 2.0 * self.distance * (self.fov_y * 0.5).tan() / height.max(1.0);
        for i in 0..3 {
            self.target[i] += (-dx * right[i] + dy * up[i]) * per_px;
        }
    }

    /// The renderer's camera.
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
