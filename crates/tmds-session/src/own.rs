//! The project's own ghosts: a recording that came from a file in the game's format (`docs/formats/ghosts.md`), and what is checked before
//! it is taken.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Deserializer};
use tmds_core::ghosts::{Ghost, GhostRecord, Split, SplitPoint};
use tmds_core::tracks::TrackSource;
use tmds_sim::ghost::{Extra, read_extra};

use crate::error::{Error, Kind};

/// The largest file, in bytes. The longest medal ghost has 10 399 records in 88 KB; half an hour of driving has up to 2 MB.
pub const MAX_FILE: usize = 4 << 20;
/// The longest call from outside, in bytes of JSON: the largest file in base64 fits into it, with room for the rest. For whoever reads calls.
pub const MAX_CALL: usize = MAX_FILE / 3 * 4 + (64 << 10);
/// Half an hour of driving.
pub const MAX_RECORDS: usize = 108_000;
/// Ghosts of the project, of all tracks together.
pub const MAX_GHOSTS: usize = 2000;
/// Of the project's own ghosts of one track, how many can be shown at once: as many as a picture holds beside the largest track that is
/// valid, with every car in detail (`tmds_render::limits`; `a_picture_holds_all_ghosts_that_can_be_shown` in the app).
pub const MAX_SHOWN: usize = 500;
/// What all of them may take in memory, in bytes, if they were decoded at once.
pub const MAX_MEMORY: usize = if cfg!(target_arch = "wasm32") {
    256 << 20
} else {
    1 << 30
};
/// Letters of a name.
pub const MAX_NAME: usize = 64;
/// How many skins a car has.
pub const SKINS: u8 = 16;
/// How far a ghost can start before or after the race clock.
pub const MAX_OFFSET: i32 = MAX_RECORDS as i32;

/// A decoded record, and the distance driven up to it.
const BYTES_PER_RECORD: usize = size_of::<GhostRecord>() + size_of::<f64>();

/// A ghost file as the project keeps it: header and records, and behind them our own block with the buttons, if there is one
/// (`docs/formats/studio-ghost.md`). Other bytes behind the records are not kept.
#[derive(Clone, PartialEq, Eq)]
pub struct GhostFile {
    /// Where it was driven.
    pub track: TrackSource,
    pub bytes: Arc<[u8]>,
    pub records: usize,
    /// Its times, for as long as its track is not open: then nobody has decoded it.
    pub splits: Arc<[Split]>,
    /// The buttons and what belongs to them.
    pub extra: Extra,
    /// See [`lasting_id`]. Of the drive alone, so another paint in the file makes no other ghost of it.
    pub id: Arc<str>,
}

/// What names a drive for longer than a visit: some digits of its hash, with a letter before them, or a spreadsheet would make a number of `1e25`.
pub fn lasting_id(bytes: &[u8]) -> Arc<str> {
    let hash = tmds_core::rom::sha1(bytes);
    let digits: String = hash[..5].iter().map(|b| format!("{b:02x}")).collect();
    format!("x{digits}").into()
}

/// No bytes: they are long, and somebody else's.
impl fmt::Debug for GhostFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} records on {}", self.records, self.track.name())
    }
}

impl GhostFile {
    /// `ghost` is what `file` has been decoded to. What comes after its records is left out: in the game's own files those are pieces of
    /// other recordings. The header stays as it is, so a damaged recording still says that it is one. A block of ours stays whatever its
    /// state: a newer toolkit may still understand it.
    pub fn new(track: TrackSource, file: &[u8], ghost: &Ghost) -> Self {
        let extra = read_extra(file, ghost);
        let end = match extra {
            Extra::None => end_of(ghost).min(file.len()),
            _ => file.len(),
        };
        Self {
            track,
            bytes: file[..end].into(),
            id: lasting_id(&file[..end_of(ghost).min(file.len())]),
            extra,
            records: ghost.records().len(),
            splits: ghost.splits().into(),
        }
    }

