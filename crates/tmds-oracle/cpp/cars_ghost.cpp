// Host glue for tmds-oracle (written for this project; not game code): the game's recordings: a car driven by one (M5), and the
// same without a car, their checkpoint times, and recording (M6, called from cpp/ghosts_race.cpp). See docs/oracle.md, "M5" and
// "M6".
//
// Everything game-side is cut from the checkout at build time (build.rs, m5_extracts): GhostPlayer::update
// (src/overlay2/ov002_ghost_player.cpp), Player::placeCar and Player::update (ov002_player.cpp), both constructors, CarRecording's loadFile, begin,
// rewind, resume, stepFrame, readFrame, writeFrame, getCheckpointTime and setCheckpointTime (src/race/car_recording.cpp). GhostPlayer::load is not run (it needs the players' manager and
// the scene): the glue does its three steps that matter here, loadFile, begin(1, 0, 0) and the wheels' places.
#include <nitro.h>

#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include <vector>

#include "name_table.h"

#include "cars_internal.h"
#include "cars_sdk.h"

namespace tmds_m5_ghost {

using namespace tmds_m5_sdk;

#include "ref_counted.h"
#include "fx_vec3.h"
#include "fx_vec3_impl.h"
#include "file_stream.h"
#include "startup_globals.h"

#include "recording_manager.h"  // and car_recording.h, ui_ptr.h
#include "overlay2/ov002_player.h"

// ---- the one file ----

static const u8* g_data;
static s32 g_len;

struct MemoryFile : FileStream {
    s32 pos;
    MemoryFile() : pos(0) {}
    virtual BOOL isOpen() { return g_data != 0; }
    virtual s32 read(void* buf, s32 size) {
        s32 n = g_len - pos;
        n = n > size ? size : n;
        if (g_data == 0 || n <= 0) {
            return 0;
        }
        memcpy(buf, g_data + pos, (size_t)n);
        pos += n;
        return n;
    }
    virtual s32 write(const void*, u32) { return -1; }
    virtual void close() { pos = 0; }
    virtual s32 getSize() { return g_len; }
};
struct TmdsFileSystem {
    FileStream* open(const char*, int) { return new MemoryFile(); }
};
static TmdsFileSystem tmdsFileSystem;
static TmdsFileSystem* fileSystem = &tmdsFileSystem;

// ---- the recording ----

// begin() reads these when it starts to write: the size of the checkpoint table.
struct RaceTrack {
    u32 lapCount, checkpointCount;
};
static RaceTrack* raceTrack;
static RecordingManager* tmdsRecordingManager;
#define recordingManager tmdsRecordingManager
static u32 recordingBufferSize;
u8* RecordingManager::getSharedBuffer(CarRecording*) {
    tmdsNotReached("RecordingManager::getSharedBuffer");
    return 0;
}

#include "m5_recording.inc"

// The car writeFrame reads: storage of its own, seen through the view in car_recording.cpp (byte offsets of the DS, no pointers).
struct PlayerView {
    PlayerCar* car;
    u8 started;
};
static PlayerCar g_drivenCar;
static PlayerView g_driver = {&g_drivenCar, 0};
struct PlayerManager;
static PlayerManager* playerManager;
static PlayerView* playerManagerGetLocalPlayer(PlayerManager*) { return &g_driver; }
#include "m5_row_mtx43.inc"
#include "m5_recording_views.inc"
static RowMtx43* getPlayerCarMatrix(PlayerView* self) { return (RowMtx43*)(void*)&self->car->matrix; }
static_assert(sizeof(PlayerCar) >= sizeof(PlayerCarWheelsView) && sizeof(RowMtx43) == sizeof(MtxFx43), "the writer's views");
#define CAR ((PlayerCarWheelsView*)player->car)
#include "m5_recording_write.inc"
#undef CAR
RecordingManager::RecordingManager() : sharedBuffer(0) {}
RecordingManager::~RecordingManager() {}
#include "m5_step_recording.inc"

// ---- the players ----

// What Player::reset reads and calls: the start matrix, and the triggers of cpp/ghosts_race.cpp when it has any.
struct TrackScene {
    MtxFx43 startMatrix;
};
static TrackScene tmdsTrackScene;
static TrackScene* trackScene = &tmdsTrackScene;
struct TriggerList;
static TriggerList* triggerList;
static void triggerListResetPoint(TriggerList*, s32 playerIndex, VecFx32* position) {
    if (tmdsGhostResetPoint != 0) {
        tmdsGhostResetPoint(playerIndex, position);
    }
}

#include "m5_player.inc"
Player::~Player() {}
void Player::load() { tmdsNotReached("Player::load"); }
void Player::unload() { tmdsNotReached("Player::unload"); }
void Player::setActive(u8) { tmdsNotReached("Player::setActive"); }
void Player::start() { tmdsNotReached("Player::start"); }
void Player::vf6() {}
void Player::vf7() {}
void Player::setFinishTime(u32) { tmdsNotReached("Player::setFinishTime"); }
s32 Player::isInAir() { return 0; }
void Player::vf13() {}
void Player::vf14() {}

// The player who drives (M6's live race). Its physics is a script: the caller says where each step leaves the car. The sounds, the
// loop's camera and the random numbers do nothing.
struct CarPhysics {
    MtxFx43 matrix;
    int steps;  // since setMatrix
    void reset() {}
    void setMatrix(const MtxFx43* m, BOOL) {
        matrix = *m;
        steps = 0;
    }
    void update() { steps++; }
};
#include "overlay2/ov002_local_player.h"
void SmallRandom::setSeed(u32) {}
struct CarAudio;
static CarAudio* carAudioGetInstance() { return 0; }
static void carAudioSetRpmFromSpeed(CarAudio*, int) {}
struct CameraManager;
static CameraManager* cameraManager;
static void cameraManagerSetSwitchEnabled(CameraManager*, int) {}
static void cameraManagerSwitchTo(CameraManager*, s32, int) {}
static void playerCarResetParticles(PlayerCar*) {}
static MtxFx43* getPlayerCarMatrix(LocalPlayer* self) { return &self->car->matrix; }
#include "m5_local_player.inc"
LocalPlayer::~LocalPlayer() {}
void LocalPlayer::load() { tmdsNotReached("LocalPlayer::load"); }
void LocalPlayer::unload() { tmdsNotReached("LocalPlayer::unload"); }
void LocalPlayer::setActive(u8) { tmdsNotReached("LocalPlayer::setActive"); }
void LocalPlayer::setFinishTime(u32) { tmdsNotReached("LocalPlayer::setFinishTime"); }
s32 LocalPlayer::isInAir() { return 0; }
void LocalPlayer::vf13() {}
void LocalPlayer::vf14() {}
// The three lines of src/car/local_player_update.cpp that move the player.
void LocalPlayer::update(int frames) {
    justPlaced = 0;
    placeCar(&physics->matrix);
    Player::update(frames);
}

#include "m5_ghost_player.inc"
GhostPlayer::~GhostPlayer() {}
void GhostPlayer::load() { tmdsNotReached("GhostPlayer::load"); }
void GhostPlayer::setActive(u8) { tmdsNotReached("GhostPlayer::setActive"); }
void GhostPlayer::vf14() {}

// The ghost's view of the car: PlayerCar in ov002_player.h and PlayerCarView in ov002_ghost_player.cpp name fields of these
// bytes at the DS's offsets; neither holds a pointer.
static PlayerCar g_view;
static_assert(sizeof(PlayerCar) >= sizeof(PlayerCarView), "one storage for both views");
static_assert(offsetof(PlayerCarView, shownLod) == offsetof(PlayerCar, shownLod) &&
                  offsetof(PlayerCarView, wheelAngle) == offsetof(PlayerCar, wheelAngle) &&
                  offsetof(PlayerCarView, bodyRoll) == 0x2b8 && offsetof(PlayerCar, matrix) == 0x88,
              "the views' fields");

void PlayerCarView::setWheel(int i, const MtxFx43* m, u8 contact, s32 surface, s32 compression) {
    tmdsModelSetWheel(i, m, contact, surface, compression);
}
void PlayerCarView::setHubMatrix(int i, const MtxFx43* m) { tmdsModelSetHub(i, m); }

static GhostPlayer* g_ghost;
static bool g_bare;  // no car model: the view stays at level 2, where GhostPlayer::update places no wheels

static u32 recordLength(u32 flags) {
    u32 position = flags & 8 ? 4 : flags & 0x10 ? 6 : flags & 0x20 ? 12 : 0;
    return 1 + (flags & 1 ? 6 : 0) + (flags & 2 ? 6 : 0) + position + (flags & 0x40 ? 1 : 0) + (flags & 4 ? 1 : 0) +
           (flags & 0x80 ? 4 : 0);
}

}  // namespace tmds_m5_ghost

