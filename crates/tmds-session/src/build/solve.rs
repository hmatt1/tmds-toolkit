//! Solutions of puzzles (`docs/studio/more-tracks.md` 3): tracks of the builder that have the blocks of a puzzle, its stock and its goals.
//!
//! What makes one is two fields of its file, `kind` and `solves`. **Whether it is one [`Puzzle::left`] says**, never the file: after each change, and when it
//! is read.

use std::sync::Arc;

use serde::Serialize;
use serde_json::{Map, Value as Json, json};
use tmds_core::build::{Block, End, Layout, NotThis, Offer, Puzzle};
use tmds_core::custom::Missing;
use tmds_core::tracks::{CustomSource, Stock, TrackKind, TrackSource};

use super::commands::{cannot, change, free_name, kit};
use super::{BestTime, BlockKit, BuiltTrack, LAPS, Record, block_name, file, track_key};
use crate::commands::{Around, BuildClear, BuildSolve, Done, Edit};
use crate::document::EditCx;
use crate::error::{Error, Kind};
use crate::history::{By, Caller};
use crate::names::track_title;
use crate::own::clean_name;
use crate::session::Session;

const SOLVES: &str = "solves";

/// What the file of a solution says besides its blocks.
fn rest_of(puzzle: &Puzzle) -> Map<String, Json> {
    let all = [
        ("kind", file::kind_name(TrackKind::Puzzle)),
        (SOLVES, &puzzle.source.name()),
        ("time_of_day", file::time_word(puzzle.time_of_day)),
    ];
    all.map(|(k, v)| (k.to_owned(), v.into()))
        .into_iter()
        .collect()
}

impl Record {
    /// The puzzle that it is a solution of, finished or not.
    pub fn solves(&self) -> Option<TrackSource> {
        let kind = self.rest.get("kind").and_then(Json::as_str);
        kind.filter(|k| *k == file::kind_name(TrackKind::Puzzle))?;
        let of = TrackSource::parse(self.rest.get(SOLVES)?.as_str()?)?;
        of.puzzle().filter(|p| *p == of)
    }

    /// By which rules somebody drives on it.
    pub fn kind(&self) -> TrackKind {
        if self.solves().is_some() {
            TrackKind::Puzzle
        } else if self.is_platform() {
            TrackKind::Platform
        } else {
            TrackKind::Race
        }
    }

    /// Why a file that says it is a solution is none. It is a track of one's own then.
    pub fn no_solution(&self) -> Option<&str> {
        self.no_solution.as_deref()
    }
}

/// `given`, `used_up` and so on, for a script and for a person.
fn not_this(puzzle: &Puzzle, why: NotThis) -> Error {
    let env = puzzle.environment;
    let title = track_title(&puzzle.source);
    let block = |id: u8| block_name(env, id);
    let (word, text) = match why {
        NotThis::Environment => ("environment", format!("{title} is in another environment")),
        NotThis::Given(_) => (
            "given",
            "this block belongs to the puzzle: it stays where it is".to_owned(),
        ),
        NotThis::NotInStock(id) => (
            "not_in_stock",
            format!("{title} has no block {} to build with", block(id)),
        ),
        NotThis::TooMany(id) => (
            "used_up",
            format!("{title} gives no more blocks {}", block(id)),
        ),
        NotThis::CannotStand { why, .. } => return cannot(why),
        NotThis::OnesOwn(_) => (
            "own_blocks",
            format!("{title} is solved with the game's blocks"),
        ),
        NotThis::OnGiven(_) => (
            "on_given",
            "it can't stand on a block that belongs to the puzzle".to_owned(),
        ),
        // Nothing that is built here comes to that: only a file from elsewhere has it.
        NotThis::InEachOther(_) => ("occupied", "two blocks stand in each other".to_owned()),
    };
    Error::invalid(text).with("why", word)
}

impl BlockKit {
    /// With the game's puzzles, to solve them ([`tmds_core::tracks::TrackLibrary::puzzles`]).
    pub fn with_puzzles(self, all: Vec<Puzzle>) -> Self {
        let all = all.into_iter().map(|p| (p.source, Arc::new(p)));
        Self {
            puzzles: all.collect(),
            ..self
        }
    }

    /// A puzzle of the open game, by its own name or that of a solution.
    pub fn puzzle(&self, of: TrackSource) -> Option<&Arc<Puzzle>> {
        self.puzzles.get(&of.puzzle()?)
    }

    fn needs_puzzle(&self, of: TrackSource) -> Result<&Arc<Puzzle>, Error> {
        let text = "the open game has no such puzzle: they are puz/practice/0 to puz/extreme/2";
        let none = || Error::new(Kind::NotFound, text).with("field", "puzzle");
        self.puzzle(of).ok_or_else(none)
    }