    /// Its race time; `None` if it has not finished.
    pub fn time_raw(&self) -> Option<u32> {
        let finish = self.splits.iter().find(|s| s.point == SplitPoint::Finish);
        finish.map(|s| s.time_raw)
    }

    /// What it takes in memory as the project keeps it.
    pub fn size(&self) -> usize {
        let block = match &self.extra {
            Extra::Good(b) => size_of_val(&*b.buttons) + size_of_val(&*b.checks),
            _ => 0,
        };
        self.bytes.len() + size_of_val(&*self.splits) + block
    }

    /// Our block, if it can be used.
    pub fn block(&self) -> Option<&tmds_sim::ghost::Block> {
        match &self.extra {
            Extra::Good(b) => Some(b),
            _ => None,
        }
    }

    /// What it takes in memory while it is decoded.
    pub fn memory(&self) -> usize {
        self.size() + self.records * BYTES_PER_RECORD
    }
}

/// Where the valid records end in the file.
fn end_of(ghost: &Ghost) -> usize {
    ghost.stream_offset() + ghost.stream_len()
}

/// Decodes a file that somebody has brought. What comes after the records is not looked at.
///
/// # Errors
/// `refused_file` if it is no ghost, `too_large` if it is too long. Nothing of the file is repeated.
pub fn decode(file: &[u8]) -> Result<Ghost, Error> {
    let refuse = |why: &str, text: String| Error::new(Kind::RefusedFile, text).with("why", why);
    let read = |bytes: &[u8]| {
        Ghost::decode(bytes).map_err(|e| {
            let text = format!("This is not a ghost file of the game: {e}.");
            refuse("not_recognised", text)
        })
    };
    let mut ghost = read(file)?;
    if ghost.leftover_bytes() > 0 && read_extra(file, &ghost) == Extra::None {
        // As it will be kept, so that it is the same now and when it is read again.
        ghost = read(&file[..end_of(&ghost)])?;
    }
    match ghost.records().len() {
        0 => Err(refuse("empty", "There is no drive in this ghost.".into())),
        n if n > MAX_RECORDS => Err(Error::too_large("records", MAX_RECORDS)),
        _ => Ok(ghost),
    }
}

/// Whether a character has no place in any text of ours: control characters, and what turns the direction of text or cannot be seen. That is the list of
/// `docs/formats/studio-ghost.md` 2.2, which does not change, and more that shows nothing: soft hyphens, fillers and the second lot of variation selectors.
/// Joiners stay, since Persian, Indic names and emoji need them. **The one place for this**, for names, tags, tables and the app's library.
pub(crate) fn is_never_text(c: char) -> bool {
    matches!(c, '\0'..='\u{1F}' | '\u{7F}'..='\u{9F}' | '\u{61C}' | '\u{200B}' | '\u{200E}' | '\u{200F}')
        || matches!(c, '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}')
        || matches!(c, '\u{E0000}'..='\u{E007F}' | '\u{E0100}'..='\u{E01EF}' | '\u{AD}' | '\u{34F}')
        || matches!(c, '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}')
}

/// Spaces and joiners, which cannot be at either end of a name (the same page).
fn is_never_at_an_end(c: char) -> bool {
    matches!(
        c,
        ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200D}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// A text without what cannot be seen in it, for whoever reads it.
pub fn clean_text(text: &str) -> String {
    let kept: String = text.chars().filter(|c| !is_never_text(*c)).collect();
    kept.trim_matches(is_never_at_an_end).to_owned()
}

/// A name as it is kept: [`clean_text`].
///
/// # Errors
/// `invalid` if nothing is left, or too much.
pub fn clean_name(name: &str) -> Result<Arc<str>, Error> {
    let kept = clean_text(name);
    if (1..=MAX_NAME).contains(&kept.chars().count()) {
        Ok(kept.into())
    } else {
        Err(Error::out_of_range(
            "the number of letters in a name",
            1.0,
            MAX_NAME as f64,
        ))
    }
}

/// Where a file comes from. The session knows only `{ "bytes": "..." }`, in base64: whoever has files puts the bytes in place of a path or of what is stored
/// ([`crate::Needs`]).
#[derive(Clone)]
pub struct FileFrom(pub Arc<[u8]>);

impl fmt::Debug for FileFrom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}

