//! Drives cars on the CPU and the GPU in lock-step with the same buttons and compares the whole state of every car after every step.
//! What was found, and how to build: `docs/studio/gpu-experiment.md`.

mod game;
mod image;
mod kernels;
mod placed;
mod same;
mod tally;

use std::process::ExitCode;
use std::sync::Arc;

use cpu_sim::{Buttons, CarState, FirstHits, Ray, RayKind, State, Stop, cast_rays, step, step_car};
use cuda_core::{CudaContext, CudaStream, DeviceBuffer, DeviceCopy, LaunchConfig, sys};
use game::{Course, Courses, Driver, Rng, Tables, make_absurd, near_of, neighbours, random_car};
use kernels::kernels as gpu_kernels;
use kernels::{ANSWERS, Moment, Plain, Track, arithmetic_cpu, arithmetic_gpu};
use same::{check_layout, differences, same, twin};
use tally::{OVER, SIXTH, Tally};
use tmds_sim_gpu as twin_sim;

#[global_allocator]
static MEMORY: image::Placing = image::Placing;

/// Threads for the CPU's side. Others use this computer too.
const THREADS: usize = 8;
/// Room for a track while it is made; the largest takes less than 1 MB.
const MOST: usize = 16 << 20;

const USAGE: &str = "gpu-sim <command> [options]
  arithmetic            the simulation's arithmetic on edge and random numbers, and the sine table
  rays                  bundles of rays among the pieces of every track
  single                one step of the car from made-up states
  drives                whole drives from the countdown on
  moments               drives from made-up moments of races
  cases                 the six drives recorded from the real game (tools/emulator-trace/cases)
  spoil                 changes single numbers in the GPU's memory: each must be found
  all                   all of these
options: --rom <file> (or TMDS_ROM), --tables races|others|testdrives, --only <track>, --rounds <n>, --steps <n>,
  --cars <n per track>, --seed <n>";

struct Options {
    rom: String,
    tables: Tables,
    only: Option<String>,
    rounds: usize,
    steps: usize,
    cars: usize,
    seed: u64,
}

struct Gpu {
    stream: Arc<CudaStream>,
    module: gpu_kernels::LoadedModule,
    /// Where each track is, and what lies there.
    tracks: Option<(DeviceBuffer<Track>, Vec<DeviceBuffer<u64>>)>,
}

/// One failed comparison is enough to fail; the first few are shown.
#[derive(Default)]
struct Wrong {
    count: u64,
}

impl Wrong {
    fn note(&mut self, text: impl FnOnce() -> String) {
        self.count += 1;
        if self.count <= 5 {
            println!("  DIFFERENT: {}", text());
        }
    }
}

type R<T> = Result<T, Box<dyn std::error::Error>>;

impl Gpu {
    fn open() -> R<Self> {
        let context = CudaContext::new(0)?;
        context.bind_to_thread()?;
        Ok(Self {
            stream: context.default_stream(),
            module: gpu_kernels::load(&context)?,
            tracks: None,
        })
    }

    fn give_tracks(&mut self, courses: &Courses) -> R<()> {
        let (mut at, mut blocks) = (Vec::new(), Vec::new());
        for w in &courses.gpu {
            // The whole track once more, for the GPU's memory.
            let copy = || twin_sim::World {
                track: Arc::new((*w.track).clone()),
                car: Arc::new((*w.car).clone()),
                rules: w.rules,
            };
            let mut block = None;
            let words = image::image(MOST, copy, |bytes| -> R<u64> {
                let new = self.buffer(&vec![0u64; bytes / 8])?;
                Ok(block.insert(new).cu_deviceptr())
            })?;
            let block = block.expect("the block was made");
            // SAFETY: the block is as large as the words, and no kernel runs.
            let r = unsafe {
                self.stream.synchronize()?;
                sys::cuMemcpyHtoD_v2(block.cu_deviceptr(), words.as_ptr().cast(), words.len() * 8)
            };
            assert_eq!(r, 0, "cannot copy a track to the GPU");
            at.push(Track(block.cu_deviceptr() as *const _));
            blocks.push(block);
        }
        let bytes: usize = blocks.iter().map(|b| b.len() * 8).sum();
        println!("{} tracks in {} MB", at.len(), bytes >> 20);
        self.tracks = Some((self.buffer(&at)?, blocks));
        Ok(())
    }

