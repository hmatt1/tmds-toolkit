//! Ghost corpus tests against the user's own ROM: the 270 medal ghosts and the census of `docs/formats/ghosts.md` 3 and
//! 7. Ignored by default; run with
//! `TMDS_ROM=<rom> cargo test -p tmds-core --test ghosts_corpus -- --include-ignored`. When included and `TMDS_ROM` is
//! missing they fail, never pass. No value read from the ROM is written into this file except the counts and anomalies
//! the spec states; the values themselves are covered by the SHA-1 of texts generated from the ROM.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use tmds_core::cars::{CarLibrary, PoseSource, RECORDED_COMPRESSION_CAP};
use tmds_core::ghosts::{
    CarSample, Ghost, Interpolation, MAX_INTERPOLATED_TURN, MAX_ROW_DOT, Medal, MedalGhost,
    RawRecord, RecordWriter, SplitPoint, Stop, StopReason, StreamEnd, TICK, TrackRun,
    compare_splits, flags, load_ghost, load_medals, run_track,
};
use tmds_core::pieces::Environment;
use tmds_core::rom::{Rom, sha1_hex};
use tmds_core::tracks::{HudTime, Medals, PlaceOptions, Track, TrackLibrary, TrackSource, fx};
use tmds_core::vfs::Vfs;

/// SHA-1 of [`census_text`]. When it was pinned the text was byte for byte what a separate Python decoder (the one the
/// spec was written with) made of the same files.
const CENSUS_SHA1: &str = "711e853ec4d20658b00c89d813e606d2c1dac896";
/// SHA-1 of [`pose_text`], checked the same way with a second Python version of the pose and speed arithmetic.
const POSES_SHA1: &str = "170453bfe23597a51d9abb316ca910856286cbdf";
/// SHA-1 of [`run_text`].
const RUNS_SHA1: &str = "0286f28a3300450b9d9dcfaad7c9cc54f59083fc";

fn rom() -> &'static Rom<'static> {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    static ROM: OnceLock<Rom<'static>> = OnceLock::new();
    let bytes = BYTES.get_or_init(|| {
        let path = std::env::var_os("TMDS_ROM")
            .filter(|v| !v.is_empty())
            .expect("TMDS_ROM is not set: corpus tests need the ROM; see docs/development.md");
        std::fs::read(&path).unwrap_or_else(|e| panic!("reading TMDS_ROM {path:?}: {e}"))
    });
    ROM.get_or_init(|| Rom::open(bytes).expect("TMDS_ROM is the supported ROM"))
}

fn vfs() -> Vfs<'static> {
    Vfs::from_rom(rom()).expect("VFS")
}

struct Loaded {
    id: MedalGhost,
    /// `sta/practice/0 gold`.
    name: String,
    file: Vec<u8>,
    ghost: Ghost,
}

impl Loaded {
    fn env(&self) -> usize {
        self.id.source.folder_environment.expect("a race").index()
    }
}

/// All 270, in track order.
fn ghosts() -> &'static [Loaded] {
    static G: OnceLock<Vec<Loaded>> = OnceLock::new();
    G.get_or_init(|| {
        let vfs = vfs();
        let v: Vec<Loaded> = MedalGhost::all()
            .into_iter()
            .map(|id| Loaded {
                id,
                name: id.name(),
                file: vfs.read_path(&id.path().unwrap()).unwrap().into_owned(),
                ghost: load_ghost(&vfs, &id).unwrap_or_else(|e| panic!("{}: {e}", id.name())),
            })
            .collect();
        assert_eq!(v.len(), 270);
        v
    })
}

/// The 90 races, by name.
fn tracks() -> &'static BTreeMap<String, Track> {
    static T: OnceLock<BTreeMap<String, Track>> = OnceLock::new();
    T.get_or_init(|| {
        let vfs = vfs();
        let lib = TrackLibrary::from_rom(rom(), &vfs).unwrap();
        let v: BTreeMap<String, Track> = TrackSource::all()
            .iter()
            .filter(|s| s.ghost_paths().is_some())
            .map(|s| {
                let t = lib.load(&vfs, s, PlaceOptions::default()).unwrap();
                (s.name(), t)
            })
            .collect();
        assert_eq!(v.len(), 90);
        v
    })
}

