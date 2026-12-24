//! The effects and the music by name, and what the game does with them (`docs/formats/sound.md` 1, 2).

use super::archive::EffectRecord;
use super::{OUTPUT_EFFECT, Pcm, Song, SoundArchive, SoundError, Wave};
use crate::pieces::Environment;

/// All effect and music names start with this.
const PREFIX: &str = "SEQARC_";

/// Groups to browse by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SoundGroup {
    Menus,
    Editor,
    Race,
    Engines,
    Horns,
    Ambience,
    /// A name this tool does not know. None on the supported ROM.
    Other,
}

impl SoundGroup {
    pub const ALL: [Self; 7] = [
        Self::Menus,
        Self::Editor,
        Self::Race,
        Self::Engines,
        Self::Horns,
        Self::Ambience,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Menus => "Menus",
            Self::Editor => "Track editor",
            Self::Race => "Race",
            Self::Engines => "Engines",
            Self::Horns => "Horns",
            Self::Ambience => "Ambience",
            Self::Other => "Other",
        }
    }
}

/// What the game does with a recording while it plays (2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Playback {
    /// Nothing: this is what one hears in the game.
    AsRecorded,
    /// Volume and pitch follow the engine every frame.
    Engine,
    /// Fades in and out with the skid.
    Skid,
    /// Volume by the force of the crash. One of them is also played in the editor, unchanged.
    Crash { also_in_editor: bool },
    /// Played at the player's own car only; volume and pan by the car's place.
    Horn,
    /// No code plays it.
    Never,
    /// An effect this tool does not know, so what the game does with it is not known either. None on the supported ROM.
    Unknown,
}

impl Playback {
    /// Whether the game changes it while driving, so that the recording is not what one hears in a race. Every such
    /// sound also gets its volume and pan from its place relative to the camera.
    pub fn changes_while_driving(self) -> bool {
        !matches!(self, Self::AsRecorded | Self::Never | Self::Unknown)
    }

    /// Whether the main program is known to play it.
    pub fn is_used(self) -> bool {
        !matches!(self, Self::Never | Self::Unknown)
    }

    /// A sentence for people.
    pub fn label(self) -> &'static str {
        match self {
            Self::AsRecorded => "played as recorded",
            Self::Engine => "in a race, volume and pitch follow the engine",
            Self::Skid => "in a race, fades in and out with the skid",
            Self::Crash {
                also_in_editor: false,
            } => "in a race, louder the harder the crash",
            Self::Crash {
                also_in_editor: true,
            } => "in a race, louder the harder the crash; in the editor as recorded",
            Self::Horn => "in a race, your own car's only; volume and pan by the car's place",
            Self::Never => "not used by the game",
            Self::Unknown => "unknown",
        }
    }
}

/// One effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundEffect {
    /// Archive and name in lower case, without the archive's `SEQARC_`: `driving/countdown_1`. The names alone repeat.
    pub id: String,
    /// The game's names.
    pub archive: String,
    pub name: String,
    /// This tool's title.
    pub title: String,
    pub group: SoundGroup,
    pub playback: Playback,
    /// The recording: length, rate and loop without decoding.
    pub wave: Wave,
}

impl SoundEffect {
    /// The samples. `archive` is the file the library was read from.
    pub fn decode(&self, archive: &[u8]) -> Result<Pcm, SoundError> {
        self.wave.decode(archive)
    }
}

/// A piece of music. It is stored as notes, not as sound: [`super::Song`] reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Music {
    /// The name in lower case, without its `SEQARC_`: `stadiummusic`.
    pub id: String,
    /// The game's name.
    pub name: String,
    /// This tool's title.
    pub title: String,
}

impl Music {
    /// Reads its notes and instruments. `archive` is the file the library was read from.
    pub fn open(&self, archive: &[u8]) -> Result<Song, SoundError> {
        Song::open(
            archive,
            &SoundArchive::parse(archive)?,
            &self.name,
            self.locked(),
        )
    }

    /// The channels that the game's output effect takes from it (5.4). In the menus it does not run before the first race.
    pub fn locked(&self) -> u16 {
        if self.id == "frontendmusic" {
            0
        } else {
            OUTPUT_EFFECT
        }
    }

