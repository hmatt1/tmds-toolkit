// Host glue for tmds-oracle (written for this project; not game code): the car's visuals (M5). See docs/oracle.md, "M5".
//
// Everything game-side is cut from src/overlay2/ov002_player_car.cpp at build time (build.rs, m5_extracts): PlayerCar with its
// constructor and destructor, playerCarUpdate, playerCarSetLod, playerCarPlaceWheels, playerCarSetSkin, setWheel, setHubMatrix.
// The visuals are the game's Visual and Visual3d. Stand-ins of ours: the application's layer and the graphics manager, which
// record what the car asks for; the smoke, name-tag and network classes, which do nothing or throw when reached.
#include <nitro.h>

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include <new>
#include <string>
#include <vector>

#include "name_table.h"

#include "cars_internal.h"
#include "cars_sdk.h"

namespace tmds_m5_model {
struct ObjectPool;
extern "C" {
#include "m4_object_pool.inc"
}
}  // namespace tmds_m5_model

// `new (pool) T`: the game's, over plain heap blocks.
inline void* operator new(size_t size, tmds_m5_model::ObjectPool& pool) {
    return tmds_m5_model::poolAlloc(&pool, (u32)size, (u32)size);
}
inline void operator delete(void* p, tmds_m5_model::ObjectPool& pool) { tmds_m5_model::poolFree(&pool, p, 0, 0); }

namespace tmds_m5_model {

using namespace tmds_m5_sdk;

#include "ref_counted.h"
#include "fx_vec3.h"
#include "fx_vec3_impl.h"
#include "visual.h"
#include "visual3d.h"

// poolAlloc, poolFree: cpp/cars_harness.cpp.
extern "C" {
ObjectPool visual3dPool(1, "tmds");
ObjectPool visualShaderPool(1, "tmds");
}
#include "m4_visual.inc"
Visual::~Visual() {}  // the game also deletes `context`, which nothing here sets
#include "m4_visual3d.inc"
#include "m4_visual3d_next.inc"

struct ShopBlockListScreen {
#include "m4_set_model_name.inc"
};
// The game calls it by its mangled name, through this macro.
static void setModel(Visual3d* v, const NameId<GraphicsNames>& key) { ShopBlockListScreen::setModelName(v, key); }

// ---- stand-ins ----

static std::string nameText(const NameId<GraphicsNames>& name) {
    NameId<GraphicsNames> copy(name);
    const char* s = copy.c_str();
    return s != 0 ? s : "";
}

struct Layer : virtual RefCounted {
    std::vector<Visual*> visuals;  // in the order they were added
    void addVisual(Visual* v) { visuals.push_back(v); }
    void removeVisual(Visual* v) {
        for (size_t i = 0; i < visuals.size(); i++) {
            if (visuals[i] == v) {
                visuals.erase(visuals.begin() + (ptrdiff_t)i);
                return;
            }
        }
    }
};
struct Application {
    RefPtr<Layer> layer;
    RefPtr<Layer> getLayer(int i) {
        if (i != 0) {
            tmdsNotReached("another layer than 0");
        }
        return layer;
    }
};
static Application* application;

struct GraphicsManagerBase {
    std::vector<std::string> loaded, kept;
    VecFx32 modelSize;
    void loadModel(const NameId<GraphicsNames>& name, BOOL) { loaded.push_back(nameText(name)); }
    void keepModel(const NameId<GraphicsNames>& name, BOOL) { kept.push_back(nameText(name)); }
    BOOL getModelSize(const NameId<GraphicsNames>&, VecFx32* out) {
        *out = modelSize;
        return TRUE;
    }
};
static GraphicsManagerBase* graphicsManager;

struct ParticleSystem : virtual RefCounted {
    virtual void update(u32 frame) = 0;
};
struct VisualParticle : Visual {
    RefPtr<ParticleSystem> system;
    NameId<GraphicsNames> textureName;
    s32 posX, posY, posZ;
    fx32 scaleX, scaleY, scaleZ;
    VisualParticle() : posX(0), posY(0), posZ(0), scaleX(0), scaleY(0), scaleZ(0) { visualType = 4; }
};
static void visualParticleSetTexture(VisualParticle*, const NameId<GraphicsNames>&) { tmdsNotReached("the name tags"); }

// The race: player 0 is followed.
struct RaceTrack;
static RaceTrack* raceTrack;
static s32 raceTrackGetFollowedPlayer(RaceTrack*) { return 0; }
struct TrackScene;
static TrackScene* trackScene;
static s32 trackSceneGetSurface(TrackScene*, u32) { return -1; }

struct NetworkGame {
    u8 inNetworkGame;
    u32 racePlayerMask;
    u32 getLocalPlayer() { return 0; }
    const char* getPlayerName(u32) {
        tmdsNotReached("NetworkGame::getPlayerName");
        return 0;
    }
};
static NetworkGame* networkGame;

#include "race_setup.h"  // raceSetup and raceSetupGetEnvironmentName are cpp/cars_harness.cpp's
#include "io/save_tables.h"  // the constructor takes the profile's address; it reads the profile in a network race only
#include "ov002_player_car.h"

// ---- the car ----

struct CarParams;
#include "m5_car_views.inc"
template <>
#include "m5_car_overlay_ref.inc"
#include "m5_car_shader.inc"
#include "m5_car_struct.inc"

static PlayerManager* playerManager;
static VehicleConfig* vehicleConfig;
const CarParams* VehicleConfig::getCarParams(const VehicleNameId& name) { return (const CarParams*)tmdsCarParams(name.id); }

Visual3dRef::~Visual3dRef() { release(); }
RefPtr<EditorGridOverlay>::~RefPtr() { release(); }

PlayerNameText::PlayerNameText(const u8*, u8) { tmdsNotReached("PlayerNameText"); }
PlayerNameText::~PlayerNameText() {}
void PlayerNameText::update(u32) {}
void PlayerNameText::updateFromPosition(VecFx32*) { tmdsNotReached("PlayerNameText"); }
PlayerNameBacking::PlayerNameBacking(const u8*, u8) { tmdsNotReached("PlayerNameBacking"); }
PlayerNameBacking::~PlayerNameBacking() {}
void PlayerNameBacking::update(u32) {}
void PlayerNameBacking::updateFromPosition(VecFx32*) { tmdsNotReached("PlayerNameBacking"); }

FineSmokeEmitter::FineSmokeEmitter() {}
FineSmokeEmitter::~FineSmokeEmitter() {}
static void fineSmokeEmitterUpdate(FineSmokeEmitter*, FxVec3, BOOL) {}
static void fineSmokeEmitterReset(FineSmokeEmitter*) {}
static VisualParticle* fineSmokeEmitterCreateVisual(FineSmokeEmitter*) { return new VisualParticle(); }
static void sprayEmitterReset(SprayEmitter*) { tmdsNotReached("SprayEmitter"); }

#include "m5_car_helpers.inc"
extern "C" {
#include "m5_car_drift.inc"
}
#include "m5_car_constructor.inc"
#include "m5_car_functions.inc"

// ---- the run ----

static PlayerCar* g_car;
static PlayerView g_players[2];
static VehicleNameId* g_name;
static TmdsCarsParts* g_parts;

static void mtxOut(const MtxFx43& m, int* out) { memcpy(out, &m, sizeof(m)); }
static void poison(MtxFx43& m) {
    for (int i = 0; i < 12; i++) {
        m.a[i] = TMDS_CARS_POISON;
    }
}

}  // namespace tmds_m5_model

