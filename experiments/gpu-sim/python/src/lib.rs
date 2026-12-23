//! Many cars on one track for Python (`example.py`). The states stay in the GPU's memory; torch gets them, and the buttons, through
//! DLPack where they lie. With `check`, each step is also driven on the CPU and every state compared.

#[path = "../../src/game.rs"]
#[allow(dead_code)]
mod game;
#[path = "../../src/shared.rs"]
mod shared;

/// What `game.rs` and this file need of `src/kernels.rs`, whose kernels are in `gpu_sim.ptx`.
mod kernels {
    use cuda_core::DeviceCopy;

    #[repr(transparent)]
    #[derive(Clone, Copy)]
    pub struct Plain<T>(pub T);
    // SAFETY: as in src/kernels.rs.
    unsafe impl<T: Copy> DeviceCopy for Plain<T> {}

    // Only the GPU reads it.
    #[allow(dead_code)]
    #[derive(Clone, Copy)]
    pub struct Track(pub *const tmds_sim_gpu::World);
    // SAFETY: as in src/kernels.rs.
    unsafe impl DeviceCopy for Track {}
}

use std::ffi::{CStr, c_char, c_void};
use std::mem::offset_of;
use std::sync::Arc;

use cpu_sim::{Buttons, CarState, RaceState, State, step};
use cuda_core::{CudaContext, CudaFunction, CudaStream, DeviceBuffer, launch_kernel_on_stream};
use game::{Courses, Tables};
use kernels::{Plain, Track};

#[global_allocator]
static MEMORY: shared::Shared = shared::Shared;

type GpuState = Plain<tmds_sim_gpu::State>;

pub struct Sim {
    stream: Arc<CudaStream>,
    steps: CudaFunction,
    courses: Courses,
    tracks: DeviceBuffer<Track>,
    track_of: DeviceBuffer<u32>,
    states: Arc<DeviceBuffer<GpuState>>,
    buttons: Arc<DeviceBuffer<u16>>,
    /// The CPU's cars.
    cars: Vec<State>,
}

type R<T> = Result<T, Box<dyn std::error::Error>>;

unsafe fn text<'a>(p: *const c_char) -> R<&'a str> {
    Ok(unsafe { CStr::from_ptr(p) }.to_str()?)
}

fn open(rom: &str, track: &str, ptx: &str, n: usize) -> R<Sim> {
    // The same context as torch's: the device's primary one.
    let context = CudaContext::new(0)?;
    context.bind_to_thread()?;
    let stream = context.default_stream();
    let module = context.load_module_from_image(std::fs::read_to_string(ptx)?.as_bytes())?;
    shared::reserve(16 << 20);
    let courses = Courses::load(rom, Tables::Races, |name| name == track);
    let first = courses.list[0].world.start(Buttons::NONE);
    let tracks = DeviceBuffer::from_host(&stream, &courses.gpu[..1])?;
    let track_of = DeviceBuffer::from_host(&stream, &vec![0u32; n])?;
    // SAFETY: the two crates' states are twins; `gpu-sim` tests it (src/same.rs).
    let twin: tmds_sim_gpu::State = unsafe { std::mem::transmute_copy(&first) };
    Ok(Sim {
        steps: module.load_function("steps")?,
        states: Arc::new(DeviceBuffer::from_host(&stream, &vec![Plain(twin); n])?),
        buttons: Arc::new(DeviceBuffer::from_host(&stream, &vec![0u16; n])?),
        cars: vec![first; n],
        stream,
        courses,
        tracks,
        track_of,
    })
}

impl Sim {
    /// One step of every car with the buttons that lie in the GPU's memory. How many cars differ from the CPU's, 0 without `check`.
    fn step(&mut self, check: bool) -> R<i64> {
        // What torch still has to write must be written.
        self.stream.context().synchronize()?;
        let n = self.cars.len();
        let mut lengths = [1u64, n as u64];
        let [mut tracks, mut track_of, mut buttons, mut states] = [
            self.tracks.cu_deviceptr(),
            self.track_of.cu_deviceptr(),
            self.buttons.cu_deviceptr(),
            self.states.cu_deviceptr(),
        ];
        let [one, all] = &mut lengths;
        let all: *mut u64 = all;
        // SAFETY: the kernel's parameters are four slices, each a pointer and a length; the buffers have one entry per car.
        unsafe {
            launch_kernel_on_stream(
                &self.steps,
                ((n as u32).div_ceil(256), 1, 1),
                (256, 1, 1),
                0,
                &self.stream,
                &mut [
                    (&raw mut tracks).cast(),
                    (one as *mut u64).cast(),
                    (&raw mut track_of).cast(),
                    all.cast::<c_void>(),
                    (&raw mut buttons).cast(),
                    all.cast(),
                    (&raw mut states).cast(),
                    all.cast(),
                ],
            )?
        };
        self.stream.synchronize()?;
        if !check {
            return Ok(0);
        }
        let held = self.buttons.to_host_vec(&self.stream)?;
        let got = self.states.to_host_vec(&self.stream)?;
        let world = &self.courses.list[0].world;
        let mut different = 0;
        for ((car, held), got) in self.cars.iter_mut().zip(held).zip(&got) {
            let _ = step(world, car, Buttons(held), &mut ());
            // SAFETY: as in `open`.
            let want: tmds_sim_gpu::State = unsafe { std::mem::transmute_copy(car) };
            different += i64::from(want != got.0);
        }
        Ok(different)
    }
}