    fn buffer<T: DeviceCopy>(&self, data: &[T]) -> R<DeviceBuffer<T>> {
        Ok(DeviceBuffer::from_host(&self.stream, data)?)
    }

    fn read<T: DeviceCopy>(&self, buffer: &DeviceBuffer<T>) -> R<Vec<T>> {
        Ok(buffer.to_host_vec(&self.stream)?)
    }

    fn tracks(&self) -> &DeviceBuffer<Track> {
        &self.tracks.as_ref().expect("tracks are loaded").0
    }

    /// The states of cars put on their start pieces, made by the GPU.
    fn start(
        &self,
        track_of: &[u32],
        buttons: &[u16],
        like: &State,
    ) -> R<Vec<Plain<twin_sim::State>>> {
        let n = track_of.len();
        let (tracks, held) = (self.buffer(track_of)?, self.buffer(buttons)?);
        // The kernel writes every one; a state is needed only because there is no state of zeros.
        let mut states = self.buffer(&vec![Plain(twin(like)); n])?;
        // SAFETY: one thread per car, and the buffers have one entry per car.
        unsafe {
            self.module.start(
                &self.stream,
                LaunchConfig::for_num_elems(n as u32),
                self.tracks(),
                &tracks,
                &held,
                &mut states,
            )?
        };
        self.read(&states)
    }
}

/// `f` for each item, on some threads, with a tally for each.
fn each<T: Send>(items: &mut [T], f: impl Fn(usize, &mut T, &mut Tally) + Sync) -> Tally {
    let part = items.len().div_ceil(THREADS).max(1);
    let mut all = Tally::default();
    std::thread::scope(|s| {
        let running: Vec<_> = items
            .chunks_mut(part)
            .enumerate()
            .map(|(k, items)| {
                let f = &f;
                s.spawn(move || {
                    let mut tally = Tally::default();
                    for (i, item) in items.iter_mut().enumerate() {
                        f(k * part + i, item, &mut tally);
                    }
                    tally
                })
            })
            .collect();
        for r in running {
            all.add(&r.join().unwrap());
        }
    });
    all
}

// ---- arithmetic ----

fn arithmetic(gpu: &Gpu, o: &Options, wrong: &mut Wrong) -> R<()> {
    const BATCH: usize = 200_000;
    let mut rng = Rng::new(o.seed);
    let mut sets = 0;
    for _ in 0..o.rounds.div_ceil(2) {
        let numbers: Vec<[i32; 8]> = (0..BATCH)
            .map(|i| {
                let mut n: [i32; 8] = std::array::from_fn(|_| rng.any());
                match i % 16 {
                    0 => n[..3].fill(0),
                    1 => n[3..6].fill(0),
                    // As in a drive: directions, positions and small numbers.
                    2..8 => n = std::array::from_fn(|k| rng.range(-0x1000, 0x1000) << (k / 3)),
                    _ => {}
                }
                n
            })
            .collect();
        let input = gpu.buffer(&numbers)?;
        let mut out = gpu.buffer(&vec![Plain([0i64; ANSWERS]); BATCH])?;
        // SAFETY: one thread per set, and both buffers have one entry per set.
        unsafe {
            gpu.module.arithmetic(
                &gpu.stream,
                LaunchConfig::for_num_elems(BATCH as u32),
                &input,
                &mut out,
            )?
        };
        for (n, got) in numbers.iter().zip(gpu.read(&out)?) {
            let want = arithmetic_cpu(n);
            if want != got.0 {
                let at = (0..ANSWERS).find(|&i| want[i] != got.0[i]).unwrap();
                wrong.note(|| {
                    format!(
                        "arithmetic of {n:?}: answer {at} is {} on the CPU, {} on the GPU",
                        want[at], got.0[at]
                    )
                });
            } else {
                // Also the same as the second copy of the source on the CPU.
                assert_eq!(want, arithmetic_gpu(n));
            }
            sets += 1;
        }
    }
    println!("arithmetic: {sets} sets of 8 numbers, 78 answers each");
    Ok(())
}

// ---- rays and single steps ----

const MOMENTS: usize = 60_000;

fn moment(course: &Course, track: usize, rng: &mut Rng) -> (cpu_sim::NearPieces, u8, u32) {
    let pieces = neighbours(&course.world.track, rng);
    let near = near_of(&course.world.track, &pieces);
    (near, rng.pick(&pieces), track as u32)
}