using namespace tmds_m5_model;

void tmdsModelDelete() {
    delete g_car;
    g_car = 0;
    g_parts = 0;
    delete g_name;
    g_name = 0;
    delete playerManager;
    playerManager = 0;
    delete networkGame;
    networkGame = 0;
    delete graphicsManager;
    graphicsManager = 0;
    delete application;
    application = 0;
}

// The car as PlayerCarList::createCar makes it, shown as PlayerCarList::update shows it: the local player's at level 0, another
// player's (far away from the followed one) at level 2; then one playerCarUpdate, after which a level-0 car's wheels are visible.
void tmdsModelNew(int environment, int skin, int far_, const int* modelSize3) {
    tmdsModelDelete();
    application = new Application();
    application->layer = new Layer();
    graphicsManager = new GraphicsManagerBase();
    memcpy(&graphicsManager->modelSize, modelSize3, 12);
    networkGame = new NetworkGame();
    memset(networkGame, 0, sizeof(*networkGame));
    playerManager = new PlayerManager();
    for (u32 i = 0; i < 2; i++) {
        g_players[i].index = i;
        playerManager->players.push_back(&g_players[i]);
    }
    playerManager->localPlayerIndex = 0;
    playerManager->lastRecordingGhost = -1;
    for (int i = 0; i < 8; i++) {
        for (int j = 0; j < 8; j++) {
            playerManager->distancesSq[i][j] = 0x7fffffff;
        }
    }
    raceSetup->environment = environment;
    g_name = new VehicleNameId(raceSetupGetEnvironmentName(raceSetup, environment));
    g_car = new PlayerCar((intptr_t)&g_players[far_ ? 1 : 0], (intptr_t)g_name, skin);
    playerCarSetLod(g_car, far_ ? 2 : 0, 0);
    playerCarUpdate(g_car);
}

int tmdsModelSizeY() { return g_car->modelSizeY; }
int tmdsModelShownLod() { return g_car->shownLod; }

