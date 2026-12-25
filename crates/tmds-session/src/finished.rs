//! Finished drives that the host stores by itself (`docs/studio/hunting.md` 3).
//!
//! - **Whatever takes a finished drive of the person's away, it is handed over,** once: the car has rolled out, a restart, going back over the finish,
//!   another track, a closed game, somebody else at the wheel, a window that is hidden or closed. It is taken as it is then.
//! - **All of them are held until the host says that they are written** ([`Session::finished_is_safe`]), and not only the last and the fastest of a track.
//! - It never goes through `drive.stop { keep }`: that would put a drive into the run it was taken over from. It is no edit either, so there is nothing
//!   for Ctrl+Z to take back.
//!
//! Where the host stores nothing by itself, or the person does not want that, everything is as in `kept.rs`: a drive is kept by a click.

use std::collections::BTreeSet;
use std::sync::Arc;

use tmds_core::ghosts::Ghost;
use tmds_core::ghosts::SplitPoint;
use tmds_core::tracks::{TrackKind, TrackSource};
use tmds_sim::ghost::{Extra, read_extra};

use crate::document::Part;
use crate::drive::{Driving, Grade};
use crate::kept::LastDrive;
use crate::names::GhostKey;
use crate::session::{Session, State};

/// What has become of a finished drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// It is being written.
    Waits,
    /// It is there the next time.
    Stored,
    /// It could not be written: it is tried again, and is only in this window until then.
    OnlyHere,
    /// Somebody has moved it there since.
    Binned,
}

/// The finish at the wheel, for whoever shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtFinish {
    pub id: u64,
    /// What the host calls the drive, as soon as it has it.
    pub name: Option<Arc<str>>,
    pub fate: Fate,
}

#[derive(Default)]
pub(crate) struct Finished {
    /// The host stores them.
    can: bool,
    /// The host does not know yet whether anything may be stored.
    no_notes: bool,
    /// The person wants to be asked about each.
    by_hand: bool,
    /// Those that are not written yet, the oldest first, and whether the host has been told of them.
    waiting: Vec<(LastDrive, bool)>,
    /// The numbers of those that another window has left behind.
    found: BTreeSet<u64>,
    at_the_wheel: Option<AtFinish>,
    /// The number of the one that was handed over last.
    pub(crate) last: Option<u64>,
}

impl Finished {
    pub fn forget(&mut self) {
        self.waiting.clear();
        self.at_the_wheel = None;
    }
}

impl State {
    /// Whether finished drives are stored by themselves.
    pub fn stores_finished(&self) -> bool {
        self.finished.can && !self.finished.by_hand
    }

    /// Whether the host could store them: it keeps something, and there is a place for it.
    pub fn can_store_finished(&self) -> bool {
        self.finished.can
    }

    /// The number of the finished drive that was handed over last ([`LastDrive::id`]).
    pub fn handed_last(&self) -> Option<u64> {
        self.finished.last
    }

    /// The file of the ghost that this kept run was copied from, if nobody has changed anything: it is still the drive of whoever drove that one.
    pub fn same_drive_as(&self, number: u32) -> Option<&Arc<[u8]>> {
        self.same_drive.get(&number)
    }

    /// Whether a program has driven this ghost, or has put it together.
    pub fn is_by_program(&self, number: u32) -> bool {
        self.by_program.contains(&number)
    }

    /// Whether the person wants that. It may not be possible.
    pub fn wants_finished_stored(&self) -> bool {
        !self.finished.by_hand
    }

    /// What has become of the drive whose finish is at the wheel. `None`: nobody has crossed it, or it is not handed over yet.
    pub fn at_finish(&self) -> Option<&AtFinish> {
        let w = self.drive.wheel()?;
        let is_there = w.is_handed && w.finish_raw().is_some();
        self.finished.at_the_wheel.as_ref().filter(|_| is_there)
    }

    /// How many the host has not been told of yet.
    pub(crate) fn finished_only_here(&self) -> usize {
        let new = self.finished.waiting.iter().filter(|(_, told)| !told);
        new.count()
    }
}

impl Session {
    /// The host stores finished drives by itself, or cannot. To be told again whenever that changes.
    pub fn store_finished(&mut self, can: bool) {
        self.state_mut().finished.can = can;
    }

    /// Whether nothing may be left behind when the window goes ([`crate::Studio::before_it_goes`]): the host does not know yet whether the person wants
    /// anything to be stored.
    pub fn leaves_no_notes(&mut self, yes: bool) {
        self.state_mut().finished.no_notes = yes;
    }

    pub(crate) fn may_leave_notes(&self) -> bool {
        let f = &self.state().finished;
        f.can && !f.no_notes
    }

    /// Whether the person wants finished drives to be stored by themselves.
    pub fn want_finished_stored(&mut self, yes: bool) {
        let s = self.state_mut();
        if s.finished.by_hand == yes {
            s.finished.by_hand = !yes;
            s.revision += 1;
        }
    }

    /// The finished drive at the wheel, as it is now, if it is to be stored by itself and is not yet on its way. The one place where that begins.
    pub fn hand_over(&mut self) {
        if !self.state().stores_finished() {
            return;
        }
        let Some(new) = self.finished(false) else {
            return;
        };
        self.note_best_before();
        let id = self.hold(new);
        let s = self.state_mut();
        s.finished.at_the_wheel = Some(AtFinish {
            id,
            name: None,
            fate: Fate::Waits,
        });
        if let Driving::At(w) = &mut s.drive {
            w.is_handed = true;
        }
        s.revision += 1;
    }

