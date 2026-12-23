//! The switches for the sounds of a race and for the signs of its start (R2), and [`Listening`]: what is heard of the open race while it plays.
//!
//! Which effects are on belongs to the project. Whether there is any sound, and how loud, is the person's own and never comes with a file.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tmds_core::ghosts::SplitPoint;
use tmds_core::pieces::Environment;
use tmds_sim::math::sub;
use tmds_sim::{Buttons, Frame, RunStart, World};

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
use crate::listener::{CameraParams, GameCamera};
use crate::names::{Change, GhostKey};
use crate::race::{Driver, Race};
use crate::runs::Driven;
use crate::session::{Session, State};

// ---- the switches ----

/// A sound, or something to be seen, with a switch of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Effect {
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
}

impl Effect {
    /// Those that are heard.
    pub fn sounds() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(|e| e.is_sound())
    }

    pub const ALL: [Self; 10] = [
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
    ];

    /// For people.
    pub fn title(self) -> &'static str {
        match self {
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
        }
    }

    /// Whether it is heard, and not seen.
    pub fn is_sound(self) -> bool {
        !matches!(self, Self::CountdownPictures | Self::StartLamps)
    }

    /// Whether it can be chosen whose sound it is.
    pub fn has_whose(self) -> bool {
        self.is_sound() && self != Self::CountdownBeeps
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

    /// How it sets a sound. What is seen is on, as in the game.
    pub fn switch(self, e: Effect) -> Switch {
        let of_all = self == Self::Everything || e == Effect::NearestEngine;
        let is_signal = matches!(e, Effect::Checkpoint | Effect::CountdownBeeps) || !e.is_sound();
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

impl Document {
    /// How an effect is set; as in the game until somebody chooses otherwise.
    pub fn effect(&self, e: Effect) -> Switch {
        let usual = Preset::AsInTheGame.switch(e);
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

impl EffectsSet {
    fn fields(&self) -> [(Effect, Change<EffectChange>); 10] {
        [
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
        ]
    }

    /// Only this one is changed.
    pub fn one(e: Effect, to: EffectChange) -> Self {
        let mut c = Self::of();
        let field = match e {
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
            let usual = Preset::AsInTheGame.switch(e);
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
        for (e, change) in self.fields() {
            let to = match change {
                Change::Keep => continue,
                Change::Reset => Preset::AsInTheGame.switch(e),
                Change::To(c) => {
                    if c.whose.is_some() && !e.has_whose() {
                        let text = "the countdown belongs to nobody, so it has no whose";
                        let field = match e {
                            Effect::CountdownPictures => "countdown_pictures",
                            Effect::StartLamps => "start_lamps",
                            _ => "countdown_beeps",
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

/// How sure an effect is for the ghost that is followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// What the game would play.
    Exact,
    /// From where the car was.
    WorkedOut,
    /// The game does not play it for a ghost.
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

    pub fn how(&self, e: Effect) -> How {
        let is_exact = self.drive.is_on()
            || self
                .focus()
                .is_some_and(|(k, _)| self.worth_of(k) == Worth::Exact);
        match e {
            Effect::NearestEngine | Effect::CountdownBeeps => How::Exact,
            _ if is_exact || !e.is_sound() => How::Exact,
            Effect::Checkpoint | Effect::Horn => How::Ours,
            _ => How::WorkedOut,
        }
    }
}

#[derive(Serialize)]
pub struct EffectIs {
    pub on: bool,
    /// `null` for the countdown, which is nobody's.
    pub whose: Option<ForWhom>,
    /// For the followed ghost: `exact`, what the game would play; `worked_out` from where the car was; `ours`, which the game does not play
    /// for a ghost. While somebody drives, for their car.
    pub how: How,
}

#[derive(Serialize)]
pub struct EffectsAre {
    /// `null` when the switches are none of the presets.
    pub preset: Option<Preset>,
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
            }
        };
        Ok(EffectsAre {
            preset: s.doc.preset(),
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
    camera: GameCamera,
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
    Driven { moment: &'a Moment, horn: u8 },
}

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
    pub fn new(s: &State, race: &Race, rules: Rules, camera: CameraParams) -> Self {
        Self {
            race: race.serial,
            ears: Ears::new(rules, race.env),
            camera: GameCamera::new(camera),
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

    /// To be called once after the session's clock has moved. `eyes`: without them the ears are where the game's own camera would be. So they are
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
        self.camera.reset();
        self.run_up(s, race, lead, from, eyes);
        self.ears.forget_what_ends();
        let all =
            (from.min(now)..=now).map(|n| self.step(s, race, lead, n, eyes, has_horn && n == now));
        Turn::Anew(all.collect())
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
        let new: Vec<Moment> = new.copied().collect();
        // The ghosts are heard where they are seen: at the step that the clock shows.
        let first = w.step_now() + 1 - new.len() as i64;
        let horn = w.skin % 8;
        if !goes_on {
            let Some(m) = new.first() else {
                // It has only just gone on.
                return Turn::On(Vec::new());
            };
            self.ears.silence();
            if first <= 1 - COUNTDOWN {
                self.camera.start(&crate::heard::start_of(w.world()));
            } else {
                self.camera.reset();
                // Its own past is not known here, and nobody hears it either. The others were on their way.
                let moment = &Moment {
                    velocity: m.velocity,
                    speed: m.speed,
                    rpm: m.rpm,
                    gear: m.gear,
                    ..Moment::standing(m.frame)
                };
                self.run_up(s, race, Lead::Driven { moment, horn }, first, None);
                self.ears.forget_what_ends();
            }
        }
        self.drive = Some(now);
        let steps = new.iter().enumerate().map(|(i, moment)| {
            let lead = Lead::Driven { moment, horn };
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
        let on = |e: Effect, is_followed: bool| {
            let s = doc.effect(e);
            s.on && (is_followed || s.whose == ForWhom::All)
        };
        let wanted = |is_followed: bool| {
            let engine = on(Effect::Engine, is_followed);
            Wanted {
                engine,
                near_engine: !engine && on(Effect::NearestEngine, is_followed),
                skid: on(Effect::Skid, is_followed),
                crash: on(Effect::Crash, is_followed),
                horn: on(Effect::Horn, is_followed),
                checkpoint: on(Effect::Checkpoint, is_followed),
                boost: on(Effect::BoostSound, is_followed),
            }
        };
        let all = everybody(s, race, lead, step, eyes, among);
        if let Lead::Ghost(key) = lead
            && all.first().is_none_or(|a| a.key != key)
        {
            return Vec::new();
        }
        let mut cars: Vec<Car> = Vec::with_capacity(all.len() + 1);
        if let Lead::Driven { moment, horn } = lead {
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
            // Of one that is only an engine from afar, its place and speed are enough.
            let only_near = Wanted {
                near_engine: car.wanted.near_engine,
                ..Wanted::default()
            };
            if i >= MOST_CARS || car.wanted == only_near {
                car.wanted = only_near;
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
        let (camera, camera_speed) = match eyes {
            Some(e) => (&e.camera, if e.follows { first.speed } else { 0 }),
            None => {
                self.camera.follow(&first);
                (self.camera.matrix(), first.speed)
            }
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
        self.ears.step(&Scene {
            camera,
            camera_speed,
            cars: &now,
            countdown: countdown.filter(|_| on(Effect::CountdownBeeps, true)),
            die: die(step),
        })
    }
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
