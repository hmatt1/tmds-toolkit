//! Ghosts made up in the test, byte by byte (no ROM data): the layout, the carried state, every limit of the validity
//! check on both sides, where a stream ends and why, playback, interpolation, splits, the race rules on a small track,
//! and hostile files (debug build: an overflow would panic).

mod common;

use common::Rng;
use tmds_core::cars::{CarRig, PoseSource};
use tmds_core::ghosts::{
    CarSample, Ghost, GhostError, GhostState, Interpolation, MAX_RECORDS, PositionField, RawRecord,
    RecordWriter, Split, SplitPoint, StopReason, StreamEnd, TICK, advance_ticks, compare_splits,
    roll_wheels, run_track, split_difference,
};
use tmds_core::pieces::{Environment, Role};
use tmds_core::tracks::{
    DupIndex, DupOutcome, Grid, Medals, Mtx43, PhantomRead, PlacedPiece, Placement, TimeOfDay,
    Track, TrackSource, TrackTable, TriggerBox, TriggerKind, fx,
};

// ---- A file by hand. ----

fn shorts(flag: u8, v: &[i16]) -> Vec<u8> {
    let mut b = vec![flag];
    b.extend(v.iter().flat_map(|c| c.to_le_bytes()));
    b
}

fn absolute(p: [i32; 3]) -> Vec<u8> {
    let mut b = vec![0x20];
    b.extend(p.iter().flat_map(|c| c.to_le_bytes()));
    b
}

/// A file with the given header words, table and records; `declared` defaults to the records' size.
fn file(
    finish: u32,
    laps: u32,
    cps: u32,
    table: &[u32],
    stream: &[u8],
    declared: Option<u32>,
) -> Vec<u8> {
    let size = declared.unwrap_or(stream.len() as u32);
    let mut b: Vec<u8> = [4, finish, size, laps, cps]
        .iter()
        .chain(table)
        .flat_map(|w| w.to_le_bytes())
        .collect();
    b.extend(stream);
    b
}

/// Only records, no finish, no table.
fn stream(records: &[Vec<u8>]) -> Ghost {
    Ghost::decode(&file(0, 0, 0, &[], &records.concat(), None)).unwrap()
}

/// Decodes `first` and then `last`, and says why `last` is refused.
fn verdict(first: &[Vec<u8>], last: Vec<u8>) -> Option<StopReason> {
    let mut all = first.to_vec();
    all.push(last);
    let g = stream(&all);
    let stop = g.end().stop().copied();
    if let Some(s) = stop {
        assert_eq!(s.record, first.len());
        assert_eq!(s.offset, first.concat().len());
        assert_eq!(g.end(), &StreamEnd::Damaged(s));
    }
    assert_eq!(g.records().len(), first.len() + usize::from(stop.is_none()));
    stop.map(|s| s.reason)
}

const BAD: Option<StopReason> = Some(StopReason::NotAsWritten);

/// A drive along +z, `steps` of `step` raw each, after a record that puts the car at `from`.
fn drive(from: [i32; 3], steps: &[[i16; 2]]) -> Vec<u8> {
    let mut b = absolute(from);
    for s in steps {
        b.extend(shorts(0x08, s));
    }
    b
}

// ---- Layout and carried state. ----

#[test]
fn every_field_lands_in_its_place_and_stays() {
    // All fields in the file's order, which is not the order of the bits.
    let mut full = vec![0x01 | 0x02 | 0x20 | 0x40 | 0x04 | 0x80];
    full.extend(
        [20i16, -3, 7, -30, 2, -9]
            .iter()
            .flat_map(|c| c.to_le_bytes()),
    );
    full.extend(
        [100_000i32, -200, 300_000]
            .iter()
            .flat_map(|c| c.to_le_bytes()),
    );
    full.extend([-64i8 as u8, 5, 1, 2, 3, 255]);
    assert_eq!(full.len(), 31);
    let raw = RawRecord::parse(&full).unwrap();
    assert_eq!(
        raw,
        RawRecord {
            flags: 0xE7,
            up: Some([20, -3, 7]),
            forward: Some([-30, 2, -9]),
            position: Some(PositionField::Absolute([100_000, -200, 300_000])),
            steering: Some(-64),
            lean: Some(5),
            compressions: Some([1, 2, 3, 255]),
            len: 31,
        }
    );
    for n in 0..31 {
        assert_eq!(RawRecord::parse(&full[..n]), None, "{n}");
    }

    let g = stream(&[
        full,
        vec![0],
        shorts(0x08, &[-16, 40]),
        shorts(0x10, &[1, 50, -2]),
        vec![0x44, 64, -127i8 as u8],
    ]);
    assert_eq!(g.end(), &StreamEnd::Declared);
    let s: Vec<GhostState> = g.records().iter().map(|r| r.state()).collect();
    assert_eq!(s.len(), 5);
    assert_eq!(
        s[0].packed.m,
        [
            [4096, 0, 0],
            [20, 4093, 7],
            [-30, 2, 4087],
            [100_000, -200, 300_000]
        ]
    );
    // An empty record changes nothing, the wheels included.
    assert_eq!(s[1], s[0]);
    assert_eq!(s[0].wheel_angle, 0x6488 - 0x800);
    assert_eq!(s[2].packed.m[3], [99_984, -200, 300_040]);
    assert_eq!(s[3].packed.m[3], [99_985, -150, 300_038]);
    assert_eq!(s[3].wheel_angle, 0x6488 - 3 * 0x800);
    assert_eq!((s[4].steering, s[4].lean), (64, -127));
    assert_eq!(s[4].compressions, [1, 2, 3, 255]);
    assert_eq!(s[4].compressions_word(), 0xFF03_0201);
    assert_eq!(s[4].wheel_angle, s[3].wheel_angle);

    let p = g.pose(4).unwrap();
    assert_eq!(p.steering, 64 * 64);
    assert_eq!(p.body_roll, -127 * 8);
    assert_eq!(p.compression, [2, 4, 6, 510]);
    assert_eq!(p.spin, [s[4].wheel_angle; 4]);
    assert_eq!(g.pose(5), None);
    assert!(g.has_detail());
    assert!(!stream(&[absolute([0, 0, 0x8000])]).has_detail());
}

#[test]
fn the_pose_is_made_from_a_copy() {
    // Rows that are neither unit nor perpendicular.
    let mut b = shorts(0x03, &[300, 20, -40, -100, 200, 30]);
    b.extend(shorts(0x01, &[10, -20, 40]));
    let g = Ghost::decode(&file(0, 0, 0, &[], &b, None)).unwrap();
    assert_eq!(g.records().len(), 2);
    let packed = g.records()[1].state().packed;
    assert_eq!(packed.m[1], [310, 4096, 0]);
    assert_eq!(packed.m[2], [-100, 200, 4126]);
    let m = g.records()[1].matrix();
    assert_eq!(m.m[1], fx::normalize(packed.m[1]).unwrap());
    assert_eq!(m.m[2], fx::normalize(packed.m[2]).unwrap());
    assert_eq!(m.m[0], fx::normalize(fx::cross(m.m[1], m.m[2])).unwrap());
    // Row 0 is the car's left: +X for a car that looks along +Z.
    assert!(m.m[0][0] > 4000);
    // Up and forward stay as they are, not made perpendicular.
    let dot: i64 = (0..3)
        .map(|k| i64::from(m.m[1][k]) * i64::from(m.m[2][k]))
        .sum();
    assert!(dot > 100 << 12);
}

#[test]
fn wheels_turn_backwards_and_wrap() {
    let g = stream(&[drive([0, 0, 0x8000], &[[0, 100]; 40])]);
    let mut angle = 0;
    for r in g.records() {
        angle -= 0x800;
        if angle < 0 {
            angle += 0x6488;
        }
        assert_eq!(r.state().wheel_angle, angle);
    }
    assert_eq!(g.records().len(), 41);
}