fn random_rays(car: &CarState, count: usize, rng: &mut Rng) -> [Ray; 10] {
    std::array::from_fn(|i| {
        if i >= count {
            return Ray {
                kind: RayKind::Roof,
                start: [0; 3],
                direction: [0; 3],
                length: 0,
            };
        }
        let away = rng.vector(0x4000);
        Ray {
            kind: RayKind::Wheel(i as u8),
            start: cpu_sim::math::add(car.body.position, away),
            direction: if rng.chance(2) {
                car.body.up.map(i32::wrapping_neg)
            } else {
                cpu_sim::math::unit(rng.vector(0x1000))
            },
            length: rng.pick(&[0x1000, 0x2000, 0x2B32, 0x800, 0x8000]),
        }
    })
}

/// A ray that starts on a corner of a triangle near the car and sees the triangle all but from its edge: its `facing` is 15, 16 or 17,
/// and 16 is the last that does not count. Random rays never get there. Only for triangles whose numbers allow it.
fn edge_ray(course: &Course, near: &cpu_sim::NearPieces, rng: &mut Rng) -> Option<Ray> {
    let shape = rng.pick(near.shapes());
    let triangles = &course.world.track.bodies[usize::from(shape.placed_as)].triangles;
    let t = &triangles[rng.below(triangles.len() as u64) as usize];
    let i = rng.below(3) as usize;
    let (a, b) = (i64::from(t.cross[i]), i64::from(t.cross[(i + 1) % 3]));
    // Euclid: x a + y b = the greatest common divisor.
    let (mut old, mut new) = ((a, 1, 0), (b, 0, 1));
    while new.0 != 0 {
        let q = old.0 / new.0;
        (old, new) = (
            new,
            (old.0 - q * new.0, old.1 - q * new.1, old.2 - q * new.2),
        );
    }
    let facing = 15 + rng.below(3) as i64;
    if old.0 == 0 || facing % old.0 != 0 {
        return None;
    }
    let times = -facing / old.0;
    let mut direction = [0; 3];
    direction[i] = i32::try_from(old.1 * times).ok()?;
    direction[(i + 1) % 3] = i32::try_from(old.2 * times).ok()?;
    Some(Ray {
        kind: RayKind::Wheel(0),
        start: t.corner,
        direction,
        length: rng.pick(&[0, 1, 0x1000]),
    })
}

fn rays(gpu: &Gpu, courses: &Courses, o: &Options, wrong: &mut Wrong) -> R<()> {
    let mut rng = Rng::new(o.seed + 1);
    let (mut bundles, mut sent, mut hits, mut edges) = (0, 0, 0, 0);
    for _ in 0..o.rounds {
        let mut moments = Vec::with_capacity(MOMENTS);
        let mut cpu = Vec::with_capacity(MOMENTS);
        for i in 0..MOMENTS {
            let track = i % courses.list.len();
            let course = &courses.list[track];
            let (near, piece, track) = moment(course, track, &mut rng);
            let car = random_car(&course.world, piece, &mut rng);
            let count = 1 + rng.below(10) as usize;
            let mut rays = random_rays(&car, count, &mut rng);
            if let Some(ray) = edge_ray(course, &near, &mut rng) {
                rays[0] = ray;
                edges += 1;
            }
            sent += count;
            moments.push(Plain(Moment {
                track,
                near: twin(&near),
                buttons: twin_sim::Buttons::NONE,
                count: count as u32,
                rays: twin(&rays),
            }));
            cpu.push((near, rays, count));
        }
        check_layout::<_, twin_sim::NearPieces>(&cpu[0].0);
        check_layout::<_, [twin_sim::Ray; 10]>(&cpu[0].1);
        let input = gpu.buffer(&moments)?;
        let none: twin_sim::FirstHits = [None; 10];
        let mut out = gpu.buffer(&vec![Plain(none); MOMENTS])?;
        // SAFETY: one thread per bundle, and the buffers have one entry per bundle.
        unsafe {
            gpu.module.rays(
                &gpu.stream,
                LaunchConfig::for_num_elems(MOMENTS as u32),
                gpu.tracks(),
                &input,
                &mut out,
            )?
        };
        let read = gpu.read(&out)?;
        for (i, (got, (near, rays, count))) in read.iter().zip(&cpu).enumerate() {
            let course = &courses.list[moments[i].0.track as usize];
            let want: FirstHits = cast_rays(&course.world.track, near, &rays[..*count], &mut ())
                .expect("not more rays than there can be");
            hits += want.iter().flatten().count();
            check_every(i, || check_layout::<_, twin_sim::FirstHits>(&want));
            if !same(&want, &got.0) {
                wrong.note(|| {
                    format!(
                        "{}: bundle {i}: {}",
                        course.name,
                        differences(&want, &got.0)
                    )
                });
            }
            bundles += 1;
        }
    }
    println!(
        "rays: {bundles} bundles with {sent} rays ({edges} at the limit of facing) on {} tracks, {hits} first hits",
        courses.list.len()
    );
    Ok(())
}

