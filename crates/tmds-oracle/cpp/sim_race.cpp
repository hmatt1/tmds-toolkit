// Host glue for tmds-oracle (written for this project; not game code): whole race updates (M10). See docs/oracle.md, "M10".
//
// The game's own `RaceModeRace::update` runs here, and in it `updateRace` with everything that can influence the drive: the pad,
// the recorder, the car's physics with the queued rays through the collision meshes, the player, the near pieces, the triggers,
// the race's rules, the clock and the countdown. All of it is cut from the user's checkout at build time (build.rs,
// sim_extracts) or included whole.
//
// Stand-ins of ours: shim/sim/*.h, and below: the file table, the placed pieces (as the track reference compares them), the
// parameters of a car (the car reference's own VehicleConfig read them), the HUD's panels, cameras, sound, drawing. None of them
// gives anything back that the update uses. Guards of ours never choose a result: a sixth near piece ends the run where the game
// would write outside its object.
//
// The entry points give and take states as rows of ints, in one order for reading and writing (carFields, raceFields).
#include <nitro.h>

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <algorithm>
#include <list>
#include <map>
#include <new>
#include <stdexcept>
#include <string>
#include <vector>

#include "name_table.h"

#include "cars_internal.h"
#include "ghosts_sdk.h"
#include "sim_rename.h"

extern "C" {
void tmds_oracle_normalize_path(char* path);  // cpp/normalize_path_harness.cpp: the game's normalizePath
int tmds_cars_surface(int surface, int* out6);  // cpp/cars_harness.cpp
}

namespace tmds_sim {
struct ObjectPool;
extern "C" {
#include "m4_object_pool.inc"
void poolRelease(ObjectPool* pool);
}
}  // namespace tmds_sim

inline void* operator new(size_t size, tmds_sim::ObjectPool& pool) {
    return tmds_sim::poolAlloc(&pool, (u32)size, (u32)size);
}
inline void operator delete(void* p, tmds_sim::ObjectPool& pool) { tmds_sim::poolFree(&pool, p, 0, 0); }

