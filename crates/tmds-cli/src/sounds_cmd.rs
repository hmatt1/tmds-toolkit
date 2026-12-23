//! `tmds sounds list|export`: the sound effects (`docs/formats/sound.md`).

use std::fmt::Write as _;
use std::path::Path;

use tmds_core::rom::Rom;
use tmds_core::sound::{Pcm, Playback, SOUND_DATA_PATH, SoundEffect, SoundLibrary};

use crate::images_cmd::{FileNames, array, object, or_null, quoted};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The game's archive, and what is in it.
pub fn load<'a>(rom: &Rom<'a>) -> Result<(&'a [u8], SoundLibrary)> {
    let archive = rom
        .file(SOUND_DATA_PATH)
        .ok_or_else(|| format!("{SOUND_DATA_PATH} is not in the ROM"))?;
    let library = SoundLibrary::parse(archive).map_err(|e| format!("{SOUND_DATA_PATH}: {e}"))?;
    Ok((archive, library))
}

/// Where a loop goes back to, in seconds.
fn loop_start_s(e: &SoundEffect) -> Option<f64> {
    e.wave.loop_start().map(|s| s as f64 / e.wave.rate_hz())
}

pub fn list_text(l: &SoundLibrary) -> String {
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
        "\nMusic (stored as notes, which this tool does not play):"
    );
    for m in &l.music {
        let _ = writeln!(o, "{:<28} {}", m.name, m.title);
    }
    o
}

/// `tmds sounds list --json`: `effects` and `music`. The unit is in the key: `_s` seconds, `_hz` samples per second (not
/// a whole number), `_samples` samples of the exported file. `used_by_the_game` and `changes_while_driving` are null for
/// an effect this tool does not know.
pub fn list_json(l: &SoundLibrary) -> String {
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
    let music = l
        .music
        .iter()
        .map(|m| object(&[("name", quoted(&m.name)), ("title", quoted(&m.title))]));
    format!(
        "{{\"effects\": [{}],\n\"music\": {}}}\n",
        effects.join(",\n "),
        array(music)
    )
}

/// The effects with these ids (letters in any case), each once, or all.
pub fn select<'l>(l: &'l SoundLibrary, ids: &[String]) -> Result<Vec<&'l SoundEffect>> {
    if ids.is_empty() {
        return Ok(l.effects.iter().collect());
    }
    let mut found: Vec<&SoundEffect> = Vec::new();
    for id in ids {
        let e = l.effect(id);
        let e = e.ok_or_else(|| format!("no sound {id:?} (`tmds sounds list` shows the ids)"))?;
        if !found.iter().any(|f| f.id == e.id) {
            found.push(e);
        }
    }
    Ok(found)
}