impl<'de> Deserialize<'de> for FileFrom {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Written {
            bytes: String,
        }
        let text = Written::deserialize(d)?.bytes;
        let bytes = from_base64(&text);
        let bytes = bytes.ok_or_else(|| serde::de::Error::custom("bytes are written in base64"))?;
        Ok(Self(bytes.into()))
    }
}

/// [RFC 4648](https://www.rfc-editor.org/rfc/rfc4648#section-4) §4, with or without the padding at the end.
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let digits = text.trim_end_matches('=').as_bytes();
    let padding = text.len() - digits.len();
    if padding > 2 || padding > 0 && !text.len().is_multiple_of(4) || digits.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(digits.len() / 4 * 3 + 2);
    for group in digits.chunks(4) {
        let mut bits = 0u32;
        for d in group {
            let value = match d {
                b'A'..=b'Z' => d - b'A',
                b'a'..=b'z' => d - b'a' + 26,
                b'0'..=b'9' => d - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            };
            bits = bits << 6 | u32::from(value);
        }
        // Left over in a short group, and always 0.
        let spare = group.len() * 6 % 8;
        if bits & ((1 << spare) - 1) != 0 {
            return None;
        }
        let whole = (bits >> spare).to_be_bytes();
        out.extend_from_slice(&whole[4 - group.len() * 6 / 8..]);
    }
    Some(out)
}

