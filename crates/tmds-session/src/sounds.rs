//! The switches for the sounds of a race and for the signs of its start (R2), and [`Listening`]: what is heard of the open race while it plays.
//!
//! Which effects are on belongs to the project. Whether there is any sound, and how loud, is the person's own and never comes with a file.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tmds_core::ghosts::{SplitPoint, TICK};
use tmds_core::pieces::Environment;
use tmds_core::tracks::TrackKind;
use tmds_sim::math::sub;
use tmds_sim::{Buttons, Frame, RunStart, World};

use crate::cameras::Rig;
use crate::chase::{Chase, Watched};
use crate::commands::{
    Around, Done, Edit, EffectsGet, EffectsSet, SoundHorn, SoundSet, View, ViewCx, within,
};
use crate::document::{Document, EditCx, Part, Value};
use crate::drive::{COUNTDOWN, Check, Hearing};
use crate::error::Error;
use crate::heard::{
    CarNow, Doing, Ears, Guess, Heard, Moment, Motion, Rules, Scene, Sound, Wanted, Worth, start_of,
};
use crate::jobs::JobId;
use crate::names::{Change, GhostKey};
use crate::race::{Driver, Race};
use crate::runs::Driven;
use crate::session::{Session, State};

// ---- the switches ----

/// A sound, or something to be seen, with a switch of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Effect {
    /// The environment's music.
    Music,
    Engine,
    NearestEngine,
    Checkpoint,
    Skid,
    Crash,
    Horn,
    BoostSound,
    CountdownBeeps,
    /// 3, 2, 1, go over the picture ([`State::start_sign`]).
    CountdownPictures,
    /// The lamps at the start ([`State::start_lamp`]).
    StartLamps,
    /// The game's race display ([`State::race_display`]).
    RaceDisplay,
    /// From and to white ([`State::white`]).
    Fades,
    /// By day ([`State::sky_turned`]).
    TurningSky,
    /// [`State::looks_of`].
    TyreSmoke,
    /// Those for braking and reversing ([`State::looks_of`]).
    CarLights,
    /// Lamps and smoke of front tyres also for ghosts whose braking can only be guessed.
    GuessedBraking,
}

impl Effect {
    /// Those that are heard.
    pub fn sounds() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(|e| e.is_sound())
    }

    /// Those that are seen.
    pub fn sights() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(|e| !e.is_sound())
    }

    pub const ALL: [Self; 17] = [
        Self::Music,
        Self::Engine,
        Self::NearestEngine,
        Self::Checkpoint,
        Self::Skid,
        Self::Crash,
        Self::Horn,
        Self::BoostSound,
        Self::CountdownBeeps,
        Self::CountdownPictures,
        Self::StartLamps,
        Self::RaceDisplay,
        Self::Fades,
        Self::TurningSky,
        Self::TyreSmoke,
        Self::CarLights,
        Self::GuessedBraking,
    ];

    /// For people.
    pub fn title(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Engine => "Engine",
            Self::NearestEngine => "Engine of the nearest other car",
            Self::Checkpoint => "Checkpoints",
            Self::Skid => "Skidding",
            Self::Crash => "Crashes",
            Self::Horn => "Horn",
            Self::BoostSound => "Boost pads",
            Self::CountdownBeeps => "Countdown beeps",
            Self::CountdownPictures => "Countdown pictures",
            Self::StartLamps => "Start lamps",
            Self::RaceDisplay => "The game's race display",
            Self::Fades => "Fades from and to white",
            Self::TurningSky => "Slowly turning sky by day",
            Self::TyreSmoke => "Tyre smoke",
            Self::CarLights => "Brake and reverse lights",
            Self::GuessedBraking => "Guessed braking, too",
        }
    }

    /// Whether it is heard, and not seen.
    pub fn is_sound(self) -> bool {
        !matches!(
            self,
            Self::CountdownPictures
                | Self::StartLamps
                | Self::RaceDisplay
                | Self::Fades
                | Self::TurningSky
                | Self::TyreSmoke
                | Self::CarLights
                | Self::GuessedBraking
        )
    }

    /// Whether it can be chosen whose it is.
    pub fn has_whose(self) -> bool {
        self.is_sound() && !matches!(self, Self::Music | Self::CountdownBeeps)
            || matches!(self, Self::TyreSmoke | Self::CarLights)
    }
}

/// Whose sounds are heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForWhom {
    /// The ghost that is followed.
    Followed,
    /// All ghosts that are shown.
    All,
}

/// How an effect is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switch {
    pub on: bool,
    pub whose: ForWhom,
}

/// All sounds at once. What is seen has nothing to do with it: a preset leaves it as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// The followed ghost sounds like the player's own car, and of the others the nearest one's engine is heard.
    AsInTheGame,
    /// Every sound of every ghost.
    Everything,
    /// Only what tells something: the countdown and the checkpoints.
    Quiet,
}

impl Preset {
    pub const ALL: [Self; 3] = [Self::AsInTheGame, Self::Everything, Self::Quiet];

    pub fn title(self) -> &'static str {
        match self {
            Self::AsInTheGame => "As in the game",
            Self::Everything => "Everything",
            Self::Quiet => "Signals only",
        }
    }

    /// How it sets a sound. What is seen has presets of its own ([`SeenPreset`]).
    pub fn switch(self, e: Effect) -> Switch {
        let of_all = self == Self::Everything || e == Effect::NearestEngine;
        let is_signal = matches!(e, Effect::Checkpoint | Effect::CountdownBeeps);
        Switch {
            on: self != Self::Quiet || is_signal,
            whose: if of_all && e.has_whose() {
                ForWhom::All
            } else {
                ForWhom::Followed
            },
        }
    }
}

/// All that is seen at once. What is heard has nothing to do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeenPreset {
    /// The followed ghost shows what the player's own car does.
    AsInTheGame,
    /// Lamps and smoke of every ghost. Guessed braking stays off: it is too often wrong.
    Everything,
    /// The race alone. Only the start still says when to go.
    Nothing,
}

