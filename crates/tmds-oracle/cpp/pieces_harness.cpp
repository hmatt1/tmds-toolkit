// Host glue for tmds-oracle (written for this project; not game code): the track-piece references.
//
// Compiled with the game's own code, cut verbatim at build time out of the decompilation into $OUT_DIR/m3 (build.rs,
// m3_extracts): from src/overlay2/ov002_track_piece_catalog.cpp the 58 s_grid_* arrays, TrackPieceShape0..57 (their
// constructors and getGrid), rotatedShapeGrid + rotateShapeGrid, trackPieceCatalog and TrackPieceCatalog's
// constructor and getShape; from src/overlay2/ov002_track_piece.cpp the 14 s_off_* tables (initialised by the
// game's FxVec3 constructor, src/collision/fx_vec3.h, at static-initialisation time as __sinit does on the DS),
// trackPieceUpdateTransform and the four trackPieceIs* predicates. The game's headers are used for TrackPieceShape,
// TrackPieceCatalog and FxVec3.
//
// Stand-ins of ours (the game's real classes drag in the renderer, resources and Lua):
// - TrackPiece: the fields the compiled functions read or write (id, shapeId, position, rotation, model, lowModel,
//   inverseMatrix); RaceSetup: environment; raceSetup points at one of ours.
// - Visual3d: a counted object with the model matrix.
// - trackPieceUpdateMarkers, trackPieceUpdateCentre: count their calls only (they place markers and the detail
//   centre, not compared here).
// - MI_CpuCopyFast, MTX_Inverse43: shim/game/nitro.h (the inverse is not computed).
#include <nitro.h>
#include <string.h>

#include <map>
#include <vector>

#include "m3_shims.h"
#include "ov002_track_piece_shape.h"
#include "ov002_track_piece_catalog.h"
#include "fx_vec3.h"
#include "fx_vec3_impl.h"

struct RaceSetup {
    s32 environment;
};

static RaceSetup tmdsRaceSetup;
static RaceSetup* raceSetup = &tmdsRaceSetup;

struct Visual3d : RefCounted {
    MtxFx43 matrix;
};

struct TrackPiece {
    s32 id;
    u32 shapeId;
    FxVec3 position;
    MtxFx43 inverseMatrix;
    RefPtr<Visual3d> model;
    RefPtr<Visual3d> lowModel;
    u8 rotation;
};

static int g_markerCalls;
static int g_centreCalls;

extern "C" void trackPieceUpdateMarkers(TrackPiece*) { g_markerCalls++; }
extern "C" void trackPieceUpdateCentre(TrackPiece*) { g_centreCalls++; }

// ---- the game's code (verbatim extracts, see the header comment) ----
#include "m3_shape_grids.inc"
#include "m3_shapes.inc"
#include "m3_catalog.inc"
#include "m3_model_offsets.inc"
#include "m3_piece_code.inc"
// ---- end of the game's code ----

static_assert(sizeof(FxVec3) == 12, "FxVec3 is three fx32");

namespace {

TrackPieceCatalog* catalog() {
    if (trackPieceCatalog == 0) {
        trackPieceCatalog = new TrackPieceCatalog();
    }
    return trackPieceCatalog;
}

FxVec3* const kOffsets[14] = {
    s_off_00, s_off_01, s_off_02, s_off_03, s_off_04, s_off_05, s_off_06,
    s_off_07, s_off_08, s_off_09, s_off_10, s_off_11, s_off_12, s_off_13,
};

}  // namespace

extern "C" {

// The shapes TrackPieceCatalog's constructor made, in its vector's order.
int tmds_pieces_shape_count(void) { return (int)catalog()->shapes.size(); }

// Shape i of the vector (i below the count): id, sx, sy, sz, unk_0b, and getGrid()'s sx*sy*sz bytes into
// grid[0..0x100) when they fit (grid_len is the product either way).
void tmds_pieces_shape(int i, int* id, unsigned char* size4, unsigned char* grid, int* grid_len) {
    TrackPieceShape* s = catalog()->shapes[i];
    *id = s->id;
    size4[0] = s->sx;
    size4[1] = s->sy;
    size4[2] = s->sz;
    size4[3] = s->unk_0b;
    int n = s->sx * s->sy * s->sz;
    *grid_len = n;
    if (n <= 0x100) {
        memcpy(grid, s->getGrid(), (size_t)n);
    }
}

// TrackPieceCatalog::getShape(shapeId)->id.
int tmds_pieces_get_shape(int shape_id) { return catalog()->getShape(shape_id)->id; }

// rotateShapeGrid(rot, shapes[i]) copied out (sx*sy*sz bytes, at most 0xFC). Precondition: rot in 0..3.
void tmds_pieces_rotate(int i, int rot, unsigned char* out) {
    TrackPieceShape* s = catalog()->shapes[i];
    const u8* r = rotateShapeGrid(rot, s);
    memcpy(out, r, (size_t)(s->sx * s->sy * s->sz));
}

// Predicate `which` (0 start, 1 finish, 2 multilap, 3 checkpoint) with raceSetup->environment = env, on a piece
// with that id, or on NULL when has_piece is 0.
int tmds_pieces_predicate(int which, int env, int has_piece, int id) {
    (void)catalog();  // the game's global catalog exists before any game code runs, as in the game
    raceSetup->environment = env;
    TrackPiece piece;
    piece.id = id;
    TrackPiece* p = has_piece ? &piece : 0;
    switch (which) {
    case 0:
        return trackPieceIsStart(p);
    case 1:
        return trackPieceIsFinish(p);
    case 2:
        return trackPieceIsMultilap(p);
    default:
        return trackPieceIsCheckpoint(p);
    }
}

// s_off_NN (nn in 0..13) as 4 x (x, y, z).
void tmds_pieces_offset_table(int nn, int* out12) {
    for (int r = 0; r < 4; r++) {
        out12[r * 3 + 0] = kOffsets[nn][r].x;
        out12[r * 3 + 1] = kOffsets[nn][r].y;
        out12[r * 3 + 2] = kOffsets[nn][r].z;
    }
}

// trackPieceUpdateTransform on a piece at position 0 with this shape id and rotation (0..3): the model matrix's
// translation it writes, and how often it called the marker and centre stand-ins. The piece id is -1 (the editor's
// arrow), which the function skips the markers for; the model's matrix starts as poison 0x5A5A5A5A.
void tmds_pieces_update_transform(int shape_id, int rot, int* out3, int* calls2) {
    // trackPieceUpdateTransform looks the shape up through the game's global trackPieceCatalog, which exists only
    // once catalog() has made it: make sure it does, whichever entry point runs first.
    (void)catalog();
    g_markerCalls = 0;
    g_centreCalls = 0;
    TrackPiece piece;
    piece.id = -1;
    piece.shapeId = (u32)shape_id;
    piece.position = FxVec3(0, 0, 0);
    piece.rotation = (u8)rot;
    memset(&piece.inverseMatrix, 0, sizeof(piece.inverseMatrix));
    Visual3d* v = new Visual3d();
    memset(&v->matrix, 0x5A, sizeof(v->matrix));
    piece.model = v;
    trackPieceUpdateTransform(&piece);
    out3[0] = piece.model.ptr->matrix._30;
    out3[1] = piece.model.ptr->matrix._31;
    out3[2] = piece.model.ptr->matrix._32;
    calls2[0] = g_markerCalls;
    calls2[1] = g_centreCalls;
}

}  // extern "C"
