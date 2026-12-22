/* Stand-in for the NitroSDK's umbrella header <nitro.h> for the M3 glue (track pieces, collision meshes, texts),
 * written for tmds-oracle (not SDK code). Searched before shim/ only by the M3 build (build.rs, build_m3), so the
 * other references keep their own <nitro.h>. Holds only what the compiled game code uses; each function here is
 * a host stand-in whose behaviour is stated next to it. */
#ifndef TMDS_SHIM_GAME_NITRO_H
#define TMDS_SHIM_GAME_NITRO_H

#include <string.h>

#include <nitro/types.h>
#include <nitro/fx/fx.h>

/* MI_CpuClear16 / MI_CpuCopyFast: the SDK's memory fill and copy (16-bit units / words). On the host a byte fill
 * and copy give the same memory contents for the sizes the game passes (multiples of the unit). */
static inline void MI_CpuClear16(void* dest, u32 size) { memset(dest, 0, size); }
static inline void MI_CpuCopyFast(const void* src, void* dest, u32 size) { memcpy(dest, src, size); }

/* MTX_Identity43: the identity 4x3 matrix (rows (1,0,0), (0,1,0), (0,0,1), (0,0,0)). */
static inline void MTX_Identity43(MtxFx43* m) {
    memset(m, 0, sizeof(*m));
    m->_00 = FX32_ONE;
    m->_11 = FX32_ONE;
    m->_22 = FX32_ONE;
}

/* MTX_Inverse43: NOT computed. Its only caller compiled here (trackPieceUpdateTransform) writes the piece's
 * inverse matrix, which no comparison reads; the stand-in leaves the destination as it is and reports success. */
static inline s32 MTX_Inverse43(const MtxFx43* src, MtxFx43* dst) {
    (void)src;
    (void)dst;
    return 0;
}

#endif
