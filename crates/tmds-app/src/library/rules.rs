//! What the library says about files: the names it suggests, and what a stored file is when the list is lost. Pure.

use tmds_core::blocks::BlockFile;
use tmds_core::lua::Chunk;
use tmds_core::nsbmd::Nsbmd;
use tmds_core::rom::{SUPPORTED_SHA1_HEX, SUPPORTED_SIZE};
use tmds_core::save::SaveFile;

use super::block_facts::BlockFacts;
use super::ghost::{self, Look};
use super::index::{
    BLOCK, GAME, GHOST, MODEL, NewItem, OTHER, PACK, PackFacts, SAVE, SCRIPT, TRACK,
};

/// What the game is called, whatever its file is.
pub const GAME_NAME: &str = "TrackMania DS (USA)";
pub const MAX_NAME: usize = 40;
const SOURCE_LEN: usize = 16;

/// The game as an item to keep.
pub fn game() -> NewItem {
    NewItem {
        kind: GAME,
        name: GAME_NAME.into(),
        file: SUPPORTED_SHA1_HEX.to_ascii_lowercase(),
        len: SUPPORTED_SIZE as u64,
        source: None,
        ghost: None,
        block: None,
        pack: None,
        on: None,
        look: None,
        from: None,
        by_itself: false,
    }
}

/// By what a file is known again when it comes once more: its name, but only as the first digits of a hash. The library has no
/// second name that nobody sees.
pub fn source(file: &str) -> String {
    let hash = sha1_smol::Sha1::from(file).digest().to_string();
    hash.chars().take(SOURCE_LEN).collect()
}

/// Whether this has the form of a [`source`].
pub fn is_source(text: &str) -> bool {
    let digit = |b: u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    text.len() == SOURCE_LEN && text.bytes().all(digit)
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
    // The session's rule, which is that of every name in the toolkit: a name can come from a stranger.
    let short: String = tmds_session::clean_text(name)
        .chars()
        .take(MAX_NAME)
        .collect();
    tmds_session::clean_text(&short)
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

/// A name for a ghost, from its file's.
pub fn ghost_name(file: &str, taken: &[&str]) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let name = accepted(stem, taken).or_else(|| accepted("A ghost", taken));
    name.unwrap_or_else(|| "A ghost".into())
}

/// How a save that comes resembles one that is there (`docs/studio/library.md` 4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Likeness {
    /// Its file has the same name.
    pub file: bool,
    pub news: News,
}

impl Likeness {
    /// It is a newer version, without a doubt: the same file name, and most of what was there is still there. One track in common is
    /// not enough. Two people can have copied the same one, and the old save would be gone.
    fn is_sure(self) -> bool {
        let News {
            same,
            changed,
            gone,
            ..
        } = self.news;
        self.file && same > 0 && same >= changed + gone
    }

    /// How many signs there are that it may be one.
    fn signs(self) -> u8 {
        u8::from(self.file) + u8::from(self.news.same > 0)
    }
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
    let mut sure = there.iter().filter(|(_, l)| l.is_sure());
    if let (Some((id, _)), None) = (sure.next(), sure.next()) {
        return Verdict::Update(*id);
    }
    let mut all: Vec<&(Id, Likeness)> = there.iter().filter(|(_, l)| l.signs() > 0).collect();
    all.sort_by_key(|(_, l)| std::cmp::Reverse((l.is_sure(), l.signs(), l.news.same)));
    if all.is_empty() {
        Verdict::New
    } else {
        Verdict::Ask(all.into_iter().map(|(id, _)| *id).collect())
    }
}

/// Two saves compared, slot by slot. The same track in another slot counts for nothing: the game can send a track to somebody else's
/// cartridge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct News {
    /// Exactly the same track in the same slot.
    pub same: usize,
    pub new: usize,
    pub changed: usize,
    pub gone: usize,
}

pub fn news(old: &SaveFile, now: &SaveFile) -> News {
    let used = |save: &SaveFile, n: u8| save.used_slots().any(|s| s.number == n);
    let mut news = News::default();
    for s in now.used_slots() {
        let before = old.track(s.number).ok();
        if !used(old, s.number) {
            news.new += 1;
        } else if s.track() != before {
            news.changed += 1;
        } else if before.is_some() {
            // Two that cannot be read prove nothing.
            news.same += 1;
        }
    }
    news.gone = old.used_slots().filter(|s| !used(now, s.number)).count();
    news
}

