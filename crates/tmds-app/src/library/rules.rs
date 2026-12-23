//! What the library says about files: the names it suggests, and what a stored file is when the list is lost. Pure.

use tmds_core::lua::Chunk;
use tmds_core::nsbmd::Nsbmd;
use tmds_core::rom::{SUPPORTED_SHA1_HEX, SUPPORTED_SIZE};
use tmds_core::save::SaveFile;

use super::index::{GAME, MODEL, NewItem, OTHER, SAVE, SCRIPT};

/// What the game is called, whatever its file is.
pub const GAME_NAME: &str = "TrackMania DS (USA)";
pub const MAX_NAME: usize = 40;

/// The game as an item to keep.
pub fn game() -> NewItem {
    NewItem {
        kind: GAME,
        name: GAME_NAME.into(),
        file: SUPPORTED_SHA1_HEX.to_ascii_lowercase(),
        len: SUPPORTED_SIZE as u64,
        source: None,
    }
}

/// By what a file is known again when it comes once more: its name, but only as the first digits of a hash. The library has no
/// second name that nobody sees.
pub fn source(file: &str) -> String {
    let hash = sha1_smol::Sha1::from(file).digest().to_string();
    hash.chars().take(16).collect()
}

/// A name for a save, from its file's (`docs/studio/library.md` §4.1). Emulators call a save like the game's file, which would give
/// all of them the same name.
pub fn save_name(file: &str, taken: &[&str]) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let name = clean(stem);
    let is_free = |n: &str| is_free(n, taken);
    let of_the_game = |n: &str| {
        n.to_lowercase()
            .replace([' ', '_', '-'], "")
            .contains("trackmania")
    };
    if !name.is_empty() && !of_the_game(&name) && is_free(&name) {
        return name;
    }
    let numbered = (2..).map(|n| format!("My save {n}"));
    let mut all = std::iter::once("My save".to_owned()).chain(numbered);
    all.find(|n| is_free(n)).unwrap_or(name)
}

fn clean(name: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control()).collect();
    let short: String = clean.trim().chars().take(MAX_NAME).collect();
    short.trim_end().to_owned()
}

fn is_free(name: &str, taken: &[&str]) -> bool {
    let name = name.to_lowercase();
    !taken.iter().any(|t| t.to_lowercase() == name)
}

/// The name that somebody has typed, as it is accepted: with a number where it is taken. `None`: there is nothing in it.
pub fn accepted(typed: &str, taken: &[&str]) -> Option<String> {
    let name = clean(typed);
    if name.is_empty() {
        return None;
    }
    let numbered = (2..).map(|n| {
        let number = format!(" {n}");
        let room = MAX_NAME - number.len();
        let start: String = name.chars().take(room).collect();
        format!("{}{number}", start.trim_end())
    });
    std::iter::once(name.clone())
        .chain(numbered)
        .find(|n| is_free(n, taken))
}

/// How a save that comes resembles one that is there (`docs/studio/library.md` 4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Likeness {
    /// Its file has the same name.
    pub file: bool,
    /// A slot has exactly the same track.
    pub track: bool,
}

/// What to do with a save that comes, whose bytes are new.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict<Id> {
    New,
    /// A newer version of this one.
    Update(Id),
    /// Perhaps one of these, the likelier ones first.
    Ask(Vec<Id>),
}

pub fn verdict<Id: Copy>(there: &[(Id, Likeness)]) -> Verdict<Id> {
    let like = |n: u8| {
        let same = there
            .iter()
            .filter(move |(_, l)| u8::from(l.file) + u8::from(l.track) == n);
        same.map(|(id, _)| *id)
    };
    let sure: Vec<Id> = like(2).collect();
    if let [one] = sure[..] {
        return Verdict::Update(one);
    }
    let all: Vec<Id> = sure.into_iter().chain(like(1)).collect();
    if all.is_empty() {
        Verdict::New
    } else {
        Verdict::Ask(all)
    }
}

/// Whether at least one slot holds exactly the same track in both. Any slot would be too weak: the game can send a track to somebody
/// else's cartridge.
pub fn share_a_track(a: &SaveFile, b: &SaveFile) -> bool {
    let mut slots = a.used_slots();
    slots.any(|s| s.track().is_some() && s.track() == b.track(s.number).ok())
}

