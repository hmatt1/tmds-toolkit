// What the three parts of the M5 (car) glue call in each other. Three translation units, because the game's files declare
// PlayerCar, PlayerCarView, CarParams and VehicleConfig differently: the physics (cars_harness.cpp, namespace tmds_m5) and
// the ghosts (cars_ghost.cpp, tmds_m5_ghost) see the car through views with the DS's byte offsets; the car itself is
// cars_model.cpp's (tmds_m5_model). Each view is storage of its own, and the glue copies the fields across, one by one.
// Written for tmds-oracle; not game code.
//
// Every function here may throw std::runtime_error (a guard of ours); the entry points of cars_harness.cpp catch it.
#ifndef TMDS_CARS_INTERNAL_H
#define TMDS_CARS_INTERNAL_H

#include <nitro.h>

#include <stdexcept>
#include <string>

// The parts of a car after an update. `given...`: what PlayerCarView::setWheel and setHubMatrix got; `drawn...`: the visuals'
// matrices after playerCarUpdate. Every matrix is POISON before the game writes it.
struct TmdsCarsParts {
    int givenWheels[4][12];
    int givenHubs[4][12];
    int wheelCalls, hubCalls;
    int contact[4], surface[4], compression[4];
    int body[12], shadow[12];
    int drawnWheels[4][12];
    int drawnHubs[4][12];
    int hasHubs;
    int bodyVisible, shadowVisible, wheelsVisible, hubsVisible;
};
enum { TMDS_CARS_POISON = 0x5a5a5a5a };

inline void tmdsNotReached(const char* what) {
    throw std::runtime_error(std::string("not part of the car oracle: ") + what);
}

// cars_harness.cpp: the game's VehicleConfig::getCarParams, as the plain bytes both declarations of CarParams describe.
const void* tmdsCarParams(int nameId);

// cars_model.cpp
void tmdsModelNew(int environment, int skin, int far_, const int* modelSize3);
void tmdsModelDelete();
void tmdsModelSetSkin(int skin);
int tmdsModelSizeY();
void tmdsModelBegin(TmdsCarsParts* parts);  // poisons the matrices, starts recording into *parts
void tmdsModelSetWheel(int i, const MtxFx43* m, u8 contact, s32 surface, s32 compression);
void tmdsModelSetHub(int i, const MtxFx43* m);
void tmdsModelPlace(const MtxFx43* carMatrix, fx32 bodyRoll);  // the car's matrix and lean, then playerCarUpdate
int tmdsModelShownLod();

// cars_ghost.cpp. State after an update: matrix 12, bodyRoll, steering, wheelAngle, the packed compressions, position,
// atEnd.
enum { TMDS_CARS_RECORDED = 18 };
void tmdsGhostReset(const int* wheels6);  // FrontWheel and RearWheel, as VehicleConfig::getWheels gave them
void tmdsGhostOpen(const u8* data, int len);
void tmdsGhostPose(const int* matrix12, int bodyRoll, int steering, int wheelAngle, u32 packed);
void tmdsGhostUpdate(int* recorded);
void tmdsGhostDelete();

// cars_ghost.cpp for cpp/ghosts_race.cpp (M6). tmdsGhostBare: as tmdsGhostReset, but the player has no car model.
struct TmdsGhostHeader {
    unsigned finishTime, dataSize, lapCount, checkpointCount;
    int times;  // the size of checkpointTimes
    int held;   // how much of the frame data the file held
    const u32* timeWords;
    const u8* data;
};
extern void (*tmdsGhostResetPoint)(int playerIndex, const VecFx32* position);  // triggerListResetPoint; may be NULL
void tmdsGhostBare();
bool tmdsGhostLoad(const u8* data, int len);  // CarRecording::loadFile; false when it read nothing (another version)
void tmdsGhostHeader(TmdsGhostHeader* o);
unsigned tmdsGhostTime(unsigned checkpoint, unsigned lap);
void tmdsGhostRestart(const int* start12);
void tmdsGhostState(int* packed12, int* matrix12, int* velocity3, int* speed);
void tmdsWriterBegin(int detail, unsigned laps, unsigned checkpoints, unsigned size);
void tmdsWriterFrame(const int* matrix12, int steering, int bodyRoll, const int* compression4, int* state16);
const u8* tmdsWriterBytes(int* len);
const u32* tmdsWriterTimes(int* n);
void tmdsWriterSetTime(unsigned checkpoint, unsigned lap, unsigned time);
void tmdsLiveBegin(const int* start12);
void tmdsLiveStart();
void tmdsLiveReturn(const int* matrix12, bool reset);
void tmdsLiveStep(const int* after12);
void tmdsLiveState(int* matrix12, int* velocity3, int* speed);

#endif
