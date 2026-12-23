/* Stand-in for the NitroSDK's <nitro/fx/fx.h> for the M3 glue, written for tmds-oracle (not SDK code): the few fx32
 * constants the game's headers name; the types come from the SDK's own header. */
#ifndef TMDS_SHIM_GAME_NITRO_FX_FX_H
#define TMDS_SHIM_GAME_NITRO_FX_FX_H

#include <nitro/types.h>

#define FX32_SHIFT 12
#define FX32_ONE ((fx32)0x1000)
#define FX64C_SHIFT 32

typedef s64 fx64c;

/* The vector and matrix types and the inline multiply are the SDK's, cut from its fx.h at build time (build.rs, m3_extracts). */
#ifndef SDK_INLINE
#define SDK_INLINE static inline
#endif
#define SDK_WARNING(exp, ...) ((void)0)
#include "m3_fx.inc"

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
