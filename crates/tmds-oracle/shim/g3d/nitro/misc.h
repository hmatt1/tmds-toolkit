/* Stand-in for the SDK's <nitro/misc.h>, written for tmds-oracle (not SDK code): only the assertion macros and the
 * inline keywords the SDK and g3d headers use. Assertions are compiled out, as in the game's release build. */
#ifndef TMDS_SHIM_G3D_NITRO_MISC_H
#define TMDS_SHIM_G3D_NITRO_MISC_H

#define SDK_ASSERT(exp) ((void)0)
#define SDK_ASSERTMSG(exp, ...) ((void)0)
#define SDK_NULL_ASSERT(exp) ((void)0)
#define SDK_MINMAX_ASSERT(exp, min, max) ((void)0)
#define SDK_MIN_ASSERT(exp, min) ((void)0)
#define SDK_MAX_ASSERT(exp, max) ((void)0)
#define SDK_ALIGN4_ASSERT(exp) ((void)0)
#define SDK_ALIGN2_ASSERT(exp) ((void)0)
#define SDK_WARNING(exp, ...) ((void)0)

#ifndef SDK_INLINE
#define SDK_INLINE static inline
#endif
#ifndef SDK_DECL_INLINE
#define SDK_DECL_INLINE static
#endif

#endif
