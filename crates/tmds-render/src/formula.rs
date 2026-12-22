//! CPU reference of every formula the shader uses, written from `docs/formats/nds-3d.md`. The WGSL
//! in `shader.wgsl` mirrors these function by function (same names in comments); the unit tests
//! check them against hand-worked values.

use crate::math::{Mat3, Mat4, dot, extend3, mul4, scale4};
use crate::model::{PrimitiveKind, Rgb5};

// --- tables the game builds ---------------------------------------------------------------------

/// The game's shininess table (`GraphicsManager::initialize`, `graphics_manager.cpp:427-438`):
/// entry i < 127 starts from x = 2i + 1 and is multiplied by x and shifted right by 8, eight
/// times, truncating to 16 bits each step; entry 127 is 255.
#[must_use]
pub fn game_shininess_table() -> [u8; 128] {
    let mut table = [0u8; 128];
    for (i, entry) in table.iter_mut().enumerate().take(127) {
        let x = (2 * i + 1) as u32;
        let mut power = x;
        for _ in 0..8 {
            power = ((power * x) >> 8) & 0xFFFF;
        }
        *entry = power as u8;
    }
    table[127] = 0xFF;
    table
}

/// The game's fog table (`graphics_manager.cpp:439-443`): entry i = 4·i.
#[must_use]
pub fn game_fog_table() -> [u8; 32] {
    std::array::from_fn(|i| (4 * i) as u8)
}

// --- lighting (§5) -----------------------------------------------------------------------------

/// The material inputs of the lighting equation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightingMaterial {
    /// Diffuse.
    pub diffuse: Rgb5,
    /// Ambient.
    pub ambient: Rgb5,
    /// Specular.
    pub specular: Rgb5,
    /// Emission.
    pub emission: Rgb5,
    /// Enabled lights (bits 0-3).
    pub light_mask: u8,
    /// `SPE_EMI` bit 15.
    pub shininess_table: bool,
}

/// Shininess table lookup: `table[clamp(floor(s·128), 0, 127)] / 256` (§5). Shader: `shine_lookup`.
#[must_use]
pub fn shininess_lookup(s: f32, table: &[u8; 128]) -> f32 {
    let i = (s * 128.0).floor().clamp(0.0, 127.0) as usize;
    f32::from(table[i]) / 256.0
}

/// Diffuse level `d = clamp(−L·N, 0, 1)` and shininess level `s = clamp((−H·N)², 0, 1)` with
/// `H = (L + (0, 0, −1)) / 2` and `−H·N < 0` counted as 0 (§5). Shader: `light_levels`.
#[must_use]
pub fn light_levels(l: [f32; 3], n: [f32; 3]) -> (f32, f32) {
    let d = (-dot(l, n)).clamp(0.0, 1.0);
    let h = [l[0] * 0.5, l[1] * 0.5, (l[2] - 1.0) * 0.5];
    let hn = (-dot(h, n)).max(0.0);
    let s = (hn * hn).clamp(0.0, 1.0);
    (d, s)
}

/// The vertex colour of a lit vertex (§5): per channel
/// `min(31, E + Σ (Lc·S·s + Lc·D·d + Lc·A) / 32)`, truncated to an integer. `n` is the normal in
/// view space (transformed by the vector matrix, not renormalised); `lights` holds each light's
/// view-space direction and colour. Shader: `light_vertex`.
#[must_use]
pub fn light_vertex(
    n: [f32; 3],
    lights: &[([f32; 3], Rgb5); 4],
    mat: &LightingMaterial,
    table: &[u8; 128],
) -> Rgb5 {
    let e = mat.emission.to_array().map(f32::from);
    let mut c = e;
    for (i, (dir, color)) in lights.iter().enumerate() {
        if mat.light_mask & (1 << i) == 0 {
            continue;
        }
        let (d, mut s) = light_levels(*dir, n);
        if mat.shininess_table {
            s = shininess_lookup(s, table);
        }
        let lc = color.to_array();
        let sp = mat.specular.to_array();
        let df = mat.diffuse.to_array();
        let am = mat.ambient.to_array();
        for ch in 0..3 {
            let l = f32::from(lc[ch]);
            c[ch] +=
                (l * f32::from(sp[ch]) * s + l * f32::from(df[ch]) * d + l * f32::from(am[ch]))
                    / 32.0;
        }
    }
    let q = |v: f32| v.min(31.0).floor().max(0.0) as u8;
    Rgb5::new(q(c[0]), q(c[1]), q(c[2]))
}

