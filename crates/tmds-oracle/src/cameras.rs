//! The game's cameras of a race, host-built from the decompilation (`docs/formats/cameras.md` 9): `Chase1Camera`, `Chase2Camera`,
//! `CarMountedCamera`, `PullBackCamera`, and of `CameraManager` the switching, fading, blending and the field of view.
//!
//! Without the decompilation at build time [`CameraGame::open`] returns [`OracleError::NotBuilt`].

use crate::error::OracleError;

/// What the scene's camera is after an update, raw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameShot {
    /// Left, up, forward and the place.
    pub matrix: [[i32; 3]; 4],
    pub fov: i32,
    /// The kind of the camera that counts most: 1 near, 2 far, 3 bumper, 4 finish.
    pub main: i32,
}

#[cfg(not(tmds_oracle_game))]
pub use stub::CameraGame;

#[cfg(tmds_oracle_game)]
pub use session::CameraGame;

#[cfg(not(tmds_oracle_game))]
mod stub {
    use super::*;

    /// Not built: [`CameraGame::open`] always fails.
    #[derive(Debug)]
    pub struct CameraGame {
        never: std::convert::Infallible,
    }

    impl CameraGame {
        pub fn open(
            _: &[i16; 4096 * 2],
            _: &[(&str, [i32; 3])],
            _: i32,
        ) -> Result<Self, OracleError> {
            Err(OracleError::NotBuilt)
        }

        pub fn switch(&mut self, _: i32, _: bool) {
            match self.never {}
        }

        pub fn fade(&mut self, _: i32, _: i32) {
            match self.never {}
        }

        pub fn loop_mode(&mut self, _: bool) {
            match self.never {}
        }

        pub fn kick(&mut self) {
            match self.never {}
        }

        pub fn restart(&mut self) {
            match self.never {}
        }

        pub fn cycle(&self) -> [i32; 3] {
            match self.never {}
        }

        pub fn update(&mut self, _: &[[i32; 3]; 4], _: [i32; 3], _: bool) -> GameShot {
            match self.never {}
        }
    }
}

#[cfg(tmds_oracle_game)]
mod session {
    use std::ffi::CString;
    use std::sync::MutexGuard;

    use super::*;
    use crate::ffi_cameras as ffi;

    /// A session with the game's cameras. It holds the lock around game code while it lives.
    pub struct CameraGame {
        _lock: MutexGuard<'static, ()>,
    }

    impl Drop for CameraGame {
        fn drop(&mut self) {
            ffi::end();
        }
    }

    impl CameraGame {
        /// `sine`: the ROM's `FX_SinCosTable_`. `values`: the car's entry in `config/cameras`; a single number is the first of three.
        /// `frame_time`: a step of the race clock.
        ///
        /// # Errors
        /// [`OracleError::NotBuilt`] without the decompilation.
        pub fn open(
            sine: &[i16; 4096 * 2],
            values: &[(&str, [i32; 3])],
            frame_time: i32,
        ) -> Result<Self, OracleError> {
            let game = Self {
                _lock: crate::lock::game(),
            };
            ffi::set_sine(sine);
            for (name, v) in values {
                let name = CString::new(*name).expect("a name without a zero");
                ffi::value(&name, *v);
            }
            assert!(ffi::begin(frame_time), "the classes have one size");
            Ok(game)
        }

        /// `cameraManagerSwitchTo`. `kind`: 1 to 4.
        pub fn switch(&mut self, kind: i32, reset: bool) {
            assert!((1..=4).contains(&kind));
            ffi::switch(kind, reset);
        }

        /// `cameraManagerFadeTo`. `kind`: 1 to 4.
        pub fn fade(&mut self, kind: i32, speed: i32) {
            assert!((1..=4).contains(&kind));
            ffi::fade(kind, speed);
        }

        /// `CarMountedCamera::loopMode`.
        pub fn loop_mode(&mut self, on: bool) {
            ffi::loop_mode(on);
        }

        /// The car gets onto a boost pad.
        pub fn kick(&mut self) {
            ffi::kick();
        }

        /// The cameras' part of `raceTrackRestart`, before the switch.
        pub fn restart(&mut self) {
            ffi::restart();
        }

        /// `cameraSwitchCycle`: the kinds in SELECT's order.
        pub fn cycle(&self) -> [i32; 3] {
            ffi::cycle()
        }

        /// `cameraManagerUpdate`.
        pub fn update(
            &mut self,
            car: &[[i32; 3]; 4],
            velocity: [i32; 3],
            in_air: bool,
        ) -> GameShot {
            let car = std::array::from_fn(|i| car[i / 3][i % 3]);
            let out = ffi::update(&car, &velocity, in_air);
            GameShot {
                matrix: std::array::from_fn(|r| std::array::from_fn(|c| out[r * 3 + c])),
                fov: out[12],
                main: out[13],
            }
        }
    }
}
