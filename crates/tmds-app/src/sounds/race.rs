//! The sound of the race on the screen: from the session's state to the device.
//!
//! The view that shows the race has a [`RaceSound`] and calls [`RaceSound::turn`] in every pass, and [`RaceSound::rest`] when it is not shown.
//! Nothing is read or opened before somebody switches the sound on.

use std::rc::Rc;
use std::sync::Arc;

use tmds_core::cars::CarLibrary;
use tmds_core::pieces::Environment;
use tmds_core::sound::{EngineSounds, SOUND_DATA_PATH, SideTables, SoundLibrary};
use tmds_core::tracks::Chase1Params;
use tmds_session::heard::{Rules, Sound};
use tmds_session::listener::CameraParams;
use tmds_session::{Eyes, Listening, Studio, Turn};
use web_time::{Duration, Instant};

use super::mixer::Bank;
use super::output::{Output, output};
use crate::rom_source::RomSource;

/// A device that is lost sooner than this after the last one was lost is not worth another try.
const AGAIN: Duration = Duration::from_secs(10);

/// What the game's files give for the sounds of one kind of car.
pub(super) struct Kit {
    env: Environment,
    rules: Rules,
    camera: CameraParams,
    pub(super) bank: Arc<Bank>,
}

impl Kit {
    pub(super) fn read(
        rom: &RomSource,
        env: Environment,
        chase: Chase1Params,
    ) -> Result<Self, String> {
        rom.with_views(|rom, vfs| -> Result<Self, String> {
            let archive = rom
                .file(SOUND_DATA_PATH)
                .ok_or_else(|| format!("{SOUND_DATA_PATH} is missing"))?;
            let library = SoundLibrary::parse(archive).map_err(|e| e.to_string())?;
            // Any ghost can have any horn.
            let sounds = (0..8).flat_map(|horn| Sound::of_a_race(env, horn));
            let bank = Bank::new(archive, &library, sounds)?;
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
                camera: CameraParams::from_vfs(vfs, chase, env)?,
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
    volume: f64,
    driving: bool,
    /// When a device was lost last.
    lost: Option<Instant>,
    /// Why there is no sound, until it is switched off.
    error: Option<String>,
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
            volume: 0.0,
            driving: false,
            lost: None,
            error: None,
        }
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
    }

    /// Once in every pass, after the clock has moved. `eyes`: the picture's camera; without it the ears are where the game's camera is.
    pub fn turn(&mut self, studio: &Studio, rom: Option<&Rc<RomSource>>, eyes: Option<&Eyes>) {
        let (on, has_race) = {
            let s = studio.read();
            (s.stage.sound.on, s.race.is_some())
        };
        if !on {
            // The device is somebody else's to use, and the next try is a new one.
            self.rest();
            self.error = None;
            return;
        }
        if !has_race || rom.is_none() && self.kit.is_none() {
            return self.rest();
        }
        if self.error.is_some() {
            return;
        }
        if let Err(e) = self.try_turn(studio, rom, eyes) {
            self.rest();
            self.error = Some(e);
        }
    }

    fn try_turn(
        &mut self,
        studio: &Studio,
        rom: Option<&Rc<RomSource>>,
        eyes: Option<&Eyes>,
    ) -> Result<(), String> {
        if let Some(e) = self.output.take_error() {
            // Headphones were pulled out, or the like: there may be another device now.
            if self
                .lost
                .replace(Instant::now())
                .is_some_and(|t| t.elapsed() < AGAIN)
            {
                return Err(e);
            }
            self.rest();
        }
        let s = studio.read();
        let Some(race) = &s.race else {
            return Ok(());
        };
        if self.kit.as_ref().is_none_or(|k| k.env != race.env) {
            let rom = rom.ok_or("no game is open")?;
            self.kit = Some(Kit::read(rom, race.env, race.chase)?);
            self.listening = None;
        }
        let Some(kit) = &self.kit else {
            return Ok(());
        };
        // It is heard about as loud as the slider stands high.
        let volume = s.stage.sound.volume.powi(2);
        let driving = s.drive.is_on();
        if !self.is_open {
            // Now, and not when it plays: a device takes a moment to open.
            self.output.open(&kit.bank, volume as f32)?;
            self.is_open = true;
            (self.volume, self.driving) = (volume, driving);
            self.output.set_driving(driving);
        }
        if self.volume != volume {
            self.volume = volume;
            self.output.set_volume(volume as f32);
        }
        if self.driving != driving {
            self.driving = driving;
            self.output.set_driving(driving);
        }
        let is_new = self.listening.as_ref().is_none_or(|l| !l.is_of(race));
        if is_new {
            // Another kind of car may have other recordings.
            self.output.open(&kit.bank, volume as f32)?;
            self.listening = Some(Listening::new(&s, race, kit.rules.clone(), kit.camera));
        }
        let Some(listening) = &mut self.listening else {
            return Ok(());
        };
        let turn = listening.turn(&s, eyes);
        drop(s);
        studio.want_sounds(listening.wanted());
        let steps = match turn {
            Turn::Silence => {
                self.silence();
                return Ok(());
            }
            Turn::Anew(steps) => {
                self.silence();
                steps
            }
            Turn::On(steps) => steps,
        };
        self.is_silent &= steps.is_empty();
        for step in &steps {
            self.output.push(step);
        }
        Ok(())
    }

    fn silence(&mut self) {
        if !std::mem::replace(&mut self.is_silent, true) {
            self.output.silence();
        }
    }
}

/// The game is closed, or the program: what sounds fades.
impl Drop for RaceSound {
    fn drop(&mut self) {
        self.rest();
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
            camera: CameraParams::default(),
            bank: Arc::new(Bank::default()),
        };
        let mut sound = Self::on(output);
        sound.kit = Some(kit);
        sound
    }
}
