//! **The only fixed-point → `f32` conversions** of the model decoder, for renderers. Everything else in
//! [`super`] keeps the DS's integer formats. Matrices use the DS's row-vector convention: a point is
//! `[x, y, z, 1] · M` with the translation in the fourth row (nds-3d.md §4.1).

use super::model::{MatrixOp, Model, Node, NodeRotation};

/// fx32 (1.19.12) → f32.
pub fn fx32(v: i32) -> f32 {
    v as f32 / 4096.0
}

/// fx16 (1.3.12) → f32.
pub fn fx16(v: i16) -> f32 {
    f32::from(v) / 4096.0
}

/// A vertex position (fx16 ×3) → f32 ×3 (model units before POSSCALE).
pub fn position(p: [i16; 3]) -> [f32; 3] {
    p.map(fx16)
}

/// A NORMAL value (signed 0.9 ×3) → f32 ×3 (not renormalised).
pub fn normal(n: [i16; 3]) -> [f32; 3] {
    n.map(|v| f32::from(v) / 512.0)
}

/// A TEXCOORD value (1.11.4 ×2) → texels.
pub fn texcoord(t: [i16; 2]) -> [f32; 2] {
    t.map(|v| f32::from(v) / 16.0)
}

/// `GXRgb` → RGB in 0..=1 (channel / 31).
pub fn rgb5(c: u16) -> [f32; 3] {
    [c & 31, (c >> 5) & 31, (c >> 10) & 31].map(|v| f32::from(v) / 31.0)
}

/// 4×4 identity.
pub const IDENTITY: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// `a · b` (row-vector convention: `a` applies first).
pub fn mul(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0; 4]; 4];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// A node's transform under scaling rule 0 (`NNSi_G3dSendJointSRTBasic`, nds-3d.md §4.2): `Scale(S) · [R | T]`,
/// i.e. scale first, then rotation, then translation.
pub fn node_matrix(node: &Node) -> [[f32; 4]; 4] {
    let r = match node.rot {
        NodeRotation::Identity => [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        _ => node.rot.matrix().map(fx32),
    };
    let t = node.trans.map(|t| t.map(fx32)).unwrap_or([0.0; 3]);
    let s = node.scale.map(|(s, _)| s.map(fx32)).unwrap_or([1.0; 3]);
    [
        [s[0] * r[0], s[0] * r[1], s[0] * r[2], 0.0],
        [s[1] * r[3], s[1] * r[4], s[1] * r[5], 0.0],
        [s[2] * r[6], s[2] * r[7], s[2] * r[8], 0.0],
        [t[0], t[1], t[2], 1.0],
    ]
}

/// The model-space matrix of a draw: the product of its [`MatrixOp`]s, each applying before the earlier ones
/// (`C ← N · C`). Operations that need run-time state (billboards, NODEMIX, unknown restores) count as identity;
/// the second value says whether any occurred.
pub fn draw_matrix(model: &Model, ops: &[MatrixOp]) -> ([[f32; 4]; 4], bool) {
    let mut c = IDENTITY;
    let mut approximate = false;
    for op in ops {
        let n = match op {
            MatrixOp::Node(i) => match model.nodes.get(usize::from(*i)) {
                Some(node) => node_matrix(node),
                None => {
                    approximate = true;
                    IDENTITY
                }
            },
            MatrixOp::Scale(s) => {
                let s = fx32(*s);
                [
                    [s, 0.0, 0.0, 0.0],
                    [0.0, s, 0.0, 0.0],
                    [0.0, 0.0, s, 0.0],
                    [0.0, 0.0, 0.0, 1.0],
                ]
            }
            MatrixOp::Billboard { .. } | MatrixOp::NodeMix { .. } | MatrixOp::RestoreUnknown(_) => {
                approximate = true;
                IDENTITY
            }
        };
        c = mul(&n, &c);
    }
    (c, approximate)
}

/// An fx32 4×4 (row-major `_00.._33`) → f32.
pub fn mtx44(m: &[i32; 16]) -> [[f32; 4]; 4] {
    let mut out = [[0.0; 4]; 4];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = fx32(m[4 * i + j]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        assert_eq!(fx32(0x1000), 1.0);
        assert_eq!(fx16(-0x800), -0.5);
        assert_eq!(normal([511, -512, 0]), [511.0 / 512.0, -1.0, 0.0]);
        assert_eq!(texcoord([16, -8]), [1.0, -0.5]);
        assert_eq!(rgb5(0x7FFF), [1.0, 1.0, 1.0]);
    }
}