    /// When the game plays it (5.7).
    pub fn played(&self) -> &'static str {
        match self.id.as_str() {
            "frontendmusic" => "in all menus",
            "stadiummusic" => "on Stadium tracks",
            "desertmusic" => "on Desert tracks",
            "rallymusic" => "on Rally tracks",
            _ => "unknown",
        }
    }
}

/// The effects and the music of an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundLibrary {
    /// By group.
    pub effects: Vec<SoundEffect>,
    pub music: Vec<Music>,
}

impl SoundLibrary {
    /// Reads the names and places of an `.sdat` file ([`super::SOUND_DATA_PATH`]).
    pub fn parse(archive: &[u8]) -> Result<Self, SoundError> {
        Self::from_archive(&SoundArchive::parse(archive)?)
    }

    /// From an archive already read. Fails for an effect that is more than one plain recording.
    pub fn from_archive(archive: &SoundArchive) -> Result<Self, SoundError> {
        let mut effects = Vec::new();
        for a in &archive.effect_archives {
            let set = short(&a.name);
            for e in a.effects.iter().flatten() {
                let id = format!("{set}/{}", e.name.to_ascii_lowercase());
                let (group, title, playback) = describe(&set, &e.name);
                effects.push(SoundEffect {
                    wave: recording(archive, &id, e)?,
                    id,
                    archive: a.name.clone(),
                    name: e.name.clone(),
                    title,
                    group,
                    playback,
                });
            }
        }
        // Stable: within a group in the archive's order.
        effects.sort_by_key(|e| e.group);
        let music = archive
            .sequences
            .iter()
            .map(|s| Music {
                id: short(&s.name),
                title: match short(&s.name).as_str() {
                    "frontendmusic" => "Menu music".to_owned(),
                    "stadiummusic" => "Stadium race music".to_owned(),
                    "desertmusic" => "Desert race music".to_owned(),
                    "rallymusic" => "Rally race music".to_owned(),
                    _ => s.name.clone(),
                },
                name: s.name.clone(),
            })
            .collect();
        Ok(Self { effects, music })
    }

    /// By [`Music::id`], in any case.
    pub fn piece(&self, id: &str) -> Option<&Music> {
        self.music.iter().find(|m| m.id.eq_ignore_ascii_case(id))
    }

    /// By [`SoundEffect::id`], in any case.
    pub fn effect(&self, id: &str) -> Option<&SoundEffect> {
        self.effects.iter().find(|e| e.id.eq_ignore_ascii_case(id))
    }
}

/// The archive's name without its prefix, in lower case.
fn short(name: &str) -> String {
    name.strip_prefix(PREFIX)
        .unwrap_or(name)
        .to_ascii_lowercase()
}

/// The [`Music::id`] of an environment's race music (`audioManagerLoadRaceSounds`).
pub fn race_music(env: Environment) -> String {
    format!("{}music", env.name().to_ascii_lowercase())
}

/// The one recording behind an effect (4.2): exactly "instrument, note, priority, end", and nothing that would change
/// the recording: the instrument's own note, full volume, no envelope, pan in the middle.
fn recording(archive: &SoundArchive, id: &str, e: &EffectRecord) -> Result<Wave, SoundError> {
    const FULL: u8 = 127;
    const MIDDLE: u8 = 64;
    let synth = |reason| SoundError::NeedsSynthesiser {
        effect: id.to_owned(),
        reason,
    };
    let [
        0x81,
        instrument @ 0..FULL,
        note @ 0..=FULL,
        velocity,
        length,
        0xC6,
        _,
        0xFF,
    ] = e.commands[..]
    else {
        return Err(synth("other commands than instrument, note, priority, end"));
    };
    if length != 0 {
        return Err(synth("the note ends before the recording"));
    }
    let (i, wave) = archive.wave(e.bank, instrument)?;
    if note != i.root_note {
        return Err(synth("the note is transposed"));
    }
    if [velocity, e.volume, i.attack, i.decay, i.sustain] != [FULL; 5] {
        return Err(synth("the volume changes"));
    }
    if i.pan != MIDDLE {
        return Err(synth("the pan is not in the middle"));
    }
    Ok(wave)
}

