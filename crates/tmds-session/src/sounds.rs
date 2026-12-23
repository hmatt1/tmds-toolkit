//! The switches for the sounds of a race (R2), and [`Listening`]: what is heard of the open race while it plays.
//!
//! Which effects are on belongs to the project. Whether there is any sound, and how loud, is the person's own and never comes with a file.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tmds_core::ghosts::Ghost;
use tmds_sim::ghost::{Block, Extra, Verdict, read_extra};
use tmds_sim::math::sub;
use tmds_sim::{Frame, World};

use crate::commands::{Around, Done, Edit, EffectsGet, EffectsSet, SoundSet, View, ViewCx, within};
use crate::document::{Document, EditCx, Part, Value};
use crate::error::Error;
use crate::heard::{
    CarNow, Ears, Heard, Moment, Motion, Rules, Scene, Sound, Wanted, Worth, start_of,
};
use crate::listener::{CameraParams, GameCamera};
use crate::names::{Change, GhostKey};
use crate::race::{Driver, Race};
use crate::session::{Session, State};

// ---- the switches ----

/// A sound with a switch of its own.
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
}

impl Effect {
    pub const ALL: [Self; 8] = [
        Self::Engine,
        Self::NearestEngine,
        Self::Checkpoint,
        Self::Skid,
        Self::Crash,
        Self::Horn,
        Self::BoostSound,
        Self::CountdownBeeps,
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
            Self::CountdownBeeps => "Countdown",
        }
    }

    /// Whether it can be chosen whose sound it is.
    pub fn has_whose(self) -> bool {
        self != Self::CountdownBeeps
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

/// All effects at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// The followed ghost sounds like the player's own car, and of the others the nearest one's engine is heard.
    AsInTheGame,
    /// Every sound of every ghost.
    Everything,
    /// Only the countdown and the checkpoints.
    Quiet,
}

impl Preset {
    pub const ALL: [Self; 3] = [Self::AsInTheGame, Self::Everything, Self::Quiet];

