//! What the library says about files: the names it suggests, and what a stored file is when the list is lost. Pure.

use tmds_core::lua::Chunk;
use tmds_core::nsbmd::Nsbmd;
use tmds_core::rom::{SUPPORTED_SHA1_HEX, SUPPORTED_SIZE};
use tmds_core::save::SaveFile;

use super::index::{GAME, NewItem};

/// What the game is called, whatever its file is.
pub const GAME_NAME: &str = "TrackMania DS (USA)";
const MAX_NAME: usize = 40;

/// The game as an item to keep.
pub fn game() -> NewItem {
    NewItem {
        kind: GAME,
        name: GAME_NAME.into(),
        file: SUPPORTED_SHA1_HEX.to_ascii_lowercase(),
        len: SUPPORTED_SIZE as u64,
    }
}

/// A name for a save, from its file's (`docs/studio/library.md` §4.1). Emulators call a save like the game's file, which would give
/// all of them the same name.
pub fn save_name(file: &str, taken: &[&str]) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let clean: String = stem.chars().filter(|c| !c.is_control()).collect();
    let name: String = clean.trim().chars().take(MAX_NAME).collect();
    let is_free = |n: &str| !taken.iter().any(|t| t.eq_ignore_ascii_case(n));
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

/// What a stored file is, for a list that has to be made again. Its name went with the list.
pub fn recognise(file: &str, bytes: &[u8]) -> NewItem {
    let game = game();
    if file == game.file && bytes.len() as u64 == game.len {
        return game;
    }
    let (kind, name) = if SaveFile::parse(bytes).is_ok() {
        ("save", "A save")
    } else if Nsbmd::parse(bytes).is_ok() {
        ("model", "A model")
    } else if Chunk::parse(bytes).is_ok() {
        ("script", "A script")
    } else {
        ("other", "A file")
    };
    NewItem {
        kind,
        name: name.into(),
        file: file.into(),
        len: bytes.len() as u64,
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