fn is_or_are(n: usize) -> &'static str {
    if n == 1 { "is" } else { "are" }
}

impl News {
    /// "Your save was updated: 2 new tracks, 1 is gone."
    pub fn text(self) -> String {
        let mut parts = Vec::new();
        if self.new > 0 {
            let s = if self.new == 1 { "" } else { "s" };
            parts.push(format!("{} new track{s}", self.new));
        }
        for (n, what) in [(self.changed, "different"), (self.gone, "gone")] {
            if n > 0 {
                parts.push(format!("{n} {} {what}", is_or_are(n)));
            }
        }
        if parts.is_empty() {
            return "Your save was updated. Its tracks are the same as before.".into();
        }
        format!("Your save was updated: {}.", parts.join(", "))
    }

    /// "1 track is the same, 6 are different, 2 are missing.": to decide whether it is a newer version.
    pub fn compared(self) -> String {
        let first = match self.same {
            0 => "No track is the same".to_owned(),
            1 => "1 track is the same".to_owned(),
            n => format!("{n} tracks are the same"),
        };
        let mut parts = vec![first];
        for (n, what) in [
            (self.changed, "different"),
            (self.gone, "missing"),
            (self.new, "new"),
        ] {
            if n > 0 {
                parts.push(format!("{n} {} {what}", is_or_are(n)));
            }
        }
        format!("{}.", parts.join(", "))
    }

    /// The same for a button, where there are several to choose from: "1 same, 6 different".
    pub fn short(self) -> String {
        format!("{} same, {} different", self.same, self.changed + self.gone)
    }
}

/// What a file is called that no version of the list could tell, until somebody gives it a name.
const NOBODYS: &str = "A file";

/// Whether this is such a name, also with the number of a second one behind it.
pub fn is_nobodys_name(name: &str) -> bool {
    let rest = name.strip_prefix(NOBODYS).map(str::trim_start);
    rest.is_some_and(|r| r.bytes().all(|b| b.is_ascii_digit()))
}

/// What a stored file is, for a list that has to be made again. Its name went with the list.
pub fn recognise(file: &str, bytes: &[u8]) -> NewItem {
    let game = game();
    if file == game.file && bytes.len() as u64 == game.len {
        return game;
    }
    let mut facts = None;
    let own = BlockFile::read(bytes).ok();
    let pack = tmds_sim::pack::is_pack(bytes)
        .then(|| tmds_session::read_pack(bytes).ok())
        .flatten();
    let (kind, name) = if pack.is_some() {
        (PACK, "A training")
    } else if own.is_some() {
        (BLOCK, "A block")
    } else if SaveFile::parse(bytes).is_ok() {
        (SAVE, "A save")
    } else if Nsbmd::parse(bytes).is_ok() {
        (MODEL, "A model")
    } else if Chunk::parse(bytes).is_ok() {
        (SCRIPT, "A script")
    } else if let Look::Ghost(mut f) = ghost::look(bytes) {
        super::laid_out::note(&mut f, bytes);
        facts = Some(f);
        (GHOST, "A ghost")
    } else if tmds_session::build::is_ours(bytes) {
        (TRACK, "A track")
    } else {
        (OTHER, NOBODYS)
    };
    NewItem {
        kind,
        name: name.into(),
        file: file.into(),
        len: bytes.len() as u64,
        source: None,
        ghost: facts,
        block: own.as_ref().map(|f| BlockFacts::of(f, None)),
        pack: pack.as_ref().map(PackFacts::of),
        on: pack.as_ref().and_then(super::pack_facts::track_of),
        look: None,
        from: None,
        by_itself: false,
    }
}