impl SeenPreset {
    pub const ALL: [Self; 3] = [Self::AsInTheGame, Self::Everything, Self::Nothing];

    pub fn title(self) -> &'static str {
        match self {
            Self::AsInTheGame => "As in the game",
            Self::Everything => "Everything",
            Self::Nothing => "Nothing extra",
        }
    }

    /// How it sets something that is seen.
    pub fn switch(self, e: Effect) -> Switch {
        let is_start = matches!(e, Effect::CountdownPictures | Effect::StartLamps);
        Switch {
            on: (self != Self::Nothing || is_start) && e != Effect::GuessedBraking,
            whose: if self == Self::Everything && e.has_whose() {
                ForWhom::All
            } else {
                ForWhom::Followed
            },
        }
    }
}

/// How an effect is until somebody chooses otherwise: as in the game.
pub(crate) fn usual(e: Effect) -> Switch {
    if e.is_sound() {
        Preset::AsInTheGame.switch(e)
    } else {
        SeenPreset::AsInTheGame.switch(e)
    }
}

impl Document {
    /// How an effect is set; as in the game until somebody chooses otherwise.
    pub fn effect(&self, e: Effect) -> Switch {
        let usual = usual(e);
        let flag = |part, usual| match self.get(part) {
            Some(Value::Flag(b)) => *b,
            _ => usual,
        };
        let all = flag(Part::EffectOfAll(e), usual.whose == ForWhom::All);
        Switch {
            on: flag(Part::EffectOn(e), usual.on),
            whose: if all { ForWhom::All } else { ForWhom::Followed },
        }
    }

    /// The preset that the switches make up, if they make up one.
    pub fn preset(&self) -> Option<Preset> {
        let is = |p: &Preset| Effect::sounds().all(|e| self.effect(e) == p.switch(e));
        Preset::ALL.into_iter().find(is)
    }

    /// The same for what is seen.
    pub fn seen_preset(&self) -> Option<SeenPreset> {
        let is = |p: &SeenPreset| Effect::sights().all(|e| self.effect(e) == p.switch(e));
        SeenPreset::ALL.into_iter().find(is)
    }
}

/// The person's own choice, whatever is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
    /// Off until somebody switches it on.
    pub on: bool,
    /// 0 to 1.
    pub volume: f64,
}

impl Default for Loudness {
    fn default() -> Self {
        Self {
            on: false,
            volume: 0.7,
        }
    }
}

// ---- the commands ----

/// What to change of an effect. What is left out stays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectChange {
    #[serde(default)]
    pub on: Option<bool>,
    #[serde(default)]
    pub whose: Option<ForWhom>,
}

const NOBODYS: &str = "the countdown belongs to nobody, so it has no whose";

impl EffectsSet {
    fn fields(&self) -> [(Effect, Change<EffectChange>); 17] {
        [
            (Effect::Music, self.music),
            (Effect::Engine, self.engine),
            (Effect::NearestEngine, self.nearest_engine),
            (Effect::Checkpoint, self.checkpoint),
            (Effect::Skid, self.skid),
            (Effect::Crash, self.crash),
            (Effect::Horn, self.horn),
            (Effect::BoostSound, self.boost_sound),
            (Effect::CountdownBeeps, self.countdown_beeps),
            (Effect::CountdownPictures, self.countdown_pictures),
            (Effect::StartLamps, self.start_lamps),
            (Effect::RaceDisplay, self.race_display),
            (Effect::Fades, self.fades),
            (Effect::TurningSky, self.turning_sky),
            (Effect::TyreSmoke, self.tyre_smoke),
            (Effect::CarLights, self.car_lights),
            (Effect::GuessedBraking, self.guessed_braking),
        ]
    }

    /// Only this one is changed.
    pub fn one(e: Effect, to: EffectChange) -> Self {
        let mut c = Self::of();
        let field = match e {
            Effect::Music => &mut c.music,
            Effect::Engine => &mut c.engine,
            Effect::NearestEngine => &mut c.nearest_engine,
            Effect::Checkpoint => &mut c.checkpoint,
            Effect::Skid => &mut c.skid,
            Effect::Crash => &mut c.crash,
            Effect::Horn => &mut c.horn,
            Effect::BoostSound => &mut c.boost_sound,
            Effect::CountdownBeeps => &mut c.countdown_beeps,
            Effect::CountdownPictures => &mut c.countdown_pictures,
            Effect::StartLamps => &mut c.start_lamps,
            Effect::RaceDisplay => &mut c.race_display,
            Effect::Fades => &mut c.fades,
            Effect::TurningSky => &mut c.turning_sky,
            Effect::TyreSmoke => &mut c.tyre_smoke,
            Effect::CarLights => &mut c.car_lights,
            Effect::GuessedBraking => &mut c.guessed_braking,
        };
        *field = Change::To(to);
        c
    }
}

impl Edit for EffectsSet {
    type Out = Done;

    fn words(&self) -> String {
        "Change the effects of the race".to_owned()
    }