/// What a newer version has brought, slot by slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct News {
    pub new: usize,
    pub changed: usize,
    pub gone: usize,
}

pub fn news(old: &SaveFile, now: &SaveFile) -> News {
    let used = |save: &SaveFile, n: u8| save.used_slots().any(|s| s.number == n);
    let mut news = News::default();
    for s in now.used_slots() {
        if !used(old, s.number) {
            news.new += 1;
        } else if s.track() != old.track(s.number).ok() {
            news.changed += 1;
        }
    }
    news.gone = old.used_slots().filter(|s| !used(now, s.number)).count();
    news
}

impl News {
    /// "Your save was updated: 2 new tracks, 1 is gone."
    pub fn text(self) -> String {
        let is = |n: usize| if n == 1 { "is" } else { "are" };
        let mut parts = Vec::new();
        if self.new > 0 {
            let s = if self.new == 1 { "" } else { "s" };
            parts.push(format!("{} new track{s}", self.new));
        }
        if self.changed > 0 {
            parts.push(format!("{} {} different", self.changed, is(self.changed)));
        }
        if self.gone > 0 {
            parts.push(format!("{} {} gone", self.gone, is(self.gone)));
        }
        if parts.is_empty() {
            return "Your save was updated. Its tracks are the same as before.".into();
        }
        format!("Your save was updated: {}.", parts.join(", "))
    }
}

/// What a stored file is, for a list that has to be made again. Its name went with the list.
pub fn recognise(file: &str, bytes: &[u8]) -> NewItem {
    let game = game();
    if file == game.file && bytes.len() as u64 == game.len {
        return game;
    }
    let (kind, name) = if SaveFile::parse(bytes).is_ok() {
        (SAVE, "A save")
    } else if Nsbmd::parse(bytes).is_ok() {
        (MODEL, "A model")
    } else if Chunk::parse(bytes).is_ok() {
        (SCRIPT, "A script")
    } else {
        (OTHER, "A file")
    };
    NewItem {
        kind,
        name: name.into(),
        file: file.into(),
        len: bytes.len() as u64,
        source: None,
    }
}

