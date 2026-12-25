//! Ghost packs that somebody has opened (`docs/studio/crowds.md`): each is put onto its track whenever that is open, until it is taken off there. So far they
//! are only open, and not stored in the library.

use std::sync::Arc;

use tmds_core::ghosts::TrackLayout;
use tmds_core::tracks::TrackSource;

use super::super::{TmdsApp, say, view_named};
use super::{Do, FIRST_VIEW, Page};
use crate::intake::OpenPack;
use crate::library::ghost::{self, race_name};
use crate::tracks::grouped;

/// Where one of them is.
struct Held {
    of: OpenPack,
    /// The race that it was put onto last, and its number there.
    there: Option<(u64, u32)>,
    /// Somebody has asked to see it on this track, which is not open yet.
    wanted: Option<TrackSource>,
}

#[derive(Default)]
pub struct Packs(Vec<Held>);

impl OpenPack {
    /// What the person has called the training, or the file without its ending.
    fn title(&self) -> String {
        let training = self.pack.common().training.name.as_deref();
        let training = training.map(tmds_session::clean_text);
        let file = || {
            let name = self.name.rsplit_once('.').map_or(&*self.name, |(n, _)| n);
            tmds_session::clean_text(name)
        };
        let name = training.filter(|n| !n.is_empty()).unwrap_or_else(file);
        match name.is_empty() {
            true => "Training".to_owned(),
            false => name.chars().take(tmds_session::MAX_NAME).collect(),
        }
    }
}

impl TmdsApp {
    /// Somebody has opened one: it goes onto its track if that is open, and else there is a button that opens it. Nobody is taken elsewhere unasked.
    pub(super) fn open_pack(&mut self, new: OpenPack) {
        say("opened a ghost pack");
        let tries = match new.pack.rows().len() {
            1 => "1 try".to_owned(),
            n => format!("{} tries", grouped(n)),
        };
        let print = new.pack.common().track.fingerprint;
        let on = new.pack.common().track.name.as_deref();
        let on = on.and_then(ghost::race);
        // The same file again is the same training, and stays as it is.
        if !self.desk.packs.0.iter().any(|h| h.of.sha1 == new.sha1) {
            self.desk.packs.0.push(Held {
                of: new,
                there: None,
                wanted: None,
            });
        }
        if self.desk.game.is_none() {
            let text = format!("This training has {tries}. Add your game to watch them.");
            return self.tell(text, None);
        }
        let is_here = self.open_print() == Some(print);
        let (text, what) = match on {
            _ if is_here => (
                format!(
                    "This training has {tries} on the open track. You find it above the ghosts, under Ghosts and lines. It is open until you close this window."
                ),
                None,
            ),
            Some(on) => (
                format!(
                    "This training has {tries} on {}. It is open until you close this window.",
                    race_name(&on)
                ),
                Some(Do::WatchTries(on)),
            ),
            None => (
                format!(
                    "This training has {tries} on a track that is not in your game. If you have that track, open it: then the tries drive there."
                ),
                None,
            ),
        };
        self.tell(text, what);
    }

    /// Shows this track of the game, and the tries on it.
    pub(super) fn watch_tries(&mut self, on: TrackSource) {
        let its = |h: &Held| {
            h.of.pack
                .common()
                .track
                .name
                .as_deref()
                .and_then(ghost::race)
        };
        for h in &mut self.desk.packs.0 {
            if its(h) == Some(on) {
                h.wanted = Some(on);
            }
        }
        let titles: Vec<&str> = self.source_views.iter().map(|v| v.title()).collect();
        self.mode = view_named(&titles, FIRST_VIEW);
        self.desk.page = Page::Views;
        if self.open_race() != Some(on) {
            for v in &mut self.source_views {
                v.open_track(on);
            }
        }
    }

    /// The layout of the open track.
    fn open_print(&self) -> Option<[u8; 20]> {
        let session = self.host.shell().session();
        let race = session.state().race.as_ref()?;
        Some(TrackLayout::of(race.layout()?).fingerprint())
    }

    /// Puts them onto their track once that is open. One that was taken off there is let go.
    pub(super) fn follow_packs(&mut self) {
        if self.desk.packs.0.is_empty() {
            return;
        }
        let Some(serial) = ({
            let session = self.host.shell().session();
            session.state().race.as_ref().map(|r| r.serial)
        }) else {
            return;
        };
        let there: Vec<u32> = {
            let session = self.host.shell().session();
            let all = session.state().crowds().iter();
            all.map(|c| c.number).collect()
        };
        self.desk.packs.0.retain(|h| match h.there {
            Some((race, number)) => race != serial || there.contains(&number),
            None => true,
        });
        let is_new = |h: &Held| h.there.is_none_or(|(race, _)| race != serial);
        if !self.desk.packs.0.iter().any(is_new) {
            return;
        }
        // Not before it has been read.
        let Some(print) = self.open_print() else {
            return;
        };
        let on = self.open_race();
        let mut is_other = false;
        for h in self.desk.packs.0.iter_mut().filter(|h| is_new(h)) {
            if h.of.pack.common().track.fingerprint != print {
                // The same name, and another layout.
                is_other |= on.is_some() && h.wanted == on;
                if h.wanted == on {
                    h.wanted = None;
                }
                continue;
            }
            h.wanted = None;
            let (title, pack) = (h.of.title(), Arc::clone(&h.of.pack));
            let opened = self.host.shell().session().open_crowd(&title, pack);
            if let Ok(number) = opened {
                h.there = Some((serial, number));
            }
        }
        if is_other {
            let text = "The tries can't be shown here: they were driven on a track with this name whose pieces are not the same as in your game.";
            self.warn(text.into(), None);
        }
    }
}