/// As [`FileFrom`] reads it.
pub fn to_base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let group = |g: &[u8]| {
        let all = g.iter().fold(0u32, |a, b| a << 8 | u32::from(*b)) << (8 * (3 - g.len()));
        let digit = |k: usize| match k <= g.len() {
            true => DIGITS[(all >> (18 - 6 * k)) as usize & 63] as char,
            false => '=',
        };
        [0, 1, 2, 3].map(digit)
    };
    bytes.chunks(3).flat_map(group).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{Drive, file};

    #[test]
    fn base64_is_read_as_the_standard_has_it() {
        for (text, bytes) in [
            ("", ""),
            ("Zg==", "f"),
            ("Zg", "f"),
            ("Zm8=", "fo"),
            ("Zm9v", "foo"),
            ("Zm9vYmFy", "foobar"),
        ] {
            assert_eq!(
                from_base64(text).as_deref(),
                Some(bytes.as_bytes()),
                "{text}"
            );
        }
        for bad in ["Z", "Zg=", "Zg===", "Zm9v=", "Z g=", "Zm-_", "=Zm9", "Zh=="] {
            assert_eq!(from_base64(bad), None, "{bad:?}");
        }
        let all: Vec<u8> = (0..=255).chain(3..200).collect();
        for n in 0..all.len() {
            assert_eq!(
                from_base64(&to_base64(&all[..n])).as_deref(),
                Some(&all[..n])
            );
        }
    }

    #[test]
    fn names_are_cleaned() {
        let name = |s: &str| clean_name(s).map(|n| n.to_string());
        assert_eq!(name("  Anna \n"), Ok("Anna".into()));
        assert_eq!(name("a\u{202e}b\u{7}c"), Ok("abc".into()));
        // What cannot be seen could hide a sentence, or make two names look the same.
        for hidden in [
            '\u{200b}',
            '\u{2060}',
            '\u{feff}',
            '\u{e0000}',
            '\u{e0041}',
            '\u{e007f}',
            '\u{2028}',
            '\u{e0100}',
            '\u{e01ef}',
            '\u{ad}',
            '\u{34f}',
            '\u{115f}',
            '\u{1160}',
            '\u{3164}',
            '\u{ffa0}',
        ] {
            assert_eq!(name(&format!("a{hidden}b")), Ok("ab".into()), "{hidden:?}");
        }
        assert_eq!(name("\u{3000}\u{200d}Anna\u{a0}"), Ok("Anna".into()));
        // Within a word a joiner belongs to it.
        assert_eq!(name("a\u{200d}b"), Ok("a\u{200d}b".into()));
        for text in ["Anna", "a\u{200d}b", "x\u{3000}y"] {
            assert!(
                tmds_sim::ghost::is_name(&clean_text(text)),
                "as the format has it"
            );
        }
        assert_eq!(
            name("Zo\u{eb} \u{65e5}\u{672c}"),
            Ok("Zo\u{eb} \u{65e5}\u{672c}".into())
        );
        assert_eq!(name(&"x".repeat(64)).map(|n| n.len()), Ok(64));
        for bad in ["", " \t", "\u{202e}", &"x".repeat(65)] {
            let e = clean_name(bad).expect_err("no name");
            assert_eq!(e.kind, Kind::Invalid);
        }
    }

    /// What is behind the records can be pieces of somebody else's recording.
    #[test]
    fn leftover_bytes_are_not_kept() {
        let track = TrackSource::parse("sta/easy/0").expect("a track");
        let whole = file(Drive::Straight, 100);
        let mut more = whole.clone();
        more.extend(b"PRIVATE");
        let kept = GhostFile::new(track, &more, &decode(&more).expect("a ghost"));
        assert_eq!((&kept.bytes[..], kept.records), (&whole[..], 150));
        assert!(kept.memory() > kept.bytes.len() + 150 * 36);
        assert!(!format!("{kept:?}").contains('['), "no bytes in a log");
        // A damaged one is cut where it stops being valid, and is still known to be damaged.
        let at = whole.len() / 2;
        let mut bad = whole;
        bad[at..at + 40].fill(0xFF);
        let ghost = decode(&bad).expect("the part before it");
        let kept = GhostFile::new(track, &bad, &ghost);
        let again = decode(&kept.bytes).expect("reads again");
        assert!(kept.bytes.len() < bad.len() && again.end().is_damaged());
        assert_eq!(again.records(), ghost.records());
    }

    #[test]
    fn what_is_no_ghost_is_refused() {
        let kind = |bytes: &[u8]| decode(bytes).map(|_| ()).map_err(|e| e.kind);
        assert_eq!(kind(b""), Err(Kind::RefusedFile));
        assert_eq!(
            kind(b"PK\x03\x04 not a ghost at all"),
            Err(Kind::RefusedFile)
        );
        let mut empty = file(Drive::Straight, 100);
        // Its records end before they begin.
        empty[8..12].fill(0);
        assert_eq!(kind(&empty), Err(Kind::RefusedFile));
        // Standing still takes one byte per record.
        let mut long = file(Drive::Straight, 10);
        long.resize(long.len() + MAX_RECORDS, 0);
        let size = (long.len() - 20 - 16) as u32;
        long[8..12].copy_from_slice(&size.to_le_bytes());
        assert_eq!(kind(&long), Err(Kind::TooLarge));
    }

    /// Whatever comes in is read or refused, in bounded memory.
    #[test]
    fn broken_files_do_no_harm() {
        let whole = file(Drive::Circle, 200);
        let mut seed = 77u32;
        let mut random = move |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % n
        };
        let track = TrackSource::parse("sta/easy/0").expect("a track");
        for _ in 0..3000 {
            let mut b = whole.clone();
            b.truncate(random(b.len()) + 1);
            for _ in 0..random(6) {
                let at = random(b.len());
                b[at] = random(256) as u8;
            }
            if let Ok(g) = decode(&b) {
                let kept = GhostFile::new(track, &b, &g);
                let again = decode(&kept.bytes).expect("what was kept can be read");
                assert_eq!(again.records(), g.records());
            }
        }
    }
}