// --- texture blending (§7.4) -------------------------------------------------------------------

/// 5-bit to 6-bit colour expansion: `2c + 1` if c > 0, else 0. Shader: `expand6`.
#[must_use]
pub const fn expand6(c5: u8) -> u8 {
    if c5 == 0 { 0 } else { 2 * c5 + 1 }
}

/// Modulate, one RGB channel: `((Ct+1)(Cv+1) − 1) / 64` on 6-bit values.
#[must_use]
pub const fn modulate_rgb(t6: u8, v6: u8) -> u8 {
    (((t6 as u32 + 1) * (v6 as u32 + 1) - 1) / 64) as u8
}

/// Modulate alpha: `((At+1)(Av+1) − 1) / 32` on 5-bit values.
#[must_use]
pub const fn modulate_alpha(ta: u8, va: u8) -> u8 {
    (((ta as u32 + 1) * (va as u32 + 1) - 1) / 32) as u8
}

/// Decal, one RGB channel (6-bit colours, 5-bit texel alpha): `(Ct·At + Cv·(31 − At)) / 32`,
/// `At = 0` → Cv, `At = 31` → Ct.
#[must_use]
pub const fn decal_rgb(t6: u8, v6: u8, ta: u8) -> u8 {
    match ta {
        0 => v6,
        31.. => t6,
        _ => ((t6 as u32 * ta as u32 + v6 as u32 * (31 - ta as u32)) / 32) as u8,
    }
}

/// How a pixel's texel and vertex colour combine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combine {
    /// Untextured: vertex colour and polygon alpha.
    Untextured,
    /// Modulate (also used by toon mode).
    Modulate,
    /// Decal.
    Decal,
}

/// The pixel colour (6-bit RGB) and alpha (5-bit) from the texel (5-bit RGBA), the vertex colour
/// (5-bit) and the polygon alpha (§7.4). Shader: `combine`.
#[must_use]
pub fn combine(
    mode: Combine,
    texel: Rgb5,
    texel_alpha: u8,
    vertex: Rgb5,
    poly_alpha: u8,
) -> ([u8; 3], u8) {
    let v6 = vertex.to_array().map(expand6);
    let t6 = texel.to_array().map(expand6);
    match mode {
        Combine::Untextured => (v6, poly_alpha),
        Combine::Modulate => (
            std::array::from_fn(|i| modulate_rgb(t6[i], v6[i])),
            modulate_alpha(texel_alpha, poly_alpha),
        ),
        Combine::Decal => (
            std::array::from_fn(|i| decal_rgb(t6[i], v6[i], texel_alpha)),
            poly_alpha,
        ),
    }
}

/// RGBA8 back to 5 bits: `round(c · 31 / 255)` (exact inverse of the usual 5→8 expansions).
/// Shader: `to5`.
#[must_use]
pub fn rgba8_to_5(c: u8) -> u8 {
    ((u32::from(c) * 31 + 127) / 255) as u8
}

// --- texture coordinates (§7.2, §7.3) -----------------------------------------------------------

/// Texel index on one axis (§7.2): repeat off clamps to the edge texel; repeat wraps; flip with
/// repeat mirrors every other repeat; flip without repeat has no effect. Shader: `wrap_texel`.
#[must_use]
pub fn wrap_texel(i: i32, size: i32, repeat: bool, flip: bool) -> i32 {
    let n = size.max(1);
    if !repeat {
        i.clamp(0, n - 1)
    } else if flip {
        let m = i.rem_euclid(2 * n);
        if m >= n { 2 * n - 1 - m } else { m }
    } else {
        i.rem_euclid(n)
    }
}

/// Texgen 1: `(S, T, 1/16, 1/16) · M` (§7.3), S and T in texels. Shader: in `texgen`.
#[must_use]
pub fn texgen_texcoord(st: [f32; 2], m: &Mat4) -> [f32; 2] {
    std::array::from_fn(|c| st[0] * m[0][c] + st[1] * m[1][c] + (m[2][c] + m[3][c]) / 16.0)
}

/// Texgen 2 and 3: `(v · M3x3) / 16 + (S, T)`, v = the normal or the vertex position as sent
/// (§7.3). Shader: in `texgen`.
#[must_use]
pub fn texgen_vector(v: [f32; 3], m: &Mat4, st: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|c| (v[0] * m[0][c] + v[1] * m[1][c] + v[2] * m[2][c]) / 16.0 + st[c])
}

