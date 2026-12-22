/* The g3d oracle's <nitro.h>, written for tmds-oracle (not SDK code).
 *
 * NitroSystem g3d (`src/vendor/nns_g3d` in the decompilation) includes the SDK umbrella header <nitro.h>. For the
 * host build, the SDK's own G3 and FX headers are used for every constant, macro and type (`G3OP_*`, `GX_PACK_*`,
 * the polygon-attribute register masks, `MtxFx43`, ...), read from the decompilation's NitroSDK include directory
 * at build time with `SDK_FROM_TOOL` defined: the SDK's documented switch for host tools, which leaves out the
 * register-writing inline functions. This file adds only the declarations of the SDK functions g3d calls that
 * those headers do not declare in tool mode; their host implementations (or link-only stubs) are in
 * cpp/g3d_shim.c. See docs/oracle.md, "g3d". */
#ifndef TMDS_SHIM_G3D_NITRO_H
#define TMDS_SHIM_G3D_NITRO_H

#include <nitro/types.h>
#include <nitro/misc.h>
#include <nitro/fx/fx.h>
#include <nitro/fx/fx_const.h>
#include <nitro/gx/g3.h>

#ifdef __cplusplus
extern "C" {
#endif

/* FX divider (SDK fx_cp.h; the header itself pulls in the divider registers). */
fx32 FX_Div(fx32 numer, fx32 denom);
void FX_DivAsync(fx32 numer, fx32 denom);
fx32 FX_GetDivResult(void);

/* MI memory functions (SDK mi/memory.h). */
void MI_CpuClear32(void* dest, u32 size);
void MI_Zero36B(void* pDest);

/* GX texture/palette loads (SDK gx_load.h): VRAM writes; never called by the oracle (link-only stubs). */
void GX_BeginLoadTex(void);
void GX_LoadTex(const void* pSrc, u32 destSlotAddr, u32 szByte);
void GX_EndLoadTex(void);
void GX_BeginLoadTexPltt(void);
void GX_LoadTexPltt(const void* pSrc, u32 destSlotAddr, u32 szByte);
void GX_EndLoadTexPltt(void);

#ifdef __cplusplus
}
#endif

#endif
