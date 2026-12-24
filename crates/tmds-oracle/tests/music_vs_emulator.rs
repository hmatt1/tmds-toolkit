//! The music against the real game in an emulator (`docs/oracle.md`): what its driver wrote into the sound registers, in which order and when, and
//! what the emulator's sound channels and mixer made of that, sample by sample. Needs `TMDS_ROM` and `TMDS_EMULATOR_TRACES`, a folder with
//! `listen/music`; ignored by default.

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use common::{rom_bytes, u32_at};
use tmds_core::sound::{
    Hardware, LOOKS_LATER, Music, Registers, SOUND_DATA_PATH, Song, SoundArchive, SoundLibrary,
    Synth,
};

const PIECES: [(&str, &str); 4] = [
    ("frontendmusic", "menu"),
    ("stadiummusic", "stadium"),
    ("desertmusic", "desert"),
    ("rallymusic", "rally"),
];
/// The music's player has the lower half of the channels.
const CHANNELS: usize = 8;

fn folder() -> PathBuf {
    let dir = std::env::var_os("TMDS_EMULATOR_TRACES").filter(|p| !p.is_empty());
    let dir = dir.expect("TMDS_EMULATOR_TRACES is not set: the recordings are in it");
    PathBuf::from(dir).join("listen/music")
}

/// By so many samples the game's writes can be later than the period begins, when the ARM7 has something else to do.
const LATE: i64 = 5;

/// A write to the registers: the sample before which it came, address, value and size.
#[derive(Clone, Copy)]
struct Wrote {
    sample: i64,
    address: usize,
    value: u32,
    size: usize,
}

fn writes(name: &str) -> Vec<Wrote> {
    writes_of(&format!("{name}-writes.csv"))
}

fn writes_of(file: &str) -> Vec<Wrote> {
    let path = folder().join(file);
    let text = std::fs::read_to_string(&path).expect("the list of writes");
    let lines = text.lines().skip(1).map(|l| {
        let f: Vec<&str> = l.split(',').collect();
        let hex = |s| u32::from_str_radix(s, 16).expect("a hexadecimal number");
        Wrote {
            sample: f[0].parse().expect("a sample"),
            address: hex(f[1]) as usize,
            value: hex(f[2]),
            size: f[3].parse().expect("a size"),
        }
    });
    lines.collect()
}

/// One channel's registers as written.
#[derive(Clone, Copy, Default)]
struct Raw([u8; 16]);

impl Raw {
    fn control(&self) -> u32 {
        u32_at(&self.0, 0)
    }
    fn source(&self) -> u32 {
        u32_at(&self.0, 4)
    }
    fn timer(&self) -> u16 {
        u16::from_le_bytes([self.0[8], self.0[9]]).wrapping_neg()
    }
}

/// What a channel is set to: factor, divider, pan, timer, instrument.
type Set = (u8, u8, u8, u16, u8);

fn set_of(r: &Registers) -> Set {
    (r.factor, r.divider, r.pan, r.timer, r.instrument)
}

/// A note begins: its channel, what that is set to, and the sample.
type Start = (usize, Set, i64);

/// The game's side: goes through the writes of the music's channels.
struct Game {
    raw: [Raw; CHANNELS],
    /// The instruments by the place of their data in memory.
    instruments: BTreeMap<u32, u8>,
}

enum Did {
    Stop,
    Set(Set),
    Start(Set),
}

impl Game {
    /// Where the wave archive lies in the emulator's memory is found by the recordings that are used.
    fn new(sdat: &[u8], m: &Music, all: &[Wrote]) -> Self {
        let archive = SoundArchive::parse(sdat).expect("the archive");
        let record = archive.sequences.iter().find(|s| s.name == m.name);
        let bank = record.expect("the piece").bank;
        let count = archive.banks[usize::from(bank)].instruments.len() as u8;
        let data = |i| archive.wave(bank, i).expect("a wave").1.offset() as u32 + 12;
        let is_ours = |w: &&Wrote| w.address & 0xff0f == 0x0404 && (w.address >> 4 & 15) < CHANNELS;
        let used: std::collections::BTreeSet<u32> =
            all.iter().filter(is_ours).map(|w| w.value).collect();
        let is_known = |by: u32| {
            let known = |s: &&u32| (0..count).any(|i| data(i).wrapping_add(by) == **s);
            used.iter().filter(known).count()
        };
        let shifts = used
            .iter()
            .flat_map(|s| (0..count).map(|i| s.wrapping_sub(data(i))));
        let by = shifts.max_by_key(|by| is_known(*by)).expect("a place");
        // The output effect's own two buffers are the others.
        assert!(
            is_known(by) + 2 >= used.len(),
            "unknown recordings: {used:x?}"
        );
        Self {
            raw: [Raw::default(); CHANNELS],
            instruments: (0..count).map(|i| (data(i).wrapping_add(by), i)).collect(),
        }
    }

