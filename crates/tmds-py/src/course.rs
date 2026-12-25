//! A track with everything that is worked out from it once: the tree of boxes for rays, and the distances to the finish. The made-up one, or
//! one of the visitor's own ROM.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use tmds_core::cars::CarLibrary;
use tmds_core::ghosts::load_medals;
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TrackKind, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_sim::World;

use crate::made_up;
use crate::tree::Tree;
use crate::way::{VERSIONS, Way};

/// The name of the track that needs no game.
pub const MADE_UP: &str = "made-up";

pub struct Course {
    /// As on the command line: `sta/easy/0`.
    pub name: String,
    pub world: World,
    pub tree: Tree,
    /// One for each of [`VERSIONS`], and all of them at the same time: agents of old ones go on driving.
    ways: [OnceLock<Result<Way, String>>; VERSIONS.len()],
    /// The times of bronze, silver and gold in seconds, only for comparing afterwards.
    pub medals_s: Option<[f32; 3]>,
}

/// A way with a longer flight in it is doubted.
const LONG_FLIGHT_M: f32 = 80.0;

const ENVIRONMENTS: [(&str, &str); 3] = [("stadium", "sta"), ("desert", "des"), ("rally", "ral")];
const GROUPS: [&str; 6] = ["practice", "easy", "medium", "hard", "extreme", "bonus"];

/// The command line's name for a track, also from the app's: `Stadium B1` is `sta/easy/0`. Other names are given back as they are.
pub fn track_name(name: &str) -> String {
    let small = name.trim().to_ascii_lowercase().replace([' ', '_'], "");
    for (long, short) in ENVIRONMENTS {
        let Some(&[group @ b'a'..=b'f', ref number @ ..]) =
            small.strip_prefix(long).map(str::as_bytes)
        else {
            continue;
        };
        let number = std::str::from_utf8(number)
            .ok()
            .and_then(|n| n.parse::<u32>().ok());
        if let Some(n @ 1..) = number {
            return format!("{short}/{}/{}", GROUPS[usize::from(group - b'a')], n - 1);
        }
    }
    name.trim().to_owned()
}

type Key = (String, Option<PathBuf>);

impl Course {
    /// The same one again when it is asked for again. **Nothing is kept in a file:** it takes less than a second, and what is worked out from
    /// the game's data stays in memory.
    pub fn load(name: &str, rom: Option<&Path>) -> Result<Arc<Self>, String> {
        static LOADED: Mutex<Option<HashMap<Key, Arc<Course>>>> = Mutex::new(None);
        let key = (track_name(name), rom.map(Path::to_owned));
        let mut loaded = LOADED.lock().map_err(|e| e.to_string())?;
        let loaded = loaded.get_or_insert_default();
        if let Some(course) = loaded.get(&key) {
            return Ok(Arc::clone(course));
        }
        let bytes = rom
            .map(|p| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display())))
            .transpose()?;
        let course = Arc::new(Self::new(&key.0, bytes.as_deref())?);
        loaded.insert(key, Arc::clone(&course));
        Ok(course)
    }

    /// `rom` is only read for tracks of the game.
    pub fn new(name: &str, rom: Option<&[u8]>) -> Result<Self, String> {
        let (world, medals_s) = if name == MADE_UP {
            (made_up::world().map_err(|e| e.to_string())?, None)
        } else {
            of_the_game(name, rom)?
        };
        Ok(Self {
            name: name.to_owned(),
            tree: Tree::new(&world.track),
            world,
            ways: std::array::from_fn(|_| OnceLock::new()),
            medals_s,
        })
    }

    /// The distances of a version, worked out when they are first asked for.
    pub fn way(&self, version: u32) -> Result<&Way, String> {
        let i = VERSIONS.iter().position(|v| *v == version);
        let i = i.ok_or_else(|| {
            format!(
                "there is no version {version} of the distances, only {VERSIONS:?}: this toolkit is older than what asks for it"
            )
        })?;
        let way = self.ways[i].get_or_init(|| Way::new(&self.world, &self.tree, version));
        way.as_ref().map_err(|e| format!("{}: {e}", self.name))
    }

    /// What makes the track this one and no other: its layout's SHA-1 (`docs/formats/studio-ghost.md` 2.5).
    pub fn fingerprint(&self) -> Option<[u8; 20]> {
        self.world
            .track
            .id
            .as_ref()
            .map(|id| id.layout.fingerprint())
    }

    /// Whether a track is kept back for tests when this share of tracks is. It goes by the track alone, so no choice of tracks can train on
    /// what another one tests.
    pub fn is_kept_back(&self, share: f64) -> bool {
        let f = self.fingerprint().unwrap_or_default();
        let number = u64::from_be_bytes(std::array::from_fn(|i| f[i]));
        (number as f64) / (u64::MAX as f64) < share
    }

    /// How long the test for finished agents lets a car drive: twice the time of the bronze medal. It is the one measure of a track that rests
    /// neither on the distances nor on an agent; nobody sees it or learns from it.
    pub fn test_limit_s(&self) -> f32 {
        match self.medals_s {
            Some(medals) => 2.0 * medals[0],
            None if self.name == MADE_UP => 60.0,
            None => 240.0,
        }
    }

    /// What a person should know before trusting the distances; empty when there is nothing. See `docs/studio/training.md` 4.
    pub fn doubts(&self, version: u32) -> Result<Vec<String>, String> {
        let way = self.way(version)?;
        let r = &way.report;
        let mut out = Vec::new();
        // Shorter ones are nearly always real jumps: measured in `tests/way.rs` against the ways that gold drove.
        // From version 2 on it says too little: `tmds-train` tells what came of it.
        if version == 1 && r.longest_m > LONG_FLIGHT_M {
            out.push(format!(
                "its way rests on a flight of {:.0} m, and nobody has proven that a car can make it",
                r.longest_m
            ));
        }
        Ok(out)
    }
}

fn of_the_game(name: &str, rom: Option<&[u8]>) -> Result<(World, Option<[f32; 3]>), String> {
    let source = TrackSource::parse(name)
        .filter(TrackSource::has_track_table)
        .ok_or_else(|| {
            format!("there is no track {name:?}; they are called like \"Stadium B1\" or \"sta/easy/0\", and \"made-up\" needs no game")
        })?;
    let bytes = rom.ok_or_else(|| {
        format!("{name} is a track of the game: it needs your own ROM (rom=, or the variable TMDS_ROM); \"made-up\" needs none")
    })?;
    let text = |e: &dyn std::fmt::Display| format!("{name}: {e}");
    let rom = Rom::open(bytes).map_err(|e| text(&e))?;
    let vfs = Vfs::from_rom(&rom).map_err(|e| text(&e))?;
    let tracks = TrackLibrary::from_rom(&rom, &vfs).map_err(|e| text(&e))?;
    let cars = CarLibrary::from_vfs(&vfs).map_err(|e| text(&e))?;
    let track = tracks
        .load(&vfs, &source, PlaceOptions::default())
        .map_err(|e| text(&e))?;
    let world = World::load(&vfs, &tracks, &cars, &track).map_err(|e| text(&e))?;
    let medals = if source.kind == TrackKind::Race {
        let ghosts = load_medals(&vfs, &source).ok();
        ghosts.map(|g| g.map(|g| g.header().finish_time as f32 / 4096.0))
    } else {
        None
    };
    Ok((world, medals))
}