/// A WAV file: 16-bit, one channel, at the recording's rate rounded to whole Hz, and with the loop in a `smpl` chunk,
/// which samplers read and players ignore.
pub fn wav(pcm: &Pcm) -> Result<Vec<u8>> {
    let rate = pcm.rate_hz().round() as u32;
    let data_bytes = 2 * pcm.samples().len();
    let mut chunks = Vec::with_capacity(data_bytes + 128);
    let mut chunk = |name: &[u8; 4], words: &[u32]| -> Result<()> {
        chunks.extend(name);
        chunks.extend(u32::try_from(4 * words.len())?.to_le_bytes());
        chunks.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        Ok(())
    };
    // PCM and one channel; bytes per second; 2 bytes per sample of 16 bits.
    let bytes_per_second = rate.checked_mul(2).ok_or("the rate is too high")?;
    chunk(
        b"fmt ",
        &[1 | 1 << 16, rate, bytes_per_second, 2 | 16 << 16],
    )?;
    if let (Some(start), Some(last)) = (pcm.loop_start(), pcm.samples().len().checked_sub(1)) {
        let period_ns = (1e9 / pcm.rate_hz()).round() as u32;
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
    chunks.extend(pcm.samples().iter().flat_map(|s| s.to_le_bytes()));

    let mut out = b"RIFF".to_vec();
    out.extend(u32::try_from(chunks.len() + 4)?.to_le_bytes());
    out.extend(b"WAVE");
    out.extend(chunks);
    Ok(out)
}

/// Writes the effects as WAV, one after the other. Returns how many.
pub fn export(archive: &[u8], effects: &[&SoundEffect], outdir: &Path) -> Result<usize> {
    let mut names = FileNames::default();
    for e in effects {
        let path = outdir.join(names.next(&e.id, "wav"));
        std::fs::write(&path, wav(&e.decode(archive)?)?)
            .map_err(|e| format!("writing {}: {e}", path.display()))?;
    }
    Ok(effects.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::images_cmd::json::{J, parse};
    use std::collections::BTreeSet;
    use tmds_core::sound::{Music, SoundGroup, Wave};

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
            music: vec![Music {
                name: "SEQARC_Z".to_owned(),
                title: "Some music".to_owned(),
            }],
        }
    }

    #[test]
    fn lists() {
        let t = list_text(&library());
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines.len(), 6);
        assert!(
            lines[1].contains("yes") && lines[1].contains("fades in"),
            "{t}"
        );
        assert!(lines[2].ends_with("not used by the game"), "{t}");
        assert!(lines[5].starts_with("SEQARC_Z") && lines[5].ends_with("Some music"));

        let j = parse(&list_json(&library()));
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
        assert_eq!(j.get("music").arr()[0].get("title").str(), "Some music");
    }

    #[test]
    fn ids_are_checked() {
        let l = library();
        assert_eq!(select(&l, &[]).unwrap().len(), 2);
        let one = select(&l, &["X/Lap".to_owned()]).unwrap();
        assert_eq!(one[0].title, "Lap");
        assert!(select(&l, &["lap".to_owned()]).is_err());
        let twice = ["x/lap", "X/LAP"].map(str::to_owned);
        assert_eq!(select(&l, &twice).unwrap().len(), 1);
    }

    #[test]
    fn an_unknown_use_is_not_called_unused() {
        let mut l = library();
        l.effects[0].playback = Playback::Unknown;
        let j = parse(&list_json(&l));
        let e = &j.get("effects").arr()[0];
        assert_eq!(e.get("used_by_the_game"), &J::Null);
        assert_eq!(e.get("changes_while_driving"), &J::Null);
        assert_eq!(e.get("playback").str(), "unknown");
        assert!(list_text(&l).lines().nth(1).unwrap().ends_with(" unknown"));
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
        let count = export(&bytes, &select(&l, &[]).unwrap(), &dir);
        let files = ["x_lap.wav", "x_lap_2.wav"].map(|f| dir.join(f).is_file());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((count.unwrap(), files), (2, [true, true]));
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
        let j = parse(&list_json(&l));
        assert_eq!(j.get("effects").arr().len(), 47);
        assert_eq!(j.get("music").arr().len(), 4);
        let looping = |e: &&J| e.get("loop_start_s") != &J::Null;
        assert_eq!(j.get("effects").arr().iter().filter(looping).count(), 14);
        let mut given = FileNames::default();
        let ids = l.effects.iter().map(|e| given.next(&e.id, "wav"));
        let names: BTreeSet<String> = ids.collect();
        assert_eq!(names.len(), 47);
        assert!(names.iter().all(|n| crate::safe_component(n)));

        let dir = std::env::temp_dir().join(format!("tmds-sounds-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let count = export(archive, &select(&l, &[]).unwrap(), &dir);
        let sizes: Vec<u64> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| f.unwrap().metadata().unwrap().len())
            .collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((count.unwrap(), sizes.len()), (47, 47));
        // Header and samples; 68 bytes more for a loop.
        let samples: usize = l.effects.iter().map(|e| e.wave.sample_count()).sum();
        assert_eq!(
            sizes.iter().sum::<u64>(),
            (47 * 44 + 14 * 68 + 2 * samples) as u64
        );
    }
}
