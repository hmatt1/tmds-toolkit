//! Save files, for their custom tracks. Spec: `docs/formats/save.md`. **No save is changed or repaired
//! here.** [`SaveCopy`] makes a new one with other tracks in it, all other bytes the same (`docs/studio/into-the-game.md`).
//!
//! - [`SaveFile::parse`]: recognises a save by its ten check values and reads all 60 slots at once (§5, §3).
//! - [`SaveFile::slots`], [`Slot`]: what each slot holds and what is wrong with it, for a list.
//! - [`SaveFile::track`]: one track, for [`crate::custom::CustomTrack::load`].
//! - [`SaveFile::warning`], [`SaveFile::notes`]: what to tell the visitor about the file.
//!
//! # Privacy
//! A save holds personal data. A [`SaveFile`] keeps **none of the file's bytes**: only the tracks the game itself would
//! list, decoded, and verdicts. Profiles are run over for their check values and not interpreted; deleted tracks,
//! the ends of longer old tracks and a second copy that differs are not kept, nor counted, nor mentioned with contents.
//! Texts and `Debug` hold no names ([`crate::custom::StoredName`]). The caller keeps the file's path out of its messages:
//! it can hold the visitor's name.

mod container;
mod copy;
mod record;
mod slots;

pub use container::Container;
pub use copy::{CopyError, CopyNote, SaveCopy, TrackThere};
pub use record::Check;
pub use slots::{Slot, SlotProblem, SlotState};

use crate::custom::PackedTrack;
use record::Record;

/// The size of the save chip: 512 kbit.
pub const IMAGE_LEN: usize = 0x10000;
/// Larger files are refused unread. A flash cartridge's are 512 KiB.
pub const MAX_FILE_LEN: usize = 64 << 20;
/// Track slots.
pub const SLOT_COUNT: u8 = 60;
/// Where the two copies of slot 0 begin, and how far apart slots are (`SavedTracks::readCopy`).
const SLOT_COPIES: [usize; 2] = [0xD00, 0x8500];
const SLOT_LEN: usize = 0x1FC;
/// Payload bits of the tables (§4).
const PROFILE_BITS: u32 = 803;
const SHOP_LOCKS_BITS: u32 = 289;
const PROGRESS_BITS: u32 = 6861;
const SLOT_SIZE_BITS: u32 = 10;

/// What a table of the save is for. Profiles are counted from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableKind {
    Profile(u8),
    ShopLocks(u8),
    Progress(u8),
    /// The sizes of the 60 tracks.
    TrackList,
}

impl TableKind {
    /// In the order of the file.
    pub const ALL: [TableKind; 10] = [
        TableKind::Profile(1),
        TableKind::ShopLocks(1),
        TableKind::Progress(1),
        TableKind::Profile(2),
        TableKind::ShopLocks(2),
        TableKind::Progress(2),
        TableKind::Profile(3),
        TableKind::ShopLocks(3),
        TableKind::Progress(3),
        TableKind::TrackList,
    ];

    /// `profile 1`, `shop locks 1`, `progress 1`, ..., `track list`.
    pub fn name(self) -> String {
        match self {
            TableKind::Profile(n) => format!("profile {n}"),
            TableKind::ShopLocks(n) => format!("shop locks {n}"),
            TableKind::Progress(n) => format!("progress {n}"),
            TableKind::TrackList => "track list".to_owned(),
        }
    }

    fn payload_bits(self) -> u32 {
        match self {
            TableKind::Profile(_) => PROFILE_BITS,
            TableKind::ShopLocks(_) => SHOP_LOCKS_BITS,
            TableKind::Progress(_) => PROGRESS_BITS,
            TableKind::TrackList => SLOT_SIZE_BITS * u32::from(SLOT_COUNT),
        }
    }
}

/// A table's place and verdict (§1). Nothing of its contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Table {
    pub kind: TableKind,
    pub offset: usize,
    /// Bytes, markers and check value included.
    pub len: usize,
    pub check: Check,
    pub wrong_markers: u32,
}

/// Why a file gives no save (§5). `Display` says it in one plain sentence.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SaveError {
    #[error("the save file has no bytes in it")]
    NoBytes,
    #[error("the file has {len} bytes, far more than any save of this game")]
    TooLarge { len: usize },
    #[error(
        "this is a save of the emulator no$gba, which this tool does not unpack: export it as a raw save (.sav) first"
    )]
    NoCash,
    #[error(
        "this is an Action Replay save (.duc), which this tool does not unpack: convert it to a raw save (.sav) first"
    )]
    ActionReplay,
    #[error("this save is empty: the game has not saved to it yet, or another program cleared it")]
    Empty,
    #[error("this is not a save of TrackMania DS, or it is damaged beyond use")]
    NotASave,
}

/// Something about the file that does not change what is read. `Display` says it in plain words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SaveNote {
    #[error("the file goes on after the save with other data, which is not read")]
    MoreData,
    #[error(
        "the file ends like one of DeSmuME's, but that part does not fit it; read as a raw save"
    )]
    OddFooter,
    #[error("{0} wrong marker(s) in the tables, harmless")]
    WrongMarkers(u32),
}

/// The smallest chip that any DS game saves to.
const SMALLEST_CHIP: usize = 512;

/// Whether a file is a save, also of another game or an empty one, as far as its contents tell: for whoever must not write over one. A raw save of another game
/// looks like nothing, and so does one of this game that is damaged beyond use.
pub fn is_a_save(file: &[u8]) -> bool {
    container::is_an_emulators(file)
        || match SaveFile::parse(file) {
            Ok(_) => true,
            Err(e) => e == SaveError::Empty && file.len() >= SMALLEST_CHIP,
        }
}

