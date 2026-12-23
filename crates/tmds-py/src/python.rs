//! The module `tmds_py._native`: thin, and private to the package `tmds_py`, whose Python files say what everything means.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use numpy::{
    IntoPyArray, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2, PyReadwriteArray1,
    PyReadwriteArray2,
};
use pyo3::exceptions::{PyIndexError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};
use tmds_sim::ghost::About;
use tmds_sim::math::to_f64;
use tmds_sim::{
    Buttons, CAR_WORDS, CARS_A_THREAD, Events, MAX_SHAPES, PutBack, RACE_WORDS, SIM_VERSION, State,
    Stop, World, Worlds, step_batch,
};

use crate::cars::{Car, Cars, Out, Task, pool, shown_before, speedometer, spread};
use crate::course::{self, Course, LineFrom};
use crate::line::Counts;
use crate::observe::{FIELDS, Field, LIMIT, OBSERVATION, field};

fn bad(e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(e.to_string())
}

fn read_rom(path: Option<PathBuf>) -> PyResult<Option<Vec<u8>>> {
    path.map(|p| std::fs::read(&p).map_err(|e| bad(format!("{}: {e}", p.display()))))
        .transpose()
}

/// Metres from the start, lap, and what is counted there.
type Gate = (f32, i32, &'static str);

/// Loading a race takes a tenth of a second, and a vector of single environments asks for the same one again and again.
type Key = (String, Option<PathBuf>, String);
static LOADED: Mutex<Option<HashMap<Key, Arc<Course>>>> = Mutex::new(None);

fn load(track: String, rom: Option<PathBuf>, line: &LineFrom) -> PyResult<Arc<Course>> {
    let key = (track, rom, format!("{line:?}"));
    let mut loaded = LOADED.lock().map_err(bad)?;
    let loaded = loaded.get_or_insert_default();
    if let Some(course) = loaded.get(&key) {
        return Ok(Arc::clone(course));
    }
    let bytes = read_rom(key.1.clone())?;
    let course = Arc::new(Course::load(&key.0, bytes.as_deref(), line).map_err(bad)?);
    loaded.insert(key, Arc::clone(&course));
    Ok(course)
}

/// One field of all cars: a list, or a table when it has several numbers for each car.
fn table<T: numpy::Element + Copy + Default>(
    py: Python<'_>,
    cars: usize,
    width: usize,
    mut fill: impl FnMut(usize, &mut [T]),
) -> PyResult<Py<PyAny>> {
    let mut all = vec![T::default(); cars * width];
    for (i, row) in all.chunks_exact_mut(width).enumerate() {
        fill(i, row);
    }
    let all = all.into_pyarray(py);
    Ok(if width == 1 {
        all.into_any().unbind()
    } else {
        all.reshape([cars, width])?.into_any().unbind()
    })
}

fn read<'a>(
    py: Python<'_>,
    name: &str,
    cars: usize,
    state: impl Fn(usize) -> &'a State,
) -> PyResult<Py<PyAny>> {
    match field(name) {
        Some(Field::Floats(width, f)) => table(py, cars, width, |i, row| f(state(i), row)),
        Some(Field::Whole(f)) => table(py, cars, 1, |i, row| row[0] = f(state(i))),
        Some(Field::Truth(width, f)) => table(py, cars, width, |i, row| f(state(i), row)),
        None => Err(bad(format!("there is no field {name:?}"))),
    }
}

/// The fields that only a car with a task has.
const TASK_FIELDS: [&str; 9] = [
    "progress_m",
    "gained_m",
    "line_m",
    "line_distance_m",
    "next_checkpoint_m",
    "step",
    "finish_time_s",
    "episode_reward",
    "episode_decisions",
];

/// [`Cars`].
#[pyclass(module = "tmds_py._native")]
struct NativeCars(Cars);