void tmdsModelBegin(TmdsCarsParts* parts) {
    memset(parts, 0, sizeof(*parts));
    g_parts = parts;
    MtxFx43 none;
    poison(none);
    for (int i = 0; i < 4; i++) {
        mtxOut(none, parts->givenWheels[i]);
        mtxOut(none, parts->givenHubs[i]);
        mtxOut(none, parts->drawnHubs[i]);
        g_car->wheelMatrices[i] = none;
        g_car->hubMatrices[i] = none;
        g_car->wheels[i]->matrix = none;
        if (g_car->hubs[i] != 0) {
            g_car->hubs[i]->matrix = none;
        }
    }
    g_car->body->matrix = none;
    g_car->shadow->matrix = none;
}

void tmdsModelSetWheel(int i, const MtxFx43* m, u8 contact, s32 surface, s32 compression) {
    if (g_parts != 0 && i >= 0 && i < 4) {
        g_parts->wheelCalls++;
        mtxOut(*m, g_parts->givenWheels[i]);
        g_parts->contact[i] = contact;
        g_parts->surface[i] = surface;
        g_parts->compression[i] = compression;
    }
    static_cast<PlayerCarView*>(g_car)->setWheel(i, m, contact, surface, compression);
}

void tmdsModelSetHub(int i, const MtxFx43* m) {
    if (g_parts != 0 && i >= 0 && i < 4) {
        g_parts->hubCalls++;
        mtxOut(*m, g_parts->givenHubs[i]);
    }
    static_cast<PlayerCarView*>(g_car)->setHubMatrix(i, m);
}

void tmdsModelPlace(const MtxFx43* carMatrix, fx32 bodyRoll) {
    g_car->matrix = *carMatrix;
    g_car->bodyRoll = bodyRoll;
    playerCarUpdate(g_car);
    if (g_parts == 0) {
        return;
    }
    TmdsCarsParts* o = g_parts;
    mtxOut(g_car->body->matrix, o->body);
    mtxOut(g_car->shadow->matrix, o->shadow);
    o->bodyVisible = g_car->body->visible;
    o->shadowVisible = g_car->shadow->visible;
    for (int i = 0; i < 4; i++) {
        mtxOut(g_car->wheels[i]->matrix, o->drawnWheels[i]);
        o->wheelsVisible += g_car->wheels[i]->visible != 0;
        if (g_car->hubs[i] != 0) {
            o->hasHubs++;
            mtxOut(g_car->hubs[i]->matrix, o->drawnHubs[i]);
            o->hubsVisible += g_car->hubs[i]->visible != 0;
        }
    }
    g_parts = 0;
}

extern "C" {

// The car's visual i in the order the constructor added them (the smoke's left out): its model's name as its NameId holds it
// (lower case, '\'); draw order, visible, shadow volume, and whether it is the body. NULL past the last.
const char* tmds_cars_visual(int i, int* out4) noexcept {
    static std::string text;
    if (application == 0) {
        return 0;
    }
    const std::vector<Visual*>& all = application->layer->visuals;
    for (size_t k = 0; k < all.size(); k++) {
        if (all[k]->visualType != 1 || i-- != 0) {
            continue;
        }
        Visual3d* v = static_cast<Visual3d*>(all[k]);
        out4[0] = v->drawOrder;
        out4[1] = v->visible;
        out4[2] = v->shadowVolume;
        out4[3] = v == g_car->body.ptr;
        text = nameText(v->modelName);
        return text.c_str();
    }
    return 0;
}

// Model i that loadModel (kept 0) or keepModel (kept 1) was asked for. NULL past the last.
const char* tmds_cars_loaded(int kept, int i) noexcept {
    if (graphicsManager == 0) {
        return 0;
    }
    const std::vector<std::string>& v = kept ? graphicsManager->kept : graphicsManager->loaded;
    return i >= 0 && (size_t)i < v.size() ? v[(size_t)i].c_str() : 0;
}

// The body's material: how many counted pointers hold it (the body's, and each hub's in the Stadium), read through the
// game's cast from Visual to VisualShader; and the shadow's direction.
int tmds_cars_material(int* out4) noexcept {
    if (g_car == 0) {
        return 2;
    }
    out4[0] = matOf(g_car->body)->refCount;
    out4[1] = g_car->shadowDirX;
    out4[2] = g_car->shadowDirY;
    out4[3] = g_car->shadowDirZ;
    return 0;
}

}  // extern "C"

void tmdsModelSetSkin(int skin) { playerCarSetSkin(g_car, skin); }

// Both declarations of CarParams describe the same bytes: cpp/cars_harness.cpp asserts the full one.
static_assert(offsetof(CarParams, frontWheel) == 0x5c && offsetof(CarParams, rearWheel) == 0x68 &&
                  offsetof(CarParams, rpmMin) == 0xa8 && offsetof(CarParams, rpmMax) == 0xac,
              "the view of CarParams");
