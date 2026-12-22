// Host glue for tmds-oracle (written for this project; not game code): a race driven by a recording (M6), and the entry points of
// the ghost reference. See docs/oracle.md, "M6".
//
// The recordings are cpp/cars_ghost.cpp's, which the car reference uses too. Here is what happens around them in a race: the
// triggers (trigger_plane.cpp, trigger.cpp, checkpoint_trigger_part.cpp and ov002_trigger_list.cpp whole, the two trigger classes of
// ov002_race_track.cpp), the lap rules (RaceState::onCheckpoint, onFinishLine), the checkpoint times the local player records, the
// HUD's split and the speedometer: all cut from the checkout at build time (build.rs, m6_extracts).
//
// Stand-ins of ours: shim/ghosts/*.h; the race's and the HUD's structs with the fields these functions use; sprites that keep
// their cell; the piece catalogue (zeros: only the respawn point is made of it, which nothing here reads); sound; pools.
//
// Two ways to drive. A ghost takes the local player's place (tmds_ghosts_restart, _step): triggerListUpdate tests only the player the
// race follows, and a medal ghost is never that one. Or the local player itself drives (tmds_ghosts_live_*), is recorded, and can
// return to a checkpoint. Either way the glue copies the matrix, velocity and speed the game's Player::update gave the player.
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
#include "ghosts_sdk.h"

