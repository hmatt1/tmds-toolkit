//! The sound of the race on the screen: from the session's state to the device.
//!
//! The view that shows the race has a [`RaceSound`] and calls [`RaceSound::turn`] in every pass, and [`RaceSound::rest`] when it is not shown.
//! Nothing is read or opened before somebody switches the sound on.

use std::rc::Rc;
use std::sync::Arc;

use eframe::egui;
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::Environment;
use tmds_core::sound::{EngineSounds, SOUND_DATA_PATH, SideTables, SoundLibrary, race_music};
use tmds_session::heard::{Heard, Rules, Sound};
use tmds_session::{Eyes, Listening, Studio, Turn};
use web_time::{Duration, Instant};

use super::mixer::{Bank, STEP};
use super::output::{Fault, Output, about_to_play, output};
use crate::rom_source::RomSource;

/// Headphones that are pulled out and put back in are a few lost devices in a short time. More than so many in so long are a fault.
const TRIES: usize = 4;
const AGAIN: Duration = Duration::from_secs(10);
/// If there is no device at all right after one was lost, the next try is so much later.
const NEXT_TRY: Duration = Duration::from_millis(500);
/// After so long without a sound the device is let go: it keeps the computer awake, and a phone's battery busy.
const LETS_GO: Duration = Duration::from_secs(10);
/// How many steps the sound lasts by which somebody sets the volume.
const TRIAL: usize = 24;

/// What the game's files give for the sounds of one kind of car.
#[derive(Clone)]
pub(super) struct Kit {
    env: Environment,
    rules: Rules,
    pub(super) bank: Arc<Bank>,
}

impl Kit {
    pub(super) fn read(rom: &RomSource, env: Environment) -> Result<Self, String> {
        rom.with_views(|rom, vfs| -> Result<Self, String> {
            let archive = rom
                .file(SOUND_DATA_PATH)
                .ok_or_else(|| format!("{SOUND_DATA_PATH} is missing"))?;
            let library = SoundLibrary::parse(archive).map_err(|e| e.to_string())?;
            // Any ghost can have any horn.
            let sounds = (0..8).flat_map(|horn| Sound::of_a_race(env, horn));
            let bank = Bank::new(archive, &library, sounds)?;
            let music = library
                .piece(&race_music(env))
                .ok_or("the race's music is missing")?;
            let bank = bank.with_music(Arc::new(music.open(archive).map_err(|e| e.to_string())?));
            let cars = CarLibrary::from_vfs(vfs).map_err(|e| e.to_string())?;
            let engine = EngineSounds::from_vfs(vfs, env).map_err(|e| e.to_string())?;
            let side = SideTables::from_rom(rom).map_err(|e| e.to_string())?;
            let mut rules = Rules::new(engine, side, cars.params(env));
            for (sound, seconds) in bank.seconds() {
                rules = rules.with_length(sound, seconds);
            }
            Ok(Self {
                env,
                rules,
                bank: Arc::new(bank),
            })
        })?
    }
}

/// See the module's text.
pub struct RaceSound {
    output: Box<dyn Output>,
    kit: Option<Kit>,
    listening: Option<Listening>,
    is_open: bool,
    /// Whether the last turn was silent.
    is_silent: bool,
    /// Whether the last step had music.
    had_music: bool,
    volume: f64,
    driving: bool,
    /// Since when nothing has been heard.
    quiet: Option<Instant>,
    /// The sound by which somebody sets the volume, while there is no other.
    trial: Option<Trial>,
    /// When devices were lost, as far as it still matters.
    lost: Vec<Instant>,
    /// Not before that is another device asked for.
    next_try: Option<Instant>,
    /// Why there is no sound, until it is switched off.
    error: Option<String>,
    has_wake: bool,
}

struct Trial {
    since: Instant,
    /// Steps that the device has been told.
    told: usize,
}

impl Default for RaceSound {
    fn default() -> Self {
        Self::on(output())
    }
}

impl RaceSound {
    pub fn on(output: Box<dyn Output>) -> Self {
        Self {
            output,
            kit: None,
            listening: None,
            is_open: false,
            is_silent: true,
            had_music: false,
            volume: 0.0,
            driving: false,
            quiet: None,
            trial: None,
            lost: Vec::new(),
            next_try: None,
            error: None,
            has_wake: false,
        }
    }

    /// Another one, silent, with what this one has read.
    pub fn like(&self) -> Self {
        let mut like = Self::default();
        like.kit.clone_from(&self.kit);
        like
    }

    /// What the sounds of a race are made of, for whoever mixes them without a device.
    ///
    /// # Errors
    /// The game's files cannot be read.
    pub fn kit(
        &self,
        rom: Option<&Rc<RomSource>>,
        env: Environment,
    ) -> Result<(Rules, Arc<Bank>), String> {
        let kit = match self.kit.as_ref().filter(|k| k.env == env) {
            Some(k) => k.clone(),
            None => Kit::read(rom.ok_or("no game is open")?, env)?,
        };
        Ok((kit.rules, kit.bank))
    }