    fn set(&self, channel: usize) -> Option<Set> {
        let r = &self.raw[channel];
        let c = r.control();
        let instrument = *self.instruments.get(&r.source())?;
        Some((
            c as u8 & 0x7f,
            (c >> 8) as u8 & 3,
            (c >> 16) as u8 & 0x7f,
            r.timer(),
            instrument,
        ))
    }

    /// `None` for what has nothing to do with the music.
    fn take(&mut self, w: Wrote) -> Option<(usize, Did)> {
        let (channel, at) = (w.address >> 4 & 0xf, w.address & 0xf);
        if w.address & 0xff00 != 0x0400 || channel >= CHANNELS {
            return None;
        }
        let was_on = self.raw[channel].control() >> 31 == 1;
        self.raw[channel].0[at..at + w.size].copy_from_slice(&w.value.to_le_bytes()[..w.size]);
        let is_on = self.raw[channel].control() >> 31 == 1;
        let set = self.set(channel);
        Some((
            channel,
            match (was_on, is_on) {
                (true, false) => Did::Stop,
                (false, true) => Did::Start(set?),
                _ => Did::Set(set?),
            },
        ))
    }
}

/// Our channels and mixer, led by the game's writes.
struct Leader<'a> {
    game: Game,
    next: std::iter::Peekable<std::slice::Iter<'a, Wrote>>,
    hardware: Hardware,
}

impl<'a> Leader<'a> {
    fn new(sdat: &[u8], m: &Music, all: &'a [Wrote], song: &Arc<Song>) -> Self {
        Self {
            game: Game::new(sdat, m, all),
            next: all.iter().peekable(),
            hardware: Hardware::new(Arc::clone(song)),
        }
    }

    /// The sum of this sample, after what was written before it. The samples are asked for one after the other.
    fn next_sum(&mut self, sample: i64) -> [i32; 2] {
        let ours = &mut self.hardware;
        while let Some(w) = self.next.next_if(|w| w.sample <= sample) {
            match self.game.take(*w) {
                Some((c, Did::Stop)) => ours.stop(c),
                Some((c, Did::Set((f, d, pan, timer, _)))) => ours.set(c, (f, d), timer, pan),
                Some((c, Did::Start((f, d, pan, timer, i)))) => {
                    ours.set(c, (f, d), timer, pan);
                    ours.start(c, i);
                }
                None => {}
            }
        }
        ours.next_sum()
    }
}

fn piece(sdat: &[u8], id: &str) -> (Music, Arc<Song>) {
    let library = SoundLibrary::parse(sdat).expect("the library");
    let m = library.piece(id).expect("the piece").clone();
    let song = Arc::new(m.open(sdat).expect("a song"));
    (m, song)
}

fn sound_data() -> Vec<u8> {
    let rom = rom_bytes();
    let rom = tmds_core::rom::Rom::open(&rom).expect("the supported ROM");
    rom.file(SOUND_DATA_PATH).expect("the sounds").to_vec()
}

/// Our channels and mixer, led by the game's own writes, against the emulator's recording of that very sound: every sample, and what is cut off.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn the_mixer_is_the_emulators() {
    let sdat = sound_data();
    for (id, name) in PIECES {
        let (m, song) = piece(&sdat, id);
        let all = writes(name);
        let wav = std::fs::read(folder().join(format!("{name}.wav"))).expect("the recording");
        let at = wav.windows(4).position(|w| w == b"data").expect("samples") + 8;
        let frames = wav[at..].as_chunks::<4>().0.iter();
        let recorded: Vec<[i16; 2]> = frames
            .map(|[a, b, c, d]| [i16::from_le_bytes([*a, *b]), i16::from_le_bytes([*c, *d])])
            .collect();
        assert!(recorded.len() > 3_000_000);
        let mut ours = Leader::new(&sdat, &m, &all, &song);
        let (mut cut, mut loudest) = (0, 0);
        for (n, want) in recorded.iter().enumerate() {
            let sum = ours.next_sum(n as i64);
            let got = sum.map(|s| s.clamp(-0x8000, 0x7fff) as i16);
            assert_eq!(got, *want, "{name}, sample {n}");
            cut += usize::from(sum != got.map(i32::from));
            loudest = loudest.max(sum[0].abs()).max(sum[1].abs());
        }
        eprintln!(
            "{name}: {} samples, no difference; {cut} of them cut off on one side or both, the loudest would be {:.2}",
            recorded.len(),
            f64::from(loudest) / 32768.0
        );
    }
}

