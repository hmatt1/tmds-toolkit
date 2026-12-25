//! fx32 arithmetic exactly as NitroSDK and the game do it (`docs/formats/tracks.md` §3.1, §3.2, §5.3). fx32 is
//! 20.12 fixed point (`1.0 = 4096`); "raw" is the `i32`. Every function here is total: overflow wraps the way the
//! ARM code does (64-bit products, truncating casts), and a division by zero or a table index outside the sine
//! table is a `None`, never a panic.

/// `FX32_ONE`.
pub const ONE: i32 = 0x1000;
/// 2π in fx32 radians, the modulus of the angle helpers.
pub const TWO_PI: i32 = 0x6488;
/// Entries of `FX_SinCosTable_`.
pub const SIN_COS_ENTRIES: usize = 4096;
/// SHA-1 of the generated table as the ROM stores it (4096 × (s16 sin, s16 cos), little endian). The ROM test
/// compares the ROM's `FX_SinCosTable_` with the generated one byte for byte.
pub const SIN_COS_TABLE_SHA1_HEX: &str = "18b7e1baae69ac1be13a4edcd7805f2943c6847e";

/// `FX_Mul` / `FX_MulInline`: `(a·b + 0x800) >> 12` in 64 bits, truncated to 32.
pub fn mul(a: i32, b: i32) -> i32 {
    ((i64::from(a) * i64::from(b) + 0x800) >> 12) as i32
}

/// `FX_Floor`: clears the 12 fraction bits (floor for either sign).
pub fn floor(v: i32) -> i32 {
    v & !0xFFF
}

/// `(s32)((double)v + 0.5)` (C truncation toward zero): `v` for `v ≥ 0`, `v + 1` for `v < 0`.
pub fn trunc_half(v: i32) -> i32 {
    // Exact for every i32: (double)v is exact, + 0.5 is exact, and the result is within i32.
    (f64::from(v) + 0.5) as i32
}

/// `FX_Div`: the hardware divider's signed 64/32 division `(numer << 32) / denom`, then
/// `(q + 0x80000) >> 20`. `None` for a zero denominator.
pub fn div(numer: i32, denom: i32) -> Option<i32> {
    if denom == 0 {
        return None;
    }
    let q = (i64::from(numer) << 32).checked_div(i64::from(denom))?;
    Some((q.wrapping_add(0x80000) >> 20) as i32)
}

/// The hardware divider in its 64/32 mode (`CP_SetDiv64_32`), as `FX_DivFx64c` and `FX_InvFx64c` use it: the
/// signed quotient. Dividing by zero gives the hardware's 1 with the sign opposite to the numerator's (−1 for 0);
/// `i64::MIN / −1` stays `i64::MIN`.
pub(crate) fn hw_div64(numer: i64, denom: i32) -> i64 {
    match denom {
        0 if numer < 0 => 1,
        0 => -1,
        d => numer.wrapping_div(i64::from(d)),
    }
}

/// `FX_ModS32`: the divider's remainder (sign of the dividend). `None` for a zero divisor or `i32::MIN % −1`.
pub fn mod_s32(a: i32, b: i32) -> Option<i32> {
    a.checked_rem(b)
}

/// `roundFx32` (`ov002_race_track.cpp`, `raceTrackGetPieceAt`): fx32 to the nearest whole number, halves away
/// from zero for positive values and toward zero for negative ones, as the game writes it.
pub fn round(v: i32) -> i32 {
    match v.signum() {
        0 => 0,
        1 => (v.wrapping_add(0x800)) >> 12,
        _ => ((v.wrapping_sub(0x7FF)) >> 12) + 1,
    }
}

/// The `idx` of `FX_SinIdx(idx)` for an angle, as `RotY` in `race_state.cpp` and `radiansToIndex` in
/// `ov002_race_track.cpp` compute it: `r = FX_ModS32(rad, 0x6488)`, `idx = r · 0xFFFF / 0x6488`, no folding.
/// `None` when the result would index outside the table (a negative angle) or overflow.
pub fn angle_index(rad: i32) -> Option<i32> {
    let r = mod_s32(rad, TWO_PI)?;
    let idx = r.checked_mul(0xFFFF)? / TWO_PI;
    (idx >= 0).then_some(idx)
}