namespace tmds_sim {

using namespace tmds_m6_sdk;

#include "ref_counted.h"
#include "fx_vec3.h"
#include "fx_vec3_impl.h"
#include "file_stream.h"

static std::string g_fault;

void* poolAlloc(ObjectPool*, u32 size, u32) { return ::operator new(size); }
void poolFree(ObjectPool*, void* block, u32, u32) { ::operator delete(block); }
void poolRelease(ObjectPool*) {}

extern "C" int stricmp(const char* a, const char* b) {
    for (;; a++, b++) {
        int x = (unsigned char)*a, y = (unsigned char)*b;
        x = x >= 'A' && x <= 'Z' ? x + 0x20 : x;
        y = y >= 'A' && y <= 'Z' ? y + 0x20 : y;
        if (x != y || x == 0) {
            return x - y;
        }
    }
}

// ---- files: the collision meshes ----

struct TmdsFile {
    const u8* data;
    s32 len;
};
static std::map<std::string, TmdsFile> g_files;
static std::string normalized(const char* path) {
    std::string s(path);
    s.push_back('\0');
    tmds_oracle_normalize_path(&s[0]);
    s.resize(strlen(s.c_str()));
    return s;
}
struct MemoryFile : FileStream {
    const TmdsFile* file;
    s32 pos;
    explicit MemoryFile(const TmdsFile* f) : file(f), pos(0) {}
    virtual BOOL isOpen() { return file != 0; }
    virtual s32 read(void* buf, s32 size) {
        s32 n = file != 0 ? file->len - pos : 0;
        n = n > size ? size : n;
        if (n <= 0) {
            return 0;
        }
        memcpy(buf, file->data + pos, (size_t)n);
        pos += n;
        return n;
    }
    virtual s32 write(const void*, u32) { return -1; }
    virtual void close() { pos = 0; }
    virtual s32 getSize() { return file != 0 ? file->len : 0; }
};
struct TmdsFileSystem {
    FileStream* open(const char* path, int) {
        std::map<std::string, TmdsFile>::const_iterator it = g_files.find(normalized(path));
        return new MemoryFile(it == g_files.end() ? 0 : &it->second);
    }
};
static TmdsFileSystem tmdsFileSystem;
static TmdsFileSystem* fileSystem = &tmdsFileSystem;

// ---- time, random numbers, the pad ----

#include "startup_globals.h"
#include "m5_frame_time.inc"
#include "timer.h"
#include "m6_timer.inc"
#include "core/random_generators.cpp"

#include "input.h"
Input* inputDevice;
static u16 g_pad;  // what the hardware's register says
static u16 PAD_Read() { return g_pad; }
static BOOL PAD_DetectFold() { return FALSE; }
#include "sim_pad_keys.inc"
// The touch panel: never touched, mode 0.
struct TPData {
    u16 x, y, touch, validity;
};
static void TP_RequestCalibratedSampling(TPData*) { tmdsNotReached("TP_RequestCalibratedSampling"); }
static u16 TP_GetLatestIndexInAuto() { return 0; }
static void TP_GetCalibratedPoint(TPData*, const TPData*) {}
#include "sim_pad_touch.inc"
BOOL PadTouchInput::isReleased(int) { return FALSE; }
u16 PadTouchInput::getPreviousKeys() { return prevKeys; }
u16 PadTouchInput::getKeys() { return keys; }
void PadTouchInput::setTouchMode(int, int) {}
u8 PadTouchInput::isTouching() { return 0; }
void PadTouchInput::getTouchPoint(int, s32*, s32*) {}
s32 PadTouchInput::getTouchPointCount() { return 0; }
BOOL PadTouchInput::isTouchStarted() { return FALSE; }
BOOL PadTouchInput::isTouchEnded() { return FALSE; }

// ---- the race setup ----

#include "race_setup.h"
extern "C" void raceSetupShuffleTracks(RaceSetup*) {}
#include "m5_race_setup.inc"

// ---- collision ----

#include "graphics_manager.h"
#include "visual.h"
#include "collision_shape.h"
#include "collision/collision_shape.cpp"
#include "sim_collision_world_h.inc"
#include "collision_grid.h"
#include "collision/collision_grid.cpp"
#include "collision_mesh.h"

ObjectPool spherePrimitivePool(1, "tmds");
ObjectPool box3dPrimitivePool(1, "tmds");
ObjectPool plane3dPrimitivePool(1, "tmds");
ObjectPool trimeshPrimitivePool(1, "tmds");

void CollisionMesh::parseMaterialValues(MaterialProperties*, const char*) {}  // not read by any query
#include "m4_collision_mesh.inc"
#include "sim_query_box.inc"

// As in cpp/tracks_harness.cpp: a hit asks only whether the shape has materials.
static inline void addShapeMaterial(CollisionShape* self, const CameraNameId& id, MaterialProperties*) {
    self->materials.push_back(ShapeMaterial());
    self->materials.back().name = id;
}
#include "m4_trimesh.inc"
#include "sim_trimesh.inc"
void TrimeshPrimitive::transform(u32, u32) { tmdsNotReached("TrimeshPrimitive::transform"); }
void TrimeshPrimitive::vf4(u32, u32) { tmdsNotReached("TrimeshPrimitive::vf4"); }
void TrimeshPrimitive::rebuildGrid(u32, u32, u32) { tmdsNotReached("TrimeshPrimitive::rebuildGrid"); }
void TrimeshPrimitive::drawDebug(u32, u32) {}

CollisionWorld::CollisionWorld() : queryMask(0), queryExclude(0), unk_3C(0), unk_40(0) {}
CollisionWorld::~CollisionWorld() {}
CollisionShape* CollisionWorld::createSphere(fx32, u32) {
    tmdsNotReached("createSphere");
    return 0;
}
CollisionShape* CollisionWorld::createBox(const VecFx32*, u32) {
    tmdsNotReached("createBox");
    return 0;
}
CollisionShape* CollisionWorld::createTrimeshWithGrid(const NameId<GraphicsNames>&, u32, u32, u32, u32) {
    tmdsNotReached("createTrimeshWithGrid");
    return 0;
}
BOOL CollisionWorld::collideShapes(CollisionShape*, CollisionShape*, CollisionHit*) {
    tmdsNotReached("collideShapes");
    return FALSE;
}
BOOL CollisionWorld::collideShape(CollisionShape*, CollisionHit*, u32, u32) {
    tmdsNotReached("collideShape");
    return FALSE;
}
void CollisionWorld::removeAllShapes() { shapes.clear(); }
void CollisionWorld::releaseMeshes() {}
void CollisionWorld::drawDebug(u32, u32) {}
#include "sim_collision_world.inc"

// One mesh per name, loaded when a shape is made of it, as CollisionMeshTable::create does.
struct MeshEntry {
    NameId<GraphicsNames> name;
    RefPtr<CollisionMesh> mesh;
};
static std::vector<MeshEntry> g_meshes;
template <>
ResourceTable<CollisionMeshTable>::Handle ResourceTable<CollisionMeshTable>::get(const NameId<GraphicsNames>& name, BOOL) {
    Handle h;
    for (size_t i = 0; i < g_meshes.size(); i++) {
        if (g_meshes[i].name == name) {
            h.p = g_meshes[i].mesh;
            return h;
        }
    }
    MeshEntry e;
    e.name = name;
    e.mesh = new CollisionMesh();
    const char* text = e.name.c_str();
    if (text == 0 || strlen(text) <= 5 || !e.mesh->load(text)) {
        throw std::runtime_error(std::string("collision mesh not loaded: ") + (text != 0 ? text : "(no name)"));
    }
    e.mesh->loading = 0;
    e.mesh->loaded = 1;
    g_meshes.push_back(e);
    h.p = e.mesh;
    return h;
}

// ---- the car ----

#define CollisionWorldBase CarWorldView
#define CollisionWorldHolder CarWorldHolder
#include "car/car_physics.cpp"
#undef CollisionWorldBase
#undef CollisionWorldHolder
template <class T>
T* CarWorldHolder<T>::s_instance;
#include "car/car_wheel.cpp"
#include "overlay2/ov002_gearbox.cpp"

VehicleConfig* vehicleConfig;
#include "sim_vehicle_config.inc"
// The numbers as the car reference's VehicleConfig::loadParams read them from the ROM's script.
void VehicleConfig::loadParams() {
    static const char* const names[3] = {"Stadium", "Desert", "Rally"};
    for (int i = 0; i < 3; i++) {
        VehicleNameId name(names[i]);
        CarParams params;
        memcpy((void*)&params, tmdsCarParams(name.id), sizeof(params));
        carParams.push_back(params);
        carNames.push_back(name);
        carIndices[name] = i;
    }
    for (int i = 0; i < 12; i++) {
        int s[6];
        if (tmds_cars_surface(i, s) != 0) {
            throw std::runtime_error("the car reference has no surfaces");
        }
        surfaceParams[i].loaded = (u8)s[0];
        surfaceParams[i].sideFriction = s[1];
        surfaceParams[i].steerWhenFast = s[2];
        surfaceParams[i].steerWhenSlow = s[3];
        surfaceParams[i].angularFrictionYGround = s[4];
        surfaceParams[i].normalDrivingFriction = s[5];
    }
}
VehicleConfig::VehicleConfig() : overrideElasticity(0), elasticityOverride(0), unk_2A8(0) { loadParams(); }

// ---- the players and the recording ----

#include "ov002_track_piece.h"
#include "ov002_race_track.h"
RaceTrack* raceTrack;

#include "player_manager.h"
#include "ov002_trigger_list.h"

// The game's files declare getPlayerCarMatrix with the matrix type each of them wants.
static MtxFx43* carMatrix(Player* self) { return &self->car->matrix; }
static CameraTarget* carMatrixAsTarget(Player* self) { return (CameraTarget*)(void*)&self->car->matrix; }
static RowMtx43* carMatrixAsRows(Player* self) { return (RowMtx43*)(void*)&self->car->matrix; }

static u32 recordingBufferSize = 0x1e000;
extern "C" {
RecordingManager* recordingManager;
}
#include "m5_recording.inc"
#include "m5_recording_views.inc"
#define getPlayerCarMatrix carMatrixAsRows
#define CAR ((PlayerCarWheelsView*)player->car)
#include "m5_recording_write.inc"
#undef CAR
#undef getPlayerCarMatrix
void CarRecording::func_0209e46c() {}
RecordingManager::RecordingManager() : sharedBuffer(0) {}
RecordingManager::~RecordingManager() { delete[] sharedBuffer; }
#include "sim_recording_manager.inc"

// What the race state's files ask of the rest of the game.
struct NetworkGame {
    u8 inNetworkGame;
};
static NetworkGame tmdsNetworkGame;
static NetworkGame* networkGame = &tmdsNetworkGame;
struct CarAudio {};
static CarAudio* carAudio;
static CarAudio* carAudioGetInstance() {
    static CarAudio audio;
    return &audio;
}
static void carAudioReset(CarAudio*) {}
static void carAudioFadeIn(CarAudio*, int) {}
static int g_horns;  // in the last update
static void carAudioPlayHorn(CarAudio*) { g_horns++; }
static void carAudioSetRpmFromSpeed(CarAudio*, int) {}
static void carAudioUpdateSkids(CarAudio*, BOOL, BOOL, BOOL) {}
static void carAudioPlayBoundsHit(CarAudio*) {}
static void carAudioPlayCollision(CarAudio*, s32, const VecFx32*, fx32, fx32) {}
static CarRumble* carRumbleGetInstance() { return getCarRumbleInstance(); }
static void playerCarSetBrakeLights(PlayerCar*, bool) {}
static void playerCarSetReverseLights(PlayerCar*, bool) {}
static void playerCarResetParticles(PlayerCar*) {}
struct PlayerCarList {
    void update() {}
    void updateLods() {}
};
static PlayerCarList tmdsPlayerCarList;
static PlayerCarList* playerCarList = &tmdsPlayerCarList;
struct BrightnessFade {
    u8 fading;
};
static BrightnessFade tmdsBrightnessFade;
static BrightnessFade* brightnessFade = &tmdsBrightnessFade;
static void brightnessFadeToWhite(BrightnessFade*, int, int, int) {}
static void brightnessFadeToNormal(BrightnessFade*, int, int, int) {}
static void saveScreenShowResult(s32, int, int, int) {}
struct ParticleManager;
static ParticleManager* particleManager;
static void particleManagerUpdate(ParticleManager*) {}
struct ProfileProgress {
    void countReset(s32) {}
    void countChallenge(s32) {}
};
struct SaveTables {
    s32 profile;
    struct {
        void* table;
    } tables[16];
};
static SaveTables tmdsSaveTables;
static SaveTables* saveTables = &tmdsSaveTables;
struct TmdsLayer {
    struct {
        MtxFx43 matrix;
    } * camera;
};
struct Application {
    SmallRandom random;
    u32 updateCount;
    void seedRandom() {}
    TmdsLayer* getLayer(int) {
        tmdsNotReached("Application::getLayer");
        return 0;
    }
};
static Application tmdsApplication;
static Application* application = &tmdsApplication;

#include "game_state.h"
void GameState::load(u32) {}
void GameState::unload(u32) {}
struct StateMachine {
    GameState* current;
    int next;
    void setNextState(int state) { next = state; }
};
static StateMachine tmdsStateMachine;
static StateMachine* stateMachine = &tmdsStateMachine;
// The state of the machine while a track or puzzle is driven in the editor: always driving.
struct TrackEditor : GameState {
    u8 testDriving;
    TrackEditor() : GameState(0x56, 2), testDriving(1) {}
    virtual ~TrackEditor() {}
    virtual void enter(int) {}
    virtual void update(int) {}
};

struct VisualShader {
    u8 lampAlpha0, lampAlpha1, lampAlpha2;
};
struct Visual3dView {
    VisualShader* shader;
};
struct Visual3dRef {
    Visual3dView* ptr;
};
struct TrackScene {
    MtxFx43 startMatrix;
    Visual3dRef startModel;
};
static TrackScene tmdsTrackScene;
static TrackScene* trackScene = &tmdsTrackScene;
static void trackSceneSetStartModel(TrackScene*, TmdsModel*) {}
static void trackSceneUpdate(TrackScene*) {}
#include "collision/matrix_math.h"
#include "sim_track_scene.inc"

// ---- the HUD: the race clock is the game's, the panels show nothing ----

struct SpriteStandIn {
    u8 visible;
};
struct SpriteHandle {
    SpriteStandIn* ptr;
    operator bool() const { return ptr != 0; }
    SpriteStandIn* operator->() const { return ptr; }
};
// The fields of the game's class (src/overlay2/ov002_hud_timer.h) but for the layer.
struct HudTimer {
    SpriteHandle digits[8], unk_20;
    Timer time;
    s32 digitCell, separatorCell;
    u8 shown, running;
    s32 cellResetFrames, redrawHoldFrames, blinkFrames;
    u8 dashes;
    s32 resetTime;
    void updateDigits() {}
    void setTime(s32 seconds);
    void update(s32 frames);
    void setShown(u8 show);
};
#include "sim_hud_timer.inc"
struct Panel {
    void update(int) {}
    void reset() {}
    void setShown(int) {}
    void setLaps() {}
    void setRetries(int) {}
    void setTime(s32) {}
    void blinkRetries(int) {}
    void setNodesVisible(int) {}
    void update() {}
};
struct HudBacking {
    u8 showSplit, splitTimeOnly;
};
struct Visual2dMap {
    s32 scrollX, scrollY;
    u8 fullScreen, visible;
};
struct MapRef {
    Visual2dMap* ptr;
};
struct RaceHud {
    HudTimer raceClock;
    u8 unk_03C[0x40];  // the messages panel's bytes, written by the drive from a placed piece
    // The same words as in raceClock: race_state.cpp and update_race.cpp know them by other names.
    s32& raceTime;
    u8& clockRunning;
    u8* unk_128;
    MapRef bottomBackground;
    u8 bottomScrolls, topShown, targetPanelShown, retriesShown, countdownShown, splitShown, letterboxOn, bottomShown, clockShown;
    s32 bottomScrollX, bottomScrollY, splitFrames, topStripHideFrames;
    Panel speedometer, lapCounter, messages, targetPanel, retriesPanel, countdown, splitTime, splitDiff, hotSeatPanel, networkPanel;
    HudBacking backingStore;
    HudBacking* backing;
    Panel trees;
    Panel *topTree, *bottomTree;
    Visual2dMap strip;
    Visual2dMap* topStrip;
    RaceHud()
        : raceClock(), unk_03C(), raceTime(raceClock.time.seconds), clockRunning(raceClock.running), unk_128((u8*)(void*)&raceClock),
          bottomBackground(), bottomScrolls(0), topShown(1), targetPanelShown(1), retriesShown(1), countdownShown(1),
          splitShown(0), letterboxOn(0), bottomShown(1), clockShown(1), bottomScrollX(0), bottomScrollY(0), splitFrames(0),
          topStripHideFrames(0), backingStore(), backing(&backingStore), topTree(&trees), bottomTree(&trees), strip(),
          topStrip(&strip) {}
};
static RaceHud* raceHud;
static void raceHudUpdateNetIcon(RaceHud*) {}
static void raceHudUpdateLetterbox(RaceHud*) {}
static void raceHudSetupTargets(RaceHud*) {}
static void raceHudShowSplitGhost(RaceHud*, u32) {}
static void raceHudShowSplitHotSeat(RaceHud*, u32) { tmdsNotReached("raceHudShowSplitHotSeat"); }
static void raceHudUpdateBest(RaceHud*) {}
static void raceHudOnCheckpoint(RaceHud*, u32) {}
static void raceHudShowTop(RaceHud*) {}
static void raceHudShowBottom(RaceHud*) {}
static void raceHudHideBottom(RaceHud*) {}
#include "sim_race_hud.inc"

// ---- the player ----

// src/core/pad_input.cpp's class, whose first five fields src/overlay2/ov002_local_player.cpp knows as `controls`.
struct PadInput {
    union {
        PlayerInput controls;
        struct {
            u8 throttle, brake;
            s8 steer;
            s32 gear;
            u8 unk_0C;
        };
    };
    s32 throttleKey, brakeKey, unk_18, steerLeftKey, steerRightKey, unk_24, unk_28, keyScheme;
    u8 swapHands;
    s32 gearCount;
};
static PadInput tmdsPadInput;
static PadInput* padInput = &tmdsPadInput;
#include "sim_pad_input.inc"

#define getPlayerCarMatrix carMatrix
#include "m5_player.inc"
#undef POS
Player::~Player() {}
void Player::load() {}
void Player::unload() {}
void Player::setActive(u8 active_) { active = active_; }
void Player::start() {}
void Player::vf6() {}
void Player::vf7() {}
void Player::setFinishTime(u32) {}
s32 Player::isInAir() { return 0; }
void Player::vf13() {}
void Player::vf14() {}

#include "m5_local_player.inc"
#include "race_state.h"
#include "sim_local_player.inc"
#undef getPlayerCarMatrix
LocalPlayer::~LocalPlayer() {}
void LocalPlayer::load() { tmdsNotReached("LocalPlayer::load"); }
void LocalPlayer::unload() {}
void LocalPlayer::vf13() {}
void LocalPlayer::vf14() {}
typedef TmdsCamera CarMountedCameraView;
#define getPlayerCarMatrix carMatrixAsTarget
#include "sim_local_player_update.inc"
#undef getPlayerCarMatrix

// The physics' view of the car is the same bytes as the player's (the DS's offsets, no pointers).
static_assert(offsetof(PlayerCarView, steering) == offsetof(PlayerCarWheelsView, steering) &&
                  offsetof(PlayerCarView, bodyRoll) == offsetof(PlayerCarWheelsView, bodyRoll) &&
                  offsetof(PlayerCar, gear) == 0x288 && offsetof(PlayerCarView, modelSizeY) == 0x27c,
              "one car, three views");
void PlayerCarView::setWheel(int i, const MtxFx43*, u8, s32, s32 compression) {
    ((PlayerCarWheelsView*)(void*)this)->wheelCompression[i] = compression;
}
void PlayerCarView::setHubMatrix(int, const MtxFx43*) {}

#define getPlayerCarMatrix carMatrix
#include "sim_player_manager.inc"
#undef getPlayerCarMatrix

// ---- the triggers ----

#include "collision/trigger_plane.cpp"
#include "collision/trigger.cpp"
#include "collision/checkpoint_trigger_part.cpp"
#define TMDS_PLAYER_VELOCITY offsetof(Player, velocity)
#define getPlayerCarMatrix carMatrixOfView
#define CollisionVertex TriggerListVertex  // the file has a type of its own under this name
#include "sim_trigger_list.inc"
#undef CollisionVertex
extern "C" MtxFx43* carMatrixOfView(PlayerVelocityView* self) { return carMatrix((PlayerView*)(void*)self); }
#undef getPlayerCarMatrix
#undef POS
void TrackObjectSetup::addElement(MovableObjectList*) {}
void TrackObjectSetup::removeElement(MovableObjectList*) {}
static TrackObjectSetup tmdsTrackObjectSetup;
extern "C" {
TrackObjectSetup* trackObjectSetup = &tmdsTrackObjectSetup;
}
#include "ov002_editor_grid_decls.h"
#include "m6_finish_part_struct.inc"
#include "m6_finish_part.inc"
template <int N>
#include "m6_checkpoint_trigger.inc"
template <int N>
#include "m6_checkpoint_trigger_flag.inc"
template <>
#include "m6_checkpoint_trigger_debug.inc"
template <int N>
#include "m6_finish_trigger.inc"
template <int N>
#include "m6_finish_trigger_flag.inc"
typedef CheckpointTrigger_T<0> CheckpointTrigger;
typedef FinishLineTrigger_T<0> FinishLineTrigger;

// The triggers as the track's loader placed them (compared by the track reference), made anew at each restart.
struct TriggerIn {
    int checkpoint, piece;
    MtxFx43 matrix;
};
static std::vector<TriggerIn> g_triggers;
static std::vector<Trigger*> g_made;  // the same, as they are now; the list owns them
static int g_checkpoints;
void raceTrackMakeFinishLines(RaceTrack*) {
    g_made.clear();
    for (size_t i = 0; i < g_triggers.size(); i++) {
        if (!g_triggers[i].checkpoint) {
            g_made.push_back(new FinishLineTrigger("finish", &g_triggers[i].matrix));
            triggerListAdd(triggerList, g_made.back());
        }
    }
}
void raceTrackMakeCheckpoints(RaceTrack* self) {
    self->checkpointCount = (u8)g_checkpoints;
    for (size_t i = 0; i < g_triggers.size(); i++) {
        if (g_triggers[i].checkpoint) {
            char name[20];
            snprintf(name, sizeof(name), "cp%d", self->pieces[g_triggers[i].piece]->checkpointNumber);
            CheckpointTrigger* c = new CheckpointTrigger(name, &g_triggers[i].matrix);
            c->part.pieceIndex = g_triggers[i].piece;
            g_made.push_back(c);
            triggerListAdd(triggerList, c);
        }
    }
}

// ---- the race ----

// The game writes a sixth near piece to nearPieces[255], 0x2d8 bytes behind the object.
struct SixthPiece {};
static TrackPiece*& tmdsNearSlot(RaceTrack* self, u8 slot) {
    if (slot >= 5) {
        throw SixthPiece();
    }
    return self->nearPieces[slot];
}
static void trackPieceSetDetailLevel(TrackPiece*, int, u8) {}
extern "C" void raceTrackUpdateDetail(RaceTrack*, VecFx32*, BOOL) {}
#include "sim_track_piece.inc"
#define getPlayerCarMatrix carMatrix
static void cameraManagerUpdate(CameraManager*, const CameraTarget*, const VecFx32*, int) {}
#include "sim_race_track.inc"
#undef getPlayerCarMatrix

// race_state.cpp finds a checkpoint's `armed` by the DS's byte offset, which is not the host's: the same byte by reference.
struct TriggerView {
    u8& checkpointArmed;
    explicit TriggerView(u8& armed) : checkpointArmed(armed) {}
};
static TriggerView* findCheckpoint(TriggerList* list, const char* name) {
    Trigger* t = triggerListFind(list, name);
    if (t == 0) {
        return 0;
    }
    alignas(TriggerView) static unsigned char place[sizeof(TriggerView)];
    return new (place) TriggerView(static_cast<CheckpointTrigger*>(t)->part.armed);
}
#include "m6_piece_info_view.inc"
static void* trackPieceCatalog;
static std::map<u32, TrackPieceInfoView> g_infos;
static TrackPieceInfoView* getPiece(void*, u32 id) {
    std::map<u32, TrackPieceInfoView>::iterator it = g_infos.find(id);
    if (it == g_infos.end()) {
        throw std::runtime_error("a piece without its catalog entry");
    }
    return &it->second;
}
#undef triggerListFind
#define triggerListFind findCheckpoint
#include "sim_race_state.inc"
#undef triggerListFind
#define triggerListFind tmdsSim_triggerListFind

#define clearNearPieces clearNearPiecesInUpdateRace
#define getPlayerCarMatrix carMatrixAsTarget
#include "sim_update_race.inc"
#undef getPlayerCarMatrix
#undef clearNearPieces

static void raceHudSetGhostChoice(RaceHud*, int) {}
#include "sim_race_mode.inc"
#include "sim_quick_race.inc"
#include "sim_platform_race.inc"

// The editor's drives. Their pieces are the race's, given by the test; palettes, texts and models show nothing.
struct EditorGrid {
    TrackPiece** pieces;
};
static EditorGrid* editorGrid;
struct EditorUi {};
static EditorUi* editorUi;
static EditorGrid tmdsNoGrid;
struct TmdsNoGraphics {
    void setSpritePalette(const NameId<GraphicsNames>&, int) {}
};
static TmdsNoGraphics tmdsNoGraphics;
// The start's model is a TmdsModel here, without a shader: its lamps, which a drive from a placed piece sets, are the same bytes for all.
struct EditorVisual {
    static u8 shader[8];
};
u8 EditorVisual::shader[8];
static void raceTrackSetPieces(RaceTrack*, TrackPiece**, BOOL) {}
static void trackPieceReloadModel(TrackPiece*) {}
static void trackSceneSetStartModel(TrackScene*, EditorVisual*) {}
static void raceHudHideTop(RaceHud*) {}
static void raceHudShowRetries(RaceHud*) {}
static void raceHudShowClock(RaceHud*) {}
static void raceHudUpdateTrackName(RaceHud*) {}
static void carAudioFadeOut(CarAudio*, int) {}
#define Visual3dView EditorVisual
#define Visual3d TmdsModel
#define graphicsManager (&tmdsNoGraphics)
#define SpriteNames GraphicsNames
#include "sim_test_drive_struct.inc"
extern "C" {
void editorTestDriveSetStart(EditorTestDrive* self, int hasStart, VecFx32* pos, u8 rot);
}
#include "sim_test_drive_can_restart.inc"
#include "sim_test_drive.inc"
#include "sim_puzzle_test_drive.inc"
#undef Visual3dView
#undef Visual3d
#undef graphicsManager
#undef SpriteNames

// ---- the run ----

static CollisionWorld* g_world;
static RaceState* g_state;
enum { RULES_RACE, RULES_QUICK, RULES_PLATFORM, RULES_PUZZLE, RULES_TEST_DRIVE };
static int g_rules;
// Where a test drive from any place begins, as TrackEditor::toggleTestDrive gives it.
static struct {
    int has;
    VecFx32 point;
    u8 rotation;
} g_from;
static TrackEditor* g_editor;
// The state's own two flags: the finish was handled; it is fading out for good (0 when it has none).
static u8 *g_finishHandled, *g_fadingOut;
static PadTouchInput* g_padTouch;
static PlayerView* g_player;
static CarPhysics* g_car;  // owned by vehicleConfig
static RaceHud* g_hud;
static std::vector<TrackPiece*> g_pieces;
alignas(16) static u8 g_carBytes[0x400];
alignas(16) static u8 g_raceTrackBytes[sizeof(RaceTrack)];

static void endRun() {
    delete triggerList;
    triggerList = 0;
    g_made.clear();
    g_triggers.clear();
    delete g_state;
    g_state = 0;
    g_finishHandled = g_fadingOut = 0;
    delete g_editor;
    g_editor = 0;
    raceTrack = 0;
    if (g_world != 0) {
        g_world->removeAllShapes();
    }
    for (size_t i = 0; i < g_pieces.size(); i++) {
        for (int k = 0; k < 4; k++) {
            if (g_pieces[i]->pillars[k] != 0) {
                delete g_pieces[i]->pillars[k]->model.ptr;
                delete g_pieces[i]->pillars[k];
            }
        }
        delete g_pieces[i]->model.ptr;
        delete g_pieces[i];
    }
    g_pieces.clear();
    g_infos.clear();
    if (vehicleConfig != 0) {
        for (size_t i = 0; i < vehicleConfig->cars.size(); i++) {
            delete vehicleConfig->cars[i];
        }
        vehicleConfig->cars.clear();
        delete vehicleConfig;
        vehicleConfig = 0;
    }
    g_car = 0;
    delete g_player;
    g_player = 0;
    delete playerManager;
    playerManager = 0;
    delete recordingManager;
    recordingManager = 0;
    delete g_hud;
    raceHud = g_hud = 0;
    delete g_padTouch;
    g_padTouch = 0;
    CarWorldHolder<CarWorldView>::s_instance = 0;
    delete g_world;
    g_world = 0;
    g_meshes.clear();
    delete raceSetup;
    raceSetup = 0;
}

static TrackPiece* newPiece(int id, const int* matrix12, const char* name) {
    TrackPiece* p = new TrackPiece();
    p->id = id;
    p->dupCollisionName.assign(name);
    p->checkpointNumber = 0xff;
    p->gridPos.x = p->gridPos.y = p->gridPos.z = 0;
    p->model.ptr = new TmdsModel();
    memcpy(&p->model.ptr->matrix, matrix12, 48);
    // As trackPieceUpdateTransform ends.
    MI_CpuCopyFast(&p->model.ptr->matrix, &p->inverseMatrix, sizeof(MtxFx43));
    MTX_Inverse43(&p->inverseMatrix, &p->inverseMatrix);
    p->rotation = p->collisionEnabled = p->raised = 0;
    p->collision = 0;
    for (int k = 0; k < 4; k++) {
        p->pillars[k] = 0;
    }
    return p;
}

static TrackPiece* bodyOf(int piece, int pillar) {
    if (piece < 0 || (size_t)piece >= g_pieces.size() || pillar > 3) {
        throw std::runtime_error("no such body");
    }
    TrackPiece* p = pillar < 0 ? g_pieces[piece] : g_pieces[piece]->pillars[pillar];
    if (p == 0) {
        throw std::runtime_error("no such pillar");
    }
    return p;
}

// ---- states as rows of ints ----

struct Out {
    int* at;
    template <class T>
    void operator()(T& v) {
        *at++ = (int)v;
    }
};
struct In {
    const int* at;
    template <class T>
    void operator()(T& v) {
        v = (T)*at++;
    }
};

// Everything of the car that a step reads. tests/sim_vs_game.rs has the same order.
template <class F>
static void carFields(CarPhysics* p, F& f) {
    for (int i = 0; i < 12; i++) {
        f(((fx32*)&p->matrix)[i]);
    }
    f(p->velocityX), f(p->velocityY), f(p->velocityZ);
    f(p->angularVelocityX), f(p->angularVelocityY), f(p->angularVelocityZ);
    f(p->collisionPushX), f(p->collisionPushY), f(p->collisionPushZ);
    f(p->speedMagnitude), f(p->fixRowIndex), f(p->onGround);
    for (int i = 0; i < 4; i++) {
        CarWheel* w = p->wheels[i];
        f(w->touching), f(w->contactNormal.x), f(w->contactNormal.y), f(w->contactNormal.z), f(w->compression), f(w->surface);
    }
    f(p->groundNormalX), f(p->groundNormalY), f(p->groundNormalZ);
    f(p->framesOnGround), f(p->framesInAir), f(p->upsideDown), f(p->upsideDownFloorY), f(p->restingUpsideDown);
    f(p->halfLoopFrames), f(p->throttle), f(p->brake), f(p->steerInput), f(p->steering), f(p->rampedSteering);
    f(p->steeringSpeed), f(p->drive), f(p->powerSlide), f(p->driftEnergy), f(p->torqueScale), f(p->onSpeedTrap);
    f(p->speedTrapDrive), f(p->gearbox->gear), f(p->gearbox->shiftDelay), f(p->gearbox->reverseHoldTime);
    f(p->airControlStarted), f(p->airTurnLeft), f(p->airTurnRight), f(p->airTurnStep);
    f(p->airStartVelocity.x), f(p->airStartVelocity.y), f(p->airStartVelocity.z);
    f(p->bodyRoll);
}
enum { CAR_WORDS = 12 + 9 + 3 + 24 + 3 + 5 + 6 + 6 + 4 + 4 + 3 + 1 };

// What a step works out besides: witnesses.
static void carExtras(CarPhysics* p, int* o) {
    const int all[] = {p->forwardSpeed, p->sideSpeed, p->speedFraction, p->gearbox->rpm, p->gearbox->driveForce,
                       p->gearbox->brake, p->gearbox->engineBrakeFriction, p->onSpeedBoost, p->onLoopDeLoop, p->onHalfLoop,
                       p->surfaceParams.sideFriction, p->surfaceParams.steerWhenFast, p->surfaceParams.steerWhenSlow,
                       p->surfaceParams.angularFrictionYGround, p->surfaceParams.normalDrivingFriction, p->collisionCount,
                       p->collisionImpulseX, p->collisionImpulseY, p->collisionImpulseZ, p->collisionSpinX, p->collisionSpinY,
                       p->collisionSpinZ, p->collisionNormalX, p->collisionNormalY, p->collisionNormalZ};
    memcpy(o, all, sizeof(all));
}
enum { CAR_EXTRAS = 25 };

// Whether the state has begun to leave: the fade, or the next state where there is none.
static u8 raceIsOver() {
    return g_fadingOut != 0 ? *g_fadingOut : g_rules == RULES_QUICK ? stateMachine->next == 47 : stateMachine->next == 0x2d;
}

// The race: the shown matrix, 17 words, then side, inside and armed of each trigger. *count: the triggers.
template <class F>
static void raceFields(F& f) {
    for (int i = 0; i < 12; i++) {
        f(((fx32*)&g_player->matrix)[i]);
    }
    f(g_player->started), f(g_player->finishTime);
    f(g_hud->raceClock.time.seconds), f(g_hud->raceClock.time.countingDown), f(g_hud->raceClock.running);
    f(g_state->countdownRunning), f(g_state->checkpointsPassed), f(g_state->lapsLeft), f(g_state->skipFinishLine);
    f(g_state->finished), f(*g_finishHandled), f(g_state->finishDelayFrames), f(g_state->restartAllowed);
    f(g_state->respawnCheckpoint), f(raceTrack->lastCheckpointPiece), f(raceTrack->respawnCount);
    u8 over = raceIsOver();
    f(over);
    if (g_fadingOut != 0) {
        *g_fadingOut = over;
    }
}
enum { RACE_WORDS = 12 + 17 };

// What the emulator's trace tool sees (docs/studio/emulator-trace.md): it stops the real game where LocalPlayer::update begins. The
// player writes down the car and the race at just that place, then runs the game's update.
static int g_stopCar[CAR_WORDS], g_stopExtras[CAR_EXTRAS], g_stopRace[12];
struct StopPlayer : PlayerView {
    StopPlayer() : PlayerView(0) {}
    virtual void update(int frames) {
        Out out = {g_stopCar};
        carFields(g_car, out);
        carExtras(g_car, g_stopExtras);
        int* o = g_stopRace;
        *o++ = started;
        *o++ = finishTime;
        *o++ = g_hud->raceClock.time.seconds;
        *o++ = g_hud->raceClock.running;
        *o++ = g_padTouch->keys;
        *o++ = g_padTouch->prevKeys;
        for (int i = 0; i < 6; i++) {
            TrackPiece* p = i < 5 ? raceTrack->nearPieces[i] : raceTrack->currentPiece;
            *o++ = p != 0 ? raceTrackIndexOf(raceTrack, p) : -1;
        }
        PlayerView::update(frames);
    }
};

static int planeSide(const TriggerPlane& plane) { return plane.sides[0] < 0 ? -1 : plane.sides[0] > 0; }

}  // namespace tmds_sim

