//! How things are named in commands, and the small types their parameters are made of.

use std::fmt;

use serde::{Deserialize, Deserializer};
use serde_json::Value as Json;
use tmds_core::ghosts::Medal;
use tmds_core::tracks::{TrackKind, TrackSource};

use crate::ghost_looks::GhostFilter;

/// A ghost of a track: one of its medals, or one of the project's own by its number, which is never used again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GhostKey {
    Medal(Medal),
    Number(u32),
}

impl GhostKey {
    pub fn medal(self) -> Option<Medal> {
        match self {
            Self::Medal(m) => Some(m),
            Self::Number(_) => None,
        }
    }

    fn parse(s: &str) -> Option<Self> {
        if let Some(m) = Medal::ALL.into_iter().find(|m| m.name() == s) {
            return Some(Self::Medal(m));
        }
        let digits = s.strip_prefix('g')?;
        // One way to write each: no sign, no leading zero.
        let plain = digits.bytes().all(|b| b.is_ascii_digit()) && !digits.starts_with('0');
        digits.parse().ok().filter(|_| plain).map(Self::Number)
    }
}

impl fmt::Display for GhostKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Medal(m) => f.write_str(m.name()),
            Self::Number(n) => write!(f, "g{n}"),
        }
    }
}

impl From<Medal> for GhostKey {
    fn from(m: Medal) -> Self {
        Self::Medal(m)
    }
}

/// A ghost as a command names it: `gold`, `g12`, or a medal of a certain track, `sta/easy/0:gold`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GhostRef {
    pub track: Option<TrackSource>,
    pub key: GhostKey,
}

impl GhostRef {
    pub(crate) fn parse(s: &str) -> Option<Self> {
        let (track, key) = match s.rsplit_once(':') {
            Some((track, key)) => (Some(track_named(track)?), key),
            None => (None, s),
        };
        let key = GhostKey::parse(key)?;
        // The project's own ghosts have one number for all tracks.
        let fits = track.is_none() || key.medal().is_some();
        fits.then_some(Self { track, key })
    }
}

impl From<GhostKey> for GhostRef {
    fn from(key: GhostKey) -> Self {
        Self { track: None, key }
    }
}

impl From<Medal> for GhostRef {
    fn from(m: Medal) -> Self {
        GhostKey::Medal(m).into()
    }
}

const NO_GHOST_NAME: &str = "a ghost is named gold, silver, bronze, g12, or sta/easy/0:gold";
const NO_GHOSTS_NAME: &str = "ghosts are named gold, silver, bronze, g12, sta/easy/0:gold, own, all, shown, selected, followed, or by a filter";

impl<'de> Deserialize<'de> for GhostRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // What was typed is not repeated: it can be anything.
        Self::parse(&String::deserialize(d)?).ok_or_else(|| serde::de::Error::custom(NO_GHOST_NAME))
    }
}

/// A track as a command names it: `sta/easy/0`, or by its name in the app, `Stadium B1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackName(pub TrackSource);

/// A track by its name in the files, or a layout by its fingerprint (`own/race/stadium/...`). Whoever reads a track's name that a session has given asks this:
/// [`TrackSource::parse`] knows the game's only.
pub fn track_named(name: &str) -> Option<TrackSource> {
    TrackSource::parse(name).or_else(|| TrackSource::parse_own(name))
}

/// What the app calls a track of the game: `Stadium A1`, `Platform B2`.
pub fn track_title(t: &TrackSource) -> String {
    let word = match (t.kind, t.folder_environment) {
        (TrackKind::Race, Some(e)) => e.name(),
        (TrackKind::Platform, _) => "Platform",
        _ => "Puzzle",
    };
    t.display_name(format!("{word} ").as_bytes())
}

impl TrackName {
    /// Reads `sta/easy/0`, or its name in the app, like `Stadium B1`.
    pub fn parse(text: &str) -> Option<Self> {
        let plain = |s: &str| s.replace(char::is_whitespace, "").to_lowercase();
        let wanted = plain(text);
        let by_title = || {
            let mut all = TrackSource::with_track_table().into_iter();
            all.find(|t| plain(&track_title(t)) == wanted)
        };
        track_named(text).or_else(by_title).map(Self)
    }
}