    fn run(self, cx: &mut EditCx, _: &Around<'_>) -> Result<Done, Error> {
        // What is as usual is not written down.
        let put = |cx: &mut EditCx, e: Effect, to: Switch| {
            let usual = usual(e);
            let flag = |v: bool, usual: bool| (v != usual).then_some(Value::Flag(v));
            let all = |s: Switch| s.whose == ForWhom::All;
            cx.set(Part::EffectOn(e), flag(to.on, usual.on));
            cx.set(Part::EffectOfAll(e), flag(all(to), all(usual)));
        };
        if let Some(p) = self.preset {
            for e in Effect::sounds() {
                put(cx, e, p.switch(e));
            }
        }
        if let Some(p) = self.seen {
            for e in Effect::sights() {
                put(cx, e, p.switch(e));
            }
        }
        for (e, change) in self.fields() {
            let to = match change {
                Change::Keep => continue,
                Change::Reset => usual(e),
                Change::To(c) => {
                    if c.whose.is_some() && !e.has_whose() {
                        let (text, field) = match e {
                            Effect::Music => {
                                ("the music belongs to nobody, so it has no whose", "music")
                            }
                            Effect::RaceDisplay => (
                                "there is only one race display, so it has no whose",
                                "race_display",
                            ),
                            Effect::Fades => {
                                ("the whole picture fades, so it has no whose", "fades")
                            }
                            Effect::TurningSky => (
                                "the sky belongs to nobody, so it has no whose",
                                "turning_sky",
                            ),
                            Effect::GuessedBraking => (
                                "whose it is, `car_lights` and `tyre_smoke` say, so it has no whose",
                                "guessed_braking",
                            ),
                            Effect::CountdownPictures => (NOBODYS, "countdown_pictures"),
                            Effect::StartLamps => (NOBODYS, "start_lamps"),
                            _ => (NOBODYS, "countdown_beeps"),
                        };
                        return Err(Error::invalid(text).with("field", field));
                    }
                    let now = cx.doc().effect(e);
                    Switch {
                        on: c.on.unwrap_or(now.on),
                        whose: c.whose.unwrap_or(now.whose),
                    }
                }
            };
            put(cx, e, to);
        }
        Ok(Done {})
    }
}

/// How loud it is now.
#[derive(Serialize)]
pub struct SoundIs {
    pub on: bool,
    pub volume: f64,
}

impl View for SoundSet {
    type Out = SoundIs;

    fn run(self, cx: &mut ViewCx<'_>) -> Result<SoundIs, Error> {
        let usual = Loudness::default();
        let now = cx.stage.sound;
        let volume = match self.volume {
            Change::Keep => now.volume,
            Change::Reset => usual.volume,
            Change::To(v) => within("volume", v, (0.0, 1.0))?,
        };
        let on = match self.on {
            Change::Keep => now.on,
            Change::Reset => usual.on,
            Change::To(on) => on,
        };
        cx.stage.sound = Loudness { on, volume };
        Ok(SoundIs { on, volume })
    }
}

impl View for SoundHorn {
    type Out = Done;

    fn run(self, cx: &mut ViewCx<'_>) -> Result<Done, Error> {
        cx.stage.horns = cx.stage.horns.wrapping_add(1);
        Ok(Done {})
    }
}

/// How sure an effect is for the ghost that is followed, or the least certain of all that have it: how near it is to what the game would have for the
/// same drive. Whether the game shows or plays it there at all is another question ([`State::in_the_game`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// What the game would show or play.
    Exact,
    /// From where the car was.
    WorkedOut,
    /// Some of it is the game's and exact, and some of it is our own choice.
    PartlyOurs,
    /// The game does not have it for a ghost.
    Ours,
}

impl State {
    /// How sure what is heard of a ghost is: what is used for it, or will be.
    pub fn worth_of(&self, key: GhostKey) -> Worth {
        let driver = self.race.as_ref().and_then(|r| r.driver(key));
        if let Some(m) = driver.and_then(|d| self.motions.get(key, d)) {
            return m.worth;
        }
        match key {
            GhostKey::Number(n) if self.checks.get(&n) == Some(&Check::Same) => Worth::Exact,
            // It is nothing but its buttons.
            GhostKey::Number(n) if self.doc.run(n).is_some() => Worth::Exact,
            _ => Worth::WorkedOut,
        }
    }

    /// The ghosts that have an effect beside the followed one, or beside whoever drives: all that are shown, if somebody wants it of all.
    fn others_with(&self, e: Effect) -> impl Iterator<Item = GhostKey> {
        let is_of_all = e.has_whose() && self.doc.effect(e).whose == ForWhom::All;
        let race = self.race.as_ref().filter(|_| is_of_all);
        let followed = self.focus().filter(|_| !self.drive.is_on());
        let followed = followed.map(|(k, _)| k);
        let shown = race.into_iter().flat_map(|r| r.shown(&self.doc));
        shown.map(|(k, _)| k).filter(move |k| Some(*k) != followed)
    }

    /// Whether other cars have it, too.
    pub fn is_of_others(&self, e: Effect) -> bool {
        self.others_with(e).next().is_some()
    }

    pub fn how(&self, e: Effect) -> How {
        let is_known = |k: GhostKey| self.worth_of(k) == Worth::Exact;
        let is_exact = (self.drive.is_on() || self.focus().is_some_and(|(k, _)| is_known(k)))
            && self.others_with(e).all(is_known);
        match e {
            Effect::NearestEngine
            | Effect::CountdownBeeps
            | Effect::CountdownPictures
            | Effect::StartLamps => How::Exact,
            // Which piece it is and how it sounds are the game's; it goes on there while the race stands.
            Effect::Music => How::PartlyOurs,
            // The clock's place and digits; how long it comes from white, and what is there then; where the sky stands.
            Effect::RaceDisplay | Effect::Fades | Effect::TurningSky => How::PartlyOurs,
            // Whoever's it is: what it adds is a guess.
            Effect::GuessedBraking => How::WorkedOut,
            _ if is_exact => How::Exact,
            Effect::Checkpoint | Effect::Horn => How::Ours,
            _ => How::WorkedOut,
        }
    }

    /// Whether the game itself shows or plays it in what is on the screen now, for every car that has it here. For a ghost it has little: everything
    /// else is there for the car of whoever drives, and we add it. Its replay after a race turns the sky and comes from white, but has no countdown.
    pub fn in_the_game(&self, e: Effect) -> bool {
        match e {
            Effect::GuessedBraking => false,
            Effect::Music | Effect::NearestEngine | Effect::TurningSky | Effect::Fades => true,
            _ => self.drive.is_on() && !self.is_of_others(e),
        }
    }
}

#[derive(Serialize)]
pub struct EffectIs {
    pub on: bool,
    /// `null` for the countdown and the music, which are nobody's, and for what is the whole picture's.
    pub whose: Option<ForWhom>,
    /// How sure it is for the followed ghost: `exact`, what the game would show or play for this drive; `worked_out` from where the car was;
    /// `partly_ours`, where some of it is our own choice; `ours`. While somebody drives, for their car. With `whose: all`, for the least certain of
    /// all these cars.
    pub how: How,
    /// Whether the game itself shows or plays it here, for every car that has it. `false` for most of what a watched ghost has, and for all but the
    /// driver's car: the game has it only for whoever drives.
    pub in_the_game: bool,
}