using namespace tmds_sim;

// 0 on success, 1 on a fault (tmds_sim_fault says which), 2 out of order, 3 a sixth near piece. Every C++ exception is caught, so
// none unwinds into Rust.
#define TMDS_ENTRY_BEGIN \
    g_fault.clear();     \
    try {
#define TMDS_ENTRY_END                \
    return 0;                         \
    }                                 \
    catch (const SixthPiece&) {       \
        return 3;                     \
    }                                 \
    catch (const std::exception& e) { \
        g_fault = e.what();           \
        return 1;                     \
    }                                 \
    catch (...) {                     \
        g_fault = "C++ exception";    \
        return 1;                     \
    }

extern "C" {

const char* tmds_sim_fault(void) noexcept { return g_fault.c_str(); }

void tmds_sim_end(void) noexcept {
    endRun();
    g_files.clear();
}

// Registers a collision file. The bytes must stay valid until tmds_sim_end.
int tmds_sim_file(const char* path, const unsigned char* data, int len) {
    TMDS_ENTRY_BEGIN
    TmdsFile f = {data, len};
    g_files[normalized(path)] = f;
    TMDS_ENTRY_END
}

// A new, empty track: the race's objects as InGameMode::enter makes them, the ground plane as trackSceneLoad makes it.
// ownTrack: one that somebody has built. The game has it as difficulty 6, and that decides more than its name (StartRaceState::enter).
// Precondition (Rust): the car reference has loaded all three cars (tmds_cars_begin).
int tmds_sim_begin(int environment, int laps, int checkpoints, int modelHeight, int rules, int ownTrack) {
    TMDS_ENTRY_BEGIN
    endRun();
    raceSetup = new RaceSetup();
    static const s32 modes[5] = {1, 3, 8, 7, 6};
    if (rules < 0 || rules > 4) {
        return 2;
    }
    g_rules = rules;
    g_from.has = 0;
    raceSetup->mode = modes[rules];
    raceSetup->difficulty = ownTrack ? 6 : 0;
    raceSetup->trackNumber = 0;
    raceSetup->environment = environment;
    g_padTouch = new PadTouchInput();
    g_pad = 0;
    padInputSetKeys(padInput, 0, 0);
    g_world = new CollisionWorld();
    CarWorldHolder<CarWorldView>::s_instance = (CarWorldView*)(void*)static_cast<CollisionWorldBase*>(g_world);
    VecFx32 up = {0, FX32_ONE, 0};
    // trackSceneLoad, ov002_track_scene.cpp:269-277: sand in the Desert, else grass.
    g_world->addShape(g_world->createPlane(&up, 0, (u32)-1, environment == 1 ? 3 : 1));
    raceHud = g_hud = new RaceHud();
    recordingManager = new RecordingManager();
    recordingManager->allocBuffer();
    memset(g_raceTrackBytes, 0, sizeof(g_raceTrackBytes));
    raceTrack = (RaceTrack*)(void*)g_raceTrackBytes;
    memset(raceTrack->grid, 0xff, sizeof(raceTrack->grid));
    raceTrack->lapCount = laps;
    raceTrack->multilap = laps != 1;
    raceTrack->pauseAllowed = 1;
    raceTrack->followedPlayer = -1;
    raceTrack->respawnKey = 0x400;
    raceTrack->restartKey = 0x800;
    raceTrack->hornKey = 0x100;
    g_checkpoints = checkpoints;
    playerManager = new PlayerManager();
    playerManager->ghostCount = 0;
    playerManager->localPlayerIndex = 0;
    g_player = new StopPlayer();
    playerManager->players.push_back(g_player);
    playerManager->unk_0C.push_back(g_player);
    memset(g_carBytes, 0, sizeof(g_carBytes));
    g_player->car = (PlayerCar*)(void*)g_carBytes;
    ((PlayerCarView*)(void*)g_carBytes)->modelSizeY = modelHeight;
    vehicleConfig = new VehicleConfig();
    static const char* const names[3] = {"Stadium", "Desert", "Rally"};
    g_player->vehicleName = VehicleNameId(names[environment]);
    // LocalPlayer::load.
    g_car = vehicleConfig->createCar(g_player->vehicleName);
    g_car->playerCar = (PlayerCarView*)(void*)g_carBytes;
    g_player->physics = g_car;
    triggerList = new TriggerList();
    if (rules == RULES_RACE) {
        RaceModeRace* s = new RaceModeRace();
        g_state = s, g_finishHandled = &s->finishHandled, g_fadingOut = &s->fadingOut;
    } else if (rules == RULES_QUICK) {
        QuickRace* s = new QuickRace();
        g_state = s, g_finishHandled = &s->finishHandled;
    } else if (rules == RULES_PLATFORM) {
        PlatformRace* s = new PlatformRace();
        g_state = s, g_finishHandled = &s->finishHandled, g_fadingOut = &s->fadingOut;
    } else if (rules == RULES_PUZZLE) {
        PuzzleTestDrive* s = new PuzzleTestDrive();
        g_state = s, g_finishHandled = &s->finishHandled, g_fadingOut = &s->fadingOut;
    } else {
        EditorTestDrive* s = new EditorTestDrive();
        g_state = s, g_finishHandled = &s->endHandled;
    }
    raceTrack->trackInfo.lapCount = (u8)laps;
    raceTrack->trackInfo.isPlatform = 0;
    editorGrid = &tmdsNoGrid;
    g_editor = new TrackEditor();
    stateMachine->current = rules >= RULES_PUZZLE ? (GameState*)g_editor : g_state;
    stateMachine->next = 0;
    TMDS_ENTRY_END
}

// The next piece: its cell, place without the model's offset, model matrix, collision name; and the catalog's ground and raised
// offset and direction.
int tmds_sim_piece(int id, const int* cell3, const int* position3, int rotation, int raised, int checkpointNumber,
                   const int* matrix12, const char* name, const int* info9) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0 || g_pieces.size() >= 127) {
        return 2;
    }
    TrackPiece* p = newPiece(id, matrix12, name);
    p->gridPos.x = cell3[0], p->gridPos.y = cell3[1], p->gridPos.z = cell3[2];
    p->position.x = position3[0], p->position.y = position3[1], p->position.z = position3[2];
    p->rotation = (u8)rotation;
    p->raised = (u8)raised;
    p->checkpointNumber = (u8)checkpointNumber;
    raceTrack->pieces[g_pieces.size()] = p;
    g_pieces.push_back(p);
    raceTrack->pieceCount = (u32)g_pieces.size();
    TrackPieceInfoView info;
    memset(&info, 0, sizeof(info));
    memcpy(&info.groundOffset, info9, 12);
    memcpy(&info.raisedOffset, info9 + 3, 12);
    memcpy(&info.direction, info9 + 6, 12);
    g_infos[(u32)id] = info;
    TMDS_ENTRY_END
}

