/* Stand-in for src/race/race_setup.h (M6 glue, tmds-oracle; not game code): what the triggers, pieces and HUD ask it. */
#ifndef TMDS_SHIM_GHOSTS_RACE_SETUP_H
#define TMDS_SHIM_GHOSTS_RACE_SETUP_H
struct RaceSetup {
    s32 mode, environment, difficulty;
};
static RaceSetup tmdsRaceSetup;
#undef raceSetup /* renamed for the car glue (shim/cars/cars_rename.h); here it is no C-linkage name */
static RaceSetup* raceSetup = &tmdsRaceSetup;
#endif
