//! The module `tmds_py._native`: thin, and private to the package `tmds_py`, whose Python files say what everything means.

use std::path::PathBuf;
use std::sync::Arc;

use numpy::{
    IntoPyArray, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2, PyReadonlyArray3,
    PyReadwriteArray1, PyReadwriteArray2, PyUntypedArrayMethods,
};
use pyo3::exceptions::{PyIndexError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};
use rayon::prelude::*;
use tmds_sim::ghost::{About, write_ghost_of_program};
use tmds_sim::math::to_f64;
use tmds_sim::pack::{MAX_FILE, MAX_TRIES, Pack, Row, Training, is_training_name};
use tmds_sim::{
    Buttons, CAR_WORDS, CARS_A_THREAD, Drive, Events, MAX_SHAPES, PutBack, RACE_WORDS, SIM_VERSION,
    State, Stop, World, Worlds, step_batch,
};

use crate::cars::{Cars, Ended, Moment, Out, Which, fingerprint, pool, spread};
use crate::course::{Course, track_name};
use crate::episode::{next, shown_before};
use crate::keep::{FEWEST, Keeper};
use crate::kit::{
    Asked, CATALOGUE, ENDS, End, Group, KIT_VERSION, Kit, LIMIT, OWN_ENDS, Picked, UPDATES_PER_S,
};
use crate::observe::{FIELDS, Field, Kind, Seen, TASK_FIELDS_FROM};
use crate::setup::{Setup, Start};

fn bad(e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(e.to_string())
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
    fields: &[(&str, Field, Kind)],
    cars: usize,
    seen: impl Fn(usize) -> Seen<'a>,
) -> PyResult<Py<PyAny>> {
    let (_, field, kind) = *fields
        .iter()
        .find(|f| f.0 == name)
        .ok_or_else(|| bad(format!("there is no field {name:?}")))?;
    let width = kind.width();
    match kind {
        Kind::Floats(_) => table(py, cars, width, |i, row| {
            for (to, bits) in row.iter_mut().zip(field.read(seen(i))) {
                *to = f32::from_bits(bits);
            }
        }),
        Kind::Whole => table(py, cars, width, |i, row| {
            row[0] = field.read(seen(i))[0] as i32;
        }),
        Kind::Truth(_) => table(py, cars, width, |i, row| {
            for (to, bits) in row.iter_mut().zip(field.read(seen(i))) {
                *to = bits != 0;
            }
        }),
    }
}

/// A part's name, and its settings in the order of the catalogue.
pub type Part = (String, Vec<f64>);

pub fn picked(parts: Vec<Part>) -> Vec<Picked> {
    parts
        .into_iter()
        .map(|(name, settings)| Picked { name, settings })
        .collect()
}

/// [`Cars`].
#[pyclass(module = "tmds_py._native")]
struct NativeCars(Cars);

/// Some cars as they were.
#[pyclass(module = "tmds_py._native", frozen)]
struct NativeMoments(Vec<Moment>);

