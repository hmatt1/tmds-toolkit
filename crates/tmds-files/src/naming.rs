//! A finished file gets its name in one go, and never in place of something else. Videos do it as well (`tmds-video`).

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// Gives a finished file its name in the same folder. Whoever ends the program in this moment finds all of it under that name, or nothing. `bytes`: how many it has.
///
/// # Errors
/// [`ErrorKind::AlreadyExists`]: something is there, and it stays as it is. Any other: this disk can't do it. The file keeps its old name then.
pub fn name(from: &Path, to: &Path, bytes: u64) -> io::Result<()> {
    name_with(from, to, bytes, |from, to| std::fs::hard_link(from, to))
}

/// `link`: gives a file a second name, as `std::fs::hard_link`. Tests say with it that a disk has none.
///
/// # Errors
/// As [`name`].
pub fn name_with(
    from: &Path,
    to: &Path,
    bytes: u64,
    link: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    match link(from, to) {
        Ok(()) if is_there(to, bytes) => {
            let _ = std::fs::remove_file(from);
            return Ok(());
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(e),
        // Not every disk has a second name for a file, as those of most USB sticks.
        _ => {}
    }
    moves_where_nothing_is(from, to);
    // What counts is what is there afterwards, and not what the system says.
    if is_there(to, bytes) && matches!(from.try_exists(), Ok(false)) {
        return Ok(());
    }
    Err(match to.symlink_metadata() {
        Ok(_) => ErrorKind::AlreadyExists.into(),
        Err(_) => ErrorKind::Unsupported.into(),
    })
}

/// Whether there is a file with all of its bytes.
pub fn is_there(path: &Path, bytes: u64) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == bytes)
}

/// `std::fs::rename` replaces whatever is there. Windows' `StorageFile.RenameAsync` with `FailIfExists` does not: it is an error "if the file or folder already exists" (Microsoft's page about
/// `NameCollisionOption`). It only gives another name, and leaves the file in its folder.
#[cfg(windows)]
fn moves_where_nothing_is(from: &Path, to: &Path) {
    use windows::Storage::{NameCollisionOption, StorageFile};
    use windows::core::HSTRING;

    if from.parent() != to.parent() {
        return;
    }
    let go = || -> windows::core::Result<()> {
        // It knows no path that begins somewhere in the open folder.
        let from = std::path::absolute(from).unwrap_or_else(|_| from.to_owned());
        let from = HSTRING::from(plain(from).as_path());
        let name = HSTRING::from(to.file_name().unwrap_or_default());
        let file = StorageFile::GetFileFromPathAsync(&from)?.join()?;
        file.RenameAsync(&name, NameCollisionOption::FailIfExists)?
            .join()
    };
    let _ = go();
}

/// Elsewhere there is no way without `unsafe`.
#[cfg(not(windows))]
fn moves_where_nothing_is(_: &Path, _: &Path) {}

/// The same path without the long form (`\\?\C:\film.mp4`), which other programs and `fs::canonicalize` give, and which this part of Windows does not know.
pub fn plain(path: PathBuf) -> PathBuf {
    use std::path::{Component, Prefix};

    let mut parts = path.components();
    let Some(Component::Prefix(p)) = parts.next() else {
        return path;
    };
    let mut plain = std::ffi::OsString::new();
    match p.kind() {
        Prefix::VerbatimDisk(letter) => plain.push(format!("{}:\\", letter as char)),
        Prefix::VerbatimUNC(server, share) => {
            plain.push("\\\\");
            plain.push(server);
            plain.push("\\");
            plain.push(share);
            plain.push("\\");
        }
        _ => return path,
    }
    let mut plain = PathBuf::from(plain);
    plain.extend(parts.filter(|c| !matches!(c, Component::RootDir)));
    plain
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::new_file::tests::folder;

    #[cfg(windows)]
    #[test]
    fn paths_lose_their_long_form() {
        let is = |long: &str, short: &str| assert_eq!(plain(long.into()), PathBuf::from(short));
        is(r"\\?\C:\a b\film.mp4", r"C:\a b\film.mp4");
        is(r"\\?\UNC\server\share\film.mp4", r"\\server\share\film.mp4");
        for same in [r"C:\film.mp4", r"\\server\share\film.mp4", "film.mp4"] {
            is(same, same);
        }
    }

    /// Whatever is at the name stays, on a disk with second names for files and on one without.
    #[test]
    fn a_name_never_replaces_anything() {
        let dir = folder("naming");
        let part = dir.join("a.part");
        for n in 0..2 {
            let way = |from: &Path, to: &Path| match n {
                0 => std::fs::hard_link(from, to),
                _ => Err(ErrorKind::Unsupported.into()),
            };
            std::fs::write(&part, b"new").expect("a file");
            let taken = dir.join(format!("taken{n}.sav"));
            std::fs::write(&taken, b"mine").expect("a file");
            let is_folder = dir.join(format!("folder{n}.sav"));
            std::fs::create_dir(&is_folder).expect("a folder");
            for to in [&taken, &is_folder] {
                let e = name_with(&part, to, 3, way).expect_err("it is taken");
                assert_eq!(e.kind(), ErrorKind::AlreadyExists);
            }
            assert_eq!(std::fs::read(&taken).expect("theirs"), b"mine");
            assert!(is_there(&part, 3), "it keeps the name it has");
            let free = dir.join(format!("free{n}.sav"));
            let named = name_with(&part, &free, 3, way);
            // Without second names only Windows can do it.
            assert_eq!(named.is_ok(), n == 0 || cfg!(windows));
            assert!(is_there(&free, 3) != is_there(&part, 3));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