// The next pillar of the last piece.
int tmds_sim_pillar(int id, const int* matrix12, const char* name) {
    TMDS_ENTRY_BEGIN
    if (g_pieces.empty()) {
        return 2;
    }
    for (int k = 0; k < 4; k++) {
        if (g_pieces.back()->pillars[k] == 0) {
            g_pieces.back()->pillars[k] = newPiece(id, matrix12, name);
            return 0;
        }
    }
    return 2;
    TMDS_ENTRY_END
}

int tmds_sim_trigger(int checkpoint, int piece, const int* matrix12) {
    TMDS_ENTRY_BEGIN
    TriggerIn t;
    t.checkpoint = checkpoint;
    t.piece = piece;
    memcpy(&t.matrix, matrix12, 48);
    g_triggers.push_back(t);
    TMDS_ENTRY_END
}

// The test drive will begin at this point and with this rotation, and count nothing. Before tmds_sim_race.
int tmds_sim_from(const int* point3, int rotation) {
    TMDS_ENTRY_BEGIN
    if (g_rules != RULES_TEST_DRIVE) {
        return 2;
    }
    g_from.has = 1;
    g_from.point.x = point3[0], g_from.point.y = point3[1], g_from.point.z = point3[2];
    g_from.rotation = (u8)rotation;
    TMDS_ENTRY_END
}