#[pymethods]
impl NativeCars {
    #[new]
    #[pyo3(signature = (*, track, rom, medal, points, cars, actions, updates, time_limit_s, stuck_s, lost_m, reward_per_m,
                        reward_finish, random_start, threads))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        track: String,
        rom: Option<PathBuf>,
        medal: usize,
        points: Option<Vec<[f64; 3]>>,
        cars: usize,
        actions: Vec<u16>,
        updates: u32,
        time_limit_s: Option<f32>,
        stuck_s: f32,
        lost_m: f32,
        reward_per_m: f32,
        reward_finish: f32,
        random_start: u32,
        threads: usize,
    ) -> PyResult<Self> {
        let line = points.map_or(LineFrom::Medal(medal.min(2)), LineFrom::Points);
        let course = load(track, rom, &line)?;
        let task = Task {
            actions: actions.into_iter().map(Buttons).collect(),
            updates,
            // Room for a beginner's detours.
            time_limit_s: time_limit_s.unwrap_or(course.seconds * 2.5 + 10.0),
            stuck_s,
            lost_m,
            reward_per_m,
            reward_finish,
            random_start,
        };
        Cars::new(course, cars, task, threads)
            .map(Self)
            .map_err(bad)
    }

    fn seed(&mut self, seed: u64) {
        self.0.seed(seed);
    }

    fn decide(
        &mut self,
        py: Python<'_>,
        actions: PyReadonlyArray1<'_, i64>,
        skip: PyReadonlyArray1<'_, bool>,
        mut observations: PyReadwriteArray2<'_, f32>,
        mut rewards: PyReadwriteArray1<'_, f32>,
        mut ends: PyReadwriteArray1<'_, u8>,
    ) -> PyResult<()> {
        let (n, kinds) = (self.0.list.len(), self.0.task.actions.len() as i64);
        let (actions, skip) = (actions.as_slice()?, skip.as_slice()?);
        let out = Out {
            observations: observations.as_slice_mut()?,
            rewards: rewards.as_slice_mut()?,
            ends: ends.as_slice_mut()?,
        };
        if [actions.len(), skip.len(), out.rewards.len(), out.ends.len()] != [n; 4]
            || out.observations.len() != n * OBSERVATION
        {
            return Err(bad(format!(
                "one of everything is needed for each of {n} cars"
            )));
        }
        if let Some(a) = actions.iter().find(|a| !(0..kinds).contains(*a)) {
            return Err(bad(format!(
                "action {a}: there are only 0 to {}",
                kinds - 1
            )));
        }
        py.detach(|| self.0.decide(actions, skip, out));
        Ok(())
    }

    fn reset(
        &mut self,
        py: Python<'_>,
        which: PyReadonlyArray1<'_, bool>,
        mut observations: PyReadwriteArray2<'_, f32>,
    ) -> PyResult<()> {
        let n = self.0.list.len();
        let (which, observations) = (which.as_slice()?, observations.as_slice_mut()?);
        if which.len() != n || observations.len() != n * OBSERVATION {
            return Err(bad(format!(
                "one of everything is needed for each of {n} cars"
            )));
        }
        py.detach(|| self.0.reset(which, observations));
        Ok(())
    }

    fn get(&self, py: Python<'_>, name: &str) -> PyResult<Py<PyAny>> {
        let (list, course) = (&self.0.list, &*self.0.course);
        let n = list.len();
        let floats = |f: &dyn Fn(&Car) -> f32| table(py, n, 1, |i, row| row[0] = f(&list[i]));
        match name {
            "progress_m" => floats(&|c| c.progress_m),
            "gained_m" => floats(&|c| c.gained_m),
            "line_m" => floats(&|c| c.at_m),
            "line_distance_m" => floats(&|c| c.distance_m),
            "next_checkpoint_m" => floats(&|c| c.to_next_gate_m(course)),
            "finish_time_s" => floats(&|c| c.finish_time.map_or(f32::NAN, |t| to_f64(t) as f32)),
            "episode_reward" => floats(&|c| c.episode_reward),
            "kmh" => table(py, n, 1, |i, row| row[0] = list[i].kmh()),
            "step" => table(py, n, 1, |i, row| row[0] = list[i].step),
            "episode_decisions" => {
                table(py, n, 1, |i, row| row[0] = list[i].episode_decisions as i32)
            }
            _ => read(py, name, n, |i| &list[i].state),
        }
    }

    #[pyo3(signature = (car, *, current, name, skin, date_utc))]
    fn ghost<'py>(
        &self,
        py: Python<'py>,
        car: usize,
        current: bool,
        name: Option<String>,
        skin: Option<u8>,
        date_utc: Option<u32>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let about = About {
            skin,
            driver: name,
            date_utc,
            with_track: false,
        };
        let file = py.detach(|| self.0.ghost(car, current, &about));
        Ok(PyBytes::new(py, &file.map_err(bad)?))
    }

    /// The line's points, and where the race counts something: metres, lap, and what.
    fn line<'py>(&self, py: Python<'py>) -> PyResult<(Py<PyAny>, Vec<Gate>)> {
        let line = &self.0.course.line;
        let points = line.points();
        let table = table(py, points.len(), 3, |i, row| {
            row.copy_from_slice(&points[i])
        })?;
        let gates = line.gates.iter().map(|g| {
            let what = match g.what {
                Counts::Checkpoint(_) => "checkpoint",
                Counts::Lap => "lap",
                Counts::Finish => "finish",
            };
            (g.at_m, g.lap, what)
        });
        Ok((table, gates.collect()))
    }

    #[getter]
    fn time_limit_s(&self) -> f32 {
        self.0.task.time_limit_s
    }
}

