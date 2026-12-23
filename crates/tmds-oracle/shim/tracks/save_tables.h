/* Stand-in for the game's src/io/save_tables.h for the M4 glue, written for tmds-oracle (not game code): the track's
 * header, the progression records and the class of the saved tracks, cut from the game's file at build time. Of the saved
 * tracks only what cpp/tracks_harness.cpp gives or cuts is defined: it holds one packed track. The save itself is
 * cpp/saves_harness.cpp's. Included inside namespace tmds_m4. */
#ifndef TMDS_SHIM_TRACKS_SAVE_TABLES_H
#define TMDS_SHIM_TRACKS_SAVE_TABLES_H

#include "m4_save_tables.inc"

extern SavedTracks* savedTracks;
extern Progression* progression;

#endif