#[derive(Serialize)]
pub struct EffectsAre {
    /// Of what is heard. `null` when the switches are none of the presets.
    pub preset: Option<Preset>,
    /// The same for what is seen.
    pub seen: Option<SeenPreset>,
    pub music: EffectIs,
    pub engine: EffectIs,
    pub nearest_engine: EffectIs,
    pub checkpoint: EffectIs,
    pub skid: EffectIs,
    pub crash: EffectIs,
    pub horn: EffectIs,
    pub boost_sound: EffectIs,
    pub countdown_beeps: EffectIs,
    pub countdown_pictures: EffectIs,
    pub start_lamps: EffectIs,
    pub race_display: EffectIs,
    pub fades: EffectIs,
    pub turning_sky: EffectIs,
    pub tyre_smoke: EffectIs,
    pub car_lights: EffectIs,
    pub guessed_braking: EffectIs,
}

impl EffectsGet {
    pub(crate) fn get(self, s: &Session) -> Result<EffectsAre, Error> {
        let s = s.state();
        let is = |e: Effect| {
            let now = s.doc.effect(e);
            EffectIs {
                on: now.on,
                whose: e.has_whose().then_some(now.whose),
                how: s.how(e),
                in_the_game: s.in_the_game(e),
            }
        };
        Ok(EffectsAre {
            preset: s.doc.preset(),
            seen: s.doc.seen_preset(),
            music: is(Effect::Music),
            engine: is(Effect::Engine),
            nearest_engine: is(Effect::NearestEngine),
            checkpoint: is(Effect::Checkpoint),
            skid: is(Effect::Skid),
            crash: is(Effect::Crash),
            horn: is(Effect::Horn),
            boost_sound: is(Effect::BoostSound),
            countdown_beeps: is(Effect::CountdownBeeps),
            countdown_pictures: is(Effect::CountdownPictures),
            start_lamps: is(Effect::StartLamps),
            race_display: is(Effect::RaceDisplay),
            fades: is(Effect::Fades),
            turning_sky: is(Effect::TurningSky),
            tyre_smoke: is(Effect::TyreSmoke),
            car_lights: is(Effect::CarLights),
            guessed_braking: is(Effect::GuessedBraking),
        })
    }
}

// ---- what can be heard of the ghosts ----

/// Ghosts whose sounds are kept: about 50 KB for each minute of one.
const KEPT: usize = 32;

/// What can be heard of the open race's ghosts, as far as it has been worked out. Jobs do that, one ghost each.
#[derive(Default)]
pub struct Motions {
    all: BTreeMap<GhostKey, Made>,
    /// Counts the times that somebody has asked.
    asked: u64,
}

struct Made {
    /// The recording it is of: a ghost can be taken away and brought back.
    of: Arc<Driver>,
    /// When it was asked for last.
    used: u64,
    /// `None` for a run that was asked for only once so far: while somebody drags its buttons it is another one in every turn.
    job: Option<JobId>,
    /// `None` while a job is at it, and for good if that has failed: the same recording would only fail again, in every turn.
    motion: Option<Arc<Motion>>,
}

impl Motions {
    pub(crate) fn get(&self, key: GhostKey, d: &Arc<Driver>) -> Option<&Arc<Motion>> {
        let made = self.all.get(&key).filter(|m| Arc::ptr_eq(&m.of, d))?;
        made.motion.as_ref()
    }

    /// Whether it is there, or somebody has at least begun with it.
    pub(crate) fn has(&self, key: GhostKey, d: &Arc<Driver>) -> bool {
        let made = self.all.get(&key).filter(|m| Arc::ptr_eq(&m.of, d));
        made.is_some_and(|m| m.job.is_some() || m.motion.is_some())
    }

    /// Those that are there, for another session: the jobs are this one's.
    pub(crate) fn finished(&self) -> Self {
        let there = self.all.iter().filter(|(_, m)| m.motion.is_some());
        let copy = |m: &Made| Made {
            of: Arc::clone(&m.of),
            used: m.used,
            job: m.job,
            motion: m.motion.clone(),
        };
        Self {
            all: there.map(|(k, m)| (*k, copy(m))).collect(),
            asked: self.asked,
        }
    }

    /// Notes that somebody wants it. Whether it still has to be made.
    fn want(&mut self, key: GhostKey, d: &Arc<Driver>) -> bool {
        match self.all.get_mut(&key).filter(|m| Arc::ptr_eq(&m.of, d)) {
            Some(m) => {
                m.used = self.asked;
                m.job.is_none()
            }
            None => true,
        }
    }

    /// Whether this very recording has been asked for before.
    fn knows(&self, key: GhostKey, d: &Arc<Driver>) -> bool {
        self.all.get(&key).is_some_and(|m| Arc::ptr_eq(&m.of, d))
    }

    /// The job for an older recording of this ghost, which nobody needs any more.
    fn outdated(&self, key: GhostKey, d: &Arc<Driver>) -> Option<JobId> {
        let made = self.all.get(&key).filter(|m| !Arc::ptr_eq(&m.of, d));
        made.filter(|m| m.motion.is_none()).and_then(|m| m.job)
    }

    fn begin(&mut self, key: GhostKey, of: Arc<Driver>, job: Option<JobId>) {
        let made = Made {
            of,
            used: self.asked,
            job,
            motion: None,
        };
        self.all.insert(key, made);
        while self.all.len() > KEPT {
            let oldest = self.all.iter().min_by_key(|(_, m)| m.used);
            let Some(key) = oldest.map(|(k, _)| *k) else {
                return;
            };
            self.all.remove(&key);
        }
    }

    pub(crate) fn take(&mut self, key: GhostKey, of: &Arc<Driver>, motion: Motion) {
        // Else nobody wants it any more.
        if let Some(m) = self.all.get_mut(&key).filter(|m| Arc::ptr_eq(&m.of, of)) {
            m.motion = Some(Arc::new(motion));
        }
    }

