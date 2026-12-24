//! The library on the desktop: a folder of our own (`docs/studio/library.md` 7.3).
//!
//! ```text
//! tmds-toolkit.txt    says whose folder this is. It is the first thing in it
//! library.json        the list (`index.rs`)
//! settings.json       whether games and saves are to be kept, once somebody has chosen. Stays when everything is forgotten
//! library.lock        empty; whoever changes something holds its lock
//! files/<sha1>        the bytes of an item. Never changed, only written anew or removed. Those of things in the recycle bin have another
//!                     name (`index::bin_name`), under which no older version takes them for a thing that it knows
//! ```
//!
//! **Interrupted at any point,** the next start finds the old state or the new one. Every file is filled under another name, flushed, and
//! then renamed. Keeping writes the bytes first and the list last. Deleting first writes into the list what is to be removed. Moving to the bin and
//! back gives the bytes their second name first, then writes the list, and takes the first name away at the end: at each moment they are there under
//! the name that the list has.
//!
//! **Only what is ours is ever removed.** First, everything happens in a folder with a name of our own, also inside one that somebody has
//! chosen ([`PLACE`]), and only if it is empty, has our mark, or has a list of ours. Then, in it: a file that the list names; one in
//! `files` that is named after its own contents (keeping it was interrupted); and our own half-written ones, whose names have a form of
//! their own. Nothing is removed because of where it is, and no folder that has something in it. **What was in the recycle bin and is on no list any
//! more** has been lost by an older version, and comes back into the bin.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::index::{
    Edit, Index, MAX_INDEX_LEN, NewItem, Setting, Settings, Unusable, bin_name, is_hash, keeps,
    settings, settings_with, settings_without_choices,
};
use super::rules;
use super::store::{Answer, Before, Found, Note, Store, Trouble, now};

/// Chooses another place, for tests and to carry the app around. The library is in a folder of its own there ([`OWN`]).
const PLACE: &str = "TMDS_LIBRARY_DIR";
const OWN: &str = "tmds-toolkit-library";
const MARK: &str = "tmds-toolkit.txt";
const LIST: &str = "library.json";
const SETTINGS: &str = "settings.json";
const LOCK: &str = "library.lock";
const FILES: &str = "files";
/// How long another window may hold the library.
const PATIENCE: Duration = Duration::from_secs(5);

/// How our mark begins. The rest is for people who come across it.
const MARK_BEGINS: &str = "The library of the TrackMania DS toolkit";
const MARK_SAYS: &str = "
The toolkit keeps copies of your game, your saves and your ghosts here, so that they are there the next time. Your own files are somewhere else.
To remove the copies, use the toolkit's page \"Library\" and its recycle bin, or delete this folder.
";

/// The folder for this user: in the one that `TMDS_LIBRARY_DIR` names, or else in the system's place for an app's data. `None` if
/// there is none.
pub fn place() -> Option<PathBuf> {
    match std::env::var_os(PLACE).filter(|v| !v.is_empty()) {
        Some(chosen) => chosen_place(Path::new(&chosen)),
        None => system_place(),
    }
}

/// A relative one counts from where the app was started, once and for all.
fn chosen_place(chosen: &Path) -> Option<PathBuf> {
    let dir = std::path::absolute(chosen).ok()?;
    Some(dir.join(OWN))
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
    /// And it is.
    #[cfg(test)]
    is_dead: bool,
    /// For tests: so many files still fit, until something has been removed.
    #[cfg(test)]
    room_for: Option<usize>,
    /// And what is said when there is none.
    #[cfg(test)]
    says: Trouble,
    /// For tests: a file system where a file has one name.
    #[cfg(test)]
    has_no_links: bool,
    /// For tests: one without locks.
    #[cfg(test)]
    has_no_locks: bool,
}

/// Whose folder it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Whose {
    /// There is none yet, or nothing is in it.
    Free,
    Ours,
    /// By its list, but the mark has gone.
    Unmarked,
}

