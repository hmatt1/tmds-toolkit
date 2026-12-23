//! The ghosts of the open track as a list, each by its name, and what is worked out of a recording once
//! (`docs/formats/ghosts.md`).

use std::sync::{Arc, OnceLock};

use tmds_core::ghosts::{
    Ghost, Medal, Split, SplitPoint, StreamEnd, TICK, TrackRun, ghost_skins, split_difference,
};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{Chase1Params, HudTime, Track, TrackSource};

use crate::document::{Document, Whose};
use crate::jobs::JobId;
use crate::names::GhostKey;
use crate::vec3::{length, sub};

/// Ticks between a ghost's clock and its car worth a note: a sixth of a second.
const NOTABLE_TICKS: i64 = 10;
/// How far above the car's origin, along its up direction, the driven line runs: through the middle of the car (u).
const LINE_HEIGHT: f32 = 0.5;
/// Shorter steps of the driven line are left out (u).
const LINE_STEP: f32 = 0.2;

/// A piece of a driven line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub a: [f32; 3],
    pub b: [f32; 3],
}

/// A decoded ghost and what is worked out once.
pub struct Driver {
    pub ghost: Ghost,
    /// In driving order, the finish last.
    pub splits: Vec<Split>,
    pub notes: Vec<String>,
    /// The recording ends a little before its own time, but its car has crossed the finish line (ghosts.md §7.3).
    short: bool,
    /// The distance driven up to each record, for wheels that roll.
    distances: OnceLock<Vec<f64>>,
}

impl Driver {
    /// `run`: the ghost's path through its track's checkpoints, if it is known.
    pub fn new(ghost: Ghost, run: Option<&TrackRun>) -> Self {
        Self {
            splits: ghost.splits(),
            notes: notes(&ghost, run),
            short: !ghost.reaches_finish_time() && run.is_some_and(|r| r.finish().is_some()),
            ghost,
            distances: OnceLock::new(),
        }
    }

    /// Decodes nothing: `ghost` is decoded already.
    ///
    /// # Errors
    /// The ghost is of another track.
    pub fn on_track(ghost: Ghost, track: &Track) -> Result<Self, String> {
        let ghost = ghost.with_track(track).map_err(|e| e.to_string())?;
        let run = tmds_core::ghosts::run_track(&ghost, track).ok();
        Ok(Self::new(ghost, run.as_ref()))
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

    /// The driven path as lines through the middle of the car.
    pub fn path(&self) -> Vec<Segment> {
        let mut out = Vec::new();
        let point = |i: usize| -> Option<[f32; 3]> {
            let m = self.ghost.records().get(i)?.matrix().m;
            let f = |v: i32| v as f32 / 4096.0;
            Some(std::array::from_fn(|k| {
                f(m[3][k]) + f(m[1][k]) * LINE_HEIGHT
            }))
        };
        let Some(mut from) = point(0) else {
            return out;
        };
        let last = self.ghost.records().len() - 1;
        for i in 1..=last {
            let Some(to) = point(i) else { break };
            if self.ghost.is_jump(i) {
                from = to;
                continue;
            }
            if length(sub(to, from)) >= LINE_STEP || i == last {
                out.push(Segment { a: from, b: to });
                from = to;
            }
        }
        out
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
fn notes(g: &Ghost, run: Option<&TrackRun>) -> Vec<String> {
    let seconds = |ticks: f64| ticks * f64::from(TICK) / 4096.0;
    let mut out = Vec::new();
    if matches!(g.end(), StreamEnd::Damaged(_)) {
        out.push(format!(
            "This recording is damaged in the game's own files. It breaks off after {:.1} seconds, and in this viewer the car \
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
    let ahead = run
        .finish()
        .and_then(|c| c.clock_ahead_ticks())
        .unwrap_or(0);
    if ahead >= NOTABLE_TICKS {
        out.push(format!(
            "The clock of this recording runs ahead of its car: the car crosses the finish line {:.1} seconds before its \
             own time. The same happens in the game.",
            seconds(ahead as f64)
        ));
        return out;
    }
    for c in &run.crossings {
        let SplitPoint::Checkpoint { checkpoint, .. } = c.point else {
            continue;
        };
        let late = c.clock_ahead_ticks().unwrap_or(0);
        if late >= NOTABLE_TICKS {
            out.push(format!(
                "The time of checkpoint {} is {:.1} seconds later than the car gets there. The checkpoint was probably \
                 moved after the ghost was recorded.",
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

/// The ghosts of the open track: the medals, the best first, then the project's own. The list follows the document ([`Race::sync`]).
pub struct Race {
    pub source: TrackSource,
    pub env: Environment,
    pub ghosts: Vec<Entry>,
    pub chase: Chase1Params,
    /// Tells this race from every other one that was open, also from the same track opened again.
    pub serial: u64,
    pub(crate) track: Option<Arc<Track>>,
}

impl Race {
    /// `None` for a track without ghosts. The skins are the ones the game's rule gives them.
    pub fn new(
        source: TrackSource,
        env: Environment,
        chase: Chase1Params,
        track: Option<Arc<Track>>,
    ) -> Option<Self> {
        let skins = ghost_skins(&source, None)?;
        let entry = |m: Medal| Entry::new(m.into(), skins[m.index()]);
        Some(Self {
            source,
            env,
            ghosts: Medal::ALL.into_iter().rev().map(entry).collect(),
            chase,
            serial: 0,
            track,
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
        for (n, file) in doc.own_ghosts() {
            if file.track == self.source {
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

    /// Whether a ghost is switched on.
    pub fn is_on(doc: &Document, key: GhostKey) -> bool {
        match key {
            GhostKey::Medal(m) => doc.medal_shown(m),
            GhostKey::Number(n) => doc.shown(n),
        }
    }

    /// The ghosts that are switched on, whether they can be shown or not.
    pub fn on<'a>(&'a self, doc: &'a Document) -> impl Iterator<Item = &'a Entry> {
        self.ghosts.iter().filter(|e| Self::is_on(doc, e.key))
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
    fn shown_entries<'a>(
        &'a self,
        doc: &'a Document,
    ) -> impl Iterator<Item = (&'a Entry, &'a Arc<Driver>)> {
        self.on(doc).filter_map(|e| match &e.recording {
            Recording::Ready(d) => Some((e, d)),
            _ => None,
        })
    }

    /// Where the timeline begins: with the first ghost that starts, or at 0 if none starts before that. So step 0, where the race clock
    /// starts, is always on it.
    pub fn start(&self, doc: &Document) -> f64 {
        let offsets = self.on(doc).map(|e| f64::from(e.offset));
        offsets.fold(0.0, f64::min)
    }

    /// Where the last recording shown ends.
    pub fn end(&self, doc: &Document) -> f64 {
        self.shown_entries(doc)
            .map(|(e, d)| d.ghost.last_tick() + f64::from(e.offset))
            .fold(0.0, f64::max)
    }

    /// The next ghosts to read: the ones that are shown first, then the others, whose times are compared.
    pub fn waiting(&self, doc: &Document) -> Vec<GhostKey> {
        let others = self.ghosts.iter().filter(|e| !Self::is_on(doc, e.key));
        self.on(doc)
            .chain(others)
            .filter(|e| matches!(e.recording, Recording::Waiting))
            .map(|e| e.key)
            .collect()
    }
}
