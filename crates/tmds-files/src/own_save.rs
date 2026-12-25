//! A person's own save, of which a copy is made (`docs/studio/into-the-game.md` 2).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tmds_core::save::{CopyError, MAX_FILE_LEN, SaveCopy};

use std::fs::File;

use crate::new_file::{Left, NewFile, NewFileError, Whole, prepare_in};
use crate::read::{ReadError, read};

/// So long after a save was written somebody may still be playing.
const JUST_NOW: Duration = Duration::from_secs(10 * 60);

/// When a save was last written, by its file's date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    LongAgo,
    /// Less than ten minutes ago: the game may still be running.
    JustNow,
    /// The file has no date, or one in the future: a flash card's clock can be wrong. It may have been just now.
    NoTelling,
}

/// Why there is no copy.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Copy(#[from] CopyError),
    #[error(transparent)]
    Read(#[from] ReadError),
    #[error(
        "your save was changed while the copy was made. Close the game, then make the copy again"
    )]
    Changed,
    #[error(transparent)]
    NewFile(#[from] NewFileError),
}

/// A person's save and the copy that is made of it. The file is only read: now, once more before there is a new one, and again when that is written.
///
/// It has no `Debug`: the path and the bytes are somebody's.
pub struct OwnSave {
    path: PathBuf,
    bytes: Vec<u8>,
    pub copy: SaveCopy,
}

impl OwnSave {
    /// # Errors
    /// [`StoreError::Read`], and [`StoreError::Copy`] for a file of which no copy can be made ([`SaveCopy::open`]).
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let bytes = read(path, "the save file", MAX_FILE_LEN)?;
        let copy = SaveCopy::open(&bytes)?;
        Ok(Self {
            path: path.to_owned(),
            bytes,
            copy,
        })
    }

    /// The file as it was when it was opened.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn written(&self) -> Written {
        let date = std::fs::metadata(&self.path).and_then(|m| m.modified());
        date.map_or(Written::NoTelling, |d| how_long_ago(d, SystemTime::now()))
    }

    /// Stores the finished copy in a new file.
    ///
    /// # Errors
    /// [`StoreError::Changed`] if somebody has written the save meanwhile. If something of the new file is left then, it is
    /// [`NewFileError::NoGood`].
    pub fn store(&self, out: &Path) -> Result<(), StoreError> {
        Ok(self.prepare(out)?.name()?)
    }

    /// The same without giving it its name yet.
    ///
    /// # Errors
    /// As [`OwnSave::store`].
    pub fn prepare(&self, out: &Path) -> Result<Whole, StoreError> {
        self.prepare_in(out, |file| file)
    }

    fn prepare_in<F: NewFile>(
        &self,
        out: &Path,
        wrap: impl FnOnce(File) -> F,
    ) -> Result<Whole, StoreError> {
        let file = self.copy.finish()?;
        self.is_unchanged()?;
        let still = || self.is_unchanged().map_err(|e| e.to_string());
        let made = prepare_in(out, &file, &still, wrap);
        if let Err(NewFileError::NoGood { left, .. }) = &made
            && *left == Left::Nothing
        {
            self.is_unchanged()?;
        }
        Ok(made?)
    }

    fn is_unchanged(&self) -> Result<(), StoreError> {
        if read(&self.path, "the save file", MAX_FILE_LEN)? == self.bytes {
            Ok(())
        } else {
            Err(StoreError::Changed)
        }
    }
}

