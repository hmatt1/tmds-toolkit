//! A copy of a save with other tracks in it (`docs/studio/into-the-game.md` §2, §4).
//!
//! Bytes in, bytes out: the person's own file is never written, by nobody here. Whoever stores the result gives it another name.

use super::container::{self, Container};
use super::record::{Check, Record, markers_are_right, write_record};
use super::slots::SlotState;
use super::{
    IMAGE_LEN, SLOT_COPIES, SLOT_COUNT, SLOT_LEN, SLOT_SIZE_BITS, SaveError, SaveFile, SaveNote,
    TableKind,
};
use crate::custom::{NewTrack, PackProblem, PackedTrack, SavedDate};

/// Why there is no copy. `Display` says it in plain words, without names and contents.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CopyError {
    #[error(transparent)]
    Save(#[from] SaveError),
    /// One wrong check value makes the game reset all of it (save.md §5.3).
    #[error(
        "this save is damaged, and the game would reset it with everything in it. Make a copy of it before you start the game with it. Nothing was changed"
    )]
    Damaged,
    /// The game repairs such a place when it starts, and may write that over another track (save.md §3.3).
    #[error(
        "a track in this save is damaged (slot {0}), and the game could overwrite another one when it repairs that. Make a copy of it before you start the game with it. Nothing was changed"
    )]
    DamagedSlot(u8),
    /// Shorter than the chip, and with an end that does not belong to it: nobody knows what it would have to look like when it is longer.
    #[error("the end of this file does not fit the rest, so nothing was changed")]
    OddEnd,
    #[error("all {SLOT_COUNT} slots are taken")]
    Full,
    #[error("the save has a track of this name already (slot {0})")]
    NameTaken(u8),
    #[error("there is no such slot: they are numbered 0 to 59")]
    NoSuchSlot,
    #[error("no track is saved in slot {0}")]
    Free(u8),
    #[error("{}", first(.0))]
    Track(Vec<PackProblem>),
    /// Our own check of the result failed. Nothing of it is given out.
    #[error("the copy is not what it should be ({0}), so it was thrown away")]
    Check(&'static str),
}

/// Something about the file that a person should know who puts the copy in its place. `Display` says it in plain words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CopyNote {
    #[error(
        "the save has only {from} bytes, so the new one was filled up to the {IMAGE_LEN} of the game's chip"
    )]
    Grown { from: usize },
    #[error(
        "the save was cut off: the second copy of a track is missing. The game goes by the first"
    )]
    CutOff,
    #[error("{0}")]
    File(SaveNote),
}

fn first(problems: &[PackProblem]) -> String {
    problems
        .first()
        .map_or_else(|| "it cannot be packed".to_owned(), PackProblem::to_string)
}

/// What a person should see of a track before another one takes its place.
#[derive(Clone, PartialEq, Eq)]
pub struct TrackThere {
    /// Somebody's own words: for the person's eyes, and not for a message that goes elsewhere (save.md 6).
    pub name: String,
    pub blocks: usize,
    pub date: SavedDate,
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

    /// Whether the new file will be a raw save or one of DeSmuME's: as the old one.
    pub fn container(&self) -> Container {
        self.before.container()
    }

    /// What is odd about the file, and what comes of it.
    pub fn notes(&self) -> Vec<CopyNote> {
        let mut out: Vec<CopyNote> = self
            .before
            .notes()
            .iter()
            .map(|n| CopyNote::File(*n))
            .collect();
        let from = self.before.data_len();
        if from < IMAGE_LEN {
            out.push(CopyNote::Grown { from });
        }
        let is_cut = |c: &[Check; 2]| c.contains(&Check::CutOff);
        if self
            .before
            .used_slots()
            .any(|s| s.copies.as_ref().is_some_and(is_cut))
        {
            out.push(CopyNote::CutOff);
        }
        out
    }

    /// How many more tracks fit.
    pub fn free_places(&self) -> usize {
        self.sizes.iter().filter(|s| **s == 0).count()
    }

    /// Where the next new track goes: the first free place, as in the game.
    pub fn first_free(&self) -> Option<u8> {
        let free = (0..SLOT_COUNT).zip(self.sizes).find(|(_, size)| *size == 0);
        free.map(|(n, _)| n)
    }

