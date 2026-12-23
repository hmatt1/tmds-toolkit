/* Stand-in for the NitroSDK's <nitro.h> for the M7 glue (texts, pictures, sounds), written for tmds-oracle (not SDK code): the
 * car oracle's, plus the memory functions the game's 2D and sound code calls. On the host a byte copy or fill gives the same
 * contents; the DMA and cache functions copy at once and do nothing. */
#ifndef TMDS_SHIM_UI_NITRO_H
#define TMDS_SHIM_UI_NITRO_H

#include "../cars/nitro.h"

static inline void MI_CpuClear32(void* to, u32 bytes) { memset(to, 0, bytes); }
static inline void MI_CpuClearFast(void* to, u32 bytes) { memset(to, 0, bytes); }
static inline void MI_CpuFill8(void* to, u8 value, u32 bytes) { memset(to, value, bytes); }
/* The game fills with 0 and 0xffffffff only. */
static inline void MI_CpuFillFast(void* to, u32 value, u32 bytes) { memset(to, (int)(value & 0xff), bytes); }
static inline void MI_CpuCopy16(const void* from, void* to, u32 bytes) { memcpy(to, from, bytes); }
static inline void MIi_CpuCopy16(const void* from, void* to, u32 bytes) { memcpy(to, from, bytes); }
static inline void MI_DmaCopy16(u32, const void* from, void* to, u32 bytes) { memcpy(to, from, bytes); }
static inline void DC_FlushRange(const void*, u32) {}

#endif