impl<'de> Deserialize<'de> for TrackName {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let track = Self::parse(&String::deserialize(d)?);
        let bad = "a track is named like sta/easy/0, or as the app shows it, like Stadium B1";
        track.ok_or_else(|| serde::de::Error::custom(bad))
    }
}

/// One entry of a parameter that takes several ghosts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Which {
    All,
    /// The project's own of the open track, so without the medals.
    Own,
    Shown,
    Followed,
    /// See `ghosts.select`.
    Selected,
    One(GhostRef),
    /// Those of the open track for which all of it is so.
    Where(GhostFilter),
}

/// One or several ghosts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ghosts(pub Vec<Which>);

impl From<GhostKey> for Ghosts {
    fn from(key: GhostKey) -> Self {
        Self(vec![Which::One(key.into())])
    }
}

impl From<Which> for Ghosts {
    fn from(which: Which) -> Self {
        Self(vec![which])
    }
}

impl FromIterator<GhostKey> for Ghosts {
    fn from_iter<I: IntoIterator<Item = GhostKey>>(keys: I) -> Self {
        Self(keys.into_iter().map(|k| Which::One(k.into())).collect())
    }
}

impl From<Medal> for Ghosts {
    fn from(m: Medal) -> Self {
        GhostKey::Medal(m).into()
    }
}

/// Names in one call.
const MAX_NAMES: usize = 2000;

impl<'de> Deserialize<'de> for Ghosts {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        let names = match Json::deserialize(d)? {
            Json::Array(all) => all,
            one => vec![one],
        };
        if names.is_empty() || names.len() > MAX_NAMES {
            return Err(serde::de::Error::custom("name 1 to 2000 ghosts"));
        }
        let one = |n: Json| match &n {
            Json::Object(_) => {
                let filter = GhostFilter::deserialize(&n).map_err(D::Error::custom)?;
                if filter == GhostFilter::default() {
                    return Err(D::Error::custom("a filter says at least one thing"));
                }
                Ok(Which::Where(filter))
            }
            Json::String(s) => Ok(match s.as_str() {
                "all" => Which::All,
                "own" => Which::Own,
                "shown" => Which::Shown,
                "followed" => Which::Followed,
                "selected" => Which::Selected,
                name => {
                    let one = GhostRef::parse(name).map(Which::One);
                    one.ok_or_else(|| D::Error::custom(NO_GHOSTS_NAME))?
                }
            }),
            _ => Err(D::Error::custom("invalid type")),
        };
        let all: Result<Vec<Which>, D::Error> = names.into_iter().map(one).collect();
        all.map(Self)
    }
}

/// A moment, as an object with one field: `{ "step": 753 }`, `{ "race_s": 12.5 }` or `{ "of": { "ghost": "g12", "race_s": 12.5 } }`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moment {
    /// Steps of the timeline; 0 is where the race clock starts.
    Step(f64),
    /// The timeline in seconds, as the game counts them. The nearest step. This is the race time of every ghost that has no offset.
    RaceS(f64),
    /// A moment of one ghost's own drive, wherever its offset has moved that to.
    Of(OwnMoment),
}

/// A step of a ghost's own drive, or its own race time: one of the two.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(try_from = "WrittenMoment")]
pub struct OwnMoment {
    pub ghost: GhostRef,
    pub step: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenMoment {
    ghost: GhostRef,
    step: Option<f64>,
    race_s: Option<f64>,
}

impl TryFrom<WrittenMoment> for OwnMoment {
    type Error = &'static str;