/// What the recordings do not tell: what was in the channels before, and when exactly the driver has looked which recordings have ended.
#[derive(Default)]
struct Unknown {
    left: [(u8, u8); 16],
    /// By the period's number, where it is not [`LOOKS_LATER`].
    looks: BTreeMap<u32, u32>,
}

struct Played {
    starts: Vec<Start>,
    /// Recordings that end about when the driver looks: the period's number and the samples since its beginning.
    edges: Vec<(u32, u32, i64)>,
}

/// Plays until so many samples after the first note. `each` gets the registers after each sample, its number from that note on, and its number in the period.
fn play(
    song: &Arc<Song>,
    unknown: &Unknown,
    until: i64,
    mut each: impl FnMut(i64, u32, &[Registers; 16]),
) -> Played {
    let mut synth = Synth::new(Arc::clone(song)).after(unknown.left);
    let (mut starts, mut edges) = (Vec::new(), Vec::new());
    let mut before = synth.registers();
    let (mut first, mut n) = (None, 0);
    let (mut period, mut since) = (0, 0);
    while first.is_none_or(|f| n - f < until) {
        synth.look_later(unknown.looks.get(&period).copied().unwrap_or(LOOKS_LATER));
        if synth.turn() {
            (period, since) = (period + 1, 0);
            let now = synth.registers();
            for c in (0..CHANNELS).filter(|c| now[*c].starts != before[*c].starts) {
                let first = *first.get_or_insert(n);
                starts.push((c, set_of(&now[c]), n - first));
            }
            before = now;
        }
        synth.next_sum();
        let now = synth.registers();
        if let Some(first) = first {
            each(n - first, since, &now);
        }
        (n, since) = (n + 1, since + 1);
        if LOOKS_LATER.abs_diff(since) <= 3 && first.is_some() {
            let ended = |c: &usize| before[*c].is_busy && !now[*c].is_busy;
            let ended = (0..CHANNELS).filter(ended);
            edges.extend(ended.map(|_| (period - 1, since, n - first.unwrap_or(n))));
        }
        before = now;
    }
    Played { starts, edges }
}

/// What the test has found out about a piece, or counted.
#[derive(Debug, Default, PartialEq)]
struct Found {
    /// The looks at another moment: the period's number, and after how many samples.
    looks: Vec<(u32, u32)>,
    /// Recordings that end within 3 samples of a look, those among them.
    close: usize,
    /// Channels that still had the volume of what was heard before, and in how many ways that could be chosen as well.
    left: Vec<usize>,
    ways: usize,
    /// As ours decides by itself: notes on another channel, and notes that are missing.
    elsewhere: usize,
    missing: usize,
}

/// How many notes are the same from the beginning on, with their channels.
fn same(ours: &[Start], theirs: &[Start]) -> usize {
    let both = ours.iter().zip(theirs);
    both.take_while(|(a, b)| (a.0, a.1) == (b.0, b.1)).count()
}

/// The game's notes, counted from its first one, and the sample of that.
fn notes(sdat: &[u8], m: &Music, all: &[Wrote]) -> (Vec<Start>, i64) {
    let mut game = Game::new(sdat, m, all);
    let mut starts: Vec<Start> = Vec::new();
    for w in all {
        if let Some((c, Did::Start(set))) = game.take(*w) {
            starts.push((c, set, w.sample));
        }
    }
    let first = starts.first().expect("a note").2;
    starts.iter_mut().for_each(|s| s.2 -= first);
    (starts, first)
}