using namespace tmds_m5_ghost;

void (*tmdsGhostResetPoint)(int playerIndex, const VecFx32* position);

static Ptr<CarRecording> g_written;
static std::vector<u8> g_writeBuffer;
static LocalPlayer* g_local;
static CarPhysics g_script;
static RecordingManager g_manager;

void tmdsGhostDelete() {
    g_bare = false;
    tmdsGhostResetPoint = 0;
    g_manager.currentRecording = 0;
    g_written = 0;
    delete g_local;
    g_local = 0;
    g_driver.started = 0;
    delete g_ghost;
    g_ghost = 0;
    g_data = 0;
    g_len = 0;
}

void tmdsGhostReset(const int* wheels6) {
    tmdsGhostDelete();
    memset((void*)&g_view, 0, sizeof(g_view));
    g_ghost = new GhostPlayer(0);
    g_ghost->car = &g_view;
    memcpy((void*)&g_ghost->frontWheelPos, wheels6, 12);
    memcpy((void*)&g_ghost->rearWheelPos, wheels6 + 3, 12);
}

void tmdsGhostBare() {
    const int none[6] = {0};
    tmdsGhostReset(none);
    g_bare = true;
}

bool tmdsGhostLoad(const u8* data, int len) {
    g_data = data;
    g_len = len;
    g_ghost->recording = new CarRecording();
    CarRecording* r = g_ghost->recording.ptr;
    r->loadFile("the ghost");
    g_data = 0;
    // What the file holds after the header and the times; the rest of the game's buffer is uninitialised.
    g_len = r->fromFile ? len - (20 + 4 * (s32)r->checkpointTimes.size()) : 0;
    return r->fromFile != 0;
}

