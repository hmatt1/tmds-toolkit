//! The material texture matrix as the game computes it: `NNSi_G3dSendTexSRTMaya` (`g3d/src/cgtool/maya.c:225-499`),
//! reproduced with the same 32-bit wrapping and 64-bit intermediate arithmetic. Spec: nds-3d.md §7.3,
//! nsbmd.md §7-8.

/// `NNS_G3D_MATANM_RESULTFLAG_*` (`g3d/include/nnsys/g3d/anm.h:121-127`).
pub const RESULT_SCALEONE: u32 = 0x01;
pub const RESULT_ROTZERO: u32 = 0x02;
pub const RESULT_TRANSZERO: u32 = 0x04;
pub const RESULT_SET: u32 = 0x08;
pub const RESULT_MULT: u32 = 0x10;

/// The parts of `NNSG3dMatAnmResult` that MAT fills (`sbc_tm.c:521-614`). Fixed point as in the file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MatResult {
    pub flag: u32,
    pub color0: u32,
    pub color1: u32,
    pub poly_attr: u32,
    pub tex_image: u32,
    pub tex_pltt: u32,
    /// fx32.
    pub scale_s: i32,
    pub scale_t: i32,
    /// fx16.
    pub sin_r: i16,
    pub cos_r: i16,
    /// fx32.
    pub trans_s: i32,
    pub trans_t: i32,
    pub orig_width: u16,
    pub orig_height: u16,
    /// fx32.
    pub mag_w: i32,
    pub mag_h: i32,
}

/// The ARM9 divider in 64/32 mode as `FX_DivAsync` + `FX_GetDivResult` use it (`sdk-src/fx/src/fx_cp.c:239-350`):
/// `((numer << 32) / denom + 2^19) >> 20`, quotient truncated toward zero. Division by zero gives the
/// hardware's quotient of ±1 (−1 for a non-negative numerator, +1 for a negative one) **(hw, GBATEK; unverified)**.
pub fn fx_div(numer: i32, denom: i32) -> i32 {
    let n = i64::from(numer) << 32;
    let q: i64 = if denom == 0 {
        if numer >= 0 { -1 } else { 1 }
    } else {
        n.wrapping_div(i64::from(denom))
    };
    (q.wrapping_add(1 << 19) >> 20) as i32
}

/// `(fx32)((fx64)a * b >> shift)`.
fn mul64(a: i32, b: i32, shift: u32) -> i32 {
    ((i64::from(a) * i64::from(b)) >> shift) as i32
}