// ---- The validity check, 3.5. ----

/// The limit is a sum of squares of 240 or less against 241 or more. No three whole numbers give 239 or 240, so 238 is the
/// last one below it (for two numbers 234).
#[test]
fn moves_of_238_are_refused_and_241_accepted() {
    let start = [absolute([0, 0, 0x8000])];
    let sum = |v: &[i16]| v.iter().map(|c| i32::from(*c).pow(2)).sum::<i32>();
    for (flag, small, large, below) in [
        (0x01, vec![15, 3, 2], vec![15, 4, 0], 238),
        (0x02, vec![-15, 3, -2], vec![0, -4, 15], 238),
        (0x10, vec![15, 3, 2], vec![15, 4, 0], 238),
        (0x08, vec![15, 3], vec![4, -15], 234),
    ] {
        assert_eq!((sum(&small), sum(&large)), (below, 241));
        assert_eq!(verdict(&start, shorts(flag, &small)), BAD, "{flag:#x}");
        assert_eq!(verdict(&start, shorts(flag, &large)), None, "{flag:#x}");
    }
    let three = (0..16).flat_map(|x| (0..16).flat_map(move |y| (0..16).map(move |z| [x, y, z])));
    assert!(
        !three
            .map(|v: [i16; 3]| sum(&v))
            .any(|s| s == 239 || s == 240)
    );

    // The writer draws the same line.
    let mut w = RecordWriter::default();
    let car = |x: i32, y: i32, z: i32| {
        let mut matrix = Mtx43::IDENTITY;
        matrix.m[3] = [x, y, z];
        CarSample {
            matrix,
            steering: 0,
            body_roll: 0,
            compression: [0; 4],
        }
    };
    assert_eq!(w.write(&car(3, 2, 15), true).as_bytes(), [0]);
    assert_eq!(w.packed, Mtx43::IDENTITY);
    assert_eq!(w.write(&car(4, 0, 15), true).as_bytes(), [8, 4, 0, 15, 0]);
}
#[test]
fn the_position_form_must_be_the_writers() {
    let start = [absolute([0, 0, 0x8000])];
    let long = 0x7FFF;
    for (record, want) in [
        // 0x20 is for steps of 0x7FFF and more on some axis.
        (absolute([100, 0, 0x8000]), BAD),
        (absolute([long - 1, 5, 0x8000]), BAD),
        (absolute([long, 0, 0x8000]), None),
        (absolute([0, -long, 0x8000]), None),
        (absolute([0, 0, 0x8000 + long]), None),
        (absolute([0, 0, 0x8000]), BAD),
        // 0x10 is for a change of y.
        (shorts(0x10, &[100, 0, 100]), BAD),
        (shorts(0x10, &[100, 1, 100]), None),
        (shorts(0x10, &[100, -1, 100]), None),
    ] {
        assert_eq!(verdict(&start, record.clone()), want, "{record:?}");
    }
    for k in 0..3 {
        for (v, want) in [
            (0x7FFE, None),
            (-0x7FFE, None),
            (0x7FFF, BAD),
            (-0x7FFF, BAD),
            (i16::MIN, BAD),
        ] {
            let mut d = [1i16; 3];
            d[k] = v;
            assert_eq!(verdict(&start, shorts(0x10, &d)), want, "{d:?}");
            if k < 2 {
                let mut d = [1i16; 2];
                d[k] = v;
                assert_eq!(verdict(&start, shorts(0x08, &d)), want, "{d:?}");
            }
        }
    }
    // Two position flags: the reader takes the first, the writer never sets both.
    let mut both = shorts(0x18, &[100, 100]);
    assert_eq!(verdict(&start, both.clone()), BAD);
    both[0] = 0x28;
    assert_eq!(RawRecord::parse(&both).unwrap().len, 5);
    assert_eq!(verdict(&start, both), BAD);
}

#[test]
fn unchanged_values_are_refused() {
    let start = [vec![0xC4, 7, 9, 1, 2, 3, 4]];
    for (record, want) in [
        (vec![0x40, 7], BAD),
        (vec![0x40, 8], None),
        (vec![0x40, 0x80], None),
        (vec![0x04, 9], BAD),
        (vec![0x04, -127i8 as u8], None),
        // The writer clamps to -127.
        (vec![0x04, -128i8 as u8], BAD),
        (vec![0x80, 1, 2, 3, 4], BAD),
        (vec![0x80, 1, 2, 3, 5], None),
    ] {
        assert_eq!(verdict(&start, record.clone()), want, "{record:?}");
    }
    // Zeros before the first record count as the value before.
    assert_eq!(verdict(&[], vec![0x40, 0]), BAD);
    assert_eq!(verdict(&[], vec![0x80, 0, 0, 0, 0]), BAD);
}

#[test]
fn rows_must_stay_about_one_long() {
    let long = Some(StopReason::RowLength);
    for flag in [0x01, 0x02] {
        // The row's own axis: y for up, z for forward.
        let along = |v: i16| {
            let mut d = [0; 3];
            d[usize::from(flag)] = v;
            shorts(flag, &d)
        };
        for (v, want) in [(64, None), (-64, None), (65, long), (-65, long)] {
            assert_eq!(verdict(&[], along(v)), want, "{flag} {v}");
        }
    }
    assert_eq!(verdict(&[], shorts(0x01, &[i16::MAX; 3])), long);
}

#[test]
fn the_end_has_a_reason() {
    let records = drive([0, 0, 0x8000], &[[0, 100]; 9]);
    let ten = 10 * TICK as u32;
    // The check stops at record 10 (0x40 with the value it had).
    let bad = [records.clone(), vec![0x40, 0, 1, 2, 3]].concat();
    for (finish, damaged) in [
        // No finish recorded.
        (0, true),
        (ten - 2 * TICK as u32, false),
        // The finish record is the last valid one ...
        (ten - 1, false),
        // ... or the first that is not.
        (ten, true),
        (u32::MAX, true),
    ] {
        let g = Ghost::decode(&file(finish, 0, 0, &[], &bad, None)).unwrap();
        let stop = *g.end().stop().unwrap();
        assert_eq!((stop.record, stop.offset), (10, records.len()));
        assert_eq!(stop.reason, StopReason::NotAsWritten);
        assert_eq!(g.end().is_damaged(), damaged, "{finish}");
        assert_eq!(g.leftover_bytes(), 5);
        assert_eq!(g.stream_len(), records.len());
    }
    // Leftovers after the declared size are counted and never decoded.
    let f = file(ten, 0, 0, &[], &bad, Some(records.len() as u32));
    let g = Ghost::decode(&f).unwrap();
    assert_eq!(g.end(), &StreamEnd::Declared);
    assert_eq!((g.records().len(), g.leftover_bytes()), (10, 5));
    // A record that begins before the declared size and ends after it is cut off, even when the file goes on.
    let f = file(ten, 0, 0, &[], &records, Some(records.len() as u32 - 1));
    let g = Ghost::decode(&f).unwrap();
    assert_eq!(g.end().stop().unwrap().reason, StopReason::CutOff);
    assert_eq!((g.records().len(), g.leftover_bytes()), (9, 5));
    // The file ends exactly after a record but more is declared.
    let f = file(ten - 1, 0, 0, &[], &records, Some(1000));
    let g = Ghost::decode(&f).unwrap();
    assert!(matches!(g.end(), StreamEnd::CheckStopped(s) if s.reason == StopReason::CutOff));
    assert_eq!(g.missing_bytes(), 1000 - records.len());
    assert_eq!((g.records().len(), g.leftover_bytes()), (10, 0));
}

