/* Stand-in for the NitroSDK's <nitro/fx/fx_vec.h> for the M3 glue, written for tmds-oracle (not SDK code). */
#ifndef TMDS_SHIM_GAME_NITRO_FX_FX_VEC_H
#define TMDS_SHIM_GAME_NITRO_FX_FX_VEC_H

#include <nitro/fx/fx.h>

#ifdef __cplusplus
extern "C" {
#endif
/* Declared only: named by FxVec3 members (fx_vec3_impl.h) and by CollisionMesh normal code that the M3 glue never
 * compiles or calls; nothing defines them. */
#include "m3_fx_vec.inc"
#ifdef __cplusplus
}
#endif

#endif
