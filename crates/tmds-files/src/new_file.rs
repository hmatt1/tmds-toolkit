//! A file that is not there yet.

use std::fs::File;
use std::io::{Error, ErrorKind, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};

use crate::naming;

/// What our files end in until they are whole, before a number. Long, so that nobody else has files that are called so.
const PART: &str = ".tmds-part";

/// What is left on the disk of a file that is no good.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Left {
    #[error("Nothing of it is left")]
    Nothing,
    #[error("The new file is no good and was emptied; you can delete it")]
    Emptied,
    #[error("The new file is no good: don't use it, delete it")]
    Full,
}

/// Why there is no new file.
#[derive(Debug, thiserror::Error)]
pub enum NewFileError {
    #[error("there is something of that name already, and nothing is ever overwritten")]
    Exists,
    /// On Windows `my.sav:x` is not a file of its own but a hidden part of `my.sav`, which can be the person's own save.
    #[error("a file's name cannot have a colon")]
    Colon,
    #[error("{0}")]
    NotMade(Error),
    /// It was made, and is no good.
    #[error("{why}. {left}")]
    NoGood { why: String, left: Left },
}

/// Stores a file that is not there yet and reads it again. `still`: whether it is still wanted then, or why not. Nothing has the name before all of it is on the disk.
///
/// # Errors
/// [`NewFileError`]. All but [`NewFileError::NoGood`] leave nothing behind.
pub fn write_new(
    path: &Path,
    bytes: &[u8],
    still: &dyn Fn() -> Result<(), String>,
) -> Result<(), NewFileError> {
    prepare(path, bytes, still)?.name()
}

/// A new file that is whole and was read again, under a name of ours beside the one that it is to have. It goes when this goes. Files that belong together are all prepared first, and then get
/// their names.
#[derive(Debug)]
pub struct Whole {
    part: PathBuf,
    to: PathBuf,
    bytes: u64,
}

/// The first half of [`write_new`].
///
/// # Errors
/// As there.
pub fn prepare(
    path: &Path,
    bytes: &[u8],
    still: &dyn Fn() -> Result<(), String>,
) -> Result<Whole, NewFileError> {
    prepare_in(path, bytes, still, |file| file)
}

/// `wrap`: tests put a bad disk around the file, or somebody who plays on.
pub(crate) fn prepare_in<F: NewFile>(
    path: &Path,
    bytes: &[u8],
    still: &dyn Fn() -> Result<(), String>,
    wrap: impl FnOnce(File) -> F,
) -> Result<Whole, NewFileError> {
    if has_a_colon(path) {
        return Err(NewFileError::Colon);
    }
    if path.symlink_metadata().is_ok() {
        return Err(NewFileError::Exists);
    }
    let (part, file) = part_of(path)?;
    let whole = Whole {
        part,
        to: path.to_owned(),
        bytes: bytes.len() as u64,
    };
    let mut file = wrap(file);
    let done = fill(&mut file, bytes, still);
    drop(file);
    match done {
        Ok(()) => Ok(whole),
        Err(NewFileError::NoGood { why, left }) => {
            let is_gone = std::fs::remove_file(&whole.part).is_ok();
            let left = if is_gone { Left::Nothing } else { left };
            Err(NewFileError::NoGood { why, left })
        }
        Err(e) => Err(e),
    }
}

/// A new file beside this one. What a program that was ended has left there stays.
fn part_of(path: &Path) -> Result<(PathBuf, File), NewFileError> {
    for n in 1..100 {
        let mut name = path.as_os_str().to_owned();
        name.push(format!("{PART}{n}"));
        let part = PathBuf::from(name);
        match create_new(&part) {
            Ok(file) => return Ok((part, file)),
            Err(NewFileError::Exists) => {}
            Err(e) => return Err(e),
        }
    }
    let why = "too many files are left here that end in \".tmds-part\" and a number: delete them";
    Err(NewFileError::NotMade(Error::other(why)))
}

impl Whole {
    /// Gives it its name.
    ///
    /// # Errors
    /// [`NewFileError::Exists`]: somebody has put something there meanwhile, and it stays. The others only on a disk that can give no file another name without replacing what is there: on
    /// that it is written once more, under its name.
    pub fn name(self) -> Result<(), NewFileError> {
        match naming::name(&self.part, &self.to, self.bytes) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(NewFileError::Exists),
            Err(_) => self.write_under_its_name(),
        }
    }

    fn write_under_its_name(&self) -> Result<(), NewFileError> {
        let bytes = std::fs::read(&self.part).map_err(NewFileError::NotMade)?;
        fill(&mut create_new(&self.to)?, &bytes, &|| Ok(()))
    }
}

impl Drop for Whole {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.part);
    }
}