/// The known limit of the check: zeros inside the declared size are empty records.
#[test]
fn zero_padding_is_a_car_that_stands_still() {
    let records = drive([0, 0, 0x8000], &[[0, 100]; 9]);
    let padded = [records.clone(), vec![0; 100]].concat();
    let g = Ghost::decode(&file(TICK as u32, 0, 0, &[], &padded, None)).unwrap();
    assert_eq!(g.end(), &StreamEnd::Declared);
    assert_eq!(g.records().len(), 110);
    assert_eq!(g.records()[109].state(), g.records()[9].state());
    assert_eq!(g.speed_raw(109), Some(0));
    // Outside it they are leftovers.
    let f = file(TICK as u32, 0, 0, &[], &padded, Some(records.len() as u32));
    let g = Ghost::decode(&f).unwrap();
    assert_eq!((g.records().len(), g.leftover_bytes()), (10, 100));
}

/// 2.3: a negative compression spills its sign bits into the bytes of all higher wheels.
#[test]
fn a_negative_compression_spills() {
    let mut w = RecordWriter::default();
    let car = |compression| CarSample {
        matrix: Mtx43::IDENTITY,
        steering: 0,
        body_roll: 0,
        compression,
    };
    let first = w.write(&car([20, -2, 40, 60]), true);
    // -2 >> 1 = -1: wheels 1 to 3 all read 0xFF.
    assert_eq!(first.as_bytes(), [0x80, 10, 0xFF, 0xFF, 0xFF]);
    // The bytes are a valid record all the same: nothing shows that they are not the wheels' own.
    let g = stream(&[first.as_bytes().to_vec()]);
    assert_eq!(g.end(), &StreamEnd::Declared);
    assert_eq!(g.pose(0).unwrap().compression, [20, 510, 510, 510]);
    // Above the cap.
    let capped = w.write(&car([511, 512, 5000, 0]), true);
    assert_eq!(capped.as_bytes(), [0x80, 255, 255, 255, 0]);
    // Without detail nothing of it is written.
    assert_eq!(w.write(&car([1; 4]), false).as_bytes(), [0]);
}

/// The writer's scales, clamps and carried state at full scale.
#[test]
fn the_writer_scales_and_clamps() {
    let mut w = RecordWriter::default();
    let car = |steering, body_roll| CarSample {
        matrix: Mtx43::IDENTITY,
        steering,
        body_roll,
        compression: [0; 4],
    };
    assert_eq!(w.write(&car(63, 7), true).as_bytes(), [0]);
    assert_eq!(w.write(&car(-1, -1), true).as_bytes(), [0x44, 0xFF, 0xFF]);
    assert_eq!(
        w.write(&car(0x1000, 5000), true).as_bytes(),
        [0x44, 64, 127]
    );
    assert_eq!(w.write(&car(0x1000, 1016), true).as_bytes(), [0]);
    let low = w.write(&car(-0xFFF, i32::MIN), true);
    assert_eq!(low.as_bytes(), [0x44, -64i8 as u8, -127i8 as u8]);
    // Steering is compared before it is cut to a byte: 256 more is a change, with the same byte.
    let far = w.write(&car(-0xFFF + (256 << 6), i32::MIN), true);
    assert_eq!(far.as_bytes(), [0x40, -64i8 as u8]);
}

/// Whatever the writer writes for a moving car, the reader accepts, and stays within 15 raw of it.
#[test]
fn written_drives_decode() {
    let mut rng = Rng::new(7);
    for _ in 0..50 {
        let mut w = RecordWriter::default();
        let (mut p, mut yaw) = ([0x40_0000, 0x1000, 0x40_0000], 0);
        let (mut cars, mut bytes) = (Vec::new(), Vec::new());
        for _ in 0..200 {
            let mut step = |n: usize| rng.below(2 * n + 1) as i32 - n as i32;
            p = fx::add3(p, [step(9000), step(20), step(9000)]);
            yaw += step(60);
            let (s, c) = fx::sin_cos_folded(yaw).unwrap();
            let mut m = Mtx43::rot_y(s, c);
            m.m[3] = p;
            let car = CarSample {
                matrix: m,
                steering: step(0xFFF),
                body_roll: step(1200),
                compression: std::array::from_fn(|_| step(300) + 300),
            };
            bytes.extend_from_slice(w.write(&car, true).as_bytes());
            cars.push(car);
        }
        let g = Ghost::decode(&file(0, 0, 0, &[], &bytes, None)).unwrap();
        assert_eq!(g.end(), &StreamEnd::Declared);
        assert_eq!(g.records().len(), 200);
        for (r, car) in g.records().iter().zip(&cars) {
            let s = r.state();
            for row in 1..4 {
                assert!(fx::mag(fx::sub3(s.packed.m[row], car.matrix.m[row])) <= 15);
            }
            assert_eq!(s.steering_raw(), car.steering >> 6 << 6);
            for (b, c) in s.compressions.iter().zip(car.compression) {
                assert_eq!(i32::from(*b), (c >> 1).min(255));
            }
        }
    }
}

// ---- Playback. ----

#[test]
fn the_clock_shows_records() {
    let g = stream(&[drive([0, 0, 0x8000], &[[0, 100], [0, 200], [0, 300]])]);
    let z = |t: f64| g.pose_at(t, Interpolation::Off).unwrap().matrix.m[3][2] - 0x8000;
    for (t, want) in [
        (-5.0, 0),
        (0.0, 0),
        (0.99, 0),
        (1.0, 100),
        (2.5, 300),
        (3.0, 600),
        (1e300, 600),
        (f64::NAN, 0),
        (f64::INFINITY, 600),
        (f64::NEG_INFINITY, 0),
    ] {
        assert_eq!(z(t), want, "{t}");
        g.pose_at(t, Interpolation::Linear).unwrap();
    }

    // Race time in whole ticks, stopped at the finish.
    let f = file(
        2 * TICK as u32,
        0,
        0,
        &[],
        &drive([0, 0, 0x8000], &[[0, 100]; 5]),
        None,
    );
    let h = Ghost::decode(&f).unwrap();
    assert_eq!(h.finish_record(), Some(2));
    let times = [-1.0, 0.0, 1.9, 2.0, 5.0, f64::NAN, 1e300].map(|t| h.race_time_raw(t) / TICK);
    assert_eq!(times, [0, 0, 1, 2, 2, 0, 2]);
    assert_eq!(g.finish_record(), None);
    assert_eq!(g.race_time_raw(3.0), 3 * TICK);
    for r in [0, 1, 1234] {
        assert_eq!(Ghost::record_at(r * TICK), r as usize);
        assert_eq!(Ghost::record_at(r * TICK + TICK - 1), r as usize);
    }
    assert_eq!(Ghost::record_at(-500), 0);

    let none = stream(&[]);
    assert_eq!(none.pose_at(0.0, Interpolation::Linear), None);
    assert_eq!((none.speed_raw(0), none.length_u()), (None, 0.0));
    assert_eq!(none.end(), &StreamEnd::Declared);
}

#[test]
fn the_clock_stays_in_its_range() {
    const NAN: f64 = f64::NAN;
    const INF: f64 = f64::INFINITY;
    assert_eq!(advance_ticks(10.0, 1.0, 1.0, 0.0..=1e6).floor(), 69.0);
    for (ticks, seconds, speed, want) in [
        (10.0, 1.0, -1.0, 5.0),
        (10.0, 100.0, 1.0, 90.0),
        (10.0, INF, 1.0, 90.0),
        (10.0, INF, -1.0, 5.0),
        // A step that is no number is no step.
        (10.0, INF, 0.0, 10.0),
        (10.0, NAN, 1.0, 10.0),
        // A broken clock recovers.
        (NAN, 0.0, 1.0, 5.0),
        (NAN, NAN, 1.0, 5.0),
        (INF, 0.0, 1.0, 90.0),
        (INF, INF, -1.0, 5.0),
        (-INF, 0.0, 1.0, 5.0),
    ] {
        let next = advance_ticks(ticks, seconds, speed, 5.0..=90.0);
        assert_eq!(next, want, "{ticks} {seconds} {speed}");
    }
    // Odd ranges.
    for (range, want) in [
        (0.0..=0.0, 0.0),
        (7.0..=3.0, 7.0),
        (NAN..=20.0, 10.0),
        (2.0..=NAN, 2.0),
        (NAN..=NAN, 0.0),
        (-INF..=INF, 10.0),
    ] {
        assert_eq!(
            advance_ticks(10.0, 0.0, 1.0, range.clone()),
            want,
            "{range:?}"
        );
    }
    assert_eq!(advance_ticks(0.0, INF, 1.0, 0.0..=INF), f64::MAX);
}

