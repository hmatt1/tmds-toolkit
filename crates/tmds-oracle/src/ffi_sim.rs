//! `unsafe` calls into library `tmds_oracle_sim` (`cpp/sim_race.cpp`, M10); safe layer `sim.rs`. Kept apart from `ffi.rs` only for
//! its size.
//!
//! Common precondition of every function: the caller holds the lock around game code, and the car reference has loaded its three
//! cars in this session ([`crate::cars::CarGame::load`]). Calls out of order are refused by the glue; it catches every C++
//! exception.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int, c_uint};

unsafe extern "C" {
    fn tmds_sim_fault() -> *const c_char;
    fn tmds_sim_end();
    fn tmds_sim_file(path: *const c_char, data: *const u8, len: c_int) -> c_int;
    fn tmds_sim_begin(
        environment: c_int,
        laps: c_int,
        checkpoints: c_int,
        model_height: c_int,
        rules: c_int,
        own_track: c_int,
    ) -> c_int;
    fn tmds_sim_piece(
        id: c_int,
        cell3: *const c_int,
        position3: *const c_int,
        rotation: c_int,
        raised: c_int,
        checkpoint_number: c_int,
        matrix12: *const c_int,
        name: *const c_char,
        info9: *const c_int,
    ) -> c_int;
    fn tmds_sim_pillar(id: c_int, matrix12: *const c_int, name: *const c_char) -> c_int;
    fn tmds_sim_trigger(checkpoint: c_int, piece: c_int, matrix12: *const c_int) -> c_int;
    fn tmds_sim_from(point3: *const c_int, rotation: c_int) -> c_int;
    fn tmds_sim_race(grid8000: *const u8, menu_updates: c_int) -> c_int;
    fn tmds_sim_update(keys: c_int, frames: c_int) -> c_int;
    fn tmds_sim_car_words(words: *mut c_int, extras: *mut c_int) -> c_int;
    fn tmds_sim_get_car(out: *mut c_int, extras: *mut c_int) -> c_int;
    fn tmds_sim_get_stop(car: *mut c_int, extras: *mut c_int, race12: *mut c_int) -> c_int;
    fn tmds_sim_set_car(words: *const c_int) -> c_int;
    fn tmds_sim_car_step(keys: c_int) -> c_int;
    fn tmds_sim_car_stage(stage: c_int, keys: c_int) -> c_int;
    fn tmds_sim_get_race(out: *mut c_int, cap: c_int, count: *mut c_int) -> c_int;
    fn tmds_sim_set_race(words: *const c_int, count: c_int) -> c_int;
    fn tmds_sim_horns(count: *mut c_int) -> c_int;
    fn tmds_sim_get_shown(shown6: *mut c_int, keys2: *mut c_int) -> c_int;
    fn tmds_sim_set_shown(shown6: *const c_int, keys: c_int) -> c_int;
    fn tmds_sim_get_near(
        slots6: *mut c_int,
        shapes14: *mut c_int,
        cap: c_int,
        count: *mut c_int,
    ) -> c_int;
    fn tmds_sim_set_near(slots6: *const c_int, shapes4: *const c_int, count: c_int) -> c_int;
    fn tmds_sim_near_update(position3: *const c_int, velocity3: *const c_int) -> c_int;
    fn tmds_sim_cast(
        segments7: *const c_int,
        n: c_int,
        hits9: *mut c_int,
        cap: c_int,
        count: *mut c_int,
    ) -> c_int;
    fn tmds_sim_arithmetic(
        a3: *const c_int,
        b3: *const c_int,
        k: c_int,
        angle: c_int,
        matrix12: *const c_int,
        out38: *mut c_int,
    ) -> c_int;
    fn tmds_sim_recording(
        data: *mut *const u8,
        len: *mut c_int,
        finish_time: *mut c_int,
        times: *mut *const c_uint,
        time_count: *mut c_int,
    ) -> c_int;
}

/// Why a call did not succeed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The game would write a sixth near piece outside its object.
    SixthPiece,
    Fault(String),
}