/// The right to change something, until this is dropped.
struct Lock {
    _file: File,
    /// Some file systems have no locks. Then another window may be in the middle of something, and nothing that looks left over is
    /// removed.
    is_real: bool,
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

/// Puts `part` where `path` is. Windows refuses that while a program has the old file open, such as a virus scanner, which has often just begun
/// with a file that was written a moment ago: then a little later.
fn take_the_place(part: &Path, path: &Path) -> std::io::Result<()> {
    const PATIENCE: Duration = Duration::from_millis(500);
    let since = Instant::now();
    loop {
        let done = fs::rename(part, path);
        // 32: "being used by another process".
        let is_open = done.as_ref().is_err_and(|e| {
            e.kind() == ErrorKind::PermissionDenied || e.raw_os_error() == Some(32)
        });
        if !cfg!(windows) || !is_open || since.elapsed() > PATIENCE {
            return done;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn hash_of(bytes: &[u8]) -> String {
    sha1_smol::Sha1::from(bytes).digest().to_string()
}

/// For writing, and new files for this user only.
fn writing() -> OpenOptions {
    let mut options = File::options();
    options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// The names in a folder.
fn names_in(dir: &Path) -> Vec<String> {
    let all = fs::read_dir(dir).into_iter().flatten().flatten();
    all.filter_map(|e| e.file_name().into_string().ok())
        .collect()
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
            #[cfg(test)]
            is_dead: false,
            #[cfg(test)]
            room_for: None,
            #[cfg(test)]
            says: Trouble::Full,
            #[cfg(test)]
            has_no_links: false,
            #[cfg(test)]
            has_no_locks: false,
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
            let left = n.checked_sub(1);
            self.is_dead |= left.is_none();
            *n = left.ok_or(Trouble::Busy)?;
        }
        Ok(())
    }

    // --- whose it is ----------------------------------------------------------------------------------------

    /// Refused where somebody else's things are: another program may use a folder of this name, too.
    fn whose(&self) -> Answer<Whose> {
        // While two windows make the folder at the same time, the mark can be out of sight for a moment.
        for _ in 0..5 {
            match self.look() {
                Err(Trouble::Refused) => std::thread::sleep(Duration::from_millis(10)),
                whose => return whose,
            }
        }
        self.look()
    }

    fn look(&self) -> Answer<Whose> {
        let dir = match fs::read_dir(&self.root) {
            Ok(dir) => dir,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Whose::Free),
            Err(e) => return Err(trouble(&e)),
        };
        let mut begins = Vec::new();
        if let Ok(mark) = File::open(self.root.join(MARK)) {
            let _ = mark.take(MARK_BEGINS.len() as u64).read_to_end(&mut begins);
        }
        if begins == MARK_BEGINS.as_bytes() {
            return Ok(Whose::Ours);
        }
        if let Some(json) = self.json()?
            && matches!(Index::parse(&json), Ok(_) | Err(Unusable::Newer))
        {
            return Ok(Whose::Unmarked);
        }
        // Another window may be about to put our mark there, or was interrupted in it.
        let mut names = dir.flatten().map(|e| e.file_name());
        if names.all(|n| n.to_str().is_some_and(|n| is_part(n, |n| n == MARK))) {
            Ok(Whose::Free)
        } else {
            Err(Trouble::Refused)
        }
    }

    fn make_folder(path: &Path) -> Answer<()> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        // For this user only.
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(path).map_err(|e| trouble(&e))
    }

    /// The folder with our mark, and the lock.
    fn begin(&mut self) -> Answer<Lock> {
        if self.whose()? != Whose::Ours {
            Self::make_folder(&self.root)?;
            let text = format!("{MARK_BEGINS}\n{MARK_SAYS}");
            let put = self.put(&self.root.join(MARK), text.as_bytes());
            // Two windows at once: one of them is enough.
            if self.whose()? != Whose::Ours {
                put?;
            }
        }
        let lock = self.lock()?;
        self.step()?;
        Ok(lock)
    }

    fn lock(&self) -> Answer<Lock> {
        let options = writing()
            .read(true)
            .create(true)
            .truncate(false)
            .open(self.root.join(LOCK));
        let file = options.map_err(|e| trouble(&e))?;
        let start = Instant::now();
        let is_real = loop {
            match file.try_lock() {
                Ok(()) => break true,
                Err(fs::TryLockError::WouldBlock) if start.elapsed() < PATIENCE => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(fs::TryLockError::WouldBlock) => return Err(Trouble::Busy),
                Err(fs::TryLockError::Error(_)) => break false,
            }
        };
        #[cfg(test)]
        let is_real = is_real && !self.has_no_locks;
        Ok(Lock {
            _file: file,
            is_real,
        })
    }

    // --- reading --------------------------------------------------------------------------------------------

    /// What is in the list's file.
    fn json(&self) -> Answer<Option<Vec<u8>>> {
        self.text(LIST)
    }

    fn text(&self, name: &str) -> Answer<Option<Vec<u8>>> {
        let file = match File::open(self.root.join(name)) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(trouble(&e)),
        };
        let mut json = Vec::new();
        let read = file.take(MAX_INDEX_LEN + 1).read_to_end(&mut json);
        read.map_err(|e| trouble(&e))?;
        Ok(Some(json))
    }

