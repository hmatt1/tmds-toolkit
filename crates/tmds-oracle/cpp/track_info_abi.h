// A track's header between the glue and Rust (`TrackInfoRaw` in src/ffi.rs). Written for tmds-oracle; not game code. Used by the track
// glue and the save glue, whose TrackInfo (the game's, src/io/save_tables.h) are in different namespaces, so the copies are templates.
#ifndef TMDS_TRACK_INFO_ABI_H
#define TMDS_TRACK_INFO_ABI_H

#include <nitro/types.h>
#include <string.h>

struct TmdsTrackInfo {
    unsigned char trackName[12], authorName[12];
    int lapCount, isPlatform, authorRetries, pieceCount, environment, timeOfDay, difficulty;
    int date[6];     // year, month, day, hour, minute, second
    int times[4];    // author, gold, silver, bronze
    int retries[3];  // gold, silver, bronze
};

template <class Info>
void infoOut(const Info& t, TmdsTrackInfo* o) {
    memcpy(o->trackName, t.trackName, 12);
    memcpy(o->authorName, t.authorName, 12);
    o->lapCount = t.lapCount;
    o->isPlatform = t.isPlatform;
    o->authorRetries = t.authorRetries;
    o->pieceCount = t.pieceCount;
    o->environment = t.environment;
    o->timeOfDay = t.timeOfDay;
    o->difficulty = t.difficulty;
    const u32 date[6] = {t.year, t.month, t.day, t.hour, t.minute, t.second};
    const s32 times[4] = {t.authorTime, t.goldTime, t.silverTime, t.bronzeTime};
    const u8 retries[3] = {t.goldRetries, t.silverRetries, t.bronzeRetries};
    for (int i = 0; i < 6; i++) {
        o->date[i] = (int)date[i];
    }
    for (int i = 0; i < 4; i++) {
        o->times[i] = times[i];
    }
    for (int i = 0; i < 3; i++) {
        o->retries[i] = retries[i];
    }
}

template <class Info>
void infoIn(const TmdsTrackInfo& o, Info* t) {
    memcpy(t->trackName, o.trackName, 12);
    memcpy(t->authorName, o.authorName, 12);
    t->setup((u8)o.lapCount, 0, o.environment, o.timeOfDay, o.difficulty);
    t->isPlatform = (u8)o.isPlatform;
    t->authorRetries = (u8)o.authorRetries;
    u32* const date[6] = {&t->year, &t->month, &t->day, &t->hour, &t->minute, &t->second};
    s32* const times[4] = {&t->authorTime, &t->goldTime, &t->silverTime, &t->bronzeTime};
    u8* const retries[3] = {&t->goldRetries, &t->silverRetries, &t->bronzeRetries};
    for (int i = 0; i < 6; i++) {
        *date[i] = (u32)o.date[i];
    }
    for (int i = 0; i < 4; i++) {
        *times[i] = o.times[i];
    }
    for (int i = 0; i < 3; i++) {
        *retries[i] = (u8)o.retries[i];
    }
}

#endif