fn check(code: c_int) -> Result<(), Failure> {
    match code {
        0 => Ok(()),
        2 => Err(Failure::Fault("a call out of order".into())),
        3 => Err(Failure::SixthPiece),
        _ => {
            // SAFETY: a NUL-terminated string that lives until the next call.
            let why = unsafe { CStr::from_ptr(tmds_sim_fault()) };
            Err(Failure::Fault(why.to_string_lossy().into_owned()))
        }
    }
}

fn text(s: &str) -> Result<CString, Failure> {
    CString::new(s).map_err(|_| Failure::Fault("a name with a NUL".into()))
}

pub const MAX_SHAPES: usize = 64;
pub const MAX_TRIGGERS: usize = 127;
/// Words of the race besides its triggers.
pub const RACE_WORDS: usize = 12 + 17;
pub const MAX_HITS: usize = 12 * MAX_SHAPES;

pub fn end() {
    // SAFETY: no arguments; common precondition (lock).
    unsafe { tmds_sim_end() }
}

/// Precondition: the caller keeps `data` alive and in place until [`end`].
pub fn file(path: &str, data: &[u8]) -> Result<(), Failure> {
    let path = text(path)?;
    let len = c_int::try_from(data.len()).map_err(|_| Failure::Fault("a huge file".into()))?;
    // SAFETY: a NUL-terminated path, copied; `len` readable bytes, which stay (precondition).
    check(unsafe { tmds_sim_file(path.as_ptr(), data.as_ptr(), len) })
}

/// Precondition: `environment` is 0..=2.
pub fn begin(
    environment: i32,
    laps: i32,
    checkpoints: i32,
    height: i32,
    rules: i32,
    own_track: bool,
) -> Result<(), Failure> {
    // SAFETY: plain numbers; the precondition keeps the glue's name table in range; common precondition.
    check(unsafe {
        tmds_sim_begin(
            environment,
            laps,
            checkpoints,
            height,
            rules,
            own_track.into(),
        )
    })
}

/// The numbers of a piece: id, cell, position, rotation (0..=3), raised, checkpoint number, matrix, and the catalog's ground
/// offset, raised offset and direction.
pub struct RawPiece {
    pub id: i32,
    pub cell: [i32; 3],
    pub position: [i32; 3],
    pub rotation: i32,
    pub raised: bool,
    pub checkpoint_number: i32,
    pub matrix: [i32; 12],
    pub info: [i32; 9],
}

pub fn piece(p: &RawPiece, name: &str) -> Result<(), Failure> {
    let name = text(name)?;
    // SAFETY: arrays of the lengths the glue reads, a NUL-terminated name, all copied; common precondition.
    check(unsafe {
        tmds_sim_piece(
            p.id,
            p.cell.as_ptr(),
            p.position.as_ptr(),
            p.rotation,
            p.raised.into(),
            p.checkpoint_number,
            p.matrix.as_ptr(),
            name.as_ptr(),
            p.info.as_ptr(),
        )
    })
}

pub fn pillar(id: i32, matrix: &[i32; 12], name: &str) -> Result<(), Failure> {
    let name = text(name)?;
    // SAFETY: twelve readable ints and a NUL-terminated name, both copied; common precondition.
    check(unsafe { tmds_sim_pillar(id, matrix.as_ptr(), name.as_ptr()) })
}

/// Precondition: `piece` is one of the pieces given.
pub fn trigger(checkpoint: bool, piece: i32, matrix: &[i32; 12]) -> Result<(), Failure> {
    // SAFETY: twelve readable ints, copied; common precondition.
    check(unsafe { tmds_sim_trigger(checkpoint.into(), piece, matrix.as_ptr()) })
}

/// Precondition: every cell of the grid is 0xFF or the index of a piece given.
/// Precondition: the point is inside the grid, and `rotation` 0..=3.
pub fn from(point: &[i32; 3], rotation: i32) -> Result<(), Failure> {
    // SAFETY: three readable ints, copied; the precondition keeps the game's look into its grid in range; common precondition.
    check(unsafe { tmds_sim_from(point.as_ptr(), rotation) })
}

