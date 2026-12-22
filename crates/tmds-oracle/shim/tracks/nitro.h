/* Stand-in for the NitroSDK's umbrella header <nitro.h> for the M4 glue (tracks), written for tmds-oracle (not SDK
 * code). Types and constants (VecFx32, MtxFx43, FX32_CONST, ...) are the SDK's own <nitro/fx/fx.h>, read from the
 * decompilation at build time in tool mode (SDK_FROM_TOOL), as for g3d. The SDK's C functions are cut from its sources into
 * namespace tmds_m4 (cpp/tracks_math.cpp); here are only the memory copies and the two matrix setters whose SDK
 * versions are ARM assembly. They are the only declarations of those names, at global scope: a second one inside the
 * namespace would make every call ambiguous (argument-dependent lookup finds the global types' namespace). */
#ifndef TMDS_SHIM_TRACKS_NITRO_H
#define TMDS_SHIM_TRACKS_NITRO_H

#include <string.h>

#include <nitro/types.h>
#include <nitro/misc.h>
#include <nitro/fx/fx.h>
#include <nitro/fx/fx_const.h>

/* The SDK's division-by-zero report (debug builds only). */
#define FX_DIVISION_BY_ZERO(a, b) ((void)0)

/* The game compiles FX_Mul as the inline or the function form; both round the same way. */
#define FX_Mul(a, b) (FX_MulInline((a), (b)))

/* SDK memory functions: on the host a byte copy or fill gives the same contents. */
static inline void MI_CpuCopyFast(const void* src, void* dest, u32 size) { memcpy(dest, src, size); }
static inline void MI_CpuClear16(void* dest, u32 size) { memset(dest, 0, size); }
static inline void MI_Copy48B(const void* src, void* dest) { memcpy(dest, src, 48); }

/* MTX_Identity43: rows (1,0,0), (0,1,0), (0,0,1), (0,0,0). */
static inline void MTX_Identity43(MtxFx43* m) {
    memset(m, 0, sizeof(*m));
    m->_00 = FX32_ONE;
    m->_11 = FX32_ONE;
    m->_22 = FX32_ONE;
}

/* MTX_RotY43: rows (cos, 0, -sin), (0, 1, 0), (sin, 0, cos), (0, 0, 0): what the ROM's assembly
 * (MTX_RotY43_, src/vendor/NitroSDK/src/fx/src/fx_mtx43.c) stores. */
static inline void MTX_RotY43(MtxFx43* m, fx32 sinVal, fx32 cosVal) {
    memset(m, 0, sizeof(*m));
    m->_00 = cosVal;
    m->_02 = -sinVal;
    m->_11 = FX32_ONE;
    m->_20 = sinVal;
    m->_22 = cosVal;
}

#endif