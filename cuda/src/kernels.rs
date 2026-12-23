//! What runs on the GPU. The driving itself is `tmds_sim_gpu`, compiled from `crates/tmds-sim/src`; here is only what hands each
//! thread its car.

use cuda_core::DeviceCopy;
use cuda_device::{DisjointSlice, cuda_module, kernel, thread};
use tmds_py::episode::{Car, ROWS, Rows};
use tmds_py::kit::Kit;
use tmds_py::observe::{Field, Seen, observe};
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

/// A track in the GPU's memory (`image.rs`).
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

/// The rows of buttons of one car, for `tmds_py::episode`.
struct Strip {
    first: *mut u32,
    length: usize,
}

impl Rows for Strip {
    fn write(&mut self, row: usize, at: usize, entry: u32) {
        // A try that goes on longer than its time limit is not kept to its end; `ghost` says so.
        if at < self.length {
            // SAFETY: `turns` and `begins` were given `ROWS` rows of this length for each car.
            unsafe { *self.first.add(row * self.length + at) = entry };
        }
    }
}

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
    use crate::placed::Placed;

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
            let rays = &m.rays[..m.count as usize];
            out.0 = cast_rays(&world.track, &m.near, rays, &mut ()).unwrap_or([None; MAX_RAYS]);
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

    // ---- learning: `backend="cuda"` of tmds-py. One thread for each car, all tensors torch's; what they hold is in python/src/lib.rs. ----

    /// The row of car `i` in a table with so many numbers for each. An empty table has no address.
    ///
    /// # Safety
    /// `first` is the address of the table, and nobody else has this row.
    unsafe fn row_of<'a>(first: *mut f32, i: usize, width: usize) -> &'a mut [f32] {
        if width == 0 {
            return &mut [];
        }
        // SAFETY: as above.
        unsafe { core::slice::from_raw_parts_mut(first.add(i * width), width) }
    }

    /// `Cars::decide`: a decision of every car, or the beginning of a new try, and what it sees then.
    ///
    /// # Safety
    /// Every address is that of as many values as there are cars, `n`: in `seen`, `critic` and `paid` as many for each as the kit says,
    /// `ROWS * row` in `held`.
    #[kernel]
    pub unsafe fn turns(
        placed: *const Placed,
        cars: *mut Car,
        held: *mut u32,
        row: u64,
        n: u64,
        actions: *const i64,
        begin: *const u8,
        seen: *mut f32,
        critic: *mut f32,
        paid: *mut f32,
        ends: *mut u8,
        trouble: *mut u32,
    ) {
        let i = thread::index_1d().get();
        if i >= n as usize {
            return;
        }
        // SAFETY: as above; no other thread has this car.
        unsafe {
            let given = (*placed).given();
            let car = &mut *cars.add(i);
            let length = row as usize;
            let mut rows = Strip {
                first: held.add(i * ROWS * length),
                length,
            };
            let paid = row_of(paid, i, given.kit.pays.len());
            let (action, begin) = (*actions.add(i), *begin.add(i) != 0);
            if !begin && (action < 0 || action as usize >= given.kit.actions.len()) {
                // The car stands still in time. Python raises it.
                *trouble = 1;
                let mut k = 0;
                while k < paid.len() {
                    paid[k] = 0.0;
                    k += 1;
                }
                *ends.add(i) = 0;
            } else {
                *ends.add(i) = car.turn(given, &mut rows, begin, action as usize, paid) as u8;
            }
            let (sees, more) = (&given.kit.sees, &given.kit.critic);
            observe(given, car, sees, row_of(seen, i, Kit::width(sees)));
            observe(given, car, more, row_of(critic, i, Kit::width(more)));
        }
    }

    /// `Cars::reset`: a new try for some cars, and what they see.
    ///
    /// # Safety
    /// As in `turns`.
    #[kernel]
    pub unsafe fn begins(
        placed: *const Placed,
        cars: *mut Car,
        held: *mut u32,
        row: u64,
        n: u64,
        which: *const u8,
        seen: *mut f32,
        critic: *mut f32,
    ) {
        let i = thread::index_1d().get();
        // SAFETY: as in `turns`.
        unsafe {
            if i >= n as usize || *which.add(i) == 0 {
                return;
            }
            let given = (*placed).given();
            let car = &mut *cars.add(i);
            let length = row as usize;
            let mut rows = Strip {
                first: held.add(i * ROWS * length),
                length,
            };
            car.begin(given, &mut rows);
            let (sees, more) = (&given.kit.sees, &given.kit.critic);
            observe(given, car, sees, row_of(seen, i, Kit::width(sees)));
            observe(given, car, more, row_of(critic, i, Kit::width(more)));
        }
    }

    /// `Cars::seed`.
    ///
    /// # Safety
    /// `cars` is the address of `n` cars.
    #[kernel]
    pub unsafe fn seeds(cars: *mut Car, n: u64, seed: u64) {
        let i = thread::index_1d().get();
        if i < n as usize {
            // SAFETY: as above; no other thread has this car.
            unsafe { (*cars.add(i)).seed(seed, i) };
        }
    }

    /// A field of every car, `width` numbers for each: of 4 bytes, or with `bytes` truths of one.
    ///
    /// # Safety
    /// `field` is the number of a `Field`, and `to` has room for them.
    #[kernel]
    pub unsafe fn fields(
        placed: *const Placed,
        cars: *const Car,
        n: u64,
        field: u64,
        width: u64,
        bytes: u64,
        to: *mut u32,
    ) {
        let i = thread::index_1d().get();
        if i >= n as usize {
            return;
        }
        // SAFETY: as above.
        unsafe {
            let field: Field = core::mem::transmute(field as u32);
            let read = field.read(Seen::car((*placed).given(), &*cars.add(i)));
            let width = width as usize;
            let mut k = 0;
            while k < width {
                if bytes != 0 {
                    *to.cast::<u8>().add(i * width + k) = read[k] as u8;
                } else {
                    *to.add(i * width + k) = read[k];
                }
                k += 1;
            }
        }
    }

    /// How the GPU's side lays out what the processor writes and reads.
    ///
    /// # Safety
    /// `to` has room for both lists.
    #[kernel]
    pub unsafe fn layout(to: *mut u64) {
        if thread::index_1d().get() == 0 {
            let (car, placed) = (tmds_py::episode::LAYOUT, crate::placed::LAYOUT);
            let mut k = 0;
            while k < car.len() {
                // SAFETY: as above.
                unsafe { *to.add(k) = car[k] as u64 };
                k += 1;
            }
            let mut k = 0;
            while k < placed.len() {
                // SAFETY: as above.
                unsafe { *to.add(car.len() + k) = placed[k] as u64 };
                k += 1;
            }
        }
    }
}