    /// Holds one more, however many there are.
    pub(crate) fn wait_to_be_written(&mut self, new: LastDrive) {
        self.state_mut().finished.waiting.push((new, false));
    }

    /// The finished drives that the host has not been told of yet, the oldest first. They stay here until they are written.
    pub fn take_finished(&mut self) -> Vec<LastDrive> {
        let all = self.state_mut().finished.waiting.iter_mut();
        let new = all.filter(|(_, told)| !told).map(|(d, told)| {
            *told = true;
            d.clone()
        });
        new.collect()
    }

    /// This one is written, or the person has decided about it.
    pub fn finished_is_safe(&mut self, id: u64) {
        let s = self.state_mut();
        s.finished.waiting.retain(|(d, _)| d.id() != id);
    }

    /// All that are not written yet, for a host whose window goes this very moment.
    pub fn finished_not_written(&self) -> impl Iterator<Item = &LastDrive> {
        self.state().finished.waiting.iter().map(|(d, _)| d)
    }

    /// One that another window had not written when it went. Whether it is one: whole, with its buttons and a finish.
    pub fn found_finished(&mut self, track: TrackSource, file: &[u8]) -> bool {
        let Ok(ghost) = Ghost::decode(file) else {
            return false;
        };
        let Extra::Good(block) = read_extra(file, &ghost) else {
            return false;
        };
        let finish = ghost
            .splits()
            .iter()
            .find(|s| s.point == SplitPoint::Finish)
            .and_then(|s| i32::try_from(s.time_raw).ok());
        let Some(time) = finish else { return false };
        let mut new = LastDrive::found(track, time, file.into());
        if track.kind == TrackKind::Platform {
            new.retries = Some(block.respawns);
        }
        let new = self.numbered(new);
        self.state_mut().finished.found.insert(new.id);
        self.wait_to_be_written(new);
        true
    }

    /// Whether it was [`Session::found_finished`].
    pub fn was_found(&self, id: u64) -> bool {
        self.state().finished.found.contains(&id)
    }

    /// How many the host has not been told of yet.
    pub fn finished_untold(&self) -> usize {
        self.state().finished_only_here()
    }

    /// The host cannot do anything with this one: it is offered like those that are kept by a click.
    pub fn offer_finished(&mut self, id: u64) {
        let s = self.state_mut();
        let Some(at) = s.finished.waiting.iter().position(|(d, _)| d.id() == id) else {
            return;
        };
        let (d, _) = s.finished.waiting.remove(at);
        crate::kept::hold(&mut s.last, &mut s.earlier, d);
    }

    /// What the next drive is called.
    pub fn next_drive(&self) -> String {
        format!("{}{}", crate::kept::DRIVE, self.next_name())
    }

    /// What the host has made of a finished drive.
    pub fn tell_finish(&mut self, id: u64, name: &str, fate: Fate) {
        let s = self.state_mut();
        let Some(at) = s.finished.at_the_wheel.as_mut().filter(|a| a.id == id) else {
            return;
        };
        if at.fate != fate || at.name.as_deref() != Some(name) {
            (at.name, at.fate) = (Some(name.into()), fate);
            s.revision += 1;
        }
    }

    /// A ghost that the host has brought out of its storage is not wanted on its track any more, where newer ones are: it is as if it had never been
    /// brought. **No step, and nobody has removed it.** Only one goes that nobody looks at or compares with, and that no step is about but having switched it
    /// on or off, so that undo never misses it. Whether it has gone.
    pub fn send_back(&mut self, number: u32) -> bool {
        let s = self.state();
        let key = GhostKey::Number(number);
        let is_looked_at = s.stage.followed == key
            || s.focus().is_some_and(|(k, _)| k == key)
            || s.stage.timeline == Some(key)
            || s.stage.selected.contains(&key)
            || s.compared == Some(key)
            || s.is_my_best(key);
        let is_free = s.brought.contains(&number)
            && s.doc.file(number).is_some()
            && !s.drive.is_on()
            && !is_looked_at
            && !s.doc.runs().any(|(_, r)| r.of == number)
            && !self.history().is_about_more_than_a_tick(number);
        if !is_free {
            return false;
        }
        let parts: Vec<Part> = s.doc.parts_of(number).collect();
        // To have ticked it is no reason to stay. That step has nothing to do any more.
        self.forget_steps_of(number);
        let gone = self.past_locks(|s| {
            s.edit_at_start("Ghosts", |cx| {
                parts.iter().for_each(|p| cx.set(*p, None));
                Ok(())
            })
        });
        if gone.is_err() {
            return false;
        }
        let s = self.state_mut();
        s.brought.remove(&number);
        s.stored.remove(&number);
        s.unsaved.remove(&number);
        s.checks.remove(&number);
        true
    }
}

impl LastDrive {
    /// Its file: a ghost with its buttons.
    pub fn file(&self) -> &Arc<[u8]> {
        &self.file
    }

    fn found(track: TrackSource, time_raw: i32, file: Arc<[u8]>) -> Self {
        Self {
            track,
            time_raw: Some(time_raw),
            retries: None,
            won: None::<Grade>,
            was: None,
            skin: 0,
            declined: false,
            id: 0,
            file,
        }
    }
}