// The grid ([y][x][z]); then the race as the game begins it: RaceModeRace::enter from the loading state (35), `menuUpdates` race
// (races and quick races)
// updates behind the ghost menu, GhostSelectScreen::leave's raceTrackResetWithHud, and enter from the ghost menu (88).
int tmds_sim_race(const unsigned char* grid8000, int menuUpdates) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0 || g_pieces.empty()) {
        return 2;
    }
    memcpy(raceTrack->grid, grid8000, sizeof(raceTrack->grid));
    if (g_rules >= RULES_PUZZLE) {
        // TrackEditor::toggleTestDrive; a puzzle's drive has fullRun too, until startTestDrive clears it.
        EditorTestDrive* drive = static_cast<EditorTestDrive*>(g_state);
        drive->fullRun = !g_from.has;
        editorTestDriveSetStart(drive, g_from.has, &g_from.point, g_from.rotation);
        raceTrack->respawnCount = 0;
        drive->startTestDrive();
        return 0;
    }
    g_state->enter(35);
    // RaceModeRace::enter leads an own track straight into the race: there is no ghost to choose, and nothing runs before it.
    if (g_rules == RULES_PLATFORM || (g_rules == RULES_RACE && raceSetup->difficulty == 6)) {
        return 0;
    }
    for (int i = 0; i < menuUpdates; i++) {
        updateRace(raceTrack, 1);
    }
    raceTrackResetWithHud(raceTrack);
    g_state->enter(88);
    stateMachine->next = 0;
    TMDS_ENTRY_END
}