#[test]
fn the_end_of_a_recording_is_known() {
    let four = drive([0, 0, 0x8000], &[[0, 100]; 3]);
    let with = |finish: u32, stream: &[u8]| {
        Ghost::decode(&file(finish * TICK as u32, 0, 0, &[], stream, None)).unwrap()
    };
    // Valid to its declared size, and still not the whole drive.
    let short = with(10, &four);
    assert_eq!(short.end(), &StreamEnd::Declared);
    assert_eq!(short.last_tick(), 3.0);
    for (finish, reaches) in [(0, false), (2, true), (3, true), (4, false), (10, false)] {
        assert_eq!(
            with(finish, &four).reaches_finish_time(),
            reaches,
            "{finish}"
        );
    }
    let past = [-1.0, 0.0, 3.0, 3.01, 1e300, f64::NAN].map(|t| short.is_past_end(t));
    assert_eq!(past, [false, false, false, true, true, false]);
    // The race time stands still with the car.
    let times = [0.0, 2.9, 3.0, 9.0, 1e300, f64::NAN].map(|t| short.race_time_raw(t) / TICK);
    assert_eq!(times, [0, 2, 3, 3, 3, 0]);
    let mut damaged = four.clone();
    damaged.extend([0x40, 0]);
    let damaged = with(10, &damaged);
    assert!(damaged.end().is_damaged() && !damaged.reaches_finish_time());
    assert_eq!(damaged.race_time_raw(8.0), 3 * TICK);

    let none = stream(&[]);
    assert_eq!((none.last_tick(), none.race_time_raw(5.0)), (0.0, 0));
    assert!(none.is_past_end(0.0) && !none.reaches_finish_time());
}

/// `up` in the first record, `to` in the second, forward along +z, the car on the spot.
fn turning(up: [i32; 3], to: [i32; 3]) -> Ghost {
    let mut w = RecordWriter::default();
    let mut bytes = Vec::new();
    for up in [up, to] {
        let mut matrix = Mtx43::IDENTITY;
        matrix.m[1] = up;
        matrix.m[3] = [0, 0, 0x8000];
        let car = CarSample {
            matrix,
            steering: 0,
            body_roll: 0,
            compression: [0; 4],
        };
        bytes.extend_from_slice(w.write(&car, true).as_bytes());
    }
    let g = stream(&[bytes]);
    assert_eq!((g.end(), g.records().len()), (&StreamEnd::Declared, 2));
    g
}

/// How far a matrix is from collapsing: the volume its rows span, 1 for a rotation.
fn volume(m: &Mtx43) -> f64 {
    let [a, b, c, _] = m.to_f64();
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
        + a[2] * (b[0] * c[1] - b[1] * c[0])
}

#[test]
fn large_turns_are_jumps() {
    let up = [0, 4096, 0];
    // Upside down in one valid record without moving: halfway the row would be 0 and all axes the same.
    let g = turning(up, [0, -4096, 0]);
    assert!(g.is_jump(1));
    for t in [0.25, 0.5, 0.75] {
        assert_eq!(g.pose_at(t, Interpolation::Linear), g.pose(0));
    }
    // Both sides of 2048 raw.
    let near = turning(up, [1980, 3586, 0]);
    assert!(!near.is_jump(1));
    let half = near.pose_at(0.5, Interpolation::Linear).unwrap().matrix;
    assert!((1000..1100).contains(&half.m[1][0]), "{half:?}");
    assert!(volume(&half) > 0.99);
    assert!(turning(up, [1990, 3580, 0]).is_jump(1));

    // The forward row counts as well: a turn on the spot.
    let mut back = absolute([0, 0, 0x8000]);
    back.extend(shorts(0x02, &[0, 0, -8192]));
    assert!(stream(&[back]).is_jump(1));
}

#[test]
fn axes_must_stay_at_right_angles() {
    // One row in a record; |up . forward| / 4096 is its z (for up) or y (for forward), scaled by a length of 1.
    for (z, want) in [
        (256, None),
        (-256, None),
        (257, Some(StopReason::RowAngle)),
        (-257, Some(StopReason::RowAngle)),
    ] {
        assert_eq!(verdict(&[], shorts(0x01, &[0, 0, z])), want, "up {z}");
        assert_eq!(verdict(&[], shorts(0x02, &[0, z, 0])), want, "forward {z}");
    }
    // Up tipped onto forward in ten steps, each valid on its own: refused long before the axes meet.
    let mut steps = Vec::new();
    let mut up = [0i16, 4096, 0];
    for k in 1..=10 {
        let (s, c) = (f64::from(k) * std::f64::consts::FRAC_PI_2 / 10.0).sin_cos();
        let to = [0, (c * 4096.0).round() as i16, (s * 4096.0).round() as i16];
        steps.push(shorts(0x01, &[0, to[1] - up[1], to[2] - up[2]]));
        up = to;
    }
    let g = stream(&steps);
    let stop = g.end().stop().unwrap();
    assert_eq!((stop.record, stop.reason), (0, StopReason::RowAngle));
}

#[test]
fn wheels_can_roll_with_the_road() {
    let radius = [0x1000, 0x2000, 0x800, 0x1000];
    // A quarter turn is pi / 2 of the first wheel's radius of 1 u.
    let q = std::f64::consts::FRAC_PI_2;
    let turned = roll_wheels(q, radius);
    assert_eq!(turned, [6433, 3216, 12867, 6433]);
    // Forwards, and once round is where it began.
    assert!(roll_wheels(0.1, radius)[0] > 0);
    for turns in [1.0, 1000.0] {
        let again = roll_wheels(4.0 * q * turns + q, radius);
        assert!((again[0] - turned[0]).abs() <= 1, "{again:?}");
    }
    for d in [-1.0, 4.0 * q, 1e300, f64::MIN_POSITIVE, -f64::MIN_POSITIVE] {
        let spin = roll_wheels(d, radius);
        assert!(
            spin.iter().all(|s| (0..fx::TWO_PI).contains(s)),
            "{d} {spin:?}"
        );
    }
    for d in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(roll_wheels(d, radius), [0; 4]);
    }
    assert_eq!(roll_wheels(1.0, [0, -5, i32::MIN, 0x1000]), [0, 0, 0, 4096]);
}

#[test]
fn interpolation_is_linear_and_off_by_default() {
    assert_eq!(Interpolation::default(), Interpolation::Off);
    let mut second = vec![0x01 | 0x08 | 0x40 | 0x04 | 0x80];
    second.extend(
        [-40i16, 0, 0, 1000, 2000]
            .iter()
            .flat_map(|c| c.to_le_bytes()),
    );
    second.extend([40, 20, 10, 20, 30, 40]);
    let g = stream(&[absolute([0, 0, 0x8000]), second, vec![0x40, 0]]);
    assert_eq!(g.records().len(), 3);
    let p = g.pose_at(0.25, Interpolation::Linear).unwrap();
    assert_eq!(p.matrix.m[3], [250, 0, 0x8000 + 500]);
    assert_eq!(p.matrix.m[1], [-10, 4096, 0]);
    assert_eq!((p.steering, p.body_roll), (640, 40));
    assert_eq!(p.compression, [5, 10, 15, 20]);
    assert_eq!(p.spin, [0x6488 - 0x800 - 0x200; 4]);
    // The third record does not move the car, so its wheels stand.
    let still = g.pose_at(1.5, Interpolation::Linear).unwrap();
    assert_eq!(still.spin, g.pose(1).unwrap().spin);
    assert_eq!(still.steering, 1280);
    // Nothing after the last record to go to.
    assert_eq!(g.pose_at(2.5, Interpolation::Linear), g.pose(2));

    // The spin wraps below 0.
    let turning = stream(&[drive([0, 0, 0x8000], &[[0, 100]; 14])]);
    let before = turning.pose(11).unwrap().spin[0];
    assert!(before < 0x800);
    let p = turning.pose_at(11.9, Interpolation::Linear).unwrap();
    assert!(p.spin[0] > 0x6000 && p.spin[0] < 0x6488, "{:?}", p.spin);
}