void tmdsGhostOpen(const u8* data, int len) {
    if (!tmdsGhostLoad(data, len)) {
        throw std::runtime_error("CarRecording::loadFile read nothing");
    }
    g_ghost->recording.ptr->begin(1, 0, 0);
}

static CarRecording* loadedRecording() {
    if (g_ghost == 0 || g_ghost->recording.ptr == 0) {
        throw std::runtime_error("no recording");
    }
    return g_ghost->recording.ptr;
}

void tmdsGhostHeader(TmdsGhostHeader* o) {
    CarRecording* r = loadedRecording();
    o->finishTime = r->finishTime;
    o->dataSize = r->dataSize;
    o->lapCount = r->lapCount;
    o->checkpointCount = r->checkpointCount;
    o->times = (int)r->checkpointTimes.size();
    o->timeWords = r->checkpointTimes.empty() ? 0 : &r->checkpointTimes[0];
    o->data = r->buffer;
    o->held = (int)(r->dataSize < (u32)g_len ? r->dataSize : (u32)g_len);
}

unsigned tmdsGhostTime(unsigned checkpoint, unsigned lap) { return loadedRecording()->getCheckpointTime(checkpoint, lap); }

// GhostPlayer::reset (Player::reset, rewind, begin) and start, with the scene's start matrix.
void tmdsGhostRestart(const int* start12) {
    loadedRecording();
    memcpy(&tmdsTrackScene.startMatrix, start12, 48);
    g_ghost->ghostIndex = 0;
    g_ghost->reset();
    g_ghost->start();
}

void tmdsGhostState(int* packed12, int* matrix12, int* velocity3, int* speed) {
    memcpy(packed12, &loadedRecording()->packedMatrix, 48);
    memcpy(matrix12, &g_view.matrix, 48);
    memcpy(velocity3, &g_ghost->velocity, 12);
    *speed = g_ghost->speed;
}

// ---- recording ----

// As RecordingManager::startRecordingIn (src/race/recording_manager.cpp; not cut: its buffer is an int): begin in mode 0, rewind,
// resume.
void tmdsWriterBegin(int detail, unsigned laps, unsigned checkpoints, unsigned size) {
    static RaceTrack race;
    race.lapCount = laps;
    race.checkpointCount = checkpoints;
    raceTrack = &race;
    memset((void*)&g_drivenCar, 0, sizeof(g_drivenCar));
    g_writeBuffer.assign(size, 0xcd);
    g_written = new CarRecording();
    g_written->recordDetail = detail != 0;
    g_written->begin(0, &g_writeBuffer[0], size);
    g_written->rewind();
    g_written->resume();
}

static CarRecording* writtenRecording() {
    if (g_written.ptr == 0) {
        throw std::runtime_error("nothing is being recorded");
    }
    return g_written.ptr;
}