/// The texture matrix MAT loads (fx32 4×4, row-major `_00.._33`; the locals `mRC` are the C code's `_RC`): `NNSi_G3dSendTexSRTMaya` with the case chosen
/// by the result's SCALEONE/ROTZERO/TRANSZERO bits, then `texmtxScale_` by `magW`/`magH`.
pub fn maya(anm: &MatResult) -> [i32; 16] {
    let mut m = [0i32; 16];
    // _02 _03 _12 _13 _20 _21 _22 _23 _32 = 0, _33 = 1.
    m[15] = 0x1000;
    let w = i32::from(anm.orig_width);
    let h = i32::from(anm.orig_height);
    let (s_s, s_t) = (anm.scale_s, anm.scale_t);
    let (sin, cos) = (i32::from(anm.sin_r), i32::from(anm.cos_r));
    let (t_s, t_t) = (anm.trans_s, anm.trans_t);
    let one = 0x1000i32;
    let (m00, m01, m10, m11, m30, m31);
    match anm.flag & (RESULT_SCALEONE | RESULT_ROTZERO | RESULT_TRANSZERO) {
        0 => {
            // texmtxCalc_flag_ (maya.c:225-253).
            let div_hw = fx_div(h << 12, w << 12);
            let ss_sin = mul64(s_s, sin, 12);
            let ss_cos = mul64(s_s, cos, 12);
            let st_sin = mul64(s_t, sin, 12);
            let st_cos = mul64(s_t, cos, 12);
            m00 = ss_cos;
            m11 = st_cos;
            m01 = st_sin.wrapping_neg().wrapping_mul(div_hw) >> 12;
            let div_wh = fx_div(w << 12, h << 12);
            m30 = (ss_sin.wrapping_neg().wrapping_sub(ss_cos).wrapping_add(s_s))
                .wrapping_mul(w)
                .wrapping_shl(3)
                .wrapping_sub(mul64(s_s, t_s, 8).wrapping_mul(w));
            m31 = (st_sin
                .wrapping_sub(st_cos)
                .wrapping_sub(s_t)
                .wrapping_add(one * 2))
            .wrapping_mul(h)
            .wrapping_shl(3)
            .wrapping_add(mul64(s_t, t_t, 8).wrapping_mul(h));
            m10 = ss_sin.wrapping_mul(div_wh) >> 12;
        }
        RESULT_SCALEONE => {
            // texmtxCalc_flagS_ (:259-280).
            let div_hw = fx_div(h << 12, w << 12);
            m00 = cos;
            m11 = cos;
            m01 = sin.wrapping_neg().wrapping_mul(div_hw) >> 12;
            let div_wh = fx_div(w << 12, h << 12);
            m30 = (sin.wrapping_neg().wrapping_sub(cos).wrapping_add(one))
                .wrapping_mul(w)
                .wrapping_shl(3)
                .wrapping_sub(t_s.wrapping_mul(w).wrapping_shl(4));
            m31 = (sin.wrapping_sub(cos).wrapping_add(one))
                .wrapping_mul(h)
                .wrapping_shl(3)
                .wrapping_add(t_t.wrapping_mul(h).wrapping_shl(4));
            m10 = sin.wrapping_mul(div_wh) >> 12;
        }
        RESULT_ROTZERO => {
            // texmtxCalc_flagR_ (:286-299).
            m00 = s_s;
            m11 = s_t;
            m01 = 0;
            m30 = mul64(s_s, t_s, 8).wrapping_mul(w).wrapping_neg();
            m31 = (s_t.wrapping_neg().wrapping_sub(s_t).wrapping_add(one * 2))
                .wrapping_mul(h)
                .wrapping_shl(3)
                .wrapping_add(mul64(s_t, t_t, 8).wrapping_mul(h));
            m10 = 0;
        }
        x if x == RESULT_SCALEONE | RESULT_ROTZERO => {
            // texmtxCalc_flagRS_ (:305-317).
            m00 = one;
            m11 = one;
            m01 = 0;
            m30 = t_s.wrapping_mul(w).wrapping_neg().wrapping_shl(4);
            m31 = t_t.wrapping_mul(h).wrapping_shl(4);
            m10 = 0;
        }
        RESULT_TRANSZERO => {
            // texmtxCalc_flagT_ (:325-351).
            let div_hw = fx_div(h << 12, w << 12);
            let ss_sin = mul64(s_s, sin, 12);
            let ss_cos = mul64(s_s, cos, 12);
            let st_sin = mul64(s_t, sin, 12);
            let st_cos = mul64(s_t, cos, 12);
            m00 = ss_cos;
            m11 = st_cos;
            m01 = st_sin.wrapping_neg().wrapping_mul(div_hw) >> 12;
            let div_wh = fx_div(w << 12, h << 12);
            m30 = (ss_sin.wrapping_neg().wrapping_sub(ss_cos).wrapping_add(s_s))
                .wrapping_mul(w)
                .wrapping_shl(3);
            m31 = (st_sin
                .wrapping_sub(st_cos)
                .wrapping_sub(s_t)
                .wrapping_add(one * 2))
            .wrapping_mul(h)
            .wrapping_shl(3);
            m10 = ss_sin.wrapping_mul(div_wh) >> 12;
        }
        x if x == RESULT_TRANSZERO | RESULT_SCALEONE => {
            // texmtxCalc_flagTS_ (:357-376).
            let div_hw = fx_div(h << 12, w << 12);
            m00 = cos;
            m11 = cos;
            m01 = sin.wrapping_neg().wrapping_mul(div_hw) >> 12;
            let div_wh = fx_div(w << 12, h << 12);
            m30 = (sin.wrapping_neg().wrapping_sub(cos).wrapping_add(one))
                .wrapping_mul(w)
                .wrapping_shl(3);
            m31 = (sin.wrapping_sub(cos).wrapping_add(one))
                .wrapping_mul(h)
                .wrapping_shl(3);
            m10 = sin.wrapping_mul(div_wh) >> 12;
        }
        x if x == RESULT_TRANSZERO | RESULT_ROTZERO => {
            // texmtxCalc_flagTR_ (:381-393).
            m00 = s_s;
            m11 = s_t;
            m01 = 0;
            m30 = 0;
            m31 = (s_t.wrapping_mul(-2).wrapping_add(one * 2))
                .wrapping_mul(h)
                .wrapping_shl(3);
            m10 = 0;
        }
        _ => {
            // texmtxCalc_flagTRS_ (:396-405).
            m00 = one;
            m01 = 0;
            m10 = 0;
            m11 = one;
            m30 = 0;
            m31 = 0;
        }
    }
    m[0] = m00;
    m[1] = m01;
    m[4] = m10;
    m[5] = m11;
    m[12] = m30;
    m[13] = m31;
    // texmtxScale_ (:436-451), applied when either factor is not one.
    if anm.mag_w != one || anm.mag_h != one {
        if anm.mag_w != one {
            m[0] = mul64(anm.mag_w, m[0], 12);
            m[1] = mul64(anm.mag_w, m[1], 12);
            m[12] = mul64(anm.mag_w, m[12], 12);
        }
        if anm.mag_h != one {
            m[4] = mul64(anm.mag_h, m[4], 12);
            m[5] = mul64(anm.mag_h, m[5], 12);
            m[13] = mul64(anm.mag_h, m[13], 12);
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> MatResult {
        MatResult {
            orig_width: 64,
            orig_height: 32,
            mag_w: 0x1000,
            mag_h: 0x1000,
            ..Default::default()
        }
    }

    #[test]
    fn identity_case() {
        let mut r = base();
        r.flag = RESULT_SET | RESULT_SCALEONE | RESULT_ROTZERO | RESULT_TRANSZERO;
        let m = maya(&r);
        let mut id = [0; 16];
        id[0] = 0x1000;
        id[5] = 0x1000;
        id[15] = 0x1000;
        assert_eq!(m, id);
    }

    #[test]
    fn scale_only_matches_spec_formula() {
        // nds-3d.md §7.3: S' = S·scaleS, T' = T·scaleT + (1 − scaleT)·origHeight (texels). In the matrix's units
        // (texcoords are 1.11.4, the matrix's translation row is applied to (S, T, 1/16, 1/16)): m31 = (2 − 2·sT)·h·8.
        let mut r = base();
        r.flag = RESULT_SET | RESULT_ROTZERO | RESULT_TRANSZERO;
        r.scale_s = 2 << 12;
        r.scale_t = 6 << 12;
        let m = maya(&r);
        assert_eq!(m[0], 2 << 12);
        assert_eq!(m[5], 6 << 12);
        // (−2·6·4096 + 2·4096)·32 << 3 = −10·4096·256
        assert_eq!(m[13], -10 * 4096 * 256);
        // The translation row is applied with weight 1/16: m31 / 16 (as fx32) = (1 − 6)·32 texels.
        assert_eq!(m[13] / 4096 / 16, (1 - 6) * 32);
        assert_eq!((m[12], m[1], m[4]), (0, 0, 0));
    }

    #[test]
    fn mag_scales_rows() {
        let mut r = base();
        r.flag = RESULT_SET | RESULT_ROTZERO | RESULT_TRANSZERO;
        r.scale_s = 0x1000;
        r.scale_t = 0x2000;
        r.mag_w = 0x2000;
        let m = maya(&r);
        assert_eq!(m[0], 0x2000);
        assert_eq!(m[5], 0x2000);
    }

    #[test]
    fn divider() {
        assert_eq!(fx_div(1 << 12, 2 << 12), 0x800);
        assert_eq!(fx_div(-(1 << 12), 3 << 12), -0x555);
        assert_eq!(fx_div(1 << 12, 3 << 12), 0x555);
        assert_eq!(fx_div(5, 0), 0);
    }
}