    /// Why nothing is heard although the sound is on, and whether that is a fault.
    pub fn trouble(&mut self) -> Option<(String, bool)> {
        if let Some(e) = &self.error {
            return Some((e.clone(), true));
        }
        Some((self.output.waits_for()?.to_owned(), false))
    }

    /// Nobody sees the race now, or nobody wants to hear it: lets go of the device.
    pub fn rest(&mut self) {
        if std::mem::take(&mut self.is_open) {
            self.output.close();
        }
        (self.listening, self.is_silent) = (None, true);
        (self.quiet, self.trial) = (None, None);
    }

    /// Another view is shown: its clicks and keys are not for the sound.
    pub fn hide(&mut self) {
        about_to_play(false);
        self.rest();
    }

    /// Once in every pass, after the clock has moved. `eyes`: the picture's camera; without it the ears are where the chosen camera of the game is. The
    /// answer: how long from now there has to be another turn, even if nothing else moves.
    pub fn turn(
        &mut self,
        studio: &Studio,
        rom: Option<&Rc<RomSource>>,
        eyes: Option<&Eyes>,
    ) -> Option<Duration> {
        let (on, has_race) = {
            let s = studio.read();
            (s.stage.sound.on, s.race.is_some())
        };
        if !on {
            // The device is somebody else's to use, and the next try is a new one.
            self.rest();
            self.error = None;
            self.lost.clear();
            return None;
        }
        if !has_race || rom.is_none() && self.kit.is_none() {
            self.rest();
            return None;
        }
        if self.error.is_some() {
            return None;
        }
        let later = self.try_turn(studio, rom, eyes).unwrap_or_else(|e| {
            self.rest();
            self.error = Some(e);
            None
        });
        let look = self.output.looks_again().filter(|_| self.is_open);
        later.into_iter().chain(look).min()
    }

    /// Whoever draws the pictures: a device can fail while nothing moves.
    pub fn wake_by(&mut self, ctx: &egui::Context) {
        if !std::mem::replace(&mut self.has_wake, true) {
            let ctx = ctx.clone();
            self.output.wake_by(Arc::new(move || ctx.request_repaint()));
        }
    }

    /// The sound is on from another time, and nobody has clicked yet: until then nothing is opened. In a browser that click is what lets it be
    /// heard.
    pub fn wait_for_a_click(&mut self, studio: &Studio) {
        self.rest();
        about_to_play(studio.read().stage.sound.on);
    }

    /// A device is gone, or there is none. Whether it is worth another try.
    fn lose(&mut self, e: String) -> Result<(), String> {
        self.rest();
        self.lost.retain(|t| t.elapsed() < AGAIN);
        self.lost.push(Instant::now());
        if self.lost.len() > TRIES {
            return Err(e);
        }
        Ok(())
    }

    /// A device could not be opened. Right after one was lost there may be another one in a moment.
    fn is_refused(&mut self, e: String) -> Result<(), String> {
        if !self.lost.iter().any(|t| t.elapsed() < AGAIN) {
            return Err(e);
        }
        self.lose(e)?;
        self.next_try = Some(Instant::now() + NEXT_TRY);
        Ok(())
    }

    /// Opens the device, if it is not open. Whether it is now, or will be in a moment.
    fn open(&mut self) -> Result<bool, String> {
        if self.is_open {
            return Ok(true);
        }
        if self.next_try.is_some_and(|t| Instant::now() < t) {
            return Ok(false);
        }
        self.next_try = None;
        let Some(kit) = &self.kit else {
            return Ok(false);
        };
        if let Err(e) = self.output.open(&kit.bank, self.volume as f32) {
            self.is_refused(e)?;
            return Ok(false);
        }
        self.is_open = true;
        self.output.set_driving(self.driving);
        Ok(true)
    }