/// The texture matrix after `ENVMAP` (§7.3, `sbc_tm.c:1839-1917` under the game's flush):
/// `C ← Scale(8w, −8h, 16) · C`, then `C ← VecMtx3x3 · C`, so the normal is first taken to view
/// space by the vector matrix, then scaled. `material` is the matrix the material loaded.
#[must_use]
pub fn envmap_matrix(orig_w: u32, orig_h: u32, vector_matrix: &Mat3, material: &Mat4) -> Mat4 {
    let s = scale4([8.0 * orig_w as f32, -8.0 * orig_h as f32, 16.0]);
    mul4(&extend3(vector_matrix), &mul4(&s, material))
}

/// ENVMAP's `TEXCOORD` (w/2, h/2).
#[must_use]
pub fn envmap_texcoord(orig_w: u32, orig_h: u32) -> [f32; 2] {
    [orig_w as f32 / 2.0, orig_h as f32 / 2.0]
}

// --- fog (§9) ----------------------------------------------------------------------------------

/// Fog density 0-128 at a depth (0-0x7FFF units): table[0] before `offset`; after it, entry
/// `(depth − offset) / (0x400 >> shift)` interpolated linearly with the next one; table[31] past
/// the end. Entries of 127 count as 128 (full fog). Shader: `fog_density`.
#[must_use]
pub fn fog_density(depth: f32, table: &[u8; 32], shift: u8, offset: u16) -> f32 {
    let entry = |i: usize| {
        let v = f32::from(table[i.min(31)]);
        if v >= 127.0 { 128.0 } else { v }
    };
    let step = f32::from(0x400u16 >> shift.min(10));
    let x = (depth - f32::from(offset)) / step;
    if x <= 0.0 {
        return entry(0);
    }
    let i = x.floor();
    if i >= 31.0 {
        return entry(31);
    }
    let i_us = i as usize;
    let f = x - i;
    entry(i_us) + (entry(i_us + 1) - entry(i_us)) * f
}

/// Blends one 6-bit channel towards the fog value: `(fog·d + c·(128 − d)) / 128`. Shader: in
/// `apply_fog`.
#[must_use]
pub fn fog_blend(c: f32, fog: f32, density: f32) -> f32 {
    (fog * density + c * (128.0 - density)) / 128.0
}

// --- primitive assembly (§3) -------------------------------------------------------------------

/// One DS polygon: 3 or 4 vertex indices (no allocation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Polygon {
    idx: [usize; 4],
    len: usize,
}

impl Polygon {
    /// The vertex indices in order.
    #[must_use]
    pub fn indices(&self) -> &[usize] {
        &self.idx[..self.len]
    }

    /// Its triangles (quads split along the v0–v2 diagonal), keeping the winding.
    pub fn triangles(&self) -> impl Iterator<Item = [usize; 3]> + '_ {
        (1..self.len - 1).map(|i| [self.idx[0], self.idx[i], self.idx[i + 1]])
    }

    /// Its outline edges, for the wireframe.
    pub fn edges(&self) -> impl Iterator<Item = [usize; 2]> + '_ {
        (0..self.len).map(|i| [self.idx[i], self.idx[(i + 1) % self.len]])
    }
}

/// Polygons of a primitive, in the DS's order and facing (§3): triangles take 3 vertices, quads
/// 4; triangle k of a strip uses k, k+1, k+2 with the first two swapped for odd k; a quad strip
/// forms (v0, v1, v3, v2), (v2, v3, v5, v4), …. Incomplete trailing polygons are dropped.
pub fn polygon_iter(kind: PrimitiveKind, vertex_count: usize) -> impl Iterator<Item = Polygon> {
    let n = vertex_count;
    let tri = |a, b, c| Polygon {
        idx: [a, b, c, 0],
        len: 3,
    };
    let quad = |a, b, c, d| Polygon {
        idx: [a, b, c, d],
        len: 4,
    };
    (0..polygon_count(kind, n)).map(move |k| match kind {
        PrimitiveKind::Triangles => tri(3 * k, 3 * k + 1, 3 * k + 2),
        PrimitiveKind::Quads => quad(4 * k, 4 * k + 1, 4 * k + 2, 4 * k + 3),
        PrimitiveKind::TriangleStrip if k % 2 == 1 => tri(k + 1, k, k + 2),
        PrimitiveKind::TriangleStrip => tri(k, k + 1, k + 2),
        PrimitiveKind::QuadStrip => quad(2 * k, 2 * k + 1, 2 * k + 3, 2 * k + 2),
    })
}

