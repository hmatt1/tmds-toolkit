//! Small matrix helpers in the DS convention (`nds-3d.md` §4.1): row vectors, a point is `v · M`,
//! translation in the fourth row, and `a · b` applies `a` first.
//!
//! Stored row-major (`m[row][col]`). Uploaded unchanged to WGSL, where the shader computes `m * v`:
//! WGSL reads the rows as columns, so `m * v` there is `v · M` here.

/// 4×4 matrix, row-major, row-vector convention.
pub type Mat4 = [[f32; 4]; 4];
/// 3×3 matrix, row-major, row-vector convention (directions: normals, light vectors).
pub type Mat3 = [[f32; 3]; 3];

/// The identity 4×4.
pub const IDENTITY4: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// The identity 3×3.
pub const IDENTITY3: Mat3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// `a · b` (apply `a`, then `b`).
#[must_use]
pub fn mul4(a: &Mat4, b: &Mat4) -> Mat4 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

/// `a · b` for 3×3.
#[must_use]
pub fn mul3(a: &Mat3, b: &Mat3) -> Mat3 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

/// `v · m` for a point (w = 1).
#[must_use]
pub fn transform_point(v: [f32; 3], m: &Mat4) -> [f32; 4] {
    std::array::from_fn(|c| v[0] * m[0][c] + v[1] * m[1][c] + v[2] * m[2][c] + m[3][c])
}

/// `v · m` for a direction.
#[must_use]
pub fn transform_dir(v: [f32; 3], m: &Mat3) -> [f32; 3] {
    std::array::from_fn(|c| v[0] * m[0][c] + v[1] * m[1][c] + v[2] * m[2][c])
}

/// The upper-left 3×3 of a 4×4.
#[must_use]
pub fn upper3(m: &Mat4) -> Mat3 {
    std::array::from_fn(|r| std::array::from_fn(|c| m[r][c]))
}

/// A 3×3 placed in a 4×4 (no translation).
#[must_use]
pub fn extend3(m: &Mat3) -> Mat4 {
    let mut out = IDENTITY4;
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = m[r][c];
        }
    }
    out
}

/// Scale matrix.
#[must_use]
pub fn scale4(s: [f32; 3]) -> Mat4 {
    let mut m = IDENTITY4;
    m[0][0] = s[0];
    m[1][1] = s[1];
    m[2][2] = s[2];
    m
}

/// Translation matrix.
#[must_use]
pub fn translate4(t: [f32; 3]) -> Mat4 {
    let mut m = IDENTITY4;
    m[3][0] = t[0];
    m[3][1] = t[1];
    m[3][2] = t[2];
    m
}

/// Rotation about Y by `angle` radians, as `MTX_RotY43` builds it (row 0 = (c, 0, −s),
/// row 2 = (s, 0, c)).
#[must_use]
pub fn rot_y3(angle: f32) -> Mat3 {
    let (s, c) = angle.sin_cos();
    [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]]
}

/// Rotation about Y from a sine and cosine in fx32 (1.0 = 4096), as `MTX_RotY43(m, sin, cos)` builds it
/// (row 0 = (c, 0, −s), row 2 = (s, 0, c)). The game takes both from the NitroSDK sine table
/// (`docs/formats/tracks.md` §3.2), so a quarter turn is (4096, 6), not (4096, 0); the caller passes the
/// table's pair.
#[must_use]
pub fn rot_y_fx(sin: i32, cos: i32) -> Mat3 {
    let s = sin as f32 / 4096.0;
    let c = cos as f32 / 4096.0;
    [[c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]]
}

/// Dot product.
#[must_use]
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Cross product.
#[must_use]
pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `a − b`.
#[must_use]
pub fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Length.
#[must_use]
pub fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

/// Unit vector; the zero vector maps to (0, 0, 1) as the game's `setDirection` does
/// (`vehicle_select.cpp:139-150`).
#[must_use]
pub fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = length(a);
    if l > 0.0 && l.is_finite() {
        [a[0] / l, a[1] / l, a[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Camera matrix as `NNS_G3dGlbLookAt` / `MTX_LookAt` build it: world → view, the camera looks
/// down −Z, +Y up. Rows 0-2 hold the camera axes as columns; row 3 the translation.
#[must_use]
pub fn look_at(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> Mat4 {
    let z = normalize(sub(eye, target));
    let x = normalize(cross(up, z));
    let y = cross(z, x);
    [
        [x[0], y[0], z[0], 0.0],
        [x[1], y[1], z[1], 0.0],
        [x[2], y[2], z[2], 0.0],
        [-dot(x, eye), -dot(y, eye), -dot(z, eye), 1.0],
    ]
}

/// Right-handed perspective into wgpu clip space (depth 0..1), row-vector form:
/// `clip = v_view · P`, `clip.w = −z_view`.
#[must_use]
pub fn perspective(fovy: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fovy * 0.5).tan();
    let r = far / (near - far);
    [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, r, -1.0],
        [0.0, 0.0, r * near, 0.0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn row_vector_order() {
        // Scale then translate: (1,1,1) → (2,2,2) → (12,2,2).
        let m = mul4(&scale4([2.0; 3]), &translate4([10.0, 0.0, 0.0]));
        let p = transform_point([1.0, 1.0, 1.0], &m);
        assert_eq!(p, [12.0, 2.0, 2.0, 1.0]);
    }

    #[test]
    fn look_at_maps_target_to_minus_z() {
        let v = look_at([0.0, 0.0, 5.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let p = transform_point([0.0, 0.0, 0.0], &v);
        assert!(close(p[0], 0.0) && close(p[1], 0.0) && close(p[2], -5.0));
        let q = transform_point([1.0, 0.0, 0.0], &v);
        assert!(close(q[0], 1.0));
    }

    #[test]
    fn perspective_depth_range() {
        let p = perspective(1.0, 1.0, 1.0, 100.0);
        let near = transform_point([0.0, 0.0, -1.0], &p);
        let far = transform_point([0.0, 0.0, -100.0], &p);
        assert!(close(near[2] / near[3], 0.0));
        assert!(close(far[2] / far[3], 1.0));
    }

    #[test]
    fn rot_y_matches_mtx_roty43() {
        let r = rot_y3(std::f32::consts::FRAC_PI_2);
        let v = transform_dir([1.0, 0.0, 0.0], &r);
        assert!(close(v[0], 0.0) && close(v[2], -1.0));
    }
}