    fn keeps(&self) -> bool {
        // One that is there and cannot be read is no reason to keep something that is perhaps not to be kept.
        self.text(SETTINGS).is_ok_and(|s| keeps(s.as_deref()))
    }

    fn settings(&self) -> Settings {
        let json = self.text(SETTINGS).ok().flatten();
        settings(json.as_deref())
    }

    /// The list as it is now, or one made of the files if it is damaged or missing. Only for a folder that is ours ([`Whose`]).
    fn read_list(&self) -> Answer<Found> {
        // Without a list, keeping the first thing was interrupted: its bytes are there.
        let parsed = self.json()?.map(|json| Index::parse(&json));
        match parsed {
            Some(Err(Unusable::Newer)) => Err(Trouble::Newer),
            Some(Ok(index)) => Ok(Found {
                index,
                before: Before::There,
                remade: false,
                keep: self.keeps(),
                settings: self.settings(),
            }),
            None | Some(Err(Unusable::Damaged)) => Ok(Found {
                index: self.list_of_files()?,
                before: Before::There,
                remade: parsed.is_some(),
                keep: self.keeps(),
                settings: self.settings(),
            }),
        }
    }

    /// Made of every file that is whole, that is, named after its contents. If one cannot be read just now, there is no list: without it, it
    /// would be tidied away as something that nobody knows. Those of the recycle bin are told by their names.
    fn list_of_files(&self) -> Answer<Index> {
        let files = self.root.join(FILES);
        let mut names = names_in(&files);
        names.retain(|n| is_hash(n) && !files.join(n).is_dir());
        names.sort();
        let (mut kept, mut binned) = (Vec::new(), Vec::new());
        for name in &names {
            match self.whole(name) {
                Ok((bytes, own)) => {
                    let new = rules::recognise(&own, &bytes);
                    let is_in_bin = own != *name;
                    if is_in_bin { &mut binned } else { &mut kept }.push(new);
                }
                // Not what it was: of no use to anybody.
                Err(Trouble::Damaged) => {}
                Err(_) => return Err(Trouble::Busy),
            }
        }
        let mut index = Index::of(kept, now());
        // Without room for them they stay where they are.
        index.found(&binned, now());
        Ok(index)
    }

    fn bytes(&self, hash: &str) -> Answer<Vec<u8>> {
        self.whole(hash).map(|(bytes, _)| bytes)
    }