/// A save of this game, checked and read. See the [module](self) for what it does not hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFile {
    container: Container,
    data_len: usize,
    tables: Vec<Table>,
    slots: Vec<Slot>,
    notes: Vec<SaveNote>,
}

impl SaveFile {
    /// Recognises and reads a save file: raw, larger or smaller than the chip, or DeSmuME's (§5.1).
    ///
    /// A **damaged** save is no error as long as one of its ten tables is good (§5.2): see
    /// [`SaveFile::warning`] and [`SaveFile::list_problem`].
    ///
    /// # Errors
    /// [`SaveError`]: another kind of file, an empty save, or not a save of this game.
    pub fn parse(file: &[u8]) -> Result<Self, SaveError> {
        let unwrapped = container::unwrap(file)?;
        let data = unwrapped.data;
        let (image, rest) = data.split_at(data.len().min(IMAGE_LEN));

        let mut tables = Vec::with_capacity(TableKind::ALL.len());
        let mut sizes = [0u16; SLOT_COUNT as usize];
        let mut offset = 0;
        for kind in TableKind::ALL {
            let mut r = Record::new(image, offset);
            if kind == TableKind::TrackList {
                for size in &mut sizes {
                    *size = r.bits(SLOT_SIZE_BITS) as u16;
                }
            } else {
                r.skip(kind.payload_bits());
            }
            let end = r.end();
            tables.push(Table {
                kind,
                offset,
                len: end.at - offset,
                check: end.check,
                wrong_markers: end.wrong_markers,
            });
            offset = end.at;
        }
        if tables.iter().all(|t| t.check != Check::Good) {
            return Err(if one_value(image) {
                SaveError::Empty
            } else {
                SaveError::NotASave
            });
        }

        // The sizes are worth nothing without their check value, and a search would bring up deleted tracks (§6).
        let list_good = tables
            .iter()
            .any(|t| t.kind == TableKind::TrackList && t.check == Check::Good);
        let slots = if list_good {
            (0..SLOT_COUNT)
                .zip(sizes)
                .map(|(n, size)| slots::read_slot(image, n, size, data.len()))
                .collect()
        } else {
            Vec::new()
        };

        let mut notes = Vec::new();
        if unwrapped.odd_footer {
            notes.push(SaveNote::OddFooter);
        }
        if !one_value(rest) {
            notes.push(SaveNote::MoreData);
        }
        let good = tables.iter().filter(|t| t.check == Check::Good);
        let wrong: u32 = good.map(|t| t.wrong_markers).sum();
        if wrong > 0 {
            notes.push(SaveNote::WrongMarkers(wrong));
        }
        Ok(Self {
            container: unwrapped.container,
            data_len: data.len(),
            tables,
            slots,
            notes,
        })
    }

    pub fn container(&self) -> Container {
        self.container
    }

    /// The size of the save in the file, without an emulator's footer. [`IMAGE_LEN`] for a whole one.
    pub fn data_len(&self) -> usize {
        self.data_len
    }

    /// The ten tables in the order of the file.
    pub fn tables(&self) -> &[Table] {
        &self.tables
    }

    /// How many of the ten tables have a good check value; at least one.
    pub fn good_tables(&self) -> usize {
        self.tables
            .iter()
            .filter(|t| t.check == Check::Good)
            .count()
    }

    /// Whether the game would reset the save when it starts: one bad table is enough (§5.3).
    pub fn is_damaged(&self) -> bool {
        self.good_tables() < self.tables.len()
    }

    /// The warning for a damaged save, to be shown before anything else.
    pub fn warning(&self) -> Option<&'static str> {
        self.is_damaged().then_some(
            "This save is damaged. The game would reset it, so keep a copy before you play with it.",
        )
    }

    /// All 60 slots by number, or none when the list of tracks cannot be trusted ([`SaveFile::list_problem`]).
    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    /// The slots that are not free.
    pub fn used_slots(&self) -> impl Iterator<Item = &Slot> {
        self.slots.iter().filter(|s| !s.is_free())
    }

    /// Why there is no list of tracks, `None` when there is one (an empty list, too).
    pub fn list_problem(&self) -> Option<SlotProblem> {
        let list = self.tables.iter().find(|t| t.kind == TableKind::TrackList);
        match list.map(|t| t.check) {
            Some(Check::Good) => None,
            Some(Check::CutOff) => Some(SlotProblem::ListCutOff {
                file_len: self.data_len,
            }),
            _ => Some(SlotProblem::ListDamaged),
        }
    }

    /// The track in a slot, 0..59. It may have [`PackedTrack::problems`].
    ///
    /// # Errors
    /// [`SlotProblem`]: no such slot, a free or damaged one, or a damaged list.
    pub fn track(&self, slot: u8) -> Result<&PackedTrack, SlotProblem> {
        if slot >= SLOT_COUNT {
            return Err(SlotProblem::NoSuchSlot);
        }
        if let Some(p) = self.list_problem() {
            return Err(p);
        }
        let s = self
            .slots
            .get(usize::from(slot))
            .ok_or(SlotProblem::NoSuchSlot)?;
        s.track()
            .ok_or_else(|| s.problem().unwrap_or(SlotProblem::Damaged))
    }

    pub fn notes(&self) -> &[SaveNote] {
        &self.notes
    }
}

/// Whether all bytes are the same (or there are none).
fn one_value(bytes: &[u8]) -> bool {
    bytes
        .split_first()
        .is_none_or(|(first, rest)| rest.iter().all(|b| b == first))
}
