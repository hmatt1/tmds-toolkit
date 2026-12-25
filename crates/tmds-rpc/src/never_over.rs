//! What is never written over, whoever asks for it and however: a DS game, a save, and the files that a command itself reads. A person has one copy of these, and
//! no program can make another. Every way of `tmds` to write a file asks here.

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Component, Path};

use tmds_core::rom::is_a_ds_game;
use tmds_core::save::is_a_save;

/// Why this place is left alone. In words that need no path: that can be personal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    Game,
    Save,
    /// The command reads this file, by whatever way.
    Input,
    /// On Windows `my.sav:x` is no file of its own but a hidden part of `my.sav`.
    Colon,
    /// Something is there, and the system does not say what.
    Unknown,
}

impl std::fmt::Display for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Game => "a DS game is there, and a game is never written over",
            Self::Save => "a save is there, and a save is never written over",
            Self::Input => {
                "this is one of the files that the command reads, and they are never written over"
            }
            Self::Colon => "a file's name cannot have a colon",
            Self::Unknown => {
                "something is there that cannot be looked into, so it is not written over"
            }
        })
    }
}

/// More than any save has.
const LONGEST_SAVE: u64 = 16 << 20;

/// By its name. A save that is damaged beyond use, or one of another game, is still somebody's.
fn by_name(at: &Path) -> Option<Kept> {
    let ending = at.extension()?.to_str()?.to_ascii_lowercase();
    match &*ending {
        "nds" | "srl" => Some(Kept::Game),
        "sav" | "dsv" | "duc" => Some(Kept::Save),
        _ => None,
    }
}

fn by_contents(file: File, len: u64) -> std::io::Result<Option<Kept>> {
    let most = if len <= LONGEST_SAVE { len } else { 0x200 };
    let mut bytes = Vec::new();
    file.take(most).read_to_end(&mut bytes)?;
    if is_a_ds_game(&bytes) {
        return Ok(Some(Kept::Game));
    }
    Ok((len <= LONGEST_SAVE && is_a_save(&bytes)).then_some(Kept::Save))
}