pub fn race(grid: &[u8; 8000], menu_updates: i32) -> Result<(), Failure> {
    // SAFETY: 8000 readable bytes, copied; the precondition keeps the game's piece lookups in range; common precondition.
    check(unsafe { tmds_sim_race(grid.as_ptr(), menu_updates) })
}

pub fn update(keys: u16, frames: i32) -> Result<(), Failure> {
    // SAFETY: plain numbers; common precondition.
    check(unsafe { tmds_sim_update(keys.into(), frames) })
}

/// How many words a car has, and how many witnesses.
pub fn car_words() -> (usize, usize) {
    let (mut words, mut extras) = (0, 0);
    // SAFETY: two writable ints.
    unsafe { tmds_sim_car_words(&mut words, &mut extras) };
    (words as usize, extras as usize)
}

pub fn get_car() -> Result<(Vec<i32>, Vec<i32>), Failure> {
    let (words, extras) = car_words();
    let (mut w, mut e) = (vec![0; words], vec![0; extras]);
    // SAFETY: buffers of the lengths the glue names; common precondition.
    check(unsafe { tmds_sim_get_car(w.as_mut_ptr(), e.as_mut_ptr()) })?;
    Ok((w, e))
}

/// A car's words, its witnesses, and the race's twelve numbers.
pub type Stopped = (Vec<i32>, Vec<i32>, [i32; 12]);

/// The last update's car, its witnesses and the race where `LocalPlayer::update` began.
pub fn get_stop() -> Result<Stopped, Failure> {
    let (words, extras) = car_words();
    let (mut w, mut e, mut r) = (vec![0; words], vec![0; extras], [0; 12]);
    // SAFETY: buffers of the lengths the glue names; common precondition.
    check(unsafe { tmds_sim_get_stop(w.as_mut_ptr(), e.as_mut_ptr(), r.as_mut_ptr()) })?;
    Ok((w, e, r))
}

pub fn set_car(words: &[i32]) -> Result<(), Failure> {
    if words.len() != car_words().0 {
        return Err(Failure::Fault("a car of another size".into()));
    }
    // SAFETY: a buffer of the length the glue reads; common precondition.
    check(unsafe { tmds_sim_set_car(words.as_ptr()) })
}

pub fn car_step(keys: u16) -> Result<(), Failure> {
    // SAFETY: plain number; common precondition.
    check(unsafe { tmds_sim_car_step(keys.into()) })
}

pub fn car_stage(stage: i32, keys: u16) -> Result<(), Failure> {
    // SAFETY: plain numbers; the glue refuses a stage it does not have; common precondition.
    check(unsafe { tmds_sim_car_stage(stage, keys.into()) })
}

/// [`RACE_WORDS`] words, then three for each trigger.
pub fn get_race() -> Result<Vec<i32>, Failure> {
    let mut out = vec![0; RACE_WORDS + 3 * MAX_TRIGGERS];
    let mut count = 0;
    // SAFETY: a buffer of the length given, a writable int; common precondition.
    check(unsafe { tmds_sim_get_race(out.as_mut_ptr(), out.len() as c_int, &mut count) })?;
    out.truncate(RACE_WORDS + 3 * count as usize);
    Ok(out)
}

pub fn set_race(words: &[i32]) -> Result<(), Failure> {
    let count = words
        .len()
        .checked_sub(RACE_WORDS)
        .filter(|n| n % 3 == 0)
        .ok_or_else(|| Failure::Fault("a race of another size".into()))?
        / 3;
    // SAFETY: the glue reads RACE_WORDS + 3 x count ints, and only when count is its own number; common precondition.
    check(unsafe { tmds_sim_set_race(words.as_ptr(), count as c_int) })
}

/// How often the horn was sounded in the last update.
pub fn horns() -> Result<i32, Failure> {
    let mut count = 0;
    // SAFETY: one int; common precondition.
    check(unsafe { tmds_sim_horns(&mut count) })?;
    Ok(count)
}

