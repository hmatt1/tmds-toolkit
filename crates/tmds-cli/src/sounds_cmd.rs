//! `tmds sounds list|export`: the sound effects and the music (`docs/formats/sound.md`).

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use tmds_core::rom::Rom;
use tmds_core::sound::{
    MIXER_HZ, Music, Pcm, Playback, SOUND_DATA_PATH, Song, SoundEffect, SoundLibrary,
    listening_copy,
};

use crate::images_cmd::{FileNames, array, object, or_null, quoted};

use crate::writing::Writer;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The game's archive, and what is in it.
pub fn load<'a>(rom: &Rom<'a>) -> Result<(&'a [u8], SoundLibrary)> {
    let archive = rom
        .file(SOUND_DATA_PATH)
        .ok_or_else(|| format!("{SOUND_DATA_PATH} is not in the ROM"))?;
    let library = SoundLibrary::parse(archive).map_err(|e| format!("{SOUND_DATA_PATH}: {e}"))?;
    Ok((archive, library))
}

/// The library's pieces of music, in its order.
pub fn songs(archive: &[u8], l: &SoundLibrary) -> Result<Vec<Song>> {
    let open = |m: &Music| m.open(archive).map_err(|e| e.to_string().into());
    l.music.iter().map(open).collect()
}

/// Where a loop goes back to, in seconds.
fn loop_start_s(e: &SoundEffect) -> Option<f64> {
    e.wave.loop_start().map(|s| s as f64 / e.wave.rate_hz())
}

/// `songs`: those of the library.
pub fn list_text(l: &SoundLibrary, songs: &[Song]) -> String {
    let mut o = String::new();
    let _ = writeln!(
        o,
        "{:<28} {:<26} {:<13} {:>7} {:>6}  {:<6} use",
        "id", "title", "group", "seconds", "Hz", "loops"
    );
    for e in &l.effects {
        let _ = writeln!(
            o,
            "{:<28} {:<26} {:<13} {:>7.2} {:>6.0}  {:<6} {}",
            e.id,
            e.title,
            e.group.label(),
            e.wave.duration_s(),
            e.wave.rate_hz(),
            if e.wave.loop_start().is_some() {
                "yes"
            } else {
                "no"
            },
            e.playback.label()
        );
    }
    let _ = writeln!(
        o,
        "\nMusic, played from the game's notes on its own instruments:\n{:<28} {:<26} {:>7} {:>13}  use",
        "id", "title", "seconds", "goes back to"
    );
    for (m, s) in l.music.iter().zip(songs) {
        let _ = writeln!(
            o,
            "{:<28} {:<26} {:>7.2} {:>13.2}  {}",
            m.id,
            m.title,
            s.duration_s(),
            s.loop_start_s(),
            m.played()
        );
    }
    o
}

/// `tmds sounds list --json`: `effects` and `music`. The unit is in the key: `_s` seconds, `_hz` samples per second (not
/// a whole number), `_samples` samples of the exported file, `_bpm` beats per minute. `used_by_the_game` and `changes_while_driving` are null for
/// an effect this tool does not know.
pub fn list_json(l: &SoundLibrary, songs: &[Song]) -> String {
    let effects = l.effects.iter().map(|e| {
        let start = e.wave.loop_start();
        let known = |b: bool| or_null((e.playback != Playback::Unknown).then(|| b.to_string()));
        object(&[
            ("id", quoted(&e.id)),
            ("archive", quoted(&e.archive)),
            ("name", quoted(&e.name)),
            ("title", quoted(&e.title)),
            ("group", quoted(e.group.label())),
            ("used_by_the_game", known(e.playback.is_used())),
            (
                "changes_while_driving",
                known(e.playback.changes_while_driving()),
            ),
            ("playback", quoted(e.playback.label())),
            ("rate_hz", format!("{:.3}", e.wave.rate_hz())),
            ("length_samples", e.wave.sample_count().to_string()),
            ("length_s", format!("{:.4}", e.wave.duration_s())),
            ("loop_start_samples", or_null(start.map(|s| s.to_string()))),
            (
                "loop_start_s",
                or_null(loop_start_s(e).map(|s| format!("{s:.4}"))),
            ),
        ])
    });
    let effects: Vec<String> = effects.collect();
    let music = l.music.iter().zip(songs).map(|(m, s)| {
        let [tracks, notes, instruments] = s.counts();
        object(&[
            ("id", quoted(&m.id)),
            ("name", quoted(&m.name)),
            ("title", quoted(&m.title)),
            ("played", quoted(m.played())),
            ("length_s", format!("{:.4}", s.duration_s())),
            ("loop_start_s", format!("{:.4}", s.loop_start_s())),
            ("tempo_bpm", s.tempo().to_string()),
            ("tracks", tracks.to_string()),
            ("notes", notes.to_string()),
            ("instruments", instruments.to_string()),
        ])
    });
    format!(
        "{{\"effects\": [{}],\n\"music\": {}}}\n",
        effects.join(",\n "),
        array(music)
    )
}