    fn try_turn(
        &mut self,
        studio: &Studio,
        rom: Option<&Rc<RomSource>>,
        eyes: Option<&Eyes>,
    ) -> Result<Option<Duration>, String> {
        match self.output.take_fault() {
            // Headphones were pulled out, or the like: there may be another device now.
            Some(Fault::Lost(e)) => self.lose(e)?,
            Some(Fault::Refused(e)) => self.is_refused(e)?,
            Some(Fault::Slept) => self.is_open = false,
            None => {}
        }
        let s = studio.read();
        let Some(race) = &s.race else {
            return Ok(None);
        };
        if self.kit.as_ref().is_none_or(|k| k.env != race.env) {
            // Another kind of car has other recordings: the old ones fade first.
            self.rest();
            let rom = rom.ok_or("no game is open")?;
            self.kit = Some(Kit::read(rom, race.env)?);
        }
        // It is heard about as loud as the slider stands high.
        let volume = s.stage.sound.volume.powi(2);
        let driving = s.drive.is_on();
        let is_set = self.volume != volume;
        if is_set {
            self.volume = volume;
            self.output.set_volume(volume as f32);
        }
        if self.driving != driving {
            self.driving = driving;
            self.output.set_driving(driving);
        }
        if self.quiet.is_none() {
            // Now, and not when it plays: a device takes a moment to open.
            self.open()?;
        }
        let Some(kit) = &self.kit else {
            return Ok(None);
        };
        let is_new = self.listening.as_ref().is_none_or(|l| !l.is_of(race));
        if is_new {
            self.listening = Some(Listening::new(&s, race, kit.rules.clone()));
        }
        let Some(listening) = &mut self.listening else {
            return Ok(None);
        };
        let turn = listening.turn(&s, eyes);
        // Whoever drives has to stop to set the volume, and would not hear what they do.
        let stands = s.drive.wheel().is_some_and(|w| !w.is_running());
        drop(s);
        studio.want_sounds(listening.wanted());
        let steps = match turn {
            Turn::Silence if stands && (is_set || self.trial.is_some()) => return self.try_out(),
            Turn::Silence => {
                self.silence();
                return Ok(self.let_go());
            }
            Turn::Anew(steps) => {
                // In the game the music goes on when the race begins again. Then the rest ends as every sound does that nobody asks for any more: within a
                // step. Another race counts its sounds anew.
                let has_music = steps.first().is_some_and(|s| has_music(s));
                if is_new || !(self.had_music && has_music) {
                    self.silence();
                }
                steps
            }
            Turn::On(steps) => steps,
        };
        if steps.is_empty() {
            return Ok(None);
        }
        (self.quiet, self.trial) = (None, None);
        if !self.open()? {
            return Ok(Some(NEXT_TRY));
        }
        self.is_silent = false;
        for step in &steps {
            self.output.push(step);
            self.had_music = has_music(step);
        }
        Ok(None)
    }

    /// Nothing is heard. After a while the device goes, and comes back with the next sound. Not while somebody is at the wheel, who may drive on
    /// at any moment, and has come there with a countdown to be heard.
    fn let_go(&mut self) -> Option<Duration> {
        if self.driving {
            self.quiet = None;
            return None;
        }
        let since = *self.quiet.get_or_insert_with(Instant::now);
        let left = LETS_GO.saturating_sub(since.elapsed());
        if left.is_zero() && std::mem::take(&mut self.is_open) {
            self.output.close();
        }
        self.is_open.then_some(left)
    }

    /// Lets a beep be heard, as loud as everything will be. Whoever still moves the slider hears one after the other.
    fn try_out(&mut self) -> Result<Option<Duration>, String> {
        self.quiet = None;
        if !self.open()? {
            return Ok(Some(NEXT_TRY));
        }
        if self.trial.is_none() {
            self.silence();
        }
        let t = self.trial.get_or_insert_with(|| Trial {
            since: Instant::now(),
            told: 0,
        });
        // The first ones at once, and the others as time goes by.
        let due = (t.since.elapsed().as_secs_f64() * STEP.1 / STEP.0) as usize + 3;
        let beep = Heard {
            play: 0,
            sound: Sound::Beep,
            volume: 127,
            pan: 0,
            pitch: 0,
        };
        while t.told < due.min(TRIAL) {
            self.output.push(&[beep]);
            t.told += 1;
        }
        self.is_silent = false;
        if due >= TRIAL {
            self.trial = None;
            self.silence();
        }
        Ok(Some(Duration::ZERO))
    }

    fn silence(&mut self) {
        if !std::mem::replace(&mut self.is_silent, true) {
            self.output.silence();
        }
    }
}

fn has_music(step: &[Heard]) -> bool {
    step.iter().any(|h| matches!(h.sound, Sound::Music(_)))
}

/// The game is closed, or the program: what sounds fades.
impl Drop for RaceSound {
    fn drop(&mut self) {
        self.hide();
    }
}

#[cfg(test)]
impl RaceSound {
    /// With made-up recordings and engines, for a made-up race.
    pub fn made_up(output: Box<dyn Output>) -> Self {
        use tmds_core::sound::{ENGINE_GEARS, EngineRange};
        let layer = |start, release| EngineRange {
            max_volume: 110,
            start,
            sustain: start,
            decay: release,
            release,
        };
        let layers = [layer(0, 2000), layer(1500, 7000), layer(5000, 20_000)];
        let kit = Kit {
            env: Environment::Stadium,
            rules: Rules {
                engine: EngineSounds {
                    max_rpm: 9000,
                    reverse: 0,
                    gears: [layers; ENGINE_GEARS],
                },
                side: SideTables::made_up(),
                gear_speeds: [10, 20, 30, 40, 50, 60].map(|v| v << 12),
                lengths: Vec::new(),
            },
            bank: Arc::new(Bank::waves(Environment::Stadium)),
        };
        let mut sound = Self::on(output);
        sound.kit = Some(kit);
        sound
    }

    /// So much time has passed since anything was heard, or a device was lost.
    pub fn wait(&mut self, by: Duration) {
        let earlier =
            |t: &mut Instant| *t = t.checked_sub(by).expect("the computer runs for longer");
        self.quiet.iter_mut().for_each(earlier);
        self.lost.iter_mut().for_each(earlier);
        self.next_try.iter_mut().for_each(earlier);
    }
}