#[pymethods]
impl NativeCars {
    #[new]
    #[pyo3(signature = (*, track, rom, run, cars, actions, steps, vary_s, look_ahead_s, distances, keep_s, sees, critic, pays, ends, threads))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        py: Python<'_>,
        track: String,
        rom: Option<PathBuf>,
        run: Option<(Vec<u8>, f64, f64)>,
        cars: usize,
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
        threads: usize,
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
        py.detach(|| Cars::new(Setup::new(&track, rom, &asked, &start)?, cars, threads))
            .map(Self)
            .map_err(bad)
    }

    /// What an agent sees, or the critic: each part's name, where its numbers begin, and its shape.
    fn parts(&self, critic: bool) -> Vec<(String, u32, Vec<u32>)> {
        let kit = &self.0.setup.kit;
        Kit::parts(if critic { &kit.critic } else { &kit.sees })
    }

    fn seed(&mut self, seed: u64) {
        self.0.seed(seed);
    }

    #[allow(clippy::too_many_arguments)]
    fn decide(
        &mut self,
        py: Python<'_>,
        actions: PyReadonlyArray1<'_, i64>,
        begin: PyReadonlyArray1<'_, bool>,
        mut seen: PyReadwriteArray2<'_, f32>,
        mut critic: PyReadwriteArray2<'_, f32>,
        mut paid: PyReadwriteArray2<'_, f32>,
        mut ends: PyReadwriteArray1<'_, u8>,
    ) -> PyResult<()> {
        let kit = &self.0.setup.kit;
        let (n, kinds) = (self.0.list.len(), kit.actions.len() as i64);
        let (actions, begin) = (actions.as_slice()?, begin.as_slice()?);
        let out = Out {
            seen: seen.as_slice_mut()?,
            critic: critic.as_slice_mut()?,
            paid: paid.as_slice_mut()?,
            ends: ends.as_slice_mut()?,
        };
        let wanted = [
            n,
            n,
            n * Kit::width(&kit.sees),
            n * Kit::width(&kit.critic),
            n * kit.pays.len(),
            n,
        ];
        let got = [
            actions.len(),
            begin.len(),
            out.seen.len(),
            out.critic.len(),
            out.paid.len(),
            out.ends.len(),
        ];
        if got != wanted {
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
        py.detach(|| self.0.decide(actions, begin, out))
            .map_err(bad)
    }

    fn reset(
        &mut self,
        py: Python<'_>,
        which: PyReadonlyArray1<'_, bool>,
        mut seen: PyReadwriteArray2<'_, f32>,
        mut critic: PyReadwriteArray2<'_, f32>,
    ) -> PyResult<()> {
        let kit = &self.0.setup.kit;
        let n = self.0.list.len();
        let (which, seen, critic) = (
            which.as_slice()?,
            seen.as_slice_mut()?,
            critic.as_slice_mut()?,
        );
        if [which.len(), seen.len(), critic.len()]
            != [n, n * Kit::width(&kit.sees), n * Kit::width(&kit.critic)]
        {
            return Err(bad(format!(
                "one of everything is needed for each of {n} cars"
            )));
        }
        py.detach(|| self.0.reset(which, seen, critic)).map_err(bad)
    }

    fn get(&self, py: Python<'_>, name: &str) -> PyResult<Py<PyAny>> {
        let given = self.0.setup.given().map_err(bad)?;
        let list = &self.0.list;
        read(py, name, &FIELDS, list.len(), |i| {
            Seen::car(given, &list[i])
        })
    }

    /// Metres to each car's next goal from other places: `(cars, places, 3)` gives `(cars, places)`, infinite where nobody knows. For
    /// drivers in tests that go by the distances.
    fn to_goal_from<'py>(
        &self,
        py: Python<'py>,
        places: PyReadonlyArray3<'_, f32>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let given = self.0.setup.given().map_err(bad)?;
        let (cars, each) = (places.shape()[0], places.shape()[1]);
        if cars != self.0.list.len() || places.shape()[2] != 3 {
            return Err(bad("places are (cars, any number, 3)"));
        }
        let places = places.as_slice()?;
        let mut out = vec![f32::INFINITY; cars * each];
        for (i, out) in out.iter_mut().enumerate() {
            let (goal, _) = next(given.world, given.way, &self.0.list[i / each].state);
            let place = [0, 1, 2].map(|c| places[i * 3 + c]);
            *out = given.way.to(goal, place).unwrap_or(f32::INFINITY);
        }
        Ok(out.into_pyarray(py).reshape([cars, each])?.into_any())
    }

    /// Hands the tries that have ended to a pack: these cars, whether each is still in that try, and what is told of it.
    #[allow(clippy::too_many_arguments)]
    fn keep(
        &self,
        py: Python<'_>,
        pack: &mut NativeKeeper,
        cars: Vec<usize>,
        current: Vec<bool>,
        decisions: u64,
        points: Vec<f32>,
        to_finish_m: Vec<f32>,
        ends: Vec<u8>,
    ) -> PyResult<()> {
        let n = cars.len();
        if [current.len(), points.len(), to_finish_m.len(), ends.len()] != [n; 4] {
            return Err(bad("one of everything is needed for each try"));
        }
        let one = |i: usize| Ended {
            car: cars[i],
            which: if current[i] {
                Which::Current
            } else {
                Which::Ended
            },
            decisions,
            points: points[i],
            to_finish_m: to_finish_m[i],
            end: ends[i],
        };
        let ended: Vec<Ended> = (0..n).map(one).collect();
        py.detach(|| self.0.keep(&mut pack.0, &ended)).map_err(bad)
    }

    /// A number for all that is in each car, for the comparison with other backends.
    fn fingerprints(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let all: Vec<u64> = py.detach(|| self.0.list.par_iter().map(fingerprint).collect());
        Ok(all.into_pyarray(py).into_any().unbind())
    }

    /// The same as a text.
    fn text(&self, car: usize) -> String {
        format!("{:#?}", self.0.list[car])
    }

    fn moments(&self, cars: Vec<usize>) -> PyResult<NativeMoments> {
        let all = cars.into_iter().map(|i| self.0.moment(i));
        Ok(NativeMoments(all.collect::<Result<_, _>>().map_err(bad)?))
    }

    /// The chances of so many cars whose tries begin differently, and how many really do.
    fn openings(&self, py: Python<'_>, seed: u64, tries: usize) -> PyResult<(Vec<u64>, usize)> {
        py.detach(|| self.0.setup.openings(seed, tries))
            .map_err(bad)
    }

    /// The chance of each car, from `openings`.
    fn set_chances(&mut self, chances: Vec<u64>) -> PyResult<()> {
        if chances.len() != self.0.list.len() {
            return Err(bad("a chance is needed for each car"));
        }
        for (car, chance) in self.0.list.iter_mut().zip(chances) {
            car.random = chance;
        }
        Ok(())
    }

    /// Another chance for these cars.
    fn stir(&mut self, cars: Vec<usize>) -> PyResult<()> {
        for i in cars {
            let car = self.0.list.get_mut(i);
            car.ok_or_else(|| bad(format!("there is no car {i}")))?
                .stir(i);
        }
        Ok(())
    }

    /// `moments[rows[k]]` into car `cars[k]`; without `rows` all of them in their order.
    fn put(
        &mut self,
        moments: &NativeMoments,
        rows: Option<Vec<usize>>,
        cars: Vec<usize>,
    ) -> PyResult<()> {
        let rows = rows.unwrap_or_else(|| (0..moments.0.len()).collect());
        if rows.len() != cars.len() {
            return Err(bad("a moment is needed for each car"));
        }
        if let Some(r) = rows.iter().find(|r| **r >= moments.0.len()) {
            return Err(bad(format!("there is no moment {r}")));
        }
        if let Some(c) = cars.iter().find(|c| **c >= self.0.list.len()) {
            return Err(bad(format!("there is no car {c}")));
        }
        for (r, c) in rows.into_iter().zip(cars) {
            self.0.put(c, &moments.0[r]).map_err(bad)?;
        }
        Ok(())
    }

    #[pyo3(signature = (car, *, which, name, skin, date_utc))]
    fn ghost<'py>(
        &self,
        py: Python<'py>,
        car: usize,
        which: &str,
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
        let which = Which::parse(which).map_err(bad)?;
        let file = py.detach(|| self.0.ghost(car, which, &about));
        Ok(PyBytes::new(py, &file.map_err(bad)?))
    }
}

