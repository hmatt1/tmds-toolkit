/* Stand-in for the NitroSDK's <nitro/fx/fx.h> for the M3 glue, written for tmds-oracle (not SDK code): the fx32
 * constants, the vector and 4x3 matrix types, and the inline multiply the game's headers name. */
#ifndef TMDS_SHIM_GAME_NITRO_FX_FX_H
#define TMDS_SHIM_GAME_NITRO_FX_FX_H

#include <nitro/types.h>

#define FX32_SHIFT 12
#define FX32_ONE ((fx32)0x1000)
#define FX32_CAST(x) ((fx32)(x))
#define FX64C_SHIFT 32

typedef s64 fx64c;

/* VecFx32: three fx32 (x, y, z), 12 bytes. */
typedef struct VecFx32 {
    fx32 x;
    fx32 y;
    fx32 z;
} VecFx32;

/* MtxFx43: 4 rows of 3 fx32, row-major, named _RC as in the SDK (row 3 is the translation). */
typedef struct MtxFx43 {
    fx32 _00, _01, _02;
    fx32 _10, _11, _12;
    fx32 _20, _21, _22;
    fx32 _30, _31, _32;
} MtxFx43;

/* FX_MulInline: (a * b + 0x800) >> 12 in 64 bits, the SDK's rounding multiply. Named by inline members of the game's
 * FxVec3 that the M3 glue never calls. */
static inline fx32 FX_MulInline(fx32 a, fx32 b) { return (fx32)(((fx64)a * b + 0x800) >> FX32_SHIFT); }

#ifdef __cplusplus
extern "C" {
#endif
/* Declared only (defined by cpp/nitro_fx.c for the Lua reference); named by an FxVec3 member the glue never calls. */
fx32 FX_Inv(fx32 denom);
#ifdef __cplusplus
}
#endif

#ifdef __cplusplus
static_assert(sizeof(VecFx32) == 12, "VecFx32 keeps its 12-byte DS layout (hzc vertices are read into it)");
static_assert(sizeof(MtxFx43) == 48, "MtxFx43 keeps its 48-byte DS layout");
#endif

#endif
