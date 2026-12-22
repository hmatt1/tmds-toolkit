/* The C-linkage names of the M5 glue's game code that the M3 or M4 glue also defines, or that are plain enough to meet
 * something else at link time. A namespace does not separate C-linkage names (see shim/tracks/tmds_rename.h). Included
 * before any game text is read. Written for tmds-oracle. */
#ifndef TMDS_CARS_RENAME_H
#define TMDS_CARS_RENAME_H

#define stricmp tmdsM5_stricmp
#define poolAlloc tmdsM5_poolAlloc
#define poolFree tmdsM5_poolFree
#define poolRelease tmdsM5_poolRelease
#define visual3dPool tmdsM5_visual3dPool
#define visualShaderPool tmdsM5_visualShaderPool
#define spherePrimitivePool tmdsM5_spherePrimitivePool
#define box3dPrimitivePool tmdsM5_box3dPrimitivePool
#define plane3dPrimitivePool tmdsM5_plane3dPrimitivePool
#define trimeshPrimitivePool tmdsM5_trimeshPrimitivePool
#define graphicsManager tmdsM5_graphicsManager
#define raceSetup tmdsM5_raceSetup
#define raceSetupAddPlayer tmdsM5_raceSetupAddPlayer
#define raceSetupGetEnvironmentName tmdsM5_raceSetupGetEnvironmentName
#define raceSetupShuffleTracks tmdsM5_raceSetupShuffleTracks
#define loadPlatformProgression tmdsM5_loadPlatformProgression
#define loadRaceProgression tmdsM5_loadRaceProgression
#define loadPuzzleProgression tmdsM5_loadPuzzleProgression
#define loadBlockShop tmdsM5_loadBlockShop
#define loadTrackShop tmdsM5_loadTrackShop
#define loadSkinShop tmdsM5_loadSkinShop
#define saveTables tmdsM5_saveTables
#define vehicleConfig tmdsM5_vehicleConfig
#define frameTime tmdsM5_frameTime
#define framesPerSecond tmdsM5_framesPerSecond
#define refreshRate tmdsM5_refreshRate

#endif