/// The same with the fold of the track-piece and track-scene helpers (`radiansToSin` in
/// `ov002_track_piece.cpp`, `radiansToSinIdx` in `ov002_track_scene.cpp`): a negative angle takes the remainder
/// of `−rad`, then `0x6488 − r`. `None` for `i32::MIN` (whose negation wraps and would index past the table).
pub fn angle_index_folded(rad: i32) -> Option<i32> {
    let neg = rad < 0;
    let a = if neg { rad.checked_neg()? } else { rad };
    let mut r = mod_s32(a, TWO_PI)?;
    if neg {
        r = TWO_PI - r;
    }
    let idx = r.checked_mul(0xFFFF)? / TWO_PI;
    (0..=0xFFFF).contains(&idx).then_some(idx)
}

/// The generated `FX_SinCosTable_`: entry k is (round(4096·sin(2πk/4096)), round(4096·cos(2πk/4096)))
/// (`docs/formats/tracks.md` §3.2, §7 item 8).
pub fn sin_cos_table() -> &'static [(i16, i16); SIN_COS_ENTRIES] {
    // Made by the compiler, so that a graphics card, which has no `std`, finds it too.
    static TABLE: [(i16, i16); SIN_COS_ENTRIES] = made_table();
    &TABLE
}

/// round(4096·sin(2πk/4096)) for k from 0 to 1024: the series, which is exact to about 1e-16 there.
const fn made_sine(k: usize) -> i16 {
    let x = 2.0 * std::f64::consts::PI * (k as f64) / (SIN_COS_ENTRIES as f64);
    let (mut term, mut sum, mut n) = (x, x, 1);
    while n < 14 {
        term = -term * x * x / ((2 * n * (2 * n + 1)) as f64);
        sum += term;
        n += 1;
    }
    (4096.0 * sum + 0.5) as i16
}

const fn made_table() -> [(i16, i16); SIN_COS_ENTRIES] {
    const QUARTER: usize = SIN_COS_ENTRIES / 4;
    let mut t = [(0, 0); SIN_COS_ENTRIES];
    let mut k = 0;
    while k < QUARTER {
        let (s, c) = (made_sine(k), made_sine(QUARTER - k));
        t[k] = (s, c);
        t[k + QUARTER] = (c, -s);
        t[k + 2 * QUARTER] = (-s, -c);
        t[k + 3 * QUARTER] = (-c, s);
        k += 1;
    }
    t
}

/// The table as the ROM stores it: 4096 × (s16 sin, s16 cos), little endian (16 384 bytes).
pub fn sin_cos_table_bytes() -> Vec<u8> {
    let mut out = Vec::with_capacity(SIN_COS_ENTRIES * 4);
    for &(s, c) in sin_cos_table() {
        out.extend_from_slice(&s.to_le_bytes());
        out.extend_from_slice(&c.to_le_bytes());
    }
    out
}

/// `(FX_SinIdx(idx), FX_CosIdx(idx))`: the pair at entry `idx >> 4`. `None` outside `0..=0xFFFF`.
pub fn sin_cos_idx(idx: i32) -> Option<(i32, i32)> {
    let e = usize::try_from(idx >> 4).ok()?;
    sin_cos_table()
        .get(e)
        .map(|&(s, c)| (i32::from(s), i32::from(c)))
}

/// (sin, cos) of an angle by the unfolded rule ([`angle_index`]).
pub fn sin_cos(rad: i32) -> Option<(i32, i32)> {
    sin_cos_idx(angle_index(rad)?)
}

/// (sin, cos) of an angle by the folded rule ([`angle_index_folded`]).
pub fn sin_cos_folded(rad: i32) -> Option<(i32, i32)> {
    sin_cos_idx(angle_index_folded(rad)?)
}

/// A 4×3 fx32 matrix (`MtxFx43`) in the NitroSDK row-vector convention: `v' = v · M`, rows 0-2 the basis, row 3
/// the translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Mtx43 {
    /// `[row][column]`, fx32 raw (`4096` = 1.0; the translation in world units).
    pub m: [[i32; 3]; 4],
}

