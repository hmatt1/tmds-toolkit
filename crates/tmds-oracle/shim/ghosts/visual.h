/* Stand-in for src/graphics/visual.h (M6 glue, tmds-oracle; not game code): the trigger list needs only the pools' class. */
#ifndef TMDS_SHIM_GHOSTS_VISUAL_H
#define TMDS_SHIM_GHOSTS_VISUAL_H
struct ObjectPool {
    ObjectPool(u32, const char*) {}
};
#endif