/// [`Keeper`].
#[pyclass(module = "tmds_py._native")]
struct NativeKeeper(Keeper);

#[pymethods]
impl NativeKeeper {
    /// A new pack for these cars, or, with `file`, one that goes on.
    #[new]
    #[pyo3(signature = (cars, *, most, most_bytes, number, name, driver, date_utc, file))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        cars: &NativeCars,
        most: usize,
        most_bytes: usize,
        number: u64,
        name: Option<String>,
        driver: Option<String>,
        date_utc: Option<u32>,
        file: Option<&[u8]>,
    ) -> PyResult<Self> {
        let about = About {
            driver,
            date_utc,
            ..About::default()
        };
        let common = cars.0.common(about, Training { number, name });
        let common = common.map_err(bad)?;
        let Some(file) = file else {
            return Keeper::new(common, most, most_bytes).map(Self).map_err(bad);
        };
        let pack = Pack::read(file).map_err(bad)?;
        let there = pack.common();
        let is_of_these = there.fits(&cars.0.setup.course.world).is_ok()
            && there.sim_version == SIM_VERSION
            && there.beginning == common.beginning;
        if !is_of_these {
            return Err(bad(
                "this pack is of another track, another start or another version of the simulation: it can't go on here",
            ));
        }
        Ok(Self(Keeper::go_on(&pack, most, most_bytes)))
    }

    /// How many are kept, and of how many.
    fn count(&self) -> (usize, u32) {
        self.0.count()
    }

    fn file<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let file = py.detach(|| self.0.file()).map_err(bad)?;
        Ok(PyBytes::new(py, &file))
    }
}

