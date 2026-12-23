//! The commands and queries of the trial. Their documentation is what is written above them here (`docs/studio/commands.md`).

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use tmds_core::ghosts::{Medal, Split, SplitPoint, split_difference};

use crate::clock::{Sight, WhenHidden};
use crate::document::{EditCx, Part, Value};
use crate::error::{Error, Kind};
use crate::jobs::{JobId, JobState};
use crate::names::{Change, GhostKey, GhostRef, Ghosts, Moment, Which};
use crate::race::{Driver, Race, Recording};
use crate::registry::{Spec, commands, queries};
use crate::session::{Behind, Session, Stage};

/// What an edit is told besides the document.
pub struct Around<'a>(pub(crate) Sight<'a>);

/// A command that changes the document, and nothing else.
pub trait Edit {
    type Out: Serialize;
    /// For the list of steps, in words.
    fn words(&self) -> String;
    /// # Errors
    /// Why it does not work. Nothing has changed then.
    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Self::Out, Error>;
}

/// What a view command can change: everything but the document.
pub struct ViewCx<'a> {
    pub(crate) sight: Sight<'a>,
    pub(crate) stage: &'a mut Stage,
    /// An edit to run right after it, as a step of its own.
    pub(crate) then: Option<GhostsSet>,
}

pub trait View {
    type Out: Serialize;
    /// # Errors
    /// Why it does not work. Nothing has changed then.
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Self::Out, Error>;
}

pub(crate) fn read<T: DeserializeOwned>(params: Json) -> Result<T, Error> {
    let params = match params {
        // No parameters at all are the same as none in it.
        Json::Null => Json::Object(serde_json::Map::new()),
        p => p,
    };
    serde_json::from_value(params).map_err(|e| Error::invalid(without_input(&e.to_string())))
}

/// What serde says, without what was typed: that can be anything. Kept are its lists of what is possible, a field that is missing,
/// and our own sentences, which quote nothing.
fn without_input(text: &str) -> String {
    for what in ["unknown field", "unknown variant"] {
        if text.starts_with(what) {
            let possible = text.rsplit_once("`, expected ").map_or("", |(_, p)| p);
            return format!("{what}, expected {possible}");
        }
    }
    if text.starts_with("invalid") {
        return "a parameter has a value of the wrong kind".to_owned();
    }
    text.to_owned()
}

pub(crate) fn write(out: impl Serialize) -> Result<Json, Error> {
    serde_json::to_value(out)
        .map_err(|_| Error::new(Kind::Internal, "the result cannot be written"))
}

/// Nothing to say but that it worked.
#[derive(Serialize)]
pub struct Done {}

/// The rule for every number: outside its limits it is an error that names them.
fn within(what: &str, v: f64, (min, max): (f64, f64)) -> Result<f64, Error> {
    let fits = (min..=max).contains(&v);
    fits.then_some(v)
        .ok_or_else(|| Error::out_of_range(what, min, max))
}

const SPEEDS: (f64, f64) = (0.25, 4.0);
/// Not over the top, nor quite under the car.
const PITCH_DEG: (f64, f64) = (-89.0, 89.0);

/// Which cameras can be set so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhichCamera {
    Behind,
}

