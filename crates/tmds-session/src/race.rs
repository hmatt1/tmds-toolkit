//! The ghosts of the open track as a list, each by its name, and what is worked out of a recording once
//! (`docs/formats/ghosts.md`).

use std::sync::{Arc, OnceLock};

use tmds_core::ghosts::{
    Ghost, Medal, Split, SplitPoint, StreamEnd, TICK, TrackRun, ghost_skins, split_difference,
};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{Chase1Params, HudTime, Track, TrackKind, TrackSource, fx};
use tmds_sim::{MAX_TRIGGERS, World};

use crate::cameras::Cameras;
use crate::document::{Document, Whose};
use crate::drive::COUNTDOWN;
use crate::error::Error;
use crate::jobs::JobId;
use crate::names::GhostKey;

/// Ticks between a ghost's clock and its car worth a note: a sixth of a second.
const NOTABLE_TICKS: i64 = 10;

/// Where a recording comes from: what is said about its oddities depends on that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// One of the game's own medal ghosts.
    Game,
    /// A file that somebody has brought.
    Brought,
}

/// A decoded ghost and what is worked out once.
pub struct Driver {
    pub ghost: Ghost,
    /// In driving order, the finish last.
    pub splits: Vec<Split>,
    pub notes: Vec<String>,
    /// Of a run, which is driven here: how often X put its car back. Of a file see [`crate::State::retries_of`].
    pub retries: Option<u32>,
    /// The recording ends a little before its own time, but its car has crossed the finish line (ghosts.md §7.3).
    short: bool,
    /// The distance driven up to each record, for wheels that roll.
    distances: OnceLock<Vec<f64>>,
}

impl Driver {
    /// One of the game's own. `run`: the ghost's path through its track's checkpoints, if it is known.
    pub fn new(ghost: Ghost, run: Option<&TrackRun>) -> Self {
        Self::from(ghost, run, Origin::Game)
    }

    pub fn from(ghost: Ghost, run: Option<&TrackRun>, origin: Origin) -> Self {
        let crosses = run.is_some_and(|r| r.finish().is_some());
        Self {
            splits: ghost.splits(),
            notes: notes(&ghost, run, origin),
            retries: None,
            short: ghost.finish_record().is_some() && !ghost.reaches_finish_time() && crosses,
            ghost,
            distances: OnceLock::new(),
        }
    }

    /// Decodes nothing: `ghost` is decoded already.
    ///
    /// # Errors
    /// The ghost is of another track.
    pub fn on_track(ghost: Ghost, track: &Track, origin: Origin) -> Result<Self, String> {
        let ghost = ghost.with_track(track).map_err(|e| e.to_string())?;
        let run = tmds_core::ghosts::run_track(&ghost, track).ok();
        Ok(Self::from(ghost, run.as_ref(), origin))
    }

    /// Its race time; `None` if it has not finished, which the game writes as 0.
    pub fn time_raw(&self) -> Option<u32> {
        Some(self.ghost.header().finish_time).filter(|t| *t != 0)
    }

    /// The clock time a split is passed at in this recording.
    pub fn tick_of(&self, s: &Split) -> f64 {
        let ticks = f64::from(s.time_raw / TICK as u32);
        if self.short {
            ticks.min(self.ghost.last_tick())
        } else {
            ticks
        }
    }

    fn distances(&self) -> &[f64] {
        self.distances.get_or_init(|| self.ghost.distances_u())
    }

    /// The length of the whole way (u).
    pub fn length(&self) -> f64 {
        self.distances().last().copied().unwrap_or(0.0)
    }

    /// The distance driven at a clock time.
    pub(crate) fn distance(&self, ticks: f64) -> f64 {
        let all = self.distances();
        let Some(i) = self.ghost.shown_record(ticks) else {
            return 0.0;
        };
        let here = all[i];
        let next = all.get(i + 1).copied().unwrap_or(here);
        here + (next - here) * (ticks - i as f64).clamp(0.0, 1.0)
    }

    /// How many places where its time is taken are behind it at a clock time, and whether the finish is.
    pub(crate) fn passed_at(&self, ticks: f64) -> (usize, bool) {
        let passed = self.splits.iter().filter(|s| self.tick_of(s) <= ticks);
        let count = passed.clone().count();
        (
            count,
            passed.into_iter().any(|s| s.point == SplitPoint::Finish),
        )
    }