/// Every note of the game: moment, instrument, timer, volume and pan. And its channel, as far as that is certain: a note goes to the quietest of the
/// free channels, and which are free depends on what was there before, and on recordings that end at the very moment when the driver looks. So the test
/// looks for the few of these cases in which the game has decided otherwise; with them, every register of every channel has to be the same all along.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn the_notes_are_the_games() {
    let sdat = sound_data();
    let (mut all_notes, mut found) = (0, Vec::new());
    for (id, name) in PIECES {
        let (m, song) = piece(&sdat, id);
        let all = writes(name);
        let (theirs, first) = notes(&sdat, &m, &all);
        let end = theirs.last().expect("a note").2 + 100;
        let mut unknown = Unknown::default();

        // Each channel holds what was last written, or nothing, if its last recording has come to an end.
        let list = folder().join(format!("{name}-registers.csv"));
        let list = std::fs::read_to_string(list).expect("the registers");
        let row: Vec<&str> = list.lines().nth(1).expect("a picture").split(',').collect();
        let at: i64 = row[1].parse().expect("a sample");
        let written: Vec<(usize, (u8, u8))> = (0..CHANNELS)
            .filter(|c| m.locked() & 1 << c == 0)
            .filter(|c| !theirs.iter().any(|t| t.0 == *c && t.2 + first <= at))
            .map(|c| {
                (
                    c,
                    u32::from_str_radix(row[3 + 5 * c], 16).expect("a register"),
                )
            })
            .map(|(c, v)| (c, (v as u8 & 0x7f, (v >> 8) as u8 & 3)))
            .collect();
        let of = |mask: usize| {
            let mut left = [(0, 0); 16];
            for (i, (c, v)) in written.iter().enumerate() {
                if mask & 1 << i != 0 {
                    left[*c] = *v;
                }
            }
            left
        };
        let good = |mask: &usize| {
            let unknown = Unknown {
                left: of(*mask),
                ..Unknown::default()
            };
            same(
                &play(&song, &unknown, 400_000, |_, _, _| {}).starts,
                &theirs,
            )
        };
        let all_good: Vec<usize> = (0..1 << written.len()).map(|m| good(&m)).collect();
        let most = all_good.iter().max().expect("one");
        let mask = all_good.iter().position(|g| g == most).expect("one");
        unknown.left = of(mask);
        let mut f = Found {
            left: (0..CHANNELS)
                .filter(|c| unknown.left[*c] != (0, 0))
                .collect(),
            ways: all_good.iter().filter(|g| *g == most).count(),
            ..Found::default()
        };

        let ours = play(&song, &unknown, end, |_, _, _| {}).starts;
        assert_eq!(ours.len(), theirs.len(), "{name}");
        // By the number of the period, as those of one period have another order on other channels.
        let numbered = |starts: &[Start]| -> Vec<(i64, Set, usize)> {
            let period = |n: i64| (2 * n + 170) / 341;
            starts.iter().map(|s| (period(s.2), s.1, s.0)).collect()
        };
        // A note is missing if ours has none like it in that period, and elsewhere if it has one on another channel.
        let less = |mut all: Vec<(i64, Set, usize)>, by: &[(i64, Set, usize)]| {
            for b in by {
                if let Some(at) = all.iter().position(|a| a == b) {
                    all.swap_remove(at);
                }
            }
            all.len()
        };
        let anywhere = |all: &[(i64, Set, usize)]| -> Vec<_> {
            all.iter()
                .map(|(period, set, _)| (*period, *set, 0))
                .collect()
        };
        let (ours, theirs_too) = (numbered(&ours), numbered(&theirs));
        f.missing = less(anywhere(&theirs_too), &anywhere(&ours));
        f.elsewhere = less(theirs_too, &ours) - f.missing;

        loop {
            let Played { starts, edges } = play(&song, &unknown, end, |_, _, _| {});
            let good = same(&starts, &theirs);
            if good == theirs.len() {
                f.close = edges.len();
                break;
            }
            let at = theirs[good].2;
            let near = edges.iter().filter(|e| (at - 40_000..at).contains(&e.2));
            let tried = near.map(|(period, since, _)| {
                let looks = if *since <= LOOKS_LATER {
                    since - 1
                } else {
                    *since
                };
                let mut other = Unknown {
                    looks: unknown.looks.clone(),
                    ..unknown
                };
                other.looks.insert(*period, looks);
                let starts = play(&song, &other, at + 200_000, |_, _, _| {}).starts;
                (same(&starts, &theirs), other)
            });
            let best = tried.max_by_key(|t| t.0).filter(|t| t.0 > good);
            unknown = best
                .unwrap_or_else(|| panic!("{name}, note {good}, sample {at}"))
                .1;
        }

        let mut game = Leader::new(&sdat, &m, &all, &song);
        let (mut compared, mut differ, mut longest) = (0, [0; CHANNELS], 0);
        let played = play(&song, &unknown, end, |n, since, registers| {
            game.next_sum(first + n);
            let theirs = game.hardware.registers();
            for c in (0..CHANNELS).filter(|c| m.locked() & 1 << c == 0) {
                // Which channels sound: both ways, and in every sample. The game's writes can be a little late.
                let (a, b) = (&registers[c], &theirs[c]);
                differ[c] = if a.is_busy == b.is_busy {
                    0
                } else {
                    differ[c] + 1
                };
                longest = longest.max(differ[c]);
                assert!(
                    longest <= LATE,
                    "{name}, sample {n}, channel {c}: {a:?} {b:?}"
                );
                // By then the writes of a period are all there.
                if i64::from(since) == LATE && (a.is_busy || b.is_busy) {
                    assert_eq!(set_of(a), set_of(b), "{name}, sample {n}, channel {c}");
                    compared += 1;
                }
            }
        });
        let apart = |(a, b): (&Start, &Start)| (a.2 - b.2).abs();
        let apart = played
            .starts
            .iter()
            .zip(&theirs)
            .map(apart)
            .max()
            .unwrap_or(0);
        assert!(apart <= LATE, "{name}: {apart}");
        f.looks = unknown.looks.into_iter().collect();
        eprintln!(
            "{name}: {} notes, at most {apart} samples apart, {compared} times a channel's registers, never for more than {longest} samples only one of them \
             sounds. {f:?}",
            theirs.len(),
        );
        all_notes += theirs.len();
        found.push(f);
    }
    eprintln!("{all_notes} notes: no difference");
    let of =
        |looks: &[(u32, u32)], close, left: &[usize], ways, [elsewhere, missing]: [usize; 2]| {
            Found {
                looks: looks.to_vec(),
                close,
                left: left.to_vec(),
                ways,
                elsewhere,
                missing,
            }
        };
    // So nothing new is taken for one of these cases. In the menus nothing had been heard before.
    let stadium = [
        (3970, 6),
        (4930, 6),
        (6239, 5),
        (8770, 6),
        (9119, 5),
        (9730, 6),
        (10079, 5),
        (12610, 6),
        (13570, 6),
        (14530, 6),
        (14879, 5),
        (17410, 6),
        (18370, 6),
        (19330, 6),
        (19679, 5),
        (20639, 5),
    ];
    let pinned = [
        of(&[(1298, 6)], 82, &[], 32, [1, 0]),
        of(&stadium, 315, &[0, 5, 6, 7], 2, [625, 2]),
        of(&[], 1, &[0, 6, 7], 3, [0, 0]),
        of(&[], 41, &[0, 4, 5, 6, 7], 2, [0, 0]),
    ];
    assert_eq!(found, pinned);
}

