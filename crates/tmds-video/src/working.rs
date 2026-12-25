//! Files that are not finished yet, under Windows: how they are named and removed, how a finished film gets its name, and what a crash has left.
//!
//! Two rules. **A finished film is never removed**, whatever goes wrong with its name. **Nothing of anybody else is touched**, neither replaced
//! nor removed.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf, Prefix};

use windows::Foundation::IPropertyValue;
use windows::Storage::{NameCollisionOption, StorageFile, StorageFolder};
use windows::core::{HSTRING, Interface};

use crate::beside::settle;
use crate::{IfThere, mp4};

/// What our working files end in, before their number. Long, so that nobody else has files that are called so.
const ENDINGS: [&str; 3] = [
    ".tmds-video-encoding",
    ".tmds-video-film",
    ".tmds-video-sound",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// What Windows writes.
    Encoding,
    /// What becomes the film.
    Film,
    /// Or its sound, if that is a file beside it.
    Sound,
}

/// A finished film.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub path: PathBuf,
    /// For the visitor, if it is not where it was asked for.
    pub why: Option<String>,
    /// How many it has.
    pub bytes: u64,
    /// What was left in the same folder by a program that was ended in the middle.
    pub left: Vec<Leftover>,
}

impl Saved {
    fn at(path: PathBuf, why: Option<String>, bytes: u64) -> Self {
        Self {
            path,
            why,
            bytes,
            left: Vec::new(),
        }
    }

    /// Looks for that. It reads the whole folder.
    pub(crate) fn with_what_was_left(mut self) -> Self {
        let left = self.path.parent().map(leftovers);
        self.left = left.and_then(Result::ok).unwrap_or_default();
        // A whole film is somebody's.
        self.left.retain(|l| !l.is_film);
        self
    }
}

/// Saves the sound of a silent film beside it, under the same name or the next free one. As with the film nothing has that name before all of it is on the disk. It
/// waits for the disk.
///
/// # Errors
/// It cannot be written. Then nothing of it is left.
pub fn save_sound(film: &Path, file: &[u8]) -> io::Result<Saved> {
    let to = film.with_extension("wav");
    let (mut part, mut new) = Part::new(&to, Kind::Sound)?;
    new.write_all(file).and_then(|()| settle(&new))?;
    drop(new);
    part.is_finished();
    part.name(&to, IfThere::TakeNext, file.len() as u64)
}

/// A file of ours that is not finished. It goes when this goes.
pub(crate) struct Part {
    pub path: PathBuf,
    kept: bool,
}

