//! The sound archives of the user's own ROM: names, every wave, every byte (`docs/formats/sound.md` 1, 3, 4, 5, 8).
//! Ignored by default; run with `TMDS_ROM=<rom> cargo test -p tmds-core --test sound_corpus -- --include-ignored`. When
//! included and `TMDS_ROM` is missing they fail, never pass. No value read from the ROM is written here except the
//! counts and names the spec states; the samples are covered by the SHA-1 of a text generated from the ROM.

#[path = "common/sources.rs"]
mod sources;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use tmds_core::pieces::Environment;
use tmds_core::rom::{Rom, sha1_hex};
use tmds_core::sound::{
    BASE_CLOCK_HZ, NETWORK_SOUND_DATA_PATH, Pcm, Playback, SOUND_DATA_PATH, SoundArchive,
    SoundGroup, SoundLibrary, Synth, Wave, WaveFormat, engine_sounds, horn_for_skin, race_music,
};

/// SHA-1 of [`wave_text`]. When it was pinned the text was byte for byte what a separate Python decoder made of the same
/// files.
const WAVES_SHA1: &str = "d57c0acbf4be600bfd400ac506aed7ff00a38e53";
/// SHA-1 of [`library_text`], so that no change of a title or a use goes unseen.
const LIBRARY_SHA1: &str = "967ecd1b82c7e1a9b1c856460a6f7031d650b170";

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