    /// How far along this one's way somebody has got who has passed so many places where the time is taken, or the finish, and is at `at`. It is looked for
    /// behind the last of them and before the next, so a shortcut past a checkpoint gains nothing.
    pub(crate) fn progress_of(&self, (passed, finished): (usize, bool), at: [i32; 3]) -> f64 {
        let place = |n: usize| self.splits.get(n).map(|s| self.tick_of(s));
        let next = place(passed).unwrap_or_else(|| self.ghost.last_tick());
        if finished {
            return self.distance(self.splits.last().map_or(next, |s| self.tick_of(s)));
        }
        let behind = passed.checked_sub(1).and_then(place).unwrap_or(0.0);
        self.nearest_distance(at, behind, next)
    }

    /// How far along its way the nearest place to `at` is, in u, among what it drives between two clock times.
    pub(crate) fn nearest_distance(&self, at: [i32; 3], from: f64, to: f64) -> f64 {
        let (all, records) = (self.distances(), self.ghost.records());
        let Some(last) = records.len().checked_sub(1) else {
            return 0.0;
        };
        let index = |ticks: f64| (ticks.max(0.0) as usize).min(last);
        let place = |i: usize| records[i].position().map(fx::to_f64);
        let at = at.map(fx::to_f64);
        let (from, to) = (index(from), index(to));
        let mut best = (f64::MAX, all[from]);
        for i in from..=to.max(from) {
            // On the way from this record to the next one.
            let next = (i + 1).min(to.max(from));
            let (a, b) = (place(i), place(next));
            let way = [0, 1, 2].map(|k| b[k] - a[k]);
            let long: f64 = way.iter().map(|v| v * v).sum();
            let along: f64 = (0..3).map(|k| way[k] * (at[k] - a[k])).sum();
            let share = if long > 0.0 {
                (along / long).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let apart = |k: usize| (a[k] + way[k] * share - at[k]).powi(2);
            let apart = apart(0) + apart(1) + apart(2);
            if apart < best.0 {
                best = (apart, all[i] + (all[next] - all[i]) * share);
            }
        }
        best.1
    }

    /// What the player's HUD would show for it at a clock time.
    pub fn live(&self, ticks: f64) -> Live {
        let g = &self.ghost;
        let ended = ticks >= g.last_tick();
        let raw = if ended && self.short {
            // Across the line: the official time, though the recording stops just before it.
            i32::try_from(g.header().finish_time).unwrap_or(i32::MAX)
        } else {
            g.race_time_raw(ticks)
        };
        let passed = self
            .splits
            .iter()
            .take_while(|s| i64::from(s.time_raw) <= i64::from(raw))
            .count();
        let done = &self.splits[..passed];
        let laps = g.header().lap_count.max(1);
        let ends = done
            .iter()
            .filter(|s| matches!(s.point, SplitPoint::LapEnd { .. }));
        let record = g.shown_record(ticks).unwrap_or(0);
        Live {
            clock: HudTime::from_raw(raw),
            raw,
            // Where the recording ends the car stands still, whatever its last step was.
            kmh: g.speed_kmh(record).filter(|_| !ended).unwrap_or(0),
            lap: ((ends.count() as u32 + 1).min(laps), laps),
            passed,
            finished: done.iter().any(|s| s.point == SplitPoint::Finish),
            ended,
        }
    }
}

/// What a visitor should know about a ghost that is not as it should be, in plain words.
fn notes(g: &Ghost, run: Option<&TrackRun>, origin: Origin) -> Vec<String> {
    let seconds = |ticks: f64| ticks * f64::from(TICK) / 4096.0;
    let is_games = origin == Origin::Game;
    let mut out = Vec::new();
    if matches!(g.end(), StreamEnd::Damaged(_)) {
        let whose = if is_games {
            " in the game's own files"
        } else {
            ""
        };
        out.push(format!(
            "This recording is damaged{whose}. It breaks off after {:.1} seconds, and in this viewer the car \
             stops there. Its times are not affected.",
            seconds(g.last_tick())
        ));
        // It never gets to the finish; how far the clock has drifted by then, the last point it passes tells.
        let ahead = run.and_then(TrackRun::clock_ahead_ticks).unwrap_or(0);
        if ahead >= NOTABLE_TICKS {
            out.push(format!(
                "Until then the clock of this recording runs ahead of its car: the car passes the last checkpoint before the \
                 break {:.1} seconds before its own time.",
                seconds(ahead as f64)
            ));
        }
        return out;
    }
    let Some(run) = run else { return out };
    if g.finish_record().is_some() && run.finish().is_none() {
        // Laps and checkpoints are as many as here, or it would not have been taken.
        out.push(
            "This car never crosses this track's finish, though it has a time. It was probably driven on another track."
                .into(),
        );
        return out;
    }
    let ahead = run
        .finish()
        .and_then(|c| c.clock_ahead_ticks())
        .unwrap_or(0);
    if ahead >= NOTABLE_TICKS {
        let same = if is_games {
            " The same happens in the game."
        } else {
            ""
        };
        out.push(format!(
            "The clock of this recording runs ahead of its car: the car crosses the finish line {:.1} seconds before its \
             own time.{same}",
            seconds(ahead as f64)
        ));
        return out;
    }
    let why = if is_games {
        "The checkpoint was probably moved after the ghost was recorded."
    } else {
        "It was probably driven on another version of this track."
    };
    for c in &run.crossings {
        let SplitPoint::Checkpoint { checkpoint, .. } = c.point else {
            continue;
        };
        let late = c.clock_ahead_ticks().unwrap_or(0);
        if late >= NOTABLE_TICKS {
            out.push(format!(
                "The time of checkpoint {} is {:.1} seconds later than the car gets there. {why}",
                checkpoint + 1,
                seconds(late as f64)
            ));
        }
    }
    out
}

/// What the player's HUD would say about a ghost at a moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Live {
    pub clock: HudTime,
    /// The clock in the game's own units.
    pub raw: i32,
    pub kmh: i32,
    /// The lap it is in, and how many there are.
    pub lap: (u32, u32),
    /// How many of [`Driver::splits`] are behind it.
    pub passed: usize,
    pub finished: bool,
    /// The recording is over: the car only stands there.
    pub ended: bool,
}

