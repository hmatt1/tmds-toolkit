//! Where the library keeps things: the calls that every store answers, one after the other and off the UI's way, and the stores for
//! tests. `folder.rs` is the desktop's, `web.rs` the web's.

#[cfg(not(target_arch = "wasm32"))]
use super::index::{Edit, Setting};
use super::index::{Index, Settings};
#[cfg(all(test, not(target_arch = "wasm32")))]
use super::index::{bin_name, keeps, settings, settings_with, settings_without_choices};

/// Why something did not work. No text in it: what is said is in `flow.rs`, and nothing of the system's own words, which could name a
/// folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// There is no place, or we may not use it.
    Refused,
    /// No room.
    Full,
    /// The list is as long as it may be ([`super::index`]). Nothing has happened.
    TooMany,
    /// It is a block, and either too large or too much with all the others ([`super::index::MAX_BLOCKS`]). Nothing has happened.
    NoRoomForBlocks,
    /// The same of a pack with the tries of a training ([`super::index::MAX_PACKS`]).
    NoRoomForPacks,
    /// The stored file is not what it was, or is not there. Only what has been read whole is called so.
    Damaged,
    /// What was meant is not there any more as it was: another window has changed it. Nothing has happened.
    Changed,
    /// It is off the list, but its bytes could not be removed yet: another program uses them. The next [`Store::load`] tries again. A
    /// browser removes both or nothing.
    Left,
    /// The library was written by a newer version, and is left alone.
    Newer,
    /// It cannot be read or changed just now: another window holds it and does not let go, the browser does not answer, or a file cannot be read of which a damaged list would be
    /// made again.
    Busy,
}

/// Whether there has been a library before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Before {
    /// Not in this storage, as far as anyone can tell.
    None,
    /// There is nothing now, though something was kept here once and nobody has forgotten it. Only a browser can lose it.
    Lost,
    There,
}

/// The library as it was found.
#[derive(Clone)]
pub struct Found {
    pub index: Index,
    pub before: Before,
    /// The list was damaged and has been made again from the files.
    pub remade: bool,
    /// Whether games and saves are to be kept: the box on the start page.
    pub keep: bool,
    /// With what somebody has chosen for themselves.
    pub settings: Settings,
}

pub type Answer<T> = Result<T, Trouble>;

/// What can be asked of a store. Each call is complete in itself: whatever stops it halfway, the next [`Store::load`] finds either
/// what was there before or what was wanted.
#[cfg(not(target_arch = "wasm32"))]
pub trait Store: Send {
    /// The list. Removes what an interrupted call may have left of our own.
    fn load(&mut self) -> Answer<Found>;
    /// The bytes of an item, checked against its hash.
    fn read(&mut self, file: &str, len: u64) -> Answer<Vec<u8>>;
    /// Makes one change. `bytes` are those of [`Edit::new_item`], which has their hash and length. They are written again if they are
    /// there: that repairs them.
    fn change(&mut self, edit: &Edit, bytes: &[u8]) -> Answer<Index>;
    /// Remembers whether games and saves are to be kept, or what somebody has chosen for themselves.
    fn choose(&mut self, choice: &Setting) -> Answer<()>;
    /// Forgets everything that is ours, and nothing else. Whether something is to be kept stays: it says nothing of anybody.
    fn clear(&mut self) -> Answer<()>;
}

/// How long ago, for people. The clock's own time would need the time zone, which nobody tells us on a desktop.
pub fn ago(then: u64, now: u64) -> String {
    let (n, what) = match now.saturating_sub(then) {
        0..60 => return "just now".into(),
        s @ 60..3600 => (s / 60, "minute"),
        s @ 3600..86_400 => (s / 3600, "hour"),
        s => (s / 86_400, "day"),
    };
    format!("{n} {what}{} ago", if n == 1 { "" } else { "s" })
}

/// The clock, in seconds since 1970.
pub fn now() -> u64 {
    let since = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs())
}

/// A system without a place for us.
#[cfg(not(target_arch = "wasm32"))]
pub struct Nowhere;

/// That a view or a track of another time is being opened. If that brings the whole app down, the next start finds the note, and does not open it
/// again. It is not part of the settings: it has to be there at once, and says nothing of anybody.
pub trait Note {
    /// Whether the last one has not come to an end, though whoever has written it is gone. Then it is taken away.
    fn was_left(&mut self) -> bool;
    fn begin(&mut self);
    /// All is well, or somebody has closed the window.
    fn end(&mut self);
    /// It has gone wrong, but the window is still there.
    fn failed(&mut self);
}

/// Where nothing is remembered.
pub struct NoNote;

impl Note for NoNote {
    fn was_left(&mut self) -> bool {
        false
    }
    fn begin(&mut self) {}
    fn end(&mut self) {}
    fn failed(&mut self) {}
}

#[cfg(not(target_arch = "wasm32"))]
impl Store for Nowhere {
    fn load(&mut self) -> Answer<Found> {
        Err(Trouble::Refused)
    }
    fn read(&mut self, _: &str, _: u64) -> Answer<Vec<u8>> {
        Err(Trouble::Refused)
    }
    fn change(&mut self, _: &Edit, _: &[u8]) -> Answer<Index> {
        Err(Trouble::Refused)
    }
    fn choose(&mut self, _: &Setting) -> Answer<()> {
        Err(Trouble::Refused)
    }
    fn clear(&mut self) -> Answer<()> {
        Err(Trouble::Refused)
    }
}

/// For tests: in memory, shared by its clones as a folder is by windows, and with the troubles that a real one has.
#[cfg(all(test, not(target_arch = "wasm32")))]
#[derive(Clone, Default)]
pub struct Memory(pub std::sync::Arc<std::sync::Mutex<Kept>>);

