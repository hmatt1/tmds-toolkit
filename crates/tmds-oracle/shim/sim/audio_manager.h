/* Stand-in for src/sound/audio_manager.h (M10 glue, tmds-oracle; not game code): silent. */
#ifndef TMDS_SHIM_SIM_AUDIO_MANAGER_H
#define TMDS_SHIM_SIM_AUDIO_MANAGER_H
struct AudioManager {
    u8 fullUnload;
    int sfxFade, musicFade;
    void playSound(void*) {}
};
static AudioManager tmdsAudioManager;
static AudioManager* audioManager = &tmdsAudioManager;
static void audioManagerFadeIn(AudioManager*, int, int) {}
static void audioManagerUpdate(AudioManager*) {}
#endif
