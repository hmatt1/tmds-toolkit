/* Stand-in for src/graphics/debug_draw.h (M6 glue, tmds-oracle; not game code): nothing is drawn (the game does so only with a
 * debug flag). */
#ifndef TMDS_SHIM_GHOSTS_DEBUG_DRAW_H
#define TMDS_SHIM_GHOSTS_DEBUG_DRAW_H
struct DebugDraw {
    struct {
        fx32 r, g, b, a;
    } color;
    void addTriangle(const VecFx32*, const VecFx32*, const VecFx32*) {}
    void addSphere(const VecFx32*, fx32) {}
};
static DebugDraw* debugDraw;
#endif