/// A file that was made a moment ago and is still open.
pub(crate) trait NewFile: Read + Write + Seek {
    /// Waits until all of it is on the disk.
    fn sync(&mut self) -> std::io::Result<()>;
    /// Takes everything out of it.
    fn empty(&mut self) -> std::io::Result<()>;
}

impl NewFile for File {
    fn sync(&mut self) -> std::io::Result<()> {
        self.sync_all()
    }

    fn empty(&mut self) -> std::io::Result<()> {
        self.set_len(0)?;
        self.sync_all()
    }
}

fn has_a_colon(path: &Path) -> bool {
    let hidden =
        |c: Component<'_>| matches!(c, Component::Normal(n) if n.to_string_lossy().contains(':'));
    cfg!(windows) && path.components().any(hidden)
}

/// Makes a file that is not there yet. Nothing that exists is ever opened for writing. On Windows nobody else can write to it, rename or delete it
/// as long as it is open here.
fn create_new(path: &Path) -> Result<File, NewFileError> {
    if has_a_colon(path) {
        return Err(NewFileError::Colon);
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(windows)]
    {
        const FILE_SHARE_READ: u32 = 1;
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, FILE_SHARE_READ);
    }
    options.open(path).map_err(|e| match e.kind() {
        ErrorKind::AlreadyExists => NewFileError::Exists,
        _ => NewFileError::NotMade(e),
    })
}