/// The bytes and the decoded archive: the game's, then Download Play's.
fn archives() -> &'static [(&'static [u8], SoundArchive); 2] {
    static A: OnceLock<[(&'static [u8], SoundArchive); 2]> = OnceLock::new();
    A.get_or_init(|| {
        [SOUND_DATA_PATH, NETWORK_SOUND_DATA_PATH].map(|p| {
            let bytes = rom().file(p).unwrap_or_else(|| panic!("no {p}"));
            let archive = SoundArchive::parse(bytes).unwrap_or_else(|e| panic!("{p}: {e}"));
            (bytes, archive)
        })
    })
}

fn library() -> SoundLibrary {
    SoundLibrary::from_archive(&archives()[0].1).unwrap()
}

fn waves(a: &SoundArchive) -> impl Iterator<Item = (&str, usize, &Wave)> {
    a.wave_archives
        .iter()
        .flat_map(|w| w.waves.iter().enumerate().map(|(i, v)| (&*w.name, i, v)))
}

/// Fails with the start of the generated text when its SHA-1 is not the pinned one.
fn assert_pinned(what: &str, text: &str, want: &str) {
    if let Some(dir) = std::env::var_os("TMDS_DUMP_DIR") {
        std::fs::write(std::path::Path::new(&dir).join(format!("{what}.txt")), text).unwrap();
    }
    let got = sha1_hex(text.as_bytes());
    let head: String = text.lines().take(20).collect::<Vec<_>>().join("\n");
    assert!(
        got == want,
        "{what}: SHA-1 {got}, pinned {want}. To find the changed line, set TMDS_DUMP_DIR to a folder outside the \
         repository, run this commit and the last passing one, and diff the {what}.txt they write. It starts:\n{head}"
    );
}

/// A line per wave of both archives: name, number, timer, samples, loop start, SHA-1 of the samples.
fn wave_text() -> String {
    let mut o = String::new();
    for (bytes, a) in archives() {
        for (name, i, w) in waves(a) {
            let pcm = w.decode(bytes).unwrap();
            let raw: Vec<u8> = pcm.samples().iter().flat_map(|s| s.to_le_bytes()).collect();
            let start = pcm.loop_start().map_or(-1, |s| s as i64);
            let (n, sha1) = (pcm.samples().len(), sha1_hex(&raw));
            writeln!(o, "{name} {i} {} {n} {start} {sha1}", w.timer()).unwrap();
        }
    }
    o
}

fn library_text() -> String {
    let l = library();
    let mut o = String::new();
    for e in &l.effects {
        writeln!(
            o,
            "{} | {} | {} | {} | {}",
            e.id,
            e.title,
            e.group.label(),
            e.playback.label(),
            e.wave.loop_start().is_some()
        )
        .unwrap();
    }
    for m in &l.music {
        writeln!(o, "{} | {}", m.name, m.title).unwrap();
    }
    o
}

/// 4.4: every byte belongs to a field or is padding of a known value.
#[test]
#[ignore = "needs TMDS_ROM"]
fn every_byte_is_accounted_for() {
    let mut sizes = Vec::new();
    for (bytes, a) in archives() {
        let (mut ends, mut padding) = (0, 0);
        for (at, len) in a.unread() {
            // One extra end command after the last effect of each archive; the rest is zero.
            let gap = &bytes[at..at + len];
            let zeros = gap.strip_prefix(&[0xFF]).unwrap_or(gap);
            ends += gap.len() - zeros.len();
            assert!(zeros.iter().all(|b| *b == 0), "{at:#x}");
            assert!(zeros.len() < 32, "{at:#x}: {len} bytes");
            padding += zeros.len();
        }
        assert_eq!(ends, a.effect_archives.len());
        assert!(padding > 0);
        sizes.push(bytes.len());
    }
    assert_eq!(sizes, [1_595_872, 352_832]);
}

/// 1.1, 4.3, 4.4.
#[test]
#[ignore = "needs TMDS_ROM"]
fn census() {
    assert_pinned("waves", &wave_text(), WAVES_SHA1);
    let counts = archives().each_ref().map(|(_, a)| {
        [
            a.sequences.len(),
            a.effect_archives.len(),
            a.effect_archives.iter().map(|e| e.effects.len()).sum(),
            a.banks.len(),
            a.banks.iter().map(|b| b.instruments.len()).sum(),
            a.wave_archives.len(),
            waves(a).count(),
            waves(a).map(|(_, _, w)| w.sample_count()).sum(),
        ]
    });
    assert_eq!(
        counts,
        [
            [4, 21, 47, 25, 146, 25, 146, 3_011_568],
            [1, 6, 20, 7, 45, 7, 45, 671_560]
        ]
    );
    let mut wrapped = 0;
    for (_, a) in archives() {
        assert_eq!(a.players, ["PLAYER_BGM", "PLAYER_SFX"]);
        for (i, b) in a.banks.iter().enumerate() {
            assert_eq!(b.wave_archives, [i as u16, 0xFFFF, 0xFFFF, 0xFFFF]);
        }
    }
    for (name, i, w) in waves(&archives()[0].1) {
        assert_eq!(w.format(), WaveFormat::ImaAdpcm);
        // The rate field is the true rate modulo 65536, and the timer the clock over the true rate.
        let stored = u32::from(w.stored_rate());
        let fits = |rate: u32| BASE_CLOCK_HZ / rate == u32::from(w.timer());
        assert!(fits(stored) || fits(stored + 0x1_0000), "{name} {i}");
        wrapped += usize::from(!fits(stored));
    }
    assert_eq!(wrapped, 46);
}

/// 1.3, 2.1, 3: the 47 effects are plain recordings, with names, uses and loops.
#[test]
#[ignore = "needs TMDS_ROM"]
fn effects() {
    assert_pinned("library", &library_text(), LIBRARY_SHA1);
    let l = library();
    let (bytes, archive) = &archives()[0];
    assert_eq!(l.effects.len(), 47);
    let ids: BTreeSet<&str> = l.effects.iter().map(|e| e.id.as_str()).collect();
    let titles: BTreeSet<&str> = l.effects.iter().map(|e| e.title.as_str()).collect();
    let recordings: BTreeSet<usize> = l.effects.iter().map(|e| e.wave.offset()).collect();
    assert_eq!((ids.len(), titles.len(), recordings.len()), (47, 47, 47));

    let mut groups = BTreeMap::new();
    let (mut loops, mut seconds, mut longest) = (0, 0.0, 0);
    for e in &l.effects {
        *groups.entry(e.group).or_insert(0) += 1;
        let pcm = e.decode(bytes).unwrap();
        assert_eq!(pcm.samples().len(), e.wave.sample_count());
        assert_eq!(pcm.loop_start(), e.wave.loop_start());
        assert!(
            pcm.samples().iter().any(|s| s.unsigned_abs() > 1000),
            "{}",
            e.id
        );
        assert_eq!(l.effect(&e.id.to_ascii_uppercase()), Some(e));
        // Every loop is of the whole recording.
        assert_eq!(pcm.loop_start().unwrap_or(0), 0, "{}", e.id);
        loops += usize::from(pcm.loop_start().is_some());
        seconds += pcm.duration_s();
        longest = longest.max(pcm.samples().len());
    }
    use SoundGroup as G;
    assert_eq!(
        groups,
        BTreeMap::from([
            (G::Menus, 6),
            (G::Editor, 4),
            (G::Race, 17),
            (G::Engines, 9),
            (G::Horns, 8),
            (G::Ambience, 3)
        ])
    );
    assert_eq!(loops, 14);
    assert_eq!(seconds.round(), 78.0);
    assert!(longest < 1 << 19, "{longest}");

    let unused: Vec<&str> = l
        .effects
        .iter()
        .filter(|e| !e.playback.is_used())
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(
        unused,
        [
            "editor/editor_piece_select",
            "stadium/lap",
            "rally/lap",
            "desert/lap"
        ]
    );
    // Engines, skids, crashes and horns.
    let changed = l
        .effects
        .iter()
        .filter(|e| e.playback.changes_while_driving());
    assert_eq!(changed.count(), 9 + 2 + 4 + 8);
    let in_editor = Playback::Crash {
        also_in_editor: true,
    };
    assert_eq!(
        l.effect("driving/collision_wood_1").unwrap().playback,
        in_editor
    );

    for skin in 0..16 {
        let horn = l.effect(&horn_for_skin(skin)).unwrap();
        assert_eq!(horn.title, format!("Horn {}", skin % 8 + 1));
    }
    for car in Environment::ALL {
        for id in engine_sounds(car) {
            let e = l.effect(&id).unwrap_or_else(|| panic!("{id}"));
            assert_eq!((e.group, e.playback), (G::Engines, Playback::Engine));
            assert!(e.title.starts_with(car.name()));
        }
    }

    // 1.2: the music by name only.
    let music: Vec<&str> = l.music.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(music.len(), 4);
    assert!(l.music.iter().all(|m| m.title.ends_with("music")));
    let named: BTreeSet<&str> = archive.sequences.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(named, music.into_iter().collect());
}

/// SHA-1 of a line per piece with the SHA-1 of its samples.
const MUSIC_SHA1: &str = "c4fcd23dceccd0e08b6aca493e78160052553e3a";

/// 1.2, 5: all four pieces can be read, are as long as the notes say, and go back to where they have been.
#[test]
#[ignore = "needs TMDS_ROM"]
fn music() {
    let (bytes, _) = &archives()[0];
    let l = library();
    let mut text = String::new();
    let mut seen = Vec::new();
    for m in &l.music {
        let song = Arc::new(m.open(bytes).unwrap_or_else(|e| panic!("{e}")));
        let mut synth = Synth::new(Arc::clone(&song));
        let (mut raw, mut loudest, mut cut) = (Vec::new(), 0, 0);
        // Once, and as far into the second time.
        while synth.played_s() < song.duration_s() + 20.0 {
            for s in synth.next_sample() {
                raw.extend(s.to_le_bytes());
                loudest = loudest.max(s.unsigned_abs());
                cut += usize::from(s == i16::MIN || s == i16::MAX);
            }
        }
        let [tracks, notes, instruments] = song.counts();
        let (length, back) = (song.duration_s(), song.loop_start_s());
        writeln!(text, "{} {}", m.id, sha1_hex(&raw)).unwrap();
        println!(
            "{}: {length:.2} s, back to {back:.2} s, {} beats per minute, {tracks} tracks, {notes} note commands, \
             {instruments} instruments, loudest sample {loudest}, {cut} of {} samples cut off",
            m.title,
            song.tempo(),
            raw.len() / 2
        );
        assert!(loudest > 8000);
        // The DS cuts off what is too loud, too. It is rare.
        assert!(cut * 1000 < raw.len() / 2, "{cut}");
        seen.push((
            m.id.clone(),
            [length.round() as u32, (back * 10.0).round() as u32],
            [
                song.tempo().into(),
                tracks,
                song.channels() as usize,
                song.notes().len(),
            ],
        ));
    }
    let want = |id: &str, times, [tempo, channels, played]: [usize; 3]| {
        (id.to_owned(), times, [tempo, 8, channels, played])
    };
    assert_eq!(
        seen,
        [
            want("frontendmusic", [110, 0], [122, 8, 2287]),
            want("desertmusic", [124, 0], [124, 6, 2318]),
            want("rallymusic", [121, 11], [112, 6, 2931]),
            want("stadiummusic", [124, 73], [132, 6, 3065]),
        ]
    );
    for env in Environment::ALL {
        let m = l.piece(&race_music(env)).unwrap();
        assert!(m.title.starts_with(env.name()) && m.played().contains(env.name()));
    }
    assert_pinned("music", &text, MUSIC_SHA1);
}

/// 1.1: Download Play's set is a part of the game's, with other skids.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_download_play_set() {
    let [(bytes, _), (small_bytes, small)] = archives();
    let (all, small) = (library(), SoundLibrary::from_archive(small).unwrap());
    assert_eq!(small.effects.len(), 20);
    let mut other = Vec::new();
    for e in &small.effects {
        let same: &Pcm = &all.effect(&e.id).unwrap().decode(bytes).unwrap();
        if e.decode(small_bytes).unwrap() != *same {
            other.push(e.id.as_str());
        }
    }
    assert!(
        other.iter().all(|id| id.starts_with("driving/")),
        "{other:?}"
    );
    assert!(other.contains(&"driving/skid_tarmac"), "{other:?}");
}

/// 2.1: an effect is used when the program's code reads its field of the name table or writes its name out, and it changes
/// while driving when the code of the car's sounds does.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn the_uses_are_in_the_code() {
    let mut sources = sources::program_sources();
    // The table's constructor: field("NAME"), field("NAME"), ...
    let table = sources.remove("sound_effect_names.cpp").unwrap();
    let parts: Vec<&str> = table.split("(\"").collect();
    let fields: BTreeMap<&str, &str> = parts
        .windows(2)
        .map(|w| {
            let field = w[0].rsplit(' ').next().unwrap();
            (field, w[1].split('"').next().unwrap())
        })
        .collect();
    assert_eq!(fields.len(), 26);
    let read_by = |code: &str| -> BTreeSet<&str> {
        // Every way the code has of getting at the table.
        let ways = [
            "NamesGetInstance()->",
            "NamesInstance()->",
            "sfx->",
            "names->",
        ];
        let read = ways.iter().flat_map(|way| code.split(way).skip(1));
        let read = read.filter_map(|rest| {
            let field = rest.split(|c: char| !c.is_ascii_alphanumeric()).next()?;
            fields.get(field).copied()
        });
        // The car's code has the names of the engine and the skids itself.
        let written = fields.values().copied();
        let written = written.filter(|name| code.contains(&format!("\"{name}\"")));
        read.chain(written).collect()
    };
    let mut used: BTreeSet<&str> = sources.values().flat_map(|c| read_by(c)).collect();
    // The first field is at the table's own address, so the countdown hands over the table itself.
    let whole = "playSound(soundEffectNamesGetInstance())";
    assert!(sources["race_state.cpp"].contains(whole));
    assert!(table.contains(": countdown1(\"COUNTDOWN_1\")"));
    assert!(used.insert("COUNTDOWN_1"));
    let by_car = read_by(&sources["ov002_car_audio.cpp"]);
    let mut checked = 0;
    for e in library().effects {
        let name = e.name.as_str();
        assert_eq!(used.contains(name), e.playback.is_used(), "{}", e.id);
        let changes = e.playback.changes_while_driving();
        assert_eq!(by_car.contains(name), changes, "{}", e.id);
        checked += 1;
    }
    assert_eq!((checked, used.len(), by_car.len()), (47, 24, 10));
}

/// 2: the program itself holds every name.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn the_program_names_every_effect() {
    let dir = std::env::var_os("TMDS_DECOMP_DIR")
        .filter(|v| !v.is_empty())
        .expect("TMDS_DECOMP_DIR is not set: this test needs the extracted program; see docs/development.md");
    let path = std::path::Path::new(&dir).join("extract/arm9/arm9.bin");
    let mut program = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    program.make_ascii_lowercase();
    let has = |name: &str| {
        let mut want = name.to_ascii_lowercase().into_bytes();
        want.push(0);
        program.windows(want.len()).any(|w| w == want)
    };
    let mut checked = 0;
    for e in library().effects {
        assert!(has(&e.name), "{}", e.name);
        // A race makes "SEQARC_CAR_" and the car's name itself.
        assert!(
            has(&e.archive) || e.archive.contains("_CAR_"),
            "{}",
            e.archive
        );
        checked += 1;
    }
    assert_eq!(checked, 47);
    assert!(library().music.iter().all(|m| has(&m.name)));
}
