/* Stand-in for src/core/input.h (M5 glue, tmds-oracle; not game code): a pad on which nothing is held. CarPhysics reads it
 * after 8 frames in the air. */
#ifndef TMDS_SHIM_CARS_INPUT_H
#define TMDS_SHIM_CARS_INPUT_H
struct Input {
    BOOL isHeld(int) { return FALSE; }
};
static Input tmdsInput;
static Input* inputDevice = &tmdsInput;
#endif