/// Writes a new file and reads it back **through the same handle**. If something is wrong, it is emptied through it, too.
fn fill(
    file: &mut impl NewFile,
    bytes: &[u8],
    still: &dyn Fn() -> Result<(), String>,
) -> Result<(), NewFileError> {
    let mut store = || -> std::io::Result<bool> {
        file.write_all(bytes)?;
        file.sync()?;
        file.rewind()?;
        let mut there = Vec::with_capacity(bytes.len() + 1);
        file.take(bytes.len() as u64 + 1).read_to_end(&mut there)?;
        Ok(there == bytes)
    };
    let why = match store() {
        Ok(true) => match still() {
            Ok(()) => return Ok(()),
            Err(e) => e,
        },
        Ok(false) => "the new file is not what was written".to_owned(),
        Err(e) => format!("the new file could not be written: {e}"),
    };
    let left = match file.empty() {
        Ok(()) => Left::Emptied,
        Err(_) => Left::Full,
    };
    Err(NewFileError::NoGood { why, left })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A folder of its own for a test.
    pub(crate) fn folder(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tmds-files-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        dir
    }

    /// A disk that gives back something else than what was written, or fails, and what others try to do with the file meanwhile.
    struct Bad<'a> {
        file: File,
        path: &'a Path,
        what: &'static str,
    }

    impl Read for Bad<'_> {
        fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
            if cfg!(windows) {
                let write = std::fs::OpenOptions::new().write(true).open(self.path);
                assert!(write.is_err(), "somebody else can write to it");
                assert!(std::fs::remove_file(self.path).is_err());
                assert!(std::fs::rename(self.path, self.path.with_extension("x")).is_err());
            }
            let n = self.file.read(to)?;
            match self.what {
                "read" => Err(Error::other("a bad disk")),
                "other" if n > 0 => {
                    to[0] ^= 1;
                    Ok(n)
                }
                _ => Ok(n),
            }
        }
    }

    impl Write for Bad<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let n = self.file.write(&bytes[..bytes.len().min(100)])?;
            if self.what == "write" {
                return Err(Error::other("a full disk"));
            }
            Ok(n)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.file.flush()
        }
    }

    impl Seek for Bad<'_> {
        fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
            self.file.seek(to)
        }
    }

    impl NewFile for Bad<'_> {
        fn sync(&mut self) -> std::io::Result<()> {
            NewFile::sync(&mut self.file)
        }

        fn empty(&mut self) -> std::io::Result<()> {
            if self.what == "stuck" {
                return Err(Error::other("a bad disk"));
            }
            NewFile::empty(&mut self.file)
        }
    }

    #[test]
    fn a_file_that_is_no_good_is_emptied_and_never_deleted() {
        let dir = folder("no-good");
        let bytes: Vec<u8> = (0..1000u32).map(|k| k as u8).collect();
        let good = || Ok(());
        let not_wanted = || Err("it is not wanted".to_owned());
        let emptied = "The new file is no good and was emptied";
        for (what, still, says, then) in [
            (
                "read",
                &good as &dyn Fn() -> Result<(), String>,
                "could not be written: a bad disk",
                emptied,
            ),
            ("write", &good, "could not be written: a full disk", emptied),
            ("other", &good, "is not what was written", emptied),
            ("nothing", &not_wanted, "it is not wanted", emptied),
            (
                "stuck",
                &not_wanted,
                "it is not wanted",
                "The new file is no good: don't use it",
            ),
        ] {
            let path = dir.join(format!("{what}.sav"));
            let file = create_new(&path).expect("a new file");
            let mut bad = Bad {
                file,
                path: &path,
                what,
            };
            let error = fill(&mut bad, &bytes, still).expect_err(what).to_string();
            assert!(
                error.contains(&format!("{says}. {then}")),
                "{what}: {error}"
            );
            drop(bad);
            let len = std::fs::metadata(&path).expect("it is still there").len();
            assert_eq!(len, if what == "stuck" { 1000 } else { 0 }, "{what}");
            // It is in nobody's way, but it is not written a second time either.
            let again = write_new(&path, &bytes, &good);
            assert!(matches!(again, Err(NewFileError::Exists)));
        }
        // A disk that takes little at a time is a good one.
        let path = dir.join("less.sav");
        let file = create_new(&path).expect("a new file");
        let mut slow = Bad {
            file,
            path: &path,
            what: "nothing",
        };
        fill(&mut slow, &bytes, &good).expect("a good file");
        drop(slow);
        assert!(std::fs::read(&path).expect("a file") == bytes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Nothing has the name before all of it is there, and nothing of ours is left if it does not get so far.
    #[test]
    fn a_name_stands_for_a_whole_file() {
        let dir = folder("whole");
        let names = || {
            let all = std::fs::read_dir(&dir).expect("the folder").flatten();
            let mut all: Vec<String> = all
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            all.sort();
            all
        };
        let path = dir.join("a.sav");
        let part = "a.sav.tmds-part1";
        // While it is written, somebody ends the program.
        let looks = || {
            assert_eq!(names(), [part]);
            Ok(())
        };
        let whole = prepare(&path, b"new", &looks).expect("it is whole");
        assert_eq!(names(), [part]);
        drop(whole);
        assert_eq!(names(), [""; 0], "nobody wants it any more");
        write_new(&path, b"new", &looks).expect("a file");
        assert_eq!(names(), ["a.sav"]);
        assert!(std::fs::read(&path).expect("a file") == b"new");

        // What an ended program has left is in nobody's way, and stays.
        let path = dir.join("b.sav");
        std::fs::write(dir.join("b.sav.tmds-part1"), b"half").expect("a file");
        write_new(&path, b"new", &|| Ok(())).expect("a file");
        assert_eq!(names(), ["a.sav", "b.sav", "b.sav.tmds-part1"]);

        // It is not wanted, or the disk is bad: nothing is left, and that is said.
        let path = dir.join("c.sav");
        let e = write_new(&path, b"new", &|| Err("not wanted".into())).expect_err("no file");
        assert_eq!(e.to_string(), "not wanted. Nothing of it is left");
        let bad = |file| Bad {
            file,
            path: &path,
            what: "stuck",
        };
        prepare_in(&path, b"new", &|| Err("no".into()), bad).expect_err("no file");
        assert_eq!(names().len(), 3);

        // Somebody puts something there in the last moment.
        let whole = prepare(&path, b"new", &|| Ok(())).expect("it is whole");
        std::fs::write(&path, b"theirs").expect("a file");
        assert!(matches!(whole.name(), Err(NewFileError::Exists)));
        assert!(std::fs::read(&path).expect("a file") == b"theirs");
        assert_eq!(names().len(), 4);

        // A disk on which no file can get another name: it is written once more, and never over something.
        let path = dir.join("d.sav");
        let whole = prepare(&path, b"new", &|| Ok(())).expect("it is whole");
        whole.write_under_its_name().expect("a file");
        assert!(std::fs::read(&path).expect("a file") == b"new");
        let again = whole.write_under_its_name();
        assert!(matches!(again, Err(NewFileError::Exists)));
        drop(whole);
        assert_eq!(names().len(), 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_that_is_there_is_touched() {
        let dir = folder("there");
        let path = dir.join("a.sav");
        std::fs::write(&path, b"mine").expect("a file");
        let write = |p: &Path| write_new(p, b"other", &|| Ok(()));
        assert!(matches!(write(&path), Err(NewFileError::Exists)));
        // A folder, and a folder that is not there.
        assert!(write(&dir).is_err());
        let nowhere = write(&dir.join("none").join("a.sav"));
        assert!(matches!(nowhere, Err(NewFileError::NotMade(_))));
        if cfg!(windows) {
            for hidden in ["a.sav:x", "a.sav::$DATA", "new.sav:x"] {
                assert!(matches!(write(&dir.join(hidden)), Err(NewFileError::Colon)));
            }
        }
        assert!(std::fs::read(&path).expect("a file") == b"mine");
        assert_eq!(std::fs::read_dir(&dir).expect("the folder").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