/// Half a minute, recorded from the console's start and from the start of a race: on which channels the notes are. After a race the menus have six
/// channels as well.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_EMULATOR_TRACES"]
fn the_channels_are_the_games() {
    let sdat = sound_data();
    let count = |starts: &[Start]| {
        let mut all = [0; CHANNELS];
        starts.iter().for_each(|s| all[s.0] += 1);
        all
    };
    let of = |id: &str, log: &str| {
        let (m, song) = piece(&sdat, id);
        let (theirs, _) = notes(&sdat, &m, &writes_of(&format!("{log}.csv")));
        (count(&theirs), theirs, song)
    };

    let (counts, theirs, song) = of("frontendmusic", "channels-menu-30s");
    assert_eq!(counts, [65, 64, 47, 48, 101, 100, 132, 63]);
    let end = theirs.last().expect("a note").2 + 100;
    // The one case of the long recording: here the game has decided in the same way.
    let unknown = Unknown {
        looks: BTreeMap::from([(1298, 6)]),
        ..Unknown::default()
    };
    let ours = play(&song, &unknown, end, |_, _, _| {}).starts;
    assert_eq!(
        (same(&ours, &theirs), ours.len()),
        (theirs.len(), theirs.len())
    );

    let (counts, theirs, song) = of("stadiummusic", "channels-stadium-race-30s");
    assert_eq!(counts, [119, 0, 89, 0, 89, 112, 96, 91]);
    let end = theirs.last().expect("a note").2 + 100;
    let ours = play(&song, &Unknown::default(), end, |_, _, _| {}).starts;
    eprintln!(
        "Stadium, 30 s: the game's {counts:?}, ours {:?}",
        count(&ours)
    );
    assert_eq!(ours.len(), theirs.len());

    let (counts, ..) = of("frontendmusic", "channels-menu-after-race-30s");
    eprintln!("The menus after a race: {counts:?}");
    assert_eq!((counts[1], counts[3]), (0, 0));
}