    /// The puzzle that a track is a solution of. `None`: it is a track of one's own.
    ///
    /// # Errors
    /// The open game does not have it.
    pub fn puzzle_of(&self, record: &Record) -> Result<Option<&Arc<Puzzle>>, Error> {
        record.solves().map(|of| self.needs_puzzle(of)).transpose()
    }

    /// Whether it still is a solution.
    ///
    /// # Errors
    /// What speaks against it.
    pub(super) fn is_solution(&self, puzzle: &Puzzle, layout: &Layout) -> Result<(), Error> {
        let left = puzzle.left(&self.rules(), layout);
        left.map(drop).map_err(|why| not_this(puzzle, why))
    }

    /// Whether somebody may take a block away: not one that belongs to the puzzle.
    ///
    /// # Errors
    /// `why`: `given`.
    pub fn may_take(&self, puzzle: Option<&Puzzle>, place: usize) -> Result<(), Error> {
        match puzzle.filter(|p| p.is_given(place)) {
            Some(p) => Err(not_this(p, NotThis::Given(place))),
            None => Ok(()),
        }
    }

    /// [`BlockKit::put`], in a puzzle by its rules, as the game has them: nothing on a given block or in its pillars, and of the stock only what is left.
    ///
    /// # Errors
    /// Those of [`BlockKit::put`], and `why`: `given`, `on_given`, `not_in_stock`, `used_up`.
    pub fn put_in(
        &self,
        puzzle: Option<&Puzzle>,
        layout: &Layout,
        block: Block,
        moved: Option<usize>,
        replace: bool,
    ) -> Result<(Layout, Vec<Block>), Error> {
        if let Some(p) = puzzle {
            let no = |why| Err(not_this(p, why));
            if let Some(place) = moved {
                self.may_take(puzzle, place)?;
            } else {
                // The game's bar gives none at 0, also if the block would take the place of another one of its kind.
                let left = p.left(&self.rules(), layout);
                let left = left.map_err(|why| not_this(p, why))?;
                match left.iter().find(|s| s.id == block.id) {
                    None => return no(NotThis::NotInStock(block.id)),
                    Some(s) if s.count == 0 => return no(NotThis::TooMany(block.id)),
                    Some(_) => {}
                }
            }
            if !p.is_clear_of_given(&self.rules(), block).map_err(cannot)? {
                return no(NotThis::OnGiven(layout.len()));
            }
        }
        self.put(layout, block, moved, replace)
    }

    /// [`BlockKit::offers`], in a puzzle only what is left and can stand there.
    pub fn offers_in(
        &self,
        puzzle: Option<&Puzzle>,
        layout: &Layout,
        end: &End,
    ) -> Option<Vec<Offer>> {
        let mut all = self.offers(layout, end)?;
        let Some(p) = puzzle else { return Some(all) };
        let left = p.left(&self.rules(), layout).unwrap_or_default();
        all.retain_mut(|o| {
            let is_left = left.iter().any(|s| s.id == o.id && s.count > 0);
            let clear = |b: &Block| p.is_clear_of_given(&self.rules(), *b) == Ok(true);
            o.ways.retain(|b| is_left && clear(b));
            !o.ways.is_empty()
        });
        Some(all)
    }

    /// Which track it is for whoever drives on it: the name that the open race has, and ghosts that are driven there. A solution with nothing placed is the
    /// puzzle itself ([`tmds_core::tracks::TrackLibrary::solution`]).
    pub fn source(&self, of: &BuiltTrack, record: &Record) -> TrackSource {
        let print = self.fingerprint(of);
        let own = || {
            let env = of.layout.environment();
            TrackSource::custom(CustomSource::Layout(print), env, record.is_platform())
        };
        let Some(puzzle) = record.solves() else {
            return own();
        };
        let given = self.puzzle(puzzle).map(|p| p.given.len());
        if given == Some(of.layout.len()) {
            return puzzle;
        }
        puzzle.solved_by(print).unwrap_or_else(own)
    }

    /// What it still needs: nothing in a puzzle, where the start, the finish and every checkpoint stand there already and some have no checkpoint.
    pub fn missing_in(&self, of: &BuiltTrack, record: &Record) -> Vec<Missing> {
        match record.solves() {
            Some(_) => Vec::new(),
            None => self.missing(of),
        }
    }

