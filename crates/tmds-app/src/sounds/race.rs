//! The sound of the race on the screen: from the session's state to the device.
//!
//! Whoever owns the session's clock has a [`RaceSound`] and calls [`RaceSound::turn`] after each move of it. Nothing is read or opened
//! before somebody switches the sound on.

use std::rc::Rc;
use std::sync::Arc;

use tmds_core::cars::CarLibrary;
use tmds_core::pieces::Environment;
use tmds_core::sound::{EngineSounds, SOUND_DATA_PATH, SideTables, SoundLibrary};
use tmds_session::heard::{Rules, Sound};
use tmds_session::listener::{CameraParams, seen_from};
use tmds_session::{Listening, Race, State, Turn, View};
use tmds_sim::World;

use super::mixer::Bank;
use super::output::{Output, output};
use crate::rom_source::RomSource;

/// What the game's files give for the sounds of one kind of car.
pub(super) struct Kit {
    env: Environment,
    rules: Rules,
    camera: CameraParams,
    pub(super) bank: Arc<Bank>,
}

impl Kit {
    pub(super) fn read(rom: &RomSource, race: &Race) -> Result<Self, String> {
        let env = race.env;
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
                camera: CameraParams::from_vfs(vfs, race.chase, env)?,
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
    /// Whether the last turn was silent.
    is_silent: bool,
    volume: f64,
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
            is_silent: true,
            volume: 0.0,
            error: None,
        }
    }

    /// The game is closed: nothing of it stays.
    pub fn close_game(&mut self) {
        self.output.close();
        (self.kit, self.listening, self.error) = (None, None, None);
        self.is_silent = true;
    }

    /// Why there is no sound, for the panel.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Once after the clock has moved. `world`: what the track is driven on, asked for once per race; without it skids, crashes and boosts
    /// of ghosts without buttons are not known. `view`: the picture's camera; without it the ears are where the game's camera is.
    pub fn turn(
        &mut self,
        s: &State,
        rom: Option<&Rc<RomSource>>,
        world: impl FnOnce(&Race) -> Option<World>,
        view: Option<&View>,
    ) {
        let wants = s.stage.sound;
        if !wants.on {
            // The device is somebody else's to use, and the next try is a new one.
            self.output.close();
            (self.listening, self.error, self.is_silent) = (None, None, true);
            return;
        }
        if self.error.is_some() {
            return;
        }
        if let Err(e) = self.try_turn(s, rom, world, view) {
            self.output.close();
            (self.listening, self.is_silent) = (None, true);
            self.error = Some(e);
        }
    }

    fn try_turn(
        &mut self,
        s: &State,
        rom: Option<&Rc<RomSource>>,
        world: impl FnOnce(&Race) -> Option<World>,
        view: Option<&View>,
    ) -> Result<(), String> {
        if let Some(e) = self.output.take_error() {
            return Err(e);
        }
        let (Some(race), Some(rom), true) = (&s.race, rom, s.stage.transport.playing) else {
            self.silence();
            return Ok(());
        };
        if self.kit.as_ref().is_none_or(|k| k.env != race.env) {
            self.kit = Some(Kit::read(rom, race)?);
            self.listening = None;
        }
        let Some(kit) = &self.kit else {
            return Ok(());
        };
        if self.listening.as_ref().is_none_or(|l| !l.is_of(race)) {
            let new = Listening::new(race, kit.rules.clone(), kit.camera, world(race));
            self.listening = Some(new);
        }
        let volume = s.stage.sound.volume;
        self.output.open(&kit.bank, volume as f32)?;
        if self.volume != volume {
            self.volume = volume;
            self.output.set_volume(volume as f32);
        }
        let Some(listening) = &mut self.listening else {
            return Ok(());
        };
        let eyes = view.map(seen_from);
        let steps = match listening.turn(s, eyes.as_ref()) {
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
        self.is_silent = false;
        for step in steps {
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
