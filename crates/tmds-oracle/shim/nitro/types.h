/* Minimal stand-in for the NitroSDK's <nitro/types.h>, written for tmds-oracle (not SDK code).
 *
 * Only what the game sources compiled by build.rs need. Fixed-width types come from <stdint.h> because the
 * SDK's own definitions rely on ARM sizes (`long` is 32-bit on ARM, 64-bit on Linux/macOS hosts). */
#ifndef TMDS_SHIM_NITRO_TYPES_H
#define TMDS_SHIM_NITRO_TYPES_H

#include <stddef.h>
#include <stdint.h>

typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;
typedef int8_t s8;
typedef int16_t s16;
typedef int32_t s32;
typedef int64_t s64;

typedef volatile u8 vu8;
typedef volatile u16 vu16;
typedef volatile u32 vu32;
typedef volatile u64 vu64;
typedef volatile s8 vs8;
typedef volatile s16 vs16;
typedef volatile s32 vs32;
typedef volatile s64 vs64;

typedef int BOOL;
#ifndef TRUE
#define TRUE 1
#endif
#ifndef FALSE
#define FALSE 0
#endif

/* NitroSDK fixed-point types (20.12 and friends). */
typedef s32 fx32;
typedef s16 fx16;
typedef s64 fx64;

#ifdef __cplusplus
static_assert(sizeof(u8) == 1 && sizeof(u16) == 2 && sizeof(u32) == 4 && sizeof(u64) == 8,
              "the game's integer types must keep their ARM sizes on the host");
#endif

#endif
