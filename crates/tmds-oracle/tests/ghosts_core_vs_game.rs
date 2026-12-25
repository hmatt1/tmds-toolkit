//! L2 for M6: tmds-core's `ghosts` against the game's own recordings, triggers, lap rules and HUD, host-built from the
//! decompilation (`tmds_oracle::ghosts`), over the 270 medal ghosts and generated drives.
//!
//! Both sides get the files' bytes through tmds-core's `Rom` and `Vfs`, and read them on their own. The tracks the game's side
//! races on (triggers, pieces, start matrix) come from the track oracle, so from the game's own loader; tmds-core uses its own.
//! What is compared, and what is not run, is listed in `docs/oracle.md`, "M6".
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR`, and where it needs the ROM without
//! `TMDS_ROM`.

mod common;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use common::rom_bytes;
use tmds_core::cars;
use tmds_core::ghosts::{
    CarSample, Ghost, GhostError, GhostState, Medal, MedalGhost, PositionField, REFRESH_RATE,
    RawRecord, RecordWriter, SplitPoint, StreamEnd, TICK, TrackRun, compare_splits, flags,
    run_track, speed_between, split_difference,
};
use tmds_core::pieces::{Environment, Role, model_file};
use tmds_core::rom::Rom;
use tmds_core::tracks::{
    HUD_MAX_TIME, HudTime, Mtx43, PlaceOptions, Track, TrackLibrary, TrackSource, TriggerBox,
    TriggerKind, fx,
};
use tmds_core::vfs::Vfs;
use tmds_oracle::cars::{CarFiles, CarGame, Rows};
use tmds_oracle::g3d::G3dFile;
use tmds_oracle::ghosts::{
    GameReturn, GameSplit, GameStep, GameTrack, GameWriter, GhostGame, MAX_WRITE_BUFFER,
    ReturnError,
};
use tmds_oracle::tracks::{GameTrigger, SIN_COS_TABLE_BYTES, Setup, TrackFiles, TrackGame};
use tmds_oracle::{OracleError, game_code_built};

// ---- inputs ----

fn rom() -> &'static Rom<'static> {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    static ROM: OnceLock<Rom<'static>> = OnceLock::new();
    ROM.get_or_init(|| {
        Rom::open(BYTES.get_or_init(rom_bytes)).unwrap_or_else(|e| panic!("ROM: {e}"))
    })
}

fn vfs() -> Vfs<'static> {
    Vfs::from_rom(rom()).unwrap_or_else(|e| panic!("VFS: {e}"))
}

fn built() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
}

struct Loaded {
    id: MedalGhost,
    name: String,
    file: Vec<u8>,
    ghost: Ghost,
}

/// All 270, in track order, as tmds-core reads them.
fn ghosts() -> &'static [Loaded] {
    static G: OnceLock<Vec<Loaded>> = OnceLock::new();
    G.get_or_init(|| {
        let vfs = vfs();
        let all: Vec<Loaded> = MedalGhost::all()
            .into_iter()
            .map(|id| {
                let name = id.name();
                let path = id.path().expect("a race");
                let file = vfs
                    .read_path(&path)
                    .unwrap_or_else(|e| panic!("{path}: {e}"))
                    .into_owned();
                let ghost = Ghost::decode(&file).unwrap_or_else(|e| panic!("{name}: {e}"));
                Loaded {
                    id,
                    name,
                    file,
                    ghost,
                }
            })
            .collect();
        assert_eq!(all.len(), 270);
        all
    })
}

/// A race on both sides.
struct Race {
    core: Track,
    game: GameTrack,
    /// The game's start matrix.
    start: Rows,
}

/// The 90 races by name: tmds-core's, and the game's from the track oracle. Takes the lock around game code: call it before a
/// [`GhostGame`] is open.
fn races() -> &'static BTreeMap<String, Race> {
    static R: OnceLock<BTreeMap<String, Race>> = OnceLock::new();
    R.get_or_init(|| {
        let vfs = vfs();
        let wanted = [".luac", ".dcsc", ".hzc", ".bin"];
        let files = vfs
            .files()
            .map(|node| {
                let p = vfs.index().path(node);
                let lower = p.to_ascii_lowercase();
                let data = wanted.iter().any(|e| lower.ends_with(e)).then(|| {
                    vfs.read(node)
                        .unwrap_or_else(|e| panic!("{p}: {e}"))
                        .into_owned()
                });
                (p, data)
            })
            .collect();
        let arm9 = rom().arm9().expect("ARM9");
        let sine = &arm9[0xD_438C..0xD_438C + SIN_COS_TABLE_BYTES];
        let files = TrackFiles::new(files, sine).unwrap_or_else(|e| panic!("files: {e}"));
        let library = TrackLibrary::from_rom(rom(), &vfs).unwrap_or_else(|e| panic!("{e}"));
        let mut g = TrackGame::open(&files).unwrap_or_else(|e| panic!("tracks: {e}"));
        let all: BTreeMap<String, Race> = TrackSource::all()
            .iter()
            .filter(|s| s.ghost_paths().is_some())
            .map(|s| {
                let name = s.name();
                let core = library
                    .load(&vfs, s, PlaceOptions::default())
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                let setup = Setup {
                    mode: i32::from(s.mode()),
                    difficulty: s.difficulty.map_or(0, |d| i32::from(d.index())),
                    track_number: i32::from(s.number),
                    environment: core.table.environment.index() as i32,
                    time_of_day: i32::from(core.table.time_of_day.index()),
                    random: 0,
                };
                g.begin(setup).unwrap_or_else(|e| panic!("{name}: {e}"));
                g.load_race().unwrap_or_else(|e| panic!("{name}: {e}"));
                g.restart().unwrap_or_else(|e| panic!("{name}: {e}"));
                let state = g.state().unwrap();
                let game = GameTrack {
                    environment: setup.environment,
                    laps: state.lap_count,
                    checkpoints: state.checkpoint_count,
                    pieces: GameTrack::pieces_of(&g.pieces().unwrap()),
                    start_piece: state.start_piece,
                    triggers: g.triggers().unwrap(),
                };
                let start = g.start().unwrap().matrix;
                (name, Race { core, game, start })
            })
            .collect();
        assert_eq!(all.len(), 90);
        all
    })
}

fn open() -> GhostGame {
    GhostGame::open().unwrap_or_else(|e| panic!("session: {e}"))
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*.
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 16) % n
    }
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        (i64::from(lo) + self.below((i64::from(hi) - i64::from(lo) + 1) as u64) as i64) as i32
    }
    fn any(&mut self) -> i32 {
        (self.next() >> 24) as i32
    }
    /// -1 to 1.
    fn signed(&mut self) -> f64 {
        self.below(1 << 40) as f64 / (1u64 << 39) as f64 - 1.0
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize]
    }
    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

/// A ghost file of ours around a stream.
fn file_of(finish: u32, laps: u32, checkpoints: u32, times: &[u32], stream: &[u8]) -> Vec<u8> {
    [4, finish, stream.len() as u32, laps, checkpoints]
        .iter()
        .chain(times)
        .flat_map(|w| w.to_le_bytes())
        .chain(stream.iter().copied())
        .collect()
}

const IDENTITY: Rows = Mtx43::IDENTITY.m;

// ---- comparing ----

/// The fields of the carried state and the shown pose in which the two readers differ.
fn state_differences(core: &GhostState, game: &GameStep) -> Vec<&'static str> {
    let p = &game.pose;
    let mut d = Vec::new();
    let mut check = |same: bool, what| {
        if !same {
            d.push(what);
        }
    };
    check(core.packed.m == game.packed, "packed");
    check(core.matrix().map(|m| m.m) == Some(p.matrix), "shown matrix");
    check(core.steering_raw() == p.steering, "steering");
    check(core.lean_raw() == p.body_roll, "lean");
    check(core.compressions == p.compressions, "compressions");
    check(core.wheel_angle == p.wheel_angle, "wheel angle");
    d
}

/// The state before a record, as the game had it.
#[derive(Clone, Copy)]
struct Before {
    packed: Rows,
    steering: i32,
    lean: i32,
    compressions: [u8; 4],
    position: usize,
}

const AT_REWIND: Before = Before {
    packed: IDENTITY,
    steering: 0,
    lean: 0,
    compressions: [0; 4],
    position: 0,
};

impl Before {
    fn of(s: &GameStep) -> Self {
        Self {
            packed: s.packed,
            steering: s.pose.steering,
            lean: s.pose.body_roll,
            compressions: s.pose.compressions,
            position: s.position,
        }
    }
}

/// The raw fields, against what the record did to the game's state.
fn raw_differences(raw: &RawRecord, before: &Before, game: &GameStep) -> Vec<&'static str> {
    let moved = |row: usize| fx::sub3(game.packed[row], before.packed[row]);
    let wide = |d: Option<[i16; 3]>| d.map_or([0; 3], |d| d.map(i32::from));
    let mut d = Vec::new();
    let mut check = |same: bool, what| {
        if !same {
            d.push(what);
        }
    };
    check(game.packed[0] == IDENTITY[0], "row 0");
    check(moved(1) == wide(raw.up), "up");
    check(moved(2) == wide(raw.forward), "forward");
    check(
        match raw.position {
            None => moved(3) == [0; 3],
            Some(PositionField::Xz([x, z])) => moved(3) == [x.into(), 0, z.into()],
            Some(PositionField::Xyz(p)) => moved(3) == p.map(i32::from),
            Some(PositionField::Absolute(p)) => game.packed[3] == p,
        },
        "position",
    );
    check(
        game.pose.steering == raw.steering.map_or(before.steering, |s| i32::from(s) * 64),
        "steering",
    );
    check(
        game.pose.body_roll == raw.lean.map_or(before.lean, |l| i32::from(l) * 8),
        "lean",
    );
    check(
        game.pose.compressions == raw.compressions.unwrap_or(before.compressions),
        "compressions",
    );
    check(game.position == before.position + raw.len, "length");
    d
}

/// The speedometer's three cells for a speed: no leading zeros, and nothing above 999 but a 9 in front.
fn cells(kmh: i32) -> [Option<i32>; 3] {
    let (h, t, u) = (kmh / 100, kmh / 10 % 10, kmh % 10);
    [
        (h > 0).then_some(h.min(9)),
        (h > 0 || t > 0).then_some(t),
        Some(u),
    ]
}

/// The split's nine sprites as a sign and six digits: digits from cell 0 with separator 10 and sign 12 (ahead, "-"), from 13
/// with 23 and 24 (behind, "+"), or from 26 with 36 and 37 (a time, no sign).
fn read_split(c: &[i32; 9]) -> (char, [u8; 6]) {
    let (sign, base) = match (c[0], c[3], c[6]) {
        (12, 10, 10) => ('-', 0),
        (24, 23, 23) => ('+', 13),
        (37, 36, 36) => (' ', 26),
        other => panic!("sign and separators {other:?}"),
    };
    let digits = [1, 2, 4, 5, 7, 8].map(|i| {
        u8::try_from(c[i] - base)
            .ok()
            .filter(|d| *d < 10)
            .unwrap_or_else(|| panic!("digit cell {} from {base}", c[i]))
    });
    (sign, digits)
}

/// The time and the difference the game's HUD shows against tmds-core's.
fn assert_split(at: &str, game: &GameSplit, time: u32, ghost: u32) {
    let d = split_difference(time, ghost);
    let sign = if d.is_ahead() { '-' } else { '+' };
    assert_eq!(
        read_split(&game.difference),
        (sign, d.digits().digits()),
        "{at}: {time} against {ghost}"
    );
    assert_eq!(
        read_split(&game.time),
        (' ', HudTime::from_raw(time as i32).digits()),
        "{at}: the time {time}"
    );
    assert_eq!(game.shown, (true, true, 120), "{at}");
}

// ---- 1. loadFile, the header, getCheckpointTime ----

/// Header, table and data; then every entry the game's lookup can reach and more. Returns how many lookups were compared.
fn same_file(g: &mut GhostGame, name: &str, file: &[u8], core: &Ghost) -> usize {
    let game = g
        .load(file)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .unwrap_or_else(|| panic!("{name}: the game read nothing"));
    let h = core.header();
    assert_eq!(
        (
            game.finish_time,
            game.data_size,
            game.lap_count,
            game.checkpoint_count
        ),
        (
            h.finish_time,
            h.declared_size,
            h.lap_count,
            h.checkpoint_count
        ),
        "{name}: header"
    );
    assert_eq!(
        game.checkpoint_times,
        core.checkpoint_times(),
        "{name}: table"
    );
    let stream = &file[core.stream_offset()..];
    let declared = usize::try_from(h.declared_size).unwrap();
    assert_eq!(
        game.data,
        stream[..declared.min(stream.len())],
        "{name}: where the frame data starts and ends"
    );
    assert_eq!(
        core.missing_bytes(),
        declared - game.data.len(),
        "{name}: missing bytes"
    );
    let around =
        |n: u32| (0..n.min(40) + 3).chain([n.wrapping_sub(1), 0x8000_0000, u32::MAX - 1, u32::MAX]);
    let mut lookups = 0;
    for lap in around(h.lap_count) {
        for checkpoint in around(h.checkpoint_count) {
            assert_eq!(
                g.checkpoint_time(checkpoint, lap),
                Ok(core.checkpoint_time(checkpoint, lap)),
                "{name}: checkpoint {checkpoint}, lap {lap}"
            );
            lookups += 1;
        }
    }
    lookups
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn headers_and_checkpoint_times_agree() {
    built();
    let all = ghosts();
    let mut g = open();
    let lookups: usize = all
        .iter()
        .map(|l| same_file(&mut g, &l.name, &l.file, &l.ghost))
        .sum();
    eprintln!("270 headers and tables, {lookups} lookups");
    assert_eq!(lookups, 25_434);
}

#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn made_up_headers_agree() {
    built();
    let mut rng = Rng(0x6D36_0001);
    let mut g = open();
    let (mut lookups, mut empty) = (0, 0);
    for i in 0..3000 {
        let (laps, checkpoints) = match i % 6 {
            0 => (0, rng.pick(&[0, 1, 7, u32::MAX])),
            1 => (rng.pick(&[1, 7, u32::MAX]), 0),
            _ => (rng.range(1, 9) as u32, rng.range(1, 14) as u32),
        };
        let times: Vec<u32> = (0..laps.wrapping_mul(checkpoints))
            .map(|_| rng.any() as u32)
            .collect();
        let stream: Vec<u8> = (0..rng.below(40)).map(|_| rng.any() as u8).collect();
        let mut file = file_of(rng.any() as u32, laps, checkpoints, &times, &stream);
        // A declared size of anything from nothing to more than there is.
        let declared = rng.below(60) as u32;
        file[8..12].copy_from_slice(&declared.to_le_bytes());
        let core = Ghost::decode(&file).unwrap_or_else(|e| panic!("{i}: {e}"));
        empty += usize::from(times.is_empty());
        lookups += same_file(&mut g, &format!("file {i}"), &file, &core);
    }
    // Another version: the game reads nothing, tmds-core says so.
    for version in [0, 3, 5, 0x0400_0000, u32::MAX] {
        let mut file = file_of(1, 1, 1, &[2], &[0]);
        file[..4].copy_from_slice(&version.to_le_bytes());
        assert_eq!(g.load(&file), Ok(None), "version {version}");
        assert_eq!(Ghost::decode(&file), Err(GhostError::Version(version)));
    }
    eprintln!("3000 made-up headers ({empty} without a table), {lookups} lookups");
    assert_eq!((empty, lookups), (1000, 491_370));
}

// ---- 2. readFrame, Player::update, the speedometer, and writeFrame of what was read ----

/// The files whose recording ends before the game's reader would stop (ghosts.md 3.3, 3.4): the records of the recording, and what
/// is withheld from the game after them: whole records, bytes.
const ENDS_EARLY: [(&str, usize, usize, usize); 3] = [
    ("sta/practice/0 gold", 1155, 20, 206),
    ("sta/practice/4 gold", 1688, 17, 307),
    ("ral/extreme/0 silver", 1736, 2877, 49_230),
];

#[derive(Debug, Default, PartialEq, Eq)]
struct Counts {
    records: usize,
    bytes: usize,
    /// Records by position field: none, 0x08, 0x10, 0x20.
    position: [usize; 4],
    fastest: i32,
    /// Ghosts whose speedometer is not 0 at record 0.
    rolling_start: usize,
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn every_medal_ghost_record_agrees() {
    built();
    let (all, races) = (ghosts(), races());
    let mut g = open();
    let mut n = Counts::default();
    let mut withheld = Vec::new();
    for l in all {
        let name = &l.name;
        let core = &l.ghost;
        let stream = &l.file[core.stream_offset()..];
        let file = g.load(&l.file).unwrap().unwrap();
        // Nothing after the recording's true end reaches the game.
        let kept = g
            .withhold_after(core.records().len())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let undeclared = stream.len().min(file.data_size as usize) - core.stream_len();
        if kept != 0 || undeclared != 0 {
            withheld.push((name.as_str(), core.records().len(), kept, undeclared));
        }
        let start = races[&l.id.source.name()].start;
        g.restart(start).unwrap_or_else(|e| panic!("{name}: {e}"));
        g.write_begin(true, 1, 1, stream.len() as u32 + 0x31)
            .unwrap();
        let mut before = AT_REWIND;
        let mut state = GhostState::default();
        for (i, record) in core.records().iter().enumerate() {
            let at = || format!("{name}, record {i}");
            let s = g.step().unwrap_or_else(|e| panic!("{}: {e}", at()));
            assert_eq!(s.position, file.ends[i], "{}: its end", at());
            // The raw fields and the state step by step, then the decoded ghost's.
            let raw = RawRecord::parse(&stream[before.position..]).unwrap();
            assert_eq!(raw_differences(&raw, &before, &s), [""; 0], "{}", at());
            state.apply(&raw);
            assert_eq!(state_differences(&state, &s), [""; 0], "{}", at());
            assert_eq!((record.state(), record.flags()), (state, raw.flags));
            assert_eq!(record.matrix().m, s.pose.matrix, "{}", at());

            // The speed. At record 0 the game measures from the start matrix, tmds-core gives 0 (ghosts.md 8).
            let speed = if i == 0 {
                assert_eq!(core.speed_raw(0), Some(0));
                n.rolling_start += usize::from(s.speedometer != cells(0));
                speed_between(start[3], s.packed[3])
            } else {
                assert_eq!(s.speedometer, cells(core.speed_kmh(i).unwrap()), "{}", at());
                n.fastest = n.fastest.max(core.speed_kmh(i).unwrap());
                core.speed_raw(i).unwrap()
            };
            assert_eq!(s.speed, speed, "{}: speed", at());

            // The game's writer, given what its reader has: the same state; the bytes are compared at the end.
            let w = g
                .write(
                    s.packed,
                    s.pose.steering,
                    s.pose.body_roll,
                    s.pose.compressions.map(|c| i32::from(c) * 2),
                )
                .unwrap();
            assert_eq!((w.packed, w.position), (s.packed, s.position), "{}", at());

            n.position[match raw.position {
                None => 0,
                Some(PositionField::Xz(_)) => 1,
                Some(PositionField::Xyz(_)) => 2,
                Some(PositionField::Absolute(_)) => 3,
            }] += 1;
            before = Before::of(&s);
        }
        assert!(
            matches!(g.step(), Err(OracleError::GhostsRejected(_))),
            "{name}: one more"
        );
        assert_eq!(before.position, core.stream_len(), "{name}: bytes read");
        assert!(
            g.written().unwrap().0 == stream[..core.stream_len()],
            "{name}: the game's writer gives other bytes"
        );
        n.records += core.records().len();
        n.bytes += core.stream_len();
    }
    eprintln!("{n:?}\nwithheld (name, played, whole records, bytes): {withheld:?}");
    assert_eq!(withheld, ENDS_EARLY, "the files with records withheld");
    assert_eq!(
        n,
        Counts {
            records: 815_020,
            bytes: 13_755_902,
            position: [411, 170_178, 644_161, 270],
            fastest: 503,
            rolling_start: 270,
        }
    );
}

// ---- 3. writeFrame ----

/// Vectors whose sum of squares is just below or above the writer's limit, and at the limits of a 16-bit difference.
fn edge(rng: &mut Rng) -> [i32; 3] {
    const NEAR: [[i32; 3]; 8] = [
        [15, 3, 2], // 238
        [15, 4, 0], // 241
        [12, 9, 4], // 241
        [15, 0, 3], // 234
        [15, 0, 0],
        [16, 0, 0],
        [1, 0, 0],
        [0, 0, 0],
    ];
    const FAR: [i32; 10] = [
        0x7FFD, 0x7FFE, 0x7FFF, 0x8000, 0x8001, 0xFFFF, 0x1_0000, 0, 1, 40,
    ];
    let mut v = if rng.one_in(2) {
        rng.pick(&NEAR)
    } else {
        std::array::from_fn(|_| rng.pick(&FAR))
    };
    let k = rng.below(3) as usize;
    v.rotate_left(k);
    v.map(|c| if rng.one_in(2) { -c } else { c })
}

/// A car for the writer, from its state: anything from standing still to values no car has.
fn wild_sample(rng: &mut Rng, w: &RecordWriter) -> CarSample {
    let mut matrix = w.packed;
    for row in 1..4 {
        let d = match rng.below(10) {
            0..=2 => edge(rng),
            3..=6 => std::array::from_fn(|_| rng.range(-900, 900)),
            7 => std::array::from_fn(|_| rng.range(-0x9000, 0x9000)),
            8 => std::array::from_fn(|_| if rng.one_in(3) { rng.any() } else { 0 }),
            _ => [0; 3],
        };
        matrix.m[row] = fx::add3(matrix.m[row], d);
        if row == 3 && rng.one_in(4) {
            // The y that stays, or moves by one.
            matrix.m[3][1] = w.packed.m[3][1].wrapping_add(rng.pick(&[0, 0, 1, -1]));
        }
    }
    const LEAN: [i32; 12] = [
        1008, 1015, 1016, 1023, 1024, -1008, -1009, -1016, -1017, -1024, -1025, -1032,
    ];
    let extreme = [i32::MIN, i32::MIN + 1, -1, 0, 1, i32::MAX];
    CarSample {
        matrix,
        steering: match rng.below(8) {
            0 => rng.pick(&extreme),
            1 => rng.pick(&[-0x2000, -0x2001, 0x1FC0, 0x1FFF, 0x2000, 63, 64, -64, -65]),
            2..=4 => w.steering.wrapping_mul(64),
            _ => rng.range(-0x1000, 0x1000),
        },
        body_roll: match rng.below(8) {
            0 => rng.pick(&extreme),
            1 | 2 => rng.pick(&LEAN),
            3 | 4 => w.body_roll * 8,
            _ => rng.range(-1100, 1100),
        },
        compression: std::array::from_fn(|_| match rng.below(16) {
            0 => rng.pick(&extreme),
            1 => rng.range(-300, -1),
            2..=4 => rng.range(506, 516),
            _ => rng.range(0, 520),
        }),
    }
}

/// The writers' fields that differ after a frame.
fn writer_differences(core: &RecordWriter, game: &GameWriter) -> Vec<&'static str> {
    [
        (core.packed.m == game.packed, "packed"),
        (core.steering == game.steering, "steering"),
        (core.body_roll == game.body_roll, "lean"),
        (core.compressions == game.compressions, "compressions"),
    ]
    .into_iter()
    .filter_map(|(same, what)| (!same).then_some(what))
    .collect()
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Written {
    records: usize,
    /// How often each flag bit was set, from bit 0.
    bits: [usize; 8],
    /// Records with all three position differences short, none written.
    unmoved: usize,
    /// Lean cut to ±127; a compression cut to 255; a negative one, whose sign bits spill.
    lean_cut: usize,
    compression_cut: usize,
    spill: usize,
    /// Steering that does not fit its byte.
    steering_cut: usize,
}

impl Written {
    fn count(&mut self, car: &CarSample, flag: u8, detail: bool) {
        self.records += 1;
        for (bit, n) in self.bits.iter_mut().enumerate() {
            *n += usize::from(flag & (1 << bit) != 0);
        }
        self.unmoved += usize::from(flag & flags::MOVED == 0);
        if detail {
            self.lean_cut += usize::from(!(-0x7F..=0x7F).contains(&(car.body_roll >> 3)));
            self.compression_cut += usize::from(car.compression.iter().any(|c| *c > 0x1FF));
            self.spill += usize::from(car.compression.iter().any(|c| *c < 0));
            self.steering_cut += usize::from(i8::try_from(car.steering >> 6).is_err());
        }
    }
}

/// Both writers on the same cars; returns the bytes, which are the same.
fn write_both(
    g: &mut GhostGame,
    what: &str,
    detail: bool,
    records: usize,
    n: &mut Written,
    mut next: impl FnMut(usize, &RecordWriter) -> CarSample,
) -> Vec<u8> {
    g.write_begin(detail, 1, 1, 31 * records as u32 + 0x31)
        .unwrap();
    let mut core = RecordWriter::default();
    let mut bytes = Vec::new();
    for i in 0..records {
        let car = next(i, &core);
        let record = core.write(&car, detail);
        bytes.extend(record.as_bytes());
        let game = g
            .write(car.matrix.m, car.steering, car.body_roll, car.compression)
            .unwrap();
        assert_eq!(game.position, bytes.len(), "{what}, record {i}: {car:?}");
        assert_eq!(
            writer_differences(&core, &game),
            [""; 0],
            "{what}, record {i}: {car:?}"
        );
        n.count(&car, record.as_bytes()[0], detail);
    }
    assert!(g.written().unwrap().0 == bytes, "{what}: other bytes");
    bytes
}

/// Both readers on a file, record by record.
fn read_both(g: &mut GhostGame, what: &str, file: &[u8]) -> usize {
    let game = g.load(file).unwrap().unwrap();
    g.restart(IDENTITY).unwrap();
    let mut before = AT_REWIND;
    let mut state = GhostState::default();
    for i in 0..game.ends.len() {
        let s = g.step().unwrap_or_else(|e| panic!("{what}: {e}"));
        let raw = RawRecord::parse(&game.data[before.position..]).unwrap();
        state.apply(&raw);
        let r = raw_differences(&raw, &before, &s);
        assert_eq!(r, [""; 0], "{what}, record {i}: {raw:?}");
        let d = state_differences(&state, &s);
        assert_eq!(d, [""; 0], "{what}, record {i}: {state:?}");
        before = Before::of(&s);
    }
    assert_eq!(before.position, game.data.len(), "{what}: all bytes read");
    game.ends.len()
}

#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn writers_agree_on_generated_drives() {
    built();
    let mut rng = Rng(0x6D36_0002);
    let mut g = open();
    let (mut n, mut bare) = (Written::default(), Written::default());
    let mut read = 0;
    for drive in 0..3000 {
        let detail = drive % 10 != 9;
        let what = format!("drive {drive}");
        let count = if detail { &mut n } else { &mut bare };
        let bytes = write_both(&mut g, &what, detail, 100, count, |_, w| {
            wild_sample(&mut rng, w)
        });
        read += read_both(&mut g, &what, &file_of(0, 0, 0, &[], &bytes));
    }
    eprintln!("{n:?}\nwithout detail: {bare:?}\nread back {read}");
    assert_eq!(read, 300_000);
    assert_eq!(
        n,
        Written {
            records: 270_000,
            bits: [
                198_569, 198_647, 185_570, 22_188, 123_537, 49_354, 164_238, 269_960
            ],
            unmoved: 74_921,
            lean_cut: 52_505,
            compression_cut: 98_409,
            spill: 87_713,
            steering_cut: 38_261,
        }
    );
    assert_eq!(
        bare,
        Written {
            records: 30_000,
            bits: [22_014, 22_042, 0, 2494, 13_729, 5535, 0, 0],
            unmoved: 8242,
            ..Written::default()
        }
    );
}

/// The writer's threshold, from both sides: every difference of up to 16 raw per axis, on both rows and the position at once.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn the_threshold_is_a_sum_of_squares_of_241() {
    built();
    let mut g = open();
    let (mut written, mut left_out) = (0, 0);
    let mut sums = (0, i32::MAX);
    for x in -16..=16 {
        for y in -16..=16 {
            for z in -16..=16 {
                // From where the writer stands, so that every record is a first one.
                let mut core = RecordWriter::default();
                let mut car = CarSample {
                    matrix: core.packed,
                    steering: 0,
                    body_roll: 0,
                    compression: [0; 4],
                };
                for row in 1..4 {
                    car.matrix.m[row] = fx::add3(car.matrix.m[row], [x, y, z]);
                }
                let record = core.write(&car, false);
                g.write_begin(false, 1, 1, 0x100).unwrap();
                g.write(car.matrix.m, 0, 0, [0; 4]).unwrap();
                assert_eq!(g.written().unwrap().0, record.as_bytes(), "{x} {y} {z}");
                let sum = x * x + y * y + z * z;
                if record.as_bytes()[0] == 0 {
                    left_out += 1;
                    sums.0 = sums.0.max(sum);
                } else {
                    written += 1;
                    sums.1 = sums.1.min(sum);
                }
            }
        }
    }
    assert_eq!(
        sums,
        (238, 241),
        "the largest left out, the smallest written"
    );
    assert_eq!((written, left_out), (20_422, 15_515));
}

/// The game stops recording, without notice, when 0x30 bytes or fewer are left. tmds-core's writer has no buffer and says so.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn the_games_writer_stops_at_the_end_of_its_buffer() {
    built();
    let mut rng = Rng(0x6D36_0003);
    let mut g = open();
    let mut stopped = 0;
    let sizes: Vec<u32> = (1..=0x31)
        .chain((0..200).map(|_| 0x32 + rng.below(1500) as u32))
        .collect();
    for size in sizes {
        g.write_begin(true, 1, 1, size).unwrap();
        let mut core = RecordWriter::default();
        let mut bytes = Vec::<u8>::new();
        for _ in 0..120 {
            let car = wild_sample(&mut rng, &core);
            let full = bytes.len() as u32 + 0x30 >= size;
            if !full {
                bytes.extend(core.write(&car, true).as_bytes());
            }
            let game = g
                .write(car.matrix.m, car.steering, car.body_roll, car.compression)
                .unwrap();
            assert_eq!(game.position, bytes.len(), "a buffer of {size}");
            assert_eq!(writer_differences(&core, &game), [""; 0]);
            stopped += usize::from(full);
        }
        assert!(g.written().unwrap().0 == bytes);
    }
    eprintln!("249 buffers, {stopped} records not written");
    assert_eq!(stopped, 22_948);
}

// ---- drives a car could make ----

fn to_raw(v: f64) -> i32 {
    (v * 4096.0).round() as i32
}

/// A car on a wavy circle: `laps` rounds in `records` records, turned along its way, with some steering, lean and suspension;
/// now and then a jump to another place of the circle.
struct Circle {
    centre: [f64; 3],
    radius: f64,
    height: f64,
    waves: f64,
    phase: f64,
    step: f64,
    angle: f64,
    jumps: bool,
}

impl Circle {
    fn new(rng: &mut Rng, laps: u32, records: usize, jumps: bool) -> Self {
        Self {
            centre: [320.0, 40.0, 320.0].map(|c| c + 100.0 * rng.signed()),
            radius: 60.0 + 50.0 * rng.signed(),
            height: 8.0 * rng.signed(),
            waves: f64::from(rng.range(1, 4)),
            phase: rng.signed(),
            // A little more than the laps, so that the last one ends.
            step: (f64::from(laps) + 0.15) * std::f64::consts::TAU / records as f64,
            angle: 0.0,
            jumps,
        }
    }
    /// Sets the pace: about `pace` u a record, slower in a tight circle, so that no step or turn looks like a jump. Returns the records
    /// for `laps` laps.
    fn paced(&mut self, laps: u32, pace: f64) -> usize {
        let around = (f64::from(laps) + 0.15) * std::f64::consts::TAU;
        let steepest = 0.3 * self.radius / self.waves;
        self.height = self.height.clamp(-steepest, steepest);
        self.step = (pace / (self.radius + (self.height * self.waves).abs())).min(0.05);
        (around / self.step) as usize
    }
    fn place(&self, a: f64) -> [f64; 3] {
        let [x, y, z] = self.centre;
        [
            x + self.radius * a.sin(),
            y + self.height * (self.waves * a + self.phase).sin(),
            z + self.radius * a.cos(),
        ]
    }
    /// Rows left, up, forward along the way, and the place.
    fn matrix(&self, a: f64, lean: f64) -> Mtx43 {
        let (p, q) = (self.place(a), self.place(a + 1e-4));
        let unit = |v: [f64; 3]| {
            let l = v.iter().map(|c| c * c).sum::<f64>().sqrt();
            v.map(|c| c / l)
        };
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let forward = unit([q[0] - p[0], q[1] - p[1], q[2] - p[2]]);
        let left = unit(cross([0.0, 1.0, 0.0], forward));
        let up = cross(forward, left);
        let (s, c) = lean.sin_cos();
        let turned: [f64; 3] = std::array::from_fn(|i| up[i] * c + left[i] * s);
        let left = cross(turned, forward);
        Mtx43 {
            m: [left, turned, forward, p].map(|r| r.map(to_raw)),
        }
    }
    fn next(&mut self, rng: &mut Rng, record: usize) -> CarSample {
        if record > 0 {
            self.angle += self.step * (1.0 + 0.3 * rng.signed());
            if self.jumps && rng.one_in(150) {
                self.angle -= rng.below(1000) as f64 / 1000.0;
            }
        }
        CarSample {
            matrix: self.matrix(self.angle, 0.2 * rng.signed()),
            steering: rng.range(-0x1000, 0x1000),
            body_roll: rng.range(-1020, 1020),
            compression: std::array::from_fn(|_| rng.range(0, 560)),
        }
    }
}

/// Drives a car could make are valid to tmds-core's whole decoder, and mean the same to both sides, speeds included.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn decoded_drives_agree() {
    built();
    let mut rng = Rng(0x6D36_0004);
    let mut g = open();
    let mut n = Written::default();
    let (mut jumps, mut over_999, mut records) = (0, 0, 0);
    for drive in 0..150 {
        let what = format!("drive {drive}");
        let len = rng.range(200, 900) as usize;
        let mut path = Circle::new(&mut rng, 2, len, drive % 2 == 1);
        let bytes = write_both(&mut g, &what, true, len, &mut n, |i, _| {
            path.next(&mut rng, i)
        });
        let file = file_of(0x1000, 0, 0, &[], &bytes);
        let core = Ghost::decode(&file).unwrap();
        assert_eq!(core.end(), &StreamEnd::Declared, "{what}");
        assert_eq!(core.records().len(), len, "{what}");
        g.load(&file).unwrap().unwrap();
        g.restart(IDENTITY).unwrap();
        for (i, r) in core.records().iter().enumerate() {
            let s = g.step().unwrap();
            assert_eq!(
                state_differences(&r.state(), &s),
                [""; 0],
                "{what}, record {i}"
            );
            if i > 0 {
                let kmh = core.speed_kmh(i).unwrap();
                assert_eq!(Some(s.speed), core.speed_raw(i), "{what}, record {i}");
                assert_eq!(s.speedometer, cells(kmh), "{what}, record {i}: {kmh}");
                over_999 += usize::from(kmh > 999);
            }
            jumps += usize::from(core.is_jump(i));
            records += 1;
        }
    }
    eprintln!("{records} records, {jumps} jumps, {over_999} above 999 km/h; {n:?}");
    assert_eq!((records, jumps, over_999), (83_696, 3036, 1783));
}

// ---- 4. splits ----

/// Every medal's times against every other's on the same track, as the HUD compares them.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn splits_between_medals_agree() {
    built();
    let mut g = open();
    let (mut pairs, mut points, mut behind) = (0, [0; 3], 0);
    for medals in ghosts().chunks(3) {
        assert_eq!(medals[0].id.medal, Medal::Bronze);
        for target in medals {
            g.load(&target.file).unwrap().unwrap();
            for driven in medals {
                let what = format!("{} against {}", driven.name, target.name);
                let (laps, count) = {
                    let h = driven.ghost.header();
                    (h.lap_count as i32, h.checkpoint_count)
                };
                for c in compare_splits(&driven.ghost, &target.ghost).unwrap() {
                    // The lap has moved on when the start line reports its checkpoint number (ghosts.md 6).
                    let (kind, number, left) = match c.point {
                        SplitPoint::Checkpoint { lap, checkpoint } => {
                            (0, Some(checkpoint as u8), laps - lap as i32)
                        }
                        SplitPoint::LapEnd { lap } => {
                            (1, Some((count - 1) as u8), laps - lap as i32 - 1)
                        }
                        SplitPoint::Finish => (2, None, 0),
                    };
                    let s = g.split(number, laps, left, c.time_raw as i32).unwrap();
                    assert_split(&what, &s, c.time_raw, c.other_time_raw);
                    assert_eq!(c.difference, split_difference(c.time_raw, c.other_time_raw));
                    points[kind] += 1;
                    behind += usize::from(!c.difference.is_ahead());
                }
                pairs += 1;
            }
        }
    }
    eprintln!("{pairs} pairs; checkpoints, lap ends, finishes {points:?}, {behind} behind");
    assert_eq!((pairs, points, behind), (810, [4923, 405, 810], 2043));
}

/// The sign and the digits for any two times.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn split_digits_agree() {
    built();
    let mut rng = Rng(0x6D36_0005);
    let mut g = open();
    let mut n = 0;
    let edges = [
        0,
        1,
        TICK,
        0xFFF,
        0x1000,
        60 << 12,
        HUD_MAX_TIME - 1,
        HUD_MAX_TIME,
        HUD_MAX_TIME + 1,
        i32::MAX,
        i32::MIN + 1,
        -1,
    ];
    for i in 0..4000 {
        let ghost = if i % 4 == 0 {
            rng.any() as u32
        } else {
            rng.range(0, HUD_MAX_TIME) as u32
        };
        g.load(&file_of(ghost, 1, 1, &[ghost], &[])).unwrap();
        for k in 0..8 {
            let difference = match k {
                0..=2 => rng.pick(&edges),
                3 => rng.any().max(i32::MIN + 1),
                _ => rng.range(-(200 << 12), 200 << 12),
            };
            let time = ghost.wrapping_add(difference as u32);
            let point = if k % 2 == 0 { None } else { Some(0) };
            let s = g.split(point, 1, 1, time as i32).unwrap();
            assert_split("made up", &s, time, ghost);
            n += 1;
        }
    }
    assert_eq!(n, 32_000);
}

/// The one difference where the two part: the game negates it in 32 bits, tmds-core saturates. It takes a ghost whose time is 2^31 raw
/// or more, so a crafted file: no recording has such a time, however long the clock runs.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn the_smallest_difference_is_zero_to_the_game() {
    built();
    let mut g = open();
    g.load(&file_of(0x8000_0000, 1, 1, &[0], &[])).unwrap();
    let s = g.split(None, 1, 1, 0).unwrap();
    let d = split_difference(0, 0x8000_0000);
    assert_eq!(d.raw, i32::MIN);
    assert_eq!(read_split(&s.difference), ('-', [0; 6]));
    assert_eq!(d.digits(), HudTime::from_raw(HUD_MAX_TIME), "tmds-core");
}

// ---- 5. a race driven by a ghost ----

/// A point the game's race passed, in tmds-core's terms.
fn point_of(t: &GameTrack, multilap: bool, s: &GameSplit) -> SplitPoint {
    let lap = (t.laps - s.laps_left) as u32;
    match s.checkpoint {
        None => SplitPoint::Finish,
        Some(n) if multilap && n == t.checkpoints - 1 => SplitPoint::LapEnd { lap: lap - 1 },
        Some(n) => SplitPoint::Checkpoint {
            lap,
            checkpoint: n as u32,
        },
    }
}

/// The points the game's race passes with the loaded ghost at the wheel: the record, and what the HUD shows.
fn game_race(
    g: &mut GhostGame,
    what: &str,
    ghost: &Ghost,
    t: &GameTrack,
    start: Rows,
) -> Vec<(usize, GameSplit)> {
    g.withhold_after(ghost.records().len()).unwrap();
    g.track(t).unwrap_or_else(|e| panic!("{what}: {e}"));
    g.restart(start).unwrap_or_else(|e| panic!("{what}: {e}"));
    let mut passed = Vec::new();
    for i in 0..ghost.records().len() {
        assert!(!ghost.is_jump(i), "{what}: a ghost does not return");
        let s = g
            .step()
            .unwrap_or_else(|e| panic!("{what}, record {i}: {e}"));
        assert_eq!(s.clock, i as i32 * TICK, "{what}: the clock at record {i}");
        passed.extend(s.passed.iter().map(|p| (i, *p)));
        if s.finished {
            break;
        }
    }
    passed
}

fn points_of(
    t: &GameTrack,
    multilap: bool,
    passed: &[(usize, GameSplit)],
) -> Vec<(SplitPoint, usize)> {
    passed
        .iter()
        .map(|(i, p)| (point_of(t, multilap, p), *i))
        .collect()
}

fn crossings(run: &TrackRun) -> Vec<(SplitPoint, usize)> {
    run.crossings.iter().map(|c| (c.point, c.record)).collect()
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Raced {
    checkpoints: usize,
    lap_ends: usize,
    /// By the number of laps, 1 to 3.
    finishes: [usize; 3],
    /// Points the ghost has a time for, and those it has reached exactly then.
    timed: usize,
    on_time: usize,
}

/// `run_track` against the game's race with the loaded ghost: the points and their records; at each the split against the ghost's
/// own time; and the table of times the game records.
fn same_race(
    g: &mut GhostGame,
    what: &str,
    ghost: &Ghost,
    track: &Track,
    t: &GameTrack,
    start: Rows,
    n: &mut Raced,
) {
    let core = run_track(ghost, track).unwrap_or_else(|e| panic!("{what}: {e}"));
    let multilap = ghost.is_multilap();
    let game = game_race(g, what, ghost, t, start);
    assert_eq!(points_of(t, multilap, &game), crossings(&core), "{what}");
    let count = t.checkpoints as u32;
    let mut table = vec![0; (t.laps * t.checkpoints) as usize];
    for (c, (_, p)) in core.crossings.iter().zip(&game) {
        let time = c.record as u32 * TICK as u32;
        assert_split(what, p, time, c.time_raw.unwrap_or(0));
        n.timed += usize::from(c.time_raw.is_some());
        n.on_time += usize::from(c.clock_ahead_ticks() == Some(0));
        match c.point {
            SplitPoint::Finish => n.finishes[t.laps as usize - 1] += 1,
            SplitPoint::Checkpoint { lap, checkpoint } => {
                table[(lap * count + checkpoint) as usize] = time;
                n.checkpoints += 1;
            }
            SplitPoint::LapEnd { lap } => {
                table[(lap * count + count - 1) as usize] = time;
                n.lap_ends += 1;
            }
        }
    }
    let recorded = g.written().unwrap().1;
    assert_eq!(recorded, table, "{what}: the times the game records");
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn races_of_every_medal_ghost_agree() {
    built();
    let (all, races) = (ghosts(), races());
    let mut g = open();
    let mut n = Raced::default();
    for l in all {
        let race = &races[&l.id.source.name()];
        let ghost = l.ghost.clone().with_track(&race.core).unwrap();
        g.load(&l.file).unwrap().unwrap();
        let (track, game) = (&race.core, &race.game);
        same_race(&mut g, &l.name, &ghost, track, game, race.start, &mut n);
    }
    eprintln!("{n:?}");
    // The damaged file's race does not end.
    assert_eq!(
        n,
        Raced {
            checkpoints: 1633,
            lap_ends: 134,
            finishes: [198, 9, 62],
            timed: 2036,
            on_time: 1854,
        }
    );
}

/// A trigger across the circle at an angle: turned, moved and scaled at random, so that some are passed near their edge and some
/// are missed.
fn random_trigger(rng: &mut Rng, path: &Circle, angle: f64) -> Mtx43 {
    let mut m = path.matrix(angle, 0.5 * rng.signed());
    let turn = fx::sin_cos_folded(rng.range(-3200, 3200)).unwrap();
    let mut rows = m.concat33(&Mtx43::rot_y(turn.0, turn.1));
    let (width, height) = (rng.range(0x4000, 0x3_0000), rng.range(0x4000, 0x3_0000));
    let off = [rng.signed(), rng.signed()].map(|s| to_raw(0.62 * s));
    for r in 0..2 {
        rows.m[r] = fx::scale3(rows.m[r], [width, height][r]);
        m.m[3] = fx::add3(m.m[3], fx::scale3(rows.m[r], off[r]));
    }
    rows.m[3] = m.m[3];
    rows
}

/// A race on made-up triggers for both sides. Only the base's environment and start piece are used.
struct MadeUp {
    core: Track,
    game: GameTrack,
}

/// `boxes`: the finish (`None`) first, as `RaceState::restart` makes them, then the checkpoints by number.
fn made_up(
    base: &Race,
    multilap: bool,
    laps: u32,
    start: Mtx43,
    boxes: &[(Option<u8>, Mtx43)],
) -> MadeUp {
    let gates = boxes.iter().filter(|b| b.0.is_some()).count() as i32;
    let count = gates + i32::from(multilap);
    let mut core = base.core.clone();
    core.table.lap_count = laps as u8;
    core.placement.checkpoint_count = count as u8;
    core.start.as_mut().unwrap().matrix = start;
    core.placement.triggers = boxes
        .iter()
        .map(|(k, m)| TriggerBox {
            kind: k.map_or(TriggerKind::Finish, |number| TriggerKind::Checkpoint {
                number,
            }),
            name: String::new(),
            piece: 0,
            matrix: *m,
        })
        .collect();
    // Piece 0 is the start; the checkpoints are the pieces after it.
    let start_id = base.game.pieces[base.game.start_piece as usize][0];
    let own = if multilap { gates } else { 0xFF };
    let game = GameTrack {
        environment: base.game.environment,
        laps: laps as i32,
        checkpoints: count,
        pieces: std::iter::once([start_id, own])
            .chain((0..gates).map(|k| [0, k]))
            .collect(),
        start_piece: 0,
        triggers: boxes
            .iter()
            .map(|(k, m)| GameTrigger {
                name: String::new(),
                checkpoint: k.is_some(),
                piece: k.map(|k| i32::from(k) + 1),
                matrix: m.m,
            })
            .collect(),
    };
    MadeUp { core, game }
}

/// A race of the ROM in this environment, with or without laps.
fn base(environment: i32, multilap: bool) -> &'static Race {
    races()
        .values()
        .find(|r| {
            let p = &r.core.placement;
            r.game.environment == environment
                && p.pieces[p.start.unwrap()].has_role(Role::Multilap) == multilap
        })
        .unwrap_or_else(|| panic!("no such track in environment {environment}"))
}

/// A finish line, or two of them, and one to five checkpoints around the circle; the angles of the checkpoints.
fn random_boxes(
    rng: &mut Rng,
    path: &Circle,
    multilap: bool,
    two: bool,
) -> (Vec<(Option<u8>, Mtx43)>, Vec<f64>) {
    let round = std::f64::consts::TAU;
    let gates = rng.range(1, 5) as u8;
    let first = if multilap { 0.05 } else { 0.98 };
    let mut boxes = vec![(None, random_trigger(rng, path, first * round))];
    if two {
        let at = rng.below(1000) as f64 / 1000.0;
        boxes.push((None, random_trigger(rng, path, at * round)));
    }
    let mut angles = Vec::new();
    for k in 0..gates {
        let at = (f64::from(k) + 1.0) / (f64::from(gates) + 1.5) * round;
        boxes.push((Some(k), random_trigger(rng, path, at)));
        angles.push(at);
    }
    (boxes, angles)
}

fn moved(m: &Mtx43, by: [i32; 3]) -> Mtx43 {
    let mut m = *m;
    m.m[3] = fx::add3(m.m[3], by);
    m
}

/// A step of 20 to 240 raw in any direction: a car settling on its springs, on any slope.
fn small_step(rng: &mut Rng) -> [i32; 3] {
    let v = [rng.signed(), rng.signed(), rng.signed()];
    let l = v.iter().map(|c| c * c).sum::<f64>().sqrt().max(1e-6);
    let size = f64::from(rng.range(20, 240));
    v.map(|c| (c / l * size).round() as i32)
}

/// Made-up races on made-up triggers: far more crossings near an edge than the ROM has, every other race with two finish lines, half
/// of them from a start matrix next to record 0.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn made_up_races_agree() {
    built();
    races();
    let mut rng = Rng(0x6D36_0006);
    let mut g = open();
    let (mut two_lines, mut raced, mut n) = ([0; 2], Raced::default(), Written::default());
    for run in 0..600 {
        let what = format!("race {run}");
        let multilap = run % 2 == 0;
        let two = run % 4 < 2;
        let laps = if multilap { rng.range(1, 3) as u32 } else { 1 };
        let mut path = Circle::new(&mut rng, laps, 1, false);
        let pace = 1.5 + 0.8 * rng.signed();
        let len = path.paced(laps, pace);
        let mut start = path.matrix(0.0, 0.0);
        if run % 8 < 4 {
            start = moved(&start, small_step(&mut rng));
        }
        let (boxes, _) = random_boxes(&mut rng, &path, multilap, two);
        let t = made_up(base(run / 2 % 3, multilap), multilap, laps, start, &boxes);

        let bytes = write_both(&mut g, &what, true, len, &mut n, |i, _| {
            path.next(&mut rng, i)
        });
        let count = t.game.checkpoints as u32;
        let times: Vec<u32> = (0..laps * count)
            .map(|_| rng.pick(&[0, 1, 2, 3]) * rng.below(100_000) as u32)
            .collect();
        let file = file_of(rng.below(200_000) as u32 + 1, laps, count, &times, &bytes);
        let ghost = Ghost::decode(&file).unwrap().with_track(&t.core).unwrap();
        assert_eq!(
            (ghost.records().len(), ghost.is_multilap()),
            (len, multilap)
        );
        g.load(&file).unwrap().unwrap();
        let before = raced.finishes.iter().sum::<usize>();
        same_race(&mut g, &what, &ghost, &t.core, &t.game, start.m, &mut raced);
        two_lines[usize::from(two)] += raced.finishes.iter().sum::<usize>() - before;
    }
    eprintln!("600 races: {raced:?}; finishes with one line and with two {two_lines:?}");
    assert_eq!(
        raced,
        Raced {
            checkpoints: 1730,
            lap_ends: 137,
            finishes: [141, 36, 42],
            timed: 1593,
            on_time: 1,
        }
    );
    assert_eq!(two_lines, [102, 117]);
}

/// Triggers right in front of the start count at record 0, in the direction of the step from the start matrix; from a car that has
/// not moved, towards +z.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn record_0_agrees_in_front_of_a_trigger() {
    built();
    races();
    let mut g = open();
    // The car faces +x and drives that way, 0.5 u a record. A checkpoint across z beside it, or across x in front of it.
    let place = |x: i32| Mtx43 {
        m: [
            [0, 0, -0x1000],
            [0, 0x1000, 0],
            [0x1000, 0, 0],
            [0x10_0000 + x, 0x2000, 0x10_0000],
        ],
    };
    let mut writer = RecordWriter::default();
    let mut bytes = Vec::new();
    for i in 0..40 {
        let car = CarSample {
            matrix: place(0x800 * i),
            steering: 0,
            body_roll: 0,
            compression: [0; 4],
        };
        bytes.extend(writer.write(&car, true).as_bytes());
    }
    let beside = |z: i32| Mtx43 {
        m: [
            [0x8000, 0, 0],
            [0, 0x8000, 0],
            [0, 0, 0x1000],
            [0x10_0000, 0x2000, 0x10_0000 + z],
        ],
    };
    let ahead = Mtx43 {
        m: [
            [0, 0, 0x8000],
            [0, 0x8000, 0],
            [0x1000, 0, 0],
            [0x10_1000, 0x2000, 0x10_0000],
        ],
    };
    let file = file_of(1, 1, 1, &[1], &bytes);
    // The step from the start matrix to record 0, the checkpoint, and the record at which it counts.
    let still = [0, 0, 0];
    for (step, checkpoint, record) in [
        (still, beside(0x1000), Some(0)),
        (still, beside(0x4000), None),
        (still, beside(-0x1000), None),
        // Looking along +z it is not seen; along the drive, from record 1 on, it is.
        (still, ahead, Some(1)),
        ([0, 0, 100], beside(0x1000), Some(0)),
        ([0, 0, -100], beside(0x1000), None),
        ([0, 0, -100], beside(-0x1000), Some(0)),
        ([0, -100, 0], beside(0x1000), None),
        ([100, 0, 0], ahead, Some(0)),
    ] {
        let what = format!("a step of {step:?}, checkpoint {:?}", checkpoint.m[3]);
        let start = moved(&place(0), step.map(|c| -c));
        let boxes = [(None, beside(-0x20_0000)), (Some(0), checkpoint)];
        let t = made_up(base(0, false), false, 1, start, &boxes);
        let ghost = Ghost::decode(&file).unwrap().with_track(&t.core).unwrap();
        g.load(&file).unwrap().unwrap();
        let game = game_race(&mut g, &what, &ghost, &t.game, start.m);
        let game = points_of(&t.game, false, &game);
        assert_eq!(
            game,
            crossings(&run_track(&ghost, &t.core).unwrap()),
            "{what}"
        );
        let records: Vec<usize> = game.iter().map(|c| c.1).collect();
        assert_eq!(records, Vec::from_iter(record), "{what}");
    }
}

// ---- a live race, recorded, with returns to checkpoints ----

/// How far each car moves in the update of a return, on flat ground: from the start matrix `trackSceneSetStartPoint` makes, 0xB8 raw
/// under the ground it hit, through the 16 steps of `LocalPlayer::placeAtStart` and the update's own. By the game's physics.
fn settling() -> [[i32; 3]; 3] {
    let vfs = vfs();
    let read = |p: &str| vfs.read_path(p).unwrap().into_owned();
    let arm9 = rom().arm9().expect("ARM9");
    let files = CarFiles::new(
        &read(cars::VEHICLES_PATH),
        &read(cars::SKIN_SHOP_PATH),
        &arm9[0xD_438C..0xD_438C + SIN_COS_TABLE_BYTES],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    // GraphicsManager::getModelSize of the car's near model, as the car oracle's test has it.
    let sizes = Environment::ALL.map(|e| {
        let name = cars::skin_model(e, 0, cars::Look::RaceNear).unwrap();
        let info = G3dFile::new(&read(&model_file(&name)))
            .and_then(|f| f.model_info(0))
            .unwrap_or_else(|x| panic!("{name}: {x}"));
        [3, 4, 5].map(|i| fx::mul(info.box_[i].into(), info.pos_scale))
    });
    let mut g = CarGame::open(&files).unwrap_or_else(|e| panic!("{e}"));
    g.load([true; 3], 0).unwrap();
    Environment::ALL.map(|e| {
        g.car(e.index(), 0, false, sizes[e.index()]).unwrap();
        let mut start = Mtx43::IDENTITY.m;
        start[3] = [0x10_0000, -0xB8, 0x10_0000];
        g.put_down(start).unwrap();
        let steps: Vec<Rows> = (0..18).map(|_| g.step().unwrap().0.matrix).collect();
        // It stands still by then: the next update looks towards +z.
        assert_eq!((steps[15][3], steps[16][3]), (steps[16][3], steps[17][3]));
        fx::sub3(steps[16][3], start[3])
    })
}

/// One update of a live race: a return to a checkpoint, if any, and where the physics' step then leaves the car.
#[derive(Clone, Copy)]
struct Update {
    back: Option<Mtx43>,
    after: Mtx43,
}

const fn driven(after: Mtx43) -> Update {
    Update { back: None, after }
}

/// What a live race did.
struct Driven {
    /// The points passed, by update.
    passed: Vec<(SplitPoint, usize)>,
    /// Checkpoints that the update of the finish passed after it: the race is over for `run_track`, but the game's loop over the
    /// triggers goes on.
    after_finish: usize,
    /// The update of the first crossing of a multilap track's line, which counts nothing.
    left_start: Option<usize>,
    /// The game's recording of it, as a file.
    file: Vec<u8>,
}

/// Drives a live race with the game's code. The first update is the countdown's, the second the first one recorded. The race stops one
/// update after its finish, so that the recording has the place where it ended; the last update of all is there for that, too.
fn drive(
    g: &mut GhostGame,
    what: &str,
    t: &MadeUp,
    multilap: bool,
    start: Mtx43,
    updates: &[Update],
    error: ReturnError,
) -> Driven {
    let (laps, count) = (t.game.laps as u32, t.game.checkpoints as u32);
    // The HUD needs a target; its split is compared elsewhere.
    g.load(&file_of(
        1,
        laps,
        count,
        &vec![0; (laps * count) as usize],
        &[],
    ))
    .unwrap();
    g.track(&t.game).unwrap();
    g.live_begin(start.m, 31 * updates.len() as u32 + 0x40)
        .unwrap();
    let (mut passed, mut left_start, mut finish) = (Vec::new(), None, None);
    let mut from = start.m[3];
    for (k, u) in updates.iter().enumerate() {
        if k == 1 {
            g.live_start().unwrap();
        }
        let back = u.back.map(|m| GameReturn { to: m.m, error });
        let s = g
            .live_step(u.after.m, back)
            .unwrap_or_else(|e| panic!("{what}, update {k}: {e}"));
        // Player::reset has put the player on the start matrix, so the update's movement is the physics' step alone.
        if let (Some(m), true) = (u.back, error != ReturnError::NoReset) {
            from = m.m[3];
        }
        let step = fx::sub3(u.after.m[3], from);
        assert_eq!(s.velocity, fx::scale3(step, REFRESH_RATE), "{what}: {k}");
        from = u.after.m[3];
        // The last update only records the one before.
        if finish.is_some() || k + 1 == updates.len() {
            break;
        }
        passed.extend(s.passed.iter().map(|p| (point_of(&t.game, multilap, p), k)));
        if !s.skip_finish_line {
            left_start = left_start.or(Some(k));
        }
        finish = s.finished.then_some(s.clock as u32);
    }
    let (bytes, times) = g.written().unwrap();
    let end = passed.iter().position(|p| p.0 == SplitPoint::Finish);
    let after_finish = end.map_or(0, |i| passed.split_off(i + 1).len());
    Driven {
        passed,
        after_finish,
        left_start,
        file: file_of(finish.unwrap_or(1).max(1), laps, count, &times, &bytes),
    }
}

/// `run_track` on the recording of a live race. Record k is where the car stood when update k + 1 began: after update k's step, or on
/// the respawn point when update k + 1 is a return.
fn run_recording(what: &str, t: &MadeUp, updates: &[Update], file: &[u8]) -> (Ghost, TrackRun) {
    let ghost = Ghost::decode(file).unwrap().with_track(&t.core).unwrap();
    assert_eq!(ghost.end(), &StreamEnd::Declared, "{what}");
    for (k, r) in ghost.records().iter().enumerate() {
        let next = updates[k + 1].back;
        let place = next.unwrap_or(updates[k].after).m[3];
        assert_eq!(r.position(), place, "{what}, record {k}");
        assert_eq!(ghost.is_jump(k), next.is_some(), "{what}, record {k}");
    }
    let run = run_track(&ghost, &t.core).unwrap();
    (ghost, run)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Live {
    races: usize,
    returns: usize,
    points: usize,
    finishes: [usize; 3],
    /// Points passed in the update of a return, and in the ones after it while the car stands.
    in_the_return: usize,
    standing: usize,
    /// Races with a point, or the first crossing of the line, in the last update before a return, which no recording holds; and those
    /// of them where `run_track` finds other points for it.
    lost: usize,
    lost_differ: usize,
    /// Checkpoints passed in the update of the finish, after it.
    after_finish: usize,
    /// Races that no longer agree with a deliberate error in the returns.
    without_reset: usize,
    tested_twice: usize,
}

/// The game's own order, live: the player drives, returns to checkpoints and is recorded; `run_track` finds the same points in the
/// recording, each at the record after the update in which the game counted it.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn recorded_races_with_returns_agree() {
    built();
    races();
    let flat = settling();
    for [x, y, z] in flat {
        assert_eq!((x, z), (0, 0), "straight up or down");
        assert!(y.abs() > 15, "a step the recording holds");
    }
    let mut rng = Rng(0x6D36_0009);
    let mut g = open();
    let mut n = Live::default();
    for race in 0..600 {
        let what = format!("race {race}");
        let multilap = race % 2 == 0;
        let laps = if multilap { rng.range(1, 3) as u32 } else { 1 };
        let environment = race / 2 % 3;
        let mut path = Circle::new(&mut rng, laps, 1, false);
        let pace = 1.5 + 0.8 * rng.signed();
        let len = path.paced(laps, pace);
        let (boxes, gates) = random_boxes(&mut rng, &path, multilap, race % 4 < 2);
        let settle = |rng: &mut Rng| {
            if rng.one_in(3) {
                flat[environment as usize]
            } else {
                small_step(rng)
            }
        };

        // The countdown's first update settles the car; the first recorded one leaves it there.
        let start = path.matrix(0.0, 0.0);
        let rest = moved(&start, settle(&mut rng));
        let mut updates = vec![driven(rest), driven(rest)];
        let mut stands = vec![false, false];
        while updates.len() < 2 * len {
            let here = updates[updates.len() - 1];
            if rng.one_in(60) && here.back.is_none() {
                // Shortly before a checkpoint, or anywhere on the last stretch.
                let lap = (path.angle / std::f64::consts::TAU).floor() * std::f64::consts::TAU;
                let angle = if rng.one_in(3) {
                    path.angle - rng.below(1000) as f64 / 1000.0
                } else {
                    let ahead = 4.0 * rng.below(1000) as f64 / 1000.0;
                    lap + rng.pick(&gates) - ahead / path.radius
                };
                let to = path.matrix(angle, 0.0);
                // From the record before, which is the place one update back: a jump to tmds-core.
                let before = updates[updates.len() - 2].after;
                let gap = fx::sub3(to.m[3], before.m[3]).map(fx::to_f64);
                if gap.iter().map(|c| c * c).sum::<f64>() > 4.5 * 4.5 {
                    path.angle = angle;
                    let after = moved(&to, settle(&mut rng));
                    updates.push(Update {
                        back: Some(to),
                        after,
                    });
                    stands.push(false);
                    for _ in 0..rng.below(4) {
                        updates.push(driven(after));
                        stands.push(true);
                    }
                    continue;
                }
            }
            updates.push(driven(path.next(&mut rng, 1).matrix));
            stands.push(false);
        }
        updates.push(driven(updates[updates.len() - 1].after));
        stands.push(true);

        let t = made_up(base(environment, multilap), multilap, laps, start, &boxes);
        let mut game = |error| drive(&mut g, &what, &t, multilap, start, &updates, error);
        let live = game(ReturnError::None);
        let passed = live.passed;
        let (ghost, run) = run_recording(&what, &t, &updates, &live.file);
        n.races += 1;
        n.after_finish += live.after_finish;
        n.returns += (0..ghost.records().len())
            .filter(|k| ghost.is_jump(*k))
            .count();
        // The place after the last update before a return is never recorded: the respawn point takes its record.
        let counted = passed.iter().map(|p| p.1).chain(live.left_start);
        let lost = |k: usize| updates.get(k + 1).is_some_and(|u| u.back.is_some());
        if counted.into_iter().any(lost) {
            n.lost += 1;
            n.lost_differ += usize::from(passed != crossings(&run));
            continue;
        }
        assert_eq!(passed, crossings(&run), "{what}");
        n.points += passed.len();
        n.finishes[laps as usize - 1] += usize::from(run.finish().is_some());
        for c in &run.crossings {
            n.in_the_return += usize::from(updates[c.record].back.is_some());
            n.standing += usize::from(c.record > 1 && stands[c.record]);
            // The game's clock had not ticked yet (ghosts.md 7.2: "what the retail code gives"). 0 looks like no time.
            if c.record > 1 && c.point != SplitPoint::Finish {
                assert_eq!(c.clock_ahead_ticks(), Some(-1), "{what}: {c:?}");
            }
        }
        // The deliberate errors, against the same recording.
        n.without_reset += usize::from(game(ReturnError::NoReset).passed != passed);
        n.tested_twice += usize::from(game(ReturnError::TestedTwice).passed != passed);
    }
    eprintln!("{n:?}; settling on flat ground {flat:?}");
    assert_eq!(
        n,
        Live {
            races: 600,
            returns: 8709,
            points: 1821,
            finishes: [117, 23, 14],
            in_the_return: 138,
            standing: 109,
            lost: 21,
            lost_differ: 19,
            after_finish: 1,
            without_reset: 327,
            tested_twice: 144,
        }
    );
}

/// A return to 2 u before a checkpoint that is still armed. The game's test in that update goes along the car's settling step, on flat
/// ground straight up or down, and passes nothing; a car that then stands looks towards +z, one update later.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_return_in_front_of_an_armed_checkpoint() {
    built();
    races();
    let flat = settling()[0];
    let mut g = open();
    let at = |z: i32| moved(&Mtx43::IDENTITY, [0x10_0000, 0x2000, 0x10_0000 + z]);
    let mut gate = at(0xA000);
    gate.m[0] = [0x1_0000, 0, 0];
    gate.m[1] = [0, 0x1_0000, 0];
    let mut line = gate;
    line.m[3] = [0; 3];
    let boxes = [(None, line), (Some(0), gate)];
    let t = made_up(base(0, false), false, 1, at(0), &boxes);
    let back = at(0x8000);
    let cp = SplitPoint::Checkpoint {
        lap: 0,
        checkpoint: 0,
    };
    let mut run = |first: [i32; 3], then: &[Mtx43], error| {
        let after = moved(&back, first);
        let mut updates: Vec<Update> = [0, 0, 0x1000, 0x2000].map(|z| driven(at(z))).to_vec();
        updates.push(Update {
            back: Some(back),
            after,
        });
        updates.extend(then.iter().map(|m| driven(*m)));
        updates.push(driven(updates[updates.len() - 1].after));
        let live = drive(&mut g, "a return", &t, false, at(0), &updates, error);
        let (ghost, run) = run_recording("a return", &t, &updates, &live.file);
        // Update 4 is the return: record 3 the respawn point, record 4 the settled car.
        assert!(ghost.is_jump(3));
        (live.passed, crossings(&run))
    };
    let rest = moved(&back, flat);
    let away = [at(0x7000), at(0x6000), at(0x5000)];
    let none = ReturnError::None;
    assert_eq!(run(flat, &away, none), (vec![], vec![]), "drives away");
    let stands = (vec![(cp, 5)], vec![(cp, 5)]);
    assert_eq!(run(flat, &[rest, rest], none), stands, "stands");
    let forwards = (vec![(cp, 4)], vec![(cp, 4)]);
    assert_eq!(run([0, 0, 100], &away, none), forwards, "settles forwards");
    // One more test at the respawn point itself, before the step, would count what the game does not.
    let twice = run(flat, &away, ReturnError::TestedTwice);
    assert_eq!(twice, (vec![(cp, 4)], vec![]), "tested twice");
}

// ---- 6. deliberate errors, refusals ----

/// One bit of a field wrong on the game's side only (8 units: normalising can swallow a single one): each shows, at the record where
/// it is, and in the fields it should.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn a_wrong_bit_in_a_record_is_noticed() {
    built();
    let mut rng = Rng(0x6D36_0007);
    let mut g = open();
    let mut path = Circle::new(&mut rng, 1, 60, false);
    let mut n = Written::default();
    let bytes = write_both(&mut g, "the drive", true, 60, &mut n, |i, _| {
        path.next(&mut rng, i)
    });
    // (flag, the raw field, the fields of the state)
    let shown = "shown matrix";
    let cases: [(u8, &str, &[&str]); 6] = [
        (flags::UP, "up", &["packed", shown]),
        (flags::FORWARD, "forward", &["packed", shown]),
        (flags::POSITION_XYZ, "position", &["packed", shown]),
        (flags::STEERING, "steering", &["steering"]),
        (flags::LEAN, "lean", &["lean"]),
        (flags::COMPRESSIONS, "compressions", &["compressions"]),
    ];
    for (flag, field, state_fields) in cases {
        // Record 30 or the next one that has the field.
        let (mut at, mut record) = (0, 0);
        let offset = loop {
            let raw = RawRecord::parse(&bytes[at..]).unwrap();
            if record >= 30 && raw.flags & flag != 0 {
                let size = |bit: u8, n: usize| if raw.flags & bit != 0 { n } else { 0 };
                let rows = size(flags::UP, 6) + size(flags::FORWARD, 6);
                let position = match raw.position {
                    None => 0,
                    Some(PositionField::Xz(_)) => 4,
                    Some(PositionField::Xyz(_)) => 6,
                    Some(PositionField::Absolute(_)) => 12,
                };
                let steering = rows + position;
                let lean = steering + size(flags::STEERING, 1);
                break 1 + match flag {
                    flags::UP => 0,
                    flags::FORWARD => size(flags::UP, 6),
                    flags::POSITION_XYZ => rows,
                    flags::STEERING => steering,
                    flags::LEAN => lean,
                    _ => lean + size(flags::LEAN, 1),
                };
            }
            at += raw.len;
            record += 1;
        };
        let mut wrong = bytes.clone();
        wrong[at + offset] ^= 8;
        g.load(&file_of(0, 0, 0, &[], &wrong)).unwrap().unwrap();
        g.restart(IDENTITY).unwrap();
        let mut before = AT_REWIND;
        let mut state = GhostState::default();
        for i in 0..=record {
            let s = g.step().unwrap();
            let raw = RawRecord::parse(&bytes[before.position..]).unwrap();
            state.apply(&raw);
            let (r, d) = (
                raw_differences(&raw, &before, &s),
                state_differences(&state, &s),
            );
            if i < record {
                assert_eq!((r.len(), d.len()), (0, 0), "{field}: before the error");
            } else {
                assert_eq!((r, d), (vec![field], state_fields.to_vec()), "{field}");
            }
            before = Before::of(&s);
        }
    }

    // The writer: a car that is one stored unit off.
    let car = CarSample {
        matrix: Mtx43::IDENTITY,
        steering: 64,
        body_roll: 8,
        compression: [2; 4],
    };
    let mut core = RecordWriter::default();
    core.write(&car, true);
    let mut wrong = |change: fn(&mut CarSample)| {
        let mut car = car;
        change(&mut car);
        g.write_begin(true, 1, 1, 0x100).unwrap();
        let game = g
            .write(car.matrix.m, car.steering, car.body_roll, car.compression)
            .unwrap();
        writer_differences(&core, &game)
    };
    assert_eq!(wrong(|_| ()), [""; 0]);
    assert_eq!(wrong(|c| c.steering = 63), ["steering"]);
    assert_eq!(wrong(|c| c.body_roll = 7), ["lean"]);
    assert_eq!(wrong(|c| c.compression[2] = 1), ["compressions"]);
    assert_eq!(wrong(|c| c.matrix.m[3] = [15, 4, 0]), ["packed"]);
}

/// On the ROM's races: a trigger moved by a quarter of a unit, the look-ahead of another environment, a time one tick off.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn a_wrong_race_is_noticed() {
    built();
    let (all, races) = (ghosts(), races());
    let mut g = open();
    let (mut moved, mut tried, mut looked, mut timed) = (0, 0, 0, 0);
    let golds: Vec<&Loaded> = all.iter().filter(|l| l.id.medal == Medal::Gold).collect();
    for l in &golds {
        let race = &races[&l.id.source.name()];
        let ghost = l.ghost.clone().with_track(&race.core).unwrap();
        let multilap = ghost.is_multilap();
        let core = run_track(&ghost, &race.core).unwrap();
        g.load(&l.file).unwrap().unwrap();
        let mut race_on = |t: &GameTrack| {
            let game = game_race(&mut g, &l.name, &ghost, t, race.start);
            points_of(t, multilap, &game) != crossings(&core)
        };
        assert!(!race_on(&race.game), "{}", l.name);

        // Every trigger a quarter of a unit along its normal (row 2, one long).
        let mut t = race.game.clone();
        for trigger in &mut t.triggers {
            let m = &mut trigger.matrix;
            m[3] = fx::add3(m[3], m[2].map(|c| c >> 2));
        }
        moved += usize::from(race_on(&t));

        // Another environment tells another look-ahead, but also other multilap pieces: only for tracks without laps.
        if !multilap {
            let mut t = race.game.clone();
            t.environment = (t.environment + 1) % 3;
            if t.pieces[t.start_piece as usize][0] != [23, 16, 18][t.environment as usize] {
                tried += 1;
                looked += usize::from(race_on(&t));
            }
        }

        // The finish a tick late, against the difference of 0 it should be.
        let finish = ghost.header().finish_time;
        let late = g.split(None, 1, 0, finish as i32 + TICK).unwrap();
        let right = split_difference(finish, finish);
        timed += usize::from(read_split(&late.difference) != ('-', right.digits().digits()));
    }
    eprintln!(
        "of 90 golds: {moved} with moved triggers, {looked} of {tried} with another look-ahead, {timed} with a wrong time"
    );
    assert_eq!((moved, looked, tried, timed), (69, 64, 65, 90));
}

#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn what_the_game_cannot_take_is_refused() {
    built();
    let mut g = open();
    fn refused<T: std::fmt::Debug>(what: &str, r: Result<T, OracleError>) {
        assert!(
            matches!(r, Err(OracleError::GhostsRejected(_))),
            "{what}: {r:?}"
        );
    }
    let track = GameTrack {
        environment: 0,
        laps: 1,
        checkpoints: 1,
        pieces: vec![[1, 0xFF], [2, 0]],
        start_piece: 0,
        triggers: vec![GameTrigger {
            name: String::new(),
            checkpoint: true,
            piece: Some(1),
            matrix: IDENTITY,
        }],
    };
    // Out of order.
    refused("a step", g.step());
    refused("a time", g.checkpoint_time(0, 0));
    refused("a track", g.track(&track));
    refused("a start", g.restart(IDENTITY));
    refused("a split", g.split(None, 1, 1, 0));
    refused("withholding", g.withhold_after(0));
    refused("a frame", g.write(IDENTITY, 0, 0, [0; 4]));
    refused("a stored time", g.set_checkpoint_time(0, 0, 1));
    // Files.
    refused("nothing", g.load(&[]));
    refused("three bytes", g.load(&[4, 0, 0]));
    refused("half a header", g.load(&[4, 0, 0, 0, 1, 2]));
    let whole = file_of(1, 1, 2, &[5, 6], &[8, 1, 0, 0, 0, 0x40, 9]);
    refused("half a table", g.load(&whole[..26]));
    refused("counts that wrap", {
        g.load(&file_of(1, 0x1_0000, 0x1_0000, &[], &[]))
    });
    let mut huge = whole.clone();
    huge[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    refused("4 GiB of data", g.load(&huge));
    // A record that is not whole never reaches the game: cut by the file, and by the declared size.
    for cut in [1, 4] {
        let mut short = whole[..whole.len() - cut].to_vec();
        let f = g.load(&short).unwrap().unwrap();
        let records = if cut == 1 { 1 } else { 0 };
        assert_eq!(f.ends.len(), records);
        g.restart(IDENTITY).unwrap();
        for _ in 0..records {
            g.step().unwrap();
        }
        refused("the file's end", g.step());
        short = whole.clone();
        short[8..12].copy_from_slice(&(7 - cut as u32).to_le_bytes());
        assert_eq!(g.load(&short).unwrap().unwrap().ends.len(), records);
        g.restart(IDENTITY).unwrap();
        for _ in 0..records {
            g.step().unwrap();
        }
        refused("the size's end", g.step());
    }
    // Calls with a file.
    assert_eq!(g.load(&whole).unwrap().unwrap().ends, [5, 7]);
    refused("a step without a start", g.step());
    refused("more than there is", g.withhold_after(3));
    refused("checkpoint 255", g.split(Some(255), 1, 1, 0));
    let wrong = |change: fn(&mut GameTrack)| {
        let mut t = track.clone();
        change(&mut t);
        t
    };
    for (what, t) in [
        ("no laps", wrong(|t| t.laps = 0)),
        ("an environment", wrong(|t| t.environment = 3)),
        ("a start piece", wrong(|t| t.start_piece = 2)),
        ("no pieces", wrong(|t| t.pieces.clear())),
        ("128 pieces", wrong(|t| t.pieces.resize(128, [0, 0]))),
        (
            "a checkpoint's piece",
            wrong(|t| t.triggers[0].piece = Some(2)),
        ),
        (
            "a checkpoint without one",
            wrong(|t| t.triggers[0].piece = None),
        ),
        ("65 triggers", {
            wrong(|t| t.triggers = vec![t.triggers[0].clone(); 65])
        }),
    ] {
        refused(what, g.track(&t));
    }
    assert_eq!(g.track(&track), Ok(()));
    // Buffers.
    refused("no buffer", g.write_begin(true, 1, 1, 0));
    refused(
        "a large one",
        g.write_begin(true, 1, 1, MAX_WRITE_BUFFER + 1),
    );
    refused("a large table", g.write_begin(true, 256, 1, 0x100));
}

/// `setCheckpointTime`: read back through a file by both lookups.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR"]
fn recorded_times_read_back() {
    built();
    let mut rng = Rng(0x6D36_0008);
    let mut g = open();
    let mut stored = 0;
    for _ in 0..200 {
        let (laps, count) = (rng.range(1, 5) as u32, rng.range(1, 9) as u32);
        g.write_begin(true, laps, count, 0x100).unwrap();
        // The table as setCheckpointTime should fill it: the last checkpoint belongs to the lap before, except in lap 0.
        let mut expected = vec![0; (laps * count) as usize];
        let entry = |checkpoint: u32, lap: u32| {
            let lap = if checkpoint == count - 1 {
                lap.saturating_sub(1)
            } else {
                lap
            };
            (lap * count + checkpoint) as usize
        };
        for _ in 0..20 {
            let (checkpoint, lap) = (rng.below(11) as u32, rng.below(7) as u32);
            let time = rng.any() as u32;
            g.set_checkpoint_time(checkpoint, lap, time).unwrap();
            if let Some(e) = expected.get_mut(entry(checkpoint, lap)) {
                *e = time;
                stored += 1;
            }
        }
        let (_, times) = g.written().unwrap();
        assert_eq!(times, expected);
        let file = file_of(1, laps, count, &times, &[]);
        let core = Ghost::decode(&file).unwrap();
        g.load(&file).unwrap().unwrap();
        for checkpoint in 0..11 {
            for lap in 0..7 {
                let time = expected.get(entry(checkpoint, lap)).copied().unwrap_or(0);
                assert_eq!(core.checkpoint_time(checkpoint, lap), time);
                assert_eq!(g.checkpoint_time(checkpoint, lap), Ok(time));
            }
        }
    }
    assert_eq!(stored, 1194);
}