    /// The track at a place, as the copy has it by now.
    pub fn track_at(&self, place: u8) -> Option<TrackThere> {
        let i = usize::from(place);
        match self.changes.get(i)? {
            Some(Change::Put(t, _)) => Some(TrackThere {
                name: t.name.text().to_owned(),
                blocks: t.pieces.len(),
                date: t.date,
            }),
            Some(Change::Removed) => None,
            None => self.before.slots().get(i)?.track().map(|t| TrackThere {
                name: t.header.track_name.text().to_owned(),
                blocks: t.pieces.len(),
                date: t.header.date,
            }),
        }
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
        let n = self.first_free().ok_or(CopyError::Full)?;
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
    /// other one what it held, and no byte differs outside the list and the changed places. What a short file grew by is compared, too.
    ///
    /// # Errors
    /// [`CopyError::Check`], which nobody should ever see.
    pub fn finish(&self) -> Result<Vec<u8>, CopyError> {
        let mut file = self.whole();
        if self.changes.iter().all(Option::is_none) {
            return Ok(self.original.clone());
        }
        let mut may_differ = vec![false; file.len()];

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

    /// Compares a finished file with what it was made of. `may_differ`: the bytes that were written.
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
        // No check value covers the markers, and the reader does not insist on them.
        sure(markers_are_right(file, may_differ), "a marker")?;
        // Without what was written, it has to be the old file, and behind that only what a longer one needs.
        let whole = self.whole();
        let len = self.before.data_len();
        sure(
            file.len() == whole.len() && may_differ.len() == whole.len(),
            "the size",
        )?;
        let old = file.iter().zip(may_differ).zip(&whole);
        let mut old = old.map(|((new, free), old)| *free || new == old);
        sure(old.all(|same| same), "a byte of something else")?;
        let grown = if len < IMAGE_LEN {
            self.original[..len] == whole[..len] && whole[len..IMAGE_LEN].iter().all(|b| *b == 0xFF)
        } else {
            self.original == whole
        };
        sure(grown, "what the file grew by")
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custom::{GameName, PackedPiece, RetryGoals, TimeGoals};
    use crate::pieces::Environment;
    use crate::tracks::{Difficulty, TimeOfDay};

    fn track(name: &str) -> NewTrack {
        NewTrack {
            name: GameName::new(name).expect("a name"),
            author: None,
            environment: Environment::Stadium,
            time_of_day: TimeOfDay::Day,
            is_platform: false,
            laps: 1,
            difficulty: Difficulty::Easy,
            date: SavedDate::at(1_798_110_300).expect("a date"),
            times: TimeGoals::of_author(4096),
            retries: RetryGoals::NONE,
            pieces: vec![PackedPiece {
                id: 4,
                rotation: 0,
                cell: [9, 0, 9],
            }],
        }
    }

    /// A save with nothing in it, in `len` bytes: every table is zeros with a good check value.
    fn empty(len: usize) -> Vec<u8> {
        let mut image = vec![0xFF; IMAGE_LEN];
        let mut at = 0;
        for kind in TableKind::ALL {
            let bits = kind.payload_bits() as usize;
            at = write_record(&mut image, at, std::iter::repeat_n(false, bits));
        }
        image.truncate(len);
        image
    }

    /// A save with the track OLD in slot 0, and NEW put into slot 1 of a copy: the copy, the file, and what may differ in it.
    fn made() -> (SaveCopy, Vec<u8>, Vec<bool>) {
        let mut first = SaveCopy::open(&empty(IMAGE_LEN)).expect("a save");
        first.add(&track("OLD")).expect("room");
        let mut copy = SaveCopy::open(&first.finish().expect("a copy")).expect("a save");
        assert_eq!(copy.add(&track("NEW")), Ok(1));
        let file = copy.finish().expect("a copy");
        let mut may_differ = vec![false; IMAGE_LEN];
        may_differ[list_offset(&copy.before)..0xC39].fill(true);
        for start in SLOT_COPIES {
            // 409 + 28 bits are 55 bytes, 4 for the check value, and a marker is among them.
            may_differ[start + SLOT_LEN..start + SLOT_LEN + 61].fill(true);
        }
        (copy, file, may_differ)
    }

    fn alarm(copy: &SaveCopy, file: &[u8], may_differ: &[bool]) -> Option<&'static str> {
        match copy.check(file, may_differ) {
            Ok(()) => None,
            Err(CopyError::Check(what)) => Some(what),
            Err(e) => panic!("{e}"),
        }
    }

    /// The alarm that nobody should ever hear: whatever is wrong with a finished file is noticed.
    #[test]
    fn the_last_check_can_fail() {
        let (copy, good, may) = made();
        assert_eq!(alarm(&copy, &good, &may), None);
        let with = |change: &dyn Fn(&mut Vec<u8>)| {
            let mut file = good.clone();
            change(&mut file);
            alarm(&copy, &file, &may)
        };
        let [first, second] = SLOT_COPIES;
        // One byte that nobody uses: between the tables and the tracks, behind a track, at the end of the chip.
        for at in [0xC50, first + 200, 0x8450, IMAGE_LEN - 1] {
            assert_eq!(with(&|f| f[at] ^= 1), Some("a byte of something else"));
        }
        // A marker, which no check value covers.
        assert_eq!(with(&|f| f[0x100] ^= 1), Some("a byte of something else"));
        // The list, and any other table.
        for at in [0xBE8 + 3, 5, 0x3F8 + 200] {
            assert_eq!(with(&|f| f[at] ^= 1), Some("a check value"));
        }
        // Another track, and the new one: each copy.
        for at in [first, second, first + SLOT_LEN, second + SLOT_LEN] {
            assert_eq!(with(&|f| f[at + 9] ^= 1), Some("a track"), "{at:#x}");
        }
        assert_eq!(with(&|f| f.push(0)), Some("the size"));
        assert_eq!(with(&|f| f.truncate(IMAGE_LEN - 1)), Some("the size"));
        assert_eq!(with(&|f| f.clear()), Some("no save"));

        // Wrong, but with good check values, as a mistake of ours would be.
        let packed = track("OTHER").pack().expect("packs");
        let write = |f: &mut Vec<u8>, slot: usize, copies: &[usize]| {
            for start in copies {
                let bits = packed
                    .iter()
                    .flat_map(|b| (0..8).map(move |k| b >> k & 1 != 0));
                write_record(f, start + slot * SLOT_LEN, bits);
            }
        };
        for slot in [0, 1] {
            for copies in [&[first][..], &[second], &[first, second]] {
                assert_eq!(with(&|f| write(f, slot, copies)), Some("a track"));
            }
        }
        let list = |f: &mut Vec<u8>, sizes: &[u16]| {
            let all = sizes.iter().copied().chain(std::iter::repeat(0)).take(60);
            let bits = all.flat_map(|s| (0..10).map(move |k| s >> k & 1 != 0));
            write_record(f, 0xBE8, bits);
        };
        assert_eq!(with(&|f| list(f, &[55, 55])), None, "the right one");
        for sizes in [&[55][..], &[0, 55], &[55, 55, 55], &[55, 58]] {
            assert_eq!(with(&|f| list(f, sizes)), Some("a track"), "{sizes:?}");
        }
    }

    /// **Every** byte that was written, one after the other, and each of its bits: nothing passes.
    #[test]
    fn no_byte_that_was_written_can_be_wrong() {
        let (copy, good, may) = made();
        let written: Vec<usize> = (0..IMAGE_LEN).filter(|k| may[*k]).collect();
        assert_eq!(written.len(), (0xC39 - 0xBE8) + 2 * 61);
        let mut markers = 0;
        for at in written {
            for bit in 0..8 {
                let mut file = good.clone();
                file[at] ^= 1 << bit;
                let what = alarm(&copy, &file, &may).expect("an alarm");
                markers += usize::from(what == "a marker");
            }
        }
        // Two bytes in the list, and two in each copy of the new track. In the first copy the reader notices it, too.
        assert_eq!(markers, 2 * 2 * 8);
    }

    /// The bytes a short file grew by belong to what is compared.
    #[test]
    fn the_last_check_sees_what_a_file_grew_by() {
        for footer in [false, true] {
            let mut old = empty(0x2000);
            if footer {
                old.extend([b'x'; 82]);
                for n in [0x2000u32, 0x2000, 2, 2, 0x2000, 0] {
                    old.extend(n.to_le_bytes());
                }
                old.extend(b"|-DESMUME SAVE-|");
            }
            let mut copy = SaveCopy::open(&old).expect("a save");
            let notes = copy.notes();
            assert_eq!(notes[0], CopyNote::Grown { from: 0x2000 });
            assert_eq!(notes.len(), 1);
            copy.add(&track("NEW")).expect("room");
            let good = copy.finish().expect("a copy");
            let mut may = vec![false; good.len()];
            may[0xBE8..0xC39].fill(true);
            for start in SLOT_COPIES {
                may[start..start + 62].fill(true);
            }
            assert_eq!(alarm(&copy, &good, &may), None);
            for at in [0x2000, 0x7000, IMAGE_LEN - 1] {
                let mut file = good.clone();
                file[at] = 0;
                assert_eq!(alarm(&copy, &file, &may), Some("a byte of something else"));
            }
            if footer {
                // The number of its chip, which no reader of ours looks at.
                let mut file = good.clone();
                file[IMAGE_LEN + 82 + 8] ^= 1;
                assert_eq!(alarm(&copy, &file, &may), Some("a byte of something else"));
            }
        }
    }
}