#[test]
fn jumps_are_not_interpolated() {
    // 4 u is 0x4000 raw: a longer step is a jump whatever its form, and so is every absolute position.
    let start = absolute([0, 0, 0x8000]);
    for (record, jump) in [
        (shorts(0x08, &[0, 0x4000]), false),
        (shorts(0x08, &[0, 0x4001]), true),
        (shorts(0x08, &[0x4000, 100]), true),
        (shorts(0x10, &[0x3000, 0x3000, 0]), true),
        (absolute([0x7FFF, 0, 0x8000]), true),
    ] {
        let g = stream(&[start.clone(), record.clone()]);
        assert_eq!(g.records().len(), 2);
        assert_eq!(g.is_jump(1), jump, "{record:?}");
        let shown = g.pose_at(0.5, Interpolation::Linear);
        assert_eq!(shown == g.pose(0), jump, "{record:?}");
        // A jump is not driven.
        assert_eq!(g.length_u() == 0.0, jump);
        assert_eq!(g.distances_u().len(), 2);
    }
    let g = stream(&[start]);
    assert!(!g.is_jump(0) && !g.is_jump(1) && !g.is_jump(usize::MAX));
}

#[test]
fn speed_is_the_speedometers() {
    // One u per record is 59.83 u/s = 215.4 km/h: cut off, not rounded.
    let g = stream(&[drive(
        [0x5000, 0, 0x8000],
        &[[0, 4096], [-4096, 0], [0, 0x3000]],
    )]);
    assert_eq!(g.speed_raw(0), Some(0));
    assert_eq!(g.speed_raw(1), Some(0x3BD38));
    assert_eq!(g.speed_kmh(1), Some(215));
    assert_eq!(g.speed_kmh(2), Some(215));
    assert_eq!(g.speed_kmh(3), Some(646));
    assert_eq!(g.speed_kmh(4), None);
    assert_eq!(g.distances_u(), [0.0, 1.0, 2.0, 5.0]);
    assert_eq!(g.length_u(), 5.0);
    assert_eq!(g.positions().len(), 4);
    assert_eq!(g.positions().last(), Some([0x4000, 0, 0xC000]));
}

/// The poses fit the car module.
#[test]
fn poses_assemble() {
    let rig = CarRig {
        car: Environment::Desert,
        wheels: [[0x800, 0, 0x1000]; 4],
        radius: [0x400; 4],
        visual_min: 0,
        visual_max: 0x100,
    };
    let g = stream(&[vec![0x84, 100, 0, 50, 100, 255]]);
    let parts = rig
        .assemble(&g.pose(0).unwrap(), PoseSource::Recording)
        .unwrap();
    // Above the car's own limit: a recording is not clamped.
    assert_eq!(
        parts.wheels.map(|w| w.visual_compression),
        [0, 100, 200, 510]
    );
    assert_ne!(parts.body.m[1], Mtx43::IDENTITY.m[1]);
}

// ---- Splits. ----

#[test]
fn splits_of_a_multilap_track() {
    // 3 laps, checkpoints 0 and 1 (driven 1 then 0) and the start line as number 2.
    let table = [30, 20, 40, 70, 60, 80, 110, 100, 0];
    let g = Ghost::decode(&file(120, 3, 3, &table, &[], None)).unwrap();
    assert!(g.is_multilap());
    let cp = |lap, checkpoint| SplitPoint::Checkpoint { lap, checkpoint };
    let end = |lap| SplitPoint::LapEnd { lap };
    let want = [
        (cp(0, 1), 20),
        (cp(0, 0), 30),
        (end(0), 40),
        (cp(1, 1), 60),
        (cp(1, 0), 70),
        (end(1), 80),
        (cp(2, 1), 100),
        (cp(2, 0), 110),
        (SplitPoint::Finish, 120),
    ]
    .map(|(point, time_raw)| Split { point, time_raw });
    assert_eq!(g.splits(), want);
    assert_eq!(g.lap_times(), [40, 40, 40]);
    // `getCheckpointTime`: after crossing the line the lap has moved on.
    assert_eq!(g.checkpoint_time(0, 1), 70);
    assert_eq!(g.checkpoint_time(2, 1), 40);
    assert_eq!(g.checkpoint_time(2, 2), 80);
    assert_eq!(g.checkpoint_time(2, 0), 40);
    assert_eq!(g.checkpoint_time(2, 3), 0);
    for (c, l) in [(3, 2), (0, 3), (9, 9), (u32::MAX, u32::MAX), (0, u32::MAX)] {
        g.checkpoint_time(c, l);
    }
    assert_eq!(g.checkpoint_time(0, 3), 0);
    assert_eq!(g.time_at(cp(0, 2)), None);
    assert_eq!(g.time_at(cp(3, 0)), None);
    assert_eq!(g.time_at(end(2)), None);
    assert_eq!(g.time_at(end(u32::MAX)), None);
}

#[test]
fn splits_of_one_lap_and_of_nothing() {
    let g = Ghost::decode(&file(90, 1, 2, &[50, 40], &[], None)).unwrap();
    assert!(!g.is_multilap());
    let order: Vec<u32> = g.splits().iter().map(|s| s.time_raw).collect();
    assert_eq!(order, [40, 50, 90]);
    assert_eq!(g.lap_times(), [90]);
    assert_eq!(g.time_at(SplitPoint::LapEnd { lap: 0 }), None);
    assert_eq!(g.checkpoint_time(1, 0), 40);
    // Without a table there is still a finish.
    for (laps, cps) in [(0, 0), (u32::MAX, 0), (0, u32::MAX)] {
        let g = Ghost::decode(&file(90, laps, cps, &[], &[], None)).unwrap();
        assert_eq!(g.splits().len(), 1, "{laps} {cps}");
        assert_eq!(g.lap_times(), [90]);
        assert_eq!(g.checkpoint_time(0, 0), 0);
        assert_eq!(g.checkpoint_time(u32::MAX, u32::MAX), 0);
    }
    let g = Ghost::decode(&file(0, 0, 0, &[], &[], None)).unwrap();
    assert_eq!((g.splits(), g.lap_times()), (vec![], vec![]));
}

/// A recording of one lap that never got to its last checkpoint looks like one of a multilap track. The track knows.
#[test]
fn the_track_decides_what_a_lap_end_is() {
    let g = |laps, cps, table: &[u32]| {
        Ghost::decode(&file(
            0,
            laps,
            cps,
            table,
            &drive([0x8000, 0, 0], &[[0, 4096]; 20]),
            None,
        ))
        .unwrap()
    };
    let cp = |checkpoint| SplitPoint::Checkpoint { lap: 0, checkpoint };
    let points = |g: &Ghost| -> Vec<SplitPoint> { g.splits().iter().map(|s| s.point).collect() };
    let one_lap = track(1, false, 40, &[10, 20]);
    let unfinished = g(1, 2, &[50, 0]);
    assert!(unfinished.is_multilap());
    let known = unfinished.clone().with_track(&one_lap).unwrap();
    assert!(!known.is_multilap());
    assert_eq!(points(&known), [cp(0)]);
    // And the other way round: a table whose last entry is set, on a multilap track.
    let laps = track(2, true, 5, &[25]);
    let full = g(2, 2, &[10, 20, 30, 40]);
    assert!(!full.is_multilap());
    assert_eq!(full.time_at(SplitPoint::LapEnd { lap: 0 }), None);
    let known = full.with_track(&laps).unwrap();
    assert_eq!(known.time_at(SplitPoint::LapEnd { lap: 0 }), Some(20));
    // The last lap ends at the finish, whatever the table says.
    assert_eq!(known.time_at(SplitPoint::LapEnd { lap: 1 }), None);
    assert_eq!(known.splits().len(), 3);
    assert!(matches!(
        g(1, 1, &[5]).with_track(&laps),
        Err(GhostError::Mismatch(_))
    ));
}