/// Something that can be exported.
#[derive(Clone, Copy)]
pub enum Sound<'l> {
    Effect(&'l SoundEffect),
    Music(&'l Music),
}

impl<'l> Sound<'l> {
    fn id(self) -> &'l str {
        match self {
            Self::Effect(e) => &e.id,
            Self::Music(m) => &m.id,
        }
    }

    fn file(self, archive: &[u8]) -> Result<Vec<u8>> {
        match self {
            Self::Effect(e) => wav(&e.decode(archive)?),
            Self::Music(m) => music_wav(m.open(archive)?),
        }
    }
}

/// The effects and pieces of music with these ids (letters in any case), each once; with `music` all pieces as well. Without either: all effects.
pub fn select<'l>(l: &'l SoundLibrary, ids: &[String], music: bool) -> Result<Vec<Sound<'l>>> {
    if ids.is_empty() && !music {
        return Ok(l.effects.iter().map(Sound::Effect).collect());
    }
    let mut found: Vec<Sound<'l>> = Vec::new();
    for id in ids {
        let e = l.effect(id).map(Sound::Effect);
        let e = e.or_else(|| l.piece(id).map(Sound::Music));
        let e = e.ok_or_else(|| format!("no sound {id:?} (`tmds sounds list` shows the ids)"))?;
        if !found.iter().any(|f| f.id() == e.id()) {
            found.push(e);
        }
    }
    for m in l.music.iter().filter(|_| music) {
        if !found.iter().any(|f| f.id() == m.id) {
            found.push(Sound::Music(m));
        }
    }
    Ok(found)
}

/// A WAV file: 16-bit, one channel, at the recording's rate rounded to whole Hz, and with the loop in a `smpl` chunk,
/// which samplers read and players ignore.
pub fn wav(pcm: &Pcm) -> Result<Vec<u8>> {
    riff(pcm.samples(), 1, pcm.rate_hz(), pcm.loop_start())
}

/// A piece of music as a WAV file: 16-bit, two channels, at the rate at which the DS mixes. All of it, then it goes back once and fades out.
pub fn music_wav(song: Song) -> Result<Vec<u8>> {
    riff(&listening_copy(&Arc::new(song)), 2, MIXER_HZ, None)
}

fn riff(
    samples: &[i16],
    channels: u16,
    rate_hz: f64,
    loop_start: Option<usize>,
) -> Result<Vec<u8>> {
    let rate = rate_hz.round() as u32;
    let data_bytes = 2 * samples.len();
    let frame = 2 * u32::from(channels);
    let mut chunks = Vec::with_capacity(data_bytes + 128);
    let mut chunk = |name: &[u8; 4], words: &[u32]| -> Result<()> {
        chunks.extend(name);
        chunks.extend(u32::try_from(4 * words.len())?.to_le_bytes());
        chunks.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        Ok(())
    };
    // PCM; bytes per second; bytes for all channels, and 16 bits for each.
    let bytes_per_second = rate.checked_mul(frame).ok_or("the rate is too high")?;
    let format = [
        1 | u32::from(channels) << 16,
        rate,
        bytes_per_second,
        frame | 16 << 16,
    ];
    chunk(b"fmt ", &format)?;
    if let (Some(start), Some(last)) = (loop_start, samples.len().checked_sub(1)) {
        let period_ns = (1e9 / rate_hz).round() as u32;
        let (start, last) = (u32::try_from(start)?, u32::try_from(last)?);
        // Maker, product, period, note 60, fine tuning, two of time code, one loop, no extra data; then the loop:
        // number, forward, first and last sample, fraction, for ever.
        chunk(
            b"smpl",
            &[0, 0, period_ns, 60, 0, 0, 0, 1, 0, 0, 0, start, last, 0, 0],
        )?;
    }
    chunks.extend(b"data");
    chunks.extend(u32::try_from(data_bytes)?.to_le_bytes());
    chunks.extend(samples.iter().flat_map(|s| s.to_le_bytes()));

    let mut out = b"RIFF".to_vec();
    out.extend(u32::try_from(chunks.len() + 4)?.to_le_bytes());
    out.extend(b"WAVE");
    out.extend(chunks);
    Ok(out)
}