fn check_every(i: usize, f: impl FnOnce()) {
    if i % 97 == 0 {
        f();
    }
}

/// Three steps from each made-up state; one car in eight has absurd numbers in it.
fn single(gpu: &Gpu, courses: &Courses, o: &Options, wrong: &mut Wrong) -> R<()> {
    let mut rng = Rng::new(o.seed + 2);
    let mut tally = Tally::default();
    let mut steps = 0u64;
    for _ in 0..o.rounds {
        let mut moments = Vec::with_capacity(MOMENTS);
        let mut cars: Vec<(cpu_sim::NearPieces, CarState)> = Vec::with_capacity(MOMENTS);
        for i in 0..MOMENTS {
            let track = i % courses.list.len();
            let course = &courses.list[track];
            let (near, piece, track) = moment(course, track, &mut rng);
            let mut car = random_car(&course.world, piece, &mut rng);
            if rng.chance(8) {
                make_absurd(&mut car, &mut rng);
            }
            let b = Buttons((rng.next() as u16) & 0xC3)
                | rng.pick(&[Buttons::NONE, Buttons::LEFT, Buttons::RIGHT]);
            moments.push(Plain(Moment {
                track,
                near: twin(&near),
                buttons: twin(&b),
                count: 0,
                rays: twin(&random_rays(&car, 0, &mut rng)),
            }));
            cars.push((near, car));
        }
        let input = gpu.buffer(&moments)?;
        let first: Vec<Plain<twin_sim::CarState>> =
            cars.iter().map(|c| Plain(twin(&c.1))).collect();
        let mut on_gpu = gpu.buffer(&first)?;
        for k in 0..3 {
            // SAFETY: one thread per car, and the buffers have one entry per car.
            unsafe {
                gpu.module.single_steps(
                    &gpu.stream,
                    LaunchConfig::for_num_elems(MOMENTS as u32),
                    gpu.tracks(),
                    &input,
                    &mut on_gpu,
                )?
            };
            let list = &courses.list;
            tally.add(&each(&mut cars, |i, (near, car), tally| {
                let m = &moments[i].0;
                let world = &list[m.track as usize].world;
                let buttons = twin(&m.buttons);
                step_car(&world.car, &world.track, near, car, buttons, tally);
            }));
            for (i, (got, (_, want))) in gpu.read(&on_gpu)?.iter().zip(&cars).enumerate() {
                check_every(i, || check_layout::<_, twin_sim::CarState>(want));
                if !same(want, &got.0) {
                    wrong.note(|| {
                        format!(
                            "{}: car {i}, step {k} from a made-up state: {}",
                            courses.list[moments[i].0.track as usize].name,
                            differences(want, &got.0)
                        )
                    });
                }
                steps += 1;
            }
        }
    }
    println!(
        "single steps: {steps} from {} made-up states on {} tracks",
        o.rounds * MOMENTS,
        courses.list.len()
    );
    tally.print();
    Ok(())
}

// ---- drives ----

struct Car {
    track: usize,
    state: State,
    driver: Driver,
    buttons: Buttons,
    /// Compared this many times after it stopped.
    stopped: u32,
}

/// Changes one bit of a car's state in the GPU's memory before a step.
struct Spoil {
    step: usize,
    car: usize,
    offset: usize,
}

struct Outcome {
    /// Whether a spoiled state makes a difference: the same change in a copy of the CPU's state, stepped beside it.
    spoil_matters: bool,
    steps: u64,
    drives: usize,
    tally: Tally,
    cars: Vec<Car>,
}