// One update: the pad read, then the race state's update.
int tmds_sim_update(int keys, int frames) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0) {
        return 2;
    }
    g_pad = (u16)keys;
    g_horns = 0;
    g_padTouch->update();
    g_state->update(frames);
    TMDS_ENTRY_END
}

int tmds_sim_car_words(int* words, int* extras) noexcept {
    *words = CAR_WORDS;
    *extras = CAR_EXTRAS;
    return 0;
}
int tmds_sim_get_car(int* o, int* extras) {
    TMDS_ENTRY_BEGIN
    if (g_car == 0) {
        return 2;
    }
    Out out = {o};
    carFields(g_car, out);
    if (out.at - o != CAR_WORDS) {
        throw std::runtime_error("CAR_WORDS is wrong");
    }
    carExtras(g_car, extras);
    TMDS_ENTRY_END
}
// The last update's car and race where LocalPlayer::update began: started, finish time, clock, clock running, buttons now and
// before, five near slots, `current`.
int tmds_sim_get_stop(int* car, int* extras, int* race12) {
    TMDS_ENTRY_BEGIN
    if (g_car == 0) {
        return 2;
    }
    memcpy(car, g_stopCar, sizeof(g_stopCar));
    memcpy(extras, g_stopExtras, sizeof(g_stopExtras));
    memcpy(race12, g_stopRace, sizeof(g_stopRace));
    TMDS_ENTRY_END
}
int tmds_sim_set_car(const int* v) {
    TMDS_ENTRY_BEGIN
    if (g_car == 0) {
        return 2;
    }
    In in = {v};
    carFields(g_car, in);
    // The game indexes its gears with this, unchecked.
    const s32 gear = g_car->gearbox->gear;
    if ((gear != -1 && gear < 1) || gear > (s32)g_car->gearbox->gears.size() || g_car->fixRowIndex > 3) {
        g_car->gearbox->gear = 1;
        g_car->fixRowIndex = 0;
        throw std::runtime_error("a gear or row the car does not have");
    }
    memcpy((void*)&g_car->prevMatrix, &g_car->matrix, sizeof(g_car->matrix));
    for (int i = 0; i < 8; i++) {
        g_car->wheelHits[i].clear();
        g_car->bodyHits[i].clear();
    }
    TMDS_ENTRY_END
}