/// "the game, 2 saves and 1 file"
pub fn list_of(kinds: &[&str]) -> String {
    let count = |of: &[&str]| kinds.iter().filter(|k| of.contains(k)).count();
    let mut all = Vec::new();
    if count(&[GAME]) > 0 {
        all.push("the game".to_owned());
    }
    for (n, one) in [
        (count(&[SAVE]), "save"),
        (count(&[GHOST]), "ghost"),
        (count(&[TRACK]), "track"),
        (count(&[BLOCK]), "block"),
        (count(&[PACK]), "training"),
        (count(&[MODEL, SCRIPT, OTHER]), "file"),
    ] {
        if n > 0 {
            let s = if n == 1 { "" } else { "s" };
            all.push(format!("{n} {one}{s}"));
        }
    }
    let last = all.pop().unwrap_or_else(|| "nothing".into());
    if all.is_empty() {
        return last;
    }
    format!("{} and {last}", all.join(", "))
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
            ("\u{202E}vas.\u{200B}exe.sav", &[], "vas.exe"),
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
        let like = |file, same, changed, gone| Likeness {
            file,
            news: News {
                same,
                new: 9,
                changed,
                gone,
            },
        };
        let none = like(false, 0, 1, 1);
        // The same name, and at least as much is as it was as is not.
        let sure = [
            like(true, 1, 0, 0),
            like(true, 1, 1, 0),
            like(true, 3, 1, 2),
        ];
        for l in sure {
            assert_eq!(verdict(&[(1, l)]), Verdict::Update(1), "{l:?}");
        }
        // One track in common, and the rest is another person's; an older copy, from before most of them; nothing in common; a
        // copy under another name.
        for l in [
            like(true, 1, 6, 0),
            like(true, 1, 0, 6),
            like(true, 2, 1, 2),
            like(true, 0, 0, 0),
            like(false, 5, 0, 0),
        ] {
            assert_eq!(verdict(&[(1, l)]), Verdict::Ask(vec![1]), "{l:?}");
        }
        let [s, ..] = sure;
        let (file, track) = (like(true, 0, 1, 0), like(false, 2, 0, 0));
        for (there, want) in [
            (&[][..], Verdict::New),
            (&[(1, none), (2, none)], Verdict::New),
            (&[(1, none), (2, s), (3, file)], Verdict::Update(2)),
            (&[(1, file), (2, s), (3, s)], Verdict::Ask(vec![2, 3, 1])),
            (
                &[(1, file), (2, none), (3, track)],
                Verdict::Ask(vec![3, 1]),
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
        for (now, updated, compared) in [
            (
                save(&[(0, "A"), (1, "B"), (7, "C")]),
                "Your save was updated. Its tracks are the same as before.",
                "3 tracks are the same.",
            ),
            (
                save(&[(0, "A"), (1, "B"), (2, "D"), (3, "E")]),
                "Your save was updated: 2 new tracks, 1 is gone.",
                "2 tracks are the same, 1 is missing, 2 are new.",
            ),
            (
                save(&[(0, "A"), (1, "X"), (7, "Y"), (9, "Z")]),
                "Your save was updated: 1 new track, 2 are different.",
                "1 track is the same, 2 are different, 1 is new.",
            ),
            // The same track in another slot proves nothing.
            (
                save(&[(5, "A")]),
                "Your save was updated: 1 new track, 3 are gone.",
                "No track is the same, 3 are missing, 1 is new.",
            ),
        ] {
            let n = news(&old, &now);
            assert_eq!(
                (n.text().as_str(), n.compared().as_str()),
                (updated, compared)
            );
        }
        assert_eq!(news(&save(&[]), &save(&[])), News::default());
        assert_eq!(
            news(&old, &save(&[(0, "A")])).short(),
            "1 same, 2 different"
        );
    }

    #[test]
    fn lists_for_people() {
        for (kinds, said) in [
            (&[][..], "nothing"),
            (&[GAME], "the game"),
            (&[SAVE, GAME], "the game and 1 save"),
            (&[GAME, SAVE, SAVE, MODEL], "the game, 2 saves and 1 file"),
            (
                &[GHOST, SCRIPT, MODEL, GHOST, SAVE],
                "1 save, 2 ghosts and 2 files",
            ),
        ] {
            assert_eq!(list_of(kinds), said);
        }
        assert!(is_source(&source("a.sav")));
        for other in ["", "a.sav", "0123456789ABCDEF", "0123456789abcdef0"] {
            assert!(!is_source(other), "{other}");
        }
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