commands! {
    /// Plays from where the clock is, or from the start if it is at the end.
    View PlaybackPlay = "playback.play" {}
    optional {
        /// Whether the race goes on (`run`, the default) or waits (`wait`) while nobody can see it.
        when_hidden: WhenHidden,
        /// Whether the camera goes behind the car, if it is still at the view of the whole track in which a track opens. Not if it is
        /// left out; the app's own button asks for it.
        go_behind: bool,
    }

    /// Pauses.
    View PlaybackPause = "playback.pause" {} optional {}

    /// Goes to a moment of the race. Whether it plays or not stays as it is. While its ghosts are still being read nobody knows how long
    /// the race is: then a moment after its end becomes the end.
    View PlaybackSeek = "playback.seek" {
        /// The moment: `{ "step": 753 }` or `{ "race_s": 12.5 }`, from the start to the last step.
        at: Moment,
    } optional {}

    /// Goes some steps on, or back, from the step that is shown, and pauses there. The start and the end stop it.
    View PlaybackStep = "playback.step" {
        /// How many; below zero is back.
        steps: i32,
    } optional {}

    /// Changes how fast it plays.
    View PlaybackSet = "playback.set" {
        /// From 0.25 to 4; 1 is the game's speed. Below 1 the cars glide from step to step.
        speed: f64,
    } optional {}

    /// Turns a camera. Fields that are left out stay, `null` puts one back.
    View CameraSet = "camera.set" {
        /// Which camera. So far only the one `behind` the car.
        of: WhichCamera,
    } optional {
        /// Around the car, in degrees; 0 is behind it, and 360 is once round.
        yaw_deg: Change<f64>,
        /// Up and down, in degrees, from -89 to 89; 0 is as in the game.
        pitch_deg: Change<f64>,
        /// How far away, as a share of the game's distance; from 0.5 to 8.
        distance: Change<f64>,
    }

    /// Changes ghosts. Fields that are left out stay, `null` puts one back to its default.
    Edit GhostsSet = "ghosts.set" {
        /// One or several of `gold`, `silver`, `bronze`, `all`, `shown`, `followed`.
        ghosts: Ghosts,
    } optional {
        /// Whether they are shown. For medals this holds for every track.
        shown: Change<bool>,
    }

    /// Makes the camera, the clock and the details follow a ghost. One that is hidden is shown, which is an edit of its own.
    View GhostsFollow = "ghosts.follow" {
        /// Which one, like `gold`.
        ghost: GhostRef,
    } optional {}

    /// Takes back the caller's own last edit. If somebody else has changed the same thing since, nothing happens.
    Undo EditUndo = "edit.undo" {} optional {}
}

queries! {
    /// Tells where the clock is, what it waits for, and what the followed ghost's race display would show: time, speed, lap, the last
    /// place where a time was taken, and the gap to every other ghost there.
    Query PlaybackGet = "playback.get" {} optional {}

    /// Lists the ghosts of the open track.
    Query GhostsList = "ghosts.list" {} optional {}

    /// Tells about one ghost: its times and what is odd about it. While it is still being read, the error `not_ready` names the job.
    Query GhostsGet = "ghosts.get" {
        /// Which one, like `gold`.
        ghost: GhostRef,
    } optional {}

    /// Tells how far a job is.
    Query JobsGet = "jobs.get" {
        /// Which one, like `j7`.
        job: JobId,
    } optional {}
}

/// Every command and query.
pub fn specs() -> impl Iterator<Item = &'static Spec> {
    COMMANDS.iter().chain(QUERIES)
}

// --- playback -----------------------------------------------------------------------------------------------

impl ViewCx<'_> {
    /// There is a race, and somebody in it, as far as is known yet.
    fn needs_ghosts(&self) -> Result<(), Error> {
        let race = self.sight.race;
        let Some(race) = race else {
            return Err(Error::needs("track", "no track with ghosts is open"));
        };
        let any = race.on(self.sight.doc).next().is_some();
        if !any || self.sight.is_ready() && !self.sight.anyone() {
            return Err(Error::needs("ghost", "no ghost is shown"));
        }
        Ok(())
    }
}

impl View for PlaybackPlay {
    type Out = Done;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        cx.needs_ghosts()?;
        let t = &mut cx.stage.transport;
        t.when_hidden = self.when_hidden;
        t.play(cx.sight);
        t.went_behind += u64::from(self.go_behind);
        Ok(Done {})
    }
}

impl View for PlaybackPause {
    type Out = Done;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        cx.stage.transport.playing = false;
        Ok(Done {})
    }
}

/// Where the clock is now.
#[derive(Serialize)]
pub struct AtStep {
    pub step: f64,
}

impl View for PlaybackSeek {
    type Out = AtStep;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<AtStep, Error> {
        if cx.sight.race.is_none() {
            return Err(Error::needs("track", "no track with ghosts is open"));
        }
        let ticks = self.at.ticks();
        if !cx.sight.is_ready() {
            if !(ticks.is_finite() && ticks >= 0.0) {
                return Err(Error::invalid("the race begins at step 0").with("min", 0.0));
            }
        } else if cx.sight.anyone() {
            within("the step", ticks, (0.0, cx.sight.end()))?;
        }
        let t = &mut cx.stage.transport;
        t.seek(cx.sight, ticks);
        Ok(AtStep { step: t.ticks() })
    }
}

