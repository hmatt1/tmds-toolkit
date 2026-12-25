//! What the commands about crowds do: the same for the person's buttons and for programs.

use std::sync::Arc;

use serde::Serialize;
use tmds_sim::ghost::{About, write_ghost_of_program};
use tmds_sim::pack::{FINISHED, MAX_FILE, Pack, ReadError};

use super::{Crowd, CrowdBy, CrowdLook, MAX_TRIES_SHOWN, USUAL_TRIES};
use crate::commands::{
    CrowdsKeep, CrowdsList, CrowdsOpen, CrowdsRemove, CrowdsSet, Done, GhostsImport, Importing,
    within,
};
use crate::error::{Error, Kind};
use crate::history::{By, Caller};
use crate::own::{FileFrom, MAX_NAME, clean_name, clean_text};
use crate::session::Session;

/// How many of the best tries a list has, unless somebody wants more, and at most.
const BEST: u32 = 5;
const MOST_BEST: f64 = 100.0;

fn no_crowd() -> Error {
    Error::new(Kind::NotFound, "there is no such training on this track")
}

/// In seconds, as the game's clock has them.
fn seconds(raw: i32) -> f64 {
    f64::from(raw) / 4096.0
}

/// A try in words, for whoever reads a list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TryIs {
    /// Its number in the training.
    #[serde(rename = "try")]
    pub number: u32,
    pub finish_time_s: Option<f64>,
    pub finish_time_raw: Option<i32>,
    pub to_finish_m: Option<f32>,
    pub points: f32,
    pub retries: u16,
    /// Whether it can be seen now.
    pub shown: bool,
}

#[derive(Serialize)]
pub struct CrowdIs {
    pub crowd: u32,
    pub name: String,
    pub shown: bool,
    pub tries: usize,
    pub finished: usize,
    pub tries_shown: usize,
    pub tries_coming: usize,
    /// They did not come out as in the training.
    pub tries_left_out: usize,
    /// Wanted, and there is no room for them in memory.
    pub tries_without_room: usize,
    pub most: usize,
    pub part: [f64; 2],
    pub colour: CrowdBy,
    pub lines: bool,
    /// Why none can be shown.
    pub why: Option<String>,
    pub best: Vec<TryIs>,
}

#[derive(Serialize)]
pub struct CrowdsAre {
    pub crowds: Vec<CrowdIs>,
}

impl Crowd {
    /// How many of all its tries have finished.
    pub fn finished(&self) -> usize {
        let rows = self.pack.rows().iter();
        rows.filter(|r| r.end == FINISHED).count()
    }

    /// The best ones of the part that is chosen, the best one first.
    pub fn best(&self, most: usize) -> Vec<TryIs> {
        let [from, to] = self.part;
        let mut own: Vec<u32> = (from..to).collect();
        let most = most.min(own.len());
        if most == 0 {
            return Vec::new();
        }
        own.select_nth_unstable_by_key(most - 1, |i| self.rank(*i));
        own.truncate(most);
        own.sort_by_key(|i| self.rank(*i));
        let one = |i: u32| {
            let r = self.row(i);
            TryIs {
                number: r.number,
                finish_time_s: r.finish_time.map(seconds),
                finish_time_raw: r.finish_time,
                to_finish_m: r.to_finish_m,
                points: r.points,
                retries: r.respawns,
                shown: self.on && matches!(self.tries[i as usize], super::Try::Ready(_)),
            }
        };
        own.into_iter().map(one).collect()
    }

    fn is(&self, best: usize) -> CrowdIs {
        let count = self.count();
        CrowdIs {
            crowd: self.number,
            name: self.name.to_string(),
            shown: self.on,
            tries: count.all,
            finished: self.finished(),
            tries_shown: count.shown,
            tries_coming: count.coming,
            tries_left_out: count.other,
            tries_without_room: count.no_room,
            most: self.most,
            part: self.part(),
            colour: self.look.by,
            lines: self.look.lines,
            why: self.trouble().map(str::to_owned),
            best: self.best(best),
        }
    }
}

/// The number of the training that was opened.
#[derive(Serialize)]
pub struct CrowdOpened {
    pub crowd: u32,
    pub tries: usize,
}

/// Reads a pack that somebody has brought.
///
/// # Errors
/// `refused_file` or `too_large`, in words for a person.
pub fn read_pack(file: &[u8]) -> Result<Pack, Error> {
    if file.len() > MAX_FILE {
        return Err(Error::too_large("bytes in a ghost pack", MAX_FILE));
    }
    Pack::read(file).map_err(|e| {
        let (why, text) = match e {
            ReadError::NotAPack => ("not_recognised", "This is not a ghost pack.".to_owned()),
            ReadError::Damaged(why) => {
                let text = format!("This ghost pack is damaged: {why}. Try to get the file again.");
                ("damaged", text)
            }
            ReadError::Newer { .. } => {
                let text = "This ghost pack is from a newer version of the toolkit. Use that version to open it.";
                ("newer", text.to_owned())
            }
        };
        Error::new(Kind::RefusedFile, text).with("why", why)
    })
}