/// `33554432` -> `32 MB`: for people, who don't ask which kind of megabyte.
pub fn size(bytes: u64) -> String {
    match bytes {
        0..0x400 => format!("{bytes} bytes"),
        0x400..0x10_0000 => format!("{} KB", bytes.div_ceil(0x400)),
        _ => format!("{} MB", (bytes + 0x8_0000) >> 20),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_saves() {
        for (file, taken, name) in [
            ("Summer.sav", &[][..], "Summer"),
            ("my.old.save.dsv", &[], "my.old.save"),
            ("no ending", &[], "no ending"),
            // As emulators call them.
            ("TrackMania DS (U).sav", &[], "My save"),
            ("track_mania-ds.dsv", &[], "My save"),
            ("TRACKMANIA.SAV", &["My save"], "My save 2"),
            ("Summer.sav", &["summer"], "My save"),
            (
                "Summer.sav",
                &["Summer", "My save", "My save 2"],
                "My save 3",
            ),
            (".sav", &[], "My save"),
            ("", &[], "My save"),
            (" \u{7}\n .sav", &[], "My save"),
            ("a\u{0}b\r\nc.sav", &[], "abc"),
        ] {
            assert_eq!(save_name(file, taken), name, "{file:?}");
        }
        let long = format!("{}.sav", "ä".repeat(100));
        assert_eq!(save_name(&long, &[]), "ä".repeat(40));
    }

    #[test]
    fn typed_names() {
        for (typed, taken, name) in [
            ("Anna", &[][..], Some("Anna")),
            ("  Anna\t", &["Ben"], Some("Anna")),
            ("anna", &["Anna"], Some("anna 2")),
            ("Anna", &["ANNA", "Anna 2"], Some("Anna 3")),
            ("ÉTÉ", &["été"], Some("ÉTÉ 2")),
            // One may call it so on purpose.
            ("TrackMania", &[], Some("TrackMania")),
            ("", &[], None),
            (" \n ", &[], None),
        ] {
            assert_eq!(accepted(typed, taken).as_deref(), name, "{typed:?}");
        }
        let long = "é".repeat(60);
        let first = accepted(&long, &[]).expect("a name");
        assert_eq!(first, "é".repeat(40));
        let second = accepted(&long, &[&first]).expect("a name");
        assert_eq!(second, format!("{} 2", "é".repeat(38)));
    }

    #[test]
    fn a_file_name_is_known_again_without_being_kept() {
        assert_eq!(source("a.sav"), source("a.sav"));
        assert_ne!(source("a.sav"), source("b.sav"));
        assert!(source("a.sav").len() == 16 && !source("a.sav").contains("a.sav"));
    }

    /// Every row of the table in library.md 4.3, and several that fit.
    #[test]
    fn is_it_a_newer_version() {
        let l = |file, track| Likeness { file, track };
        let (both, file, track, none) = (
            l(true, true),
            l(true, false),
            l(false, true),
            l(false, false),
        );
        for (there, want) in [
            (&[][..], Verdict::New),
            (&[(1, none), (2, none)], Verdict::New),
            (&[(1, both)], Verdict::Update(1)),
            (&[(1, file)], Verdict::Ask(vec![1])),
            (&[(1, track)], Verdict::Ask(vec![1])),
            (&[(1, none), (2, both), (3, file)], Verdict::Update(2)),
            (
                &[(1, file), (2, both), (3, both)],
                Verdict::Ask(vec![2, 3, 1]),
            ),
            (
                &[(1, file), (2, none), (3, track)],
                Verdict::Ask(vec![1, 3]),
            ),
        ] {
            assert_eq!(verdict(there), want, "{there:?}");
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn what_a_newer_version_brings() {
        use crate::test_saves::{Image, Packed, name};
        let track = |text: &str| {
            let p = Packed {
                track_name: name(text),
                ..Packed::race()
            };
            p.pack()
        };
        let save = |tracks: &[(usize, &str)]| {
            let mut i = Image::default();
            for (slot, text) in tracks {
                i.save(*slot, &track(text));
            }
            SaveFile::parse(&i.build()).unwrap_or_else(|e| panic!("{e}"))
        };
        let old = save(&[(0, "A"), (1, "B"), (7, "C")]);
        for (now, share, said) in [
            (
                save(&[(0, "A"), (1, "B"), (7, "C")]),
                true,
                "Its tracks are the same as before.",
            ),
            (
                save(&[(0, "A"), (1, "B"), (2, "D"), (3, "E")]),
                true,
                "updated: 2 new tracks, 1 is gone.",
            ),
            (
                save(&[(0, "A"), (1, "X"), (7, "Y"), (9, "Z")]),
                true,
                "updated: 1 new track, 2 are different.",
            ),
            // The same track in another slot proves nothing.
            (
                save(&[(5, "A")]),
                false,
                "updated: 1 new track, 3 are gone.",
            ),
            (save(&[]), false, "updated: 3 are gone."),
        ] {
            assert_eq!(share_a_track(&old, &now), share, "{said}");
            let text = news(&old, &now).text();
            assert!(text.contains(said), "{text}");
        }
        assert!(
            !share_a_track(&save(&[]), &save(&[])),
            "nothing is no track"
        );
    }

    #[test]
    fn sizes_for_people() {
        let all = [0, 1023, 1024, 38_000, 33_554_432, 34_000_000].map(size);
        assert_eq!(
            all,
            ["0 bytes", "1023 bytes", "1 KB", "38 KB", "32 MB", "32 MB"]
        );
    }

    #[test]
    fn stored_files_are_recognised() {
        use crate::model_view::synth;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let save = crate::test_saves::Image::default().build();
            assert_eq!(recognise(&"a".repeat(40), &save).kind, "save");
        }
        let model = synth::Spec::new(1).build();
        assert_eq!(recognise(&"a".repeat(40), &model).kind, "model");
        assert_eq!(recognise(&"a".repeat(40), b"?").kind, "other");
        // The game's hash with other bytes is not the game.
        assert_eq!(recognise(&game().file, b"?").kind, "other");
    }
}