    pub fn title(self) -> &'static str {
        match self {
            Self::AsInTheGame => "As in the game",
            Self::Everything => "Everything",
            Self::Quiet => "Quiet",
        }
    }

    pub fn switch(self, e: Effect) -> Switch {
        let of_all = self == Self::Everything || e == Effect::NearestEngine;
        Switch {
            on: self != Self::Quiet || matches!(e, Effect::Checkpoint | Effect::CountdownBeeps),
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
        let is = |p: &Preset| Effect::ALL.iter().all(|e| self.effect(*e) == p.switch(*e));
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
    fn fields(&self) -> [(Effect, Change<EffectChange>); 8] {
        [
            (Effect::Engine, self.engine),
            (Effect::NearestEngine, self.nearest_engine),
            (Effect::Checkpoint, self.checkpoint),
            (Effect::Skid, self.skid),
            (Effect::Crash, self.crash),
            (Effect::Horn, self.horn),
            (Effect::BoostSound, self.boost_sound),
            (Effect::CountdownBeeps, self.countdown_beeps),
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
        };
        *field = Change::To(to);
        c
    }
}

impl Edit for EffectsSet {
    type Out = Done;

    fn words(&self) -> String {
        "Change the sounds of the race".to_owned()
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
            for e in Effect::ALL {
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
                        return Err(Error::invalid(text).with("field", "countdown_beeps"));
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

#[derive(Serialize)]
pub struct EffectIs {
    pub on: bool,
    /// `null` for the countdown, which is nobody's.
    pub whose: Option<ForWhom>,
    /// For the followed ghost: `exact`, what the game would play; `worked_out` from where the car was; `ours`, which the game does not play
    /// for a ghost.
    pub how: &'static str,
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
}

impl EffectsGet {
    pub(crate) fn get(self, s: &Session) -> Result<EffectsAre, Error> {
        let s = s.state();
        let followed = s.focus().map(|(k, d)| block_of(&s.doc, k, &d.ghost));
        let has_buttons = matches!(followed, Some(Some(_)));
        let is = |e: Effect| {
            let now = s.doc.effect(e);
            EffectIs {
                on: now.on,
                whose: e.has_whose().then_some(now.whose),
                how: match e {
                    Effect::NearestEngine | Effect::CountdownBeeps => "exact",
                    _ if has_buttons => "exact",
                    Effect::Checkpoint | Effect::Horn => "ours",
                    _ => "worked_out",
                },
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
        })
    }
}

/// The buttons in a ghost's file, if it is one of ours.
fn block_of(doc: &Document, key: GhostKey, ghost: &Ghost) -> Option<Block> {
    let GhostKey::Number(n) = key else {
        return None;
    };
    match read_extra(&doc.file(n)?.bytes, ghost) {
        Extra::Good(b) => Some(*b),
        _ => None,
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

/// Follows the open race and tells what is heard, step by step. One for each race that is opened.
pub struct Listening {
    race: u64,
    world: Option<World>,
    ears: Ears,
    camera: GameCamera,
    motions: BTreeMap<GhostKey, (Arc<Driver>, Arc<Motion>)>,
    /// The last step that was heard.
    at: Option<i64>,
    followed: Option<GhostKey>,
    /// The ears have been led up to `at`.
    is_led: bool,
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

impl Listening {
    /// `world`: the track to drive on; without it skids, crashes and boosts of ghosts without buttons are not known.
    pub fn new(race: &Race, rules: Rules, camera: CameraParams, world: Option<World>) -> Self {
        Self {
            race: race.serial,
            world,
            ears: Ears::new(rules, race.env),
            camera: GameCamera::new(camera),
            motions: BTreeMap::new(),
            at: None,
            followed: None,
            is_led: false,
        }
    }

    /// Whether it still is about the race that is open.
    pub fn is_of(&self, race: &Race) -> bool {
        self.race == race.serial
    }

    /// To be called once after the session's clock has moved. `eyes`: the camera of the picture ([`crate::listener::seen_from`]); without
    /// it the ears are where the game's own camera would be.
    pub fn turn(&mut self, s: &State, eyes: Option<&Frame>) -> Turn {
        let t = &s.stage.transport;
        let runs = t.playing && t.speed == 1.0 && s.waiting().is_none();
        let race = s.race.as_ref().filter(|r| self.is_of(r));
        let (Some(race), Some((followed, _)), true) = (race, s.focus(), runs && s.stage.sound.on)
        else {
            self.at = None;
            return Turn::Silence;
        };
        let now = t.ticks().floor() as i64;
        let before = self.at.replace(now);
        let is_same = self.followed.replace(followed) == Some(followed);
        let near = before.filter(|b| is_same && (0..=JUMP).contains(&(now - b)));
        if before.is_some() && near.is_none() {
            // A jump. Who knows whether the next turn is another one: in a hidden window all of them are.
            self.is_led = false;
            return Turn::Silence;
        }
        if let Some(b) = near.filter(|_| self.is_led) {
            let steps = b + 1..=now;
            return Turn::On(
                steps
                    .map(|n| self.step(race, &s.doc, followed, n, eyes))
                    .collect(),
            );
        }
        self.is_led = true;
        self.ears.silence();
        self.camera.reset();
        for n in now - RUN_UP..now {
            self.step(race, &s.doc, followed, n, eyes);
        }
        self.ears.forget_what_ends();
        Turn::Anew(vec![self.step(race, &s.doc, followed, now, eyes)])
    }

    fn step(
        &mut self,
        race: &Race,
        doc: &Document,
        followed: GhostKey,
        step: i64,
        eyes: Option<&Frame>,
    ) -> Vec<Heard> {
        let on = |e: Effect, is_followed: bool| {
            let s = doc.effect(e);
            s.on && (is_followed || s.whose == ForWhom::All)
        };
        let start = self.world.as_ref().map(start_of);
        // Everybody as they are shown, the followed one first.
        let mut all: Vec<(GhostKey, u8, &Arc<Driver>, i64, Moment)> = Vec::new();
        for (key, d) in race.shown(doc) {
            let Some(entry) = race.entry(key) else {
                continue;
            };
            let own = step - i64::from(entry.offset);
            all.push((
                key,
                entry.skin % 8,
                d,
                own,
                Moment::of_record(&d.ghost, own, start.as_ref()),
            ));
        }
        let Some(at) = all.iter().position(|a| a.0 == followed) else {
            return Vec::new();
        };
        all.swap(0, at);
        let ears = eyes.map_or(all[0].4.frame.position, |e| e.position);
        let far = |m: &Moment| -> i64 {
            let d = sub(m.frame.position, ears);
            d.iter().map(|&v| i64::from(v) * i64::from(v)).sum()
        };
        all[1..].sort_by_key(|a| (far(&a.4), a.0));

        let mut cars: Vec<(u32, u8, Wanted, bool, Moment)> = Vec::new();
        for (i, (key, horn, d, own, plain)) in all.iter().enumerate() {
            let first = i == 0;
            let engine = on(Effect::Engine, first);
            let wanted = Wanted {
                engine,
                near_engine: !engine && on(Effect::NearestEngine, first),
                skid: on(Effect::Skid, first),
                crash: on(Effect::Crash, first),
                horn: on(Effect::Horn, first),
                checkpoint: on(Effect::Checkpoint, first),
                boost: on(Effect::BoostSound, first),
            };
            // Of one that is only an engine from afar, its place and speed are enough.
            let only_near = Wanted {
                near_engine: wanted.near_engine,
                ..Wanted::default()
            };
            let id = id_of(*key);
            if i >= MOST_CARS || wanted == only_near {
                cars.push((id, *horn, only_near, true, *plain));
                continue;
            }
            let motion = self.motion(doc, *key, d, race);
            let moment = motion.at(*own).copied().unwrap_or(*plain);
            let made_up = motion.worth == Worth::WorkedOut;
            cars.push((id, *horn, wanted, made_up, moment));
        }
        let first = &cars[0].4;
        let camera = match eyes {
            Some(e) => e,
            None => {
                self.camera.follow(first, &first.frame);
                self.camera.matrix()
            }
        };
        let beeps = on(Effect::CountdownBeeps, true);
        let countdown = match all[0].3 {
            0 => Some(Sound::Go),
            _ if first.beep => Some(Sound::Beep),
            _ => None,
        };
        let is_all = Effect::ALL
            .iter()
            .any(|e| *e != Effect::NearestEngine && on(*e, false));
        self.ears.most = Some(if is_all { MOST_SOUNDS } else { 8 });
        let now: Vec<CarNow<'_>> = cars
            .iter()
            .map(|(id, horn, wanted, made_up, moment)| CarNow {
                id: *id,
                moment,
                horn: *horn,
                wanted: *wanted,
                rpm_from_speed: *made_up,
            })
            .collect();
        self.ears.step(&Scene {
            camera,
            camera_speed: first.speed,
            cars: &now,
            countdown: countdown.filter(|_| beeps),
            die: die(step),
        })
    }

    /// What can be heard of a ghost, worked out once.
    fn motion(
        &mut self,
        doc: &Document,
        key: GhostKey,
        d: &Arc<Driver>,
        race: &Race,
    ) -> Arc<Motion> {
        if let Some((of, m)) = self.motions.get(&key)
            && Arc::ptr_eq(of, d)
        {
            return Arc::clone(m);
        }
        let world = self.world.as_ref();
        let exact = world.and_then(|w| exact(&block_of(doc, key, &d.ghost)?, w, doc, key, d));
        let motion = Arc::new(exact.unwrap_or_else(|| {
            let passed: Vec<i64> = d.splits.iter().map(|s| d.tick_of(s) as i64).collect();
            Motion::from_recording(&d.ghost, race.env, world, &passed)
        }));
        if self.motions.len() >= 2 * MOST_CARS {
            self.motions.clear();
        }
        self.motions
            .insert(key, (Arc::clone(d), Arc::clone(&motion)));
        motion
    }
}

/// By its buttons, if they still give the drive that is in the file.
fn exact(b: &Block, world: &World, doc: &Document, key: GhostKey, d: &Driver) -> Option<Motion> {
    b.fits(world).ok()?;
    let mut drive = b.drive(world.clone()).ok()?;
    while {
        let p = drive.advance(10_000);
        p.left > 0 && p.stop.is_none()
    } {}
    let GhostKey::Number(n) = key else {
        return None;
    };
    let is_same = b.compare(&drive, &d.ghost, &doc.file(n)?.bytes) == Verdict::Same;
    is_same.then(|| Motion::from_buttons(world, &b.start, &b.buttons))
}

fn id_of(key: GhostKey) -> u32 {
    match key {
        GhostKey::Medal(m) => m.index() as u32,
        GhostKey::Number(n) => n.saturating_add(3),
    }
}

/// Which of the four crash sounds it is. The game rolls a die; here the same moment always sounds the same.
pub fn die(step: i64) -> u8 {
    ((step as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 62) as u8
}

#[cfg(test)]
mod tests {
    use tmds_core::ghosts::Medal;
    use tmds_core::sound::{EngineRange, EngineSounds, SideTables};

    use super::*;
    use crate::made_up::{Playback, SEEN, playback};
    use crate::{EditUndo, GhostsSet, PlaybackPause, PlaybackSeek, PlaybackSet};

    fn rules() -> Rules {
        // One layer that is heard at any speed, and two that never are.
        let always = EngineRange {
            max_volume: 100,
            start: 0,
            sustain: 0,
            decay: 20_000,
            release: 20_000,
        };
        let never = EngineRange {
            start: 30_000,
            sustain: 30_000,
            decay: 30_000,
            release: 30_000,
            ..always
        };
        Rules {
            engine: EngineSounds {
                max_rpm: 10_000,
                reverse: 0,
                gears: [[always, never, never]; 6],
            },
            side: SideTables::made_up(),
            gear_speeds: [10, 20, 30, 40, 50, 60].map(|v| v << 12),
            lengths: Vec::new(),
        }
    }

    fn listening(p: &Playback) -> Listening {
        let race = p.state().race.as_ref().expect("a race");
        Listening::new(race, rules(), CameraParams::default(), None)
    }

    /// Lets about so many steps go by.
    fn go(p: &mut Playback, l: &mut Listening, steps: u32) -> Vec<Turn> {
        let turns = (0..steps).map(|_| {
            p.0.advance(512.0 / 30_631.0, SEEN);
            l.turn(p.state(), None)
        });
        turns.collect()
    }

    fn on(p: &mut Playback) {
        p.run(SoundSet {
            on: true.into(),
            ..SoundSet::of()
        });
    }

    fn steps_of(all: &[Turn]) -> Vec<&Vec<Heard>> {
        let mut out = Vec::new();
        for t in all {
            if let Turn::On(s) | Turn::Anew(s) = t {
                out.extend(s);
            }
        }
        out
    }

    #[test]
    fn it_is_silent_unless_it_plays_at_the_games_speed() {
        let mut p = playback();
        let mut l = listening(&p);
        p.play().expect("plays");
        assert!(
            go(&mut p, &mut l, 5).iter().all(|t| *t == Turn::Silence),
            "off at first"
        );
        on(&mut p);
        let turns = go(&mut p, &mut l, 5);
        assert!(matches!(turns[0], Turn::Anew(_)), "{:?}", turns[0]);
        assert!(turns[1..].iter().all(|t| matches!(t, Turn::On(_))));
        assert!(steps_of(&turns).iter().all(|s| !s.is_empty()), "an engine");
        p.run(PlaybackSet {
            speed: Some(2.0),
            ..PlaybackSet::of()
        });
        assert!(go(&mut p, &mut l, 3).iter().all(|t| *t == Turn::Silence));
        p.run(PlaybackSet {
            speed: Some(1.0),
            ..PlaybackSet::of()
        });
        assert!(matches!(go(&mut p, &mut l, 1)[0], Turn::Anew(_)));
        p.run(PlaybackPause::of());
        assert_eq!(l.turn(p.state(), None), Turn::Silence);
        // Another race: nothing to be heard until somebody listens to that one.
        p.0.open_race(Some(crate::made_up::race()));
        p.play().expect("plays");
        assert_eq!(l.turn(p.state(), None), Turn::Silence);
    }

    #[test]
    fn no_step_is_missing_or_heard_twice() {
        let mut p = playback();
        let mut l = listening(&p);
        on(&mut p);
        p.play().expect("plays");
        // Pictures that take as long as two and a half steps.
        let mut last = None;
        for _ in 0..40 {
            p.0.advance(2.5 * 512.0 / 30_631.0, SEEN);
            let now = p.state().stage.transport.ticks().floor() as i64;
            let n = match l.turn(p.state(), None) {
                Turn::On(s) => s.len() as i64,
                Turn::Anew(s) => {
                    assert!(last.is_none(), "it did not jump");
                    assert_eq!(s.len(), 1);
                    now
                }
                Turn::Silence => panic!("silent"),
            };
            assert_eq!(last.unwrap_or(0) + n, now);
            last = Some(now);
        }
        p.run(PlaybackSeek::of(crate::Moment::Step(20.0)));
        assert_eq!(l.turn(p.state(), None), Turn::Silence, "it jumped");
        assert!(matches!(go(&mut p, &mut l, 1)[0], Turn::Anew(_)));
    }

    /// A hidden window has a turn once in a while. That must not give a blip each time.
    #[test]
    fn big_strides_are_silent() {
        let mut p = playback();
        let mut l = listening(&p);
        on(&mut p);
        p.play().expect("plays");
        go(&mut p, &mut l, 3);
        for _ in 0..5 {
            p.0.advance(0.5, SEEN);
            assert_eq!(l.turn(p.state(), None), Turn::Silence);
        }
        assert!(matches!(go(&mut p, &mut l, 1)[0], Turn::Anew(_)));
    }

    /// After a jump the engines are as if they had been heard all the time, and what ended by itself does not come again.
    #[test]
    fn a_jump_lands_in_the_middle() {
        let mut p = playback();
        on(&mut p);
        p.play().expect("plays");
        let mut l = listening(&p);
        // Past the first checkpoint, and not on the next one.
        let all = go(&mut p, &mut l, 120);
        let led = steps_of(&all).last().expect("steps").to_vec();
        let at = p.state().stage.transport.ticks().floor() as i64;
        let mut l = listening(&p);
        let Turn::Anew(steps) = l.turn(p.state(), None) else {
            panic!("it begins");
        };
        let of = |all: &[Heard]| -> Vec<(Sound, u8, i8, i16)> {
            let loops = all.iter().filter(|h| h.sound.is_loop());
            loops.map(|h| (h.sound, h.volume, h.pan, h.pitch)).collect()
        };
        assert_eq!(of(&steps[0]), of(&led), "step {at}");
        assert!(steps[0].iter().all(|h| h.sound.is_loop()));
    }

    #[test]
    fn who_is_heard() {
        let mut p = playback();
        on(&mut p);
        p.run(GhostsSet {
            shown: true.into(),
            ..GhostsSet::of(Medal::Silver)
        });
        p.play().expect("plays");
        let engines = |p: &mut Playback| {
            let mut l = listening(p);
            let all = go(p, &mut l, 30);
            let last = steps_of(&all).last().expect("steps").to_vec();
            let is_engine = |h: &&Heard| matches!(h.sound, Sound::Engine(..));
            last.iter().filter(is_engine).count()
        };
        // The full one, and the nearest one's: idle and driving.
        assert_eq!(engines(&mut p), 3);
        let only = EffectChange {
            on: Some(false),
            ..EffectChange::default()
        };
        p.run(EffectsSet::one(Effect::NearestEngine, only));
        assert_eq!(engines(&mut p), 1);
        p.run(EffectsSet {
            preset: Some(Preset::Everything),
            ..EffectsSet::of()
        });
        assert_eq!(engines(&mut p), 2, "the full one of both");
        p.run(EffectsSet {
            preset: Some(Preset::Quiet),
            ..EffectsSet::of()
        });
        assert_eq!(engines(&mut p), 0);
    }

    #[test]
    fn presets_and_switches() {
        let mut p = playback();
        assert_eq!(p.state().doc.preset(), Some(Preset::AsInTheGame));
        for preset in Preset::ALL {
            p.run(EffectsSet {
                preset: Some(preset),
                ..EffectsSet::of()
            });
            assert_eq!(p.state().doc.preset(), Some(preset));
        }
        p.run(EditUndo::of());
        assert_eq!(p.state().doc.preset(), Some(Preset::Everything), "undone");
        let nobodys = EffectChange {
            whose: Some(ForWhom::All),
            ..EffectChange::default()
        };
        let e = p.try_run(EffectsSet::one(Effect::CountdownBeeps, nobodys));
        assert!(e.is_err(), "the countdown is nobody's");
        assert_eq!(p.state().doc.preset(), Some(Preset::Everything));
        // The person's choice outlives the game that is open; the project's does not.
        on(&mut p);
        p.0.close_game();
        assert!(p.state().stage.sound.on);
        assert_eq!(p.state().doc.preset(), Some(Preset::AsInTheGame));
        let too_loud = SoundSet {
            volume: 1.5.into(),
            ..SoundSet::of()
        };
        assert!(p.try_run(too_loud).is_err());
    }
}