/// A pack that was read.
#[pyclass(module = "tmds_py._native", frozen)]
struct NativePack(Pack);

#[pymethods]
impl NativePack {
    #[new]
    fn new(py: Python<'_>, file: &[u8]) -> PyResult<Self> {
        py.detach(|| Pack::read(file)).map(Self).map_err(bad)
    }

    /// The track's name, if the file has one, its fingerprint, the training's number and name, and who drove.
    fn about(&self) -> (Option<String>, String, u64, Option<String>, Option<String>) {
        let c = self.0.common();
        let hex = c.track.fingerprint.iter().map(|b| format!("{b:02x}"));
        (
            c.track.name.clone(),
            hex.collect(),
            c.training.number,
            c.training.name.clone(),
            c.about.driver.clone(),
        )
    }

    /// The numbers of all tries, by their names.
    fn rows<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let rows = self.0.rows();
        let out = PyDict::new(py);
        macro_rules! column {
            ($name:literal, $of:expr) => {
                let all: Vec<_> = rows.iter().map($of).collect();
                out.set_item($name, all.into_pyarray(py))?;
            };
        }
        column!("number", |r: &Row| r.number);
        column!("decisions", |r: &Row| r.decisions);
        column!("finish_time_s", |r: &Row| r
            .finish_time
            .map_or(f32::NAN, |t| to_f64(t) as f32));
        column!("to_finish_m", |r: &Row| r.to_finish_m.unwrap_or(f32::NAN));
        column!("points", |r: &Row| r.points);
        column!("end", |r: &Row| r.end);
        column!("respawns", |r: &Row| r.respawns);
        column!("updates", |r: &Row| r.updates);
        Ok(out)
    }

    /// Drives a try again: its ghost, or an error if it does not come out the same.
    fn ghost<'py>(
        &self,
        py: Python<'py>,
        i: usize,
        track: &str,
        rom: Option<PathBuf>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        if i >= self.0.rows().len() {
            return Err(PyIndexError::new_err(format!("there is no try {i}")));
        }
        let file = py.detach(|| -> Result<Vec<u8>, String> {
            let course = Course::load(track, rom.as_deref())?;
            let drive = self.driven(i, &course.world)?;
            let about = About {
                driver: self.0.common().about.driver.clone(),
                ..About::default()
            };
            write_ghost_of_program(&drive, &about).map_err(|e| e.to_string())
        });
        Ok(PyBytes::new(py, &file.map_err(bad)?))
    }

    /// How many tries come out the same when they are driven again.
    fn check(&self, py: Python<'_>, track: &str, rom: Option<PathBuf>) -> PyResult<usize> {
        py.detach(|| -> Result<usize, String> {
            let course = Course::load(track, rom.as_deref())?;
            let all = (0..self.0.rows().len()).into_par_iter();
            Ok(all
                .filter(|i| self.driven(*i, &course.world).is_ok())
                .count())
        })
        .map_err(bad)
    }
}

impl NativePack {
    fn driven(&self, i: usize, world: &World) -> Result<Drive, String> {
        if self.0.common().fits(world).is_err() {
            return Err("this pack was driven on another track".into());
        }
        let drive = self.0.drive(i, world.clone());
        let mut drive = drive.map_err(|e| e.to_string())?;
        drive.advance(usize::MAX);
        match self.0.is_same(i, &drive) {
            true => Ok(drive),
            false => Err("this try does not come out the same when it is driven again".into()),
        }
    }
}

/// Of a track: its name, its fingerprint, the medals' seconds, how the way to the finish was found, and what is doubtful about it.
#[pyfunction]
fn track_report<'py>(
    py: Python<'py>,
    track: &str,
    rom: Option<PathBuf>,
    distances: u32,
) -> PyResult<Bound<'py, PyDict>> {
    let course = py
        .detach(|| Course::load(track, rom.as_deref()))
        .map_err(bad)?;
    let way = py.detach(|| course.way(distances)).map_err(bad)?;
    let out = PyDict::new(py);
    out.set_item("name", &course.name)?;
    let fingerprint = course.fingerprint().unwrap_or_default();
    let hex: String = fingerprint.iter().map(|b| format!("{b:02x}")).collect();
    out.set_item("fingerprint", hex)?;
    out.set_item("medals_s", course.medals_s.map(|m| m.to_vec()))?;
    out.set_item("laps", course.world.laps())?;
    out.set_item("test_limit_s", course.test_limit_s())?;
    out.set_item("distances", distances)?;
    out.set_item("lap_m", way.report.metres)?;
    out.set_item("flights", way.report.flights)?;
    out.set_item("flown_m", way.report.flown_m)?;
    out.set_item("checkpoint_order", way.report.order.clone())?;
    out.set_item("doubts", course.doubts(distances).map_err(bad)?)?;
    Ok(out)
}