/// States of all cars at one moment.
#[pyclass(module = "tmds_py._native", frozen)]
struct NativeSaved(Arc<World>, Vec<State>, Vec<[i32; 3]>);

/// Plain cars.
#[pyclass(module = "tmds_py._native")]
struct NativeSim {
    world: Arc<World>,
    states: Vec<State>,
    /// Where each was shown one update before, for the speedometer.
    was: Vec<[i32; 3]>,
    results: Vec<Result<Events, Stop>>,
    start: State,
    threads: Arc<rayon::ThreadPool>,
}

impl NativeSim {
    /// Numbers of a state before its near pieces, and of the longest one.
    fn widths(&self) -> (usize, usize) {
        let fixed = CAR_WORDS + RACE_WORDS + 3 * self.world.track.triggers.len();
        (fixed, fixed + 7 + 2 * MAX_SHAPES + 2)
    }
}

#[pymethods]
impl NativeSim {
    #[new]
    fn new(track: &str, rom: Option<PathBuf>, cars: usize, threads: usize) -> PyResult<Self> {
        let world = course::world(track, read_rom(rom)?.as_deref()).map_err(bad)?;
        let start = world.start(Buttons::NONE);
        Ok(Self {
            world: Arc::new(world),
            states: vec![start; cars],
            was: vec![start.race.shown.position; cars],
            results: vec![Ok(Events::default()); cars],
            start,
            threads: Arc::new(pool(threads).map_err(bad)?),
        })
    }

