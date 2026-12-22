/* The M4 glue compiles game code whose C-linkage names the M3 glue also defines (against other stand-ins: its
 * TrackPiece and initCollisionGrid are reduced ones). A namespace does not separate C-linkage names, so they are renamed
 * here before any game text is read. Written for tmds-oracle. */
#ifndef TMDS_RENAME_H
#define TMDS_RENAME_H

#define trackPieceCatalog tmdsM4_trackPieceCatalog
#define rotateShapeGrid tmdsM4_rotateShapeGrid
#define trackPieceUpdateTransform tmdsM4_trackPieceUpdateTransform
#define trackPieceUpdateMarkers tmdsM4_trackPieceUpdateMarkers
#define trackPieceUpdateCentre tmdsM4_trackPieceUpdateCentre
#define trackPieceIsStart tmdsM4_trackPieceIsStart
#define trackPieceIsFinish tmdsM4_trackPieceIsFinish
#define trackPieceIsMultilap tmdsM4_trackPieceIsMultilap
#define trackPieceIsCheckpoint tmdsM4_trackPieceIsCheckpoint
#define initCollisionGrid tmdsM4_initCollisionGrid
/* MSL's case-insensitive compare: ours (cpp/tracks_harness.cpp), not the host's deprecated one. */
#define stricmp tmdsM4_stricmp

#endif