/// The name of a place where the time is taken, with the number the track's markers show.
pub fn point_name(p: SplitPoint) -> String {
    match p {
        SplitPoint::Checkpoint { checkpoint, .. } => format!("Checkpoint {}", checkpoint + 1),
        SplitPoint::LapEnd { lap } => format!("End of lap {}", lap + 1),
        SplitPoint::Finish => "Finish".into(),
    }
}

/// A split against another ghost's, as the HUD writes it: `-0:00.42` is ahead, `+0:00.42` behind.
pub fn gap(s: &Split, other: &Driver) -> Option<String> {
    let theirs = other.ghost.time_at(s.point)?;
    Some(split_difference(s.time_raw, theirs).to_string())
}

/// How far a ghost's recording has got.
#[derive(Clone)]
pub enum Recording {
    Waiting,
    Reading(JobId),
    Ready(Arc<Driver>),
    /// Why it cannot be shown.
    Failed(String),
}

impl Entry {
    fn new(key: GhostKey, usual_skin: u8) -> Self {
        Self {
            key,
            skin: usual_skin,
            usual_skin,
            offset: 0,
            recording: Recording::Waiting,
        }
    }

    /// Its own step when the race clock is at `ticks`. Before its start it is below 0, and the ghost stands at its first record.
    pub fn own_ticks(&self, ticks: f64) -> f64 {
        ticks - f64::from(self.offset)
    }
}

/// A ghost in the list of a track.
#[derive(Clone)]
pub struct Entry {
    pub key: GhostKey,
    /// The one it wears: somebody's choice, or `usual_skin`.
    pub skin: u8,
    /// By the game's rule for medals.
    pub(crate) usual_skin: u8,
    /// How many steps after the race clock it starts.
    pub offset: i32,
    pub recording: Recording,
}

/// What a car drives on: the track's collision shapes, which only the host can read out of the game.
#[derive(Clone, Default)]
pub enum Ground {
    #[default]
    Unknown,
    Wanted,
    /// The host reads its files, or a job makes it of them.
    Asked,
    Ready(World),
    Failed(String),
}

/// The ghosts of the open track: the medals, the best first, then the project's own. The list follows the document ([`Race::sync`]).
#[derive(Clone)]
pub struct Race {
    pub source: TrackSource,
    pub env: Environment,
    pub ghosts: Vec<Entry>,
    pub chase: Chase1Params,
    /// All cameras of its car. Whoever has the game's files sets them; without that only the close one is the game's.
    pub cameras: Cameras,
    /// Tells this race from every other one that was open, also from the same track opened again.
    pub serial: u64,
    pub(crate) track: Option<Arc<Track>>,
    /// Which of the three balloons the picture shows. On eight tracks they decide a collision shape.
    pub balloon: u8,
    /// The timeline begins with the countdown.
    pub(crate) countdown: bool,
    /// By balloon.
    pub(crate) grounds: [Ground; 3],
    /// The ghost whose timeline is open, if it has buttons: they begin with the countdown, and so does the race then.
    pub(crate) countdown_of: Option<GhostKey>,
    /// While somebody drives: who is on the track with them. Else everybody who is switched on.
    pub(crate) along: Option<crate::rival::Along>,
}

