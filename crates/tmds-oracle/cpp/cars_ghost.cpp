// Host glue for tmds-oracle (written for this project; not game code): a car driven by a recording (M5). See docs/oracle.md,
// "M5".
//
// Everything game-side is cut from the checkout at build time (build.rs, m5_extracts): GhostPlayer::update
// (src/overlay2/ov002_ghost_player.cpp), Player::placeCar and Player::update (ov002_player.cpp), both constructors, CarRecording's loadFile, begin,
// stepFrame and readFrame (src/race/car_recording.cpp). GhostPlayer::load is not run (it needs the players' manager and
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

// begin() reads these when it starts to write, which nothing here does.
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
void CarRecording::writeFrame() { tmdsNotReached("CarRecording::writeFrame"); }

// ---- the players ----

#include "m5_player.inc"
Player::~Player() {}
void Player::load() { tmdsNotReached("Player::load"); }
void Player::unload() { tmdsNotReached("Player::unload"); }
void Player::setActive(u8) { tmdsNotReached("Player::setActive"); }
void Player::start() { tmdsNotReached("Player::start"); }
void Player::vf6() {}
void Player::vf7() {}
void Player::reset() { tmdsNotReached("Player::reset"); }
void Player::setFinishTime(u32) { tmdsNotReached("Player::setFinishTime"); }
s32 Player::isInAir() { return 0; }
void Player::placeAtStart() { tmdsNotReached("Player::placeAtStart"); }
void Player::vf13() {}
void Player::vf14() {}

#include "m5_ghost_player.inc"
GhostPlayer::~GhostPlayer() {}
void GhostPlayer::load() { tmdsNotReached("GhostPlayer::load"); }
void GhostPlayer::setActive(u8) { tmdsNotReached("GhostPlayer::setActive"); }
void GhostPlayer::start() { tmdsNotReached("GhostPlayer::start"); }
void GhostPlayer::reset() { tmdsNotReached("GhostPlayer::reset"); }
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

static u32 recordLength(u32 flags) {
    u32 position = flags & 8 ? 4 : flags & 0x10 ? 6 : flags & 0x20 ? 12 : 0;
    return 1 + (flags & 1 ? 6 : 0) + (flags & 2 ? 6 : 0) + position + (flags & 0x40 ? 1 : 0) + (flags & 4 ? 1 : 0) +
           (flags & 0x80 ? 4 : 0);
}

}  // namespace tmds_m5_ghost

using namespace tmds_m5_ghost;

void tmdsGhostDelete() {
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

void tmdsGhostOpen(const u8* data, int len) {
    g_data = data;
    g_len = len;
    g_ghost->recording = new CarRecording();
    CarRecording* r = g_ghost->recording.ptr;
    r->loadFile("the ghost");
    g_data = 0;
    if (!r->fromFile) {
        throw std::runtime_error("CarRecording::loadFile read nothing");
    }
    // What the file holds after the header and the times; the rest of the game's buffer is uninitialised.
    g_len = len - (20 + 4 * (s32)r->checkpointTimes.size());
    r->begin(1, 0, 0);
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
    CAR(&g_view)->shownLod = tmdsModelShownLod();
    g_ghost->update(1);
    memcpy(recorded, &r->matrix, sizeof(r->matrix));
    recorded[12] = r->bodyRoll;
    recorded[13] = r->steering;
    recorded[14] = r->wheelAngle;
    recorded[15] = (int)r->packedWheelCompressions;
    recorded[16] = (int)r->position;
    recorded[17] = r->atEnd;
    tmdsModelPlace(&g_view.matrix, CAR(&g_view)->bodyRoll);
}
