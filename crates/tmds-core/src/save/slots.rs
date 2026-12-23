//! The 60 track slots (`docs/formats/save.md` §3, §6).

use super::record::{Check, Record};
use super::{IMAGE_LEN, SLOT_COPIES, SLOT_LEN};
use crate::custom::{
    CustomError, MAX_PACKED_LEN, MIN_PACKED_LEN, PackedTrack, TrackHeader, problems_text,
};

/// What a slot holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotState {
    /// No track. What an earlier one may have left there is not looked at.
    Free,
    /// A track with a good check value. It may still have [`PackedTrack::problems`].
    Track(Box<PackedTrack>),
    /// The check value is good, but the size does not fit the number of pieces. Its header can be shown.
    WrongSize {
        header: Box<TrackHeader>,
        error: CustomError,
    },
    /// No track can have the size the list gives, so nothing was read.
    ImpossibleSize { size: u16 },
    /// Neither copy has a good check value: nothing vouches for the contents, so none are given out.
    Damaged,
    /// As [`SlotState::Damaged`], but the file ends before the slot does.
    CutOff {
        /// The size of the save in the file, in bytes.
        file_len: usize,
    },
}

/// One of the 60 places for a track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    /// 0..59. The game's own numbers skip free slots, so they are others after a deletion (§3.1).
    pub number: u8,
    pub state: SlotState,
    /// Both copies' checks, `None` when none was read (a free slot, an impossible size).
    pub copies: Option<[Check; 2]>,
    /// Both copies are good and hold different bytes. The game uses the first. What the second holds can be a track
    /// the visitor replaced, so nothing else is told about it (§6).
    pub copies_differ: bool,
    /// Wrong markers in the copy that was read. Harmless, the game does not insist on them.
    pub wrong_markers: u32,
}

impl Slot {
    pub fn is_free(&self) -> bool {
        self.state == SlotState::Free
    }

    /// The track, unless the slot is free or damaged. It may have [`PackedTrack::problems`].
    pub fn track(&self) -> Option<&PackedTrack> {
        match &self.state {
            SlotState::Track(t) => Some(t),
            _ => None,
        }
    }

    /// The names, date and goals, for every slot with a good check value.
    pub fn header(&self) -> Option<&TrackHeader> {
        match &self.state {
            SlotState::Track(t) => Some(&t.header),
            SlotState::WrongSize { header, .. } => Some(header),
            _ => None,
        }
    }

    /// The copy the track was read from, 1 or 2. `None` when neither is good.
    pub fn copy_used(&self) -> Option<u8> {
        let [first, second] = self.copies?;
        match (first, second) {
            (Check::Good, _) => Some(1),
            (_, Check::Good) => Some(2),
            _ => None,
        }
    }

    /// Why there is no track, `None` when there is one.
    pub fn problem(&self) -> Option<SlotProblem> {
        Some(match &self.state {
            SlotState::Track(_) => return None,
            SlotState::Free => SlotProblem::Free,
            SlotState::WrongSize { error, .. } => SlotProblem::Content(error.clone()),
            SlotState::ImpossibleSize { size } => SlotProblem::ImpossibleSize(*size),
            SlotState::Damaged => SlotProblem::Damaged,
            SlotState::CutOff { file_len } => SlotProblem::CutOff {
                file_len: *file_len,
            },
        })
    }

    /// What is wrong with a used slot, in a sentence for a list: why there is no track, or why it cannot be drawn. `None`
    /// for a good track and for a free slot. The ROM's catalog can still refuse a track that has nothing here.
    pub fn problem_text(&self) -> Option<String> {
        if let Some(t) = self.track() {
            let problems = t.problems();
            return (!problems.is_empty()).then(|| problems_text(&problems));
        }
        self.problem()
            .filter(|p| *p != SlotProblem::Free)
            .map(|p| p.to_string())
    }

    /// Things about a readable slot for its details, in plain words: read from the second copy, copies that differ, wrong
    /// markers.
    pub fn notes(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.copy_used() == Some(2) {
            out.push("read from the second copy, the first is damaged".to_owned());
        }
        if self.copies_differ {
            out.push("the second copy holds something else".to_owned());
        }
        if self.wrong_markers > 0 && self.copy_used().is_some() {
            out.push(format!("{} wrong marker(s), harmless", self.wrong_markers));
        }
        out
    }
}

/// Why a slot gives no track. `Display` says it in plain words, without the slot's number and without contents.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SlotProblem {
    #[error("there is no such slot: they are numbered 0 to 59")]
    NoSuchSlot,
    #[error("the list of tracks is damaged, so there is no telling which tracks are saved")]
    ListDamaged,
    #[error(
        "the list of tracks is missing: the file is cut off after {file_len} of {IMAGE_LEN} bytes"
    )]
    ListCutOff { file_len: usize },
    #[error("no track is saved here")]
    Free,
    #[error(
        "damaged: the list of tracks says {0} bytes, but a track has {MIN_PACKED_LEN} to {MAX_PACKED_LEN}"
    )]
    ImpossibleSize(u16),
    #[error("damaged. The game would drop it")]
    Damaged,
    #[error("missing: the file is cut off after {file_len} of {IMAGE_LEN} bytes")]
    CutOff { file_len: usize },
    #[error("{0}")]
    Content(CustomError),
}

struct Copy {
    check: Check,
    payload: Vec<u8>,
    wrong_markers: u32,
}

fn read_copy(image: &[u8], start: usize, number: u8, size: usize) -> Copy {
    let mut r = Record::new(image, start + usize::from(number) * SLOT_LEN);
    let payload = (0..size).map(|_| r.bits(8) as u8).collect();
    let end = r.end();
    Copy {
        check: end.check,
        payload,
        wrong_markers: end.wrong_markers,
    }
}

/// Reads one slot as `SavedTracks::readTrack` does, and looks at the second copy too, which the game does not. Nothing
/// behind the check value is read (§3.4). `file_len` is the size of the save in the file.
pub(super) fn read_slot(image: &[u8], number: u8, size: u16, file_len: usize) -> Slot {
    let mut slot = Slot {
        number,
        state: SlotState::Free,
        copies: None,
        copies_differ: false,
        wrong_markers: 0,
    };
    if size == 0 {
        return slot;
    }
    let len = usize::from(size);
    if !(MIN_PACKED_LEN..=MAX_PACKED_LEN).contains(&len) {
        slot.state = SlotState::ImpossibleSize { size };
        return slot;
    }
    let [first, second] = SLOT_COPIES.map(|start| read_copy(image, start, number, len));
    let checks = [first.check, second.check];
    slot.copies = Some(checks);
    slot.copies_differ = checks == [Check::Good; 2] && first.payload != second.payload;
    let used = match checks {
        [Check::Good, _] => first,
        [_, Check::Good] => second,
        _ => {
            slot.state = if checks.contains(&Check::CutOff) {
                SlotState::CutOff { file_len }
            } else {
                SlotState::Damaged
            };
            return slot;
        }
    };
    slot.wrong_markers = used.wrong_markers;
    slot.state = match PackedTrack::decode(&used.payload) {
        Ok(t) => SlotState::Track(Box::new(t)),
        Err(error) => match TrackHeader::decode(&used.payload) {
            Ok(header) => SlotState::WrongSize {
                header: Box::new(header),
                error,
            },
            // Not reached: the size was checked above.
            Err(_) => SlotState::Damaged,
        },
    };
    slot
}