    pub(crate) fn clear(&mut self) {
        self.all.clear();
    }
}

impl Session {
    /// Somebody listens to these ghosts: what can be heard of them is worked out by jobs, unless it is known already. To be called again and
    /// again with [`Listening::wanted`]; what nobody has wanted for long is forgotten first.
    pub fn want_sounds(&mut self, keys: &[GhostKey]) {
        self.state_mut().motions.asked += 1;
        for &key in keys {
            let Some(d) = self.state().race.as_ref().and_then(|r| r.driver(key)) else {
                continue;
            };
            let d = Arc::clone(d);
            if !self.state_mut().motions.want(key, &d) {
                continue;
            }
            if let Some(job) = self.state().motions.outdated(key, &d) {
                self.drop_sounds(job);
            }
            if let GhostKey::Number(n) = key
                && self.state().doc.run(n).is_some()
            {
                self.want_run(key, n, d);
                continue;
            }
            // Whether its buttons can be trusted is known soon.
            let file = match key {
                GhostKey::Number(n) => match self.state().checks.get(&n) {
                    Some(Check::Same) => self.state().doc.file(n).cloned(),
                    Some(Check::Checking(_)) => continue,
                    None if self
                        .state()
                        .doc
                        .file(n)
                        .is_some_and(|f| f.block().is_some()) =>
                    {
                        continue;
                    }
                    _ => None,
                },
                GhostKey::Medal(_) => None,
            };
            let block = file.as_ref().and_then(|f| f.block());
            let shown = self.state().race.as_ref().map_or(0, |r| r.balloon);
            let balloon = block.map_or(shown, |b| b.balloon);
            // Without the ground there is still an engine.
            let Some(world) = self.ground(balloon).map(Result::ok) else {
                continue;
            };
            let Some(env) = self.state().race.as_ref().map(|r| r.env) else {
                return;
            };
            let held = file.as_ref().and_then(|f| f.block());
            let held = held.map(|b| (b.start, b.buttons.to_vec()));
            let work = Working::new(&d, env, world, held);
            let job = self.start_sounds(key, Arc::clone(&d), work);
            self.state_mut().motions.begin(key, d, Some(job));
        }
    }

    /// The same for a run, as soon as it is driven to its end. What it does follows from its buttons alone, so there is nothing to guess.
    fn want_run(&mut self, key: GhostKey, number: u32, d: Arc<Driver>) {
        if !self.state().motions.knows(key, &d) {
            self.state_mut().motions.begin(key, d, None);
            return;
        }
        let Some(env) = self.state().race.as_ref().map(|r| r.env) else {
            return;
        };
        let driven = self.state().driven(number).filter(|r| r.is_done());
        let Some((world, held)) = driven.map(Driven::to_listen) else {
            return;
        };
        let work = Working::new(&d, env, Some(world), Some(held));
        let job = self.start_sounds(key, Arc::clone(&d), work);
        self.state_mut().motions.begin(key, d, Some(job));
    }
}

/// Works out what can be heard of a ghost, in pieces.
pub(crate) enum Working {
    Buttons {
        world: World,
        state: Box<tmds_sim::State>,
        doing: Doing,
        buttons: Vec<Buttons>,
        out: Vec<Moment>,
    },
    Places {
        of: Arc<Driver>,
        env: Environment,
        guess: Box<Guess>,
        out: Vec<Moment>,
    },
}

/// Steps in a piece: about a millisecond.
const PIECE: usize = 256;

impl Working {
    /// `held`: how it began, and its buttons, if they are known and can be trusted.
    fn new(
        of: &Arc<Driver>,
        env: Environment,
        world: Option<World>,
        held: Option<(RunStart, Vec<Buttons>)>,
    ) -> Self {
        if let (Some(world), Some((start, buttons))) = (&world, held) {
            return Self::Buttons {
                state: Box::new(world.start_run(&start)),
                world: world.clone(),
                doing: Doing::default(),
                out: Vec::with_capacity(buttons.len()),
                buttons,
            };
        }
        Self::Places {
            of: Arc::clone(of),
            env,
            guess: Box::new(Guess::new(world.as_ref())),
            out: Vec::with_capacity(of.ghost.records().len()),
        }
    }

    /// One piece more. All of it, if that was the last one; there is nothing left to do then.
    pub fn go(&mut self) -> Option<Motion> {
        match self {
            Self::Buttons {
                world,
                state,
                doing,
                buttons,
                out,
            } => {
                let mut is_over = false;
                for b in buttons.iter().skip(out.len()).take(PIECE) {
                    match doing.step(world, state, *b) {
                        Ok(m) => out.push(m),
                        Err(_) => {
                            is_over = true;
                            break;
                        }
                    }
                }
                is_over |= out.len() == buttons.len();
                is_over.then(|| Motion::exact(world, std::mem::take(out)))
            }
            Self::Places {
                of,
                env,
                guess,
                out,
            } => {
                let all = of.ghost.records().len();
                for i in out.len()..all.min(out.len() + PIECE) {
                    out.push(guess.step(&of.ghost, i));
                }
                (out.len() == all).then(|| guess.finish(*env, std::mem::take(out)))
            }
        }
    }
}

// ---- listening to the race on the screen ----

/// Steps in one turn after which the race has not gone on, but jumped.
const JUMP: i64 = 12;
/// Steps before a moment that are gone through in silence when it is jumped to: a car that drives has its engine up then.
const RUN_UP: i64 = 300;
/// Ghosts with more than an engine from afar. The followed one, and those that are nearest.
const MOST_CARS: usize = 16;
/// Sounds at once, when all ghosts are heard. In the game it is 8.
const MOST_SOUNDS: i32 = 32;
/// The car that somebody drives, among those that are heard.
const DRIVEN: u32 = u32::MAX;

/// The camera of the picture, as the ears.
#[derive(Clone, Copy, Debug)]
pub struct Eyes {
    /// [`crate::listener::seen_from`].
    pub camera: Frame,
    /// It goes with the followed car. One that stands hears cars drive past it.
    pub follows: bool,
}

