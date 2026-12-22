/* Stand-in for src/sound/audio_manager.h (M5 glue, tmds-oracle; not game code): silent. */
#ifndef TMDS_SHIM_CARS_AUDIO_MANAGER_H
#define TMDS_SHIM_CARS_AUDIO_MANAGER_H
struct AudioManager {
    void playSound(void*) {}
};
static AudioManager tmdsAudioManager;
static AudioManager* audioManager = &tmdsAudioManager;
#endif