fn run(g: &Loaded) -> TrackRun {
    run_track(&g.ghost, &tracks()[&g.id.source.name()])
        .unwrap_or_else(|e| panic!("{}: {e}", g.name))
}

/// Fails with the generated text when its SHA-1 is not the pinned one.
fn assert_pinned(what: &str, text: &str, want: &str) {
    let got = sha1_hex(text.as_bytes());
    assert!(
        got == want,
        "{what}: SHA-1 {got}, pinned {want}. To find the changed line, diff the text below against what this test \
         prints on the last passing commit (change the pinned hash there to make it print).\n{text}"
    );
}

fn list<T: ToString>(v: &[T]) -> String {
    let v: Vec<String> = v.iter().map(T::to_string).collect();
    v.join(",")
}

/// Per ghost: name; file size; header; records, stream bytes, leftovers, missing bytes; the table; SHA-1 over each
/// record's flag byte and carried state.
fn census_text() -> String {
    ghosts()
        .iter()
        .map(|g| {
            let h = g.ghost.header();
            let mut state = Vec::new();
            for r in g.ghost.records() {
                let s = r.state();
                state.push(r.flags());
                for c in s.packed.m[1].iter().chain(&s.packed.m[2]) {
                    state.extend(i16::try_from(*c).unwrap().to_le_bytes());
                }
                state.extend(s.packed.m[3].iter().flat_map(|c| c.to_le_bytes()));
                state.extend(s.steering.to_le_bytes());
                state.extend(s.lean.to_le_bytes());
                state.extend(s.compressions);
            }
            format!(
                "{} {} {} {} {} {} {} {} {} {} [{}] {}\n",
                g.name,
                g.file.len(),
                h.finish_time,
                h.declared_size,
                h.lap_count,
                h.checkpoint_count,
                g.ghost.records().len(),
                g.ghost.stream_len(),
                g.ghost.leftover_bytes(),
                g.ghost.missing_bytes(),
                list(g.ghost.checkpoint_times()),
                sha1_hex(&state)
            )
        })
        .collect()
}

/// Per ghost: name; SHA-1 over each record's shown matrix, lean, steering, wheel angle, compressions and speed (raw and
/// km/h), all i32.
fn pose_text() -> String {
    ghosts()
        .iter()
        .map(|g| {
            let mut out = Vec::new();
            for i in 0..g.ghost.records().len() {
                let p = g.ghost.pose(i).unwrap();
                assert_eq!(p.spin, [p.spin[0]; 4]);
                let speed = [g.ghost.speed_raw(i).unwrap(), g.ghost.speed_kmh(i).unwrap()];
                for v in p
                    .matrix
                    .m
                    .concat()
                    .iter()
                    .chain(&[p.body_roll, p.steering, p.spin[0]])
                    .chain(&p.compression)
                    .chain(&speed)
                {
                    out.extend(v.to_le_bytes());
                }
            }
            format!("{} {}\n", g.name, sha1_hex(&out))
        })
        .collect()
}

fn point_text(p: SplitPoint) -> String {
    match p {
        SplitPoint::Checkpoint { lap, checkpoint } => format!("{lap}.cp{checkpoint}"),
        SplitPoint::LapEnd { lap } => format!("{lap}.end"),
        SplitPoint::Finish => "finish".into(),
    }
}

/// Per ghost: name and every crossing with its record.
fn run_text() -> String {
    ghosts()
        .iter()
        .map(|g| {
            let c: Vec<String> = run(g)
                .crossings
                .iter()
                .map(|c| format!("{}@{}", point_text(c.point), c.record))
                .collect();
            format!("{} {}\n", g.name, c.join(" "))
        })
        .collect()
}

