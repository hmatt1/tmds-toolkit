/* Stand-in for src/race/player_manager.h (M10 glue, tmds-oracle; not game code). The game's files see a player through views with
 * the DS's byte offsets, which a 64-bit host does not have; here a PlayerView is the game's own LocalPlayer, with the recording a
 * ghost has. */
#ifndef TMDS_SHIM_SIM_PLAYER_MANAGER_H
#define TMDS_SHIM_SIM_PLAYER_MANAGER_H

#include <vector>

#include "ov002_local_player.h"
#include "recording_manager.h"

struct PlayerView : LocalPlayer {
    Ptr<CarRecording> recording;
    PlayerView(s32 index_) : LocalPlayer(index_) {}
};
struct PlayerManager {
    std::vector<PlayerView*> players, unk_0C, unk_18, ghosts;
    u32 ghostCount;
    s32 localPlayerIndex;
    fx64 distancesSq[8][8];
};
static PlayerManager* playerManager;

PlayerView* playerManagerGetLocalPlayer(PlayerManager* self);
PlayerView* playerManagerGetGhost(PlayerManager* self, u32 ghostIndex);
void playerManagerStartAll(PlayerManager* self);
void playerManagerResetAll(PlayerManager* self);
void playerManagerUpdateAll(PlayerManager* self, int frames);
void playerManagerUpdateDistances(PlayerManager* self, PlayerView* player);
bool playerIndexLess(PlayerView* a, PlayerView* b);

#endif
