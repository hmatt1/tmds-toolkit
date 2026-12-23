//! The library on the desktop: a folder of our own (`docs/studio/library.md` §7.3).
//!
//! ```text
//! library.json        the list (`index.rs`)
//! library.lock        empty; whoever changes something holds its lock
//! files/<sha1>        the bytes of an item. Never changed, only written anew or removed
//! ```
//!
//! **Interrupted at any point,** the next start finds the old state or the new one. Every file is filled under another name, flushed, and
//! then renamed. Keeping writes the bytes first and the list last. Forgetting first writes into the list what is to be removed.
//!
//! **Only what is ours is ever removed.** That is: a file that the list names; one in `files` that is named after its own contents, which
//! nobody else does here (keeping it was interrupted); and our own half-written ones, whose names have a form of their own. Nothing is
//! removed because of where it is, and no folder that has something in it.

use std::fs::{self, File};
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::index::{FORMAT, Index, MAX_INDEX_LEN, NewItem, Unusable, is_hash};
use super::rules;
use super::store::{Answer, Found, Store, Trouble, now};

/// Chooses another folder, for tests and to carry the app around.
const PLACE: &str = "TMDS_LIBRARY_DIR";
const LIST: &str = "library.json";
const LOCK: &str = "library.lock";
const FILES: &str = "files";
/// How long another window may hold the library.
const PATIENCE: Duration = Duration::from_secs(5);

/// The folder for this user: what `TMDS_LIBRARY_DIR` says, or else the system's place for an app's data. `None` if there is none.
pub fn place() -> Option<PathBuf> {
    match std::env::var_os(PLACE).filter(|v| !v.is_empty()) {
        Some(own) => Some(own.into()),
        None => system_place(),
    }
}

fn system_place() -> Option<PathBuf> {
    let var = |name| {
        let value = std::env::var_os(name).map(PathBuf::from);
        value.filter(|p| p.is_absolute())
    };
    // Not `Roaming`: 32 MB should not travel with a company's profile.
    #[cfg(windows)]
    let base = var("LOCALAPPDATA");
    #[cfg(target_os = "macos")]
    let base = var("HOME").map(|h| h.join("Library").join("Application Support"));
    #[cfg(not(any(windows, target_os = "macos")))]
    let base = var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local").join("share")));
    base.map(|b| b.join("tmds-toolkit").join("library"))
}

pub struct Folder {
    root: PathBuf,
    /// For tests: after so many steps the program is gone.
    #[cfg(test)]
    dies_after: Option<usize>,
}

/// What the system says, as far as it matters. Its own words are not kept.
fn trouble(e: &std::io::Error) -> Trouble {
    match e.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded | ErrorKind::FileTooLarge => {
            Trouble::Full
        }
        _ => Trouble::Refused,
    }
}

/// Whether a name has the form of our half-written files: `.<name>.<digits and dashes>.part`.
fn is_part(name: &str, of: impl Fn(&str) -> bool) -> bool {
    let inner = name.strip_prefix('.').and_then(|n| n.strip_suffix(".part"));
    inner
        .and_then(|n| n.rsplit_once('.'))
        .is_some_and(|(whole, unique)| {
            of(whole)
                && !unique.is_empty()
                && unique.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        })
}

fn hash_of(bytes: &[u8]) -> String {
    sha1_smol::Sha1::from(bytes).digest().to_string()
}

impl Folder {
    /// Nothing is made there before there is something to keep.
    pub fn new(root: PathBuf) -> Self {
        // A test that forgets to choose a folder must not reach the one of whoever runs it.
        #[cfg(test)]
        assert!(
            system_place().is_none_or(|p| !root.starts_with(&p) && !p.starts_with(&root)),
            "a test uses the real library"
        );
        Self {
            root,
            #[cfg(test)]
            dies_after: None,
        }
    }

    fn list(&self) -> PathBuf {
        self.root.join(LIST)
    }

    /// Where an item's bytes are. Only for a hash: nothing else may become a path.
    fn file(&self, hash: &str) -> Answer<PathBuf> {
        if is_hash(hash) {
            Ok(self.root.join(FILES).join(hash))
        } else {
            Err(Trouble::Damaged)
        }
    }

    /// Between two of these something is complete in the folder.
    #[cfg_attr(not(test), expect(clippy::unused_self, clippy::unnecessary_wraps))]
    fn step(&mut self) -> Answer<()> {
        #[cfg(test)]
        if let Some(n) = &mut self.dies_after {
            *n = n.checked_sub(1).ok_or(Trouble::Busy)?;
        }
        Ok(())
    }