fn how_long_ago(date: SystemTime, now: SystemTime) -> Written {
    match now.duration_since(date) {
        Ok(age) if age >= JUST_NOW => Written::LongAgo,
        Ok(_) => Written::JustNow,
        Err(_) => Written::NoTelling,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{Image, Packed};
    use crate::new_file::tests::folder;
    use std::io::{Read, Seek, Write};

    /// Somebody who plays on while the copy is written: when the new file is on the disk, the save is another one.
    struct Meanwhile<'a> {
        file: File,
        save: &'a Path,
        becomes: Option<&'a [u8]>,
    }

    impl Read for Meanwhile<'_> {
        fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
            self.file.read(to)
        }
    }

    impl Write for Meanwhile<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.file.write(bytes)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.file.flush()
        }
    }

    impl Seek for Meanwhile<'_> {
        fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
            self.file.seek(to)
        }
    }

    impl NewFile for Meanwhile<'_> {
        fn sync(&mut self) -> std::io::Result<()> {
            match self.becomes {
                Some(b) => std::fs::write(self.save, b)?,
                None => std::fs::remove_file(self.save)?,
            }
            NewFile::sync(&mut self.file)
        }

        fn empty(&mut self) -> std::io::Result<()> {
            NewFile::empty(&mut self.file)
        }
    }

    /// Two saves of the same length: the second is what the game writes a little later.
    fn saves() -> (Vec<u8>, Vec<u8>) {
        let mut i = Image::default();
        i.save(0, &Packed::roads(18).pack());
        let before = i.build();
        i.save(1, &Packed::race().pack());
        (before, i.build())
    }

    #[test]
    fn a_save_that_has_changed_gives_no_copy() {
        let dir = folder("changed");
        let (path, out) = (dir.join("a.sav"), dir.join("new.sav"));
        let (before, after) = saves();
        std::fs::write(&path, &before).expect("a file");
        let mut save = OwnSave::open(&path).expect("a save");
        save.copy.remove(0).expect("a track");

        // Between opening and storing: there is no new file at all.
        let mut shorter = before.clone();
        shorter.pop();
        for other in [&after[..], &shorter, &[]] {
            std::fs::write(&path, other).expect("a file");
            assert!(matches!(save.store(&out), Err(StoreError::Changed)));
            assert!(!out.exists() && std::fs::read(&path).expect("a file") == other);
        }
        std::fs::remove_file(&path).expect("a file");
        assert!(matches!(save.store(&out), Err(StoreError::Read(_))));
        assert!(!out.exists() && !path.exists());

        // The same file again, as it was read: it is a good copy.
        std::fs::write(&path, &before).expect("a file");
        save.store(&out).expect("a copy");
        assert!(std::fs::read(&out).expect("the copy") == save.copy.finish().expect("a copy"));
        assert!(std::fs::read(&path).expect("a file") == before);
        // And nothing goes over it.
        let again = save.store(&out);
        assert!(matches!(
            again,
            Err(StoreError::NewFile(NewFileError::Exists))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_that_changes_while_the_copy_is_written_gives_none() {
        let dir = folder("meanwhile");
        let path = dir.join("a.sav");
        let (before, after) = saves();
        for (n, becomes, says) in [
            (0, Some(&after[..]), "your save was changed"),
            (1, None, "reading the save file"),
        ] {
            std::fs::write(&path, &before).expect("a file");
            let mut save = OwnSave::open(&path).expect("a save");
            save.copy.remove(0).expect("a track");
            let out = dir.join(format!("new{n}.sav"));
            let plays_on = |file| Meanwhile {
                file,
                save: &path,
                becomes,
            };
            let error = save.prepare_in(&out, plays_on).expect_err("no copy");
            assert!(error.to_string().starts_with(says), "{error}");
            let there = std::fs::read_dir(&dir).expect("the folder").count();
            assert_eq!(there, usize::from(becomes.is_some()), "nothing is left");
            // What the game has written meanwhile is not ours to touch.
            assert!(std::fs::read(&path).ok().as_deref() == becomes);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_date_in_the_future_is_no_long_time_ago() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let ago = |s| how_long_ago(now - Duration::from_secs(s), now);
        assert_eq!((ago(0), ago(599)), (Written::JustNow, Written::JustNow));
        assert_eq!(
            (ago(600), ago(1 << 30)),
            (Written::LongAgo, Written::LongAgo)
        );
        let ahead = |s| how_long_ago(now + Duration::from_secs(s), now);
        assert_eq!(
            (ahead(1), ahead(1 << 30)),
            (Written::NoTelling, Written::NoTelling)
        );

        // By the file's own date.
        let dir = folder("dates");
        let path = dir.join("a.sav");
        std::fs::write(&path, saves().0).expect("a file");
        let save = OwnSave::open(&path).expect("a save");
        assert_eq!(save.written(), Written::JustNow);
        let file = File::options().write(true).open(&path).expect("a file");
        let hour = Duration::from_secs(3600);
        for (date, is) in [
            (SystemTime::now() + hour, Written::NoTelling),
            (SystemTime::now() - hour, Written::LongAgo),
        ] {
            file.set_modified(date).expect("another date");
            assert_eq!(save.written(), is);
        }
        drop(file);
        std::fs::remove_file(&path).expect("a file");
        assert_eq!(save.written(), Written::NoTelling);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
