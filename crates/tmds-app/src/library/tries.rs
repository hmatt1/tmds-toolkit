//! How often somebody has begun on a track, over all visits (`docs/studio/hunting.md` 6). A part of `flow.rs`.
//!
//! The session counts what is begun in this window, and the library's list has what was written. **What is written is always added,** never set, so that two
//! windows count together. It goes along with the next finished drive, when somebody leaves the wheel or the window, and at the latest after a minute. With
//! the library's box unticked nothing is written, and the count ends with the window.

use std::collections::BTreeMap;

use tmds_core::tracks::TrackSource;

use super::*;
use crate::library::index::Edit;

/// So long a try waits at most.
const A_MINUTE: Duration = Duration::from_secs(60);

pub struct Tries {
    /// Those of this window that are on the list.
    written: BTreeMap<TrackSource, u32>,
    /// These are on their way there.
    on_the_way: Option<Vec<(TrackSource, u32)>>,
    /// Since when there are some that nobody has written yet, or since the last time that it could not be done.
    since: Option<Instant>,
    has_failed: bool,
    pub at_the_latest: Duration,
}

impl Default for Tries {
    fn default() -> Self {
        Self {
            written: BTreeMap::new(),
            on_the_way: None,
            since: None,
            has_failed: false,
            at_the_latest: A_MINUTE,
        }
    }
}

impl TmdsApp {
    /// In every frame, behind the finished drives.
    pub(super) fn follow_tries(&mut self, ctx: &egui::Context) {
        self.tell_tries();
        if self.tries_to_write().is_empty() {
            self.desk.tries.since = None;
            return;
        }
        let is_driving = self.host.studio().read().drive.is_on();
        let now = Instant::now();
        let tries = &mut self.desk.tries;
        let since = *tries.since.get_or_insert(now);
        let left = tries
            .at_the_latest
            .saturating_sub(now.duration_since(since));
        let is_a_good_moment = !is_driving || self.desk.hunt.is_busy();
        if left.is_zero() || is_a_good_moment && !tries.has_failed {
            self.write_tries();
        } else {
            // Whoever has paused has no other picture.
            ctx.request_repaint_after(left);
        }
    }

    /// Now, if they can be written at all.
    pub(super) fn write_tries(&mut self) {
        let is_known = self.desk.library.keeps_new();
        if !is_known || self.desk.tries.on_the_way.is_some() {
            return;
        }
        let new = self.tries_to_write();
        if new.is_empty() {
            return;
        }
        let all = new.iter().map(|(track, n)| (track.name(), *n)).collect();
        self.desk.tries.on_the_way = Some(new);
        self.desk.library.change(Edit::Tries(all), None);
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

    pub(super) fn has_written_tries(&mut self, answer: Answer<()>) {
        let tries = &mut self.desk.tries;
        let new = tries.on_the_way.take().unwrap_or_default();
        tries.has_failed = answer.is_err();
        // What has come since waits for its own time, and what could not be written is tried again after that long.
        tries.since = None;
        if answer.is_ok() {
            for (track, n) in new {
                *tries.written.entry(track).or_default() += n;
            }
        }
    }
}