const DAMAGED: &str = "ral/extreme/0 silver";

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_byte_is_accounted_for() {
    let mut ends = BTreeMap::new();
    let (mut records, mut exact, mut longer, mut shorter) = (0, 0, 0, 0);
    let mut smallest = u64::MAX;
    for g in ghosts() {
        let gh = &g.ghost;
        let h = gh.header();
        let table = 4 * (h.lap_count * h.checkpoint_count) as usize;
        assert_eq!(gh.stream_offset(), 20 + table);
        assert_eq!(
            gh.stream_offset() + gh.stream_len() + gh.leftover_bytes(),
            g.file.len(),
            "{}",
            g.name
        );
        let after_header = g.file.len() - gh.stream_offset();
        match after_header.cmp(&(h.declared_size as usize)) {
            std::cmp::Ordering::Less => shorter += 1,
            std::cmp::Ordering::Equal => exact += 1,
            std::cmp::Ordering::Greater => longer += 1,
        }
        match gh.end().stop() {
            None => assert_eq!(gh.stream_len(), h.declared_size as usize),
            Some(s) => {
                assert_eq!((s.record, s.offset), (gh.records().len(), gh.stream_len()));
                ends.insert(g.name.as_str(), *gh.end());
            }
        }

        // The whole stream again, from the shown values only, by one writer that runs through.
        let stream = &g.file[gh.stream_offset()..][..gh.stream_len()];
        let mut writer = RecordWriter::default();
        let mut again = Vec::with_capacity(stream.len());
        for r in gh.records() {
            let s = r.state();
            let car = CarSample {
                matrix: s.packed,
                steering: s.steering_raw(),
                body_roll: s.lean_raw(),
                compression: r.pose().compression,
            };
            let bytes = writer.write(&car, true);
            assert_eq!(bytes.as_bytes()[0], r.flags());
            again.extend_from_slice(bytes.as_bytes());
        }
        assert!(again == stream, "{}: re-encoding differs", g.name);

        // And the raw records tile it.
        let mut at = 0;
        for r in gh.records() {
            let raw = RawRecord::parse(&stream[at..]).unwrap();
            assert_eq!(raw.flags, r.flags());
            for d in [raw.up, raw.forward].into_iter().flatten() {
                let sum = d.iter().map(|&c| u64::from(c.unsigned_abs()).pow(2)).sum();
                smallest = smallest.min(sum);
            }
            at += raw.len;
            records += 1;
        }
        assert_eq!(at, stream.len());
    }
    assert_eq!((longer, exact, shorter), (257, 11, 2));
    assert_eq!(records, 815_020);
    assert_eq!(smallest, 241);
    // 3.5: the leftovers of sta/practice/0 gold pass everything but the row test for a few records.
    let (bytes, rows) = (StopReason::NotAsWritten, StopReason::RowLength);
    let stop = |record, offset, reason| Stop {
        record,
        offset,
        reason,
    };
    assert_eq!(
        ends,
        BTreeMap::from([
            (DAMAGED, StreamEnd::Damaged(stop(1736, 30_430, bytes))),
            (
                "sta/practice/0 gold",
                StreamEnd::CheckStopped(stop(1155, 19_330, rows))
            ),
            (
                "sta/practice/4 gold",
                StreamEnd::CheckStopped(stop(1688, 29_069, bytes))
            ),
        ])
    );
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn census() {
    assert_pinned("census", &census_text(), CENSUS_SHA1);

    let mut bits = [0; 8];
    let mut distinct = BTreeSet::new();
    let (mut records, mut empty, mut capped, mut detail) = (0, 0, 0, 0);
    let (mut min_len, mut max_len, mut bytes) = (usize::MAX, 0, 0);
    let (mut row_step, mut move_step) = ([0; 2], [0; 2]);
    let (mut steering, mut lean, mut squeeze) = ([0; 2], [[0; 2]; 3], [255; 3]);
    let mut lengths = [i32::MAX, 0];
    let mut dot: i64 = 0;
    let mut absolute_later = 0;
    let mut turn = 0;
    let widen = |r: &mut [i32; 2], v: i32| *r = [r[0].min(v), r[1].max(v)];
    for g in ghosts() {
        let gh = &g.ghost;
        let stream = &g.file[gh.stream_offset()..];
        let mut at = 0;
        capped += usize::from(
            gh.records()
                .iter()
                .any(|r| r.state().compressions.contains(&RECORDED_COMPRESSION_CAP)),
        );
        detail += usize::from(gh.has_detail());
        assert_eq!(gh.records()[0].flags() & flags::POSITION_ABSOLUTE, 0x20);
        for (i, r) in gh.records().iter().enumerate() {
            let raw = RawRecord::parse(&stream[at..]).unwrap();
            at += raw.len;
            records += 1;
            bytes += raw.len;
            (min_len, max_len) = (min_len.min(raw.len), max_len.max(raw.len));
            distinct.insert(raw.flags);
            empty += usize::from(raw.flags == 0);
            for (b, n) in bits.iter_mut().enumerate() {
                *n += usize::from(raw.flags >> b & 1);
            }
            if i > 0 {
                absolute_later += usize::from(raw.flags & flags::POSITION_ABSOLUTE != 0);
                for d in [raw.up, raw.forward].into_iter().flatten().flatten() {
                    widen(&mut row_step, i32::from(d));
                }
                let before = gh.records()[i - 1].position();
                let (a, b) = (gh.records()[i - 1].state().packed.m, r.state().packed.m);
                turn = turn
                    .max(fx::mag(fx::sub3(b[1], a[1])))
                    .max(fx::mag(fx::sub3(b[2], a[2])));
                for d in fx::sub3(r.position(), before) {
                    widen(&mut move_step, d);
                }
                assert!(!gh.is_jump(i), "{} {i}", g.name);
            }
            let s = r.state();
            widen(&mut steering, i32::from(s.steering));
            widen(&mut lean[g.env()], i32::from(s.lean));
            if raw.compressions.is_some() {
                let least = s.compressions.iter().min().unwrap();
                squeeze[g.env()] = squeeze[g.env()].min(*least);
            }
            for row in [s.packed.m[1], s.packed.m[2]] {
                let length = row
                    .iter()
                    .map(|&c| f64::from(c).powi(2))
                    .sum::<f64>()
                    .sqrt();
                widen(&mut lengths, length.floor() as i32);
                widen(&mut lengths, length.ceil() as i32);
            }
            let (u, f) = (s.packed.m[1], s.packed.m[2]);
            let d: i64 = (0..3).map(|k| i64::from(u[k]) * i64::from(f[k])).sum();
            dot = dot.max(d.abs());
        }
    }
    assert_eq!(records, 815_020);
    assert_eq!(empty, 296);
    assert_eq!(distinct.len(), 77);
    assert_eq!(
        bits,
        [
            293_012, 574_383, 378_839, 170_178, 644_161, 270, 326_031, 620_681
        ]
    );
    assert_eq!((min_len, max_len, absolute_later), (1, 30, 0));
    assert_eq!(format!("{:.1}", bytes as f64 / f64::from(records)), "16.9");
    assert_eq!((capped, detail), (268, 270));
    assert_eq!(row_step, [-1053, 993]);
    assert_eq!(move_step, [-8600, 9488]);
    assert_eq!(steering, [-64, 64]);
    assert_eq!(lean, [[-39, 38], [-127, 127], [-52, 51]]);
    assert_eq!(squeeze, [20, 20, 102]);
    assert_eq!(lengths, [4082, 4104]);
    // 3.5, 5.2: far inside the limits for a valid record and for interpolating.
    assert!(
        dot < 27 << 12 && dot * 9 < i64::from(MAX_ROW_DOT) << 12,
        "{dot}"
    );
    assert_eq!(turn, 1057);
    assert!(turn * 3 / 2 < MAX_INTERPOLATED_TURN);

    let counts = |f: &dyn Fn(&Ghost) -> usize| {
        let v: BTreeSet<usize> = ghosts().iter().map(|g| f(&g.ghost)).collect();
        (*v.first().unwrap(), *v.last().unwrap())
    };
    // Without the damaged file, whose other half is lost.
    assert_eq!(counts(&|g| g.records().len()), (1085, 10_399));
    assert_eq!(
        counts(&|g| g.header().declared_size as usize),
        (16_762, 161_370)
    );
    assert_eq!(counts(&|g| g.header().checkpoint_count as usize), (1, 12));
    assert_eq!(counts(&|g| g.checkpoint_times().len()).1, 36);
    assert_eq!(counts(&|g| g.finish_record().unwrap()), (987, 10_302));
    let laps = [1, 2, 3].map(|n| {
        let has = |g: &&Loaded| g.ghost.header().lap_count == n;
        ghosts().iter().filter(has).count()
    });
    assert_eq!(laps, [198, 9, 63]);
    let ticks = |t: &u32| t.is_multiple_of(TICK as u32);
    for g in ghosts() {
        assert!(ticks(&g.ghost.header().finish_time));
        assert!(g.ghost.checkpoint_times().iter().all(ticks));
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn poses_and_speed() {
    assert_pinned("poses", &pose_text(), POSES_SHA1);
    let cars = CarLibrary::from_vfs(&vfs()).unwrap();
    let mut top = [0; 3];
    let (mut assembled, mut longest) = (0, 0f64);
    for g in ghosts() {
        let gh = &g.ghost;
        let rig = cars.rig(Environment::ALL[g.env()]);
        let distances = gh.distances_u();
        assert_eq!(distances.len(), gh.records().len());
        assert!((distances.last().unwrap() - gh.length_u()).abs() < 1e-6);
        for w in distances.windows(2) {
            longest = longest.max(w[1] - w[0]);
        }
        assert_eq!(gh.speed_kmh(0), Some(0));
        for i in 0..gh.records().len() {
            top[g.env()] = top[g.env()].max(gh.speed_kmh(i).unwrap());
            let pose = gh.pose(i).unwrap();
            // On a record both modes show the record itself.
            for mode in [Interpolation::Off, Interpolation::Linear] {
                assert_eq!(gh.pose_at(i as f64, mode), Some(pose));
            }
            assert_eq!(gh.pose_at(i as f64 + 0.9, Interpolation::Off), Some(pose));
            let parts = rig.assemble(&pose, PoseSource::Recording).unwrap();
            // 6: the compression is shown as recorded.
            assert_eq!(parts.wheels.map(|w| w.visual_compression), pose.compression);
            assert_eq!(parts.body.m[3], gh.records()[i].position());
            assembled += 1;
        }
    }
    assert_eq!(assembled, 815_020);
    assert_eq!(top, [503, 417, 418]);
    assert_eq!(format!("{longest:.2}"), "2.34");
}

/// Linear interpolation stays between its two records.
#[test]
#[ignore = "needs TMDS_ROM"]
fn interpolation_stays_between_the_records() {
    let mut checked = 0;
    for g in ghosts() {
        let gh = &g.ghost;
        for i in (0..gh.records().len() - 1).step_by(7) {
            let (a, b) = (gh.pose(i).unwrap(), gh.pose(i + 1).unwrap());
            let m = gh.pose_at(i as f64 + 0.5, Interpolation::Linear).unwrap();
            let near = |v: i32, x: i32, y: i32, slack: i32| {
                (x.min(y) - slack..=x.max(y) + slack).contains(&v)
            };
            for k in 0..3 {
                assert!(near(
                    m.matrix.m[3][k],
                    a.matrix.m[3][k],
                    b.matrix.m[3][k],
                    0
                ));
                for r in 0..3 {
                    // The rows are normalised again, which can move them a little.
                    let (x, y) = (a.matrix.m[r][k], b.matrix.m[r][k]);
                    assert!(near(m.matrix.m[r][k], x, y, 90), "{} {i}", g.name);
                }
            }
            for w in 0..4 {
                assert!(near(
                    m.compression[w],
                    a.compression[w],
                    b.compression[w],
                    0
                ));
            }
            assert!(near(m.steering, a.steering, b.steering, 0));
            assert!(near(m.body_roll, a.body_roll, b.body_roll, 0));
            assert!((0..fx::TWO_PI).contains(&m.spin[0]));
            checked += 1;
        }
    }
    assert!(checked > 815_020 / 7, "{checked}");
}

/// 5.1: the first record is the car at rest on the start, the second has the same position.
#[test]
#[ignore = "needs TMDS_ROM"]
fn ghosts_begin_at_the_start_and_coast_after_the_finish() {
    let mut off = [f64::MAX, 0.0];
    let (mut usual, mut ninety_nine, mut tails) = (0, 0, BTreeMap::new());
    for g in ghosts() {
        let gh = &g.ghost;
        let start = tracks()[&g.id.source.name()].start.as_ref().unwrap();
        let d = fx::sub3(gh.records()[0].position(), start.matrix.m[3]);
        let d = fx::to_f64(fx::mag(d));
        off = [off[0].min(d), off[1].max(d)];
        assert_eq!(gh.records()[0].position(), gh.records()[1].position());

        // Records from the finish tick on.
        let tail = gh.records().len() as i64 - gh.finish_record().unwrap() as i64;
        if (94..=100).contains(&tail) {
            usual += 1;
            ninety_nine += usize::from(tail == 99);
        } else {
            tails.insert(g.name.as_str(), tail);
        }
    }
    assert_eq!(off.map(|d| format!("{d:.3}")), ["0.006", "0.058"]);
    assert_eq!((usual, ninety_nine), (252, 127));
    assert_eq!(tails.len(), 18);
    let values: Vec<i64> = tails.values().copied().filter(|t| *t > 100).collect();
    assert_eq!(values.iter().filter(|t| **t == 200).count(), 4);
    let mut long: Vec<i64> = values.into_iter().filter(|t| *t != 200).collect();
    long.sort_unstable();
    assert_eq!(long, [455, 583, 840]);
    assert_eq!(tails["ral/bonus/3 bronze"], 92);
    assert_eq!(tails["ral/bonus/3 silver"], 93);
    // Two files have fewer records than finish ticks, besides the damaged one.
    let mut short: Vec<i64> = tails
        .iter()
        .filter(|(n, t)| **t < 0 && **n != DAMAGED)
        .map(|(_, t)| *t)
        .collect();
    short.sort_unstable();
    assert_eq!(short, [-16, -1]);
}

/// 7.2: by the game's own rules every undamaged ghost passes its checkpoints lap by lap and finishes.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_ghost_drives_its_track() {
    assert_pinned("runs", &run_text(), RUNS_SHA1);
    let (mut finished, mut exact, mut late, mut other) = (0, 0, 0, Vec::new());
    let (mut agree, mut points) = (0, 0);
    let mut drift = BTreeMap::new();
    for g in ghosts() {
        let r = run(g);
        let gh = &g.ghost;
        let h = gh.header();
        if g.name == DAMAGED {
            assert_eq!(r.finish(), None);
            // The race time stops with the car.
            let last = gh.records().len() as i32 - 1;
            assert_eq!(gh.race_time_raw(1e9), last * TICK);
            assert_eq!(r.crossings.len(), 5);
            assert!(r.crossings.iter().all(|c| c.time_raw.is_some()));
            drift.insert(g.name.as_str(), r.clock_ahead_ticks().unwrap());
            continue;
        }
        let finish = r
            .finish()
            .unwrap_or_else(|| panic!("{}: no finish", g.name));
        finished += 1;
        // Each point of each lap once, laps in order, and in the order of the ghost's own times.
        let passed: Vec<SplitPoint> = r.crossings.iter().map(|c| c.point).collect();
        let timed: Vec<SplitPoint> = gh.splits().iter().map(|s| s.point).collect();
        assert_eq!(passed, timed, "{}", g.name);
        let expected = h.lap_count * h.checkpoint_count + u32::from(!gh.is_multilap());
        assert_eq!(passed.len(), expected as usize);
        assert!(r.crossings.is_sorted_by_key(|c| c.record));

        let ahead = r.clock_ahead_ticks().unwrap();
        let same = |ticks: i64| {
            r.crossings
                .iter()
                .filter(|c| c.clock_ahead_ticks() == Some(ticks))
                .count()
        };
        if ahead > 1 {
            assert!(finish.record < gh.finish_record().unwrap());
            drift.insert(g.name.as_str(), ahead);
        } else if same(-1) == r.crossings.len() {
            late += 1;
        } else {
            exact += usize::from(ahead == 0);
            points += r.crossings.len() - 1;
            agree += same(0) - usize::from(ahead == 0);
            let off: Vec<i64> = r
                .crossings
                .iter()
                .filter_map(|c| c.clock_ahead_ticks().filter(|t| *t != 0))
                .collect();
            if !off.is_empty() {
                other.push((g.name.as_str(), off));
            }
        }
    }
    assert_eq!((finished, exact, late), (269, 250, 11));
    // By the clock alone two more ghosts end before their finish, though they cross the line above.
    let by_clock: Vec<&str> = ghosts()
        .iter()
        .filter(|g| !g.ghost.reaches_finish_time())
        .map(|g| g.name.as_str())
        .collect();
    assert_eq!(
        by_clock,
        ["ral/medium/2 bronze", "des/extreme/4 bronze", DAMAGED]
    );
    assert_eq!((agree, points), (1604, 1607), "{other:?}");
    // sta/extreme/0, checkpoint 2: the ring's table times are late.
    assert_eq!(
        other,
        [
            ("sta/extreme/0 bronze", vec![26]),
            ("sta/extreme/0 silver", vec![26]),
            ("sta/extreme/0 gold", vec![26]),
        ]
    );
    assert_eq!(
        drift.keys().copied().collect::<Vec<_>>(),
        [
            "des/bonus/0 bronze",
            "des/bonus/0 gold",
            "des/bonus/0 silver",
            "des/extreme/4 bronze",
            "ral/extreme/0 bronze",
            DAMAGED,
            "ral/medium/2 bronze",
            "sta/extreme/2 bronze",
            "sta/extreme/2 silver",
        ]
    );
    let at_finish = drift
        .iter()
        .filter(|(n, _)| **n != DAMAGED)
        .map(|(_, t)| *t);
    assert_eq!(at_finish.clone().min(), Some(45));
    assert_eq!(at_finish.max(), Some(114));
}

/// 6: the checkpoint table, the medal times and the differences between medals.
#[test]
#[ignore = "needs TMDS_ROM"]
fn splits_of_the_medals() {
    let vfs = vfs();
    let (mut multilap, mut unordered, mut compared) = (0, 0, 0);
    for (name, track) in tracks() {
        let medals = load_medals(&vfs, &track.source).unwrap();
        let Medals::Race {
            gold,
            silver,
            bronze,
            ..
        } = track.medals
        else {
            panic!("{name}: not a race")
        };
        let mut orders = BTreeSet::new();
        for (medal, time) in Medal::ALL.into_iter().zip([bronze, silver, gold]) {
            let g = &medals[medal.index()];
            let h = g.header();
            assert_eq!(Some(h.finish_time), time);
            multilap += usize::from(g.is_multilap());
            // The guess from the table is what the track says.
            assert_eq!(&g.clone().with_track(track).unwrap(), g);
            // Only the last lap's end is ever missing.
            let zeros = g.checkpoint_times().iter().filter(|t| **t == 0).count();
            assert_eq!(zeros, usize::from(g.is_multilap()));
            assert!(g.is_multilap() || h.lap_count == 1);
            // The game's own look-up agrees with the points.
            let line = h.checkpoint_count - 1;
            for s in g.splits() {
                let (c, lap) = match s.point {
                    SplitPoint::Checkpoint { lap, checkpoint } => (checkpoint, lap),
                    SplitPoint::LapEnd { lap } => (line, lap + 1),
                    SplitPoint::Finish => continue,
                };
                assert_eq!(g.checkpoint_time(c, lap), s.time_raw, "{name}");
            }
            let laps = g.lap_times();
            assert_eq!(laps.len(), h.lap_count as usize);
            assert_eq!(laps.iter().sum::<u32>(), h.finish_time);
            // The driving order per lap, by number.
            for lap in 0..h.lap_count {
                let order: Vec<u32> = g
                    .splits()
                    .iter()
                    .filter_map(|s| match s.point {
                        SplitPoint::Checkpoint { lap: l, checkpoint } if l == lap => {
                            Some(checkpoint)
                        }
                        _ => None,
                    })
                    .collect();
                orders.insert(order);
            }
        }
        assert_eq!(orders.len(), 1, "{name}: one order for all medals and laps");
        unordered += usize::from(!orders.first().unwrap().is_sorted());
        for (a, b) in [(2, 1), (1, 0), (2, 0)] {
            let c = compare_splits(&medals[a], &medals[b]).unwrap();
            assert_eq!(c.len(), medals[a].splits().len());
            let last = c.last().unwrap();
            assert_eq!(last.point, SplitPoint::Finish);
            // The better medal is ahead at the finish.
            assert!(last.difference.raw < 0 && last.difference.is_ahead());
            assert_eq!(
                last.difference.digits(),
                HudTime::from_raw((last.other_time_raw - last.time_raw) as i32)
            );
            compared += c.len();
        }
    }
    assert_eq!((multilap, unordered), (75, 26));
    assert_eq!(
        compared,
        ghosts()
            .iter()
            .map(|g| g.ghost.splits().len())
            .sum::<usize>()
    );
}