fn drive(
    gpu: &Gpu,
    courses: &Courses,
    drivers: Vec<(usize, Driver)>,
    from: Option<Vec<State>>,
    steps: usize,
    spoil: Option<Spoil>,
    wrong: &mut Wrong,
) -> R<Outcome> {
    let track_of: Vec<u32> = drivers.iter().map(|d| d.0 as u32).collect();
    // The start on both sides. The buttons held then only matter for a start in the air.
    let held = |i: usize| Buttons([0, 1, 0x21, 0x12][i % 4]);
    let mut cars: Vec<Car> = drivers
        .into_iter()
        .enumerate()
        .map(|(i, (track, driver))| Car {
            track,
            state: courses.list[track].world.start(held(i)),
            driver,
            buttons: Buttons::NONE,
            stopped: 0,
        })
        .collect();
    let buttons: Vec<u16> = (0..cars.len()).map(|i| held(i).0).collect();
    let started = match from {
        None => gpu.start(&track_of, &buttons, &cars[0].state)?,
        Some(from) => {
            for (car, from) in cars.iter_mut().zip(from) {
                car.state = from;
            }
            cars.iter().map(|c| Plain(twin(&c.state))).collect()
        }
    };
    let compare = |car: &Car, i: usize, at: &str, got: &twin_sim::State, wrong: &mut Wrong| {
        if !same(&car.state, got) {
            wrong.note(|| {
                let d = differences(&car.state, got);
                format!("{}: car {i}, {at}: {d}", courses.list[car.track].name)
            });
        }
    };
    for (i, (car, got)) in cars.iter().zip(&started).enumerate() {
        check_layout::<_, twin_sim::State>(&car.state);
        compare(car, i, "start", &got.0, wrong);
    }
    let mut tally = Tally::default();
    let mut spoiled: Option<(usize, State)> = None;
    let mut spoil_matters = false;
    let (mut compared, mut drives) = (0, cars.len());
    let tracks = gpu.buffer(&track_of)?;
    let mut states = gpu.buffer(&started)?;
    for k in 0..steps {
        if let Some(s) = &spoil
            && s.step == k
        {
            let at = states.cu_deviceptr() + (s.car * size_of::<State>() + s.offset) as u64;
            let mut byte = 0u8;
            // SAFETY: a byte inside the buffer, while no kernel runs.
            unsafe {
                gpu.stream.synchronize()?;
                assert_eq!(sys::cuMemcpyDtoH_v2((&raw mut byte).cast(), at, 1), 0);
                byte ^= 1;
                assert_eq!(sys::cuMemcpyHtoD_v2(at, (&raw const byte).cast(), 1), 0);
                let mut copy = cars[s.car].state;
                *(&raw mut copy).cast::<u8>().add(s.offset) ^= 1;
                spoiled = Some((s.car, copy));
            }
        }
        let list = &courses.list;
        // The CPU's step comes first, because the drivers look at its cars.
        tally.add(&each(&mut cars, |_, car, tally| {
            let world = &list[car.track].world;
            car.buttons = car.driver.next(&car.state);
            let before = car.state.stopped;
            let _ = step(world, &mut car.state, car.buttons, tally);
            if before.is_none() {
                match car.state.stopped {
                    Some(Stop::SixthNearPiece { .. }) => tally.0[SIXTH] += 1,
                    Some(Stop::RaceOver) => tally.0[OVER] += 1,
                    Some(Stop::Longest) | None => {}
                }
            }
        }));
        if let Some((i, copy)) = &mut spoiled
            && !spoil_matters
        {
            let _ = step(&list[cars[*i].track].world, copy, cars[*i].buttons, &mut ());
            spoil_matters |= *copy != cars[*i].state;
        }
        let buttons: Vec<u16> = cars.iter().map(|c| c.buttons.0).collect();
        let held = gpu.buffer(&buttons)?;
        // SAFETY: one thread per car, and the buffers have one entry per car.
        unsafe {
            gpu.module.steps(
                &gpu.stream,
                LaunchConfig::for_num_elems(cars.len() as u32),
                gpu.tracks(),
                &tracks,
                &held,
                &mut states,
            )?
        };
        let got = gpu.read(&states)?;
        let mut again = Vec::new();
        for (i, car) in cars.iter_mut().enumerate() {
            compare(car, i, &format!("step {k}"), &got[i].0, wrong);
            compared += 1;
            car.stopped += u32::from(car.state.stopped.is_some());
            // A stopped car is stepped twice more, which must change nothing, and then begins a new drive.
            if car.stopped > 2 {
                again.push(i);
            }
        }
        if wrong.count > 0 {
            break;
        }
        if !again.is_empty() {
            let of: Vec<u32> = again.iter().map(|&i| track_of[i]).collect();
            let none = vec![0; of.len()];
            let new = gpu.start(&of, &none, &cars[0].state)?;
            for (&i, new) in again.iter().zip(&new) {
                let car = &mut cars[i];
                car.state = courses.list[car.track].world.start(Buttons::NONE);
                car.stopped = 0;
                car.driver.begin_anew();
                compare(car, i, "new start", &new.0, wrong);
                let at = states.cu_deviceptr() + (i * size_of::<State>()) as u64;
                // SAFETY: one state inside the buffer, while no kernel runs.
                let r = unsafe {
                    sys::cuMemcpyHtoD_v2(at, (new as *const Plain<_>).cast(), size_of::<State>())
                };
                assert_eq!(r, 0);
            }
            drives += again.len();
        }
    }
    for car in &cars {
        check_layout::<_, twin_sim::State>(&car.state);
    }
    Ok(Outcome {
        spoil_matters,
        steps: compared,
        drives,
        tally,
        cars,
    })
}

