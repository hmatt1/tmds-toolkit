//! What somebody asks for by a name, for the command line and for programs. The app knows what it shows.

use tmds_core::cars::{CarLibrary, Look, SKINS};
use tmds_core::pieces::Environment;
use tmds_core::tracks::{PlaceOptions, TimeOfDay, TrackLibrary, TrackSource};
use tmds_core::vfs::Vfs;
use tmds_render::ModelTransform;
use tmds_render::presets::{ModelKind, Preset};

use crate::adapter::model_kind;
use crate::convert::race_colours;
use crate::things::{self, BlockLook, Thing, TrackLook};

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

/// The names of a car's looks, as the app's `--select` has them.
const LOOKS: [(&str, Look); 4] = [
    ("race", Look::RaceNear),
    ("others", Look::RaceFar),
    ("shop", Look::Shop),
    ("choose", Look::SkinSelect),
];

/// How names are written, for whoever has written one that is none.
pub const EXAMPLES: &str = "a block like sta/0x07, a car like desert/3 or desert/3/shop, a track like sta/easy/0, or a model's path like graphics/tracks/sta/road.nsbmd";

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
    /// The simpler models that the game shows from far away.
    pub distance: bool,
    /// The shapes that cars drive on, too.
    pub collision: bool,
    /// Of a track. Its own, if nobody says so.
    pub time_of_day: Option<TimeOfDay>,
}

/// Puts it together. `title`: a track's name for people.
///
/// # Errors
/// In words: there is no such thing, it does not have what was wished for, or a file cannot be read.
pub fn make(
    what: &What,
    w: &Wishes,
    vfs: &Vfs<'_>,
    library: &TrackLibrary,
    cars: &CarLibrary,
    title: impl Fn(&TrackSource) -> String,
) -> Result<Thing, String> {
    let read = |p: &str| vfs.read_path(p).ok().map(|b| b.into_owned());
    let race = |env: Environment| {
        let all = race_colours(&read)?;
        Ok::<_, String>(Preset::Race(all[env.index()]))
    };
    let only = |wished: bool, what: &str| {
        let text = || Err(format!("only {what}"));
        if wished { text() } else { Ok(()) }
    };
    let is_block = matches!(what, What::Block(..));
    let is_track = matches!(what, What::Track(_));
    only(w.raised && !is_block, "blocks can be raised")?;
    let two = is_block || is_track;
    only(
        w.collision && !two,
        "blocks and tracks have a collision shape",
    )?;
    only(
        w.time_of_day.is_some() && !is_track,
        "tracks have a time of day",
    )?;
    match what {
        What::Model(name) => {
            only(
                w.distance,
                "blocks, cars and tracks have models for the distance",
            )?;
            let paths = [name.clone(), format!("graphics/{name}.nsbmd")];
            let mut found = paths.into_iter().filter(|p| read(p).is_some());
            let path = found
                .next()
                .ok_or_else(|| format!("there is no {name}: name {EXAMPLES}"))?;
            let low = path.to_ascii_lowercase();
            let env = Environment::ALL
                .into_iter()
                .find(|e| low.contains(&format!("/{}", e.short_name().to_ascii_lowercase())));
            let preset = match model_kind(&path) {
                ModelKind::Car => Preset::CarViewer,
                ModelKind::TrackOrMisc => race(env.unwrap_or(Environment::Stadium))?,
                ModelKind::Other => Preset::Neutral,
            };
            things::model(&path, preset, &read)
        }
        What::Block(env, id) => {
            let look = BlockLook {
                raised: w.raised.then_some(0),
                distance: w.distance,
                collision: w.collision,
            };
            let has_raised = library.catalog.env(*env).pieces.get(id);
            let has_raised = has_raised.is_none_or(|p| !p.raised_models(*env).is_empty());
            if w.raised && !has_raised {
                return Err("this block looks the same above the ground".into());
            }
            let at = ModelTransform::default();
            things::block((*env, *id), look, at, race(*env)?, &library.catalog, &read)
        }
        What::Car(car, skin, look) => {
            let look = if w.distance { Look::RaceFar } else { *look };
            let preset = match look {
                Look::RaceNear | Look::RaceFar => race(*car)?,
                Look::Shop | Look::SkinSelect => Preset::CarViewer,
            };
            things::car((*car, *skin, look), false, preset, cars, &read)
        }
        What::Track(source) => {
            let track = library.load(vfs, source, PlaceOptions::default());
            let track = track.map_err(|e| e.to_string())?;
            let time = w.time_of_day.unwrap_or(track.table.time_of_day);
            let scene = library.scene(track.table.environment, time);
            let scene = scene.map_err(|e| e.to_string())?;
            let look = TrackLook {
                distance: w.distance,
                collision: w.collision,
            };
            Ok(things::track(title(source), &track, &scene, look, &read))
        }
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
