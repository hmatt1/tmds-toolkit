//! Which save belongs to a game. **Emulators and flash cards go by the name of the file alone,** so a new game with the name of an old one gets its save, and writes over it.

use std::path::{Path, PathBuf};

/// Endings of saves: most programs, DeSmuME, RetroArch, and some flash cards.
const SAVES: [&str; 4] = ["sav", "dsv", "srm", "duc"];

/// `Mine.NDS` is `mine`.
fn bare(path: &Path) -> Option<String> {
    Some(path.file_stem()?.to_string_lossy().to_lowercase())
}

/// Whether two games would get the same save, wherever they are: some emulators keep all saves in one folder.
pub fn belongs_to(one: &Path, other: &Path) -> bool {
    bare(one).is_some_and(|b| Some(b) == bare(other))
}

/// The saves that are there already and that a game of this name would get: beside it, or in the folder `saves` there, where some flash cards have them. In any case of letters, and also
/// as `mine.nds.sav`.
pub fn saves_of(game: &Path) -> Vec<PathBuf> {
    let folder = match game.parent() {
        Some(p) if p != Path::new("") => p.to_owned(),
        _ => PathBuf::from("."),
    };
    let Some(name) = bare(game) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for folder in [folder.join("saves"), folder] {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let ending = path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            let of = bare(&path).unwrap_or_default();
            let of = of.strip_suffix(".nds").unwrap_or(&of);
            if SAVES.contains(&&ending[..]) && of == name {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::new_file::tests::folder;

    #[test]
    fn a_save_goes_by_the_name() {
        let dir = folder("saves-of");
        std::fs::create_dir_all(dir.join("saves")).expect("a folder");
        let put = |name: &str| std::fs::write(dir.join(name), b"x").expect("a file");
        for name in ["mine.txt", "mine2.sav", "min.sav", "mine.nds", "other.sav"] {
            put(name);
        }
        let of = |name: &str| -> Vec<String> {
            let all = saves_of(&dir.join(name));
            let name = |p: &PathBuf| {
                p.strip_prefix(&dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            };
            all.iter().map(name).collect()
        };
        assert_eq!(of("mine.nds"), [""; 0]);
        for name in [
            "Mine.sav",
            "mine.DSV",
            "mine.srm",
            "mine.nds.sav",
            "saves/mine.duc",
        ] {
            put(name);
        }
        let all = of("MINE.nds");
        assert_eq!(all.len(), 5, "{all:?}");
        assert_eq!(of("other.nds"), ["other.sav"]);
        assert_eq!(of("none.nds"), [""; 0]);
        assert!(saves_of(&dir.join("nowhere").join("mine.nds")).is_empty());
        assert!(belongs_to(Path::new("a/Game.nds"), Path::new("b/game.NDS")));
        assert!(!belongs_to(
            Path::new("a/game.nds"),
            Path::new("a/game 2.nds")
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