namespace tmds_m6 {

using namespace tmds_m6_sdk;

#include "ref_counted.h"
#include "fx_vec3.h"
#include "fx_vec3_impl.h"
#include "startup_globals.h"
#include "timer.h"
#include "object_pool.h"
#include "visual.h"
#include "debug_draw.h"
#include "race_setup.h"
#include "player_manager.h"
#include "ov002_race_track.h"

extern "C" {
void* poolAlloc(ObjectPool*, u32 size, u32) { return ::operator new(size); }
void poolFree(ObjectPool*, void* block, u32, u32) { ::operator delete(block); }
void poolRelease(ObjectPool*) {}
}

// ---- the triggers ----

#include "collision/trigger_plane.cpp"
#include "collision/trigger.cpp"
#include "collision/checkpoint_trigger_part.cpp"

#include "m6_trigger_list.inc"
void TrackObjectSetup::addElement(MovableObjectList*) {}
void TrackObjectSetup::removeElement(MovableObjectList*) {}
extern "C" {
TrackObjectSetup* trackObjectSetup;
MtxFx43* getPlayerCarMatrix(PlayerVelocityView* self) { return &((PlayerView*)(void*)self)->carMatrix; }
}
static_assert(offsetof(PlayerView, velocity) == offsetof(PlayerVelocityView, velocity), "the velocity's place");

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

// ---- the race ----

#include "m6_track_piece.inc"

// The fields of the game's class (src/race/race_state.h) that the two functions use.
struct RaceState {
    VecFx32 respawnPosition, respawnDirection;
    s32 respawnCheckpoint, lapsLeft;
    u32 checkpointsPassed;
    u8 finished, skipFinishLine;
    void onFinishLine(int unused);
    void onCheckpoint(int pieceIndex, int checkpointNumber);
};

struct Sprite {
    int cell, x, y;
    u8 visible;
    s32 paletteOffset;
    void setCell(int c) { cell = c; }
    void setPos(fx32 x_, fx32 y_) {
        x = x_;
        y = y_;
    }
};
struct SpriteRef {
    Sprite* ptr;
    Sprite* operator->() const { return ptr; }
};

// The fields of the game's class (src/hud/split_time_display.cpp) but for the layer.
struct SplitTimeDisplay {
    SpriteRef sprites[9];
    SpriteRef unk_24;
    fx32 timeValue;
    s32 digitFrame, separatorFrame, signFrame;
    u8 shown;
    s32 unk_44, unk_48, palette;
    void setShown(u8 shown_);
    void setAhead();
    void setBehind();
    void setTime(fx32 timeValue_);
    void redraw();
};
#include "m6_split_time.inc"

struct Speedometer {
    u8 shown, created;
    SpriteRef digits[3];
    void update(s32 frames);
};
#include "m6_speedometer.inc"

#include "m6_timer.inc"

struct HudTimer {
    Timer time;
    u8 running;
};
struct HudBacking {
    u8 showSplit, splitTimeOnly;
};
struct RetriesPanel {
    void blinkRetries(int) {}
};
struct RaceHud {
    Speedometer speedometer;
    SplitTimeDisplay splitTime, splitDiff;
    s32 splitFrames;
    u8 splitShown;
    HudBacking* backing;
    HudTimer raceClock;
    s32 raceTime;  // the same word as raceClock.time.seconds in the game: the glue keeps them equal
    u8 clockShown, retriesShown;
    u32 targetGhost;
    RetriesPanel retriesPanel;
};
static RaceHud* raceHud;
static void hudTimerStop(HudTimer* self) { self->running = 0; }
static void hudTimerBlink(HudTimer*, int) {}
static void raceHudUpdateBest(RaceHud*) {}
static void raceHudShowSplitHotSeat(RaceHud*, u32) { tmdsNotReached("raceHudShowSplitHotSeat"); }
void raceHudShowSplitGhost(RaceHud* self, u32 sel);
#define raceHudOnCheckpoint tmdsGameHudOnCheckpoint
#define raceHudOnFinish tmdsGameHudOnFinish
#include "m6_race_hud.inc"
#undef raceHudOnCheckpoint
#undef raceHudOnFinish

// What the HUD showed when the race passed a point.
struct TmdsGhostSplit {
    int number;  // the checkpoint's, 255: the finish
    int lapsLeft, clock;
    int timeCells[9], differenceCells[9];
    int timeShown, differenceShown, frames;
};
static std::vector<TmdsGhostSplit> g_events;

static void splitOut(int number, TmdsGhostSplit* o) {
    o->number = number;
    o->lapsLeft = raceTrack->state->lapsLeft;
    o->clock = raceHud->raceClock.time.seconds;
    for (int i = 0; i < 9; i++) {
        o->timeCells[i] = raceHud->splitTime.sprites[i]->cell;
        o->differenceCells[i] = raceHud->splitDiff.sprites[i]->cell;
    }
    o->timeShown = raceHud->splitTime.shown;
    o->differenceShown = raceHud->splitDiff.shown;
    o->frames = raceHud->splitFrames;
}
static void logSplit(int number) {
    TmdsGhostSplit s;
    splitOut(number, &s);
    g_events.push_back(s);
}
static void raceHudOnCheckpoint(RaceHud* self, u32 checkpointNumber) {
    tmdsGameHudOnCheckpoint(self, checkpointNumber);
    logSplit((int)checkpointNumber);
}
static void raceHudOnFinish(RaceHud* self) {
    tmdsGameHudOnFinish(self);
    logSplit(255);
}

// The local player's part of a checkpoint.
struct AudioManager {
    void playSound(void*) {}
};
static AudioManager tmdsAudio;
static AudioManager* audioManager = &tmdsAudio;
struct SoundEffectNames {
    int checkpoint;
};
static SoundEffectNames* soundEffectNamesGetInstance() {
    static SoundEffectNames names;
    return &names;
}
static void clearSpeedTrap(void*) {}
struct RecordingManager {
    RecordingRef currentRecording;
};
static RecordingManager* recordingManager;
typedef PlayerView LocalPlayer;
#include "m6_local_player.inc"

TrackPiece* raceTrackGetStart(RaceTrack* self) { return self->startPiece; }  // the game finds it once and keeps it here
#include "m6_race_track.inc"

// race_state.cpp finds a checkpoint's `armed` by the DS's byte offset, which is not the host's: the same byte through a reference.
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
static TrackPieceInfoView* getPiece(void*, u32) {
    static TrackPieceInfoView none;
    return &none;
}
#define triggerListFind findCheckpoint
#include "m6_race_state.inc"
#undef triggerListFind

// ---- the run ----

static std::string g_fault;
static bool g_open;   // a recording is loaded
static bool g_begun;  // tmdsGhostRestart ran
static bool g_live;   // tmdsLiveBegin ran

static PlayerView g_player;
static CarRecording g_target, g_writtenTimes;
static PlayerManager g_players;
static RecordingManager g_recordings;
static RaceTrack g_race;
static RaceState g_state;
static RaceHud g_hud;
static HudBacking g_backing;
static Sprite g_sprites[9 + 9 + 3];
static TrackObjectSetup g_setup;
static std::vector<TrackPiece> g_pieces;

struct TriggerIn {
    int checkpoint, piece;
    MtxFx43 matrix;
};
static std::vector<TriggerIn> g_triggers;
static bool g_track;

static void resetPoint(int playerIndex, const VecFx32* position) {
    if (triggerList != 0) {
        VecFx32 p = *position;
        triggerListResetPoint(triggerList, playerIndex, &p);
    }
}

static void endTrack() {
    delete triggerList;
    triggerList = 0;
    g_triggers.clear();
    g_pieces.clear();
    g_track = false;
}

// The objects around the race in the state a constructor leaves them in.
static void setUp() {
    memset((void*)&g_player, 0, sizeof(g_player));
    memset((void*)&g_race, 0, sizeof(g_race));
    memset((void*)&g_state, 0, sizeof(g_state));
    memset((void*)&g_hud, 0, sizeof(g_hud));
    memset(g_sprites, 0, sizeof(g_sprites));
    for (int i = 0; i < 9; i++) {
        g_hud.splitTime.sprites[i].ptr = &g_sprites[i];
        g_hud.splitDiff.sprites[i].ptr = &g_sprites[9 + i];
    }
    for (int i = 0; i < 3; i++) {
        g_hud.speedometer.digits[i].ptr = &g_sprites[18 + i];
    }
    // SplitTimeDisplay's constructor.
    g_hud.splitTime.digitFrame = g_hud.splitDiff.digitFrame = 26;
    g_hud.splitTime.separatorFrame = g_hud.splitDiff.separatorFrame = 36;
    g_hud.splitTime.signFrame = g_hud.splitDiff.signFrame = 37;
    g_hud.speedometer.shown = g_hud.speedometer.created = 1;
    g_hud.backing = &g_backing;
    g_hud.clockShown = 1;
    g_race.state = &g_state;
    g_race.followedPlayer = -1;
    g_player.recording.ptr = &g_target;
    g_players.players.assign(1, &g_player);
    g_players.ghostCount = 1;
    g_players.localPlayerIndex = 0;
    g_recordings.currentRecording.ptr = 0;
    raceTrack = &g_race;
    raceHud = &g_hud;
    playerManager = &g_players;
    recordingManager = &g_recordings;
    trackObjectSetup = &g_setup;
    tmdsRaceSetup.mode = 1;
    tmdsRaceSetup.environment = tmdsRaceSetup.difficulty = 0;
    g_events.clear();
}

static void clockIs(s32 seconds) { g_hud.raceClock.time.seconds = g_hud.raceTime = seconds; }

// The race as RaceState::restart(TRUE) leaves it: the counters, new triggers (as raceTrackMakeFinishLine and
// raceTrackMakeCheckpoints end); and a recording under way, which gets the checkpoint times.
static void startRace(unsigned bufferSize) {
    g_state.checkpointsPassed = 0;
    g_state.lapsLeft = g_race.lapCount;
    g_state.skipFinishLine = 1;
    g_state.finished = 0;
    delete triggerList;
    triggerList = 0;
    triggerList = new TriggerList();
    for (size_t i = 0; i < g_triggers.size(); i++) {
        const TriggerIn& t = g_triggers[i];
        if (t.checkpoint) {
            char name[20];
            snprintf(name, sizeof(name), "cp%d", g_race.pieces[t.piece]->checkpointNumber);
            CheckpointTrigger* c = new CheckpointTrigger(name, &t.matrix);
            triggerListAdd(triggerList, c);
            c->part.pieceIndex = t.piece;
        } else {
            triggerListAdd(triggerList, new FinishLineTrigger("finish", &t.matrix));
        }
    }
    tmdsWriterBegin(1, (unsigned)g_race.lapCount, g_race.checkpointCount, bufferSize);
    g_recordings.currentRecording.ptr = &g_writtenTimes;
    tmdsGhostResetPoint = resetPoint;
}

// HudTimer::update.
static void tick() {
    if (g_hud.raceClock.running) {
        g_hud.raceClock.time.advanceFrames(1);
        g_hud.raceTime = g_hud.raceClock.time.seconds;
    }
}

}  // namespace tmds_m6