fn drives(gpu: &Gpu, courses: &Courses, o: &Options, wrong: &mut Wrong) -> R<()> {
    let drivers = (0..courses.list.len() * o.cars)
        .map(|i| {
            let track = i % courses.list.len();
            let n = i / courses.list.len();
            (
                track,
                Driver::new(&courses.list[track], n, o.seed + i as u64),
            )
        })
        .collect();
    let out = drive(gpu, courses, drivers, None, o.steps, None, wrong)?;
    println!(
        "drives: {} cars on {} tracks, {} steps each, {} drives begun, {} whole states of {} bytes compared",
        out.cars.len(),
        courses.list.len(),
        o.steps,
        out.drives,
        out.steps,
        size_of::<State>()
    );
    out.tally.print();
    Ok(())
}

/// A moment of a race that no drive has led to: a car anywhere in any state, up to five pieces near, some checkpoints passed.
fn made_up_race(course: &Course, rng: &mut Rng) -> State {
    let world = &course.world;
    let map = &*world.track;
    let mut s = world.start(Buttons::NONE);
    let pieces = neighbours(map, rng);
    s.near = near_of(map, &pieces);
    s.near.current = rng.pick(&[cpu_sim::NO_PIECE, pieces[0]]);
    s.car = random_car(world, rng.pick(&pieces), rng);
    s.buttons_before = Buttons(rng.next() as u16 & 0xDF3);
    let with_place: Vec<u8> = (0..map.pieces.len())
        .filter(|&p| map.pieces[p].respawn.is_some())
        .map(|p| p as u8)
        .collect();
    let r = &mut s.race;
    r.shown = s.car.body;
    if !rng.chance(8) {
        (r.started, r.waiting_for_start, r.counting_down) = (true, false, false);
    }
    r.clock = rng.pick(&[0, 0x44, 0x10000, 0x7FFF_FFF0]) + rng.range(0, 9);
    r.checkpoints_passed = rng.range(0, map.checkpoint_count as i32) as u32;
    r.laps_left = rng.range(1, map.laps.max(1));
    r.skip_first_crossing = rng.chance(4);
    r.respawn_piece = rng.pick(&with_place);
    r.last_checkpoint_piece = rng.pick(&with_place);
    r.respawn_count = rng.pick(&[0, 1, u32::MAX]);
    if rng.chance(20) {
        (r.finished, r.clock_runs) = (true, false);
        r.run_out = rng.range(1, 100);
    }
    let all_passed = rng.chance(3);
    for t in r.triggers_mut(map) {
        t.side = rng.range(-1, 1) as i8;
        t.inside = rng.chance(4);
        t.armed &= !all_passed && !rng.chance(3);
    }
    s
}

