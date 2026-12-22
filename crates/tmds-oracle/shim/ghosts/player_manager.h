/* Stand-in for src/race/player_manager.h (M6 glue, tmds-oracle; not game code): one player, whose movement the glue copies from
 * the game's own GhostPlayer (cpp/cars_ghost.cpp), and the target ghost, whose recording is that player's. `velocity` and `speed`
 * lie where the game's views of a player look for them. */
#ifndef TMDS_SHIM_GHOSTS_PLAYER_MANAGER_H
#define TMDS_SHIM_GHOSTS_PLAYER_MANAGER_H

#include <vector>

/* The one CarRecording is cars_ghost.cpp's; these forward to it. */
struct CarRecording {
    u32 finishTime;
    u32 getCheckpointTime(u32 checkpoint, u32 lap) { return tmdsGhostTime(checkpoint, lap); }
    void setCheckpointTime(u32 checkpoint, u32 lap, u32 time) { tmdsWriterSetTime(checkpoint, lap, time); }
};
struct RecordingRef {
    CarRecording* ptr;
    CarRecording* operator->() const { return ptr; }
};

struct PlayerView {
    u8 unk_00[0x94];
    VecFx32 velocity;
    fx32 speed;
    MtxFx43 carMatrix;
    void* physics;
    RecordingRef recording;
};
struct PlayerManager {
    std::vector<PlayerView*> players;
    u32 ghostCount;
    s32 localPlayerIndex;
};
static PlayerManager* playerManager;
static PlayerView* playerManagerGetLocalPlayer(PlayerManager* self) { return self->players[(size_t)self->localPlayerIndex]; }
static PlayerView* playerManagerGetGhost(PlayerManager* self, u32) { return self->players[0]; }

#endif
