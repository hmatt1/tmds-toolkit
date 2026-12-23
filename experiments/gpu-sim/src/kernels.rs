//! What runs on the GPU. The driving itself is `tmds_sim_gpu`, compiled from `crates/tmds-sim/src`; here is only what hands each
//! thread its car.

use cuda_core::DeviceCopy;
use cuda_device::{DisjointSlice, cuda_module, kernel, thread};
use tmds_sim_gpu::{
    Buttons, CarState, FirstHits, MAX_RAYS, NearPieces, Ray, State, World, cast_rays, step,
    step_car,
};

/// Plain numbers of another crate, for the buffers.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plain<T>(pub T);
// SAFETY: only used for the simulation's states, which are numbers without pointers. No buffer of them is made of zeros.
unsafe impl<T: Copy> DeviceCopy for Plain<T> {}

/// A track in memory that has the same address on both sides (`shared.rs`).
#[derive(Clone, Copy)]
pub struct Track(pub *const World);
// SAFETY: the address is valid on the GPU.
unsafe impl DeviceCopy for Track {}

/// Some rays, or one step, from a state made by hand.
#[derive(Clone, Copy)]
pub struct Moment {
    pub track: u32,
    pub near: NearPieces,
    pub buttons: Buttons,
    pub count: u32,
    pub rays: [Ray; MAX_RAYS],
}

pub const ANSWERS: usize = 80;

/// Every function of the simulation's arithmetic on eight numbers. For both crates: `$sim` is the one asked.
macro_rules! arithmetic {
    ($name:ident, $sim:ident) => {
        pub fn $name(n: &[i32; 8]) -> [i64; ANSWERS] {
            use $sim::math::*;
            let mut out = [0i64; ANSWERS];
            let mut at = 0;
            let mut put = |v: i64| {
                out[at] = v;
                at += 1;
            };
            let (a, b) = ([n[0], n[1], n[2]], [n[3], n[4], n[5]]);
            let wide = ((n[6] as i64) << 32) | (n[7] as u32 as i64);
            put(mul(n[0], n[3]) as i64);
            put(div(n[0], n[3]) as i64);
            put(quotient(wide, n[0]));
            put(inverse_wide(n[1]));
            put(mul_wide(n[2], wide) as i64);
            put(dot(a, b) as i64);
            put(dot_wide(a, b));
            put(length(a) as i64);
            put((wide as u64).isqrt() as i64);
            for v in [
                add(a, b),
                sub(a, b),
                neg(a),
                scale(a, n[6]),
                cross(a, b),
                unit(a),
                without_part_along(a, b),
            ] {
                for c in v {
                    put(c as i64);
                }
            }
            let turn = Frame::turn_about(unit(a), n[6]);
            let frame = Frame {
                left: a,
                up: b,
                forward: cross(a, b),
                position: [n[5], n[6], n[7]],
            };
            for f in [turn, frame.turned_by(&turn), frame.undone()] {
                for r in [f.left, f.up, f.forward, f.position] {
                    for c in r {
                        put(c as i64);
                    }
                }
            }
            for c in frame.place([n[7], n[0], n[4]]) {
                put(c as i64);
            }
            out
        }
    };
}
arithmetic!(arithmetic_gpu, tmds_sim_gpu);
arithmetic!(arithmetic_cpu, cpu_sim);

#[cuda_module]
pub mod kernels {
    use super::*;

    #[kernel]
    pub fn arithmetic(numbers: &[[i32; 8]], mut out: DisjointSlice<Plain<[i64; ANSWERS]>>) {
        let i = thread::index_1d();
        let at = i.get();
        if let Some(out) = out.get_mut(i) {
            out.0 = arithmetic_gpu(&numbers[at]);
        }
    }

    #[kernel]
    pub fn rays(
        tracks: &[Track],
        moments: &[Plain<Moment>],
        mut out: DisjointSlice<Plain<FirstHits>>,
    ) {
        let i = thread::index_1d();
        let at = i.get();
        if let Some(out) = out.get_mut(i) {
            let m = &moments[at].0;
            // SAFETY: `Track`.
            let world = unsafe { &*tracks[m.track as usize].0 };
            out.0 = cast_rays(&world.track, &m.near, &m.rays[..m.count as usize], &mut ());
        }
    }

    /// The car's own step alone, `CarPhysics::update`.
    #[kernel]
    pub fn single_steps(
        tracks: &[Track],
        moments: &[Plain<Moment>],
        mut cars: DisjointSlice<Plain<CarState>>,
    ) {
        let i = thread::index_1d();
        let at = i.get();
        if let Some(car) = cars.get_mut(i) {
            let m = &moments[at].0;
            // SAFETY: `Track`.
            let world = unsafe { &*tracks[m.track as usize].0 };
            step_car(
                &world.car,
                &world.track,
                &m.near,
                &mut car.0,
                m.buttons,
                &mut (),
            );
        }
    }

    /// `World::start`: the car put on the start piece and settled, the countdown at three seconds.
    #[kernel]
    pub fn start(
        tracks: &[Track],
        track_of: &[u32],
        buttons: &[u16],
        mut states: DisjointSlice<Plain<State>>,
    ) {
        let i = thread::index_1d();
        let at = i.get();
        if let Some(state) = states.get_mut(i) {
            // SAFETY: `Track`.
            let world = unsafe { &*tracks[track_of[at] as usize].0 };
            state.0 = world.start(Buttons(buttons[at]));
        }
    }

    /// `step`: one whole update of the race, every car with its own track and buttons.
    #[kernel]
    pub fn steps(
        tracks: &[Track],
        track_of: &[u32],
        buttons: &[u16],
        mut states: DisjointSlice<Plain<State>>,
    ) {
        let i = thread::index_1d();
        let at = i.get();
        if let Some(state) = states.get_mut(i) {
            // SAFETY: `Track`.
            let world = unsafe { &*tracks[track_of[at] as usize].0 };
            // The state itself says when it had to stop.
            let _ = step(world, &mut state.0, Buttons(buttons[at]), &mut ());
        }
    }
}