/// Number of polygons a primitive of `n` vertices forms (O(1)).
#[must_use]
pub fn polygon_count(kind: PrimitiveKind, n: usize) -> usize {
    match kind {
        PrimitiveKind::Triangles => n / 3,
        PrimitiveKind::Quads => n / 4,
        PrimitiveKind::TriangleStrip => n.saturating_sub(2),
        PrimitiveKind::QuadStrip => n.saturating_sub(2) / 2,
    }
}

/// Number of triangles drawn for a primitive of `n` vertices (quads split; O(1)).
#[must_use]
pub fn triangle_count(kind: PrimitiveKind, n: usize) -> usize {
    match kind {
        PrimitiveKind::Triangles | PrimitiveKind::TriangleStrip => polygon_count(kind, n),
        PrimitiveKind::Quads | PrimitiveKind::QuadStrip => 2 * polygon_count(kind, n),
    }
}

/// Number of wireframe edges (polygon outlines) for a primitive of `n` vertices (O(1)).
#[must_use]
pub fn edge_count(kind: PrimitiveKind, n: usize) -> usize {
    match kind {
        PrimitiveKind::Triangles | PrimitiveKind::TriangleStrip => {
            polygon_count(kind, n).saturating_mul(3)
        }
        PrimitiveKind::Quads | PrimitiveKind::QuadStrip => polygon_count(kind, n).saturating_mul(4),
    }
}

/// The vertex colour highlight shading modulates with: the hardware uses the red channel as a
/// grey level (and as the toon-table index), hw (nds-3d.md §8). Shader: in `fs_main`.
#[must_use]
pub const fn highlight_vertex(v: Rgb5) -> Rgb5 {
    Rgb5::gray(v.r)
}

// --- misc --------------------------------------------------------------------------------------