    /// The bytes that are stored under this name, if it is theirs, in the library or in the recycle bin; and their own SHA-1.
    fn whole(&self, hash: &str) -> Answer<(Vec<u8>, String)> {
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
        // A disk that fails in the middle of it says nothing about the file: it may be read the next time.
        let read = file.take(max + 1).read_to_end(&mut bytes);
        read.map_err(|e| trouble(&e))?;
        let own = hash_of(&bytes);
        if own != hash && bin_name(&own) != hash {
            return Err(Trouble::Damaged);
        }
        Ok((bytes, own))
    }

    // --- writing --------------------------------------------------------------------------------------------

    /// Puts a whole file in its place, or leaves what was there.
    fn put(&mut self, path: &Path, bytes: &[u8]) -> Answer<()> {
        let name = path.file_name().and_then(|n| n.to_str());
        // No other window's: by the process, the time, and a number for several in one process.
        static PARTS: AtomicU64 = AtomicU64::new(0);
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let part = format!(
            ".{}.{}-{}-{}.part",
            name.unwrap_or("x"),
            std::process::id(),
            since.map_or(0, |d| d.as_nanos()),
            PARTS.fetch_add(1, Ordering::Relaxed)
        );
        let part = path.with_file_name(part);
        self.step()?;
        #[cfg(test)]
        if let Some(n) = &mut self.room_for {
            *n = n.checked_sub(1).ok_or(self.says)?;
        }
        // Never one that is there already.
        let mut file = writing()
            .create_new(true)
            .open(&part)
            .map_err(|e| trouble(&e))?;
        let (first, rest) = bytes.split_at(bytes.len() / 2);
        let filled = file.write_all(first);
        self.step()?;
        let filled = filled
            .and_then(|()| file.write_all(rest))
            .and_then(|()| file.sync_all());
        drop(file);
        self.step()?;
        if let Err(e) = filled.and_then(|()| take_the_place(&part, path)) {
            let _ = fs::remove_file(&part);
            return Err(trouble(&e));
        }
        Self::flush_names(path);
        self.step()
    }

    /// So that a new name is on the disk, too, where the system lets us ask for that.
    #[cfg_attr(not(unix), expect(unused_variables))]
    fn flush_names(path: &Path) {
        #[cfg(unix)]
        if let Some(dir) = path.parent().and_then(|d| File::open(d).ok()) {
            let _ = dir.sync_all();
        }
    }

    /// Gives stored bytes a second name, beside the one they have. Only when the bytes can really be read under it is the other one to be given up.
    fn second_name(&mut self, from: &str, to: &str) -> Answer<()> {
        let (old, new) = (self.file(from)?, self.file(to)?);
        self.step()?;
        match self.bytes(to) {
            Ok(_) => return Ok(()),
            // Nothing is there, or nothing of use.
            Err(Trouble::Damaged) => drop(fs::remove_file(&new)),
            Err(e) => return Err(e),
        }
        #[cfg(test)]
        let can = !self.has_no_links;
        #[cfg(not(test))]
        let can = true;
        // A link takes no room. Where there are none, a copy.
        if !can || fs::hard_link(&old, &new).is_err() {
            let bytes = self.bytes(from)?;
            self.put(&new, &bytes)?;
        }
        Self::flush_names(&new);
        self.step()?;
        if let Err(e) = self.bytes(to) {
            let _ = fs::remove_file(&new);
            return Err(e);
        }
        Ok(())
    }

    /// What a change needs before it is on the list, and then the list. As [`Folder::put_list_and_remove`].
    fn bring(
        &mut self,
        new: Option<(&str, &[u8])>,
        second: &[(String, String)],
        index: &mut Index,
    ) -> Answer<bool> {
        if let Some((file, bytes)) = new {
            Self::make_folder(&self.root.join(FILES))?;
            self.put(&self.file(file)?, bytes)?;
        }
        for (from, to) in second {
            self.second_name(from, to)?;
        }
        // Then nothing goes before the list knows where it is.
        self.put_list_and_remove(index, new.is_some() || !second.is_empty())
    }

    /// Whether this very list is stored.
    fn has_stored(&self, index: &Index) -> Answer<bool> {
        let there = self.json()?.map(|json| Index::parse(&json));
        Ok(matches!(there, Some(Ok(i)) if i.generation == index.generation))
    }

