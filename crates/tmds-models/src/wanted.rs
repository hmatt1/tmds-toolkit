//! What somebody asks for by a name, for the command line and for programs. The app knows what it shows.

use tmds_core::cars::{CarLibrary, Look, SKINS};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{PlaceOptions, TimeOfDay, Track, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_render::ModelTransform;
use tmds_render::presets::{ModelKind, Preset};

use crate::adapter::model_kind;
use crate::convert::race_colours;
use crate::place::fx3;
use crate::things::{self, BlockLook, CarLook, LOOKS, Thing, TrackLook, low_path};

/// One thing of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// A model file by its path, or by the game's name for it.
    Model(String),
    Block(Environment, u8),
    /// The skin counts from 0.
    Car(Environment, u8, Look),
    Track(TrackSource),
}

/// How names are written, for whoever has written one that is none.
pub const EXAMPLES: &str = "a block like sta/0x07, a car like desert/3 or desert/3/shop, a track like sta/easy/0 or Stadium B1, or a model's path like graphics/tracks/sta/road.nsbmd";

impl What {
    /// Reads a name: `sta/0x07`, `desert/3/race` (skins count from 1, as in the app), `sta/easy/0`, `graphics/....nsbmd`.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim();
        if let Some(track) = TrackSource::parse(name) {
            return Some(Self::Track(track));
        }
        let is = |e: &Environment, w: &str| {
            w.eq_ignore_ascii_case(e.short_name()) || w.eq_ignore_ascii_case(e.name())
        };
        let mut words = name.split('/');
        let env = words
            .next()
            .and_then(|w| Environment::ALL.into_iter().find(|e| is(e, w)));
        if let (Some(env), Some(number)) = (env, words.next()) {
            let look = words.next();
            if words.next().is_none() {
                let hex = number
                    .strip_prefix("0x")
                    .or_else(|| number.strip_prefix("0X"));
                if let (Some(hex), None) = (hex, look) {
                    return Some(Self::Block(env, u8::from_str_radix(hex, 16).ok()?));
                }
                let skin = number.parse::<u8>().ok().and_then(|n| n.checked_sub(1));
                if let Some(skin) = skin.filter(|s| *s < SKINS) {
                    let look = look.unwrap_or(LOOKS[0].0);
                    let look = LOOKS.iter().find(|l| look.eq_ignore_ascii_case(l.0))?;
                    return Some(Self::Car(env, skin, look.1));
                }
            }
        }
        let is_model = name.to_ascii_lowercase().ends_with(".nsbmd") || name.contains('/');
        is_model.then(|| Self::Model(name.to_owned()))
    }
}

/// How somebody wants it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wishes {
    /// A block as it is built above the ground.
    pub raised: bool,
    /// The simpler models that the game shows from far away, too.
    pub distance: bool,
    /// The shapes that cars drive on, too.
    pub collision: bool,
    /// A track with its ground, its sky and what stands around it.
    pub landscape: bool,
    /// Of a track. Its own, if nobody says so.
    pub time_of_day: Option<TimeOfDay>,
}

/// Why something cannot be had, in words.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    /// The game has no such thing.
    #[error("{0}")]
    NotFound(String),
    /// It has not got what was wished for.
    #[error("{0}")]
    Wish(String),
    /// A file of the game cannot be read.
    #[error("{0}")]
    Unreadable(String),
}

