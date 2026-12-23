//! A track with the line along it: the made-up one, or a race of the visitor's own ROM.

use tmds_core::cars::CarLibrary;
use tmds_core::ghosts::load_medals;
use tmds_core::rom::Rom;
use tmds_core::tracks::{PlaceOptions, TrackKind, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_sim::World;

use crate::line::Line;
use crate::made_up;

/// The name of the track that needs no game.
pub const MADE_UP: &str = "made-up";

/// Where the line comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum LineFrom {
    /// The path of a medal ghost: 0 bronze, 1 silver, 2 gold. The made-up track has its own middle instead.
    Medal(usize),
    /// Places in metres.
    Points(Vec<[f64; 3]>),
}

pub struct Course {
    pub name: String,
    pub world: World,
    pub line: Line,
    /// How long somebody drives here, to choose a time limit by: the ghost, or a guess from the line's length.
    pub seconds: f32,
}

impl Course {
    /// `rom` is only read for tracks of the game.
    pub fn load(name: &str, rom: Option<&[u8]>, from: &LineFrom) -> Result<Self, String> {
        let mut path = None;
        let world = if name == MADE_UP {
            made_up::world().map_err(|e| e.to_string())?
        } else {
            let (world, medal) = race(name, rom, Some(from))?;
            path = medal;
            world
        };
        let path = match (from, path) {
            (LineFrom::Points(points), _) => points
                .iter()
                .map(|p| {
                    let raw = p.map(|c| c * 4096.0);
                    // Beyond the edge of the world nothing drives.
                    let inside = raw.iter().all(|c| c.abs() < 4_194_304.0);
                    inside.then(|| raw.map(|c| c as i32))
                })
                .collect::<Option<Vec<_>>>()
                .ok_or("a point of the line is outside the world")?,
            (_, Some(path)) => path,
            (_, None) => made_up::path(),
        };
        let line = Line::new(&path, &world).map_err(|e| format!("{name}: {e}"))?;
        let seconds = if name == MADE_UP || matches!(from, LineFrom::Points(_)) {
            line.finish_m() / 20.0
        } else {
            path.len() as f32 / 60.0
        };
        Ok(Self {
            name: name.to_owned(),
            world,
            line,
            seconds,
        })
    }
}

impl Course {
    /// How long an episode may last unless told otherwise: with room for a beginner's detours.
    pub fn time_limit_s(&self) -> f32 {
        self.seconds * 2.5 + 10.0
    }
}

/// A track without a line, also one that has no medal ghosts.
pub fn world(name: &str, rom: Option<&[u8]>) -> Result<World, String> {
    if name == MADE_UP {
        return made_up::world().map_err(|e| e.to_string());
    }
    race(name, rom, None).map(|r| r.0)
}

type Path = Vec<[i32; 3]>;

fn race(
    name: &str,
    rom: Option<&[u8]>,
    from: Option<&LineFrom>,
) -> Result<(World, Option<Path>), String> {
    let bytes = rom.ok_or_else(|| {
        format!(
            "{name} is a track of the game: it needs your own ROM (rom=, or the variable TMDS_ROM)"
        )
    })?;
    let text = |e: &dyn std::fmt::Display| format!("{name}: {e}");
    let source = TrackSource::parse(name)
        .filter(TrackSource::has_track_table)
        .ok_or_else(|| {
            format!("there is no track {name:?}; they are called like sta/easy/0, des/hard/2 or ral/bonus/1")
        })?;
    let rom = Rom::open(bytes).map_err(|e| text(&e))?;
    let vfs = Vfs::from_rom(&rom).map_err(|e| text(&e))?;
    let tracks = TrackLibrary::from_rom(&rom, &vfs).map_err(|e| text(&e))?;
    let cars = CarLibrary::from_vfs(&vfs).map_err(|e| text(&e))?;
    let track = tracks
        .load(&vfs, &source, PlaceOptions::default())
        .map_err(|e| text(&e))?;
    let world = World::load(&vfs, &tracks, &cars, &track).map_err(|e| text(&e))?;
    let path = match from {
        None | Some(LineFrom::Points(_)) => None,
        Some(LineFrom::Medal(_)) if source.kind != TrackKind::Race => {
            return Err(format!(
                "{name} has no medal ghosts: give the line as points"
            ));
        }
        Some(LineFrom::Medal(medal)) => {
            let ghosts = load_medals(&vfs, &source).map_err(|e| text(&e))?;
            Some(ghosts[*medal].positions().collect())
        }
    };
    Ok((world, path))
}
