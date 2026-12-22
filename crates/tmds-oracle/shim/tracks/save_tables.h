/* Stand-in for the game's src/io/save_tables.h for the M4 glue, written for tmds-oracle (not game code): the track's
 * header and the progression records, cut from the game's file at build time; the saved tracks as declarations (a custom
 * track is never loaded). Included inside namespace tmds_m4. */
#ifndef TMDS_SHIM_TRACKS_SAVE_TABLES_H
#define TMDS_SHIM_TRACKS_SAVE_TABLES_H

#include "m4_save_tables.inc"

struct SavedTracks {
    u8* readTrack(s32 slot, u16* size, s32* error);
    void getInfo(s32 slot, TrackInfo* out);
};

extern SavedTracks* savedTracks;
extern Progression* progression;

#endif