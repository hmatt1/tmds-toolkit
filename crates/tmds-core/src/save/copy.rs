//! A copy of a save with other tracks in it (`docs/studio/into-the-game.md` §2, §4).
//!
//! Bytes in, bytes out: the person's own file is never written, by nobody here. Whoever stores the result gives it another name.

use super::container::{self, Container};
use super::record::{Check, Record, write_record};
use super::slots::SlotState;
use super::{
    IMAGE_LEN, SLOT_COPIES, SLOT_COUNT, SLOT_LEN, SLOT_SIZE_BITS, SaveError, SaveFile, SaveNote,
    TableKind,
};
use crate::custom::{NewTrack, PackProblem, PackedTrack};

/// Why there is no copy. `Display` says it in plain words, without names and contents.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CopyError {
    #[error(transparent)]
    Save(#[from] SaveError),
    /// One wrong check value makes the game reset all of it (save.md §5.3).
    #[error(
        "this save is damaged, and the game would reset it with everything in it, so nothing is added"
    )]
    Damaged,
    /// The game repairs such a place when it starts, and may write that over another track (save.md §3.3).
    #[error(
        "a track in this save is damaged (place {0}). The game could overwrite another track while it repairs that, so nothing is added"
    )]
    DamagedSlot(u8),
    /// Shorter than the chip, and with an end that does not belong to it: nobody knows what it would have to look like when it is longer.
    #[error("the end of this file does not fit the rest, so nothing is added")]
    OddEnd,
    #[error("all {SLOT_COUNT} places are taken")]
    Full,
    #[error("the save has a track of this name already (place {0})")]
    NameTaken(u8),
    #[error("there is no such place: they are numbered 0 to 59")]
    NoSuchSlot,
    #[error("no track is saved at place {0}")]
    Free(u8),
    #[error("{}", first(.0))]
    Track(Vec<PackProblem>),
    /// Our own check of the result failed. Nothing of it is given out.
    #[error("the copy is not what it should be ({0}), so it was thrown away")]
    Check(&'static str),
}

fn first(problems: &[PackProblem]) -> String {
    problems
        .first()
        .map_or_else(|| "it cannot be packed".to_owned(), PackProblem::to_string)
}

/// What was done to a place.
#[derive(Debug, Clone)]
enum Change {
    Put(Box<NewTrack>, Vec<u8>),
    Removed,
}

/// A save being copied. Its [`Debug`](std::fmt::Debug) tells nothing of the contents.
#[derive(Clone)]
pub struct SaveCopy {
    original: Vec<u8>,
    before: SaveFile,
    /// The sizes of the 60 tracks as the list has them, 0 for a free place.
    sizes: [u16; SLOT_COUNT as usize],
    changes: Vec<Option<Change>>,
}

impl std::fmt::Debug for SaveCopy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let changed = self.changes.iter().flatten().count();
        f.debug_struct("SaveCopy")
            .field("changed_places", &changed)
            .finish_non_exhaustive()
    }
}

impl SaveCopy {
    /// Begins with a save file as it is: raw or DeSmuME's, also a shorter or a longer one.
    ///
    /// # Errors
    /// [`CopyError::Save`] for a file that is no save, [`CopyError::Damaged`] and [`CopyError::DamagedSlot`] for one that the game would reset or
    /// repair.
    pub fn open(file: &[u8]) -> Result<Self, CopyError> {
        let before = SaveFile::parse(file)?;
        if before.is_damaged() {
            return Err(CopyError::Damaged);
        }
        if before.data_len() < IMAGE_LEN && before.notes().contains(&SaveNote::OddFooter) {
            return Err(CopyError::OddEnd);
        }
        // The first copies alone decide: the game looks at a second one only if the first is bad.
        let bad = before
            .used_slots()
            .find(|s| s.copies.is_none_or(|[first, _]| first != Check::Good));
        if let Some(s) = bad {
            return Err(CopyError::DamagedSlot(s.number));
        }
        let data = container::unwrap(file)?.data;
        let image = &data[..data.len().min(IMAGE_LEN)];
        let mut list = Record::new(image, list_offset(&before));
        let sizes = std::array::from_fn(|_| list.bits(SLOT_SIZE_BITS) as u16);
        Ok(Self {
            original: file.to_vec(),
            before,
            sizes,
            changes: vec![None; usize::from(SLOT_COUNT)],
        })
    }

    /// How many more tracks fit.
    pub fn free_places(&self) -> usize {
        self.sizes.iter().filter(|s| **s == 0).count()
    }

    /// The place that has a track of this name, as the game compares them when one is saved.
    pub fn place_of(&self, name: &str) -> Option<u8> {
        (0..SLOT_COUNT)
            .zip(self.before.slots())
            .zip(&self.changes)
            .find(|((_, slot), change)| match change {
                Some(Change::Put(track, _)) => track.name.text() == name,
                Some(Change::Removed) => false,
                None => slot.header().is_some_and(|h| h.track_name.text() == name),
            })
            .map(|((n, _), _)| n)
    }

    /// Puts a track into the first free place, where the game would put it, and says which one that is.
    ///
    /// # Errors
    /// [`CopyError::Track`], [`CopyError::NameTaken`], [`CopyError::Full`].
    pub fn add(&mut self, track: &NewTrack) -> Result<u8, CopyError> {
        let packed = track.pack().map_err(CopyError::Track)?;
        if let Some(n) = self.place_of(track.name.text()) {
            return Err(CopyError::NameTaken(n));
        }
        let free = (0..SLOT_COUNT).zip(self.sizes).find(|(_, size)| *size == 0);
        let (n, _) = free.ok_or(CopyError::Full)?;
        self.put(n, track, packed);
        Ok(n)
    }