/// Follows the open race and tells what is heard, step by step. One for each race that is opened.
pub struct Listening {
    race: u64,
    ears: Ears,
    /// The camera of the followed ghost.
    chase: Chase,
    /// The last step that was heard, or that was jumped to.
    at: Option<i64>,
    /// Where the clock stood when nothing was heard.
    rest: Option<i64>,
    followed: Option<GhostKey>,
    /// The ears have been led up to `at`.
    is_led: bool,
    /// How far a drive has been heard.
    drive: Option<Hearing>,
    /// The horn's button, as often as it had been pressed.
    horns: u64,
    wanted: Vec<GhostKey>,
}

/// What a turn brings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Everything is silent, at once.
    Silence,
    /// These steps follow what was heard before.
    On(Vec<Vec<Heard>>),
    /// The same, but after a jump: what was heard before is over.
    Anew(Vec<Vec<Heard>>),
}

/// Who is heard as the player.
#[derive(Clone, Copy)]
enum Lead<'a> {
    Ghost(GhostKey),
    Driven {
        moment: &'a Moment,
        rig: &'a Rig,
        horn: u8,
        /// The step at whose end its clock stands.
        finish: Option<i64>,
    },
}

/// So many steps after the one at whose end the clock stands the cars of a puzzle begin to fade away: in the next one the line is crossed, and the game notes
/// that in the one after it.
const NOTED_AFTER: i64 = 2;

/// A car of a step.
struct Car {
    id: u32,
    horn: u8,
    wanted: Wanted,
    /// Its revolutions are made up from its speed.
    is_made_up: bool,
    moment: Moment,
}

impl Listening {
    pub fn new(s: &State, race: &Race, rules: Rules) -> Self {
        Self {
            race: race.serial,
            ears: Ears::new(rules, race.env),
            chase: Chase::new(race.cameras),
            at: None,
            rest: None,
            followed: None,
            is_led: false,
            drive: None,
            horns: s.stage.horns,
            wanted: Vec::new(),
        }
    }

    /// Whether it still is about the race that is open.
    pub fn is_of(&self, race: &Race) -> bool {
        self.race == race.serial
    }

    /// The ghosts of which the last turn wanted to know what can be heard: for [`Session::want_sounds`].
    pub fn wanted(&self) -> &[GhostKey] {
        &self.wanted
    }

    /// To be called once after the session's clock has moved. `eyes`: without them the ears are where the chosen camera of the game is. So they are
    /// for whoever drives, always.
    pub fn turn(&mut self, s: &State, eyes: Option<&Eyes>) -> Turn {
        self.wanted.clear();
        let has_horn = std::mem::replace(&mut self.horns, s.stage.horns) != s.stage.horns;
        let race = s.race.as_ref().filter(|r| self.is_of(r));
        let Some(race) = race.filter(|_| s.stage.sound.on) else {
            return self.rest_at(None);
        };
        if s.drive.is_on() {
            return self.turn_of_drive(s, race);
        }
        self.drive = None;
        let t = &s.stage.transport;
        let now = t.ticks().floor() as i64;
        let runs = t.playing && t.speed == 1.0 && s.waiting().is_none();
        let (Some((followed, _)), true) = (s.focus(), runs) else {
            return self.rest_at(Some(now));
        };
        let start = s.start().floor() as i64;
        let is_near = |b: i64| (0..=JUMP).contains(&(now - b));
        let before = self.at.replace(now);
        let rest = self.rest.take();
        let is_same = self.followed.replace(followed) == Some(followed);
        let lead = Lead::Ghost(followed);
        let near = before.filter(|b| is_same && is_near(*b));
        let from = match (before, near) {
            (_, Some(b)) if self.is_led => {
                let all = (b + 1..=now).map(|n| {
                    let is_last = has_horn && n == now;
                    self.step(s, race, lead, n, eyes, is_last)
                });
                return Turn::On(all.collect());
            }
            (_, Some(b)) => b + 1,
            // It begins to play. Nothing of where it stood has been heard yet, the "go" least of all.
            (None, _) => match rest.filter(|r| is_near(*r)) {
                Some(rest) => rest,
                None if is_near(start) => start,
                None => now,
            },
            // From the start again.
            (Some(_), None) if is_near(start) => start,
            // A jump. Who knows whether the next turn is another one: in a hidden window all of them are.
            (Some(_), None) => {
                self.is_led = false;
                return Turn::Silence;
            }
        };
        self.is_led = true;
        self.ears.silence();
        self.run_up(s, race, lead, from, eyes);
        self.ears.forget_what_ends();
        let all =
            (from.min(now)..=now).map(|n| self.step(s, race, lead, n, eyes, has_horn && n == now));
        Turn::Anew(all.collect())
    }

    /// For a film, which goes from step to step without a clock: from here on, with what still sounds from before and nothing that begins there.
    /// [`Session::prepare_sounds`] has to have said yes, here and before every [`Listening::film_step`].
    pub fn begin_film(&mut self, s: &State, step: i64, eyes: Option<&Eyes>) {
        self.ears.silence();
        if let (Some(race), Some((followed, _))) = (&s.race, s.focus()) {
            self.run_up(s, race, Lead::Ghost(followed), step, eyes);
        }
        self.ears.forget_what_ends();
    }

    /// What is heard in the next step of a film.
    pub fn film_step(&mut self, s: &State, step: i64, eyes: Option<&Eyes>) -> Vec<Heard> {
        self.wanted.clear();
        let (Some(race), Some((followed, _))) = (&s.race, s.focus()) else {
            return Vec::new();
        };
        self.step(s, race, Lead::Ghost(followed), step, eyes, false)
    }

