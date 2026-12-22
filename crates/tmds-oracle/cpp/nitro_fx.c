/* Host shims for the NitroSDK fixed-point functions the game's Lua calls. Written for this project; no SDK code.
 *
 * src/vendor/lua/src/lvm.c declares FX_Div (OP_DIV, Arith TM_DIV) and src/vendor/lua/src/lib/lmathlib.c declares
 * FX_Div, FX_Inv, FX_Sqrt, FX_ModS32 and FX_SinCosTable_ (math library, luaopen_math). On the DS these drive the
 * divider and square-root units (I/O registers 0x04000280..0x040002BC), which no host has, so each shim computes
 * what the unit returns:
 *
 * - The register protocol and the rounding are the ROM's code (ARM9, addresses from dsd-config/arm9/symbols.txt,
 *   disassembled from the ROM) and the SDK source in the decompilation
 *   (src/vendor/NitroSDK/src/fx/src/fx_cp.c): see each function.
 * - The units' own arithmetic (signed truncating division, results on division by zero, floor square root) is the
 *   hardware's documented behaviour (GBATEK, "DS Maths"). It is not checked here: Unicorn does not emulate the
 *   units, and a model of ours there would share these assumptions (docs/oracle.md).
 *
 * None of these is reachable from a ROM chunk: no chunk divides, and no chunk calls a function (docs/formats/
 * lua-chunk.md section 4.2). The oracle's input gate also rejects calls, so the math library's functions never run;
 * luaopen_math itself calls FX_Div and FX_Inv once to set two statics nothing reads back.
 */
#include <stdint.h>

int FX_Div(int numer, int denom);
int FX_Inv(int denom);
int FX_Sqrt(int x);
int FX_ModS32(int a, int b);
const short *tmds_oracle_fx_sin_cos_table(void);

/* The 64/32 divider (DIVCNT mode 1): a signed 64-bit numerator over the signed low 32 bits of the denominator,
 * truncating toward zero. Division by zero gives -1 for a numerator >= 0 and +1 otherwise (GBATEK);
 * INT64_MIN / -1 wraps to INT64_MIN. */
static int64_t divider_64_32(int64_t numer, int32_t denom) {
    if (denom == 0) {
        return numer >= 0 ? -1 : 1;
    }
    if (numer == INT64_MIN && denom == -1) {
        return INT64_MIN;
    }
    return numer / denom;
}

/* FX_GetDivResult (fx_cp.c:239-242; ROM 0x02004d38): (result + (1 << 19)) >> 20, low 32 bits. The ROM adds 0x80000
 * to the low word with carry into the high word and returns (lo >> 20) | (hi << 12), i.e. the low 32 bits of the
 * 64-bit sum shifted right by 20. */
static int fx_div_result(int64_t q) {
    uint64_t sum = (uint64_t)q + 0x80000u;
    return (int)(int32_t)(uint32_t)(sum >> 20);
}

/* FX_Div (fx_cp.c:100-104; ROM 0x02004c68) = FX_DivAsync (fx_cp.c:344-350; ROM 0x02004dcc: DIVCNT = 1,
 * NUMER = numer << 32 (low word 0, high word numer), DENOM = denom (high word 0)) + FX_GetDivResult. */
int FX_Div(int numer, int denom) {
    return fx_div_result(divider_64_32((int64_t)numer * ((int64_t)1 << 32), denom));
}

/* FX_Inv (fx_cp.c:133-137; ROM 0x02004ca4) = FX_InvAsync (fx_cp.c:255-261; ROM 0x02004d70: as FX_DivAsync with
 * numerator 0x1000, i.e. FX32_ONE << 32) + FX_GetDivResult. */
int FX_Inv(int denom) {
    return FX_Div(0x1000, denom);
}

/* FX_ModS32 (fx_cp.c:386-392; ROM 0x02004e30: DIVCNT = 0, NUMER = a, DENOM = b, returns DIVREM_RESULT's low
 * word). The 32/32 divider's remainder truncates like C's %; by zero it is the numerator (GBATEK); INT32_MIN % -1
 * is 0. */
int FX_ModS32(int a, int b) {
    if (b == 0) {
        return a;
    }
    if (a == INT32_MIN && b == -1) {
        return 0;
    }
    return a % b;
}

/* The square-root unit in 64-bit mode (SQRTCNT 1): floor(sqrt(param)), 32 bits. */
static uint32_t sqrt_unit_64(uint64_t param) {
    uint64_t root = 0;
    uint64_t bit = (uint64_t)1 << 62;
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
    return (uint32_t)root;
}

/* FX_Sqrt (fx_cp.c:165-177; ROM 0x02004ce0): 0 for x <= 0; else SQRTCNT = 1, SQRT_PARAM = x << 32, and
 * FX_GetSqrtResult (fx_cp.c:325-328; ROM 0x02004da0): (result + 0x200) >> 10, a logical shift of the 32-bit
 * result. */
int FX_Sqrt(int x) {
    if (x <= 0) {
        return 0;
    }
    return (int)(int32_t)((sqrt_unit_64((uint64_t)(uint32_t)x << 32) + 0x200u) >> 10);
}

/* NitroSDK's sine/cosine table, read by lmathlib.c's FX_SinIdx/FX_CosIdx: 4096 pairs {sin, cos}, fx16. Computed
 * by build.rs (write_sin_cos_table); the test fx_sin_cos_table_matches_rom compares it with the ROM's table
 * (0x020d438c). The game reads before the table for a negative angle (TM comment in lmathlib.c); the oracle
 * never runs math.sin/math.cos (calls are rejected), so that out-of-bounds read cannot happen here. */
const short FX_SinCosTable_[4096 * 2] = {
#include "fx_sin_cos_table.inc"
};

const short *tmds_oracle_fx_sin_cos_table(void) {
    return FX_SinCosTable_;
}