impl View for PlaybackStep {
    type Out = AtStep;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<AtStep, Error> {
        if cx.sight.race.is_none() {
            return Err(Error::needs("track", "no track with ghosts is open"));
        }
        let t = &mut cx.stage.transport;
        t.playing = false;
        t.seek(cx.sight, t.ticks().floor() + f64::from(self.steps));
        Ok(AtStep { step: t.ticks() })
    }
}

impl View for PlaybackSet {
    type Out = Done;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        cx.stage.transport.speed = within("speed", self.speed, SPEEDS)?;
        Ok(Done {})
    }
}

// --- camera -------------------------------------------------------------------------------------------------

/// How the camera behind the car stands now.
#[derive(Serialize)]
pub struct CameraIs {
    pub yaw_deg: f64,
    pub pitch_deg: f64,
    pub distance: f64,
}

impl View for CameraSet {
    type Out = CameraIs;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<CameraIs, Error> {
        let WhichCamera::Behind = self.of;
        let b = cx.stage.behind;
        // What stays does not go there and back through degrees, which would turn it a little each time.
        let yaw = match self.yaw_deg {
            Change::Keep => b.yaw,
            Change::Reset => 0.0,
            Change::To(deg) if deg.is_finite() => (deg % 360.0).to_radians() as f32,
            Change::To(_) => return Err(Error::invalid("yaw_deg is not a number")),
        };
        let pitch = match self.pitch_deg {
            Change::Keep => b.pitch,
            Change::Reset => 0.0,
            Change::To(deg) => within("pitch_deg", deg, PITCH_DEG)?.to_radians() as f32,
        };
        let (near, far) = Behind::DISTANCES;
        let distance = match self.distance {
            Change::Keep => b.distance,
            Change::Reset => 1.0,
            Change::To(d) => within("distance", d, (near.into(), far.into()))? as f32,
        };
        let b = &mut cx.stage.behind;
        *b = Behind {
            yaw,
            pitch,
            distance,
        };
        Ok(CameraIs {
            yaw_deg: f64::from(b.yaw).to_degrees(),
            pitch_deg: f64::from(b.pitch).to_degrees(),
            distance: f64::from(b.distance),
        })
    }
}

// --- ghosts -------------------------------------------------------------------------------------------------

/// The ghost that is meant, if it is one of the open track.
fn resolve(sight: &Sight<'_>, g: GhostRef) -> Result<GhostKey, Error> {
    let here = sight.race.map(|r| r.source);
    if g.track.is_some() && g.track != here {
        return Err(Error::needs("track", "that ghost's track is not open"));
    }
    match g.key {
        GhostKey::Medal(_) => Ok(g.key),
        GhostKey::Number(_) => Err(Error::new(Kind::NotFound, "there is no such ghost")),
    }
}

impl Edit for GhostsSet {
    type Out = Done;

    fn words(&self) -> String {
        let what = match self.shown {
            Change::To(true) => "Show",
            Change::To(false) => "Hide",
            Change::Keep | Change::Reset => "Change",
        };
        let name = |w: &Which| match w {
            Which::All => "all".to_owned(),
            Which::Shown => "the shown".to_owned(),
            Which::Followed => "the followed".to_owned(),
            Which::One(g) => g.key.to_string(),
        };
        let names: Vec<String> = self.ghosts.0.iter().take(3).map(name).collect();
        let more = if self.ghosts.0.len() > 3 { ", ..." } else { "" };
        format!("{what} {}{more}", names.join(", "))
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        let sight = &around.0;
        let mut keys = Vec::new();
        for w in &self.ghosts.0 {
            match w {
                Which::All => keys.extend(Medal::ALL.map(GhostKey::Medal)),
                Which::Shown => {
                    let on = Medal::ALL.into_iter().filter(|m| sight.doc.medal_shown(*m));
                    keys.extend(on.map(GhostKey::Medal));
                }
                Which::Followed => {
                    let focus = sight.race.and_then(|r| r.focus(sight.doc, sight.followed));
                    let (k, _) =
                        focus.ok_or_else(|| Error::needs("ghost", "no ghost is followed"))?;
                    keys.push(k);
                }
                Which::One(g) => keys.push(resolve(sight, *g)?),
            }
        }
        let value = match self.shown {
            Change::Keep => return Ok(Done {}),
            Change::Reset => None,
            Change::To(on) => Some(Value::Flag(on)),
        };
        for k in keys {
            let part = match k {
                GhostKey::Medal(m) => Part::MedalShown(m),
                GhostKey::Number(n) => Part::Shown(n),
            };
            cx.set(part, value.clone());
        }
        Ok(Done {})
    }
}