    /// Nothing has come of a change: the names that it has given go again, if the list, which is as it was, does not have them. One that stayed would come
    /// back as something that was lost, once its thing is deleted. Without a real lock another window may have written since that it has one of them: then
    /// they stay, and a start with a lock sees to them.
    fn take_back(&mut self, names: impl Iterator<Item = String>, list: &Index, lock: &Lock) {
        if !lock.is_real {
            return;
        }
        for name in names.filter(|n| list.with_file(n).is_none()) {
            if let Ok(file) = self.file(&name) {
                let _ = fs::remove_file(file);
            }
        }
    }

    /// Writes the list, then removes what it says is to go. Whether all of it is gone; what is not stays in the list, for the next
    /// time. `brings`: the change has stored new bytes. Then nothing goes before the list knows them.
    ///
    /// # Errors
    /// The list could not be written: nothing has happened. Whatever goes wrong after that is only not tidied up yet.
    fn put_list_and_remove(&mut self, index: &mut Index, brings: bool) -> Answer<bool> {
        match self.put(&self.list(), &index.to_json()) {
            // What is to go makes the room to say so.
            Err(Trouble::Full) if !index.gone.is_empty() && !brings => {
                let before = index.gone.len();
                self.remove_gone(index)?;
                if index.gone.len() == before {
                    return Err(Trouble::Full);
                }
                self.put(&self.list(), &index.to_json())?;
                return Ok(index.gone.is_empty());
            }
            put => put?,
        }
        if !index.gone.is_empty() && self.remove_gone(index).is_ok() {
            // Its hash goes as well: by it, one could tell which file it was. If not now, the next time.
            let _ = self.put(&self.list(), &index.to_json());
        }
        Ok(index.gone.is_empty())
    }

    fn remove_gone(&mut self, index: &mut Index) -> Answer<()> {
        for hash in std::mem::take(&mut index.gone) {
            // Whoever has written that: nothing goes that something on the list has.
            if index.with_file(&hash).is_some() {
                continue;
            }
            let Ok(file) = self.file(&hash) else {
                continue;
            };
            match fs::remove_file(file) {
                Err(e) if e.kind() != ErrorKind::NotFound => index.gone.push(hash),
                #[cfg(test)]
                Ok(()) if self.says == Trouble::Full => self.room_for = None,
                _ => {}
            }
            self.step()?;
        }
        Ok(())
    }

    /// Removes what an interrupted call has left. Needs a real lock: nobody is in the middle of something then. What it has found besides: things that
    /// were in the recycle bin, and that an older version has lost.
    fn tidy(&self, index: &Index, lock: &Lock) -> Vec<NewItem> {
        let mut found = Vec::new();
        if !lock.is_real {
            return found;
        }
        for name in names_in(&self.root) {
            if is_part(&name, |n| [LIST, MARK, SETTINGS].contains(&n)) {
                let _ = fs::remove_file(self.root.join(name));
            }
        }
        let files = self.root.join(FILES);
        for name in names_in(&files) {
            let listed = index.with_file(&name).is_some() || index.gone.contains(&name);
            let unknown = is_hash(&name) && !listed;
            // Ours if it is named after its contents. That is read only here, where there is one too many.
            let whole = unknown.then(|| self.whole(&name).ok()).flatten();
            if let Some((bytes, own)) = &whole
                && *own != name
                && index.with_file(own).is_none()
            {
                found.push(rules::recognise(own, bytes));
            } else if is_part(&name, is_hash) || whole.is_some() {
                let _ = fs::remove_file(files.join(name));
            }
        }
        found
    }
}

/// The note that something is being opened as it was another time ([`Note`]): an empty file beside the list. Its lock says whether whoever has
/// written it is still there.
pub struct Opening {
    folder: Folder,
    held: Option<File>,
}

const OPENING: &str = "opening";