    /// What happened, summed up over the updates.
    fn step<'py>(
        &mut self,
        py: Python<'py>,
        buttons: PyReadonlyArray1<'_, u16>,
        updates: u32,
    ) -> PyResult<Bound<'py, PyDict>> {
        let n = self.states.len();
        let held: Vec<Buttons> = buttons.as_slice()?.iter().map(|&b| Buttons(b)).collect();
        if held.len() != n {
            return Err(bad(format!("buttons are needed for each of {n} cars")));
        }
        if let Some(i) = held.iter().position(|b| !b.is_possible()) {
            return Err(bad(format!(
                "car {i}: buttons that cannot be held together, or that do not exist: {:#x}",
                held[i].0
            )));
        }
        let mut checkpoints = vec![0i32; n];
        let mut laps = vec![0i32; n];
        let mut put_back = vec![0u8; n];
        let mut finish = vec![f32::NAN; n];
        let mut hits = vec![0i32; n];
        py.detach(|| {
            for _ in 0..updates {
                for (was, state) in self.was.iter_mut().zip(&self.states) {
                    *was = state.race.shown.position;
                }
                let (states, results) = (&mut self.states, &mut self.results);
                let world = &*self.world;
                spread(&self.threads, n, CARS_A_THREAD, || {
                    step_batch(Worlds::one(world), states, &held, results);
                });
                for (i, e) in self.results.iter().enumerate() {
                    let Ok(e) = e else { continue };
                    checkpoints[i] += e.checkpoints.count_ones() as i32;
                    laps[i] += i32::from(e.laps_ended);
                    self.was[i] =
                        shown_before(&self.world, self.was[i], &self.states[i], e.put_back);
                    match e.put_back {
                        Some(PutBack::Start) => put_back[i] = 1,
                        Some(PutBack::Checkpoint) => put_back[i] = 2,
                        None => {}
                    }
                    if let Some(time) = e.finish {
                        finish[i] = to_f64(time) as f32;
                    }
                    hits[i] += i32::from(e.step.corner_hits);
                }
            }
        });
        let out = PyDict::new(py);
        out.set_item("checkpoints", checkpoints.into_pyarray(py))?;
        out.set_item("laps", laps.into_pyarray(py))?;
        out.set_item("put_back", put_back.into_pyarray(py))?;
        out.set_item("finish_time_s", finish.into_pyarray(py))?;
        out.set_item("corner_hits", hits.into_pyarray(py))?;
        Ok(out)
    }

    fn get(&self, py: Python<'_>, name: &str) -> PyResult<Py<PyAny>> {
        if name == "kmh" {
            return table(py, self.states.len(), 1, |i, row| {
                row[0] = speedometer(self.was[i], &self.states[i]);
            });
        }
        read(py, name, self.states.len(), |i| &self.states[i])
    }

    /// Rows as in studio-ghost.md 2.7, filled up with zeros.
    fn state(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        table(py, self.states.len(), self.widths().1, |i, row| {
            let words = self.world.to_words(&self.states[i]);
            row[..words.len()].copy_from_slice(&words);
        })
    }

    fn set_state(
        &mut self,
        words: PyReadonlyArray2<'_, i32>,
        cars: PyReadonlyArray1<'_, i64>,
    ) -> PyResult<()> {
        let (fixed, width) = self.widths();
        let (words, cars) = (words.as_slice()?, cars.as_slice()?);
        if words.len() != cars.len() * width {
            return Err(bad(format!("{width} numbers are needed for each car")));
        }
        // All of them, or none.
        let mut new = Vec::with_capacity(cars.len());
        for (&car, row) in cars.iter().zip(words.chunks_exact(width)) {
            let car = usize::try_from(car)
                .ok()
                .filter(|&c| c < self.states.len())
                .ok_or_else(|| PyIndexError::new_err(format!("there is no car {car}")))?;
            let shapes = usize::try_from(row[fixed + 6]).map_or(MAX_SHAPES, |n| n.min(MAX_SHAPES));
            let (own, rest) = row.split_at(fixed + 7 + 2 * shapes + 2);
            if rest.iter().any(|&w| w != 0) {
                return Err(bad(format!(
                    "car {car}: numbers behind the end of its state"
                )));
            }
            let state = self.world.from_words(own);
            new.push((car, state.map_err(|e| bad(format!("car {car}: {e}")))?));
        }
        for (car, state) in new {
            self.states[car] = state;
            self.was[car] = state.race.shown.position;
        }
        Ok(())
    }

    fn save(&self) -> NativeSaved {
        NativeSaved(
            Arc::clone(&self.world),
            self.states.clone(),
            self.was.clone(),
        )
    }

    fn restore(&mut self, saved: &NativeSaved) -> PyResult<()> {
        if !Arc::ptr_eq(&saved.0, &self.world) || saved.1.len() != self.states.len() {
            return Err(bad(
                "only the simulation it was saved from, and its copies, can take it back",
            ));
        }
        self.states.copy_from_slice(&saved.1);
        self.was.copy_from_slice(&saved.2);
        Ok(())
    }

    fn copy(&self) -> Self {
        Self {
            world: Arc::clone(&self.world),
            states: self.states.clone(),
            was: self.was.clone(),
            results: self.results.clone(),
            start: self.start,
            threads: Arc::clone(&self.threads),
        }
    }

    fn reset(&mut self, which: PyReadonlyArray1<'_, bool>) -> PyResult<()> {
        let which = which.as_slice()?;
        if which.len() != self.states.len() {
            return Err(bad("a yes or no is needed for each car"));
        }
        for (i, _) in which.iter().enumerate().filter(|x| *x.1) {
            self.states[i] = self.start;
            self.was[i] = self.start.race.shown.position;
        }
        Ok(())
    }
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<NativeCars>()?;
    m.add_class::<NativeSim>()?;
    m.add_class::<NativeSaved>()?;
    m.add("OBSERVATION", OBSERVATION)?;
    m.add("LIMIT", LIMIT)?;
    m.add("SIM_VERSION", SIM_VERSION)?;
    let mut fields = FIELDS.map(|f| f.0).to_vec();
    fields.push("kmh");
    m.add("FIELDS", fields)?;
    m.add("TASK_FIELDS", TASK_FIELDS.to_vec())?;
    Ok(())
}