impl Mtx43 {
    pub const IDENTITY: Mtx43 = Mtx43 {
        m: [[ONE, 0, 0], [0, ONE, 0], [0, 0, ONE], [0, 0, 0]],
    };

    /// `MTX_RotY43(m, sin, cos)`: rows (cos, 0, −sin), (0, 1, 0), (sin, 0, cos), translation 0.
    pub fn rot_y(sin: i32, cos: i32) -> Self {
        Mtx43 {
            m: [
                [cos, 0, sin.wrapping_neg()],
                [0, ONE, 0],
                [sin, 0, cos],
                [0, 0, 0],
            ],
        }
    }

    /// `MTX_RotX43(m, sin, cos)`: rows (1, 0, 0), (0, cos, sin), (0, −sin, cos), translation 0.
    pub fn rot_x(sin: i32, cos: i32) -> Self {
        Mtx43 {
            m: [
                [ONE, 0, 0],
                [0, cos, sin],
                [0, sin.wrapping_neg(), cos],
                [0, 0, 0],
            ],
        }
    }

    /// `MTX_Concat43(self, b)`: `self · b`, which applies `self` first (row vectors). Each element is the 64-bit
    /// sum of products `>> 12` (floor, no rounding); row 3 then adds `b`'s row 3.
    pub fn concat43(&self, b: &Mtx43) -> Self {
        let mut m = self.m.map(|r| b.mul_vec33(r));
        m[3] = add3(m[3], b.m[3]);
        Mtx43 { m }
    }

    /// `MTX_Concat33(self, b, self)`: rows 0-2 of `self · b`, rounded as [`Mtx43::concat43`]; row 3 stays `self`'s.
    pub fn concat33(&self, b: &Mtx43) -> Self {
        let [r0, r1, r2, t] = self.m;
        Mtx43 {
            m: [b.mul_vec33(r0), b.mul_vec33(r1), b.mul_vec33(r2), t],
        }
    }

    /// `MTX_RotAxis43(m, axis, sin, cos)` (`MTX_RotAxis33`, translation 0).
    pub fn rot_axis(axis: [i32; 3], sin: i32, cos: i32) -> Self {
        let t = i64::from(ONE.wrapping_sub(cos));
        let (ss, cc) = (i64::from(sin), cos);
        let [xx, yy, zz] = axis.map(i64::from);
        let sq = |a: i64, b: i64| ((a.wrapping_mul(b).wrapping_mul(t)) >> 24) as i32;
        let s = |a: i64| (ss.wrapping_mul(a) >> 12) as i32;
        let mut m = [[0i32; 3]; 4];
        m[0][0] = sq(xx, xx).wrapping_add(cc);
        m[1][1] = sq(yy, yy).wrapping_add(cc);
        m[2][2] = sq(zz, zz).wrapping_add(cc);
        let t01 = ((t.wrapping_mul(xx).wrapping_mul(yy)) >> 24) as i32;
        m[0][1] = t01.wrapping_add(s(zz));
        m[1][0] = t01.wrapping_sub(s(zz));
        let t02 = ((t.wrapping_mul(xx).wrapping_mul(zz)) >> 24) as i32;
        m[0][2] = t02.wrapping_sub(s(yy));
        m[2][0] = t02.wrapping_add(s(yy));
        let t12 = ((t.wrapping_mul(yy).wrapping_mul(zz)) >> 24) as i32;
        m[1][2] = t12.wrapping_add(s(xx));
        m[2][1] = t12.wrapping_sub(s(xx));
        Mtx43 { m }
    }

    /// `MTX_MultVec33`: `v · M` (rows 0-2), each sum of 64-bit products `>> 12` (no rounding).
    pub fn mul_vec33(&self, v: [i32; 3]) -> [i32; 3] {
        let [x, y, z] = v.map(i64::from);
        std::array::from_fn(|c| {
            let s = x
                .wrapping_mul(i64::from(self.m[0][c]))
                .wrapping_add(y.wrapping_mul(i64::from(self.m[1][c])))
                .wrapping_add(z.wrapping_mul(i64::from(self.m[2][c])));
            (s >> 12) as i32
        })
    }

