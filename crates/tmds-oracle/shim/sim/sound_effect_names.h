/* Stand-in for src/sound/sound_effect_names.h (M10 glue, tmds-oracle; not game code): the names the race plays. */
#ifndef TMDS_SHIM_SIM_SOUND_EFFECT_NAMES_H
#define TMDS_SHIM_SIM_SOUND_EFFECT_NAMES_H
struct SoundEffectNames {
    int countdown1, countdown2, speedBoost, checkpoint;
};
static SoundEffectNames* soundEffectNames;
#endif