fn moments(gpu: &Gpu, courses: &Courses, o: &Options, wrong: &mut Wrong) -> R<()> {
    let mut rng = Rng::new(o.seed + 3);
    let (mut tally, mut steps, mut begun) = (Tally::default(), 0, 0);
    let n = courses.list.len() * 100;
    for _ in 0..o.rounds {
        let drivers = (0..n)
            .map(|i| {
                let track = i % courses.list.len();
                (
                    track,
                    Driver::new(&courses.list[track], i / 100, rng.next()),
                )
            })
            .collect();
        let from = (0..n)
            .map(|i| made_up_race(&courses.list[i % courses.list.len()], &mut rng))
            .collect();
        let out = drive(gpu, courses, drivers, Some(from), 150, None, wrong)?;
        tally.add(&out.tally);
        steps += out.steps;
        begun += n;
    }
    println!(
        "moments: {begun} made-up moments of races on {} tracks, 150 steps from each, {steps} whole states compared",
        courses.list.len()
    );
    tally.print();
    Ok(())
}

// ---- the recorded drives ----

/// A file of `tools/emulator-trace/cases`: its race, the updates before it, the pictures the game did not read after some steps, how
/// many steps the game drove, and the finish: step and time. From `crates/tmds-oracle/tests/sim_vs_emulator.rs`.
type Case = (
    &'static str,
    &'static str,
    usize,
    &'static [(usize, usize)],
    usize,
    Option<i32>,
);
const CASES: [Case; 6] = [
    ("stadium-straight", "sta/practice/0", 17, &[], 900, None),
    (
        "stadium-steer-brake-restart",
        "sta/practice/0",
        17,
        &[(632, 3), (782, 2)],
        983,
        None,
    ),
    ("stadium-loop", "sta/easy/2", 17, &[], 2400, None),
    (
        "stadium-respawn",
        "sta/easy/2",
        17,
        &[(1200, 1)],
        1602,
        None,
    ),
    ("desert-landing", "des/easy/0", 19, &[], 2600, None),
    ("rally-finish", "ral/easy/1", 19, &[], 1997, Some(117952)),
];