    /// `MTX_MultVec43`: [`Mtx43::mul_vec33`] plus the translation.
    pub fn mul_vec43(&self, v: [i32; 3]) -> [i32; 3] {
        let r = self.mul_vec33(v);
        std::array::from_fn(|c| r[c].wrapping_add(self.m[3][c]))
    }

    /// `MTX_Inverse43`, as `trackPieceUpdateTransform` keeps a piece's inverse matrix (the collision queries take
    /// world points through it). `None` when the determinant is 0 (the SDK then leaves the output unwritten).
    pub fn inverse(&self) -> Option<Mtx43> {
        let m = &self.m;
        let p = |a: i32, b: i32| i64::from(a).wrapping_mul(i64::from(b));
        // Sub-determinants and the determinant round (+ 0x800); the other products truncate.
        let minor = |a: i64, b: i64| (a.wrapping_sub(b).wrapping_add(0x800) >> 12) as i32;
        let d00 = minor(p(m[1][1], m[2][2]), p(m[1][2], m[2][1]));
        let d10 = minor(p(m[1][0], m[2][2]), p(m[1][2], m[2][0]));
        let d20 = minor(p(m[1][0], m[2][1]), p(m[1][1], m[2][0]));
        let det = (p(m[0][0], d00)
            .wrapping_sub(p(m[0][1], d10))
            .wrapping_add(p(m[0][2], d20))
            .wrapping_add(0x800)
            >> 12) as i32;
        let inv = div(ONE, det)?;
        let cof = |a: i64, b: i64| (a.wrapping_sub(b) >> 12) as i32;
        let t01 = cof(p(m[0][1], m[2][2]), p(m[2][1], m[0][2]));
        let t02 = cof(p(m[0][1], m[1][2]), p(m[1][1], m[0][2]));
        let t11 = cof(p(m[0][0], m[2][2]), p(m[2][0], m[0][2]));
        let t12 = cof(p(m[0][0], m[1][2]), p(m[1][0], m[0][2]));
        let t21 = cof(p(m[0][0], m[2][1]), p(m[2][0], m[0][1]));
        let t22 = cof(p(m[0][0], m[1][1]), p(m[1][0], m[0][1]));
        let s = |v: i32| (p(inv, v) >> 12) as i32;
        let r = [
            [s(d00), s(t01).wrapping_neg(), s(t02)],
            [s(d10).wrapping_neg(), s(t11), s(t12).wrapping_neg()],
            [s(d20), s(t21).wrapping_neg(), s(t22)],
        ];
        let t: [i32; 3] = std::array::from_fn(|c| {
            let sum = p(r[0][c], m[3][0])
                .wrapping_add(p(r[1][c], m[3][1]))
                .wrapping_add(p(r[2][c], m[3][2]));
            ((sum >> 12) as i32).wrapping_neg()
        });
        Some(Mtx43 {
            m: [r[0], r[1], r[2], t],
        })
    }

    /// The translation (row 3).
    pub fn translation(&self) -> [i32; 3] {
        self.m[3]
    }

    /// The matrix in world units (`raw / 4096`), rows as stored. For renderers: the column-vector matrix is the
    /// transpose of rows 0-2 with row 3 as the last column.
    pub fn to_f64(&self) -> [[f64; 3]; 4] {
        self.m.map(|r| r.map(to_f64))
    }
}

/// fx32 to a float (`raw / 4096`).
pub fn to_f64(raw: i32) -> f64 {
    f64::from(raw) / 4096.0
}

/// Componentwise wrapping addition (the game's `FxVec3 +`).
pub fn add3(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|i| a[i].wrapping_add(b[i]))
}

/// Componentwise wrapping subtraction.
pub fn sub3(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|i| a[i].wrapping_sub(b[i]))
}

/// Each component times a scalar with [`mul`] (the game's `FxVec3 * fx32`).
pub fn scale3(a: [i32; 3], s: i32) -> [i32; 3] {
    a.map(|v| mul(v, s))
}

