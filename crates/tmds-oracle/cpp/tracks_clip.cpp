// Host glue for tmds-oracle (written for this project; not game code): clipPolygonToPlane, which triangleOverlapsUnitCube cuts a
// triangle with (cpp/tracks_harness.cpp). The game has both in units of their own, each with its own struct of the polygon, so they
// are two units here as well.
#include "tmds_rename.h"
#include "tracks_sdk.h"

namespace tmds_m4 {

#include "m4_clip_polygon.inc"

}  // namespace tmds_m4
