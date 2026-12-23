//! What the sounds of a race are made with besides the recordings (`docs/formats/race-sound.md`): the engine's three layers from
//! `config/caraudio`, and the two tables by which a sound at the side is placed and dimmed.

use crate::lua::{self, Evaluated, TableId, Value};
use crate::pieces::Environment;
use crate::rom::{Rom, sha1_hex};
use crate::tracks::fx;
use crate::vfs::Vfs;

use super::SoundError;

/// The script with the engine's layers.
pub const CAR_AUDIO_PATH: &str = "Scripts/config/caraudio.luac";
/// Gears the game keeps layers for.
pub const ENGINE_GEARS: usize = 6;

/// When one layer of the engine is heard: silent below `start` and above `release`, at `max_volume` from `sustain` to `decay`.
/// Revolutions a minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineRange {
    /// 0 to 127.
    pub max_volume: i32,
    pub start: i32,
    pub sustain: i32,
    pub decay: i32,
    pub release: i32,
}

/// The engine of one kind of car.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineSounds {
    pub max_rpm: i32,
    /// Index into `gears` for driving backwards.
    pub reverse: usize,
    /// Per gear, the first one first: idle, low, medium.
    pub gears: [[EngineRange; 3]; ENGINE_GEARS],
}

impl EngineSounds {
    /// `carAudioLoadParams`. An own table for each gear, the last one also for the gears after it, or one for all.
    pub fn from_vfs(vfs: &Vfs<'_>, car: Environment) -> Result<Self, SoundError> {
        let config = |reason: String| SoundError::Config {
            path: CAR_AUDIO_PATH,
            reason,
        };
        let bytes = vfs
            .read_path(CAR_AUDIO_PATH)
            .map_err(|e| config(e.to_string()))?;
        Self::from_script(&bytes, car)
    }

    /// From the bytes of [`CAR_AUDIO_PATH`].
    pub fn from_script(bytes: &[u8], car: Environment) -> Result<Self, SoundError> {
        let config = |reason: String| SoundError::Config {
            path: CAR_AUDIO_PATH,
            reason,
        };
        let chunk = lua::Chunk::parse(bytes).map_err(|e| config(e.to_string()))?;
        let ev = lua::evaluate(&chunk).map_err(|e| config(e.to_string()))?;
        Self::read(&ev, car).map_err(config)
    }

    fn read(ev: &Evaluated, car: Environment) -> Result<Self, String> {
        let Some(Value::Table(all)) = ev.global(b"AudioParams") else {
            return Err("there is no table AudioParams".into());
        };
        let name = car.name();
        let own = ev.entries(all).find_map(|(k, v)| match (k, v) {
            (Value::String(s), Value::Table(t))
                if ev.str(s).eq_ignore_ascii_case(name.as_bytes()) =>
            {
                Some(t)
            }
            _ => None,
        });
        let own = own.ok_or_else(|| format!("there is nothing for the {name} car"))?;
        let max_rpm = number(ev, own, "MaxRPM")? >> 12;
        let gears = match field(ev, own, "Gears") {
            Some(Value::Table(list)) => {
                let mut gears = Vec::new();
                while let Some(Value::Table(t)) = ev
                    .entries(list)
                    .find(|(k, _)| *k == Value::Number((gears.len() as i32 + 1) << 12))
                    .map(|e| e.1)
                {
                    gears.push(layers(ev, t, max_rpm)?);
                    if gears.len() == ENGINE_GEARS {
                        break;
                    }
                }
                gears
            }
            _ => vec![layers(ev, own, max_rpm)?],
        };
        let last = *gears.last().ok_or("Gears is empty")?;
        let reverse = (number(ev, own, "ReverseGear")? >> 12) - 1;
        Ok(Self {
            max_rpm,
            reverse: usize::try_from(reverse)
                .ok()
                .filter(|&g| g < ENGINE_GEARS)
                .ok_or("ReverseGear is not a gear")?,
            gears: std::array::from_fn(|i| gears.get(i).copied().unwrap_or(last)),
        })
    }
}

fn field(ev: &Evaluated, t: TableId, name: &str) -> Option<Value> {
    let is_it = |k: &Value| matches!(k, Value::String(s) if ev.str(*s) == name.as_bytes());
    ev.entries(t).find(|(k, _)| is_it(k)).map(|e| e.1)
}

/// `getNumber`: 0 for what is not there.
fn number(ev: &Evaluated, t: TableId, name: &str) -> Result<i32, String> {
    match field(ev, t, name) {
        None | Some(Value::Nil) => Ok(0),
        Some(Value::Number(n)) => Ok(n),
        Some(other) => Err(format!("{name} is a {}, not a number", other.type_name())),
    }
}

fn layers(ev: &Evaluated, t: TableId, max_rpm: i32) -> Result<[EngineRange; 3], String> {
    let mut out = Vec::with_capacity(3);
    for name in ["Idle", "RevLow", "RevMed"] {
        let Some(Value::Table(layer)) = field(ev, t, name) else {
            return Err(format!("the table {name} is missing"));
        };
        // `carAudioScaleRpm`: 1024 stands for the highest revolutions.
        let rpm = |key: &str| -> Result<i32, String> {
            let part = fx::div(number(ev, layer, key)?, 0x40_0000).unwrap_or(0);
            Ok(fx::mul(part, max_rpm << 12) >> 12)
        };
        out.push(EngineRange {
            max_volume: (number(ev, layer, "MaxVolume")? >> 12).clamp(0, 127),
            start: rpm("StartRPM")?,
            sustain: rpm("SustainRPM")?,
            decay: rpm("DecayRPM")?,
            release: rpm("ReleaseRPM")?,
        });
    }
    out.try_into().map_err(|_| "three layers".to_owned())
}

/// How a sound at the side is placed and dimmed, by the step of its angle: 0 is in front or behind, 64 is at the side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideTables {
    /// `worldSoundPanByAngle`: half of the pan.
    pub pan: [u8; 65],
    /// `worldSoundVolumeByAngle`: a factor, fx32 raw.
    pub volume: [u16; 65],
}

impl SideTables {
    /// Where they are in the ARM9 program of the supported ROM, and the SHA-1 of their 198 bytes.
    const OFFSET: usize = 0xE_D440;
    const SHA1: &'static str = "6e9780b3067fd53307e0e0d9991e1ce040cfb8c8";

    pub fn from_rom(rom: &Rom<'_>) -> Result<Self, SoundError> {
        let config = |reason: &str| SoundError::Config {
            path: "the ARM9 program",
            reason: reason.to_owned(),
        };
        let bytes = rom
            .arm9()
            .and_then(|b| b.get(Self::OFFSET..Self::OFFSET + 198))
            .ok_or_else(|| config("it is too short for the tables of the sound"))?;
        if sha1_hex(bytes) != Self::SHA1 {
            return Err(config(
                "the tables of the sound are not where they should be",
            ));
        }
        // 65 bytes, 3 of padding, 65 numbers of two bytes.
        Ok(Self {
            pan: std::array::from_fn(|i| bytes[i]),
            volume: std::array::from_fn(|i| {
                u16::from_le_bytes([bytes[68 + 2 * i], bytes[69 + 2 * i]])
            }),
        })
    }

    /// Something like them, for tests and tracks without the game: as far to the side as the angle, and dimmed by 3 dB there.
    pub fn made_up() -> Self {
        Self {
            pan: std::array::from_fn(|i| i.min(63) as u8),
            volume: std::array::from_fn(|i| (4096 - i * 1200 / 64) as u16),
        }
    }
}