/// Whether two files have the same in them. Then they may be one file with two names (a hard link), which no path tells.
fn are_alike(a: &Path, b: &Path) -> std::io::Result<bool> {
    if fs::metadata(a)?.len() != fs::metadata(b)?.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (File::open(a)?, File::open(b)?);
    let mut of_a = Vec::new();
    let mut of_b = Vec::new();
    loop {
        of_a.clear();
        of_b.clear();
        let n = a.by_ref().take(1 << 16).read_to_end(&mut of_a)?;
        b.by_ref().take(1 << 16).read_to_end(&mut of_b)?;
        if of_a != of_b {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

/// Whether a file may be written here, as far as what is there now goes. `inputs`: what the command reads. Whether something harmless may be written over is
/// another question, and the person's.
///
/// # Errors
/// [`Kept`]: it may not, whatever anybody has said.
pub fn never_over(at: &Path, inputs: &[&Path]) -> Result<(), Kept> {
    let hidden =
        |c: Component<'_>| matches!(c, Component::Normal(n) if n.to_string_lossy().contains(':'));
    if cfg!(windows) && at.components().any(hidden) {
        return Err(Kept::Colon);
    }
    // Through every link, and on Windows with the letters that the file itself has.
    let real = match fs::canonicalize(at) {
        Ok(real) => real,
        Err(_) => {
            return match fs::symlink_metadata(at) {
                Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                    Ok(())
                }
                _ => Err(Kept::Unknown),
            };
        }
    };
    let about = fs::metadata(&real).map_err(|_| Kept::Unknown)?;
    if !about.is_file() {
        // A folder cannot be written over, and a device has nothing to lose.
        return Ok(());
    }
    if let Some(kept) = by_name(at).or_else(|| by_name(&real)) {
        return Err(kept);
    }
    let file = File::open(&real).map_err(|_| Kept::Unknown)?;
    if let Some(kept) = by_contents(file, about.len()).map_err(|_| Kept::Unknown)? {
        return Err(kept);
    }
    for input in inputs {
        let Ok(input) = fs::canonicalize(input) else {
            // One that is not there cannot be this one.
            continue;
        };
        let is_it = input == real || about.len() > 0 && are_alike(&input, &real).unwrap_or(true);
        if is_it {
            return Err(Kept::Input);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folders::tests::Room;

    /// What a game begins with, as far as anybody looks: the check value of the logo, which is the same in all of them.
    pub fn game() -> Vec<u8> {
        let mut bytes = vec![7; 0x4000];
        bytes[0x15c..0x15e].copy_from_slice(&0xcf56_u16.to_le_bytes());
        bytes
    }

    #[test]
    fn games_and_saves_stay_whatever_they_are_called() {
        let room = Room::new();
        let put = |name: &str, bytes: &[u8]| {
            let at = room.0.join(name);
            fs::write(&at, bytes).expect("writes");
            at
        };
        let no_cash = b"NocashGbaBackupMediaSavDataFile and more";
        for (name, bytes, kept) in [
            ("a.nds", &b"anything"[..], Kept::Game),
            ("b.SAV", b"anything", Kept::Save),
            ("c.dsv", b"", Kept::Save),
            ("d.ghost", &game(), Kept::Game),
            ("e", no_cash, Kept::Save),
            // A chip that nobody has saved to.
            ("f.bin", &[0xff; 0x10000], Kept::Save),
            ("g.csv", b"numbers |-DESMUME SAVE-|", Kept::Save),
        ] {
            let at = put(name, bytes);
            assert_eq!(never_over(&at, &[]), Err(kept), "{name}");
        }
        for (name, bytes) in [
            ("a.ghost", &b"a ghost"[..]),
            ("b.png", &[0; 100]),
            ("c.txt", b""),
        ] {
            assert_eq!(never_over(&put(name, bytes), &[]), Ok(()), "{name}");
        }
        // What is not there yet can have any name, and a folder is no file.
        for free in ["new.sav", "new.nds", "no/such/folder.csv"] {
            assert_eq!(never_over(&room.0.join(free), &[]), Ok(()), "{free}");
        }
        assert_eq!(never_over(&room.0, &[]), Ok(()));
        if cfg!(windows) {
            let hidden = room.0.join("b.SAV:x");
            assert_eq!(never_over(&hidden, &[]), Err(Kept::Colon));
        }
    }

    #[test]
    fn an_input_stays_by_whatever_way_it_is_named() {
        let room = Room::new();
        let list = room.0.join("Buttons.txt");
        fs::write(&list, "gas").expect("writes");
        let other = room.0.join("other.txt");
        fs::write(&other, "air").expect("writes");
        let is_kept = |at: &Path| never_over(at, &[&other, &list]) == Err(Kept::Input);
        assert!(is_kept(&list) && is_kept(&other));
        // Round about.
        fs::create_dir(room.0.join("in")).expect("a folder");
        assert!(is_kept(&room.0.join("in/../Buttons.txt")));
        if cfg!(windows) {
            assert!(is_kept(&room.0.join("bUTTONS.TXT")));
        }
        // Another name for the same file.
        let hard = room.0.join("hard.txt");
        fs::hard_link(&list, &hard).expect("a second name");
        assert!(is_kept(&hard));
        let soft = room.0.join("soft.txt");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&list, &soft);
        // Windows lets only some people make one.
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&list, &soft);
        if cfg!(unix) || made.is_ok() {
            made.expect("a link");
            assert!(is_kept(&soft));
            // One to nowhere: who knows what it is for.
            fs::remove_file(&list).expect("removes");
            assert_eq!(never_over(&soft, &[]), Err(Kept::Unknown));
        }
        let new = room.0.join("new.txt");
        fs::write(&new, "sea").expect("writes");
        assert_eq!(never_over(&new, &[&other, &list]), Ok(()));
    }
}