// CarPhysics::update alone, with these buttons held.
int tmds_sim_car_step(int keys) {
    TMDS_ENTRY_BEGIN
    if (g_car == 0) {
        return 2;
    }
    g_padTouch->keys = (u16)keys;
    g_car->update();
    TMDS_ENTRY_END
}

// The stages of CarPhysics::update one by one, in its order (0..11), with what it does between them.
int tmds_sim_car_stage(int stage, int keys) {
    TMDS_ENTRY_BEGIN
    if (g_car == 0) {
        return 2;
    }
    CarPhysics* p = g_car;
    g_padTouch->keys = (u16)keys;
    switch (stage) {
    case 0:
        p->frameCount++;
        p->updateSurface();
        break;
    case 1:
        p->updateSteeringAndThrottle();
        break;
    case 2:
        p->applyDriveForce();
        break;
    case 3:
        p->applyFrictionAndGravity();
        break;
    case 4:
        p->steerAndMove();
        break;
    case 5:
        p->applyAirControl();
        break;
    case 6:
        p->updateContacts();
        break;
    case 7:
    case 9:
        for (int i = 0; i < 4; i++) {
            p->wheels[i]->clampCompression();
        }
        break;
    case 8:
        p->applySuspension();
        break;
    case 10:
        p->matrix.fixRow(p->fixRowIndex);
        p->fixRowIndex = (p->fixRowIndex + 1) & 3;
        break;
    case 11:
        p->updateWheels();
        MI_CpuCopyFast(&p->matrix, &p->prevMatrix, sizeof(RowMtx43));
        p->time += 0x44;
        break;
    default:
        return 2;
    }
    TMDS_ENTRY_END
}

int tmds_sim_get_race(int* o, int cap, int* count) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0 || cap < RACE_WORDS + 3 * (int)g_made.size()) {
        return 2;
    }
    Out out = {o};
    raceFields(out);
    if (out.at - o != RACE_WORDS) {
        throw std::runtime_error("RACE_WORDS is wrong");
    }
    for (size_t i = 0; i < g_made.size(); i++) {
        CheckpointTrigger* c = dynamic_cast<CheckpointTrigger*>(g_made[i]);
        const TriggerPlane& plane = c != 0 ? c->plane : static_cast<FinishLineTrigger*>(g_made[i])->plane;
        *out.at++ = planeSide(plane);
        *out.at++ = (g_made[i]->insideMask & 1) != 0;
        *out.at++ = c != 0 && c->part.armed;
    }
    *count = (int)g_made.size();
    TMDS_ENTRY_END
}
int tmds_sim_set_race(const int* v, int count) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0 || count != (int)g_made.size()) {
        return 2;
    }
    In in = {v};
    raceFields(in);
    // updateRace looks this piece up, unchecked.
    if (raceTrack->lastCheckpointPiece < 0 || (size_t)raceTrack->lastCheckpointPiece >= g_pieces.size()) {
        raceTrack->lastCheckpointPiece = 0;
        throw std::runtime_error("no such checkpoint piece");
    }
    memcpy(&g_player->car->matrix, &g_player->matrix, sizeof(MtxFx43));
    // The respawn point goes with its piece: what RaceState::onCheckpoint or setRespawnPoint left.
    const s32 piece = g_state->respawnCheckpoint;
    TrackPiece* p = bodyOf(piece, -1);
    const MtxFx43 start = trackScene->startMatrix;
    g_state->setRespawnPoint(&p->position, p->rotation, p);
    trackScene->startMatrix = start;
    for (int i = 0; i < count; i++) {
        CheckpointTrigger* c = dynamic_cast<CheckpointTrigger*>(g_made[i]);
        TriggerPlane& plane = c != 0 ? c->plane : static_cast<FinishLineTrigger*>(g_made[i])->plane;
        plane.sides[0] = in.at[0] < 0 ? -0xfff : in.at[0] > 0 ? FX32_ONE : 0;
        g_made[i]->insideMask = in.at[1] ? g_made[i]->insideMask | 1 : g_made[i]->insideMask & ~1;
        if (c != 0) {
            c->part.armed = (u8)in.at[2];
        }
        in.at += 3;
    }
    TMDS_ENTRY_END
}