impl CrowdsOpen {
    pub(crate) fn run(self, s: &mut Session, _: By) -> Result<CrowdOpened, Error> {
        let name = self.name.map(|n| clean_name(&n)).transpose()?;
        let pack = read_pack(&self.from.0)?;
        let named = pack.common().training.name.as_deref().map(clean_text);
        let name = match (&name, named) {
            (Some(name), _) => name.to_string(),
            (None, Some(name)) if !name.is_empty() => name,
            _ => "Training".to_owned(),
        };
        let tries = pack.rows().len();
        let crowd = s.open_crowd(&name, Arc::new(pack))?;
        Ok(CrowdOpened { crowd, tries })
    }
}

impl CrowdsList {
    pub(crate) fn get(self, s: &Session) -> Result<CrowdsAre, Error> {
        let best = f64::from(self.best.unwrap_or(BEST));
        let best = within("best", best, (0.0, MOST_BEST)).map_err(|e| e.with("field", "best"))?;
        let crowds = s
            .state()
            .crowds()
            .iter()
            .map(|c| c.is(best as usize))
            .collect();
        Ok(CrowdsAre { crowds })
    }
}

impl CrowdsSet {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Done, Error> {
        let number = self.crowd;
        let c = s.crowd_mut(number).ok_or_else(no_crowd)?;
        let (look, part, all) = (c.look(), c.part(), c.count().all);
        // All of it is looked at before anything changes.
        if let Some(most) = self.most {
            let limits = (1.0, MAX_TRIES_SHOWN as f64);
            within("most", most.into(), limits).map_err(|e| e.with("field", "most"))?;
        }
        let new = self.part.unwrap_or(part);
        for v in new {
            within("a share of the training", v, (0.0, 1.0))
                .map_err(|e| e.with("field", "part"))?;
        }
        if new[0] > new[1] {
            let text = "the part of the training has to end after it begins";
            return Err(Error::invalid(text).with("field", "part"));
        }
        if new != part {
            s.want_part_of(number, new);
        }
        if let Some(most) = self.most {
            s.want_tries(number, most as usize);
        }
        if let Some(on) = self.shown {
            s.show_crowd(number, on);
        }
        let new = CrowdLook {
            by: self.colour.unwrap_or(look.by),
            lines: self.lines.unwrap_or(look.lines),
        };
        if new != look {
            s.dress_crowd(number, new);
        }
        // What a program chooses is for this one, and not how the person likes them.
        if by.who == Caller::Person {
            let taste = &mut s.state_mut().stage.crowds;
            taste.look.by = self.colour.unwrap_or(taste.look.by);
            taste.look.lines = self.lines.unwrap_or(taste.look.lines);
            if let Some(most) = self.most.map(|n| n as usize) {
                // All of a small one is no wish for few of a large one.
                let is_usual = most == USUAL_TRIES || most >= all && all <= USUAL_TRIES;
                taste.most = (!is_usual).then_some(most);
            }
        }
        Ok(Done {})
    }
}

impl CrowdsRemove {
    pub(crate) fn run(self, s: &mut Session, _: By) -> Result<Done, Error> {
        s.crowd_mut(self.crowd).ok_or_else(no_crowd)?;
        s.close_crowd(self.crowd);
        Ok(Done {})
    }
}

impl CrowdsKeep {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Importing, Error> {
        let c = s.crowd_mut(self.crowd).ok_or_else(no_crowd)?;
        if c.world.is_none() {
            let balloon = c.pack.common().balloon;
            s.know_world(self.crowd, balloon);
        }
        let c = s.crowd_mut(self.crowd).ok_or_else(no_crowd)?;
        let rows = c.pack.rows();
        let place = rows.binary_search_by_key(&self.number, |r| r.number);
        let Ok(place) = place else {
            let text = "this training has no such try in it: not every one is kept";
            return Err(Error::new(Kind::NotFound, text).with("field", "number"));
        };
        let world = match &c.world {
            Some(Ok(world)) => world.clone(),
            Some(Err(why)) => return Err(Error::unavailable("another_world", why.clone())),
            None => {
                let text = "the track is still being read: try again in a moment";
                return Err(Error::new(Kind::NotReady, text).with("why", "loading"));
            }
        };
        let (name, pack) = (Arc::clone(&c.name), Arc::clone(&c.pack));
        let broken = || Error::new(Kind::Internal, "this try cannot be driven");
        let mut drive = pack.drive(place, world).map_err(|_| broken())?;
        drive.advance(usize::MAX);
        if !pack.is_same(place, &drive) {
            let text = "this try does not come out as it was in the training, so it can't be kept";
            return Err(Error::unavailable("another_drive", text));
        }
        // The layout goes along if the pack has it.
        let about: About = pack.common().about.clone();
        let file = write_ghost_of_program(&drive, &about)
            .map_err(|e| Error::new(Kind::Failed, e.to_string()))?;
        let name = match self.name {
            Some(name) => name,
            None => {
                let number = format!(", try {}", self.number);
                let room = MAX_NAME - number.chars().count();
                let short: String = name.chars().take(room).collect();
                clean_text(&short) + &number
            }
        };
        let import = GhostsImport {
            name: Some(name),
            ..GhostsImport::of(FileFrom(file.into()))
        };
        s.run_start(import, by)
    }
}