/// `VEC_CrossProduct` and `crossProduct` of `matrix_math.cpp` (the same rounding: `+ 0x800 >> 12`).
pub fn cross(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    let [ax, ay, az] = a.map(i64::from);
    let [bx, by, bz] = b.map(i64::from);
    let f = |p: i64, q: i64| (p.wrapping_sub(q).wrapping_add(0x800) >> 12) as i32;
    [
        f(ay.wrapping_mul(bz), az.wrapping_mul(by)),
        f(az.wrapping_mul(bx), ax.wrapping_mul(bz)),
        f(ax.wrapping_mul(by), ay.wrapping_mul(bx)),
    ]
}

/// The hardware square root of a 64-bit value: `floor(sqrt(x))`.
pub fn isqrt_u64(x: u64) -> u32 {
    if x == 0 {
        return 0;
    }
    // Newton from above; converges for every u64.
    let mut r = (x as f64).sqrt() as u64;
    while r.checked_mul(r).is_none_or(|s| s > x) {
        r -= 1;
    }
    while (r + 1).checked_mul(r + 1).is_some_and(|s| s <= x) {
        r += 1;
    }
    u32::try_from(r).unwrap_or(u32::MAX)
}

fn len_sq(v: [i32; 3]) -> i64 {
    let [x, y, z] = v.map(i64::from);
    x.wrapping_mul(x)
        .wrapping_add(y.wrapping_mul(y))
        .wrapping_add(z.wrapping_mul(z))
}

/// `VEC_Mag`: `(sqrt((x² + y² + z²) << 2) + 1) >> 1`.
pub fn mag(v: [i32; 3]) -> i32 {
    let t = len_sq(v).wrapping_shl(2);
    (isqrt_u64(t as u64) as i32).wrapping_add(1) >> 1
}

/// `FxVec3::normalize` (`fx_vec3_impl.h`): (0, 0, 1) for the zero vector, else `VEC_Normalize`. `None` when the
/// hardware division would divide by zero (a squared length that wraps to 0).
pub fn normalize(v: [i32; 3]) -> Option<[i32; 3]> {
    if v == [0, 0, 0] {
        return Some([0, 0, ONE]);
    }
    let t = len_sq(v);
    if t == 0 {
        return None;
    }
    // The hardware's signed 64/64 division. For components near ±2^31 the squared length wraps to a large negative
    // number and the result is the zero vector, as on the console.
    let q = (1i64 << 56).checked_div(t)?;
    let sqrt = i64::from(isqrt_u64(t.wrapping_shl(2) as u64));
    let t = q.wrapping_mul(sqrt);
    Some(v.map(|c| (t.wrapping_mul(i64::from(c)).wrapping_add(1i64 << 44) >> 45) as i32))
}

/// `mtxBasisFromDirection(dst, pos, dir, up)` (`matrix_math.cpp`): row 2 = normalise(dir), row 0 =
/// normalise(up × row 2), row 1 = row 2 × row 0, row 3 = pos.
pub fn basis_from_direction(pos: [i32; 3], dir: [i32; 3], up: [i32; 3]) -> Option<Mtx43> {
    let r2 = normalize(dir)?;
    let r0 = normalize(cross(up, r2))?;
    let r1 = cross(r2, r0);
    Some(Mtx43 {
        m: [r0, r1, r2, pos],
    })
}