/// Whether a track can be driven here, as far as its name says that: races and platform tracks, the game's and those that somebody has built, and puzzles as
/// they are given (`docs/studio/more-tracks.md`).
pub fn can_drive(t: &TrackSource) -> bool {
    matches!(
        t.kind,
        TrackKind::Race | TrackKind::Platform | TrackKind::Puzzle
    )
}

impl Race {
    /// Any track that has been placed, to be driven on: one of the game, or a layout that somebody has built. **Nobody asks where a layout comes from**, a save, a
    /// file or an editor: the race is known by the layout itself ([`Track::identity`]), and so are its ghosts and the drives held for it. A layout that has been
    /// changed is another track, and the same one again is the same.
    ///
    /// The host brings it with [`crate::Studio::bring_race`], and what it is driven on with [`crate::Studio::bring_grounds`].
    ///
    /// # Errors
    /// `unavailable`, with a text for the person: `no_start`, `too_many_lines`, `too_many_alike`, or `no_race` for a kind of track that is not driven here.
    pub fn of(track: Arc<Track>, chase: Chase1Params) -> Result<Self, Error> {
        if track.start.is_none() {
            let text = "This track has no start, so there is nowhere to put the car.";
            return Err(Error::unavailable("no_start", text));
        }
        let lines = track.placement.triggers.len();
        if lines > MAX_TRIGGERS {
            let text = format!(
                "This track has {lines} checkpoints and finish lines. With more than {MAX_TRIGGERS} it can't be driven here."
            );
            return Err(Error::unavailable("too_many_lines", text));
        }
        if track.placement.has_block_without_shape() {
            let text = "More than nine blocks of one kind stand close together on this track. The game itself fails there, so it can't be driven here.";
            return Err(Error::unavailable("too_many_alike", text));
        }
        let env = track.placement.environment;
        Self::new(track.identity(), env, chase, Some(track))
            .ok_or_else(|| Error::unavailable("no_race", "This track cannot be driven here."))
    }

    /// `None` for a track that nobody can drive here. The game has ghosts for its races only; a platform track or a puzzle begins without any. Their skins are the
    /// ones the game's rule gives them.
    pub fn new(
        source: TrackSource,
        env: Environment,
        chase: Chase1Params,
        track: Option<Arc<Track>>,
    ) -> Option<Self> {
        let skins = ghost_skins(&source, None).filter(|_| source.as_custom().is_none());
        if skins.is_none() && !can_drive(&source) {
            return None;
        }
        let entry = |m: Medal| Some(Entry::new(m.into(), skins?[m.index()]));
        Some(Self {
            source,
            env,
            ghosts: Medal::ALL.into_iter().rev().filter_map(entry).collect(),
            chase,
            cameras: chase.into(),
            serial: 0,
            track,
            balloon: 0,
            countdown: false,
            grounds: Default::default(),
            countdown_of: None,
            along: None,
        })
    }

    /// Brings the list in line with the document: which of the project's ghosts belong to this track, and everybody's skin and offset. A
    /// recording that has been read stays, since it never changes.
    pub(crate) fn sync(&mut self, doc: &Document) {
        let mut own = std::collections::BTreeMap::new();
        self.ghosts.retain_mut(|e| match e.key {
            GhostKey::Medal(_) => true,
            GhostKey::Number(n) => {
                own.insert(n, e.clone());
                false
            }
        });
        for (n, track) in doc.numbers() {
            if track == self.source {
                let known = own.remove(&n);
                let e = known.unwrap_or_else(|| Entry::new(GhostKey::Number(n), 0));
                self.ghosts.push(e);
            }
        }
        for e in &mut self.ghosts {
            let whose = Whose::of(self.source, e.key);
            e.skin = doc.skin(whose).unwrap_or(e.usual_skin);
            e.offset = doc.offset(whose);
        }
        let place = |e: &Entry| doc.place(Whose::of(self.source, e.key));
        self.ghosts.sort_by_cached_key(place);
    }

