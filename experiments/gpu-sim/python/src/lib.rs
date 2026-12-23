//! `tmds_py._cuda`: many cars learning one track on a graphics card. The kernels are `../src/kernels.rs`; what they compute is
//! `crates/tmds-py/src/episode.rs`, the same code that the processor runs.
//!
//! **All of the GPU's memory is torch's.** `cuda.py` makes the tensors and hands over their addresses and torch's current stream; here are
//! only the kernels, and what a ghost needs. Private to the package: every address has to be that of a tensor as large as said here.

#[path = "../../src/image.rs"]
mod image;
#[path = "../../src/placed.rs"]
mod placed;

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Arc;

use cuda_core::{CudaContext, CudaFunction, CudaModule, launch_kernel};
use placed::Placed;
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use tmds_py::cars::{Which, fingerprint};
use tmds_py::course::{Course, LineFrom};
use tmds_py::episode::{Car, LAYOUT, ROWS, Task, at_the_go};
use tmds_py::line::Counts;
use tmds_py::observe::{FIELDS, Kind, OBSERVATION};
use tmds_sim_gpu::ghost::About;
use tmds_sim_gpu::{Buttons, State};

#[global_allocator]
static MEMORY: image::Placing = image::Placing;

const KERNELS: &str = include_str!("../../gpu_sim.ptx");
/// Room for a track while it is made; the largest takes less than 1 MB.
const MOST: usize = 16 << 20;
/// Threads in a block.
const BLOCK: u32 = 256;

fn bad(e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(e.to_string())
}

fn failed(e: impl std::fmt::Display) -> PyErr {
    PyRuntimeError::new_err(e.to_string())
}

/// Metres from the start, lap, and what is counted there.
type Gate = (f32, i32, &'static str);

#[pyclass(module = "tmds_py._cuda", frozen)]
struct CudaCars {
    course: Course,
    task: Task,
    start: State,
    cars: u32,
    /// Decisions that a row of buttons has room for.
    #[pyo3(get)]
    row: u32,
    context: Arc<CudaContext>,
    // The functions are the module's, and gone with it.
    _module: Arc<CudaModule>,
    turns: CudaFunction,
    begins: CudaFunction,
    seeds: CudaFunction,
    fields: CudaFunction,
    layout: CudaFunction,
}

/// A kernel's parameters, each in 8 bytes: the driver reads as many of them as the parameter has.
fn start(
    cars: &CudaCars,
    kernel: &CudaFunction,
    threads: u32,
    stream: usize,
    parameters: &mut [u64],
) -> PyResult<()> {
    let mut all: Vec<*mut c_void> = parameters
        .iter_mut()
        .map(|p| (p as *mut u64).cast())
        .collect();
    cars.context.bind_to_thread().map_err(failed)?;
    // SAFETY: the parameters are those of the kernel in kernels.rs, and the tensors are as large as `cuda.py` was told.
    unsafe {
        launch_kernel(
            kernel.cu_function(),
            (threads.div_ceil(BLOCK), 1, 1),
            (BLOCK, 1, 1),
            0,
            stream as _,
            &mut all,
        )
    }
    .map_err(failed)
}

fn one_car(bytes: &[u8]) -> PyResult<Car> {
    if bytes.len() != size_of::<Car>() {
        return Err(bad("not the bytes of a car"));
    }
    // SAFETY: `cuda.py` passes what a kernel has written for a `Car`, whose layout was compared.
    Ok(unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast()) })
}