/// `mtxLookAt(dst, pos, target, up)`: [`basis_from_direction`] with `dir = target − pos`.
pub fn look_at(pos: [i32; 3], target: [i32; 3], up: [i32; 3]) -> Option<Mtx43> {
    basis_from_direction(pos, sub3(target, pos), up)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_turns_use_the_entries_one_short() {
        // §3.2: rotation 0 (0, 4096), 1 (4096, 6), 2 (6, −4096), 3 (−4096, −6).
        let want = [(0, 4096), (4096, 6), (6, -4096), (-4096, -6)];
        for (a, w) in [0, 0x1922, 0x3244, 0x4B66].into_iter().zip(want) {
            assert_eq!(sin_cos(a), Some(w), "{a:#x}");
            assert_eq!(sin_cos_folded(a), Some(w), "{a:#x}");
        }
        assert_eq!(angle_index(0x1922), Some(0x3FFF));
        assert_eq!(angle_index(0x4B66), Some(0xBFFF));
    }

    #[test]
    fn negative_angles_fold_or_fail() {
        assert_eq!(angle_index(-1), None);
        assert_eq!(angle_index_folded(-1), Some((TWO_PI - 1) * 0xFFFF / TWO_PI));
        assert_eq!(angle_index_folded(-TWO_PI), Some(0xFFFF));
        assert_eq!(angle_index_folded(i32::MIN), None);
        assert!(sin_cos_folded(i32::MAX).is_some());
    }

    #[test]
    fn generated_table_hash_is_pinned() {
        let bytes = sin_cos_table_bytes();
        assert_eq!(bytes.len(), 16384);
        assert_eq!(crate::rom::sha1_hex(&bytes), SIN_COS_TABLE_SHA1_HEX);
    }

    #[test]
    fn grid_to_world_truncation() {
        assert_eq!(trunc_half(-4096), -4095);
        assert_eq!(trunc_half(4096), 4096);
        assert_eq!(trunc_half(0), 0);
        assert_eq!(trunc_half(-1), 0);
        assert_eq!(floor(-1), -4096);
        assert_eq!(mul(5 << 12, 0x20000), 5 << 17);
    }

    #[test]
    fn division_and_rounding() {
        assert_eq!(div(5 << 17, 0x20000), Some(5 << 12));
        assert_eq!(div(1, 0), None);
        assert_eq!(round(0x1800), 2);
        assert_eq!(round(-0x1800), -1);
        assert_eq!(round(0), 0);
        assert_eq!(mod_s32(-7, 3), Some(-1));
        assert_eq!(mod_s32(i32::MIN, -1), None);
    }

    #[test]
    fn normalize_unit_axes() {
        assert_eq!(normalize([0, 0, -0xFFF]), Some([0, 0, -ONE]));
        assert_eq!(normalize([0, 0, 0]), Some([0, 0, ONE]));
        assert_eq!(mag([3 << 12, 4 << 12, 0]), 5 << 12);
        assert_eq!(isqrt_u64(u64::MAX), u32::MAX);
        assert_eq!(isqrt_u64(15), 3);
    }

    #[test]
    fn concat_applies_the_left_matrix_first_and_floors() {
        let mut a = Mtx43::IDENTITY;
        a.m[3] = [ONE, 0, 0];
        let mut b = Mtx43::rot_y(ONE, 0);
        b.m[3] = [5, 6, 7];
        // (1, 0, 0) turned by RotY(90°) is (0, 0, −1), then b's translation.
        assert_eq!(a.concat43(&b).m[3], [5, 6, 7 - ONE]);
        assert_eq!(a.concat33(&b).m[3], [ONE, 0, 0]);
        assert_eq!(a.concat33(&b).m[..3], a.concat43(&b).m[..3]);
        // −1 raw × 0.5 floors to −1 raw, not 0.
        let mut half = Mtx43::IDENTITY;
        half.m[0][0] = ONE / 2;
        let mut tiny = Mtx43::IDENTITY;
        tiny.m[0][0] = -1;
        assert_eq!(tiny.concat33(&half).m[0][0], -1);
        // A positive RotX turns up (+Y) towards forward (+Z).
        assert_eq!(Mtx43::rot_x(ONE, 0).mul_vec33([0, ONE, 0]), [0, 0, ONE]);
    }

    #[test]
    fn rot_axis_about_x_quarter() {
        // MTX_RotAxis43 about (−0xFFF, 0, 0) by the table pair of 0x1922 (§5.2, piece 0x81).
        let (s, c) = sin_cos(0x1922).unwrap();
        let m = Mtx43::rot_axis([-0xFFF, 0, 0], s, c);
        assert_eq!(m.m[3], [0, 0, 0]);
        assert!(m.m[0][0] > 4000);
        assert!(m.m[1][2].abs() > 4000 && m.m[2][1].abs() > 4000);
    }
}
