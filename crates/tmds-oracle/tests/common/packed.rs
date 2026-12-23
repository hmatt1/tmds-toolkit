//! What the custom track and the save tests share: the ROM's files for both sides, made-up headers and pieces, tracks packed by the
//! game, and the comparison of two headers.
//!
//! **Privacy:** names are invented, and nothing here prints a name or a byte of a track or a save: comparisons say which field differs.
#![allow(dead_code)]

use std::sync::OnceLock;

use crate::common::rom_bytes;
use tmds_core::custom::TrackHeader;
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TimeOfDay, Track, TrackKind, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_oracle::game_code_built;
use tmds_oracle::tracks::{
    CUSTOM, GameTrackInfo, SIN_COS_TABLE_BYTES, Setup, TrackFiles, TrackGame,
};

pub fn built() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
}

pub fn rom() -> &'static Rom<'static> {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    static ROM: OnceLock<Rom<'static>> = OnceLock::new();
    ROM.get_or_init(|| {
        Rom::open(BYTES.get_or_init(rom_bytes)).unwrap_or_else(|e| panic!("ROM: {e}"))
    })
}

pub fn vfs() -> &'static Vfs<'static> {
    static V: OnceLock<Vfs<'static>> = OnceLock::new();
    V.get_or_init(|| Vfs::from_rom(rom()).unwrap_or_else(|e| panic!("VFS: {e}")))
}

pub fn library() -> &'static TrackLibrary {
    static L: OnceLock<TrackLibrary> = OnceLock::new();
    L.get_or_init(|| TrackLibrary::from_rom(rom(), vfs()).unwrap_or_else(|e| panic!("{e}")))
}

/// The game's files, gated once per process.
pub fn track_files() -> &'static TrackFiles {
    static F: OnceLock<TrackFiles> = OnceLock::new();
    F.get_or_init(|| {
        let vfs = vfs();
        let wanted = [".luac", ".dcsc", ".hzc", ".bin"];
        let files = vfs.files().map(|node| {
            let p = vfs.index().path(node);
            let lower = p.to_ascii_lowercase();
            let data = wanted.iter().any(|e| lower.ends_with(e)).then(|| {
                let bytes = vfs.read(node);
                bytes.unwrap_or_else(|e| panic!("{p}: {e}")).into_owned()
            });
            (p, data)
        });
        let arm9 = rom().arm9().expect("ARM9");
        let sine = &arm9[0xD_438C..0xD_438C + SIN_COS_TABLE_BYTES];
        TrackFiles::new(files.collect(), sine).unwrap_or_else(|e| panic!("files: {e}"))
    })
}

/// The ROM's 123 `Track` tables as tmds-core loads them.
pub fn built_in() -> &'static [Track] {
    static T: OnceLock<Vec<Track>> = OnceLock::new();
    T.get_or_init(|| {
        let all: Vec<Track> = TrackSource::with_track_table()
            .iter()
            .map(|s| {
                library()
                    .load(vfs(), s, PlaceOptions::default())
                    .unwrap_or_else(|e| panic!("{}: {e}", s.name()))
            })
            .collect();
        assert_eq!(all.len(), 123);
        all
    })
}

pub fn open_tracks() -> TrackGame<'static> {
    TrackGame::open(track_files()).unwrap_or_else(|e| panic!("session: {e}"))
}

/// xorshift64*; the seeds are fixed, so every run sees the same.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 32) as usize) % n
    }

    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() >> 40) as u8).collect()
    }
}

/// The setup of a custom track's race, or of the editor.
pub fn setup(environment: i32, time_of_day: i32, mode: i32) -> Setup {
    Setup {
        mode,
        difficulty: CUSTOM,
        track_number: 0,
        environment,
        time_of_day,
        random: 0,
    }
}

/// A name field: up to twelve letters of the game's keyboard, and sometimes something behind the end.
fn random_name(r: &mut Rng) -> [u8; 12] {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'!,.? \xC0\xC9\xD1\xDC\xDF\xC6";
    let mut out = [0; 12];
    for c in out.iter_mut().take(r.below(13)) {
        *c = LETTERS[r.below(LETTERS.len())];
    }
    if r.below(3) == 0 {
        let end = out.iter().position(|c| *c == 0).unwrap_or(12);
        for c in out.iter_mut().skip(end + 1) {
            *c = r.next() as u8;
        }
    }
    out
}

/// A header with any value in every field, but a real environment and time of day.
pub fn random_info(r: &mut Rng, environment: Environment) -> GameTrackInfo {
    let mut bits = |n: u32| (r.next() >> 20) as i32 & ((1 << n) - 1);
    let mut info = GameTrackInfo {
        lap_count: bits(8),
        is_platform: bits(1),
        author_retries: bits(8),
        environment: environment.index() as i32,
        time_of_day: bits(8) % 3,
        difficulty: bits(4),
        date: [bits(7), bits(4), bits(5), bits(5), bits(6), bits(6)],
        retries: [bits(8), bits(8), bits(8)],
        ..GameTrackInfo::default()
    };
    info.times = std::array::from_fn(|_| (r.next() >> 16) as i32);
    info.track_name = random_name(r);
    info.author_name = random_name(r);
    info
}