    /// Goes through the steps before `to` in silence, with nobody but the cars that can be heard then: a hundred others would take longer than
    /// a picture. The engine of the nearest one can come from another car if more than [`MOST_CARS`] were there.
    fn run_up(&mut self, s: &State, race: &Race, lead: Lead<'_>, to: i64, eyes: Option<&Eyes>) {
        let near = everybody(s, race, lead, to, eyes, None);
        let near: Vec<GhostKey> = near.iter().take(MOST_CARS).map(|a| a.key).collect();
        for n in to - RUN_UP..to {
            self.step_among(s, race, lead, n, eyes, false, Some(&near));
        }
    }

    /// Nothing is heard. `at`: where the clock stands.
    fn rest_at(&mut self, at: Option<i64>) -> Turn {
        (self.at, self.rest, self.drive) = (None, at, None);
        self.is_led = false;
        Turn::Silence
    }

    fn turn_of_drive(&mut self, s: &State, race: &Race) -> Turn {
        let Some(w) = s.drive.wheel().filter(|w| w.is_running()) else {
            return self.rest_at(None);
        };
        (self.at, self.rest) = (None, None);
        let (now, goes_on, new) = w.heard(self.drive);
        let in_the_lab = s.is_in_the_lab();
        let new: Vec<(Moment, Rig)> = new.map(|(m, r)| (*m, *r.of(in_the_lab))).collect();
        // The ghosts are heard where they are seen: at the step that the clock shows.
        let first = w.step_now() + 1 - new.len() as i64;
        let horn = w.skin % 8;
        let finish = w.finish_raw().map(|t| i64::from(t / TICK));
        if !goes_on {
            let Some((m, rig)) = new.first() else {
                // It has only just gone on.
                return Turn::On(Vec::new());
            };
            self.ears.silence();
            if first > 1 - COUNTDOWN {
                // Its own past is not known here, and nobody hears it either. The others were on their way.
                let moment = &Moment {
                    velocity: m.velocity,
                    speed: m.speed,
                    rpm: m.rpm,
                    gear: m.gear,
                    ..Moment::standing(m.frame)
                };
                let lead = Lead::Driven {
                    moment,
                    rig,
                    horn,
                    finish,
                };
                self.run_up(s, race, lead, first, None);
                self.ears.forget_what_ends();
            }
        }
        self.drive = Some(now);
        let steps = new.iter().enumerate().map(|(i, (moment, rig))| {
            let lead = Lead::Driven {
                moment,
                rig,
                horn,
                finish,
            };
            self.step(s, race, lead, first + i as i64, None, false)
        });
        let steps = steps.collect();
        if goes_on {
            Turn::On(steps)
        } else {
            Turn::Anew(steps)
        }
    }

    fn step(
        &mut self,
        s: &State,
        race: &Race,
        lead: Lead<'_>,
        step: i64,
        eyes: Option<&Eyes>,
        has_horn: bool,
    ) -> Vec<Heard> {
        self.step_among(s, race, lead, step, eyes, has_horn, None)
    }

    /// `among`: only these ghosts are there.
    #[allow(clippy::too_many_arguments)]
    fn step_among(
        &mut self,
        s: &State,
        race: &Race,
        lead: Lead<'_>,
        step: i64,
        eyes: Option<&Eyes>,
        has_horn: bool,
        among: Option<&[GhostKey]>,
    ) -> Vec<Heard> {
        let doc = &s.doc;
        let on = |e: Effect, is_followed: bool| is_heard(doc, e, is_followed);
        let wanted = |is_followed: bool| wanted_of(doc, is_followed);
        let all = everybody(s, race, lead, step, eyes, among);
        // As it is seen: from the chosen camera of the game.
        let choice = &s.cameras();
        let seen_from = match (lead, all.first()) {
            _ if eyes.is_some() => None,
            (Lead::Driven { rig, .. }, _) => Some(rig.shot(&race.cameras, choice.camera)),
            (Lead::Ghost(_), Some(a)) => {
                let watched = Watched {
                    driver: Arc::clone(a.driver),
                    motion: s.motions.get(a.key, a.driver).cloned(),
                };
                self.chase.shot(&watched, choice, a.own)
            }
            (Lead::Ghost(_), None) => None,
        };
        if let Lead::Ghost(key) = lead
            && all.first().is_none_or(|a| a.key != key)
        {
            return Vec::new();
        }
        // By the clock of whoever is followed.
        let since_finish = match (lead, all.first()) {
            (Lead::Driven { finish, .. }, _) => finish.map(|f| step - f),
            (Lead::Ghost(_), Some(a)) => {
                let last = a.driver.splits.last();
                let finish = last.filter(|s| s.point == SplitPoint::Finish);
                finish.map(|f| a.own - a.driver.tick_of(f) as i64)
            }
            (Lead::Ghost(_), None) => None,
        };
        let is_puzzle = race.source.kind == TrackKind::Puzzle;
        let fades = since_finish.filter(|_| is_puzzle).map(|n| n - NOTED_AFTER);
        let mut cars: Vec<Car> = Vec::with_capacity(all.len() + 1);
        if let Lead::Driven { moment, horn, .. } = lead {
            cars.push(Car {
                id: DRIVEN,
                horn,
                wanted: wanted(true),
                is_made_up: false,
                moment: *moment,
            });
        }
        for There {
            key,
            horn,
            driver: d,
            own,
            moment: plain,
        } in all
        {
            let i = cars.len();
            let mut car = Car {
                id: id_of(key),
                horn,
                wanted: wanted(i == 0),
                is_made_up: true,
                moment: plain,
            };
            if !needs_motion(i, car.wanted) {
                car.wanted = only_near(car.wanted);
                cars.push(car);
                continue;
            }
            if !self.wanted.contains(&key) {
                self.wanted.push(key);
            }
            let mut is_exact = false;
            if let Some(motion) = s.motions.get(key, d) {
                is_exact = motion.worth == Worth::Exact;
                car.moment = motion.at(own).copied().unwrap_or(plain);
            }
            car.is_made_up = !is_exact;
            if !is_exact {
                // The finish is none, as in the game.
                let mut passed = d.splits.iter().filter(|s| s.point != SplitPoint::Finish);
                car.moment.checkpoint = passed.any(|s| d.tick_of(s) as i64 == own);
            }
            cars.push(car);
        }
        if has_horn && let Some(c) = cars.first_mut() {
            // Somebody has pressed the button for it.
            (c.moment.horn, c.wanted.horn) = (true, true);
        }
        let Some(first) = cars.first().map(|c| c.moment) else {
            return Vec::new();
        };
        let (camera, camera_speed) = match (eyes, seen_from) {
            (Some(e), _) => (e.camera, if e.follows { first.speed } else { 0 }),
            (None, Some(shot)) => (shot.matrix, first.speed),
            (None, None) => return Vec::new(),
        };
        let countdown = match lead {
            Lead::Driven { .. } if first.go => Some(Sound::Go),
            Lead::Driven { .. } => first.beep.then_some(Sound::Beep),
            Lead::Ghost(_) => match step {
                0 => Some(Sound::Go),
                -180 | -120 | -60 => Some(Sound::Beep),
                _ => None,
            },
        };
        let is_all = Effect::ALL
            .iter()
            .any(|e| *e != Effect::NearestEngine && on(*e, false));
        self.ears.most = Some(if is_all { MOST_SOUNDS } else { 8 });
        let now: Vec<CarNow<'_>> = cars
            .iter()
            .map(|c| CarNow {
                id: c.id,
                moment: &c.moment,
                horn: c.horn,
                wanted: c.wanted,
                rpm_from_speed: c.is_made_up,
            })
            .collect();
        let mut heard = self.ears.step(&Scene {
            camera: &camera,
            camera_speed,
            cars: &now,
            countdown: countdown.filter(|_| on(Effect::CountdownBeeps, true)),
            die: die(step),
            fades,
        });
        if on(Effect::Music, true) {
            // First, so that it is there however much else is heard.
            heard.insert(0, music(race.env));
        }
        heard
    }
}