/// Group, title and use of an effect by its names.
fn describe(set: &str, name: &str) -> (SoundGroup, String, Playback) {
    use Playback::{AsRecorded, Engine, Never, Skid, Unknown};
    use SoundGroup as G;
    let name = name.to_ascii_lowercase();
    let environment = |code: &str| {
        Environment::ALL
            .into_iter()
            .find(|e| e.name().eq_ignore_ascii_case(code))
            .map(Environment::name)
    };
    let crash = |also_in_editor| Playback::Crash { also_in_editor };
    let known = match (set, name.as_str()) {
        ("menu_basic", "menu_move") => (G::Menus, "Move", AsRecorded),
        ("menu_basic", "menu_select") => (G::Menus, "Select", AsRecorded),
        ("menu_basic", "menu_back") => (G::Menus, "Back", AsRecorded),
        ("menu", "menu_error") => (G::Menus, "Not possible", AsRecorded),
        ("menu", "menu_slide") => (G::Menus, "Slide", AsRecorded),
        ("menu", "menu_keypress") => (G::Menus, "Key press", AsRecorded),
        ("editor", "editor_stamp") => (G::Editor, "Place a block", AsRecorded),
        ("editor", "editor_delete") => (G::Editor, "Delete a block", AsRecorded),
        ("editor", "editor_rotate") => (G::Editor, "Rotate a block", AsRecorded),
        ("editor", "editor_piece_select") => (G::Editor, "Choose a block", Never),
        ("driving", "countdown_1") => (G::Race, "Countdown", AsRecorded),
        ("driving", "countdown_2") => (G::Race, "Go", AsRecorded),
        ("driving", "skid_tarmac") => (G::Race, "Skid on tarmac", Skid),
        ("driving", "skid_dirt") => (G::Race, "Skid on dirt", Skid),
        ("driving", "collision_metal_1") => (G::Race, "Crash, metal 1", crash(false)),
        ("driving", "collision_metal_2") => (G::Race, "Crash, metal 2", crash(false)),
        ("driving", "collision_metal_3") => (G::Race, "Crash, metal 3", crash(false)),
        ("driving", "collision_wood_1") => (G::Race, "Crash, wood", crash(true)),
        _ => {
            let car = set.strip_prefix("car_").and_then(environment);
            let ambience = set.strip_prefix("amb_").and_then(environment);
            let horn = set
                .strip_prefix("horn_")
                .and_then(|n| n.parse::<u8>().ok())
                .filter(|n| *n < HORNS);
            let race = |env, what, playback| (G::Race, format!("{env}: {what}"), playback);
            let engine = |car, revs| (G::Engines, format!("{car} car: {revs}"), Engine);
            let (group, title, playback) = match (environment(set), car, ambience, horn, &*name) {
                (Some(env), .., "checkpoint") => race(env, "checkpoint", AsRecorded),
                (Some(env), .., "lap") => race(env, "lap", Never),
                (Some(env), .., "speedboost") => race(env, "speed boost", AsRecorded),
                (_, Some(car), .., "car_idle") => engine(car, "idling"),
                (_, Some(car), .., "car_low") => engine(car, "low revs"),
                (_, Some(car), .., "car_med") => engine(car, "medium revs"),
                (_, _, Some(env), _, "ambient") => {
                    (G::Ambience, format!("{env} ambience"), AsRecorded)
                }
                // Counted from 1, like the skins on the game's screens.
                (_, _, _, Some(n), "horn") => (G::Horns, format!("Horn {}", n + 1), Playback::Horn),
                _ => (G::Other, format!("{set}: {name}"), Unknown),
            };
            return (group, title, playback);
        }
    };
    (known.0, known.1.to_owned(), known.2)
}

const HORNS: u8 = 8;

/// The [`SoundEffect::id`] of a skin's horn: the skin's folder number (0..15) modulo 8 (`InGameMode::enter`).
pub fn horn_for_skin(skin: u8) -> String {
    format!("horn_{:02}/horn", skin % HORNS)
}

/// The [`SoundEffect::id`]s of a car's engine: idling, low and medium revs. In a race all three play together.
pub fn engine_sounds(car: Environment) -> [String; 3] {
    let car = car.name().to_ascii_lowercase();
    ["idle", "low", "med"].map(|s| format!("car_{car}/car_{s}"))
}