impl View for GhostsFollow {
    type Out = Done;
    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        let key = resolve(&cx.sight, self.ghost)?;
        cx.stage.followed = key;
        let hidden = key.medal().is_some_and(|m| !cx.sight.doc.medal_shown(m));
        cx.then = hidden.then(|| GhostsSet {
            shown: true.into(),
            ..GhostsSet::of(key)
        });
        Ok(Done {})
    }
}

/// What was taken back.
#[derive(Serialize)]
pub struct Undone {
    /// In words; `null` when there was nothing to undo.
    pub undone: Option<String>,
}

// --- queries ------------------------------------------------------------------------------------------------

/// Where a time is taken. Numbers and laps count from 1, and a checkpoint's number is the one on the track's markers.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PointIs {
    Checkpoint { number: u32, lap: u32 },
    LapEnd { lap: u32 },
    Finish,
}

impl From<SplitPoint> for PointIs {
    fn from(p: SplitPoint) -> Self {
        match p {
            SplitPoint::Checkpoint { lap, checkpoint } => Self::Checkpoint {
                number: checkpoint + 1,
                lap: lap + 1,
            },
            SplitPoint::LapEnd { lap } => Self::LapEnd { lap: lap + 1 },
            SplitPoint::Finish => Self::Finish,
        }
    }
}

#[derive(Serialize)]
pub struct SplitIs {
    pub at: PointIs,
    pub time_raw: u32,
}

impl From<&Split> for SplitIs {
    fn from(s: &Split) -> Self {
        Self {
            at: s.point.into(),
            time_raw: s.time_raw,
        }
    }
}

/// The time at a place minus another ghost's there: below zero is ahead.
#[derive(Serialize)]
pub struct GapIs {
    pub to: String,
    pub gap_raw: i32,
}

#[derive(Serialize)]
pub struct LastSplitIs {
    #[serde(flatten)]
    pub split: SplitIs,
    /// To every other ghost of the track that has been read, shown or not.
    pub gaps: Vec<GapIs>,
}

fn gaps(race: &Race, followed: GhostKey, s: &Split) -> Vec<GapIs> {
    let others = race.ghosts.iter().filter(|e| e.key != followed);
    let gap = |e: &crate::race::Entry| {
        let theirs = race.driver(e.key)?.ghost.time_at(s.point)?;
        Some(GapIs {
            to: e.key.to_string(),
            gap_raw: split_difference(s.time_raw, theirs).raw,
        })
    };
    others.filter_map(gap).collect()
}

#[derive(Serialize)]
pub struct PlaybackIs {
    pub track: Option<String>,
    pub playing: bool,
    /// Why the clock stands though it is playing: `loading`, `held`, `hidden`, `no_picture`.
    pub waiting: Option<&'static str>,
    pub step: f64,
    pub last_step: f64,
    pub speed: f64,
    pub followed: Option<String>,
    /// As the game's clock shows it: it stops at the finish.
    pub race_time_raw: Option<i32>,
    pub kmh: Option<i32>,
    pub lap: Option<u32>,
    pub laps: Option<u32>,
    pub last_split: Option<LastSplitIs>,
    pub finished: Option<bool>,
    /// The recording is over, and the car only stands there.
    pub ended: Option<bool>,
}