    /// The right to change something, until the file is dropped.
    fn lock(&self) -> Answer<File> {
        let mut options = File::options();
        options.read(true).write(true).create(true).truncate(false);
        let file = options
            .open(self.root.join(LOCK))
            .map_err(|e| trouble(&e))?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(fs::TryLockError::WouldBlock) if start.elapsed() < PATIENCE => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(fs::TryLockError::WouldBlock) => return Err(Trouble::Busy),
                // A file system without locks: then one window has to do.
                Err(fs::TryLockError::Error(_)) => return Ok(file),
            }
        }
    }

    /// The list as it is now, or one made of the files if it is damaged or missing.
    fn read_list(&self) -> Answer<Found> {
        let found = |index| Found {
            index,
            remade: false,
        };
        let json = match File::open(self.list()) {
            Ok(file) => {
                let mut json = Vec::new();
                let read = file.take(MAX_INDEX_LEN + 1).read_to_end(&mut json);
                read.map_err(|e| trouble(&e))?;
                Some(json)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(trouble(&e)),
        };
        // Interrupted when the first thing was kept: its bytes are there.
        let Some(json) = json else {
            return Ok(found(self.list_of_files()));
        };
        match Index::parse(&json) {
            Ok(index) => Ok(found(index)),
            Err(Unusable::Newer) => Err(Trouble::Newer),
            Err(Unusable::Damaged) if !self.is_ours(&json) => Err(Trouble::Refused),
            Err(Unusable::Damaged) => Ok(Found {
                index: self.list_of_files(),
                remade: true,
            }),
        }
    }

    /// Whether a list that cannot be read is ours. Another program may have a file of this name in a folder that somebody has chosen;
    /// it is not made again, but left alone.
    fn is_ours(&self, json: &[u8]) -> bool {
        // What a computer that loses its power leaves of a file.
        let blank = json.iter().all(|b| *b == 0);
        let named = json.windows(FORMAT.len()).any(|w| w == FORMAT.as_bytes());
        blank || named || !self.whole_files().is_empty()
    }

    /// Every file that is whole, that is, named after its contents.
    fn whole_files(&self) -> Vec<(String, Vec<u8>)> {
        let Ok(dir) = fs::read_dir(self.root.join(FILES)) else {
            return Vec::new();
        };
        let names = dir
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok());
        let mut names: Vec<String> = names.filter(|n| is_hash(n)).collect();
        names.sort();
        let whole = names.into_iter().filter_map(|n| {
            let bytes = self.bytes(&n).ok()?;
            Some((n, bytes))
        });
        whole.collect()
    }

    fn list_of_files(&self) -> Index {
        let mut index = Index::default();
        for (hash, bytes) in self.whole_files() {
            index.keep(&rules::recognise(&hash, &bytes), now());
        }
        index
    }

    fn bytes(&self, hash: &str) -> Answer<Vec<u8>> {
        let file = File::open(self.file(hash)?).map_err(|e| match e.kind() {
            ErrorKind::NotFound => Trouble::Damaged,
            _ => trouble(&e),
        })?;
        let max = crate::loader::MAX_FILE_LEN;
        let len = file.metadata().map_or(0, |m| m.len());
        if len > max {
            return Err(Trouble::Damaged);
        }
        let mut bytes = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
        // A disk that fails in the middle of it has damaged the file, as far as anybody can tell.
        let read = file.take(max + 1).read_to_end(&mut bytes);
        if read.is_err() || hash_of(&bytes) != hash {
            return Err(Trouble::Damaged);
        }
        Ok(bytes)
    }

    /// Puts a whole file in its place, or leaves what was there.
    fn put(&mut self, path: &Path, bytes: &[u8]) -> Answer<()> {
        let name = path.file_name().and_then(|n| n.to_str());
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let unique = since.map_or(0, |d| d.as_nanos());
        let part = format!(
            ".{}.{}-{unique}.part",
            name.unwrap_or("x"),
            std::process::id()
        );
        let part = path.with_file_name(part);
        self.step()?;
        // Never one that is there already.
        let mut file = File::create_new(&part).map_err(|e| trouble(&e))?;
        let (first, rest) = bytes.split_at(bytes.len() / 2);
        let filled = file.write_all(first);
        self.step()?;
        let filled = filled
            .and_then(|()| file.write_all(rest))
            .and_then(|()| file.sync_all());
        drop(file);
        self.step()?;
        if let Err(e) = filled.and_then(|()| fs::rename(&part, path)) {
            let _ = fs::remove_file(&part);
            return Err(trouble(&e));
        }
        // So that the new name is on the disk, too, where the system lets us ask for that.
        #[cfg(unix)]
        if let Some(dir) = path.parent().and_then(|d| File::open(d).ok()) {
            let _ = dir.sync_all();
        }
        self.step()
    }

    fn make_folders(&self) -> Answer<()> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        // For this user only.
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        let made = builder.create(self.root.join(FILES));
        made.map_err(|e| trouble(&e))
    }

    /// Removes what the list says is to go. Whether all of it is gone; what is not stays in the list, for the next time.
    fn remove_gone(&mut self, index: &mut Index) -> Answer<bool> {
        for hash in std::mem::take(&mut index.gone) {
            match fs::remove_file(self.file(&hash)?) {
                Err(e) if e.kind() != ErrorKind::NotFound => index.gone.push(hash),
                _ => {}
            }
            self.step()?;
        }
        Ok(index.gone.is_empty())
    }

    /// Removes what an interrupted call has left. Needs the lock: nobody is in the middle of something then.
    fn tidy(&self, index: &Index) {
        let names = |dir: &Path| -> Vec<String> {
            let all = fs::read_dir(dir).into_iter().flatten().flatten();
            all.filter_map(|e| e.file_name().into_string().ok())
                .collect()
        };
        for name in names(&self.root) {
            if is_part(&name, |n| n == LIST) {
                let _ = fs::remove_file(self.root.join(name));
            }
        }
        let files = self.root.join(FILES);
        for name in names(&files) {
            let unknown = is_hash(&name) && !index.items.iter().any(|i| i.file == name);
            // Ours if it is named after its contents. That is read only here, where there is one too many.
            if is_part(&name, is_hash) || unknown && self.bytes(&name).is_ok() {
                let _ = fs::remove_file(files.join(name));
            }
        }
    }
}

