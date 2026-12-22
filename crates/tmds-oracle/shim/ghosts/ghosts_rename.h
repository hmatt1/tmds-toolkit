/* The C-linkage names of the M6 glue's game code that another glue also defines (see shim/cars/cars_rename.h, whose names for the
 * pools are undone first). Included before any game text is read. Written for tmds-oracle. */
#ifndef TMDS_GHOSTS_RENAME_H
#define TMDS_GHOSTS_RENAME_H

#undef poolAlloc
#undef poolFree
#undef poolRelease
#define poolAlloc tmdsM6_poolAlloc
#define poolFree tmdsM6_poolFree
#define poolRelease tmdsM6_poolRelease
#define trackPieceIsMultilap tmdsM6_trackPieceIsMultilap

#endif