    pub fn entry(&self, key: GhostKey) -> Option<&Entry> {
        self.ghosts.iter().find(|e| e.key == key)
    }

    pub(crate) fn entry_mut(&mut self, key: GhostKey) -> Option<&mut Entry> {
        self.ghosts.iter_mut().find(|e| e.key == key)
    }

    pub fn driver(&self, key: GhostKey) -> Option<&Arc<Driver>> {
        match &self.entry(key)?.recording {
            Recording::Ready(d) => Some(d),
            _ => None,
        }
    }

    /// Where its pieces stand, if that is known.
    pub fn layout(&self) -> Option<&Track> {
        self.track.as_deref()
    }

    /// Whether a ghost is switched on.
    pub fn is_on(doc: &Document, key: GhostKey) -> bool {
        match key {
            GhostKey::Medal(m) => doc.medal_shown(m),
            GhostKey::Number(n) => doc.shown(n),
        }
    }

    /// What the picture's track is driven on, if somebody has asked for it already.
    pub fn world(&self) -> Option<&World> {
        match self.grounds.get(usize::from(self.balloon))? {
            Ground::Ready(w) => Some(w),
            _ => None,
        }
    }

    /// The ghosts that are switched on, whether they can be shown or not. With somebody who drives, those that are on the track with them.
    pub fn on<'a>(&'a self, doc: &'a Document) -> impl Iterator<Item = &'a Entry> {
        self.ghosts.iter().filter(|e| self.is_there(doc, e))
    }

    fn is_there(&self, doc: &Document, e: &Entry) -> bool {
        match &self.along {
            Some(along) => along.has(e, doc),
            None => Self::is_on(doc, e.key),
        }
    }

    /// The ghosts that are on and can be shown, in the list's order.
    pub fn shown<'a>(
        &'a self,
        doc: &'a Document,
    ) -> impl Iterator<Item = (GhostKey, &'a Arc<Driver>)> {
        self.shown_entries(doc).map(|(e, d)| (e.key, d))
    }

    /// The ghost that is followed: the chosen one, or the first one shown.
    pub fn focus<'a>(
        &'a self,
        doc: &'a Document,
        followed: GhostKey,
    ) -> Option<(GhostKey, &'a Arc<Driver>)> {
        let chosen = self.shown(doc).find(|(k, _)| *k == followed);
        chosen.or_else(|| self.shown(doc).next())
    }

    /// Whether every ghost that is on can be shown, or is known not to be.
    pub fn is_ready(&self, doc: &Document) -> bool {
        let known = |e: &Entry| matches!(e.recording, Recording::Ready(_) | Recording::Failed(_));
        self.on(doc).all(known)
    }

    /// The ghosts that are on and can be shown, with where each stands in time.
    pub(crate) fn shown_entries<'a>(
        &'a self,
        doc: &'a Document,
    ) -> impl Iterator<Item = (&'a Entry, &'a Arc<Driver>)> {
        self.on(doc).filter_map(|e| match &e.recording {
            Recording::Ready(d) => Some((e, d)),
            _ => None,
        })
    }

    /// Where the timeline begins: with the first ghost that starts, or with the countdown if it is wanted, or at 0 if none of that is before
    /// it. So step 0, where the race clock starts, is always on it.
    pub fn start(&self, doc: &Document) -> f64 {
        let start = |e: &Entry| {
            let counted = self.countdown_of == Some(e.key);
            f64::from(e.offset) - if counted { COUNTDOWN as f64 } else { 0.0 }
        };
        let first = if self.countdown {
            -(COUNTDOWN as f64)
        } else {
            0.0
        };
        self.on(doc).map(start).fold(first, f64::min)
    }

    /// Where the last recording shown ends.
    pub fn end(&self, doc: &Document) -> f64 {
        self.shown_entries(doc)
            .map(|(e, d)| d.ghost.last_tick() + f64::from(e.offset))
            .fold(0.0, f64::max)
    }

    /// The next ghosts to read: the ones that are shown first, then the others, whose times are compared.
    pub fn waiting(&self, doc: &Document) -> Vec<GhostKey> {
        let others = self.ghosts.iter().filter(|e| !self.is_there(doc, e));
        self.on(doc)
            .chain(others)
            .filter(|e| matches!(e.recording, Recording::Waiting))
            .map(|e| e.key)
            .collect()
    }
}