impl PlaybackGet {
    fn get(self, s: &Session) -> Result<PlaybackIs, Error> {
        let s = s.state();
        let t = &s.stage.transport;
        let race = s.race.as_ref();
        let focus = s.focus();
        let live = focus.map(|(_, d)| d.live(t.ticks()));
        let live = live.as_ref();
        let last_split = || {
            let (key, d) = focus?;
            let s = d.splits.get(live?.passed.checked_sub(1)?)?;
            Some(LastSplitIs {
                split: s.into(),
                gaps: gaps(race?, key, s),
            })
        };
        Ok(PlaybackIs {
            track: race.map(|r| r.source.name()),
            playing: t.playing,
            waiting: s.waiting(),
            step: t.ticks(),
            last_step: s.end(),
            speed: t.speed,
            followed: focus.map(|(k, _)| k.to_string()),
            race_time_raw: live.map(|l| l.raw),
            kmh: live.map(|l| l.kmh),
            lap: live.map(|l| l.lap.0),
            laps: live.map(|l| l.lap.1),
            last_split: last_split(),
            finished: live.map(|l| l.finished),
            ended: live.map(|l| l.ended),
        })
    }
}

#[derive(Serialize)]
pub struct GhostIs {
    pub ghost: String,
    pub shown: bool,
    /// `waiting`, `reading`, `ready` or `failed`.
    pub state: &'static str,
    pub job: Option<String>,
    pub why: Option<String>,
}

#[derive(Serialize)]
pub struct GhostList {
    pub ghosts: Vec<GhostIs>,
}

impl GhostsList {
    fn get(self, s: &Session) -> Result<GhostList, Error> {
        let s = s.state();
        let race = s.race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        let ghosts = race.ghosts.iter().map(|e| {
            let (state, job, why) = match &e.recording {
                Recording::Waiting => ("waiting", None, None),
                Recording::Reading(j) => ("reading", Some(j.to_string()), None),
                Recording::Ready(_) => ("ready", None, None),
                Recording::Failed(why) => ("failed", None, Some(why.clone())),
            };
            GhostIs {
                ghost: e.key.to_string(),
                shown: race.on(&s.doc).any(|o| o.key == e.key),
                state,
                job,
                why,
            }
        });
        Ok(GhostList {
            ghosts: ghosts.collect(),
        })
    }
}

#[derive(Serialize)]
pub struct GhostDetails {
    pub ghost: String,
    pub time_raw: u32,
    pub last_step: f64,
    pub splits: Vec<SplitIs>,
    pub notes: Vec<String>,
}

impl GhostsGet {
    fn get(self, s: &Session) -> Result<GhostDetails, Error> {
        let s = s.state();
        let key = resolve(&s.sight(), self.ghost)?;
        let race = s.race.as_ref();
        let race = race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))?;
        let entry = race.entry(key);
        let entry = entry.ok_or_else(|| Error::new(Kind::NotFound, "there is no such ghost"))?;
        let not_yet = || Error::new(Kind::NotReady, "this ghost is still being read");
        let d: &Driver = match &entry.recording {
            Recording::Ready(d) => d,
            Recording::Waiting => return Err(not_yet()),
            Recording::Reading(j) => return Err(not_yet().with("job", j.to_string())),
            Recording::Failed(why) => return Err(Error::new(Kind::Failed, why.clone())),
        };
        Ok(GhostDetails {
            ghost: key.to_string(),
            time_raw: d.ghost.header().finish_time,
            last_step: d.ghost.last_tick(),
            splits: d.splits.iter().map(SplitIs::from).collect(),
            notes: d.notes.clone(),
        })
    }
}

#[derive(Serialize)]
pub struct JobIs {
    pub job: String,
    /// `running`, `done` or `failed`.
    pub state: &'static str,
    pub error: Option<Error>,
}

impl JobsGet {
    fn get(self, s: &Session) -> Result<JobIs, Error> {
        let state = s.job(self.job);
        let state = state.ok_or_else(|| Error::new(Kind::NotFound, "there is no such job"))?;
        let (state, error) = match state {
            JobState::Running => ("running", None),
            JobState::Done => ("done", None),
            JobState::Failed(e) => ("failed", Some(e.clone())),
        };
        Ok(JobIs {
            job: self.job.to_string(),
            state,
            error,
        })
    }
}