using namespace tmds_m6;

// As in cpp/cars_harness.cpp: 0 on success, 1 on a fault (tmds_ghosts_fault says which), 2 out of order; every C++ exception is
// caught, so none unwinds into Rust. The other entries are noexcept.
#define TMDS_ENTRY_BEGIN \
    g_fault.clear();     \
    try {
#define TMDS_ENTRY_END                \
    return 0;                         \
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

struct TmdsGhostStep {
    int recorded[TMDS_CARS_RECORDED];
    int packed[12];
    int velocity[3];
    int speed;
    int digitCells[3], digitVisible[3];
    int clock;   // while the triggers were tested
    int events;  // points passed in this step
    int checkpointsPassed, lapsLeft, finished;
    int skipFinishLine;  // the first crossing of a multilap track's line is still to come
};

const char* tmds_ghosts_fault(void) noexcept { return g_fault.c_str(); }

void tmds_ghosts_end(void) noexcept {
    endTrack();
    g_events.clear();
    g_open = g_begun = g_live = false;
    tmdsGhostDelete();
}

// CarRecording::loadFile. *loaded: whether it read the file (version 4). The bytes are read in this call only.
int tmds_ghosts_load(const unsigned char* data, int len, int* loaded) {
    TMDS_ENTRY_BEGIN
    tmds_ghosts_end();
    tmdsGhostBare();
    *loaded = tmdsGhostLoad(data, len);
    g_open = *loaded != 0;
    setUp();
    if (g_open) {
        TmdsGhostHeader h;
        tmdsGhostHeader(&h);
        g_target.finishTime = h.finishTime;
    }
    TMDS_ENTRY_END
}

// finishTime, dataSize, lapCount, checkpointCount; the table; the frame data as far as the file held it.
int tmds_ghosts_header(unsigned* out4, const unsigned** times, int* timeCount, const unsigned char** data, int* held) {
    TMDS_ENTRY_BEGIN
    if (!g_open) {
        return 2;
    }
    TmdsGhostHeader h;
    tmdsGhostHeader(&h);
    out4[0] = h.finishTime;
    out4[1] = h.dataSize;
    out4[2] = h.lapCount;
    out4[3] = h.checkpointCount;
    *times = h.timeWords;
    *timeCount = h.times;
    *data = h.data;
    *held = h.held;
    TMDS_ENTRY_END
}

// CarRecording::getCheckpointTime.
int tmds_ghosts_time(unsigned checkpoint, unsigned lap, unsigned* out) {
    TMDS_ENTRY_BEGIN
    if (!g_open) {
        return 2;
    }
    *out = tmdsGhostTime(checkpoint, lap);
    TMDS_ENTRY_END
}

// The race's pieces (id and checkpoint number each) and triggers, in the order the game made them. Precondition (Rust): at most
// 127 pieces and 64 triggers, their pieces and the start among the pieces, 1..255 laps.
int tmds_ghosts_track(int environment, int laps, int checkpoints, const int* pieces2, int pieceCount, int start,
                      const int* triggers14, int triggerCount) {
    TMDS_ENTRY_BEGIN
    if (!g_open) {
        return 2;
    }
    if (pieceCount < 1 || pieceCount > 127 || start < 0 || start >= pieceCount || triggerCount < 0 || triggerCount > 64 ||
        environment < 0 || environment > 2) {
        throw std::runtime_error("no such track");
    }
    endTrack();
    setUp();
    g_begun = g_live = false;
    g_pieces.resize((size_t)pieceCount);
    for (int i = 0; i < pieceCount; i++) {
        memset((void*)&g_pieces[i], 0, sizeof(TrackPiece));
        g_pieces[i].id = (u32)pieces2[2 * i];
        g_pieces[i].checkpointNumber = (u8)pieces2[2 * i + 1];
        g_race.pieces[i] = &g_pieces[i];
    }
    g_race.pieceCount = (u32)pieceCount;
    g_race.startPiece = &g_pieces[start];
    g_race.lapCount = laps;
    g_race.checkpointCount = (u8)checkpoints;
    tmdsRaceSetup.environment = environment;
    for (int i = 0; i < triggerCount; i++) {
        TriggerIn t;
        t.checkpoint = triggers14[14 * i];
        t.piece = triggers14[14 * i + 1];
        memcpy(&t.matrix, triggers14 + 14 * i + 2, 48);
        if (t.checkpoint && (t.piece < 0 || t.piece >= pieceCount)) {
            throw std::runtime_error("no such piece");
        }
        g_triggers.push_back(t);
    }
    g_track = true;
    TMDS_ENTRY_END
}

// The ghost from the start: with a track, the race around it (startRace); its player reset at the start matrix; the clock at 0,
// running.
int tmds_ghosts_restart(const int* start12) {
    TMDS_ENTRY_BEGIN
    if (!g_open) {
        return 2;
    }
    g_events.clear();
    clockIs(0);
    g_hud.raceClock.running = 1;
    if (g_track) {
        startRace(0x100);
    }
    g_live = false;
    tmdsGhostResetPoint = resetPoint;
    tmdsGhostRestart(start12);
    g_begun = true;
    TMDS_ENTRY_END
}

static void raceOut(TmdsGhostStep* o) {
    o->events = (int)g_events.size();
    o->checkpointsPassed = (int)g_state.checkpointsPassed;
    o->lapsLeft = g_state.lapsLeft;
    o->finished = g_state.finished;
    o->skipFinishLine = g_state.skipFinishLine;
}

// One update, in updateRace's order: GhostPlayer::update, triggerListUpdate, the speedometer, the clock's tick.
int tmds_ghosts_step(TmdsGhostStep* o) {
    TMDS_ENTRY_BEGIN
    if (!g_begun) {
        return 2;
    }
    g_events.clear();
    tmdsGhostUpdate(o->recorded);
    tmdsGhostState(o->packed, (int*)&g_player.carMatrix, (int*)&g_player.velocity, &g_player.speed);
    memcpy(o->velocity, &g_player.velocity, 12);
    o->speed = g_player.speed;
    o->clock = g_hud.raceTime;
    if (triggerList != 0) {
        triggerListUpdate(triggerList);
    }
    g_hud.speedometer.update(1);
    for (int i = 0; i < 3; i++) {
        o->digitCells[i] = g_hud.speedometer.digits[i]->cell;
        o->digitVisible[i] = g_hud.speedometer.digits[i]->visible;
    }
    tick();
    raceOut(o);
    TMDS_ENTRY_END
}

// The local player's race on the track, before the countdown: LocalPlayer::reset at the start matrix. The target is the loaded
// ghost. `size`: the recording's buffer.
int tmds_ghosts_live_begin(const int* start12, unsigned size) {
    TMDS_ENTRY_BEGIN
    if (!g_open || !g_track) {
        return 2;
    }
    g_begun = g_live = false;
    g_events.clear();
    clockIs(0);
    g_hud.raceClock.running = 0;
    startRace(size);
    tmdsLiveBegin(start12);
    g_live = true;
    TMDS_ENTRY_END
}

// The countdown reaches 0 (playerManagerStartAll): recording and clock start with the next update.
int tmds_ghosts_live_start(void) {
    TMDS_ENTRY_BEGIN
    if (!g_live) {
        return 2;
    }
    tmdsLiveStart();
    g_hud.raceClock.running = 1;
    TMDS_ENTRY_END
}

// One updateRace (src/race/update_race.cpp:120-173): the return to a checkpoint, when the key was pressed (`return12`: the start
// matrix trackSceneSetStartPoint makes; else NULL); stepRecording; the car's step to `after12`; the player's update; the triggers;
// the clock. `error`: 0 none; 1 the return does not reset the player; 2 the triggers are tested once more, before the car's step.
int tmds_ghosts_live_step(const int* after12, const int* return12, int error, TmdsGhostStep* o) {
    TMDS_ENTRY_BEGIN
    if (!g_live) {
        return 2;
    }
    memset(o, 0, sizeof(*o));
    g_events.clear();
    if (return12 != 0) {
        tmdsLiveReturn(return12, error != 1);
        if (error == 2) {
            tmdsLiveState((int*)&g_player.carMatrix, (int*)&g_player.velocity, &g_player.speed);
            triggerListUpdate(triggerList);
        }
    }
    tmdsLiveStep(after12);
    tmdsLiveState((int*)&g_player.carMatrix, (int*)&g_player.velocity, &g_player.speed);
    memcpy(o->velocity, &g_player.velocity, 12);
    o->speed = g_player.speed;
    o->clock = g_hud.raceTime;
    triggerListUpdate(triggerList);
    tick();
    raceOut(o);
    TMDS_ENTRY_END
}

int tmds_ghosts_event(int i, TmdsGhostSplit* o) {
    TMDS_ENTRY_BEGIN
    if (i < 0 || (size_t)i >= g_events.size()) {
        return 2;
    }
    *o = g_events[(size_t)i];
    TMDS_ENTRY_END
}

// raceHudShowSplitGhost with the loaded recording as the target: at checkpoint `number` (255: the finish) of a race of `laps`
// laps with `lapsLeft` to go, the clock at `clock`.
int tmds_ghosts_split(int number, int laps, int lapsLeft, int clock, TmdsGhostSplit* o) {
    TMDS_ENTRY_BEGIN
    if (!g_open) {
        return 2;
    }
    const s32 lapCount = g_race.lapCount, left = g_state.lapsLeft, before = g_hud.raceTime;
    g_race.lapCount = laps;
    g_state.lapsLeft = lapsLeft;
    clockIs(clock);
    raceHudShowSplitGhost(&g_hud, (u32)number);
    splitOut(number, o);
    g_race.lapCount = lapCount;
    g_state.lapsLeft = left;
    clockIs(before);
    TMDS_ENTRY_END
}

// CarRecording::begin in mode 0 on a buffer of `size` bytes. Precondition (Rust): size and laps x checkpoints are bounded.
int tmds_ghosts_write_begin(int detail, unsigned laps, unsigned checkpoints, unsigned size) {
    TMDS_ENTRY_BEGIN
    if (size == 0) {
        throw std::runtime_error("no buffer");
    }
    tmdsWriterBegin(detail, laps, checkpoints, size);
    TMDS_ENTRY_END
}

// stepFrame, so writeFrame, of a car in this state. The writer's state: packedMatrix, steering, bodyRoll, the packed
// compressions, position.
int tmds_ghosts_write(const int* matrix12, int steering, int bodyRoll, const int* compression4, int* state16) {
    TMDS_ENTRY_BEGIN
    tmdsWriterFrame(matrix12, steering, bodyRoll, compression4, state16);
    TMDS_ENTRY_END
}

// The bytes written so far, and the checkpoint table.
int tmds_ghosts_written(const unsigned char** data, int* len, const unsigned** times, int* timeCount) {
    TMDS_ENTRY_BEGIN
    *data = tmdsWriterBytes(len);
    *times = tmdsWriterTimes(timeCount);
    TMDS_ENTRY_END
}

int tmds_ghosts_set_time(unsigned checkpoint, unsigned lap, unsigned time) {
    TMDS_ENTRY_BEGIN
    tmdsWriterSetTime(checkpoint, lap, time);
    TMDS_ENTRY_END
}

}  // extern "C"