#[test]
fn differences_read_as_the_hud_shows_them() {
    let show = |a, b| split_difference(a, b).to_string();
    // Half a second; hundredths are cut off.
    assert_eq!(show(0x5000, 0x5800), "-0:00.50");
    assert_eq!(show(0x5800, 0x5000), "+0:00.50");
    assert_eq!(show(0x5000 + 81, 0x5000), "+0:00.01");
    assert_eq!(show(0x5000, 0x5000), "-0:00.00");
    assert!(split_difference(7, 7).is_ahead());
    assert_eq!(split_difference(0, u32::MAX).raw, 1);
    show(1 << 31, 0);

    let a = Ghost::decode(&file(90, 1, 2, &[50, 40], &[], None)).unwrap();
    let b = Ghost::decode(&file(95, 1, 2, &[45, 0x40], &[], None)).unwrap();
    let c = compare_splits(&a, &b).unwrap();
    let raw: Vec<i32> = c.iter().map(|c| c.difference.raw).collect();
    assert_eq!(raw, [40 - 0x40, 5, -5]);
    assert_eq!(c[2].point, SplitPoint::Finish);
    let other = Ghost::decode(&file(90, 2, 1, &[50, 40], &[], None)).unwrap();
    assert!(matches!(
        compare_splits(&a, &other),
        Err(GhostError::Mismatch(_))
    ));
}

// ---- The race rules on a track made by hand. ----

fn piece(roles: Vec<Role>) -> PlacedPiece {
    PlacedPiece {
        file_index: 0,
        row: 0,
        id: 1,
        rotation: 0,
        cell: [0; 3],
        position: [0; 3],
        grid_pos: [0; 3],
        shape_id: 0,
        raised: false,
        model: String::new(),
        low_model: None,
        instead_of: None,
        matrix: Mtx43::IDENTITY,
        pillar_layers: false,
        pillars: Vec::new(),
        pillar_rebuilds: 0,
        footprint_cells: Vec::new(),
        pillar_cells: Vec::new(),
        cells_over_57: Vec::new(),
        dup: DupIndex {
            index: 0,
            outcome: DupOutcome::Unique,
            same_id: 1,
            seen: [false; 9],
            phantom: PhantomRead::default(),
        },
        collision_name: None,
        kind: 0,
        wears: None,
        is_on_raised_shape: false,
        roles,
        checkpoint_number: None,
    }
}

/// A gate 16 u wide and 8 u high across +z at `z` u.
fn gate(kind: TriggerKind, z: i32) -> TriggerBox {
    let mut matrix = Mtx43::IDENTITY;
    matrix.m[0][0] = 16 << 12;
    matrix.m[1][1] = 8 << 12;
    matrix.m[3] = [0, 0, z << 12];
    TriggerBox {
        kind,
        name: String::new(),
        piece: 0,
        matrix,
    }
}

/// A Stadium track of the given laps: the finish at z = `finish`, checkpoints at `cps`.
fn track(laps: u8, multilap: bool, finish: i32, cps: &[i32]) -> Track {
    let mut triggers = vec![gate(TriggerKind::Finish, finish)];
    for (n, z) in cps.iter().enumerate() {
        triggers.push(gate(TriggerKind::Checkpoint { number: n as u8 }, *z));
    }
    let start = if multilap {
        Role::Multilap
    } else {
        Role::Start
    };
    Track {
        source: TrackSource::parse("sta/practice/0").unwrap(),
        path: String::new(),
        table: TrackTable {
            rows: Vec::new(),
            environment: Environment::Stadium,
            has_environment_row: true,
            time_of_day: TimeOfDay::Day,
            has_time_of_day_row: true,
            author_time: None,
            author_name: None,
            lap_count: laps,
            has_lap_count_row: true,
            pieces: Vec::new(),
        },
        placement: Placement {
            environment: Environment::Stadium,
            pieces: vec![piece(vec![start])],
            grid: Grid::default(),
            start: Some(0),
            finish: vec![0],
            checkpoints: Vec::new(),
            checkpoint_count: cps.len() as u8 + u8::from(multilap),
            triggers,
            overlaps: Vec::new(),
            phantom_word: 0,
            index0_has_same_id_neighbour: false,
            own: Default::default(),
        },
        start: None,
        medals: Medals::None,
    }
}

/// A ghost at x = 0 that stands at each of these z (u) in turn.
fn at(z: &[i32], laps: u32, cps: u32) -> Ghost {
    let places: Vec<[i32; 3]> = z.iter().map(|z| [0, 0, z << 12]).collect();
    at_places(&places, laps, cps)
}

/// A ghost at each of these places (fx32 raw) in turn.
fn at_places(places: &[[i32; 3]], laps: u32, cps: u32) -> Ghost {
    let mut w = RecordWriter::default();
    let mut bytes = Vec::new();
    for place in places {
        let mut matrix = Mtx43::IDENTITY;
        matrix.m[3] = *place;
        let car = CarSample {
            matrix,
            steering: 0,
            body_roll: 0,
            compression: [0; 4],
        };
        bytes.extend_from_slice(w.write(&car, true).as_bytes());
    }
    let table: Vec<u32> = (1..=laps * cps).map(|i| i * TICK as u32).collect();
    let finish = 50 * TICK as u32;
    Ghost::decode(&file(finish, laps, cps, &table, &bytes, None)).unwrap()
}

fn passed(g: &Ghost, t: &Track) -> Vec<(SplitPoint, usize)> {
    let run = run_track(g, t).unwrap();
    run.crossings.iter().map(|c| (c.point, c.record)).collect()
}

#[test]
fn one_lap_needs_every_checkpoint() {
    use SplitPoint::{Checkpoint, Finish};
    let t = track(1, false, 40, &[10, 20]);
    let ahead: Vec<i32> = (0..40).collect();
    // Tested 3 u ahead: the point is past z = 10 for the first time when the car is at 8.
    let run = passed(&at(&ahead, 1, 2), &t);
    let cp = |checkpoint| Checkpoint { lap: 0, checkpoint };
    // On the plane counts as a side of its own, so the crossing is seen there: at 7, 17 and 37.
    assert_eq!(run, [(cp(0), 7), (cp(1), 17), (Finish, 37)]);
    let r = run_track(&at(&ahead, 1, 2), &t).unwrap();
    assert_eq!(r.finish().unwrap().record, 37);
    assert_eq!(r.clock_ahead_ticks(), Some(50 - 37));
    assert_eq!(r.crossings[0].time_raw, Some(TICK as u32));
    assert_eq!(r.crossings[0].clock_ahead_ticks(), Some(1 - 7));

    // A start behind the first checkpoint: it is never passed, so the finish does not count.
    let g = at(&(12..60).collect::<Vec<_>>(), 1, 2);
    let r = run_track(&g, &t).unwrap();
    assert_eq!(r.crossings.len(), 1);
    assert_eq!(r.finish(), None);
}

