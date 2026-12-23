/* Stand-in for src/overlay2/ov002_track_piece.h (M10 glue, tmds-oracle; not game code): a placed piece with the fields the race's
 * update reads. The pieces come placed from the track's loader, which the track reference (M4) compares. */
#ifndef TMDS_SHIM_SIM_TRACK_PIECE_H
#define TMDS_SHIM_SIM_TRACK_PIECE_H

struct TrimeshPrimitive;
struct TmdsModel {
    MtxFx43 matrix;
};
struct TmdsModelRef {
    TmdsModel* ptr;
    TmdsModel* operator->() const { return ptr; }
    operator TmdsModel*() const { return ptr; }
};
struct TrackPiece {
    s32 id;
    NameId<GraphicsNames> dupCollisionName;
    u8 checkpointNumber;
    FxVec3 position;
    VecFx32 gridPos;
    MtxFx43 inverseMatrix;
    TmdsModelRef model;
    u8 rotation, collisionEnabled, raised;
    TrimeshPrimitive* collision;
    TrackPiece* pillars[4];
    TmdsModelRef getModel() { return model; }
};

#endif