impl Store for Folder {
    fn load(&mut self) -> Answer<Found> {
        match fs::metadata(&self.root) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(Trouble::Refused),
            // Nothing has been kept yet.
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Ok(Found {
                    index: Index::default(),
                    remade: false,
                });
            }
            Err(e) => return Err(trouble(&e)),
        }
        // Somebody else's folder gets no lock of ours.
        if !self.list().exists() && !self.root.join(FILES).exists() {
            return Ok(Found {
                index: Index::default(),
                remade: false,
            });
        }
        self.read_list()?;
        let lock = match self.lock() {
            Ok(lock) => lock,
            Err(Trouble::Busy) => return Err(Trouble::Busy),
            // It may still be read.
            Err(_) => return self.read_list(),
        };
        let mut found = self.read_list()?;
        let new = found.remade || (!found.index.items.is_empty() && !self.list().exists());
        if new || !found.index.gone.is_empty() {
            self.remove_gone(&mut found.index)?;
            // On a full disk it is done the next time.
            let _ = self.put(&self.list(), &found.index.to_json());
        }
        self.tidy(&found.index);
        drop(lock);
        Ok(found)
    }

    fn read(&mut self, file: &str, len: u64) -> Answer<Vec<u8>> {
        let bytes = self.bytes(file)?;
        if bytes.len() as u64 == len {
            Ok(bytes)
        } else {
            Err(Trouble::Damaged)
        }
    }

    fn keep(&mut self, new: &NewItem, bytes: &[u8]) -> Answer<Index> {
        // What is kept under a wrong hash could never be read again.
        if hash_of(bytes) != new.file || bytes.len() as u64 != new.len {
            return Err(Trouble::Damaged);
        }
        // Not a folder in a place that is somebody else's.
        self.read_list()?;
        self.make_folders()?;
        let _lock = self.lock()?;
        let mut index = self.read_list()?.index;
        self.put(&self.file(&new.file)?, bytes)?;
        index.keep(new, now());
        self.put(&self.list(), &index.to_json())?;
        Ok(index)
    }

    fn forget(&mut self, id: &str, file: &str) -> Answer<Index> {
        let _lock = self.lock()?;
        let mut index = self.read_list()?.index;
        if index.forget(id, file, now()) {
            self.put(&self.list(), &index.to_json())?;
            self.remove_gone(&mut index)?;
            // Its hash goes as well: by it, one could tell which file it was.
            self.put(&self.list(), &index.to_json())?;
        }
        Ok(index)
    }

    fn clear(&mut self) -> Answer<()> {
        if self.load()?.index.items.is_empty() && !self.list().exists() {
            return Ok(());
        }
        let _lock = self.lock()?;
        let mut index = self.read_list()?.index;
        for i in index.items.clone() {
            index.forget(&i.id, &i.file, now());
        }
        self.put(&self.list(), &index.to_json())?;
        let all = self.remove_gone(&mut index)?;
        self.tidy(&index);
        if !all {
            // Still open in another program: the list stays, and with it they are removed the next time.
            return Err(Trouble::Busy);
        }
        self.step()?;
        fs::remove_file(self.list()).map_err(|e| trouble(&e))?;
        // Only if nothing is in it. The lock stays: another window may be waiting for it.
        let _ = fs::remove_dir(self.root.join(FILES));
        Ok(())
    }
}

#[cfg(test)]
#[path = "folder_tests.rs"]
mod tests;
