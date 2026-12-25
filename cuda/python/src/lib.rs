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
use tmds_py::episode::{Car, LAYOUT, ROWS, updates};
use tmds_py::kit::{Asked, KIT_VERSION, Kit, Picked};
use tmds_py::observe::{FIELDS, Kind};
use tmds_py::setup::{Setup, Start};
use tmds_sim_gpu::Buttons;
use tmds_sim_gpu::ghost::About;

#[global_allocator]
static MEMORY: image::Placing = image::Placing;

const KERNELS: &str = include_str!("../../gpu_sim.ptx");
/// Room for a track while it is made. The distances of the largest take a few MB.
const MOST: usize = 128 << 20;
/// Threads in a block.
const BLOCK: u32 = 256;

fn bad(e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(e.to_string())
}

fn failed(e: impl std::fmt::Display) -> PyErr {
    PyRuntimeError::new_err(e.to_string())
}

/// A part's name, and its settings in the order of the catalogue.
type Part = (String, Vec<f64>);

fn picked(parts: Vec<Part>) -> Vec<Picked> {
    parts
        .into_iter()
        .map(|(name, settings)| Picked { name, settings })
        .collect()
}

#[pyclass(module = "tmds_py._cuda", frozen)]
struct CudaCars {
    setup: Setup,
    cars: u32,
    /// Entries that a row of buttons has room for.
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
    #[pyo3(signature = (*, track, rom, run, cars, actions, steps, vary_s, look_ahead_s, distances, keep_s, sees, critic, pays, ends))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        py: Python<'_>,
        track: String,
        rom: Option<PathBuf>,
        run: Option<(Vec<u8>, f64, f64)>,
        cars: u32,
        actions: Vec<u16>,
        steps: u32,
        vary_s: f64,
        look_ahead_s: f64,
        distances: u32,
        keep_s: f64,
        sees: Vec<Part>,
        critic: Vec<Part>,
        pays: Vec<Part>,
        ends: Vec<Part>,
    ) -> PyResult<Self> {
        let asked = Asked {
            actions: actions.into_iter().map(Buttons).collect(),
            steps,
            vary_s,
            look_ahead_s,
            distances,
            keep_s,
            sees: picked(sees),
            critic: picked(critic),
            pays: picked(pays),
            ends: picked(ends),
        };
        let start = run.map_or(Start::Countdown, |(file, at_s, vary_s)| Start::Run {
            file,
            at_s,
            vary_s,
        });
        let setup = py
            .detach(|| Setup::new(&track, rom, &asked, &start))
            .map_err(bad)?;
        // As long as a try can be, unless somebody lets it go on; then `ghost` says so.
        let row = setup.row() as u32;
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
            setup,
            cars,
            row,
            context,
        })
    }

    /// The architecture that the kernels were built for, such as "sm_120a".
    #[staticmethod]
    fn arch() -> &'static str {
        let line = KERNELS.lines().find_map(|l| l.strip_prefix(".target "));
        line.map_or("?", |l| l.split(',').next().unwrap_or(l).trim())
    }

    /// The track, the kit, the distances and the start as one block. `at(bytes)` says where it will lie in the GPU's memory.
    fn image<'py>(&self, py: Python<'py>, at: Bound<'py, PyAny>) -> PyResult<Bound<'py, PyBytes>> {
        let given = self.setup.given().map_err(bad)?;
        let words = image::image(
            MOST,
            || Placed::new(given),
            |bytes| at.call1((bytes,))?.extract::<u64>(),
        )?;
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        Ok(PyBytes::new(py, &bytes))
    }

    /// As `NativeCars.openings`.
    fn openings(&self, py: Python<'_>, seed: u64, tries: usize) -> PyResult<(Vec<u64>, usize)> {
        py.detach(|| self.setup.openings(seed, tries)).map_err(bad)
    }

    /// What an agent sees, or the critic: each part's name, where its numbers begin, and its shape.
    fn parts(&self, critic: bool) -> Vec<(String, u32, Vec<u32>)> {
        let kit = &self.setup.kit;
        Kit::parts(if critic { &kit.critic } else { &kit.sees })
    }

    /// A car before its first try.
    fn first_car<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        let car = self.setup.first;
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
        critic: u64,
        paid: u64,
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
                placed, cars, held, row, n, actions, begin, seen, critic, paid, ends, trouble,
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
        critic: u64,
    ) -> PyResult<()> {
        let (n, row) = (u64::from(self.cars), u64::from(self.row));
        start(
            self,
            &self.begins,
            self.cars,
            stream,
            &mut [placed, cars, held, row, n, which, seen, critic],
        )
    }

    /// "f", "i" or "b", and how many of them each car has.
    #[staticmethod]
    fn field(name: &str) -> PyResult<(&'static str, usize)> {
        let (_, _, kind) = find(name)?;
        Ok((kind.letter(), kind.width()))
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

    /// Which of a car's rows has the buttons of this try, and how many entries.
    #[staticmethod]
    fn told(car: &[u8], which: &str) -> PyResult<(u32, u32)> {
        let told = Which::parse(which)
            .and_then(|w| w.of(&one_car_or(car)?))
            .map_err(bad)?;
        Ok((told.row, told.entries))
    }

    #[pyo3(signature = (car, held, *, which, name, skin, date_utc))]
    #[allow(clippy::too_many_arguments)]
    fn ghost<'py>(
        &self,
        py: Python<'py>,
        car: &[u8],
        held: Vec<u32>,
        which: &str,
        name: Option<String>,
        skin: Option<u8>,
        date_utc: Option<u32>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let car = one_car(car)?;
        let told = Which::parse(which).and_then(|w| w.of(&car)).map_err(bad)?;
        if told.entries > self.row {
            return Err(bad(
                "this try went on for longer than its time limit allows (10 minutes without one), and its buttons are not kept",
            ));
        }
        let buttons = updates(&held);
        let about = About {
            skin,
            driver: name,
            date_utc,
            with_track: false,
        };
        let file = py.detach(|| self.setup.ghost(car.began, &told, &buttons, &about));
        Ok(PyBytes::new(py, &file.map_err(bad)?))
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
    m.add("CAR_BYTES", size_of::<Car>())?;
    m.add("ROWS", ROWS)?;
    m.add("LAYOUT", LAYOUT.len() + placed::LAYOUT.len())?;
    // Where a car keeps its chance: an int64.
    m.add("CHANCE_AT", std::mem::offset_of!(Car, random))?;
    m.add("SOURCE", tmds_py::SOURCE)?;
    m.add("KIT_VERSION", KIT_VERSION)?;
    m.add("SIM_VERSION", tmds_sim_gpu::SIM_VERSION)?;
    Ok(())
}