    /// Puts a track where another one is.
    ///
    /// # Errors
    /// As [`SaveCopy::add`], and [`CopyError::Free`], [`CopyError::NoSuchSlot`].
    pub fn replace(&mut self, place: u8, track: &NewTrack) -> Result<(), CopyError> {
        self.used(place)?;
        let packed = track.pack().map_err(CopyError::Track)?;
        if let Some(n) = self.place_of(track.name.text()).filter(|n| *n != place) {
            return Err(CopyError::NameTaken(n));
        }
        self.put(place, track, packed);
        Ok(())
    }

    /// Takes a track out, as the game does: its place is free, and its bytes stay until another track goes there.
    ///
    /// # Errors
    /// [`CopyError::Free`], [`CopyError::NoSuchSlot`].
    pub fn remove(&mut self, place: u8) -> Result<(), CopyError> {
        self.used(place)?;
        let i = usize::from(place);
        self.sizes[i] = 0;
        self.changes[i] = Some(Change::Removed);
        Ok(())
    }

    fn used(&self, place: u8) -> Result<(), CopyError> {
        match self.sizes.get(usize::from(place)) {
            None => Err(CopyError::NoSuchSlot),
            Some(0) => Err(CopyError::Free(place)),
            Some(_) => Ok(()),
        }
    }

    fn put(&mut self, place: u8, track: &NewTrack, packed: Vec<u8>) {
        let i = usize::from(place);
        self.sizes[i] = packed.len() as u16;
        self.changes[i] = Some(Change::Put(Box::new(track.clone()), packed));
    }

    /// The new file. Before it is given out it is read by [`SaveFile::parse`] and compared: every changed place holds what was put there, every
    /// other one what it held, and no byte differs outside the list, the changed places and what the file grew by.
    ///
    /// # Errors
    /// [`CopyError::Check`], which nobody should ever see.
    pub fn finish(&self) -> Result<Vec<u8>, CopyError> {
        let mut file = self.whole();
        if self.changes.iter().all(Option::is_none) {
            return Ok(self.original.clone());
        }
        let len = file.len();
        let grown_from = if len == self.original.len() {
            len
        } else {
            self.before.data_len()
        };
        let mut may_differ = vec![false; len];
        may_differ[grown_from..].fill(true);

        let image = &mut file[..IMAGE_LEN];
        for (i, change) in self.changes.iter().enumerate() {
            let Some(Change::Put(_, packed)) = change else {
                continue;
            };
            for start in SLOT_COPIES {
                let at = start + i * SLOT_LEN;
                let bits = packed
                    .iter()
                    .flat_map(|b| (0..8).map(move |k| b >> k & 1 != 0));
                let end = write_record(image, at, bits);
                may_differ[at..end].fill(true);
            }
        }
        let list = list_offset(&self.before);
        let bits = self.sizes.iter();
        let bits = bits.flat_map(|s| (0..SLOT_SIZE_BITS).map(move |k| s >> k & 1 != 0));
        let end = write_record(image, list, bits);
        may_differ[list..end].fill(true);

        self.check(&file, &may_differ)?;
        Ok(file)
    }

    /// The original, as long as the chip. A shorter file is one that no track was ever saved in (save.md §5.1).
    fn whole(&self) -> Vec<u8> {
        let len = self.before.data_len();
        if len >= IMAGE_LEN {
            return self.original.clone();
        }
        let mut file = self.original[..len].to_vec();
        file.resize(IMAGE_LEN, 0xFF);
        if self.before.container() == Container::Desmume {
            file.extend(container::desmume_footer(&self.original[len..]));
        }
        file
    }

    fn check(&self, file: &[u8], may_differ: &[bool]) -> Result<(), CopyError> {
        let sure = |good: bool, what| {
            if good {
                Ok(())
            } else {
                Err(CopyError::Check(what))
            }
        };
        let after = SaveFile::parse(file).map_err(|_| CopyError::Check("no save"))?;
        sure(
            after.container() == self.before.container(),
            "the kind of file",
        )?;
        sure(!after.is_damaged(), "a check value")?;
        sure(after.slots().len() == self.changes.len(), "the list")?;
        let pairs = after.slots().iter().zip(self.before.slots());
        for ((new, old), change) in pairs.zip(&self.changes) {
            let good = match change {
                None if file.len() == self.original.len() => new == old,
                // A second copy that was cut off is a bad one in a whole file. The game reads neither.
                None => {
                    new.track() == old.track()
                        && new.copies.map(|[first, _]| first) == old.copies.map(|[first, _]| first)
                }
                Some(Change::Removed) => new.state == SlotState::Free,
                Some(Change::Put(track, packed)) => {
                    new.copies == Some([Check::Good; 2])
                        && !new.copies_differ
                        && new.wrong_markers == 0
                        && new.track().is_some_and(|t| track.is_stored_as(t))
                        && new.track() == PackedTrack::decode(packed).ok().as_ref()
                }
            };
            sure(good, "a track")?;
        }
        let same = file
            .iter()
            .zip(may_differ)
            .zip(&self.original)
            .all(|((new, free), old)| *free || new == old);
        sure(same, "a byte of something else")
    }
}

/// Where the list of tracks is. All tables are where they always are (save.md §1).
fn list_offset(save: &SaveFile) -> usize {
    let list = save
        .tables()
        .iter()
        .find(|t| t.kind == TableKind::TrackList);
    list.map_or(0xBE8, |t| t.offset)
}