/// A light direction the way the game builds it from fx32 components: normalised (zero → (0, 0,
/// 1)), as `VEC_Normalize` / `setDirection` do. The fx16 truncation and 0.9 packing (§5) lose at
/// most 1/512 per component and are not modelled.
#[must_use]
pub fn fx_direction(x: i32, y: i32, z: i32) -> [f32; 3] {
    crate::math::normalize([x as f32, y as f32, z as f32])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{IDENTITY3, IDENTITY4};

    fn mat(
        diffuse: u8,
        ambient: u8,
        specular: u8,
        emission: u8,
        mask: u8,
        table: bool,
    ) -> LightingMaterial {
        LightingMaterial {
            diffuse: Rgb5::gray(diffuse),
            ambient: Rgb5::gray(ambient),
            specular: Rgb5::gray(specular),
            emission: Rgb5::gray(emission),
            light_mask: mask,
            shininess_table: table,
        }
    }

    fn one_light(dir: [f32; 3], color: u8) -> [([f32; 3], Rgb5); 4] {
        let off = ([0.0, 0.0, -1.0], Rgb5::BLACK);
        [(dir, Rgb5::gray(color)), off, off, off]
    }

    #[test]
    fn shininess_table_matches_the_game_loop() {
        let t = game_shininess_table();
        // i = 0: x = 1 → 1·1 >> 8 = 0.
        assert_eq!(t[0], 0);
        // i = 127 is set to 255.
        assert_eq!(t[127], 255);
        // i = 126: x = 253; the 8 steps by hand: 253·253 >> 8 = 250; 250·253 >> 8 = 247; 247·253 >> 8 = 244;
        // 244·253 >> 8 = 241; 241·253 >> 8 = 238; 238·253 >> 8 = 235; 235·253 >> 8 = 232;
        // 232·253 >> 8 = 229.
        assert_eq!(t[126], 229);
        // i = 64: x = 129; 129·129>>8 = 65; 65·129>>8 = 32; 32·129>>8 = 16; 16·129>>8 = 8;
        // 8·129>>8 = 4; 4·129>>8 = 2; 2·129>>8 = 1; 1·129>>8 = 0.
        assert_eq!(t[64], 0);
        // Monotonic.
        assert!(t.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn fog_table_is_a_ramp() {
        let t = game_fog_table();
        assert_eq!(t[0], 0);
        assert_eq!(t[1], 4);
        assert_eq!(t[31], 124);
    }

    #[test]
    fn light_levels_head_on() {
        // Light travelling into the screen, normal facing the viewer.
        let (d, s) = light_levels([0.0, 0.0, -1.0], [0.0, 0.0, 1.0]);
        assert_eq!((d, s), (1.0, 1.0));
        // Light from the side: d = 0; H = (−0.5, 0, −0.5), −H·N = 0.5, s = 0.25.
        let (d, s) = light_levels([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        assert_eq!((d, s), (0.0, 0.25));
        // Back-lit: clamped to 0.
        let (d, s) = light_levels([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]);
        assert_eq!((d, s), (0.0, 0.0));
    }

    #[test]
    fn light_vertex_hand_worked() {
        let table = game_shininess_table();
        // Lc = 10, D = 16, A = 2, S = 31, d = s = 1: (310 + 160 + 20) / 32 = 15.3 → 15.
        let c = light_vertex(
            [0.0, 0.0, 1.0],
            &one_light([0.0, 0.0, -1.0], 10),
            &mat(16, 2, 31, 0, 1, false),
            &table,
        );
        assert_eq!(c, Rgb5::gray(15));
        // Same with emission 3: 18.
        let c = light_vertex(
            [0.0, 0.0, 1.0],
            &one_light([0.0, 0.0, -1.0], 10),
            &mat(16, 2, 31, 3, 1, false),
            &table,
        );
        assert_eq!(c, Rgb5::gray(18));
        // Light masked off: emission only.
        let c = light_vertex(
            [0.0, 0.0, 1.0],
            &one_light([0.0, 0.0, -1.0], 10),
            &mat(16, 2, 31, 3, 2, false),
            &table,
        );
        assert_eq!(c, Rgb5::gray(3));
        // Saturation at 31.
        let c = light_vertex(
            [0.0, 0.0, 1.0],
            &one_light([0.0, 0.0, -1.0], 31),
            &mat(31, 31, 31, 31, 1, false),
            &table,
        );
        assert_eq!(c, Rgb5::WHITE);
        // Side light: d = 0, s = 0.25: (31·31·0.25 + 0 + 31·2)/32 = (240.25 + 62)/32 = 9.4 → 9.
        let c = light_vertex(
            [0.0, 0.0, 1.0],
            &one_light([1.0, 0.0, 0.0], 31),
            &mat(16, 2, 31, 0, 1, false),
            &table,
        );
        assert_eq!(c, Rgb5::gray(9));
        // With the table, s = 0.25 → index 32 → table[32] / 256. x = 65: 65·65>>8 = 16,
        // 16·65>>8 = 4, 4·65>>8 = 1, then 0: table[32] = 0, so the specular term vanishes:
        // 31·2/32 = 1.9 → 1.
        assert_eq!(game_shininess_table()[32], 0);
        let c = light_vertex(
            [0.0, 0.0, 1.0],
            &one_light([1.0, 0.0, 0.0], 31),
            &mat(16, 2, 31, 0, 1, true),
            &table,
        );
        assert_eq!(c, Rgb5::gray(1));
        // Head-on with the table: s = 1 → index 127 → 255/256:
        // (10·31·255/256 + 160 + 20)/32 = (308.79 + 180)/32 = 15.27 → 15.
        let c = light_vertex(
            [0.0, 0.0, 1.0],
            &one_light([0.0, 0.0, -1.0], 10),
            &mat(16, 2, 31, 0, 1, true),
            &table,
        );
        assert_eq!(c, Rgb5::gray(15));
    }

    #[test]
    fn shininess_index_clamps() {
        let mut t = [0u8; 128];
        t[0] = 7;
        t[127] = 200;
        assert_eq!(shininess_lookup(-1.0, &t), 7.0 / 256.0);
        assert_eq!(shininess_lookup(1.0, &t), 200.0 / 256.0);
        assert_eq!(shininess_lookup(0.999, &t), 200.0 / 256.0);
    }

    #[test]
    fn blend_hand_worked() {
        assert_eq!(expand6(0), 0);
        assert_eq!(expand6(1), 3);
        assert_eq!(expand6(31), 63);
        // Modulate white × white = white; black × white = black.
        assert_eq!(modulate_rgb(63, 63), 63);
        assert_eq!(modulate_rgb(0, 63), 0);
        // 6-bit 33 (5-bit 16) × 63: (34·64 − 1)/64 = 33.98 → 33.
        assert_eq!(modulate_rgb(33, 63), 33);
        // Alpha: 31 × 31 = 31; 31 × 15 = 15; texel alpha 0 → Av/32 → 0 for Av = 31.
        assert_eq!(modulate_alpha(31, 31), 31);
        assert_eq!(modulate_alpha(31, 15), 15);
        assert_eq!(modulate_alpha(0, 31), 0);
        // Decal: At = 0 → Cv, 31 → Ct, 16: (63·16 + 1·15)/32 = 31.97 → 31.
        assert_eq!(decal_rgb(63, 1, 0), 1);
        assert_eq!(decal_rgb(63, 1, 31), 63);
        assert_eq!(decal_rgb(63, 1, 16), 31);
        let (c, a) = combine(Combine::Decal, Rgb5::WHITE, 16, Rgb5::new(0, 0, 0), 4);
        // (63·16 + 0)/32 = 31.5 → 31.
        assert_eq!(c, [31, 31, 31]);
        assert_eq!(a, 4);
        let (c, a) = combine(
            Combine::Untextured,
            Rgb5::BLACK,
            0,
            Rgb5::new(31, 16, 0),
            20,
        );
        assert_eq!(c, [63, 33, 0]);
        assert_eq!(a, 20);
    }

    #[test]
    fn rgba8_roundtrip() {
        for c5 in 0..32u8 {
            let c8 = (c5 << 3) | (c5 >> 2);
            assert_eq!(rgba8_to_5(c8), c5);
            let r8 = ((u32::from(c5) * 255 + 15) / 31) as u8;
            assert_eq!(rgba8_to_5(r8), c5);
        }
    }

    #[test]
    fn wrapping() {
        // Clamp.
        assert_eq!(wrap_texel(-3, 8, false, false), 0);
        assert_eq!(wrap_texel(9, 8, false, false), 7);
        // Flip without repeat: no effect.
        assert_eq!(wrap_texel(9, 8, false, true), 7);
        // Repeat.
        assert_eq!(wrap_texel(9, 8, true, false), 1);
        assert_eq!(wrap_texel(-1, 8, true, false), 7);
        // Mirror: 8 → 7, 15 → 0, 16 → 0, −1 → 0.
        assert_eq!(wrap_texel(8, 8, true, true), 7);
        assert_eq!(wrap_texel(15, 8, true, true), 0);
        assert_eq!(wrap_texel(16, 8, true, true), 0);
        assert_eq!(wrap_texel(-1, 8, true, true), 0);
    }

    #[test]
    fn envmap_sphere_map() {
        // §7.3: s = w/2 + w/2·Nx, t = h/2 − h/2·Ny (view-space N).
        let m = envmap_matrix(64, 32, &IDENTITY3, &IDENTITY4);
        let st0 = envmap_texcoord(64, 32);
        assert_eq!(texgen_vector([1.0, 0.0, 0.0], &m, st0), [64.0, 16.0]);
        assert_eq!(texgen_vector([0.0, 1.0, 0.0], &m, st0), [32.0, 0.0]);
        assert_eq!(texgen_vector([0.0, 0.0, 1.0], &m, st0), [32.0, 16.0]);
        // The vector matrix applies first: a 90° turn about Z maps (1,0,0) to (0,1,0).
        let rz = [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        let m = envmap_matrix(64, 32, &rz, &IDENTITY4);
        assert_eq!(texgen_vector([1.0, 0.0, 0.0], &m, st0), [32.0, 0.0]);
    }

    #[test]
    fn texgen_texcoord_scale_only() {
        // §7.3 scale-only case: S′ = S·sS, T′ = T·sT + (1 − sT)·h. With the 1/16 weight of rows
        // 2-3, a matrix with translation row (0, 16·(1 − sT)·h) gives exactly that.
        let (ss, st, h) = (2.0, 2.0, 32.0);
        let mut m = IDENTITY4;
        m[0][0] = ss;
        m[1][1] = st;
        m[3][1] = 16.0 * (1.0 - st) * h;
        m[2][2] = 0.0;
        assert_eq!(texgen_texcoord([3.0, 5.0], &m), [6.0, 10.0 - 32.0]);
    }

    #[test]
    fn fog_hand_worked() {
        let t = game_fog_table();
        // Race: shift 1 (step 0x200), offset 0x60.
        assert_eq!(fog_density(0.0, &t, 1, 0x60), 0.0);
        // One entry past the offset: entry 1 = 4.
        assert_eq!(fog_density(f32::from(0x60u16 + 0x200), &t, 1, 0x60), 4.0);
        // Half way between entries 2 and 3: 10.
        assert_eq!(fog_density(f32::from(0x60u16 + 0x500), &t, 1, 0x60), 10.0);
        // Past the table: entry 31 = 124.
        assert_eq!(fog_density(32767.0, &t, 1, 0x60), 124.0);
        // 127 counts as 128.
        let full = [127u8; 32];
        assert_eq!(fog_density(32767.0, &full, 1, 0), 128.0);
        assert_eq!(fog_blend(10.0, 50.0, 64.0), 30.0);
    }

    fn polys(kind: PrimitiveKind, n: usize) -> Vec<Vec<usize>> {
        polygon_iter(kind, n)
            .map(|p| p.indices().to_vec())
            .collect()
    }

    #[test]
    fn primitive_assembly() {
        assert_eq!(
            polys(PrimitiveKind::Triangles, 7),
            vec![vec![0, 1, 2], vec![3, 4, 5]]
        );
        assert_eq!(
            polys(PrimitiveKind::Quads, 8),
            vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7]]
        );
        assert_eq!(
            polys(PrimitiveKind::TriangleStrip, 5),
            vec![vec![0, 1, 2], vec![2, 1, 3], vec![2, 3, 4]]
        );
        assert_eq!(
            polys(PrimitiveKind::QuadStrip, 6),
            vec![vec![0, 1, 3, 2], vec![2, 3, 5, 4]]
        );
        assert!(polys(PrimitiveKind::QuadStrip, 3).is_empty());
        let q = polygon_iter(PrimitiveKind::QuadStrip, 4)
            .next()
            .expect("one quad");
        assert_eq!(
            q.triangles().collect::<Vec<_>>(),
            vec![[0, 1, 3], [0, 3, 2]]
        );
        let t = polygon_iter(PrimitiveKind::Triangles, 3)
            .next()
            .expect("one triangle");
        assert_eq!(t.edges().collect::<Vec<_>>(), vec![[0, 1], [1, 2], [2, 0]]);
    }

    #[test]
    fn closed_form_counts_match_assembly() {
        for kind in [
            PrimitiveKind::Triangles,
            PrimitiveKind::Quads,
            PrimitiveKind::TriangleStrip,
            PrimitiveKind::QuadStrip,
        ] {
            for n in 0..40 {
                let p: Vec<Polygon> = polygon_iter(kind, n).collect();
                assert_eq!(polygon_count(kind, n), p.len(), "{kind:?} {n}");
                let tris: usize = p.iter().map(|p| p.triangles().count()).sum();
                assert_eq!(triangle_count(kind, n), tris, "{kind:?} {n}");
                let edges: usize = p.iter().map(|p| p.edges().count()).sum();
                assert_eq!(edge_count(kind, n), edges, "{kind:?} {n}");
                assert!(p.iter().flat_map(|p| p.indices().iter()).all(|&i| i < n));
            }
        }
        // Closed form: a huge count is computed without iterating.
        assert_eq!(
            triangle_count(PrimitiveKind::TriangleStrip, usize::MAX),
            usize::MAX - 2
        );
        assert_eq!(
            edge_count(PrimitiveKind::TriangleStrip, usize::MAX),
            usize::MAX
        );
    }

    #[test]
    fn highlight_uses_the_red_channel_as_grey() {
        assert_eq!(highlight_vertex(Rgb5::new(20, 3, 9)), Rgb5::gray(20));
    }

    #[test]
    fn fx_colour_conversion() {
        // Car viewer lights (§10.3): 0xFD7, 0xFAE → 30; 0x59A → 10; FxColor default 0x1000 → 31.
        assert_eq!(Rgb5::from_fx(0xFD7, 0xFAE, 0xFAE), Rgb5::gray(30));
        assert_eq!(Rgb5::from_fx(0x59A, 0x59A, 0x59A), Rgb5::gray(10));
        assert_eq!(Rgb5::from_fx(0x1000, 0x1000, 0x1000), Rgb5::WHITE);
        // Car viewer slot 0: 0x148 → 2, 0x852 → 16.
        assert_eq!(Rgb5::from_fx(0x148, 0x852, 0), Rgb5::new(2, 16, 0));
    }
}