/// Puts it together. `title`: a track's name for people.
///
/// # Errors
/// See [`Refused`].
pub fn make(
    what: &What,
    w: &Wishes,
    vfs: &Vfs<'_>,
    library: &TrackLibrary,
    cars: &CarLibrary,
    title: impl Fn(&TrackSource) -> String,
) -> Result<Thing, Refused> {
    let read = |p: &str| vfs.read_path(p).ok().map(|b| b.into_owned());
    let race = |env: Environment| {
        let all = race_colours(&read).map_err(Refused::Unreadable)?;
        Ok(Preset::Race(all[env.index()]))
    };
    let only = |wished: bool, what: &str| {
        let text = || Err(Refused::Wish(format!("only {what}")));
        if wished { text() } else { Ok(()) }
    };
    let is_block = matches!(what, What::Block(..));
    let is_track = matches!(what, What::Track(_));
    let is_race = matches!(what, What::Car(_, _, Look::RaceNear));
    only(w.raised && !is_block, "blocks can be raised")?;
    only(
        w.collision && !(is_block || is_track),
        "blocks and tracks have a collision shape",
    )?;
    only(
        w.distance && !(is_block || is_track || is_race),
        "blocks, tracks and cars in a race have simpler models",
    )?;
    only(w.landscape && !is_track, "tracks have a landscape")?;
    only(
        w.time_of_day.is_some() && !is_track,
        "tracks have a time of day",
    )?;
    match what {
        What::Model(name) => {
            let paths = [name.clone(), format!("graphics/{name}.nsbmd")];
            let mut found = paths.into_iter().filter(|p| read(p).is_some());
            let none = || Refused::NotFound(format!("the game has no {name}: name {EXAMPLES}"));
            let path = found.next().ok_or_else(none)?;
            let low = path.to_ascii_lowercase();
            let env = Environment::ALL
                .into_iter()
                .find(|e| low.contains(&format!("/{}", e.short_name().to_ascii_lowercase())));
            let preset = match model_kind(&path) {
                ModelKind::Car => Preset::CarViewer,
                ModelKind::TrackOrMisc => race(env.unwrap_or(Environment::Stadium))?,
                ModelKind::Other => Preset::Neutral,
            };
            things::model(&path, preset, &read).map_err(Refused::Unreadable)
        }
        What::Block(env, id) => {
            let none = || Refused::NotFound(format!("{} has no block 0x{id:02x}", env.name()));
            let piece = library.catalog.env(*env).pieces.get(id).ok_or_else(none)?;
            let raised = piece.raised_models(*env).into_iter().next();
            if w.raised && raised.is_none() {
                let text = "this block looks the same above the ground";
                return Err(Refused::Wish(text.into()));
            }
            let raised = raised.filter(|_| w.raised);
            let base = raised.or_else(|| piece.ground_model(*env));
            if w.distance && base.is_none_or(|b| low_path(&b, &read).is_none()) {
                return Err(Refused::Wish("this block has no simpler model".into()));
            }
            let look = BlockLook {
                raised: w.raised.then_some(0),
                distance: w.distance,
                collision: w.collision,
            };
            // Where the app has it, too.
            let at = ModelTransform {
                translation: fx3(library.catalog.model_offset(piece, 0)),
                ..ModelTransform::default()
            };
            let made = things::block((*env, *id), look, at, race(*env)?, &library.catalog, &read);
            made.map_err(Refused::Unreadable)
        }
        What::Car(car, skin, look) => {
            let preset = match look {
                Look::RaceNear | Look::RaceFar => race(*car)?,
                Look::Shop | Look::SkinSelect => Preset::CarViewer,
            };
            let with = CarLook {
                stand: false,
                distance: w.distance,
            };
            let made = things::car((*car, *skin, *look), with, preset, cars, &read);
            made.map_err(Refused::Unreadable)
        }
        What::Track(source) => {
            if source.as_custom().is_some() {
                let text = "the game has no such track: one that somebody has built is in a save or in the track builder";
                return Err(Refused::NotFound(text.into()));
            }
            let on = library.load(vfs, source, PlaceOptions::default());
            let on = on.map_err(|e| Refused::Unreadable(e.to_string()))?;
            track(&on, w, vfs, library, title)
        }
    }
}

/// A track that has been placed, whoever has built it.
///
/// # Errors
/// See [`Refused`].
pub fn track(
    on: &Track,
    w: &Wishes,
    vfs: &Vfs<'_>,
    library: &TrackLibrary,
    title: impl Fn(&TrackSource) -> String,
) -> Result<Thing, Refused> {
    if w.raised {
        return Err(Refused::Wish("only blocks can be raised".into()));
    }
    let time = w.time_of_day.unwrap_or(on.table.time_of_day);
    let scene = library.scene(on.table.environment, time);
    let scene = scene.map_err(|e| Refused::Unreadable(e.to_string()))?;
    let look = TrackLook {
        distance: w.distance,
        collision: w.collision,
        landscape: w.landscape,
    };
    let read = |p: &str| vfs.read_path(p).ok().map(|b| b.into_owned());
    let name = track_name(on, title);
    Ok(things::track(name, on, &scene, look, &read))
}

/// What a track is called in its file: the game's by its name, `Stadium B1`, and one that somebody has built only by what it is, `Stadium track`. A file goes to others,
/// and neither what somebody has called their track nor whose save it is from is for them.
pub fn track_name(on: &Track, title: impl Fn(&TrackSource) -> String) -> String {
    match on.source.as_custom() {
        Some(_) => format!("{} track", on.table.environment.name()),
        None => title(&on.source),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_what_is_meant() {
        use Environment::{Desert, Stadium};
        let is = |name: &str, want: Option<What>| assert_eq!(What::parse(name), want, "{name}");
        is("sta/0x07", Some(What::Block(Stadium, 7)));
        is("Desert/0x1F", Some(What::Block(Desert, 31)));
        is("desert/3", Some(What::Car(Desert, 2, Look::RaceNear)));
        is("des/16/shop", Some(What::Car(Desert, 15, Look::Shop)));
        is(
            "sta/easy/0",
            TrackSource::parse("sta/easy/0").map(What::Track),
        );
        is(
            "Tracks/sta/Road",
            Some(What::Model("Tracks/sta/Road".into())),
        );
        // Not a file by accident: nobody would find the mistake.
        is("sta/3/nothing", None);
        is("sta/0x1FF", None);
        is("something", None);
    }
}
