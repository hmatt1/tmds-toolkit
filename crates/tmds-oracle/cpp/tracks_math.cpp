// Host glue for tmds-oracle (written for this project; not game code): the fixed-point library under the M4 (track)
// reference. The SDK's functions (src/vendor/NitroSDK/src/fx/src/fx_cp.c, fx_vec.c, fx_mtx33.c, fx_mtx43.c) and the
// game's mtxBasisFromDirection (src/collision/matrix_math.cpp) are cut verbatim from the decompilation at build time;
// this file supplies the divider and square-root units they drive.
//
// The units' arithmetic is GBATEK's ("DS Maths", 4000280h..40002B8h), not checked on hardware: signed division; on division by
// zero the remainder is the numerator and the quotient +/-1 with the sign opposite to it; the largest negative number over
// -1 gives itself; in 32-bit / 32-bit mode the upper word of an overflow's sign-expanded quotient is inverted. GBATEK does not
// say which sign 0 / 0 gets: -1 here, as for a positive numerator. The square root is the floor (GBATEK only says 32-bit
// result). tests/tracks_core_vs_game.rs checks these cases through tmds_tracks_divide and tmds_tracks_sqrt.
#include "tmds_rename.h"
#include "tracks_sdk.h"

namespace tmds_m4 {

static s64 g_numer;
static s64 g_denom;
static u64 g_sqrtParam;
static bool g_div32;  // 32-bit / 32-bit mode

void CP_SetDiv64_64(u64 numer, u64 denom) {
    g_numer = (s64)numer;
    g_denom = (s64)denom;
    g_div32 = false;
}
// 64/32 and 32/32 modes: the denominator (and, in 32/32 mode, the numerator) is the signed low word.
void CP_SetDiv64_32(u64 numer, u32 denom) { CP_SetDiv64_64(numer, (u64)(s64)(s32)denom); }
void CP_SetDiv32_32(u32 numer, u32 denom) {
    CP_SetDiv64_64((u64)(s64)(s32)numer, (u64)(s64)(s32)denom);
    g_div32 = true;
}

s64 CP_GetDivResult64() {
    if (g_denom == 0) {
        u64 one = g_numer >= 0 ? ~(u64)0 : 1;
        return (s64)(g_div32 ? one ^ 0xffffffff00000000ull : one);
    }
    if (g_denom == -1) {
        // Wraps for the largest negative 64-bit numerator. In 32/32 mode the overflow with its inverted upper word is +2^31.
        return (s64)(0 - (u64)g_numer);
    }
    return g_numer / g_denom;
}

s32 CP_GetDivRemainder32() {
    if (g_denom == 0) {
        return (s32)g_numer;
    }
    if (g_denom == -1) {
        return 0;
    }
    return (s32)(g_numer % g_denom);
}

void CP_SetSqrt64(u64 param) { g_sqrtParam = param; }

u32 CP_GetSqrtResult32() {
    u64 param = g_sqrtParam;
    u64 root = 0;
    u64 bit = (u64)1 << 62;
    while (bit > param) {
        bit >>= 2;
    }
    while (bit != 0) {
        if (param >= root + bit) {
            param -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    return (u32)root;
}

fx32 FX_GetDivResult();
fx32 FX_GetSqrtResult();
void FX_InvAsync(fx32 denom);
void FX_DivAsync(fx32 numer, fx32 denom);

// ---- the SDK's code (verbatim extracts) ----
#include "m4_fx_cp.inc"
#include "m4_fx_vec.inc"
#include "m4_fx_mtx33.inc"
#include "m4_fx_mtx43.inc"
// ---- the game's code (verbatim extracts) ----
#include "fx_vec3.h"
#include "fx_vec3_impl.h"
#include "m4_matrix_math.inc"
// ---- end of extracts ----

}  // namespace tmds_m4

// The units on their own, for the test: mode 0 32/32, 1 64/32, 2 64/64 (DIVCNT's numbers).
extern "C" void tmds_tracks_divide(int mode, long long numer, long long denom, long long* quotient, int* remainder) noexcept {
    using namespace tmds_m4;
    if (mode == 0) {
        CP_SetDiv32_32((u32)numer, (u32)denom);
    } else if (mode == 1) {
        CP_SetDiv64_32((u64)numer, (u32)denom);
    } else {
        CP_SetDiv64_64((u64)numer, (u64)denom);
    }
    *quotient = CP_GetDivResult64();
    *remainder = CP_GetDivRemainder32();
}
extern "C" unsigned tmds_tracks_sqrt(unsigned long long param) noexcept {
    tmds_m4::CP_SetSqrt64(param);
    return tmds_m4::CP_GetSqrtResult32();
}
