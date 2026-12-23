//! `unsafe` calls into library `tmds_oracle_cameras` (`cpp/cameras_harness.cpp`); safe layer `cameras.rs`.
//!
//! Common precondition of every function: the caller holds the lock around game code. Between [`begin`] and [`end`] there is a camera manager;
//! the functions that need one are only called then ([`crate::cameras::CameraGame`]).
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_int};

unsafe extern "C" {
    fn tmds_cars_set_sine(pairs: *const i16);
    fn tmds_cameras_end();
    fn tmds_cameras_value(name: *const c_char, v3: *const c_int);
    fn tmds_cameras_begin(frame_time: c_int) -> c_int;
    fn tmds_cameras_switch(kind: c_int, reset: c_int);
    fn tmds_cameras_fade(kind: c_int, speed: c_int);
    fn tmds_cameras_loop_mode(on: c_int);
    fn tmds_cameras_kick();
    fn tmds_cameras_restart();
    fn tmds_cameras_cycle(i: c_int) -> c_int;
    fn tmds_cameras_update(
        car12: *const c_int,
        velocity3: *const c_int,
        in_air: c_int,
        out14: *mut c_int,
    );
}

pub fn set_sine(pairs: &[i16; 4096 * 2]) {
    // SAFETY: the glue copies 8192 s16; common precondition.
    unsafe { tmds_cars_set_sine(pairs.as_ptr()) }
}

pub fn value(name: &CStr, v: [i32; 3]) {
    // SAFETY: both are read only during the call; common precondition.
    unsafe { tmds_cameras_value(name.as_ptr(), v.as_ptr()) }
}

/// Whether there is a manager now: not if its unit has other sizes for the classes than theirs.
pub fn begin(frame_time: i32) -> bool {
    // SAFETY: common precondition.
    unsafe { tmds_cameras_begin(frame_time) != 0 }
}

pub fn end() {
    // SAFETY: common precondition; without a manager it does nothing.
    unsafe { tmds_cameras_end() }
}

/// `kind`: 1 to 4.
pub fn switch(kind: i32, reset: bool) {
    // SAFETY: there is a manager, and it has these kinds.
    unsafe { tmds_cameras_switch(kind, reset.into()) }
}

/// `kind`: 1 to 4.
pub fn fade(kind: i32, speed: i32) {
    // SAFETY: as `switch`.
    unsafe { tmds_cameras_fade(kind, speed) }
}

pub fn loop_mode(on: bool) {
    // SAFETY: there is a manager.
    unsafe { tmds_cameras_loop_mode(on.into()) }
}

pub fn kick() {
    // SAFETY: there is a manager.
    unsafe { tmds_cameras_kick() }
}

pub fn restart() {
    // SAFETY: there is a manager.
    unsafe { tmds_cameras_restart() }
}

pub fn cycle() -> [i32; 3] {
    // SAFETY: 0 to 2 are the array's indices.
    [0, 1, 2].map(|i| unsafe { tmds_cameras_cycle(i) })
}

pub fn update(car: &[i32; 12], velocity: &[i32; 3], in_air: bool) -> [i32; 14] {
    let mut out = [0; 14];
    // SAFETY: 12 and 3 readable ints, 14 writable ones; there is a manager.
    unsafe {
        tmds_cameras_update(
            car.as_ptr(),
            velocity.as_ptr(),
            in_air.into(),
            out.as_mut_ptr(),
        );
    }
    out
}