#[pymethods]
impl CudaCars {
    #[new]
    #[pyo3(signature = (*, track, rom, medal, points, cars, actions, updates, time_limit_s, stuck_s, lost_m, reward_per_m,
                        reward_finish, random_start))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        track: String,
        rom: Option<PathBuf>,
        medal: usize,
        points: Option<Vec<[f64; 3]>>,
        cars: u32,
        actions: Vec<u16>,
        updates: u32,
        time_limit_s: Option<f32>,
        stuck_s: f32,
        lost_m: f32,
        reward_per_m: f32,
        reward_finish: f32,
        random_start: u32,
    ) -> PyResult<Self> {
        let line = points.map_or(LineFrom::Medal(medal.min(2)), LineFrom::Points);
        let rom = rom
            .map(|p| std::fs::read(&p).map_err(|e| bad(format!("{}: {e}", p.display()))))
            .transpose()?;
        let course = Course::load(&track, rom.as_deref(), &line).map_err(bad)?;
        let task = Task {
            actions: actions.into_iter().map(Buttons).collect(),
            updates,
            time_limit_s: time_limit_s.unwrap_or(course.time_limit_s()),
            stuck_s,
            lost_m,
            reward_per_m,
            reward_finish,
            random_start,
        };
        task.check().map_err(bad)?;
        let start = at_the_go(&course.world).map_err(bad)?;
        // As long as an episode can be, unless somebody's own `end` lets it go on; then `ghost` says so.
        let row = (f64::from(task.time_limit_s) * 60.0 / f64::from(updates)).ceil() + 2.0;
        if !(row > 0.0 && row < 1e6) {
            return Err(bad("time_limit_s must be between 0 s and some hours"));
        }
        // The device's primary context, which is torch's too.
        let context = CudaContext::new(0).map_err(failed)?;
        context.bind_to_thread().map_err(failed)?;
        let module = context
            .load_module_from_image(KERNELS.as_bytes())
            .map_err(failed)?;
        let kernel = |name| module.load_function(name).map_err(failed);
        Ok(Self {
            turns: kernel("turns")?,
            begins: kernel("begins")?,
            seeds: kernel("seeds")?,
            fields: kernel("fields")?,
            layout: kernel("layout")?,
            _module: module,
            course,
            task,
            start,
            cars,
            row: row as u32,
            context,
        })
    }

    /// The architecture that the kernels were built for, such as "sm_120a".
    #[staticmethod]
    fn arch() -> &'static str {
        let line = KERNELS.lines().find_map(|l| l.strip_prefix(".target "));
        line.map_or("?", |l| l.split(',').next().unwrap_or(l).trim())
    }

    #[getter]
    fn time_limit_s(&self) -> f32 {
        self.task.time_limit_s
    }

    /// The track, the line, the task and the start as one block. `at(bytes)` says where it will lie in the GPU's memory.
    fn image<'py>(&self, py: Python<'py>, at: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyBytes>> {
        let words = image::image(
            MOST,
            || {
                Placed::new(
                    &self.course.world,
                    &self.course.line,
                    &self.task,
                    &self.start,
                )
            },
            |bytes| at.call1((bytes,))?.extract::<u64>(),
        )?;
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        Ok(PyBytes::new(py, &bytes))
    }

    /// A car before its first episode.
    fn first_car<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        let car = Car::new(&self.start);
        let mut bytes = vec![0u8; size_of::<Car>()];
        // SAFETY: as many bytes as a `Car` has.
        unsafe {
            std::ptr::copy_nonoverlapping(
                (&raw const car).cast::<u8>(),
                bytes.as_mut_ptr(),
                bytes.len(),
            )
        };
        PyBytes::new(py, &bytes)
    }

    /// Writes the kernels' own layout, int64, to `to`, and gives ours.
    fn layout(&self, stream: usize, to: u64) -> PyResult<Vec<usize>> {
        start(self, &self.layout, 1, stream, &mut [to])?;
        Ok([&LAYOUT[..], &placed::LAYOUT[..]].concat())
    }

    fn seed(&self, stream: usize, cars: u64, seed: u64) -> PyResult<()> {
        let n = u64::from(self.cars);
        start(self, &self.seeds, self.cars, stream, &mut [cars, n, seed])
    }

    /// `Cars::decide`. `trouble`, one uint32, becomes 1 when an action does not exist.
    #[allow(clippy::too_many_arguments)]
    fn decide(
        &self,
        stream: usize,
        placed: u64,
        cars: u64,
        held: u64,
        actions: u64,
        begin: u64,
        seen: u64,
        rewards: u64,
        ends: u64,
        trouble: u64,
    ) -> PyResult<()> {
        let (n, row) = (u64::from(self.cars), u64::from(self.row));
        start(
            self,
            &self.turns,
            self.cars,
            stream,
            &mut [
                placed, cars, held, row, n, actions, begin, seen, rewards, ends, trouble,
            ],
        )
    }

    /// `Cars::reset`.
    #[allow(clippy::too_many_arguments)]
    fn reset(
        &self,
        stream: usize,
        placed: u64,
        cars: u64,
        held: u64,
        which: u64,
        seen: u64,
    ) -> PyResult<()> {
        let (n, row) = (u64::from(self.cars), u64::from(self.row));
        start(
            self,
            &self.begins,
            self.cars,
            stream,
            &mut [placed, cars, held, row, n, which, seen],
        )
    }

    /// "f", "i" or "b", and how many of them each car has.
    #[staticmethod]
    fn field(name: &str) -> PyResult<(&'static str, usize)> {
        let (_, _, kind) = find(name)?;
        let letter = match kind {
            Kind::Floats(_) => "f",
            Kind::Whole => "i",
            Kind::Truth(_) => "b",
        };
        Ok((letter, kind.width()))
    }

    fn get(&self, stream: usize, placed: u64, cars: u64, name: &str, to: u64) -> PyResult<()> {
        let (i, _, kind) = find(name)?;
        let bytes = u64::from(matches!(kind, Kind::Truth(_)));
        start(
            self,
            &self.fields,
            self.cars,
            stream,
            &mut [
                placed,
                cars,
                u64::from(self.cars),
                i as u64,
                kind.width() as u64,
                bytes,
                to,
            ],
        )
    }

    /// Which of a car's rows has the buttons of this episode, and how many.
    #[staticmethod]
    fn told(car: &[u8], which: &str) -> PyResult<(u32, u32)> {
        let told = Which::parse(which)
            .and_then(|w| w.of(&one_car_or(car)?))
            .map_err(bad)?;
        Ok((told.row, told.decisions))
    }

    #[pyo3(signature = (car, buttons, *, which, name, skin, date_utc))]
    #[allow(clippy::too_many_arguments)]
    fn ghost<'py>(
        &self,
        py: Python<'py>,
        car: &[u8],
        buttons: Vec<u16>,
        which: &str,
        name: Option<String>,
        skin: Option<u8>,
        date_utc: Option<u32>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let car = one_car(car)?;
        let told = Which::parse(which).and_then(|w| w.of(&car)).map_err(bad)?;
        if told.decisions > self.row {
            return Err(bad(format!(
                "this episode has {} decisions, more than time_limit_s allows, and only {} are kept",
                told.decisions, self.row
            )));
        }
        let buttons: Vec<Buttons> = buttons.into_iter().map(Buttons).collect();
        let about = About {
            skin,
            driver: name,
            date_utc,
            with_track: false,
        };
        let file = py.detach(|| {
            self.course
                .ghost(self.task.updates, &told, &buttons, &about)
        });
        Ok(PyBytes::new(py, &file.map_err(bad)?))
    }

    /// The line's points, float32, three for each, and where the race counts something.
    fn line<'py>(&self, py: Python<'py>) -> (Bound<'py, PyBytes>, Vec<Gate>) {
        let line = &self.course.line;
        let points: Vec<u8> = line
            .points()
            .iter()
            .flatten()
            .flat_map(|c| c.to_le_bytes())
            .collect();
        let gates = line.gates.iter().map(|g| {
            let what = match g.what {
                Counts::Checkpoint(_) => "checkpoint",
                Counts::Lap => "lap",
                Counts::Finish => "finish",
            };
            (g.at_m, g.lap, what)
        });
        (PyBytes::new(py, &points), gates.collect())
    }

    /// As `NativeCars.fingerprints`, uint64, from the bytes of any number of cars.
    #[staticmethod]
    fn fingerprints<'py>(py: Python<'py>, cars: &[u8]) -> PyResult<Bound<'py, PyBytes>> {
        let all = cars
            .chunks(size_of::<Car>())
            .map(|c| Ok(fingerprint(&one_car(c)?).to_le_bytes()))
            .collect::<PyResult<Vec<_>>>()?;
        Ok(PyBytes::new(py, all.as_flattened()))
    }

    #[staticmethod]
    fn text(car: &[u8]) -> PyResult<String> {
        Ok(format!("{:#?}", one_car(car)?))
    }
}

fn one_car_or(bytes: &[u8]) -> Result<Car, String> {
    one_car(bytes).map_err(|e| e.to_string())
}

fn find(name: &str) -> PyResult<(usize, &'static str, Kind)> {
    let i = FIELDS.iter().position(|f| f.0 == name);
    let i = i.ok_or_else(|| bad(format!("there is no field {name:?}")))?;
    Ok((i, FIELDS[i].0, FIELDS[i].2))
}

#[pymodule]
fn _cuda(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<CudaCars>()?;
    m.add("OBSERVATION", OBSERVATION)?;
    m.add("CAR_BYTES", size_of::<Car>())?;
    m.add("ROWS", ROWS)?;
    m.add("LAYOUT", LAYOUT.len() + placed::LAYOUT.len())?;
    m.add("SIM_VERSION", tmds_sim_gpu::SIM_VERSION)?;
    Ok(())
}