/// The race's music, as loud as the game sets it. It has no beginning here: whoever plays it lets it go on.
fn music(env: Environment) -> Heard {
    Heard {
        play: u32::MAX,
        sound: Sound::Music(env),
        volume: 126,
        pan: 0,
        pitch: 0,
    }
}

fn is_heard(doc: &Document, e: Effect, is_followed: bool) -> bool {
    let s = doc.effect(e);
    s.on && (is_followed || s.whose == ForWhom::All)
}

/// What is heard of the followed car, or of another one.
fn wanted_of(doc: &Document, is_followed: bool) -> Wanted {
    let on = |e: Effect| is_heard(doc, e, is_followed);
    let engine = on(Effect::Engine);
    Wanted {
        engine,
        near_engine: !engine && on(Effect::NearestEngine),
        skid: on(Effect::Skid),
        crash: on(Effect::Crash),
        horn: on(Effect::Horn),
        checkpoint: on(Effect::Checkpoint),
        boost: on(Effect::BoostSound),
    }
}

fn only_near(w: Wanted) -> Wanted {
    Wanted {
        near_engine: w.near_engine,
        ..Wanted::default()
    }
}

/// Whether it has to be known what the car at this place of the list does. Of one that is only an engine from afar, its place and speed are enough.
fn needs_motion(place: usize, w: Wanted) -> bool {
    place < MOST_CARS && w != only_near(w)
}

/// The ghosts of which it has to be known what they do, for what is heard in a step and for the steps before it in silence.
pub(crate) fn heard_at(s: &State, step: i64, eyes: Option<&Eyes>) -> Vec<GhostKey> {
    let (Some(race), Some((followed, _))) = (&s.race, s.focus()) else {
        return Vec::new();
    };
    let all = everybody(s, race, Lead::Ghost(followed), step, eyes, None);
    let mut keys: Vec<GhostKey> = Vec::new();
    for (i, a) in all.iter().enumerate() {
        // The camera goes by the first one, whatever is heard of it.
        if i == 0 || needs_motion(i, wanted_of(&s.doc, false)) {
            keys.push(a.key);
        }
    }
    keys
}

/// A ghost of a step, as it is shown.
struct There<'a> {
    key: GhostKey,
    horn: u8,
    driver: &'a Arc<Driver>,
    /// Its own step.
    own: i64,
    moment: Moment,
}

/// All ghosts of a step, or those `among` them: first the one that is followed, then the others, the nearest first.
fn everybody<'a>(
    s: &'a State,
    race: &'a Race,
    lead: Lead<'_>,
    step: i64,
    eyes: Option<&Eyes>,
    among: Option<&[GhostKey]>,
) -> Vec<There<'a>> {
    let start = race.world().map(start_of);
    let shown = race.shown_entries(&s.doc);
    let shown = shown.filter(|(e, _)| among.is_none_or(|a| a.contains(&e.key)));
    let mut all: Vec<There<'_>> = shown
        .map(|(entry, driver)| {
            let own = step - i64::from(entry.offset);
            There {
                key: entry.key,
                horn: entry.skin % 8,
                driver,
                own,
                moment: Moment::of_record(&driver.ghost, own, start.as_ref()),
            }
        })
        .collect();
    let (first_ghost, centre) = match lead {
        Lead::Driven { moment, .. } => (0, moment.frame.position),
        Lead::Ghost(key) => {
            let Some(at) = all.iter().position(|a| a.key == key) else {
                return Vec::new();
            };
            all.swap(0, at);
            let ears = eyes.map_or(all[0].moment.frame.position, |e| e.camera.position);
            (1, ears)
        }
    };
    let far = |m: &Moment| -> i64 {
        let d = sub(m.frame.position, centre);
        d.iter().map(|&v| i64::from(v) * i64::from(v)).sum()
    };
    all[first_ghost..].sort_by_cached_key(|a| (far(&a.moment), a.key));
    all
}

fn id_of(key: GhostKey) -> u32 {
    match key {
        GhostKey::Medal(m) => m.index() as u32,
        GhostKey::Number(n) => n.saturating_add(3).min(DRIVEN - 1),
    }
}

/// Which of the four crash sounds it is. The game rolls a die; here the same moment always sounds the same.
pub fn die(step: i64) -> u8 {
    ((step as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 62) as u8
}
