/* Stand-in for src/core/car_rumble.h (M5 glue, tmds-oracle; not game code): the Rumble Pak does nothing. */
#ifndef TMDS_SHIM_CARS_CAR_RUMBLE_H
#define TMDS_SHIM_CARS_CAR_RUMBLE_H
struct CarRumble {};
static CarRumble* carRumble;
static void carRumbleOnImpact(CarRumble*, s32) {}
static void carRumbleStop(CarRumble*) {}
static void carRumbleOnBrake(CarRumble*, s32) {}
static void carRumbleOnRumbleStrip(CarRumble*, s32) {}
#endif