impl Part {
    /// A new file beside `to`.
    pub fn new(to: &Path, kind: Kind) -> io::Result<(Self, File)> {
        let mut last = io::ErrorKind::AlreadyExists.into();
        for n in 1..100 {
            let mut name = to.as_os_str().to_owned();
            name.push(format!("{}{n}", ENDINGS[kind as usize]));
            let path = PathBuf::from(name);
            let mut options = OpenOptions::new();
            match options.read(true).write(true).create_new(true).open(&path) {
                Ok(f) => return Ok((Self { path, kept: false }, f)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = e,
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }

    /// The film is whole: from now on nothing removes it.
    pub fn is_finished(&mut self) {
        self.kept = true;
    }

    /// Gives a film that [is finished](Part::is_finished) its name, or the next free one ("film 2.mp4") if that cannot be had: the file that is there is open in another
    /// program, or somebody has made one in the meantime. `bytes`: how many it has.
    ///
    /// # Errors
    /// It is not there any more, or not all of it: the drive has gone.
    pub fn name(self, to: &Path, if_there: IfThere, bytes: u64) -> io::Result<Saved> {
        self.name_with(to, if_there, bytes, |from, to| std::fs::hard_link(from, to))
    }

    /// `link`: gives a file a second name.
    fn name_with(
        self,
        to: &Path,
        if_there: IfThere,
        bytes: u64,
        link: impl Fn(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<Saved> {
        let words = |p: &Path| p.file_name().unwrap_or_default().display().to_string();
        if if_there == IfThere::Replace && self.moves_to(to, bytes) {
            return Ok(Saved::at(to.into(), None, bytes));
        }
        for n in 1..1000 {
            let path = numbered(to, n);
            let why = (n > 1).then(|| {
                let (old, new) = (words(to), words(&path));
                format!(
                    "There is another file called {old}, or it is open in another program. The video was saved as {new}."
                )
            });
            // The whole film gets this name in one go, or nothing does: whoever ends the program in this moment finds no empty file. That never replaces anything.
            match link(&self.path, &path) {
                Ok(()) if is_there(&path, bytes) => {
                    let _ = std::fs::remove_file(&self.path);
                    return Ok(Saved::at(path, why, bytes));
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                // Not every disk has a second name for a file, as those of most USB sticks.
                _ => {}
            }
            if self.moves_where_nothing_is(&path, bytes) {
                return Ok(Saved::at(path, why, bytes));
            }
            // Something is there, or has come there in this moment: the next one. Else the drive does not answer, and asking a thousand times would take as long as that
            // a thousand times.
            if std::fs::symlink_metadata(&path).is_err() {
                break;
            }
        }
        if !is_there(&self.path, bytes) {
            let why = "the disk, or the connection to it, was gone at the very end";
            return Err(io::Error::new(io::ErrorKind::NotFound, why));
        }
        let name = words(&self.path);
        let why = format!(
            "The video is finished, but Windows did not let it have its name. It is called {name} now. Give it a name that ends in .mp4."
        );
        Ok(Saved::at(self.path.clone(), Some(why), bytes))
    }

    /// Moves it, but never over something. `std::fs::rename` replaces whatever is there. Windows' `StorageFile.RenameAsync` with `FailIfExists` does not: it is an error
    /// "if the file or folder already exists" (Microsoft's page about `NameCollisionOption`).
    fn moves_where_nothing_is(&self, path: &Path, bytes: u64) -> bool {
        // It only gives another name, and leaves the file in its folder.
        if path.parent() != self.path.parent() {
            return false;
        }
        let go = || -> windows::core::Result<()> {
            let from = HSTRING::from(self.path.as_path());
            let name = HSTRING::from(path.file_name().unwrap_or_default());
            let file = StorageFile::GetFileFromPathAsync(&from)?.join()?;
            file.RenameAsync(&name, NameCollisionOption::FailIfExists)?
                .join()
        };
        let _ = go();
        is_there(path, bytes) && matches!(self.path.try_exists(), Ok(false))
    }

    /// Moves it. What counts is what is there afterwards, and not what the system says: a drive in a network can do it and lose the answer, or go away with it.
    fn moves_to(&self, path: &Path, bytes: u64) -> bool {
        let _ = std::fs::rename(&self.path, path);
        is_there(path, bytes) && matches!(self.path.try_exists(), Ok(false))
    }
}

/// Whether there is a file with all of its bytes.
fn is_there(path: &Path, bytes: u64) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == bytes)
}

impl Drop for Part {
    fn drop(&mut self) {
        if !self.kept {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// The same path without the long form (`\\?\C:\film.mp4`), which other programs and `fs::canonicalize` give, and which this part of Windows does not know.
pub(crate) fn plain(path: PathBuf) -> PathBuf {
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

/// `film.mp4`, `film 2.mp4`, `film 3.mp4` ...
fn numbered(to: &Path, n: u32) -> PathBuf {
    if n == 1 {
        return to.into();
    }
    let mut name = to.file_stem().unwrap_or_default().to_owned();
    name.push(format!(" {n}"));
    if let Some(e) = to.extension() {
        name.push(".");
        name.push(e);
    }
    to.with_file_name(name)
}

/// What the toolkit has left in a folder when it was ended in the middle of a film. Offer to remove it: it can have many GB.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leftover {
    pub path: PathBuf,
    pub bytes: u64,
    /// It is a whole film that has only not got its name. It is not removed; it needs a name that ends in `.mp4`.
    pub is_film: bool,
}

/// Our own old working files in this folder, and nothing else: they have our long ending, look like what we write, and nobody uses them now.
///
/// # Errors
/// The folder cannot be read.
pub fn leftovers(folder: &Path) -> io::Result<Vec<Leftover>> {
    let mut all = Vec::new();
    for f in std::fs::read_dir(folder)? {
        all.extend(Leftover::of(&f?.path()));
    }
    all.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(all)
}

impl Leftover {
    fn of(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        let (kind, number) = [Kind::Encoding, Kind::Film, Kind::Sound]
            .into_iter()
            .find_map(|k| Some((k, name.rsplit_once(ENDINGS[k as usize])?.1)))?;
        if number.is_empty() || number.len() > 2 || !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        // Not a link to somewhere else, and no folder.
        let about = std::fs::symlink_metadata(path).ok()?;
        if !about.is_file() {
            return None;
        }
        // A film that is being made has its files open, and then nobody can have them alone.
        let alone = OpenOptions::new().read(true).share_mode(0).open(path);
        let mut file = alone.ok()?;
        let mut head = [0; 8];
        let is_ours = |h: &[u8; 8]| match kind {
            Kind::Sound => &h[..4] == b"RIFF",
            Kind::Encoding | Kind::Film => &h[4..] == b"ftyp",
        };
        if about.len() > 0 && (file.read_exact(&mut head).is_err() || !is_ours(&head)) {
            return None;
        }
        file.rewind().ok()?;
        Some(Self {
            path: path.into(),
            bytes: about.len(),
            is_film: kind == Kind::Film && mp4::is_whole(&mut file),
        })
    }

    /// Removes it, if it is still the same.
    ///
    /// # Errors
    /// It is a whole film, or something else by now, or it cannot be removed.
    pub fn remove(&self) -> io::Result<()> {
        if self.is_film || Self::of(&self.path).as_ref() != Some(self) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        std::fs::remove_file(&self.path)
    }
}

/// How many bytes are free where this folder is. `None` if Windows does not say.
#[must_use]
pub fn free_room(folder: &Path) -> Option<u64> {
    let name = HSTRING::from("System.FreeSpace");
    let ask = || -> windows::core::Result<u64> {
        let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(folder))?.join()?;
        let names = windows_collections::IIterable::<HSTRING>::from(vec![name.clone()]);
        let all = folder.Properties()?.RetrievePropertiesAsync(&names)?;
        let all = all.join()?;
        all.Lookup(&name)?.cast::<IPropertyValue>()?.GetUInt64()
    };
    ask().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("tmds-video-working-{}-{name}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&path).expect("a folder");
            Self(path)
        }

        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, bytes).expect("a file");
            path
        }

        fn names(&self) -> Vec<String> {
            let all = std::fs::read_dir(&self.0).expect("the folder");
            let name = |f: io::Result<std::fs::DirEntry>| {
                f.expect("a file")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            };
            let mut all: Vec<String> = all.map(name).collect();
            all.sort();
            all
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn finished(to: &Path) -> Part {
        let (mut part, mut file) = Part::new(to, Kind::Film).expect("a file");
        io::Write::write_all(&mut file, b"new").expect("written");
        part.is_finished();
        part
    }

    fn named(part: Part, to: &Path, if_there: IfThere) -> Saved {
        part.name(to, if_there, 3).expect("it is there")
    }

    /// The drive goes away with the finished film, or has kept only a part of it. Then nobody is told that it is saved.
    #[test]
    fn a_film_that_is_gone_at_the_end_is_not_saved() {
        let f = Folder::new("gone");
        let to = f.0.join("film.mp4");
        for if_there in [IfThere::Replace, IfThere::TakeNext, IfThere::Refuse] {
            let part = finished(&to);
            std::fs::remove_file(&part.path).expect("removes");
            let e = part.name(&to, if_there, 3).expect_err("it is gone");
            assert!(e.to_string().contains("at the very end"), "{e}");
            assert_eq!(f.names(), Vec::<String>::new(), "no empty file either");
        }
        let e = finished(&to).name(&to, IfThere::TakeNext, 4);
        assert!(e.is_err(), "a byte is missing: {e:?}");
    }

    #[test]
    fn a_film_gets_its_name_or_the_next_free_one() {
        let f = Folder::new("name");
        let to = f.0.join("film.mp4");
        let saved = named(finished(&to), &to, IfThere::TakeNext);
        assert_eq!((saved.path.as_path(), saved.why), (to.as_path(), None));
        // Another one is there now, and may not be replaced.
        f.write("film 2.mp4", b"old");
        let saved = named(finished(&to), &to, IfThere::TakeNext);
        assert_eq!(saved.path, f.0.join("film 3.mp4"));
        assert!(saved.why.expect("a word").contains("saved as film 3.mp4"));
        assert_eq!(std::fs::read(f.0.join("film 2.mp4")).expect("it"), b"old");
        assert_eq!(f.names(), ["film 2.mp4", "film 3.mp4", "film.mp4"]);
    }

    /// As on a USB stick: a file has one name there. Whatever is at a name, or comes there in the last moment, stays, and nothing empty is left.
    #[test]
    fn without_second_names_nothing_is_replaced_either() {
        let f = Folder::new("one-name");
        let to = f.0.join("film.mp4");
        let none = |_: &Path, _: &Path| Err(io::ErrorKind::Unsupported.into());
        let name = |link: &dyn Fn(&Path, &Path) -> io::Result<()>| {
            finished(&to)
                .name_with(&to, IfThere::TakeNext, 3, link)
                .expect("it is there")
        };
        let saved = name(&none);
        assert_eq!((saved.path.as_path(), saved.why), (to.as_path(), None));
        assert_eq!(std::fs::read(&to).expect("the film"), b"new");
        // Somebody writes to the next name when it was free a moment ago.
        let next = f.0.join("film 2.mp4");
        let comes = |_: &Path, to: &Path| {
            if to == next {
                std::fs::write(to, b"old").expect("a file");
            }
            none(to, to)
        };
        assert_eq!(name(&comes).path, f.0.join("film 3.mp4"));
        assert_eq!(std::fs::read(&next).expect("theirs"), b"old");
        std::fs::create_dir(f.0.join("film 4.mp4")).expect("a folder");
        assert_eq!(name(&none).path, f.0.join("film 5.mp4"));
        let want = [
            "film 2.mp4",
            "film 3.mp4",
            "film 4.mp4",
            "film 5.mp4",
            "film.mp4",
        ];
        assert_eq!(f.names(), want);
    }

    /// Its sound has its name when all of it is there, and what is half done is called otherwise and is offered to be removed.
    #[test]
    fn a_sound_is_whole_under_its_name() {
        let f = Folder::new("sound");
        let film = f.0.join("film 2.mp4");
        let wav = [&b"RIFF"[..], &[7; 100]].concat();
        let first = save_sound(&film, &wav).expect("saved");
        let other = save_sound(&film, &wav).expect("saved");
        assert_eq!((first.path, first.bytes), (f.0.join("film 2.wav"), 104));
        assert_eq!(other.path, f.0.join("film 2 2.wav"));
        assert_eq!(std::fs::read(&other.path).expect("it"), wav);
        assert_eq!(f.names().len(), 2);
        let (part, mut new) = Part::new(&f.0.join("film.wav"), Kind::Sound).expect("a file");
        new.write_all(&wav[..50]).expect("half of it");
        drop(new);
        let half = "film.wav.tmds-video-sound1";
        assert!(f.names().contains(&half.to_owned()) && !f.names().contains(&"film.wav".into()));
        let left = Saved::at(film.clone(), None, 1).with_what_was_left().left;
        assert_eq!(left.len(), 1);
        assert_eq!((&left[0].path, left[0].bytes), (&f.0.join(half), 50));
        drop(part);
        assert_eq!(f.names().len(), 2);
        // Where nothing can be written nothing is left, and nobody is told that it is there.
        save_sound(&f.0.join("none").join("film.mp4"), &wav).expect_err("no folder");
    }

    #[test]
    fn a_film_that_is_open_in_a_player_stays() {
        let f = Folder::new("player");
        let to = f.write("film.mp4", b"old");
        // Others may read it, as most players allow, and nothing more.
        let player = OpenOptions::new().read(true).share_mode(1).open(&to);
        let player = player.expect("open");
        let saved = named(finished(&to), &to, IfThere::Replace);
        assert_eq!(saved.path, f.0.join("film 2.mp4"));
        assert_eq!(std::fs::read(&saved.path).expect("the film"), b"new");
        assert!(saved.why.is_some());
        drop(player);
        assert_eq!(std::fs::read(&to).expect("the old one"), b"old");
        // When it is closed again, it can be replaced.
        let saved = named(finished(&to), &to, IfThere::Replace);
        assert_eq!((saved.path, saved.why), (to.clone(), None));
        assert_eq!(std::fs::read(&to).expect("the new one"), b"new");
    }

    /// Even if it cannot have any name at all.
    #[test]
    fn a_finished_film_is_never_removed() {
        let f = Folder::new("never");
        let part = finished(&f.0.join("film.mp4"));
        let saved = named(part, &f.0.join("gone").join("film.mp4"), IfThere::Refuse);
        assert_eq!(std::fs::read(&saved.path).expect("the film"), b"new");
        assert!(saved.why.expect("a word").contains("ends in .mp4"));
        drop(finished(&f.0.join("film.mp4")));
        assert_eq!(f.names().len(), 2);
    }

    #[test]
    fn only_our_own_old_files_are_offered() {
        let f = Folder::new("left");
        let ftyp = |more: &[u8]| [&16_u32.to_be_bytes()[..], b"ftypisom\0\0\0\0", more].concat();
        let whole = ftyp(&[
            0, 0, 0, 8, b'm', b'o', b'o', b'v', 0, 0, 0, 9, b'm', b'd', b'a', b't', 1,
        ]);
        let ours = [
            ("a.mp4.tmds-video-encoding1", vec![]),
            ("a.mp4.tmds-video-encoding2", ftyp(b"anything")),
            (
                "b.tmds-video-film12",
                ftyp(&[0, 0, 0, 99, b'm', b'd', b'a', b't']),
            ),
        ];
        for (name, bytes) in &ours {
            f.write(name, bytes);
        }
        f.write("done.mp4.tmds-video-film1", &whole);
        let others = [
            ("film.mp4", ftyp(b"")),
            ("film.mp4.part1", ftyp(b"")),
            ("film.mp4.encoding1", ftyp(b"")),
            ("notes.tmds-video-film", ftyp(b"")),
            ("notes.tmds-video-film1.txt", ftyp(b"")),
            ("notes.tmds-video-film123", ftyp(b"")),
            (
                "letter.tmds-video-film1",
                b"Dear friend, this is no film".to_vec(),
            ),
        ];
        for (name, bytes) in &others {
            f.write(name, bytes);
        }
        std::fs::create_dir(f.0.join("folder.tmds-video-film1")).expect("a folder");
        let used = f.write("used.tmds-video-encoding1", b"");
        let used = OpenOptions::new().write(true).open(used).expect("open");

        let found = leftovers(&f.0).expect("the folder");
        let name = |l: &Leftover| l.path.file_name().expect("a name").display().to_string();
        let (films, rest): (Vec<_>, Vec<_>) = found.into_iter().partition(|l| l.is_film);
        assert_eq!(
            films.iter().map(name).collect::<Vec<_>>(),
            ["done.mp4.tmds-video-film1"]
        );
        assert_eq!(
            rest.iter().map(name).collect::<Vec<_>>(),
            ours.clone().map(|o| o.0)
        );
        assert_eq!(rest[1].bytes, 24);

        assert!(films[0].remove().is_err(), "a whole film stays");
        // One has become something else since it was offered.
        f.write(ours[2].0, b"something of mine");
        assert!(rest[2].remove().is_err());
        rest[0].remove().expect("removed");
        rest[1].remove().expect("removed");
        drop(used);
        assert_eq!(f.names().len(), others.len() + 4);
    }

    #[test]
    fn paths_lose_their_long_form() {
        let is = |long: &str, short: &str| assert_eq!(plain(long.into()), PathBuf::from(short));
        is(r"\\?\C:\a b\film.mp4", r"C:\a b\film.mp4");
        is(r"\\?\UNC\server\share\film.mp4", r"\\server\share\film.mp4");
        for same in [r"C:\film.mp4", r"\\server\share\film.mp4", "film.mp4"] {
            is(same, same);
        }
    }

    #[test]
    fn windows_says_how_much_is_free() {
        let free = free_room(&std::env::temp_dir()).expect("a number");
        assert!(free > 1000);
        assert_eq!(free_room(Path::new("Q:\\not\\there")), None);
    }
}