#[test]
fn laps_are_counted_at_the_line() {
    use SplitPoint::{Checkpoint, Finish, LapEnd};
    // Back and forth: the line at 5, one checkpoint at 25, both passed forwards and backwards.
    let t = track(2, true, 5, &[25]);
    let there: Vec<i32> = (0..30).collect();
    let back: Vec<i32> = (0..30).rev().collect();
    let z = [there.clone(), back.clone(), there, back].concat();
    let run = passed(&at(&z, 2, 2), &t);
    let points: Vec<SplitPoint> = run.iter().map(|c| c.0).collect();
    let cp = |lap| Checkpoint { lap, checkpoint: 0 };
    // Forwards over the line at first: only leaves the start.
    assert_eq!(points, [cp(0), LapEnd { lap: 0 }, cp(1), Finish]);
    assert!(run.is_sorted_by_key(|c| c.1));

    // The table's last entry is set here, so the file alone does not look like a multilap track's. The track decides.
    let g = at(&z, 2, 2);
    assert!(!g.is_multilap());
    let run = run_track(&g, &t).unwrap();
    assert_eq!(run.crossings[1].point, LapEnd { lap: 0 });
    assert_eq!(run.crossings[1].time_raw, Some(2 * TICK as u32));

    // Two checkpoints, one of them out of reach: no lap is ever counted.
    let t = track(2, true, 5, &[25, 500]);
    let run = passed(&at(&z, 2, 3), &t);
    assert_eq!(run.len(), 1);
}

/// The game records anew on which side of each trigger the car stands when it is put back on a checkpoint.
#[test]
fn a_jump_does_not_pass_a_gate() {
    use SplitPoint::{Checkpoint, Finish};
    let t = track(1, false, 40, &[10]);
    let cp = Checkpoint {
        lap: 0,
        checkpoint: 0,
    };
    // From 2 to 12: 3 u ahead of the car is well inside the gate's radius, on its other side.
    let over: Vec<i32> = (0..3).chain(12..50).collect();
    let g = at(&over, 1, 1);
    assert!(g.is_jump(3));
    assert_eq!(passed(&g, &t), []);
    // In steps of 4 u, the longest that are driven, the same gate counts.
    let steps: Vec<i32> = (0..12).map(|k| 4 * k).collect();
    assert_eq!(passed(&at(&steps, 1, 1), &t).len(), 2);
    // Thrown back before the gate, the car can still drive through it; the jump itself is no movement.
    let back: Vec<i32> = (12..20).chain(0..45).collect();
    assert_eq!(passed(&at(&back, 1, 1), &t), [(cp, 15), (Finish, 45)]);
}

/// A car put back 2 u before a checkpoint it has not passed: nothing is tested at the jump's own record. The game's test in that update
/// goes along the car's first step, which is the next record (`docs/oracle.md`, M6, checks this order with the game's code).
#[test]
fn a_return_within_the_look_ahead_of_an_armed_checkpoint() {
    let t = track(1, false, 100, &[10]);
    let cp = SplitPoint::Checkpoint {
        lap: 0,
        checkpoint: 0,
    };
    let u = |z: i32| [0, 0, z << 12];
    let back = u(8);
    // Record 3 is the jump. What follows it, and where the checkpoint counts.
    let after = |rest: &[[i32; 3]]| {
        let places = [&[u(0), u(1), u(2), back], rest].concat();
        let g = at_places(&places, 1, 1);
        assert!(g.is_jump(3) && !g.is_jump(4));
        passed(&g, &t)
    };
    // It sinks onto its springs, so it looks down, then drives away from the checkpoint.
    let sunk = [0, -100, 8 << 12];
    assert_eq!(after(&[sunk, u(7), u(6), u(5)]), []);
    // It sinks and stands: a car that does not move looks towards +z.
    assert_eq!(after(&[sunk, sunk, sunk]), [(cp, 5)]);
    // Its first step goes forwards.
    assert_eq!(after(&[[0, 0, (8 << 12) + 100], u(9)]), [(cp, 4)]);
    // Nothing after the jump: the recording ends before the game's next test.
    assert_eq!(after(&[]), []);
}

/// Record 0 is tested along the step from the start matrix, or towards +z when there is none.
#[test]
fn record_0_is_tested_from_the_start_matrix() {
    use tmds_core::tracks::{Drop, Start, StartPoint};
    let cp = SplitPoint::Checkpoint {
        lap: 0,
        checkpoint: 0,
    };
    let first = [0, 0, 0];
    // The checkpoint 2 u in front, or 2 u behind; then the car leaves sideways.
    let run = |z: i32, from: Option<[i32; 3]>| {
        let mut t = track(1, false, 100, &[z]);
        t.start = from.map(|place| {
            let mut matrix = Mtx43::IDENTITY;
            matrix.m[3] = place;
            Start {
                point: StartPoint {
                    piece: 0,
                    piece_position: place,
                    offset: [0; 3],
                    rotated_offset: [0; 3],
                    point: place,
                    direction: [0, 0, 0x1000],
                },
                bodies: Vec::new(),
                drop: Drop {
                    point: place,
                    hit: None,
                },
                matrix,
                camera: None,
            }
        });
        passed(&at_places(&[first, [0x2000, 0, 0]], 1, 1), &t)
    };
    for from in [None, Some(first)] {
        assert_eq!(run(2, from), [(cp, 0)], "not moved: +z");
        assert_eq!(run(-2, from), []);
    }
    let step = |v: [i32; 3]| Some(v.map(|c| -c));
    assert_eq!(run(2, step([0, 0, 100])), [(cp, 0)]);
    assert_eq!(run(2, step([0, 0, -100])), []);
    assert_eq!(run(-2, step([0, 0, -100])), [(cp, 0)]);
    assert_eq!(run(2, step([0, -100, 0])), [], "onto its springs");
}

#[test]
fn a_ghost_of_another_track_is_refused() {
    let t = track(1, false, 40, &[10, 20]);
    for (laps, cps) in [(1, 1), (2, 2), (0, 0)] {
        let e = run_track(&at(&[0, 1], laps, cps), &t).unwrap_err();
        assert!(e.to_string().contains("sta/practice/0"), "{e}");
    }
    // A hand-made track whose start is not one of its pieces, and triggers without a size.
    let mut odd = track(1, false, 40, &[10, 20]);
    odd.placement.start = Some(99);
    for t in &mut odd.placement.triggers {
        t.matrix = Mtx43 {
            m: [[i32::MIN; 3], [0; 3], [i32::MAX; 3], [i32::MIN; 3]],
        };
    }
    let _ = run_track(&at(&(0..50).collect::<Vec<_>>(), 1, 2), &odd);
    assert_eq!(passed(&at(&[], 1, 2), &t), []);
}

// ---- Hostile files. ----

/// What must hold for any file that decodes.
fn check(bytes: &[u8]) -> Option<Ghost> {
    let g = Ghost::decode(bytes).ok()?;
    let rig = CarRig {
        car: Environment::Desert,
        wheels: [[0x800, 0, 0x1000]; 4],
        radius: [0x400; 4],
        visual_min: 0,
        visual_max: 0x100,
    };
    assert_eq!(
        g.stream_offset() + g.stream_len() + g.leftover_bytes(),
        bytes.len()
    );
    assert!(g.stream_len() <= g.header().declared_size as usize);
    assert!(g.records().len() <= g.stream_len());
    match g.end().stop() {
        None => assert_eq!(g.stream_len(), g.header().declared_size as usize),
        Some(s) => assert_eq!((s.record, s.offset), (g.records().len(), g.stream_len())),
    }
    for i in 0..g.records().len() {
        let p = g.pose_at(i as f64 + 0.5, Interpolation::Linear).unwrap();
        assert!((0..fx::TWO_PI).contains(&p.spin[0]));
        g.speed_kmh(i).unwrap();
        // No valid file makes the car collapse, on a record or between two.
        for m in [g.pose(i).unwrap().matrix, p.matrix] {
            assert!(volume(&m) > 0.9, "{i}: {m:?}");
        }
        rig.assemble(&p, PoseSource::Recording).unwrap();
    }
    g.last_tick();
    g.reaches_finish_time();
    g.length_u();
    g.missing_bytes();
    g.splits();
    g.lap_times();
    g.race_time_raw(1e9);
    Some(g)
}