/// Writes them as WAV, one after the other. Returns how many.
pub fn export(
    archive: &[u8],
    sounds: &[Sound<'_>],
    (to, outdir): (&Writer<'_>, &Path),
) -> Result<usize> {
    let mut names = FileNames::default();
    for s in sounds {
        let path = outdir.join(names.next(s.id(), "wav"));
        to.write(&path, &s.file(archive)?)?;
    }
    Ok(sounds.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::images_cmd::json::{J, parse};
    use std::collections::BTreeSet;
    use tmds_core::sound::{SoundGroup, Wave};

    /// A 16-bit wave of four samples, with its loop from the third.
    fn wave(looped: bool) -> (Vec<u8>, Wave) {
        let mut w = vec![1, u8::from(looped), 0, 0];
        // Timer 1676: 9998.2 Hz.
        w.extend(1676u16.to_le_bytes());
        w.extend([1, 0, 1, 0, 0, 0]);
        w.extend([1i16, -2, 300, -400].iter().flat_map(|s| s.to_le_bytes()));
        let wave = Wave::parse(&w, 0).unwrap();
        (w, wave)
    }

    fn piece(id: &str) -> Music {
        Music {
            id: id.to_owned(),
            name: id.to_owned(),
            title: id.to_owned(),
        }
    }

    fn library() -> SoundLibrary {
        let effect = |id: &str, title: &str, playback, looped| SoundEffect {
            id: id.to_owned(),
            archive: "SEQARC_X".to_owned(),
            name: "Y".to_owned(),
            title: title.to_owned(),
            group: SoundGroup::Race,
            playback,
            wave: wave(looped).1,
        };
        SoundLibrary {
            effects: vec![
                effect("x/skid", "Skid", Playback::Skid, true),
                effect("x/lap", "Lap", Playback::Never, false),
            ],
            music: Vec::new(),
        }
    }

    #[test]
    fn lists() {
        let t = list_text(&library(), &[]);
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines.len(), 6, "{t}");
        assert!(
            lines[1].contains("yes") && lines[1].contains("fades in"),
            "{t}"
        );
        assert!(lines[2].ends_with("not used by the game"), "{t}");
        assert!(lines[4].starts_with("Music") && lines[5].ends_with("use"));

        let j = parse(&list_json(&library(), &[]));
        let [skid, lap] = j.get("effects").arr() else {
            panic!("two effects")
        };
        assert_eq!(skid.get("changes_while_driving"), &J::Bool(true));
        assert_eq!(skid.get("loop_start_samples").num(), 2.0);
        assert_eq!(skid.get("loop_start_s").num(), 0.0002);
        assert_eq!(skid.get("rate_hz").num(), 9998.205);
        assert_eq!(skid.get("length_samples").num(), 4.0);
        assert_eq!(skid.get("length_s").num(), 0.0004);
        assert_eq!(lap.get("used_by_the_game"), &J::Bool(false));
        assert_eq!(lap.get("loop_start_s"), &J::Null);
        assert!(j.get("music").arr().is_empty());
    }

    #[test]
    fn ids_are_checked() {
        let mut l = library();
        l.music = ["one", "two"].map(piece).into();
        let ids = |ids: &[&str], music| {
            let ids: Vec<String> = ids.iter().map(|i| (*i).to_owned()).collect();
            let found = select(&l, &ids, music).ok()?;
            Some(found.iter().map(|s| s.id()).collect::<Vec<_>>().join(" "))
        };
        let is = |found: Option<String>, want: &str| assert_eq!(found.as_deref(), Some(want));
        is(ids(&[], false), "x/skid x/lap");
        is(ids(&[], true), "one two");
        is(ids(&["X/Lap"], false), "x/lap");
        is(ids(&["x/lap", "X/LAP", "Two"], false), "x/lap two");
        is(ids(&["two", "x/lap"], true), "two x/lap one");
        assert_eq!(ids(&["lap"], true), None);
    }

    #[test]
    fn an_unknown_use_is_not_called_unused() {
        let mut l = library();
        l.effects[0].playback = Playback::Unknown;
        let j = parse(&list_json(&l, &[]));
        let e = &j.get("effects").arr()[0];
        assert_eq!(e.get("used_by_the_game"), &J::Null);
        assert_eq!(e.get("changes_while_driving"), &J::Null);
        assert_eq!(e.get("playback").str(), "unknown");
        assert!(
            list_text(&l, &[])
                .lines()
                .nth(1)
                .unwrap()
                .ends_with(" unknown")
        );
    }

    /// Two ids that make the same file name are two files.
    #[test]
    fn no_sound_overwrites_another() {
        let (bytes, plain) = wave(false);
        let mut l = library();
        l.effects[0].id = "x_lap".to_owned();
        l.effects[0].wave = plain;
        let dir = std::env::temp_dir().join(format!("tmds-sounds-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let count = export(
            &bytes,
            &select(&l, &[], false).unwrap(),
            (&Writer::new([]), &dir),
        );
        let files = ["x_lap.wav", "x_lap_2.wav"].map(|f| dir.join(f).is_file());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((count.unwrap(), files), (2, [true, true]));
    }

    #[test]
    fn two_channels() {
        let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let file = riff(&[1, 2, 3, 4], 2, MIXER_HZ, None).unwrap();
        assert_eq!(file[20..24], [1, 0, 2, 0]);
        assert_eq!((word(&file, 24), word(&file, 28)), (32_728, 4 * 32_728));
        assert_eq!(file[32..36], [4, 0, 16, 0]);
        assert_eq!((word(&file, 40), file.len()), (8, 52));
    }

    #[test]
    fn wav_structure() {
        let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let (bytes, w) = wave(false);
        let once = wav(&w.decode(&bytes).unwrap()).unwrap();
        assert_eq!((&once[..4], &once[8..16]), (&b"RIFF"[..], &b"WAVEfmt "[..]));
        assert_eq!(word(&once, 4) as usize, once.len() - 8);
        assert_eq!(once[20..24], [1, 0, 1, 0]);
        assert_eq!((word(&once, 24), word(&once, 28)), (9998, 19_996));
        assert_eq!(once[32..36], [2, 0, 16, 0]);
        assert_eq!((&once[36..40], word(&once, 40)), (&b"data"[..], 8));
        assert_eq!(once[44..], bytes[12..]);

        let (bytes, w) = wave(true);
        let looped = wav(&w.decode(&bytes).unwrap()).unwrap();
        assert_eq!((&looped[36..40], word(&looped, 40)), (&b"smpl"[..], 60));
        assert_eq!(word(&looped, 44 + 8), 100_018);
        // One loop, from sample 2 to 3.
        assert_eq!(word(&looped, 44 + 28), 1);
        assert_eq!((word(&looped, 44 + 44), word(&looped, 44 + 48)), (2, 3));
        assert_eq!(looped[104..108], *b"data");
        assert_eq!(word(&looped, 4) as usize, looped.len() - 8);
    }

    #[test]
    #[ignore = "needs TMDS_ROM"]
    fn every_rom_sound_exports() {
        let path = std::env::var_os("TMDS_ROM")
            .filter(|v| !v.is_empty())
            .expect("TMDS_ROM is not set: this test needs the ROM; see docs/development.md");
        let data = std::fs::read(path).expect("reading TMDS_ROM");
        let rom = Rom::open(&data).expect("the supported ROM");
        let (archive, l) = load(&rom).expect("sounds");
        let songs = songs(archive, &l).expect("the music");
        let j = parse(&list_json(&l, &songs));
        assert_eq!(j.get("effects").arr().len(), 47);
        assert_eq!(j.get("music").arr().len(), 4);
        for (m, text) in l.music.iter().zip(list_text(&l, &songs).lines().skip(51)) {
            assert!(
                text.starts_with(&m.id) && text.ends_with(m.played()),
                "{text}"
            );
        }
        let looping = |e: &&J| e.get("loop_start_s") != &J::Null;
        assert_eq!(j.get("effects").arr().iter().filter(looping).count(), 14);
        let mut given = FileNames::default();
        let ids = l.effects.iter().map(|e| given.next(&e.id, "wav"));
        let ids = ids.chain(l.music.iter().map(|m| format!("{}.wav", m.id)));
        let names: BTreeSet<String> = ids.collect();
        assert_eq!(names.len(), 51);
        assert!(names.iter().all(|n| crate::safe_component(n)));

        let dir = std::env::temp_dir().join(format!("tmds-sounds-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut all = select(&l, &[], false).unwrap();
        assert_eq!(all.len(), 47, "without a word only the effects");
        all.extend(select(&l, &[], true).unwrap());
        let count = export(archive, &all, (&Writer::new([]), &dir));
        let sizes: Vec<u64> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| f.unwrap().metadata().unwrap().len())
            .collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((count.unwrap(), sizes.len()), (51, 51));
        // Header and samples; 68 bytes more for a loop. Music has two channels, and fades for so long after its end.
        let samples: usize = l.effects.iter().map(|e| e.wave.sample_count()).sum();
        let fade = (tmds_core::sound::FADE_S * MIXER_HZ) as usize;
        let whole = |s: &Song| (s.duration_s() * MIXER_HZ) as usize;
        let music: usize = songs.iter().map(|s| whole(s) + fade).sum();
        assert_eq!(
            sizes.iter().sum::<u64>(),
            (51 * 44 + 14 * 68 + 2 * samples + 4 * music) as u64
        );
    }
}