#[cfg(all(test, not(target_arch = "wasm32")))]
#[derive(Default)]
pub struct Kept {
    pub index: Option<Index>,
    pub settings: Option<Vec<u8>>,
    pub files: std::collections::BTreeMap<String, Vec<u8>>,
    /// Every call fails like this.
    pub always: Option<Trouble>,
    /// Loading the list does, or reading bytes, or a change that brings bytes, or one that brings none.
    pub on_load: Option<Trouble>,
    pub on_read: Option<Trouble>,
    /// Nobody gets an answer about these files.
    pub silent: std::collections::BTreeSet<String>,
    pub on_keep: Option<Trouble>,
    pub on_forget: Option<Trouble>,
    /// There is room for files of so many bytes, and not for larger ones.
    pub most: Option<usize>,
    /// Or storing what somebody has chosen.
    pub on_choose: Option<Trouble>,
    /// How long every call takes.
    pub takes: std::time::Duration,
    /// It makes a change, and says this all the same.
    pub does_and_says: Option<Trouble>,
    /// How many changes it has made.
    pub changes: usize,
    /// While it is shut, every call waits ([`Memory::shut`]).
    gate: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    /// Something was kept, and is gone.
    pub lost: bool,
}

/// A storage that does not answer, until this goes.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub struct Shut(Memory);

#[cfg(all(test, not(target_arch = "wasm32")))]
impl Drop for Shut {
    fn drop(&mut self) {
        let gate = std::sync::Arc::clone(&self.0.0.lock().expect("the memory").gate);
        *gate.0.lock().expect("the gate") = false;
        gate.1.notify_all();
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
impl Memory {
    /// No call comes back while somebody holds this: other than with [`Kept::takes`], nothing depends on how fast the computer is.
    #[must_use]
    pub fn shut(&self) -> Shut {
        let gate = std::sync::Arc::clone(&self.0.lock().expect("the memory").gate);
        *gate.0.lock().expect("the gate") = true;
        Shut(self.clone())
    }

    fn kept(&self) -> Answer<std::sync::MutexGuard<'_, Kept>> {
        let (takes, gate) = {
            let kept = self.0.lock().expect("the memory");
            (kept.takes, std::sync::Arc::clone(&kept.gate))
        };
        std::thread::sleep(takes);
        let shut = gate.0.lock().expect("the gate");
        drop(gate.1.wait_while(shut, |shut| *shut).expect("the gate"));
        let kept = self.0.lock().expect("the memory");
        kept.always.map_or(Ok(()), Err)?;
        Ok(kept)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
impl Store for Memory {
    fn load(&mut self) -> Answer<Found> {
        let kept = self.kept()?;
        kept.on_load.map_or(Ok(()), Err)?;
        Ok(Found {
            index: kept.index.clone().unwrap_or_default(),
            before: match &kept.index {
                Some(_) => Before::There,
                None if kept.lost => Before::Lost,
                None => Before::None,
            },
            remade: false,
            keep: keeps(kept.settings.as_deref()),
            settings: settings(kept.settings.as_deref()),
        })
    }
    fn read(&mut self, file: &str, len: u64) -> Answer<Vec<u8>> {
        let kept = self.kept()?;
        kept.on_read.map_or(Ok(()), Err)?;
        if kept.silent.contains(file) {
            return Err(Trouble::Busy);
        }
        let bytes = kept.files.get(file).ok_or(Trouble::Damaged)?;
        let hash = sha1_smol::Sha1::from(bytes).digest().to_string();
        if bytes.len() as u64 != len || hash != file && bin_name(&hash) != file {
            return Err(Trouble::Damaged);
        }
        Ok(bytes.clone())
    }
    fn change(&mut self, edit: &Edit, bytes: &[u8]) -> Answer<Index> {
        let mut kept = self.kept()?;
        let new = edit.new_item();
        let fails = if new.is_some() {
            kept.on_keep
        } else {
            kept.on_forget
        };
        fails.map_or(Ok(()), Err)?;
        if kept.most.is_some_and(|most| bytes.len() > most) {
            return Err(Trouble::Full);
        }
        let mut index = kept.index.clone().unwrap_or_default();
        let mut damaged = index.renamed_by(edit);
        damaged.retain(|name| {
            let hash = |b: &Vec<u8>| sha1_smol::Sha1::from(b).digest().to_string();
            let own = kept.files.get(name).map(hash);
            !own.is_some_and(|own| own == *name || bin_name(&own) == *name)
        });
        let second = index.make_with(edit, now(), &damaged)?;
        kept.changes += 1;
        if let Some(new) = new {
            kept.files.insert(new.file.clone(), bytes.to_vec());
        }
        for (from, to) in second {
            let bytes = kept.files.get(&from).ok_or(Trouble::Damaged)?.clone();
            kept.files.insert(to, bytes);
        }
        for gone in index.gone.drain(..) {
            kept.files.remove(&gone);
        }
        kept.index = Some(index.clone());
        kept.does_and_says.map_or(Ok(index), Err)
    }
    fn choose(&mut self, choice: &Setting) -> Answer<()> {
        let mut kept = self.kept()?;
        kept.on_keep.or(kept.on_choose).map_or(Ok(()), Err)?;
        kept.settings = Some(settings_with(kept.settings.as_deref(), choice));
        Ok(())
    }
    fn clear(&mut self) -> Answer<()> {
        let mut kept = self.kept()?;
        kept.on_forget.map_or(Ok(()), Err)?;
        kept.settings = settings_without_choices(kept.settings.as_deref());
        kept.index = None;
        kept.files.clear();
        Ok(())
    }
}