void tmdsWriterFrame(const int* matrix12, int steering, int bodyRoll, const int* compression4, int* state16) {
    CarRecording* r = writtenRecording();
    PlayerCarWheelsView* car = (PlayerCarWheelsView*)(void*)&g_drivenCar;
    memcpy(&g_drivenCar.matrix, matrix12, 48);
    memcpy(car->wheelCompression, compression4, 16);
    car->steering = steering;
    car->bodyRoll = bodyRoll;
    r->stepFrame();
    memcpy(state16, &r->packedMatrix, 48);
    state16[12] = r->steering;
    state16[13] = r->bodyRoll;
    state16[14] = (int)r->packedWheelCompressions;
    state16[15] = (int)r->position;
}

// ---- the local player, driving ----

static LocalPlayer* localPlayer() {
    if (g_local == 0) {
        throw std::runtime_error("no live race");
    }
    return g_local;
}

void tmdsLiveBegin(const int* start12) {
    writtenRecording();
    delete g_local;
    g_local = 0;
    g_local = new LocalPlayer(0);
    g_local->car = &g_drivenCar;
    g_local->physics = &g_script;
    g_manager.currentRecording = g_written.ptr;
    recordingManager = &g_manager;
    memcpy(&tmdsTrackScene.startMatrix, start12, 48);
    g_local->reset();
    if (g_script.steps != 16) {
        throw std::runtime_error("the car did not settle for 16 steps");
    }
}

void tmdsLiveStart() { localPlayer()->start(); }

// What RaceState::restart(FALSE) does to the player: the scene's start matrix, reset, start. Without `reset` (a deliberate error)
// the car is only put there.
void tmdsLiveReturn(const int* matrix12, bool reset) {
    memcpy(&tmdsTrackScene.startMatrix, matrix12, 48);
    if (reset) {
        localPlayer()->reset();
        g_local->start();
    } else {
        localPlayer()->placeCar(&tmdsTrackScene.startMatrix);
    }
}

// stepRecording, the physics' step (to `after12`), LocalPlayer::update.
void tmdsLiveStep(const int* after12) {
    g_driver.started = localPlayer()->started;
    recordingManager->stepRecording();
    memcpy(&g_script.matrix, after12, 48);
    g_script.steps++;
    g_local->update(1);
}

void tmdsLiveState(int* matrix12, int* velocity3, int* speed) {
    memcpy(matrix12, &g_drivenCar.matrix, 48);
    memcpy(velocity3, &localPlayer()->velocity, 12);
    *speed = g_local->speed;
}

const u8* tmdsWriterBytes(int* len) {
    *len = (int)writtenRecording()->position;
    return &g_writeBuffer[0];
}

const u32* tmdsWriterTimes(int* n) {
    CarRecording* r = writtenRecording();
    *n = (int)r->checkpointTimes.size();
    return r->checkpointTimes.empty() ? 0 : &r->checkpointTimes[0];
}

void tmdsWriterSetTime(unsigned checkpoint, unsigned lap, unsigned time) {
    writtenRecording()->setCheckpointTime(checkpoint, lap, time);
}

// A recording that stands still (stepFrame does nothing while it does not run) in the state given.
void tmdsGhostPose(const int* matrix12, int bodyRoll, int steering, int wheelAngle, u32 packed) {
    g_len = 0;
    g_ghost->recording = new CarRecording();
    CarRecording* r = g_ghost->recording.ptr;
    memcpy(&r->matrix, matrix12, sizeof(r->matrix));
    r->bodyRoll = bodyRoll;
    r->steering = steering;
    r->wheelAngle = wheelAngle;
    r->packedWheelCompressions = packed;
}

// GhostPlayer::update, then the car as it left it.
void tmdsGhostUpdate(int* recorded) {
    CarRecording* r = g_ghost->recording.ptr;
    if (r == 0) {
        throw std::runtime_error("no recording");
    }
    if (r->running && r->position < r->dataSize) {
        u32 held = r->dataSize < (u32)g_len ? r->dataSize : (u32)g_len;
        if (r->position >= held || recordLength(r->buffer[r->position]) > held - r->position) {
            throw std::runtime_error("a record that is not whole in the file");
        }
    }
    CAR(&g_view)->shownLod = g_bare ? 2 : tmdsModelShownLod();
    g_ghost->update(1);
    memcpy(recorded, &r->matrix, sizeof(r->matrix));
    recorded[12] = r->bodyRoll;
    recorded[13] = r->steering;
    recorded[14] = r->wheelAngle;
    recorded[15] = (int)r->packedWheelCompressions;
    recorded[16] = (int)r->position;
    recorded[17] = r->atEnd;
    if (!g_bare) {
        tmdsModelPlace(&g_view.matrix, CAR(&g_view)->bodyRoll);
    }
}
