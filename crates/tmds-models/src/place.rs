//! Where things are: the game's matrices as the renderer has them, and boxes around models.

use tmds_core::tracks::Mtx43;
use tmds_render::ModelTransform;

/// World bounds (min, max).
pub type Bounds = ([f32; 3], [f32; 3]);

pub(crate) fn fx(v: i32) -> f32 {
    v as f32 / 4096.0
}

pub(crate) fn fx3(v: [i32; 3]) -> [f32; 3] {
    v.map(fx)
}

/// A game matrix as the renderer's transform (rows 0-2, then the translation; scale 1).
pub fn transform(m: &Mtx43) -> ModelTransform {
    ModelTransform {
        rotation: [fx3(m.m[0]), fx3(m.m[1]), fx3(m.m[2])],
        translation: fx3(m.m[3]),
        scale: [1.0; 3],
        swap_culling: false,
    }
}

/// `v · Scale · R + t`.
pub fn apply(t: &ModelTransform, v: [f32; 3]) -> [f32; 3] {
    let v: [f32; 3] = std::array::from_fn(|k| v[k] * t.scale[k]);
    let r = t.rotation;
    std::array::from_fn(|j| v[0] * r[0][j] + v[1] * r[1][j] + v[2] * r[2][j] + t.translation[j])
}

/// Adds a point to a box.
pub fn extend(b: &mut Option<Bounds>, p: [f32; 3]) {
    let (lo, hi) = b.get_or_insert((p, p));
    for k in 0..3 {
        lo[k] = lo[k].min(p[k]);
        hi[k] = hi[k].max(p[k]);
    }
}

/// The eight corners of a box.
pub fn corners((lo, hi): Bounds) -> [[f32; 3]; 8] {
    std::array::from_fn(|i| std::array::from_fn(|k| if i >> k & 1 != 0 { hi[k] } else { lo[k] }))
}

/// Adds a model's box, moved by `t`, to `b`.
pub fn extend_box(b: &mut Option<Bounds>, model: Bounds, t: &ModelTransform) {
    for c in corners(model) {
        extend(b, apply(t, c));
    }
}