// ---- DLPack ----

#[repr(C)]
struct DlTensor {
    data: *mut c_void,
    device_type: i32,
    device_id: i32,
    ndim: i32,
    code: u8,
    bits: u8,
    lanes: u16,
    shape: *mut i64,
    strides: *mut i64,
    byte_offset: u64,
}

#[repr(C)]
pub struct DlManagedTensor {
    tensor: DlTensor,
    context: *mut c_void,
    deleter: Option<unsafe extern "C" fn(*mut DlManagedTensor)>,
}

/// What a tensor keeps alive: its shape, and the memory it looks at.
struct Lent {
    shape: [i64; 2],
    _owner: Box<dyn std::any::Any>,
}

unsafe extern "C" fn give_back(t: *mut DlManagedTensor) {
    unsafe {
        drop(Box::from_raw((*t).context.cast::<Lent>()));
        drop(Box::from_raw(t));
    }
}

/// Signed whole numbers of `bits` bits.
fn lend(
    data: u64,
    shape: [i64; 2],
    bits: u8,
    owner: Box<dyn std::any::Any>,
) -> *mut DlManagedTensor {
    let lent = Box::into_raw(Box::new(Lent {
        shape,
        _owner: owner,
    }));
    const CUDA: i32 = 2;
    Box::into_raw(Box::new(DlManagedTensor {
        tensor: DlTensor {
            data: data as *mut c_void,
            device_type: CUDA,
            device_id: 0,
            ndim: 2,
            code: 0,
            bits,
            lanes: 1,
            shape: unsafe { (&raw mut (*lent).shape).cast() },
            strides: std::ptr::null_mut(),
            byte_offset: 0,
        },
        context: lent.cast(),
        deleter: Some(give_back),
    }))
}

// ---- for ctypes. Every pointer to a `Sim` is one of `sim_open`, not yet closed. ----

/// Null when it fails; the reason goes to stderr.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sim_open(
    rom: *const c_char,
    track: *const c_char,
    ptx: *const c_char,
    cars: u32,
) -> *mut Sim {
    let made = unsafe { text(rom) }.and_then(|rom| {
        open(
            rom,
            unsafe { text(track)? },
            unsafe { text(ptx)? },
            cars as usize,
        )
    });
    match made {
        Ok(sim) => Box::into_raw(Box::new(sim)),
        Err(e) => {
            eprintln!("gpu-sim: {e}");
            std::ptr::null_mut()
        }
    }
}

/// int32, one row for each car: the whole state in the simulation's own layout; see `sim_column`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sim_states(sim: *const Sim) -> *mut DlManagedTensor {
    let s = unsafe { &(*sim).states };
    let shape = [s.len() as i64, (size_of::<State>() / 4) as i64];
    lend(s.cu_deviceptr(), shape, 32, Box::new(s.clone()))
}

/// int16, one for each car: what the next step's driver holds, `Buttons`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sim_buttons(sim: *const Sim) -> *mut DlManagedTensor {
    let b = unsafe { &(*sim).buttons };
    lend(
        b.cu_deviceptr(),
        [b.len() as i64, 1],
        16,
        Box::new(b.clone()),
    )
}

/// The column of a field in `sim_states`, -1 for a name not listed here. Rust decides the layout, so a script must ask.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sim_column(name: *const c_char) -> i32 {
    let car = offset_of!(State, car);
    let body = car + offset_of!(CarState, body);
    let at = match unsafe { text(name) } {
        Ok("position") => body + offset_of!(cpu_sim::Frame, position),
        Ok("forward") => body + offset_of!(cpu_sim::Frame, forward),
        Ok("left") => body + offset_of!(cpu_sim::Frame, left),
        Ok("velocity") => car + offset_of!(CarState, velocity),
        Ok("speed") => car + offset_of!(CarState, speed),
        Ok("clock") => offset_of!(State, race) + offset_of!(RaceState, clock),
        Ok("checkpoints_passed") => {
            offset_of!(State, race) + offset_of!(RaceState, checkpoints_passed)
        }
        _ => return -1,
    };
    (at / 4) as i32
}

/// The number of cars whose state is not the CPU's (0 without `check`), -1 when the step failed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sim_step(sim: *mut Sim, check: bool) -> i64 {
    unsafe { &mut *sim }.step(check).unwrap_or_else(|e| {
        eprintln!("gpu-sim: {e}");
        -1
    })
}

/// Call it before Python ends: see `shared::release`. Tensors that still exist stay valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sim_close(sim: *mut Sim) {
    drop(unsafe { Box::from_raw(sim) });
    shared::release();
}
