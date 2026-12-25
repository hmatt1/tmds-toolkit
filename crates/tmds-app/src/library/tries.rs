//! How often somebody has begun on a track, over all visits (`docs/studio/hunting.md` 6). A part of `flow.rs`.
//!
//! The session counts what is begun in this window, and the library's list has what was written. **What is written is always added,** never set, so that two
//! windows count together.
//!
//! **Never in the middle of a bend.** They are written along with the next finished drive, when somebody pauses, leaves the wheel or closes the window, and when
//! the page is hidden; whoever begins again and again has them written at a restart, once a minute at most. Only after five minutes without any of
//! that it happens underway.
//!
//! With the library's box unticked nothing is written, and the count ends with the window. If somebody ticks it before that, what this window has counted is
//! written as well, as with everything else that waits for the box.

use std::collections::BTreeMap;

use tmds_core::tracks::TrackSource;

use super::*;
use crate::library::index::Edit;

/// So long tries wait before a restart is reason enough: not every one of twenty in a minute.
const A_MINUTE: Duration = Duration::from_secs(60);
/// So long they wait at most, also underway.
const AT_THE_LATEST: Duration = Duration::from_secs(300);

pub struct Tries {
    /// Those of this window that are on the list.
    written: BTreeMap<TrackSource, u32>,
    /// Some are on their way there.
    on_the_way: bool,
    /// Since when there are some that nobody has written yet, or since the last time that it could not be done.
    since: Option<Instant>,
    has_failed: bool,
    pub at_a_restart: Duration,
    pub at_the_latest: Duration,
    /// What the page sends by itself if it is hidden: then no picture comes any more, and nobody is here to do it.
    #[cfg(target_arch = "wasm32")]
    given: Vec<(TrackSource, u32)>,
}

impl Default for Tries {
    fn default() -> Self {
        Self {
            written: BTreeMap::new(),
            on_the_way: false,
            since: None,
            has_failed: false,
            at_a_restart: A_MINUTE,
            at_the_latest: AT_THE_LATEST,
            #[cfg(target_arch = "wasm32")]
            given: Vec::new(),
        }
    }
}

/// How often to look again at least, where nothing else moves.
const SOON: Duration = Duration::from_secs(1);

fn by_name(all: &[(TrackSource, u32)]) -> Vec<(String, u32)> {
    all.iter().map(|(track, n)| (track.name(), *n)).collect()
}

impl TmdsApp {
    /// In every frame, behind the finished drives.
    pub(super) fn follow_tries(&mut self, ctx: &egui::Context) {
        self.tell_tries();
        #[cfg(target_arch = "wasm32")]
        self.give_tries_to_the_page();
        if self.tries_to_write().is_empty() {
            self.desk.tries.since = None;
            return;
        }
        let (stands, is_before_the_start) = {
            let studio = self.host.studio();
            let s = studio.read();
            let w = s.drive.wheel();
            (
                w.is_none_or(|w| !w.is_running()),
                w.is_none_or(|w| w.step_now() <= 0),
            )
        };
        let is_with_a_drive = self.desk.hunt.is_busy();
        let now = Instant::now();
        let tries = &mut self.desk.tries;
        let waited = now.duration_since(*tries.since.get_or_insert(now));
        let is_due = waited >= tries.at_a_restart;
        let goes = match (stands, is_before_the_start) {
            // What could not be written is not tried in every picture.
            _ if tries.has_failed => is_due && (stands || is_before_the_start),
            (true, _) => true,
            (_, true) => is_due,
            _ => is_with_a_drive,
        };
        if goes || waited >= tries.at_the_latest {
            self.write_tries();
        } else {
            // Whoever has paused has no other picture.
            ctx.request_repaint_after(tries.at_a_restart.saturating_sub(waited).max(SOON));
        }
    }

    /// What is there to be written now, for a page that is hidden before the next picture.
    #[cfg(target_arch = "wasm32")]
    fn give_tries_to_the_page(&mut self) {
        if self.host.goes.has_sent_tries() {
            // They are on their way, and their answer comes like any other.
            self.desk.tries.given.clear();
            self.desk.tries.on_the_way = true;
        }
        let may = self.desk.library.keeps_new() && !self.desk.tries.on_the_way;
        let new = if may {
            self.tries_to_write()
        } else {
            Vec::new()
        };
        if new == self.desk.tries.given {
            return;
        }
        let send = (!new.is_empty()).then(|| self.desk.library.sends(Edit::Tries(by_name(&new))));
        self.host.goes.send_tries(send);
        self.desk.tries.given = new;
    }

    /// Now, if they can be written at all.
    pub(super) fn write_tries(&mut self) {
        let is_known = self.desk.library.keeps_new();
        if !is_known || self.desk.tries.on_the_way {
            return;
        }
        let new = self.tries_to_write();
        if new.is_empty() {
            return;
        }
        self.desk.tries.on_the_way = true;
        #[cfg(target_arch = "wasm32")]
        {
            // The page must not send the same ones if it is hidden before the next picture.
            self.host.goes.send_tries(None);
            self.desk.tries.given.clear();
        }
        self.desk.library.change(Edit::Tries(by_name(&new)), None);
    }

    /// Something else could be stored: then those that could not be have not to wait any longer.
    pub(super) fn try_tries_again(&mut self) {
        if std::mem::take(&mut self.desk.tries.has_failed) {
            self.write_tries();
        }
    }

    fn tries_to_write(&self) -> Vec<(TrackSource, u32)> {
        let studio = self.host.studio();
        let s = studio.read();
        let written = &self.desk.tries.written;
        let new = s.tries_here().iter().map(|(track, n)| {
            let written = written.get(track).copied().unwrap_or(0);
            (*track, n.saturating_sub(written))
        });
        new.filter(|(_, n)| *n > 0).collect()
    }

    /// The session adds its own to what there is besides.
    fn tell_tries(&self) {
        let library = &self.desk.library;
        let Some(track) = self.open_race().filter(|_| !library.is_unknown()) else {
            return;
        };
        let stored = library.index().map_or(0, |i| i.tries(&track.name()));
        let written = self.desk.tries.written.get(&track).copied().unwrap_or(0);
        let stored = i64::try_from(stored).unwrap_or(i64::MAX);
        let before = stored.saturating_sub(written.into());
        self.host.shell().session().set_tries_before(track, before);
    }

    /// `new`: those that were to be written.
    pub(super) fn has_written_tries(&mut self, new: &[(String, u32)], answer: Answer<()>) {
        #[cfg(target_arch = "wasm32")]
        if self.host.goes.has_sent_tries() {
            self.desk.tries.given.clear();
        }
        // By the names of those that were counted here, whatever track it is: one that were not found would be written again and again.
        let here: Vec<TrackSource> = {
            let studio = self.host.studio();
            let s = studio.read();
            s.tries_here().keys().copied().collect()
        };
        let tries = &mut self.desk.tries;
        tries.on_the_way = false;
        tries.has_failed = answer.is_err();
        // What has come since waits for its own time, and what could not be written is tried again after that long.
        tries.since = None;
        if answer.is_ok() {
            for (track, n) in new {
                if let Some(track) = here.iter().find(|t| t.name() == *track) {
                    *tries.written.entry(*track).or_default() += n;
                }
            }
        }
    }
}