impl Opening {
    pub fn new(root: PathBuf) -> Self {
        let folder = Folder::new(root);
        Self { folder, held: None }
    }

    fn file(&self) -> PathBuf {
        self.folder.root.join(OPENING)
    }
}

impl Note for Opening {
    fn was_left(&mut self) -> bool {
        if self.held.is_some() || !matches!(self.folder.whose(), Ok(Whose::Ours)) {
            return false;
        }
        let there = File::options().write(true).open(self.file());
        let is_left = there.is_ok_and(|f| f.try_lock().is_ok());
        if is_left {
            let _ = fs::remove_file(self.file());
        }
        is_left
    }

    fn begin(&mut self) {
        if self.held.is_some() || !matches!(self.folder.whose(), Ok(Whose::Ours)) {
            return;
        }
        let file = writing().create(true).truncate(false).open(self.file());
        // Another window's is not ours.
        self.held = file.ok().filter(|f| f.try_lock().is_ok());
    }

    fn end(&mut self) {
        if self.held.take().is_some() {
            let _ = fs::remove_file(self.file());
        }
    }

    fn failed(&mut self) {
        self.held = None;
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        // The window is closed. A crash comes by here, too.
        if !std::thread::panicking() {
            self.end();
        }
    }
}

/// How large the window was, and whether it filled the screen: that is wanted before there is an app to ask. Reads one small file, if the folder
/// is ours.
pub fn window() -> ([f32; 2], bool) {
    let folder = place().map(Folder::new);
    let ours = folder.filter(|f| matches!(f.whose(), Ok(Whose::Ours)) && f.keeps());
    ours.map_or((USUAL, false), |f| window_in(&f.settings()))
}

const USUAL: [f32; 2] = [1280.0, 800.0];

pub fn window_in(settings: &Settings) -> ([f32; 2], bool) {
    let window = settings.get("window");
    let get = |name: &str| window.and_then(|w| w.get(name));
    let side = |i: usize, least: f64| {
        let v = get("size")?.get(i)?.as_f64()?;
        (least..=16_000.0).contains(&v).then_some(v as f32)
    };
    let size = side(0, 320.0).zip(side(1, 240.0)).map(<[f32; 2]>::from);
    (
        size.unwrap_or(USUAL),
        get("maximized").and_then(serde_json::Value::as_bool) == Some(true),
    )
}