fn sample() -> Vec<u8> {
    let mut s = drive([0x10_0000, 0x500, 0x10_0000], &[[100, 300]; 20]);
    s.extend([0x44, 9, 200, 0x80, 1, 2, 3, 4]);
    s.extend(shorts(0x03, &[30, 0, 1, 2, -30, 1]));
    s.extend(shorts(0x10, &[5, 60, 7]));
    file(15 * TICK as u32, 2, 2, &[300, 400, 700, 0], &s, None)
}

#[test]
fn truncated_at_every_length() {
    let whole = sample();
    let full = check(&whole).unwrap();
    assert_eq!(full.end(), &StreamEnd::Declared);
    assert_eq!(full.records().len(), 25);
    let mut decoded = 0;
    for n in 0..whole.len() {
        let e = Ghost::decode(&whole[..n]);
        if n < 20 {
            assert!(matches!(e, Err(GhostError::Truncated { needed: 20, .. })));
        } else if n < 36 {
            assert!(matches!(e, Err(GhostError::TableSize { .. })), "{n}");
        } else {
            let g = check(&whole[..n]).unwrap();
            let stop = g.end().stop().unwrap();
            assert_eq!(stop.reason, StopReason::CutOff);
            assert_eq!(g.end().is_damaged(), g.records().len() <= 15, "{n}");
            assert_eq!(g.missing_bytes(), whole.len() - n);
            assert_eq!(g.records(), &full.records()[..g.records().len()]);
            decoded += 1;
        }
    }
    assert_eq!(decoded, whole.len() - 36);
}

#[test]
fn hostile_headers() {
    for v in [0, 3, 5, u32::MAX] {
        let mut f = sample();
        f[..4].copy_from_slice(&v.to_le_bytes());
        assert_eq!(Ghost::decode(&f), Err(GhostError::Version(v)));
    }
    for (laps, cps) in [
        (u32::MAX, u32::MAX),
        (1 << 16, 1 << 16),
        (1 << 31, 2),
        (1 << 30, 4),
        (1, 1000),
        (3, 2),
    ] {
        let mut f = file(0, laps, cps, &[], &[], None);
        f.extend([1; 20]);
        let e = Ghost::decode(&f).unwrap_err();
        assert!(matches!(e, GhostError::TableSize { len: 40, .. }), "{e}");
    }
    let g = check(&file(u32::MAX, 0, 0, &[], &[0, 0], Some(u32::MAX))).unwrap();
    assert_eq!((g.records().len(), g.leftover_bytes()), (2, 0));
    assert_eq!(g.missing_bytes(), u32::MAX as usize - 2);
    assert!(g.end().is_damaged());
}

#[test]
fn the_number_of_records_is_limited() {
    let f = file(0, 0, 0, &[], &vec![0; MAX_RECORDS], None);
    assert_eq!(Ghost::decode(&f).unwrap().records().len(), MAX_RECORDS);
    let f = file(0, 0, 0, &[], &vec![0; MAX_RECORDS + 1], None);
    assert!(matches!(
        Ghost::decode(&f),
        Err(GhostError::Limit {
            limit: MAX_RECORDS,
            ..
        })
    ));
}

#[test]
fn random_bytes_and_mutations() {
    let mut rng = Rng::new(99);
    let whole = sample();
    let (mut decoded, mut stopped) = (0, 0);
    for _ in 0..20_000 {
        let mut f = whole.clone();
        for _ in 0..1 + rng.below(4) {
            let i = rng.below(f.len());
            f[i] = rng.next_u64() as u8;
        }
        if let Some(g) = check(&f) {
            decoded += 1;
            stopped += usize::from(g.end().stop().is_some());
        }
    }
    assert!(decoded > 10_000 && stopped > 5_000, "{decoded} {stopped}");
    for _ in 0..5_000 {
        let n = rng.below(400);
        let body: Vec<u8> = (0..n).map(|_| rng.next_u64() as u8).collect();
        check(&file(rng.next_u64() as u32, 0, 0, &[], &body, None)).unwrap();
        // The reader on its own takes anything, without the check: extreme values wrap.
        let (mut s, mut rest) = (GhostState::default(), &body[..]);
        while let Some(r) = RawRecord::parse(rest) {
            s.apply(&r);
            s.matrix();
            rest = &rest[r.len..];
        }
        let mut wild = || rng.next_u64() as i32;
        let car = CarSample {
            matrix: Mtx43 {
                m: std::array::from_fn(|_| std::array::from_fn(|_| wild())),
            },
            steering: wild(),
            body_roll: wild(),
            compression: std::array::from_fn(|_| wild()),
        };
        RecordWriter::resuming(&s).write(&car, true);
    }
}

/// Drives with valid records and extreme positions, turns and headers, through the track's triggers and the car's assembly.
#[test]
fn extreme_drives_through_a_track() {
    let mut rng = Rng::new(5);
    let tracks = [
        (track(1, false, 40, &[10, 20]), 1, 2),
        (track(3, true, 5, &[25, 12]), 3, 3),
    ];
    let edges = [
        i32::MIN,
        i32::MIN + 1,
        -0x8000,
        -1,
        0,
        1,
        0x7FFF,
        i32::MAX - 1,
        i32::MAX,
    ];
    let (mut runs, mut crossed, mut records) = (0, 0, 0);
    for n in 0..4_000 {
        let (track, laps, cps) = &tracks[n % 2];
        let mut w = RecordWriter::default();
        let (mut p, mut yaw, mut stream) = ([0i32; 3], 0, Vec::new());
        for _ in 0..40 {
            match rng.below(8) {
                0 => p = std::array::from_fn(|_| edges[rng.below(edges.len())]),
                1 => p = std::array::from_fn(|_| rng.next_u64() as i32),
                2 => p = [0, 0, rng.below(50 << 12) as i32],
                // Mostly driving on, so that gates are passed.
                _ => p[2] = p[2].wrapping_add(rng.below(4 << 12) as i32),
            }
            if rng.below(6) == 0 {
                yaw = rng.below(0x6488) as i32;
            }
            let (s, c) = fx::sin_cos_folded(yaw).unwrap();
            let mut matrix = Mtx43::rot_y(s, c);
            matrix.m[3] = p;
            let car = CarSample {
                matrix,
                steering: rng.next_u64() as i32 >> 19,
                body_roll: rng.next_u64() as i32,
                compression: std::array::from_fn(|_| rng.next_u64() as i32),
            };
            stream.extend_from_slice(w.write(&car, true).as_bytes());
        }
        let table: Vec<u32> = (0..laps * cps).map(|_| rng.next_u64() as u32).collect();
        let mut f = file(rng.next_u64() as u32, *laps, *cps, &table, &stream, None);
        // Half of them with a few bytes changed behind the header.
        if rng.below(2) == 0 {
            for _ in 0..1 + rng.below(3) {
                let i = 20 + rng.below(f.len() - 20);
                f[i] = rng.next_u64() as u8;
            }
        }
        let g = check(&f).unwrap().with_track(track).unwrap();
        let run = run_track(&g, track).unwrap();
        run.clock_ahead_ticks();
        assert!(run.crossings.is_sorted_by_key(|c| c.record));
        assert!(run.crossings.iter().all(|c| !g.is_jump(c.record)));
        runs += 1;
        crossed += usize::from(!run.crossings.is_empty());
        records += g.records().len();
    }
    assert_eq!(runs, 4_000);
    assert!(crossed > 500 && records > 80_000, "{crossed} {records}");
}