    /// Looks at a track that has just been read. One that says it is a solution and is none becomes a track of one's own, and says why: with its blocks anybody
    /// can go on, but by other rules.
    pub(crate) fn settle(&self, track: &mut BuiltTrack, record: &mut Record) {
        let says = record.rest.get("kind").and_then(Json::as_str);
        if says != Some(file::kind_name(TrackKind::Puzzle)) {
            return;
        }
        let why = match self.puzzle_of(record) {
            Ok(Some(p)) => self.is_solution(p, &track.layout),
            Ok(None) => Err(Error::invalid("it does not say which puzzle it is for")),
            Err(e) => Err(e),
        };
        let Err(why) = why else {
            // A puzzle has one lap, whatever the file says.
            track.laps = 1;
            return;
        };
        record.no_solution = Some(why.to_string());
        let race = file::kind_name(TrackKind::Race).into();
        record.rest.insert("kind".to_owned(), race);
        if let Some(of) = record.rest.remove(SOLVES) {
            let hint = record.rest.entry("begun_from").or_insert(Json::Null);
            if hint.is_null() {
                *hint = json!({ "track": of });
            }
        }
        track.laps = track.laps.clamp(LAPS.0, LAPS.1);
    }
}

/// How a solution stands, in `build.get`.
#[derive(Serialize)]
pub struct Solving {
    /// The puzzle, like `puz/easy/0`.
    pub track: String,
    /// So many blocks of `list`, the first ones, belong to the puzzle.
    pub given: usize,
    pub to_build_with: Vec<Json>,
    /// What the best time wins, if it was driven in one go.
    pub medal: Option<&'static str>,
}

/// What a time wins in a puzzle: it has to be less than the goal. Only one that was driven in one go counts.
pub fn medal_of(puzzle: &Puzzle, best: &BestTime) -> Option<&'static str> {
    let [bronze, silver, gold, _] = crate::score::goals(puzzle.medals);
    let goals = [(gold, "gold"), (silver, "silver"), (bronze, "bronze")];
    let won = |goal: Option<u32>| goal.is_some_and(|g| best.time_raw < g);
    let mut won = goals.into_iter().filter(|(goal, _)| won(*goal));
    won.next().filter(|_| best.is_one_go()).map(|(_, m)| m)
}

impl Solving {
    pub(super) fn of(kit: &BlockKit, t: &BuiltTrack, record: &Record) -> Option<Self> {
        let puzzle = kit.puzzle(record.solves()?)?;
        let left = puzzle.left(&kit.rules(), &t.layout).unwrap_or_default();
        let one = |(all, left): (&Stock, &Stock)| json!({ "block": block_name(puzzle.environment, all.id), "left": left.count, "of": all.count });
        Some(Self {
            track: puzzle.source.name(),
            given: puzzle.given.len(),
            to_build_with: puzzle.stock.iter().zip(&left).map(one).collect(),
            medal: (record.best(kit.fingerprint(t))).and_then(|b| medal_of(puzzle, b)),
        })
    }
}

/// A solution to work on.
#[derive(Serialize)]
pub struct Solution {
    pub track: String,
    /// It was made just now. Otherwise it is the one that was there.
    pub is_new: bool,
}

impl BuildSolve {
    pub(crate) fn run(self, s: &mut Session, by: By) -> Result<Solution, Error> {
        let state = s.state();
        let puzzle = Arc::clone(kit(&state.building)?.needs_puzzle(self.puzzle.0)?);
        let of = Some(puzzle.source);
        // The one that was changed last, if there are several.
        let theirs = |r: &Record| match by.who {
            Caller::Person | Caller::Start => r.made_by.is_none_or(|w| w == by.who),
            Caller::Connection(_) => r.may_change(by.who),
        };
        let all = state.doc.all_built().filter_map(|(n, _)| {
            let record = state.building.record(n)?;
            (record.solves() == of && theirs(record)).then_some((record.changed, n))
        });
        let (track, is_new) = match all.max() {
            Some((_, number)) => {
                if self.open {
                    s.state_mut().building.open = Some(number);
                }
                (track_key(number), false)
            }
            None => {
                let wanted = format!("{}, my solution", track_title(&puzzle.source));
                let name = match &self.name {
                    Some(n) => clean_name(n).map_err(|e| e.with("field", "name"))?,
                    None => free_name(&state.doc, &wanted),
                };
                let track = BuiltTrack {
                    name,
                    layout: puzzle.begin(),
                    laps: 1,
                };
                let made = s.made_track(track, rest_of(&puzzle), by, self.open)?;
                (made.track, true)
            }
        };
        Ok(Solution { track, is_new })
    }
}

impl Edit for BuildClear {
    type Out = Done;

    fn words(&self) -> String {
        "Take all blocks away".to_owned()
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        change(cx, around, self.track, |kit, record, t| {
            t.layout = match kit.puzzle_of(record)? {
                Some(puzzle) => puzzle.begin(),
                None => Layout::new(t.layout.environment()),
            };
            Ok(())
        })?;
        Ok(Done {})
    }
}