    fn try_from(w: WrittenMoment) -> Result<Self, Self::Error> {
        let step = match (w.step, w.race_s) {
            (Some(step), None) => step,
            (None, Some(s)) => steps_of(s),
            _ => return Err("a moment of a ghost has either a step or race_s"),
        };
        Ok(Self {
            ghost: w.ghost,
            step,
        })
    }
}

/// The game's own units of time, written as `*_raw`, in seconds: a race time that the game shows as `0:54.12` is 221675, or 54.119873046875. No digit is
/// lost, so equal times are equal.
pub(crate) fn seconds(raw: impl Into<f64>) -> f64 {
    raw.into() / 4096.0
}

/// The step nearest to a time in the game's seconds.
pub(crate) fn steps_of(seconds: f64) -> f64 {
    (seconds * 4096.0 / f64::from(tmds_core::ghosts::TICK)).round()
}

/// A field that can be left out (it stays), `null` (back to its default) or a value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Change<T> {
    #[default]
    Keep,
    Reset,
    To(T),
}

impl<T> From<T> for Change<T> {
    fn from(value: T) -> Self {
        Self::To(value)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Change<T> {
    /// Only called for a field that is there; `#[serde(default)]` makes the others [`Change::Keep`].
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Option::deserialize(d)?.map_or(Self::Reset, Self::To))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghosts_have_one_name_each() {
        for name in ["gold", "silver", "bronze", "g1", "g4000000000"] {
            let key = GhostKey::parse(name).expect(name);
            assert_eq!(key.to_string(), name);
        }
        for bad in [
            "",
            "Gold",
            "g",
            "g0",
            "g01",
            "g+1",
            "g-1",
            "g99999999999",
            "gold ",
            "12",
        ] {
            assert_eq!(GhostKey::parse(bad), None, "{bad:?}");
        }
        let far = GhostRef::parse("sta/easy/0:gold").expect("a medal of a track");
        assert_eq!(far.track, TrackSource::parse("sta/easy/0"));
        for bad in ["sta/easy/0:g1", "nowhere:gold", ":gold", "sta/easy/0:"] {
            assert_eq!(GhostRef::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_track_has_the_apps_name_too() {
        let mut seen = std::collections::BTreeSet::new();
        for t in TrackSource::with_track_table() {
            let title = track_title(&t);
            assert!(seen.insert(title.clone()), "{title}: one for each");
            for name in [
                t.name(),
                title.clone(),
                title.replace(' ', "").to_uppercase(),
            ] {
                assert_eq!(TrackName::parse(&name), Some(TrackName(t)), "{name}");
            }
        }
        let first = TrackSource::parse("sta/practice/0").expect("a race");
        assert_eq!(track_title(&first), "Stadium A1");
        assert_eq!(TrackName::parse("Stadium"), None);
    }

    #[test]
    fn a_field_can_be_left_out_null_or_a_value() {
        #[derive(Deserialize)]
        struct P {
            #[serde(default)]
            shown: Change<bool>,
        }
        let read = |s: &str| serde_json::from_str::<P>(s).expect("reads").shown;
        assert_eq!(read("{}"), Change::Keep);
        assert_eq!(read(r#"{"shown":null}"#), Change::Reset);
        assert_eq!(read(r#"{"shown":false}"#), Change::To(false));
    }

    #[test]
    fn a_moment_has_one_field() {
        let read = |s: &str| serde_json::from_str::<Moment>(s);
        assert_eq!(read(r#"{"step":753}"#).expect("reads"), Moment::Step(753.0));
        assert_eq!(
            read(r#"{"race_s":12.5}"#).expect("reads"),
            Moment::RaceS(12.5)
        );
        let gold = GhostRef::from(Medal::Gold);
        for own in [r#""step":60"#, r#""race_s":1"#] {
            let text = format!(r#"{{"of":{{"ghost":"gold",{own}}}}}"#);
            let of = OwnMoment {
                ghost: gold,
                step: 60.0,
            };
            assert_eq!(read(&text).expect("reads"), Moment::Of(of));
        }
        for bad in [
            "753",
            "{}",
            r#"{"step":1,"race_s":2}"#,
            r#"{"at":1}"#,
            r#"{"of":{"ghost":"gold"}}"#,
            r#"{"of":{"step":1}}"#,
            r#"{"of":{"ghost":"gold","step":1,"race_s":2}}"#,
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }
}