/// Pieces of the environment's catalog anywhere in the grid: id, rotation, cell. Footprints may stick out of it.
pub fn random_pieces(r: &mut Rng, environment: Environment, count: usize) -> Vec<[u8; 5]> {
    let ids: Vec<u8> = library()
        .catalog
        .env(environment)
        .pieces
        .keys()
        .copied()
        .collect();
    (0..count)
        .map(|_| {
            let id = ids[r.below(ids.len())];
            let mut cell = || r.below(20) as u8;
            let (x, y, z) = (cell(), cell(), cell());
            [id, r.below(4) as u8, x, y, z]
        })
        .collect()
}

/// Tracks packed by the game's `trackLoaderPack`: the 123 tables of the ROM through the editor's grid, then one made-up track of each
/// number of pieces, 0 to 127. Takes the lock around game code: call it before another session is open.
pub fn game_packed() -> &'static [Vec<u8>] {
    static P: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    P.get_or_init(|| {
        let mut r = Rng(0x0047_414D_4550_4143);
        let mut g = open_tracks();
        let mut out = Vec::new();
        for t in built_in() {
            let name = t.source.name();
            let environment = t.table.environment;
            g.begin(setup(environment.index() as i32, 1, 6)).unwrap();
            let mut info = random_info(&mut r, environment);
            info.is_platform = i32::from(t.source.kind == TrackKind::Platform);
            let (bytes, _) = g
                .pack_script(&name, &info, true)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            out.push(bytes);
        }
        for count in 0..=127 {
            let environment = Environment::ALL[count % 3];
            g.begin(setup(environment.index() as i32, 1, 6)).unwrap();
            let pieces = random_pieces(&mut r, environment, count);
            let info = random_info(&mut r, environment);
            out.push(g.pack_pieces(&pieces, &info, false).unwrap().0);
        }
        assert_eq!(out.len(), 251);
        out
    })
}

/// A name as tmds-core must show it: the game's bytes up to the first 0 and at most eleven, as Latin-1, with a visible sign for what
/// cannot be seen. That sign is tmds-core's own (custom-tracks.md §4).
fn shown(field: &[u8; 12]) -> String {
    let name = field.iter().take(11).take_while(|c| **c != 0);
    name.map(|c| match c {
        0x01..=0x1F | 0x7F..=0xA0 | 0xAD => '\u{FFFD}',
        c => char::from(*c),
    })
    .collect()
}

/// The fields in which tmds-core's header is not the game's. `whole_names`: the game's name fields are as stored (`parseInfo` clears
/// their last byte), so that the mark for leftover bytes can be compared too.
pub fn differences(
    core: &TrackHeader,
    game: &GameTrackInfo,
    whole_names: bool,
) -> Vec<&'static str> {
    let mut out = Vec::new();
    let mut same = |what, same: bool| {
        if !same {
            out.push(what);
        }
    };
    same(
        "track name",
        core.track_name.text() == shown(&game.track_name),
    );
    same(
        "author name",
        core.author_name.text() == shown(&game.author_name),
    );
    if whole_names {
        let leftover = |f: &[u8; 12]| {
            let end = f.iter().take(11).take_while(|c| **c != 0).count();
            f[end..].iter().any(|c| *c != 0)
        };
        let both = core.track_name.has_leftover_bytes() == leftover(&game.track_name)
            && core.author_name.has_leftover_bytes() == leftover(&game.author_name);
        same("leftover bytes", both);
    }
    let environment = core.environment.map_or(3, |e| e.index() as i32);
    let time_of_day = core.time_of_day.map_or(3, |t: TimeOfDay| t.index().into());
    let d = &core.date;
    let date = [d.year, d.month, d.day, d.hour, d.minute, d.hour_again].map(i32::from);
    let (t, r) = (&core.times, &core.retries);
    same("laps", i32::from(core.lap_count) == game.lap_count);
    same("platform", i32::from(core.is_platform) == game.is_platform);
    same("environment", environment == game.environment);
    same("time of day", time_of_day == game.time_of_day);
    same(
        "difficulty",
        i32::from(core.difficulty_raw) == game.difficulty,
    );
    same("date", date == game.date);
    same(
        "times",
        [t.author, t.gold, t.silver, t.bronze] == game.times,
    );
    same("author retries", i32::from(r.author) == game.author_retries);
    same(
        "retries",
        [r.gold, r.silver, r.bronze].map(i32::from) == game.retries,
    );
    same(
        "piece count",
        i32::from(core.piece_count) == game.piece_count,
    );
    out
}