/// Whether the rule keeps this track back for tests, with this share.
#[pyfunction]
fn is_kept_back(track: &str, rom: Option<PathBuf>, share: f64) -> PyResult<bool> {
    Ok(Course::load(track, rom.as_deref())
        .map_err(bad)?
        .is_kept_back(share))
}

/// Whether a training can be called so.
#[pyfunction]
fn is_name_of_training(name: &str) -> bool {
    is_training_name(name)
}

#[pyfunction(name = "track_name")]
fn track_name_of(name: &str) -> String {
    track_name(name)
}

/// Name, value, what it is.
type SettingRow = (&'static str, f64, &'static str);

/// All parts: "sees", "pays" or "ends", name, what it is, what of it no player could know, settings.
#[pyfunction]
fn catalogue() -> Vec<(
    &'static str,
    &'static str,
    String,
    &'static str,
    Vec<SettingRow>,
)> {
    CATALOGUE
        .iter()
        .map(|e| {
            let group = match e.group {
                Group::Sees => "sees",
                Group::Pays => "pays",
                Group::Ends => "ends",
            };
            let what = e.what.split_whitespace().collect::<Vec<_>>().join(" ");
            (group, e.name, what, e.hidden, e.settings.to_vec())
        })
        .collect()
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
        let world = Course::load(track, rom.as_deref())
            .map_err(bad)?
            .world
            .clone();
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
        read(
            py,
            name,
            &FIELDS[..TASK_FIELDS_FROM],
            self.states.len(),
            |i| Seen {
                state: &self.states[i],
                was: self.was[i],
                task: None,
            },
        )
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
    m.add_class::<NativeMoments>()?;
    m.add_class::<NativeKeeper>()?;
    m.add_class::<NativePack>()?;
    m.add_class::<NativeSim>()?;
    m.add_class::<NativeSaved>()?;
    m.add_function(wrap_pyfunction!(track_report, m)?)?;
    m.add_function(wrap_pyfunction!(is_kept_back, m)?)?;
    m.add_function(wrap_pyfunction!(track_name_of, m)?)?;
    m.add_function(wrap_pyfunction!(catalogue, m)?)?;
    m.add_function(wrap_pyfunction!(is_name_of_training, m)?)?;
    m.add("PACK_BYTES", MAX_FILE)?;
    m.add("PACK_TRIES", MAX_TRIES)?;
    m.add("PACK_FEWEST", FEWEST)?;
    m.add("LIMIT", LIMIT)?;
    m.add("KIT_VERSION", KIT_VERSION)?;
    m.add("SIM_VERSION", SIM_VERSION)?;
    m.add("UPDATES_PER_S", UPDATES_PER_S)?;
    m.add("ENDS", ENDS.to_vec())?;
    m.add("OWN_ENDS", OWN_ENDS)?;
    m.add("DISTANCES", crate::way::VERSIONS.to_vec())?;
    m.add("SOURCE", crate::SOURCE)?;
    let those = |f: fn(End) -> bool| -> Vec<u8> {
        End::ALL
            .into_iter()
            .filter(|e| f(*e))
            .map(|e| e as u8)
            .collect()
    };
    m.add(
        "ENDED",
        those(End::is_ended)
            .into_iter()
            .map(u32::from)
            .collect::<Vec<_>>(),
    )?;
    m.add(
        "CUT",
        those(End::is_cut)
            .into_iter()
            .map(u32::from)
            .collect::<Vec<_>>(),
    )?;
    let names = FIELDS.map(|f| f.0);
    m.add("FIELDS", names[..TASK_FIELDS_FROM].to_vec())?;
    m.add("TASK_FIELDS", names[TASK_FIELDS_FROM..].to_vec())?;
    Ok(())
}