impl Store for Folder {
    fn load(&mut self) -> Answer<Found> {
        // Looking leaves no trace.
        if self.whose()? == Whose::Free {
            return Ok(Found {
                index: Index::default(),
                before: Before::None,
                remade: false,
                keep: true,
                settings: Settings::new(),
            });
        }
        // Nor where a newer version is at home.
        if let Err(Trouble::Newer) = self.read_list() {
            return Err(Trouble::Newer);
        }
        let lock = match self.begin() {
            Ok(lock) => lock,
            Err(Trouble::Busy) => return Err(Trouble::Busy),
            // It may still be read.
            Err(_) => return self.read_list(),
        };
        let mut found = self.read_list()?;
        let new = found.remade || (!found.index.items.is_empty() && !self.list().exists());
        if new || !found.index.gone.is_empty() {
            // On a full disk it is done the next time.
            match self.put_list_and_remove(&mut found.index, false) {
                Err(Trouble::Full) => {}
                done => drop(done?),
            }
        }
        let lost = self.tidy(&found.index, &lock);
        if !lost.is_empty() && found.index.found(&lost, now()) {
            // If that cannot be written now, they are found again the next time.
            let _ = self.put(&self.list(), &found.index.to_json());
        }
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

    fn change(&mut self, edit: &Edit, bytes: &[u8]) -> Answer<Index> {
        let new = edit.new_item();
        // What is kept under a wrong hash could never be read again.
        if new.is_some_and(|n| hash_of(bytes) != n.file || bytes.len() as u64 != n.len) {
            return Err(Trouble::Damaged);
        }
        // Nothing is made for a change to something that is not there, nor where a newer version is at home.
        if self.whose()? == Whose::Free {
            if new.is_none() {
                let mut nothing = Index::default();
                nothing.apply(edit, now())?;
                return Ok(nothing);
            }
        } else {
            self.read_list()?;
        }
        let lock = self.begin()?;
        let before = self.read_list()?.index;
        let mut index = before.clone();
        let mut damaged = index.renamed_by(edit);
        damaged.retain(|name| self.bytes(name) == Err(Trouble::Damaged));
        let second = index.make_with(edit, now(), &damaged)?;
        let put = self.bring(new.map(|n| (n.file.as_str(), bytes)), &second, &mut index);
        let all_gone = match put {
            Ok(all_gone) => all_gone,
            Err(why) => {
                // Whoever is gone does nothing any more.
                self.step()?;
                if self.has_stored(&index)? {
                    // Some network folders say no and do it.
                    index.gone.is_empty()
                } else {
                    let names = new.map(|n| n.file.clone());
                    let names = names.into_iter().chain(second.into_iter().map(|s| s.1));
                    self.take_back(names, &before, &lock);
                    return Err(why);
                }
            }
        };
        // An old version or name that is still there is said on the page; that something is deleted must be true.
        if !all_gone && edit.deletes() {
            return Err(Trouble::Left);
        }
        Ok(index)
    }

    fn choose(&mut self, choice: &Setting) -> Answer<()> {
        if self.whose()? == Whose::Free {
            if choice.is_usual() {
                // As it is without a choice: nothing has to be made for that.
                return Ok(());
            }
        } else {
            self.read_list()?;
        }
        let _lock = self.begin()?;
        let old = self.text(SETTINGS)?;
        self.put(
            &self.root.join(SETTINGS),
            &settings_with(old.as_deref(), choice),
        )
    }

    fn clear(&mut self) -> Answer<()> {
        if self.whose()? == Whose::Free {
            return Ok(());
        }
        self.read_list()?;
        let lock = self.begin()?;
        let mut index = self.read_list()?.index;
        let old = self.text(SETTINGS)?;
        let settings = self.root.join(SETTINGS);
        match settings_without_choices(old.as_deref()) {
            Some(left) if Some(&left) != old.as_ref() => self.put(&settings, &left)?,
            Some(_) => {}
            None => match fs::remove_file(settings) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(trouble(&e)),
                _ => {}
            },
        }
        index.forget_all(now());
        self.put_list_and_remove(&mut index, false)?;
        self.tidy(&index, &lock);
        // And whatever else has a name of ours: what was in the recycle bin and is on no list, and what is damaged. Everything goes. Without a real lock
        // another window may just be bringing something.
        let files = self.root.join(FILES);
        let mut left = names_in(&files);
        left.retain(|n| lock.is_real && is_hash(n) && !index.gone.contains(n));
        let listed = index.gone.len();
        for name in left {
            let done = fs::remove_file(files.join(&name));
            if done.is_err_and(|e| e.kind() != ErrorKind::NotFound) {
                index.gone.push(name);
            }
        }
        if index.gone.len() > listed {
            // Nobody would know a damaged one again by what is in it. If that cannot be written, what is said is still true: a copy is there.
            let _ = self.put(&self.list(), &index.to_json());
        }
        if !index.gone.is_empty() {
            // The list stays, and with it they are removed the next time.
            return Err(Trouble::Left);
        }
        self.step()?;
        match fs::remove_file(self.list()) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(trouble(&e)),
            _ => {}
        }
        // Only if nothing is in it. The lock stays, as another window may be waiting for it; and the mark, which says whose it is.
        let _ = fs::remove_dir(self.root.join(FILES));
        Ok(())
    }
}

#[cfg(test)]
#[path = "folder_tests.rs"]
mod tests;

/// The recycle bin.
#[cfg(test)]
#[path = "bin_folder_tests.rs"]
mod bin_tests;

#[cfg(test)]
#[path = "track_folder_tests.rs"]
mod track_folder_tests;
