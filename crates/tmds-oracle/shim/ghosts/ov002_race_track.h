/* Stand-in for src/overlay2/ov002_race_track.h (M6 glue, tmds-oracle; not game code): the fields and functions of the race that
 * the triggers, the lap rules and the HUD use. */
#ifndef TMDS_SHIM_GHOSTS_RACE_TRACK_H
#define TMDS_SHIM_GHOSTS_RACE_TRACK_H

struct RaceState;
struct TrackPiece {
    u32 id;
    u8 checkpointNumber;
    VecFx32 position;
    u8 rotation;
    u8 raised;
};
struct RaceTrack {
    RaceState* state;
    u32 pieceCount;
    TrackPiece* pieces[127];
    TrackPiece* startPiece;
    u8 checkpointCount;
    s32 lapCount;
    s32 lastCheckpointPiece;
    s32 replayMode;
    s32 followedPlayer;
};
static RaceTrack* raceTrack;

s32 raceTrackGetFollowedPlayer(RaceTrack* self);
void raceTrackOnCheckpoint(RaceTrack* self, s32 pieceIndex);
void raceTrackOnFinishLine(RaceTrack* self, s32 unused);
s32 raceTrackIndexOf(RaceTrack* self, TrackPiece* piece);
TrackPiece* raceTrackGetStart(RaceTrack* self);

#endif