/// What the recorder reads of the car (steering, lean, four compressions), and the pad's buttons now and before.
pub fn get_shown() -> Result<([i32; 6], [i32; 2]), Failure> {
    let (mut shown, mut keys) = ([0; 6], [0; 2]);
    // SAFETY: buffers of the lengths the glue writes; common precondition.
    check(unsafe { tmds_sim_get_shown(shown.as_mut_ptr(), keys.as_mut_ptr()) })?;
    Ok((shown, keys))
}

pub fn set_shown(shown: &[i32; 6], keys: u16) -> Result<(), Failure> {
    // SAFETY: six readable ints; common precondition.
    check(unsafe { tmds_sim_set_shown(shown.as_ptr(), keys.into()) })
}

/// The five slots and `current`; per shape its piece, pillar and the matrix its mesh is asked through.
pub fn get_near() -> Result<([i32; 6], Vec<[i32; 14]>), Failure> {
    let mut slots = [0; 6];
    let mut shapes = vec![[0; 14]; MAX_SHAPES];
    let mut count = 0;
    // SAFETY: six ints, MAX_SHAPES x 14 ints, one int; common precondition.
    check(unsafe {
        tmds_sim_get_near(
            slots.as_mut_ptr(),
            shapes.as_mut_ptr().cast(),
            MAX_SHAPES as c_int,
            &mut count,
        )
    })?;
    shapes.truncate(count as usize);
    Ok((slots, shapes))
}

pub fn set_near(slots: &[i32; 6], shapes: &[[i32; 4]]) -> Result<(), Failure> {
    // SAFETY: six ints, `len` x 4 ints; the glue checks every index; common precondition.
    check(unsafe {
        tmds_sim_set_near(
            slots.as_ptr(),
            shapes.as_ptr().cast(),
            shapes.len() as c_int,
        )
    })
}

pub fn near_update(position: &[i32; 3], velocity: &[i32; 3]) -> Result<(), Failure> {
    // SAFETY: three readable ints each; common precondition.
    check(unsafe { tmds_sim_near_update(position.as_ptr(), velocity.as_ptr()) })
}

/// Per hit: segment, distance, normal, point, surface.
pub fn cast(segments: &[[i32; 7]]) -> Result<Vec<[i32; 9]>, Failure> {
    let mut hits = vec![[0; 9]; MAX_HITS];
    let mut count = 0;
    // SAFETY: `len` x 7 readable ints (the glue refuses more than 12), MAX_HITS x 9 writable ones; common precondition.
    check(unsafe {
        tmds_sim_cast(
            segments.as_ptr().cast(),
            segments.len() as c_int,
            hits.as_mut_ptr().cast(),
            MAX_HITS as c_int,
            &mut count,
        )
    })?;
    hits.truncate(count as usize);
    Ok(hits)
}

/// Precondition: `angle` is not `i32::MIN`.
pub fn arithmetic(
    a: &[i32; 3],
    b: &[i32; 3],
    k: i32,
    angle: i32,
    matrix: &[i32; 12],
) -> Result<[i32; 38], Failure> {
    let mut out = [0; 38];
    // SAFETY: arrays of the lengths the glue reads and writes; the precondition keeps the sine's index in its table.
    check(unsafe {
        tmds_sim_arithmetic(
            a.as_ptr(),
            b.as_ptr(),
            k,
            angle,
            matrix.as_ptr(),
            out.as_mut_ptr(),
        )
    })?;
    Ok(out)
}

/// The recording under way: bytes, finish time, checkpoint times.
pub fn recording() -> Result<(Vec<u8>, i32, Vec<u32>), Failure> {
    let (mut data, mut len, mut finish) = (std::ptr::null(), 0, 0);
    let (mut times, mut n) = (std::ptr::null(), 0);
    // SAFETY: writable places for two pointers and three ints; common precondition.
    check(unsafe { tmds_sim_recording(&mut data, &mut len, &mut finish, &mut times, &mut n) })?;
    // SAFETY: the glue gives `len` bytes of the recorder's buffer and `n` times (NULL only for none); both live until the next
    // call, and are copied here.
    let (bytes, times) = unsafe {
        (
            std::slice::from_raw_parts(data, len as usize).to_vec(),
            if n == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(times, n as usize).to_vec()
            },
        )
    };
    Ok((bytes, finish, times))
}