// What writeFrame reads of the car besides its place: steering, lean, four drawn compressions; and the pad's cleaned buttons.
// How often the horn was sounded in the last update.
int tmds_sim_horns(int* count) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0) {
        return 2;
    }
    *count = g_horns;
    TMDS_ENTRY_END
}
int tmds_sim_get_shown(int* steeringLeanCompressions6, int* keys2) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0) {
        return 2;
    }
    const PlayerCarWheelsView* c = (const PlayerCarWheelsView*)(const void*)g_carBytes;
    steeringLeanCompressions6[0] = c->steering;
    steeringLeanCompressions6[1] = c->bodyRoll;
    memcpy(steeringLeanCompressions6 + 2, c->wheelCompression, 16);
    keys2[0] = g_padTouch->keys;
    keys2[1] = g_padTouch->prevKeys;
    TMDS_ENTRY_END
}
int tmds_sim_set_shown(const int* steeringLeanCompressions6, int keys) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0) {
        return 2;
    }
    PlayerCarWheelsView* c = (PlayerCarWheelsView*)(void*)g_carBytes;
    c->steering = steeringLeanCompressions6[0];
    c->bodyRoll = steeringLeanCompressions6[1];
    memcpy(c->wheelCompression, steeringLeanCompressions6 + 2, 16);
    g_padTouch->keys = (u16)keys;
    TMDS_ENTRY_END
}

// The near pieces: the five slots and `current` (-1: none); then for each shape after the ground plane: its piece, its pillar (-1:
// the piece), and the 12 words of the matrix its mesh is asked through.
int tmds_sim_get_near(int* slots6, int* shapes14, int cap, int* count) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0) {
        return 2;
    }
    for (int i = 0; i < 6; i++) {
        TrackPiece* p = i < 5 ? raceTrack->nearPieces[i] : raceTrack->currentPiece;
        slots6[i] = p != 0 ? raceTrackIndexOf(raceTrack, p) : -1;
    }
    *count = (int)g_world->shapes.size() - 1;
    if (*count > cap) {
        return 2;
    }
    if (*count < 0 || g_world->shapes[0]->type == 2) {
        throw std::runtime_error("the ground plane is not the first shape");
    }
    for (int s = 0; s < *count; s++) {
        CollisionShape* shape = g_world->shapes[(size_t)s + 1].ptr;
        int* o = shapes14 + 14 * s;
        o[0] = -1;
        for (size_t i = 0; i < g_pieces.size(); i++) {
            for (int k = -1; k < 4; k++) {
                TrackPiece* p = k < 0 ? g_pieces[i] : g_pieces[i]->pillars[k];
                if (p != 0 && p->collision == shape) {
                    o[0] = (int)i;
                    o[1] = k;
                }
            }
        }
        if (o[0] < 0) {
            throw std::runtime_error("a shape without its piece");
        }
        memcpy(o + 2, &trimeshMesh(static_cast<TrimeshPrimitive*>(shape))->queryTransform, 48);
    }
    TMDS_ENTRY_END
}

// Sets them: each shape as (piece, pillar, piece and pillar whose place its mesh has), in the wanted order.
int tmds_sim_set_near(const int* slots6, const int* shapes4, int count) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0) {
        return 2;
    }
    for (size_t i = 0; i < g_pieces.size(); i++) {
        for (int k = -1; k < 4; k++) {
            TrackPiece* p = k < 0 ? g_pieces[i] : g_pieces[i]->pillars[k];
            if (p != 0 && p->collisionEnabled) {
                g_world->removeShape(p->collision);
                p->collision = 0;
                p->collisionEnabled = 0;
            }
        }
    }
    for (int s = 0; s < count; s++) {
        TrackPiece* p = bodyOf(shapes4[4 * s], shapes4[4 * s + 1]);
        p->collision = (TrimeshPrimitive*)g_world->createTrimesh(NameId<GraphicsNames>(p->dupCollisionName), (u32)-1);
        g_world->addShape(p->collision);
        p->collisionEnabled = 1;
    }
    for (int s = 0; s < count; s++) {
        TrackPiece* p = bodyOf(shapes4[4 * s], shapes4[4 * s + 1]);
        TrackPiece* holder = bodyOf(shapes4[4 * s + 2], shapes4[4 * s + 3]);
        p->collision->transformMeshFromOriginal((uintptr_t)&holder->model.ptr->matrix, (uintptr_t)&holder->inverseMatrix);
    }
    for (int i = 0; i < 6; i++) {
        TrackPiece* p = slots6[i] >= 0 ? bodyOf(slots6[i], -1) : 0;
        if (i < 5) {
            raceTrack->nearPieces[i] = p;
        } else {
            raceTrack->currentPiece = p;
        }
    }
    TMDS_ENTRY_END
}

// raceTrackUpdate alone.
int tmds_sim_near_update(const int* position3, const int* velocity3) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0) {
        return 2;
    }
    VecFx32 position, velocity;
    memcpy(&position, position3, 12);
    memcpy(&velocity, velocity3, 12);
    raceTrackUpdate(raceTrack, &position, &velocity);
    TMDS_ENTRY_END
}

// Segments (start, direction, length) queued and cast at once, as the car does; per hit, in the order of the segments and of each
// one's list: segment, distance, normal, point, surface (9 words).
int tmds_sim_cast(const int* segments7, int n, int* hits9, int cap, int* count) {
    TMDS_ENTRY_BEGIN
    if (g_state == 0 || n < 0 || n > 12) {
        return 2;
    }
    std::vector<CollisionHit> hits[12];
    CollisionWorldBase* world = g_world;
    world->setQueryMasks(1, 0);
    for (int i = 0; i < n; i++) {
        CollisionSegment s;
        memcpy((void*)&s, segments7 + 7 * i, 28);
        world->queueSegment(&s, &hits[i]);
    }
    world->castQueuedSegments();
    *count = 0;
    for (int i = 0; i < n; i++) {
        for (size_t k = 0; k < hits[i].size(); k++) {
            if (*count >= cap) {
                return 2;
            }
            const CollisionHit& h = hits[i][k];
            int* o = hits9 + 9 * *count;
            o[0] = i;
            o[1] = h.distance;
            memcpy(o + 2, &h.normal, 12);
            memcpy(o + 5, &h.point, 12);
            o[8] = h.surface;
            ++*count;
        }
    }
    TMDS_ENTRY_END
}

// The arithmetic the car and the collision world are made of, as they call it: from two vectors, a number, an angle (not the most
// negative int, for which the game reads outside its table) and a matrix.
int tmds_sim_arithmetic(const int* a3, const int* b3, int k, int angle, const int* matrix12, int* o) {
    TMDS_ENTRY_BEGIN
    const FxVec3 a(a3[0], a3[1], a3[2]), b(b3[0], b3[1], b3[2]);
    MtxFx43 m, r;
    memcpy(&m, matrix12, 48);
    o[0] = FX_Mul(a.x, b.x);
    o[1] = FX_Div(a.x, b.x);
    o[2] = FX_Mul32x64c(k, FX_InvFx64c(b.x));
    o[3] = a.dot(b);
    const FxVec3 c = a.cross(b);
    memcpy(o + 4, &c, 12);
    o[7] = VEC_Mag(&a);
    FxVec3 unit(a);
    unit.normalize();
    memcpy(o + 8, &unit, 12);
    VecFx32 v;
    MTX_MultVec43(&a, &m, &v);
    memcpy(o + 11, &v, 12);
    MTX_RotAxis43(&r, &unit, FX_SinIdx(updateWheels_radToIdx(angle)), FX_CosIdx(updateWheels_radToIdx(angle)));
    memcpy(o + 14, &r, 48);
    MTX_Inverse43(&m, &m);
    memcpy(o + 26, &m, 48);
    TMDS_ENTRY_END
}

// The recording under way: its bytes so far, its finish time and its checkpoint times.
int tmds_sim_recording(const unsigned char** data, int* len, int* finishTime, const unsigned** times, int* timeCount) {
    TMDS_ENTRY_BEGIN
    if (recordingManager == 0 || recordingManager->currentRecording.ptr == 0) {
        return 2;
    }
    CarRecording* r = recordingManager->currentRecording.ptr;
    *data = r->buffer;
    *len = (int)r->position;
    *finishTime = (int)r->finishTime;
    *times = r->checkpointTimes.empty() ? 0 : (const unsigned*)&r->checkpointTimes[0];
    *timeCount = (int)r->checkpointTimes.size();
    TMDS_ENTRY_END
}

}  // extern "C"