fn case_buttons(case: &Case) -> Vec<Buttons> {
    let path = format!(
        "{}/../../tools/emulator-trace/cases/{}.txt",
        env!("CARGO_MANIFEST_DIR"),
        case.0
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut all = Vec::new();
    let lines = text.lines().filter(|l| !l.starts_with('#'));
    for part in lines.flat_map(str::split_whitespace) {
        let (names, n) = part.split_once(':').unwrap();
        let held = names.split('+').fold(Buttons::NONE, |held, name| {
            held | match name {
                "a" => Buttons::ACCELERATE,
                "b" => Buttons::BRAKE,
                "left" => Buttons::LEFT,
                "right" => Buttons::RIGHT,
                "x" => Buttons::RESPAWN,
                "y" => Buttons::RESTART,
                "-" => Buttons::NONE,
                other => panic!("{path}: button {other:?}"),
            }
        });
        all.extend(std::iter::repeat_n(held, n.parse::<usize>().unwrap()));
    }
    let mut out = vec![Buttons::NONE; case.2];
    let mut at = 0;
    for i in 0..case.4 {
        out.push(all[at]);
        at += 1 + case
            .3
            .iter()
            .filter(|u| u.0 == i)
            .map(|u| u.1)
            .sum::<usize>();
    }
    out
}

fn cases(gpu: &mut Gpu, o: &Options, wrong: &mut Wrong) -> R<()> {
    let courses = Courses::load(&o.rom, Tables::Races, |name| {
        CASES.iter().any(|c| c.1 == name)
    });
    gpu.give_tracks(&courses)?;
    for case in &CASES {
        let track = courses.list.iter().position(|c| c.name == case.1).unwrap();
        let buttons = case_buttons(case);
        let steps = buttons.len();
        let driver = Driver::from_file(&courses.list[track], buttons);
        let out = drive(
            gpu,
            &courses,
            vec![(track, driver)],
            None,
            steps,
            None,
            wrong,
        )?;
        let race = &out.cars[0].state.race;
        println!(
            "case {} on {}: {steps} steps, {} checkpoints, finish time {}, over {}",
            case.0, case.1, race.checkpoints_passed, race.finish_time, race.over
        );
        let finish = case.5.map_or(0, |t| t);
        assert_eq!(race.finish_time, finish, "not the real game's finish time");
    }
    Ok(())
}

// ---- does the comparison find anything at all? ----

fn spoil(gpu: &mut Gpu, o: &Options) -> R<()> {
    use std::mem::offset_of;
    let courses = Courses::load(&o.rom, Tables::Races, |name| name.starts_with("sta/easy"));
    gpu.give_tracks(&courses)?;
    let car = offset_of!(State, car);
    let race = offset_of!(State, race);
    let places = [
        ("car.lean", car + offset_of!(CarState, lean)),
        ("car.velocity.2", car + offset_of!(CarState, velocity) + 8),
        ("car.on_ground", car + offset_of!(CarState, on_ground)),
        (
            "car.wheels.3.surface",
            car + offset_of!(CarState, wheels)
                + 3 * size_of::<cpu_sim::Wheel>()
                + offset_of!(cpu_sim::Wheel, surface),
        ),
        ("race.clock", race + offset_of!(cpu_sim::RaceState, clock)),
        (
            "race.respawn_count",
            race + offset_of!(cpu_sim::RaceState, respawn_count),
        ),
        (
            "near.current",
            offset_of!(State, near) + offset_of!(cpu_sim::NearPieces, current),
        ),
        (
            "near.slots.4",
            offset_of!(State, near) + offset_of!(cpu_sim::NearPieces, slots) + 4,
        ),
        ("buttons_before", offset_of!(State, buttons_before)),
    ];
    let (mut found, mut without_effect) = (0, 0);
    for (name, offset) in places {
        let drivers = (0..40)
            .map(|i| {
                let track = i % courses.list.len();
                (track, Driver::new(&courses.list[track], i, i as u64))
            })
            .collect();
        let (step, car) = (200, 17);
        println!("one bit of {name} of car {car} changed before step {step}:");
        let mut wrong = Wrong::default();
        let spoil = Some(Spoil { step, car, offset });
        let out = drive(gpu, &courses, drivers, None, 260, spoil, &mut wrong)?;
        match (wrong.count > 0, out.spoil_matters) {
            (true, true) => found += 1,
            (false, false) => {
                without_effect += 1;
                println!("  no difference, and none in the CPU's own state changed alike either");
            }
            other => return Err(format!("found, matters: {other:?}").into()),
        }
    }
    println!(
        "{found} changes found, {without_effect} without any effect on this car, of {}",
        places.len()
    );
    Ok(())
}
fn run() -> R<bool> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or(USAGE)?;
    let mut o = Options {
        rom: std::env::var("TMDS_ROM").unwrap_or_default(),
        tables: Tables::Races,
        only: None,
        rounds: 5,
        steps: 4000,
        cars: 16,
        seed: 1,
    };
    while let Some(name) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match name.as_str() {
            "--rom" => o.rom = value,
            "--only" => o.only = Some(value),
            "--rounds" => o.rounds = value.parse()?,
            "--steps" => o.steps = value.parse()?,
            "--cars" => o.cars = value.parse()?,
            "--seed" => o.seed = value.parse()?,
            "--tables" => {
                o.tables = match value.as_str() {
                    "races" => Tables::Races,
                    "others" => Tables::Others,
                    "testdrives" => Tables::TestDrives,
                    _ => return Err(USAGE.into()),
                }
            }
            _ => return Err(USAGE.into()),
        }
    }
    let mut gpu = Gpu::open()?;
    let mut wrong = Wrong::default();
    let is = |name: &str| command == name || command == "all";
    if ![
        "arithmetic",
        "rays",
        "single",
        "drives",
        "moments",
        "cases",
        "spoil",
        "all",
    ]
    .contains(&command.as_str())
    {
        return Err(USAGE.into());
    }
    if is("arithmetic") {
        arithmetic(&gpu, &o, &mut wrong)?;
    }
    if is("rays") || is("single") || is("drives") || is("moments") {
        let courses = Courses::load(&o.rom, o.tables, |name| {
            o.only.as_ref().is_none_or(|only| only == name)
        });
        gpu.give_tracks(&courses)?;
        if is("rays") {
            rays(&gpu, &courses, &o, &mut wrong)?;
        }
        if is("single") {
            single(&gpu, &courses, &o, &mut wrong)?;
        }
        if is("drives") {
            drives(&gpu, &courses, &o, &mut wrong)?;
        }
        if is("moments") {
            moments(&gpu, &courses, &o, &mut wrong)?;
        }
    }
    if is("cases") {
        cases(&mut gpu, &o, &mut wrong)?;
    }
    if is("spoil") {
        spoil(&mut gpu, &o)?;
    }
    println!("{} differences", wrong.count);
    Ok(wrong.count == 0)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            println!("{e}");
            ExitCode::FAILURE
        }
    }
}
