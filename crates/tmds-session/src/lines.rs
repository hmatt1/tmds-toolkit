//! The lines that ghosts drive (R8): where they run, what their colours stand for, and how they are to look. Whoever draws them makes the
//! picture of it (`tmds-render`'s ribbons, by way of the app's `tracks/ghost_lines.rs`).
//!
//! A look is made of parts that can each be changed and undone by itself ([`LineField`]): one for all ghosts, and one for each ghost where it
//! differs. What holds for all is the project's, whatever track is open; a medal's own is that of one track, like its paint.
//!
//! **Colours by a value** ([`Gradient`]): colours at places between 0 and 1, and a range of values that is spread over them. Between two
//! colours it goes evenly for the eye: the way is a straight one in [Oklab](https://bottosson.github.io/posts/oklab/), where equal steps look
//! equal. In plain RGB the middle between green and red would be a dark brown.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tmds_core::ghosts::{RECORDS_PER_SECOND, speed_between};

use crate::commands::{Around, Edit, LinesGet, LinesGetLegend, LinesSet, given, within};
use crate::commands::{meant, names, resolve};
use crate::document::{Document, EditCx, Part, Value, Whose};
use crate::drive::{Place, Wheel};
use crate::error::Error;
use crate::jobs::JobId;
use crate::names::{Change, GhostKey, GhostRef};
use crate::race::Driver;
use crate::session::{Session, State};
use crate::vec3::{V, cross, dot, length, normalize, sub};

// --- where a line runs --------------------------------------------------------------------------------------

/// How far above the car's origin, along its up direction, the driven line runs: through the middle of the car (u).
pub const LINE_HEIGHT: f32 = 0.5;
/// Shorter steps of the driven line are left out (u).
const LINE_STEP: f32 = 0.2;
/// How far the car may have been beside a stretch of the line (u), and how far from where the stretch says it was at that moment.
const BESIDE: f32 = 0.02;
const EARLY: f32 = 0.15;
/// How much another speed it may have had (km/h).
const FASTER: f32 = 2.0;
/// Steps in one stretch at most.
const LONGEST: usize = 24;

/// A piece of a driven line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// The car's way up at both ends.
    pub up: [[f32; 3]; 2],
    /// The steps of the ghost's own drive at both ends.
    pub steps: [usize; 2],
}

fn mix(a: V, b: V, t: f32) -> V {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

impl Driver {
    /// The driven path as lines through the middle of the car. Where it is straight and even, one line stands for many steps.
    pub fn path(&self) -> Vec<Segment> {
        let f = |v: i32| v as f32 / 4096.0;
        let records = self.ghost.records().iter();
        let points: Vec<(V, V)> = records
            .map(|r| {
                let m = r.matrix().m;
                let up = m[1].map(f);
                let at = std::array::from_fn(|k| f(m[3][k]) + up[k] * LINE_HEIGHT);
                (at, up)
            })
            .collect();
        let speeds = self.speeds();
        // Whether one line can stand for all steps from `a` to `b`.
        let is_one = |a: usize, b: usize| {
            let (from, to) = (points[a].0, points[b].0);
            let along = sub(to, from);
            let long = length(along);
            if long < LINE_STEP {
                return true;
            }
            let fits = |i: usize| {
                let t = (i - a) as f32 / (b - a) as f32;
                let off = sub(points[i].0, from);
                let ahead = dot(off, along) / long;
                let beside = sub(off, along.map(|v| v / long * ahead));
                let speed = speeds[a] + (speeds[b] - speeds[a]) * t;
                length(beside) <= BESIDE
                    && (ahead - t * long).abs() <= EARLY
                    && (speeds[i] - speed).abs() <= FASTER
            };
            b - a <= LONGEST && (a + 1..b).all(fits)
        };
        let mut out = Vec::new();
        let mut push = |a: usize, b: usize| {
            if points[a].0 != points[b].0 {
                out.push(Segment {
                    a: points[a].0,
                    b: points[b].0,
                    up: [points[a].1, points[b].1],
                    steps: [a, b],
                });
            }
        };
        let (mut from, mut to) = (0, 0);
        for i in 1..points.len() {
            if self.ghost.is_jump(i) {
                push(from, to);
                (from, to) = (i, i);
            } else if to == from || is_one(from, i) {
                to = i;
            } else {
                push(from, to);
                (from, to) = (to, i);
            }
        }
        if !points.is_empty() {
            push(from, to);
        }
        out
    }
}

/// A place that a car which somebody drives has come through, for the trail behind it. It lies as high in the car as a ghost's line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passed {
    /// Which update it was. They are one apart.
    pub number: u64,
    pub at: [f32; 3],
    pub up: [f32; 3],
    pub value: f32,
    /// The car was put here, after a return to a checkpoint: no way leads here from the place before.
    pub is_put: bool,
}

/// How far a drive has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Way {
    drive: JobId,
    /// Another number: what is known of the way so far does not count any more, as after going back.
    pub begun: u32,
    /// The number of the last update.
    pub last: u64,
}

impl Way {
    /// Whether all that was known then still counts, so that only the updates since are new.
    pub fn goes_on_from(&self, was: &Self) -> bool {
        (self.drive, self.begun) == (was.drive, was.begun) && self.last >= was.last
    }
}

impl Wheel {
    pub fn trail(&self) -> Way {
        let (drive, begun, last) = self.way();
        Way { drive, begun, last }
    }

    /// The places after the update `after`, the oldest first, as far back as the drive is known.
    pub fn passed(&self, after: u64, by: LineBy) -> impl Iterator<Item = Passed> + '_ {
        let last = self.trail().last;
        let new = usize::try_from(last.saturating_sub(after)).unwrap_or(usize::MAX);
        (0..new.min(self.places())).rev().filter_map(move |ago| {
            let p = self.place(ago)?;
            let up = p.up.map(|v| v as f32 / 4096.0);
            Some(Passed {
                number: last - ago as u64,
                at: std::array::from_fn(|k| p.at[k] as f32 / 4096.0 + up[k] * LINE_HEIGHT),
                up,
                value: self.value(ago, by),
                is_put: p.is_put,
            })
        })
    }

    /// The speed of the update so long ago, in km/h. Where the car was put, the one after it.
    fn speed(&self, ago: usize) -> f32 {
        let speed = |ago: usize| {
            let (a, b) = (self.place(ago + 1)?, self.place(ago)?);
            (!b.is_put).then(|| speed_between(a.at, b.at) as f32 / 4096.0 * 3.6)
        };
        speed(ago)
            .or_else(|| speed(ago.checked_sub(1)?))
            .unwrap_or(0.0)
    }

    /// As [`Driver::values`], but that nobody knows yet how fast the car will be: the speed's change is the one until now.
    fn value(&self, ago: usize, by: LineBy) -> f32 {
        let place = |ago| self.place(ago);
        match by {
            LineBy::Speed => self.speed(ago),
            LineBy::Acceleration => {
                let on = |n: &usize| place(ago + n).is_some_and(|p| !p.is_put);
                let steps = (0..=2 * SMOOTH).take_while(on).count().saturating_sub(1);
                let change = self.speed(ago) - self.speed(ago + steps);
                (f64::from(change) / steps.max(1) as f64 * RECORDS_PER_SECOND) as f32
            }
            LineBy::Slide => match (place(ago + 1), place(ago)) {
                (Some(a), Some(b)) if !b.is_put => slide_of(a.at, &b),
                _ => 0.0,
            },
            LineBy::Height => place(ago).map_or(0.0, |p| p.at[1] as f32 / 4096.0),
        }
    }
}

// --- what its colours stand for -----------------------------------------------------------------------------

/// What the colours of a line can stand for. Time against another ghost can become one more.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum LineBy {
    /// As the speedometer shows it, km/h.
    #[default]
    Speed,
    /// How fast the speed grows, km/h in a second; below 0 the car slows down.
    Acceleration,
    /// The angle between where the car looks and where it goes, in degrees.
    Slide,
    /// In u above the track's zero.
    Height,
}

impl LineBy {
    pub const ALL: [Self; 4] = [Self::Speed, Self::Acceleration, Self::Slide, Self::Height];

    pub fn unit(self) -> &'static str {
        match self {
            Self::Speed => "km/h",
            Self::Acceleration => "km/h per second",
            Self::Slide => "degrees",
            Self::Height => "m",
        }
    }

    /// What a drive usually has, for a range as long as there is nobody to find one by.
    fn usual(self) -> [f32; 2] {
        match self {
            Self::Speed => [0.0, 300.0],
            Self::Acceleration => [-100.0, 100.0],
            Self::Slide => [0.0, 30.0],
            Self::Height => [0.0, 40.0],
        }
    }

    /// What the ends of a range that is found by itself are multiples of.
    fn round_to(self) -> f32 {
        match self {
            Self::Speed => 10.0,
            Self::Acceleration | Self::Slide => 5.0,
            Self::Height => 1.0,
        }
    }
}

impl LineBy {
    /// Numbers that can be read, and never none in between.
    fn rounded(self, [low, high]: [f32; 2]) -> [f32; 2] {
        let to = self.round_to();
        let low = (low / to).floor() * to;
        [low, ((high / to).ceil() * to).max(low + to)]
    }
}

/// Steps before and after a moment over which the speed's change is taken: one alone jumps by what the positions are rounded to.
const SMOOTH: usize = 6;
/// Slower than this a car has no direction to speak of (u per step).
const CREEPS: f32 = 0.05;

/// How far a car that has come from one place to another looks to the side of that, in degrees.
fn slide_of(from: [i32; 3], to: &Place) -> f32 {
    let f = |v: [i32; 3]| v.map(|v| v as f32 / 4096.0);
    let way = sub(f(to.at), f(from));
    let up = normalize(f(to.up));
    // Along the ground under the car: falling is no sliding.
    let way = sub(way, up.map(|v| v * dot(way, up)));
    let ahead = normalize(f(to.ahead));
    if length(way) < CREEPS {
        return 0.0;
    }
    let (along, across) = (dot(way, ahead), dot(way, cross(up, ahead)));
    // Backwards is not sideways.
    across.abs().atan2(along.abs()).to_degrees()
}

impl Driver {
    /// The speed at each record, in km/h. Where the recording jumps, the one before.
    fn speeds(&self) -> Vec<f32> {
        let mut last = 0.0;
        let speed = |i| {
            if !self.ghost.is_jump(i) {
                last = self.ghost.speed_raw(i).unwrap_or(0) as f32 / 4096.0 * 3.6;
            }
            last
        };
        (0..self.ghost.records().len()).map(speed).collect()
    }

    fn slide(&self, i: usize) -> f32 {
        let records = self.ghost.records();
        // The first one looks ahead.
        let i = i.max(1);
        let (Some(a), Some(b)) = (records.get(i - 1), records.get(i)) else {
            return 0.0;
        };
        if self.ghost.is_jump(i) {
            return 0.0;
        }
        let m = b.matrix().m;
        let here = Place {
            at: b.position(),
            up: m[1],
            ahead: m[2],
            is_put: false,
        };
        slide_of(a.position(), &here)
    }

    /// A value for each record.
    pub fn values(&self, by: LineBy) -> Vec<f32> {
        let n = self.ghost.records().len();
        match by {
            LineBy::Speed => self.speeds(),
            LineBy::Acceleration => {
                let v = self.speeds();
                let change = |i: usize| {
                    let (a, b) = (i.saturating_sub(SMOOTH), (i + SMOOTH).min(n - 1));
                    let steps = (b - a).max(1) as f64;
                    (f64::from(v[b] - v[a]) / steps * RECORDS_PER_SECOND) as f32
                };
                (0..n).map(change).collect()
            }
            LineBy::Slide => (0..n).map(|i| self.slide(i)).collect(),
            LineBy::Height => {
                let height = |p: [i32; 3]| p[1] as f32 / 4096.0;
                self.ghost.positions().map(height).collect()
            }
        }
    }

    /// Where most of its values lie: without the slowest and the fastest twentieth, or a start from standing would take up half of all
    /// colours.
    fn spread(&self, by: LineBy) -> [f32; 2] {
        let mut all = self.values(by);
        all.sort_by(f32::total_cmp);
        let Some(last) = all.len().checked_sub(1) else {
            return [0.0, 1.0];
        };
        let at = |share: f32| all[(last as f32 * share).round() as usize];
        [at(0.05), at(0.95)]
    }
}

/// The spreads of the ghosts' values, for whoever draws every frame: worked out once for each recording, and what the shown ghosts have
/// together once for each state of the session. For one session.
#[derive(Default)]
pub struct Spreads {
    own: BTreeMap<(GhostKey, LineBy), (Weak<Driver>, [f32; 2])>,
    /// By the state's revision.
    shown: BTreeMap<LineBy, (u64, Option<[f32; 2]>)>,
    /// For tests: how often what all have together has been worked out.
    #[cfg(test)]
    counted: usize,
}

impl Spreads {
    fn of(&mut self, key: GhostKey, d: &Arc<Driver>, by: LineBy) -> [f32; 2] {
        if let Some((whose, spread)) = self.own.get(&(key, by))
            && std::ptr::eq(whose.as_ptr(), Arc::as_ptr(d))
        {
            return *spread;
        }
        // Those of recordings that are gone go, too.
        self.own.retain(|_, (whose, _)| whose.strong_count() > 0);
        let spread = d.spread(by);
        self.own.insert((key, by), (Arc::downgrade(d), spread));
        spread
    }

    /// From the lowest to the highest of all shown ghosts; `None` without any.
    fn of_shown(&mut self, s: &State, by: LineBy) -> Option<[f32; 2]> {
        if let Some((revision, spread)) = self.shown.get(&by)
            && *revision == s.revision
        {
            return *spread;
        }
        #[cfg(test)]
        {
            self.counted += 1;
        }
        let shown = s.race.iter().flat_map(|r| r.shown(&s.doc));
        let all = shown.map(|(k, d)| self.of(k, d, by));
        let spread = all.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
        self.shown.insert(by, (s.revision, spread));
        spread
    }
}

// --- colours ------------------------------------------------------------------------------------------------

/// Red, green and blue as a screen takes them, written `#ff8800`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    pub(crate) fn parse(s: &str) -> Option<Self> {
        let digits = s.strip_prefix('#')?;
        let is_hex = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
        let all = u32::from_str_radix(digits, 16).ok().filter(|_| is_hex)?;
        let [_, r, g, b] = all.to_be_bytes();
        Some(Self([r, g, b]))
    }

    fn to_oklab(self) -> V {
        let linear = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        let [r, g, b] = self.0.map(linear);
        let lms = [
            0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b,
            0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b,
            0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b,
        ];
        let [l, m, s] = lms.map(f32::cbrt);
        [
            0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        ]
    }

    fn from_oklab([l, a, b]: V) -> Self {
        let lms = [
            l + 0.396_337_78 * a + 0.215_803_76 * b,
            l - 0.105_561_346 * a - 0.063_854_17 * b,
            l - 0.089_484_18 * a - 1.291_485_5 * b,
        ];
        let [l, m, s] = lms.map(|v| v * v * v);
        let rgb = [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ];
        let screen = |v: f32| {
            let v = if v <= 0.003_130_8 {
                v * 12.92
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
            // The cast saturates.
            (v * 255.0).round() as u8
        };
        Self(rgb.map(screen))
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let [r, g, b] = self.0;
        s.collect_str(&format_args!("#{r:02x}{g:02x}{b:02x}"))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let bad = || serde::de::Error::custom("a colour is written like #ff8800");
        Self::parse(&String::deserialize(d)?).ok_or_else(bad)
    }
}

/// A colour of a gradient.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stop {
    /// Its place in the range, from 0 to 1. Kept in thousandths.
    #[serde(
        rename = "share",
        alias = "at",
        serialize_with = "share",
        deserialize_with = "thousandths"
    )]
    pub at: u16,
    pub colour: Rgb,
}

fn share<S: Serializer>(at: &u16, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_f64(f64::from(*at) / 1000.0)
}

fn thousandths<'de, D: Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    let at = f64::deserialize(d)?;
    let fits = (0.0..=1.0).contains(&at);
    fits.then_some((at * 1000.0).round() as u16)
        .ok_or_else(|| serde::de::Error::custom("the share of a colour is from 0 to 1"))
}

/// Which values the first and the last colour stand for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineRange {
    /// What the shown ghosts have, the same for all of them, so that equal colours are equal values.
    #[default]
    Shown,
    /// What each ghost has by itself.
    Ghost,
    #[serde(untagged)]
    Fixed(Fixed),
}

/// Two values in hundredths, the first below the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "WrittenFixed", into = "WrittenFixed")]
pub struct Fixed {
    pub min: i32,
    pub max: i32,
}

impl Fixed {
    fn values(self) -> [f32; 2] {
        [self.min, self.max].map(|v| v as f32 / 100.0)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenFixed {
    min: f64,
    max: f64,
}

impl From<WrittenFixed> for Fixed {
    fn from(w: WrittenFixed) -> Self {
        // The casts saturate, far outside of what is allowed.
        let [min, max] = [w.min, w.max].map(|v| (v * 100.0).round() as i32);
        Self { min, max }
    }
}

impl From<Fixed> for WrittenFixed {
    fn from(f: Fixed) -> Self {
        let [min, max] = [f.min, f.max].map(|v| f64::from(v) / 100.0);
        Self { min, max }
    }
}

/// The values a fixed range can have.
pub const RANGES: (f64, f64) = (-10_000.0, 10_000.0);
/// How many colours a gradient can have.
pub const STOPS: (usize, usize) = (2, 8);
/// Colours that a gradient is worked out at, evenly over its range.
pub const RAMP: usize = 64;

/// Colours for values.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gradient {
    pub by: LineBy,
    #[serde(default = "usual_stops")]
    pub stops: Vec<Stop>,
    #[serde(default)]
    pub range: LineRange,
}

impl Default for Gradient {
    /// By speed, green, yellow and red.
    fn default() -> Self {
        Self {
            by: LineBy::Speed,
            stops: usual_stops(),
            range: LineRange::Shown,
        }
    }
}

/// Ready-made colours: a name, and the colours from the lowest value to the highest, evenly apart.
pub struct LinePreset {
    pub name: &'static str,
    /// Whether people who see red and green alike can read it: it gets brighter all the way.
    pub for_all_eyes: bool,
    colours: &'static [[u8; 3]],
}

pub const PRESETS: [LinePreset; 4] = [
    LinePreset {
        name: "Green to red",
        for_all_eyes: false,
        colours: &[[40, 190, 70], [250, 220, 40], [230, 40, 40]],
    },
    LinePreset {
        name: "Blue to yellow",
        for_all_eyes: true,
        colours: &[[30, 80, 190], [130, 150, 165], [255, 230, 60]],
    },
    LinePreset {
        name: "Purple to yellow",
        for_all_eyes: true,
        colours: &[[95, 25, 150], [215, 75, 110], [252, 235, 90]],
    },
    LinePreset {
        name: "Dark to bright",
        for_all_eyes: true,
        colours: &[[70, 70, 80], [250, 250, 250]],
    },
];

impl LinePreset {
    pub fn stops(&self) -> Vec<Stop> {
        let last = self.colours.len() - 1;
        let stop = |(i, c): (usize, &[u8; 3])| Stop {
            at: (i * 1000 / last) as u16,
            colour: Rgb(*c),
        };
        self.colours.iter().enumerate().map(stop).collect()
    }
}

fn usual_stops() -> Vec<Stop> {
    PRESETS[0].stops()
}

impl Gradient {
    fn check(&self) -> Result<(), Error> {
        let (least, most) = STOPS;
        let count = self.stops.len();
        if !(least..=most).contains(&count) {
            let e = Error::out_of_range("the number of colours", least as f64, most as f64);
            return Err(e.with("field", "colour"));
        }
        if self.stops.windows(2).any(|w| w[0].at > w[1].at) {
            let text = "the colours have to be in the order of their places";
            return Err(Error::invalid(text).with("field", "colour"));
        }
        if let LineRange::Fixed(f) = self.range {
            for v in [f.min, f.max] {
                let v = f64::from(v) / 100.0;
                within("the range", v, RANGES).map_err(|e| e.with("field", "colour"))?;
            }
            if f.min >= f.max {
                let text = "the range has to end above where it begins";
                return Err(Error::invalid(text).with("field", "colour"));
            }
        }
        Ok(())
    }

    /// The colour at a place between 0 and 1.
    pub fn colour_at(&self, at: f32) -> Rgb {
        let place = |s: &Stop| f32::from(s.at) / 1000.0;
        let after = self.stops.iter().position(|s| place(s) >= at);
        match after {
            Some(0) => self.stops[0].colour,
            Some(i) => {
                let (a, b) = (&self.stops[i - 1], &self.stops[i]);
                let t = (at - place(a)) / (place(b) - place(a)).max(1.0e-6);
                Rgb::from_oklab(mix(a.colour.to_oklab(), b.colour.to_oklab(), t))
            }
            None => self.stops.last().map_or(Rgb([255; 3]), |s| s.colour),
        }
    }

    /// The colours at even places all the way, for a graphics card.
    pub fn ramp(&self) -> [[u8; 3]; RAMP] {
        std::array::from_fn(|i| self.colour_at(i as f32 / (RAMP - 1) as f32).0)
    }
}

/// The colour of a line: the ghost's `own`, another one, written `#ff8800`, or colours by a value.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "WrittenColour", into = "WrittenColour")]
pub enum LineColour {
    /// The one that tells the ghost from the others.
    #[default]
    Own,
    One(Rgb),
    By(Arc<Gradient>),
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum WrittenColour {
    Word(ColourWord),
    One(Rgb),
    By(#[serde(with = "behind_arc")] Arc<Gradient>),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ColourWord {
    Own,
}

impl From<WrittenColour> for LineColour {
    fn from(w: WrittenColour) -> Self {
        match w {
            WrittenColour::Word(ColourWord::Own) => Self::Own,
            WrittenColour::One(c) => Self::One(c),
            WrittenColour::By(g) => Self::By(g),
        }
    }
}

impl From<LineColour> for WrittenColour {
    fn from(c: LineColour) -> Self {
        match c {
            LineColour::Own => Self::Word(ColourWord::Own),
            LineColour::One(c) => Self::One(c),
            LineColour::By(g) => Self::By(g),
        }
    }
}

/// `serde` itself has this only with a feature.
mod behind_arc {
    use super::{Arc, Deserialize, Deserializer, Gradient, Serialize, Serializer};

    pub fn serialize<S: Serializer>(g: &Arc<Gradient>, s: S) -> Result<S::Ok, S::Error> {
        Gradient::serialize(g, s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<Gradient>, D::Error> {
        Gradient::deserialize(d).map(Arc::new)
    }
}

// --- how it looks -------------------------------------------------------------------------------------------

/// Whether a width is the same everywhere on the screen or a part of the world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidthIn {
    /// In points: the size of a letter is about 14.
    #[default]
    Screen,
    /// In u, lying flat on the track. A car is about 2 wide.
    World,
}

impl WidthIn {
    pub fn limits(self) -> (f64, f64) {
        match self {
            Self::Screen => (0.5, 40.0),
            Self::World => (0.05, 8.0),
        }
    }

    pub fn usual(self) -> LineWidth {
        let thousandths = match self {
            Self::Screen => 3000,
            Self::World => 500,
        };
        LineWidth {
            thousandths,
            of: self,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineWidth {
    thousandths: u32,
    pub of: WidthIn,
}

impl LineWidth {
    pub fn value(self) -> f64 {
        f64::from(self.thousandths) / 1000.0
    }
}

/// What becomes of a line where something is in front of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Through {
    Hidden,
    /// It is seen a little.
    #[default]
    Faint,
    /// It is in front of everything.
    Full,
}

/// Which part of a line is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinePart {
    #[default]
    Whole,
    /// What the ghost has driven by now.
    Driven,
    /// Where it will be in the next seconds.
    Next,
    /// Where it was in the last seconds, thinner and fainter the longer ago. The car that somebody drives has one, too.
    Trail,
}

/// Seconds that [`LinePart::Next`] can show, and how many if nobody says.
pub const NEXT_S: (f64, f64) = (0.5, 60.0);
const USUAL_NEXT_MS: u32 = 3000;
/// The same for [`LinePart::Trail`].
pub const TRAIL_S: (f64, f64) = (0.5, 60.0);
const USUAL_TRAIL_MS: u32 = 2500;

impl LinePart {
    /// What its width is in if nobody says. A trail comes out from under the car: on the screen it would lie over the car's back.
    fn usual_kind(self) -> WidthIn {
        if self == Self::Trail {
            WidthIn::World
        } else {
            WidthIn::Screen
        }
    }

    /// How thick such a part is if nobody says: a trail is something to look at, and a line something to look along.
    fn usual_width(self, of: WidthIn) -> LineWidth {
        match (self, of) {
            (Self::Trail, WidthIn::Screen) => LineWidth {
                thousandths: 10_000,
                of,
            },
            (Self::Trail, WidthIn::World) => LineWidth {
                thousandths: 700,
                of,
            },
            _ => of.usual(),
        }
    }

    /// How strong it is if nobody says.
    fn usual_opacity(self) -> f32 {
        if self == Self::Trail { 0.65 } else { 1.0 }
    }

    /// Where its thickness and its strength are kept: a trail has its own, so that neither is carried over from a line or to one.
    fn fields(self) -> [LineField; 2] {
        if self == Self::Trail {
            [LineField::TrailWidth, LineField::TrailOpacity]
        } else {
            [LineField::Width, LineField::Opacity]
        }
    }
}

/// A part of a line's look, which is changed and undone by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LineField {
    Shown,
    /// Of every part but a trail.
    Width,
    Opacity,
    Through,
    Part,
    Colour,
    /// Whether the scale of the colours is shown. Only for all.
    Legend,
    /// The milliseconds of [`LinePart::Next`] and of [`LinePart::Trail`].
    NextMs,
    TrailMs,
    TrailWidth,
    TrailOpacity,
}

impl LineField {
    pub(crate) const ALL: [Self; 11] = [
        Self::Shown,
        Self::Width,
        Self::Opacity,
        Self::Through,
        Self::Part,
        Self::Colour,
        Self::Legend,
        Self::NextMs,
        Self::TrailMs,
        Self::TrailWidth,
        Self::TrailOpacity,
    ];
    /// All that a ghost can have by itself.
    pub(crate) const OF_A_GHOST: [Self; 10] = [
        Self::Shown,
        Self::Width,
        Self::Opacity,
        Self::Through,
        Self::Part,
        Self::Colour,
        Self::NextMs,
        Self::TrailMs,
        Self::TrailWidth,
        Self::TrailOpacity,
    ];

    pub(crate) fn words(self) -> &'static str {
        match self {
            Self::Shown => "whether it is shown",
            Self::Width | Self::TrailWidth => "the thickness",
            Self::Opacity | Self::TrailOpacity => "how strong it is",
            Self::Through => "what is seen of it behind the track",
            Self::Part => "the part that is shown",
            Self::Colour => "the colour",
            Self::Legend => "whether the scale is shown",
            Self::NextMs => "how far ahead it goes",
            Self::TrailMs => "the length",
        }
    }

    /// Whether only trails have it.
    pub(crate) fn is_of_a_trail(self) -> bool {
        matches!(self, Self::TrailMs | Self::TrailWidth | Self::TrailOpacity)
    }
}

/// What the document holds of a look. Shown and legend are flags, the opacities numbers of hundredths, and the lengths of milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineValue {
    Width(LineWidth),
    Through(Through),
    Part(LinePart),
    Colour(LineColour),
}

impl LineValue {
    pub(crate) fn size(&self) -> usize {
        match self {
            Self::Colour(LineColour::By(g)) => {
                std::mem::size_of::<Gradient>() + std::mem::size_of_val(&*g.stops)
            }
            _ => 0,
        }
    }
}

/// How a line looks, with all that nobody has chosen filled in.
#[derive(Clone, Debug, PartialEq)]
pub struct LineLook {
    /// `None` for a ghost that goes with all others.
    pub shown: Option<bool>,
    pub width: LineWidth,
    /// 0 to 1.
    pub opacity: f32,
    /// `None`: nobody has chosen.
    pub through: Option<Through>,
    pub part: LinePart,
    /// For [`LinePart::Next`].
    pub next_s: f64,
    /// For [`LinePart::Trail`].
    pub trail_s: f64,
    pub colour: LineColour,
}

impl LineLook {
    pub fn gradient(&self) -> Option<&Arc<Gradient>> {
        match &self.colour {
            LineColour::By(g) => Some(g),
            _ => None,
        }
    }

    /// The steps that are shown, from where the ghost is; `None` for all.
    pub fn steps(&self) -> Option<[f32; 2]> {
        match self.part {
            LinePart::Whole => None,
            // Further back than any drive.
            LinePart::Driven => Some([-1.0e6, 0.0]),
            LinePart::Next => Some([0.0, (self.next_s * RECORDS_PER_SECOND) as f32]),
            LinePart::Trail => Some([-(self.trail_s * RECORDS_PER_SECOND) as f32, 0.0]),
        }
    }
}

impl Document {
    /// What somebody has chosen for one ghost, or else for all.
    fn line_value(&self, whose: Option<Whose>, field: LineField) -> Option<&Value> {
        let own = whose.and_then(|_| self.get(Part::Line(whose, field)));
        own.or_else(|| self.get(Part::Line(None, field)))
    }

    /// The look of a ghost's line, or without one that of all who have none of their own.
    pub fn line(&self, whose: Option<Whose>) -> LineLook {
        let part = match self.line_value(whose, LineField::Part) {
            Some(Value::Line(LineValue::Part(p))) => *p,
            _ => LinePart::Whole,
        };
        self.line_as(whose, part)
    }

    /// The same if this part of it were shown, with the thickness and the strength that go with that.
    pub(crate) fn line_as(&self, whose: Option<Whose>, part: LinePart) -> LineLook {
        let get = |field| self.line_value(whose, field);
        let shown = match self.get(Part::Line(whose, LineField::Shown)) {
            Some(Value::Flag(on)) => Some(*on),
            _ => None,
        };
        let seconds = |field, usual: u32| {
            let ms = match get(field) {
                Some(Value::Number(ms)) => *ms,
                _ => usual as i32,
            };
            f64::from(ms) / 1000.0
        };
        let [width, opacity] = part.fields();
        let width = match get(width) {
            Some(Value::Line(LineValue::Width(w))) => *w,
            _ => part.usual_width(part.usual_kind()),
        };
        let opacity = match get(opacity) {
            Some(Value::Number(n)) => *n as f32 / 100.0,
            _ => part.usual_opacity(),
        };
        let through = match get(LineField::Through) {
            Some(Value::Line(LineValue::Through(t))) => Some(*t),
            _ => None,
        };
        let colour = match get(LineField::Colour) {
            Some(Value::Line(LineValue::Colour(c))) => c.clone(),
            _ => LineColour::Own,
        };
        LineLook {
            shown,
            width,
            opacity,
            through,
            part,
            next_s: seconds(LineField::NextMs, USUAL_NEXT_MS),
            trail_s: seconds(LineField::TrailMs, USUAL_TRAIL_MS),
            colour,
        }
    }

    /// Whether lines are shown for the ghosts that have no choice of their own.
    pub fn lines_shown(&self) -> bool {
        self.line(None).shown.unwrap_or(false)
    }

    /// Whether the scale of the colours is shown.
    pub fn legend_shown(&self) -> bool {
        let part = Part::Line(None, LineField::Legend);
        !matches!(self.get(part), Some(Value::Flag(false)))
    }

    /// One part of a look as it is now, also where nobody has chosen.
    fn line_now(&self, whose: Option<Whose>, field: LineField) -> Value {
        let l = self.line(whose);
        let ms = |s: f64| Value::Number((s * 1000.0).round() as i32);
        Value::Line(match field {
            LineField::Shown => return Value::Flag(l.shown.unwrap_or(self.lines_shown())),
            LineField::Legend => return Value::Flag(self.legend_shown()),
            LineField::NextMs => return ms(l.next_s),
            LineField::TrailMs => return ms(l.trail_s),
            // Asked for with the part that is shown, so it is the one of that.
            LineField::Opacity | LineField::TrailOpacity => {
                return Value::Number((l.opacity * 100.0).round() as i32);
            }
            LineField::Width | LineField::TrailWidth => LineValue::Width(l.width),
            LineField::Through => LineValue::Through(l.through.unwrap_or_default()),
            LineField::Part => LineValue::Part(l.part),
            LineField::Colour => LineValue::Colour(l.colour),
        })
    }

    /// Whether a ghost's line differs from the others' in anything.
    pub fn has_own_line(&self, whose: Whose) -> bool {
        let mut all = LineField::OF_A_GHOST.into_iter();
        all.any(|f| self.get(Part::Line(Some(whose), f)).is_some())
    }
}

/// The scale of a gradient, for a picture's legend.
#[derive(Clone, Debug, PartialEq)]
pub struct Legend {
    pub gradient: Arc<Gradient>,
    /// The values of its first and of its last colour.
    pub range: [f32; 2],
}

impl State {
    /// How the line of a ghost of the open track looks.
    pub fn line(&self, key: GhostKey) -> LineLook {
        let source = self.race.as_ref().map(|r| r.source);
        self.doc.line(source.map(|s| Whose::of(s, key)))
    }

    /// The same if all of the line were shown, whatever part somebody has chosen.
    pub fn whole_line(&self, key: GhostKey) -> LineLook {
        let source = self.race.as_ref().map(|r| r.source);
        let whose = source.map(|s| Whose::of(s, key));
        self.doc.line_as(whose, LinePart::Whole)
    }

    /// The values that the first and the last colour of a ghost's line stand for.
    pub fn line_range(&self, key: GhostKey, g: &Gradient, spreads: &mut Spreads) -> [f32; 2] {
        let spread = match g.range {
            LineRange::Fixed(f) => return f.values(),
            LineRange::Ghost => {
                let d = self.race.as_ref().and_then(|r| r.driver(key));
                d.map(|d| spreads.of(key, d, g.by))
            }
            LineRange::Shown => spreads.of_shown(self, g.by),
        };
        g.by.rounded(spread.unwrap_or([0.0, 100.0]))
    }

    /// The same for the trail of whoever drives: what the ghosts beside them have, since nobody knows yet what this drive will have.
    pub fn driven_range(&self, g: &Gradient, spreads: &mut Spreads) -> [f32; 2] {
        if let LineRange::Fixed(f) = g.range {
            return f.values();
        }
        let shown = spreads.of_shown(self, g.by);
        g.by.rounded(shown.unwrap_or(g.by.usual()))
    }

    /// The scale of a ghost's line. `None` if it has one colour.
    pub fn legend(&self, key: GhostKey, spreads: &mut Spreads) -> Option<Legend> {
        let gradient = self.line(key).gradient()?.clone();
        let range = self.line_range(key, &gradient, spreads);
        Some(Legend { gradient, range })
    }
}

// --- commands -----------------------------------------------------------------------------------------------

/// The numbers that `lines.set` takes: how strong a line can be. Weaker than this nobody would find it again.
pub const OPACITIES: (f64, f64) = (0.05, 1.0);

impl LinesSet {
    fn width(&self, look: &LineLook) -> Result<Option<Option<Value>>, Error> {
        let now = look.width;
        let of = match (self.width, self.width_in) {
            (Change::Keep, Change::Keep) => return Ok(None),
            (Change::Keep | Change::Reset, Change::Keep | Change::Reset) => return Ok(Some(None)),
            (_, Change::To(of)) => of,
            (_, Change::Keep) => now.of,
            (_, Change::Reset) => look.part.usual_kind(),
        };
        // Three points are not three u: another kind of width begins with its usual one.
        let mut width = look.part.usual_width(of);
        if let Change::To(v) = self.width {
            width.thousandths = (within("width", v, of.limits())? * 1000.0).round() as u32;
        }
        Ok(Some(Some(Value::Line(LineValue::Width(width)))))
    }

    /// Whether it says how long a trail is, and nothing else.
    fn is_length(&self) -> bool {
        use Change::Keep;
        matches!(
            self,
            Self {
                ghosts: _,
                shown: Keep,
                width: Keep,
                width_in: Keep,
                opacity: Keep,
                through: Keep,
                part: Keep,
                next_s: Keep,
                trail_s: Change::To(_) | Change::Reset,
                colour: Keep,
                legend: Keep,
                as_all_others: Keep,
            }
        )
    }
}

/// How many ghosts it was about; `null` for all that have no choice of their own.
#[derive(Serialize)]
pub struct LinesMeant {
    pub count: Option<usize>,
}

impl Edit for LinesSet {
    type Out = LinesMeant;

    fn words(&self) -> String {
        let whose = self.ghosts.as_ref().map(names);
        let (all, one) = if self.part == Change::To(LinePart::Trail) {
            ("the trails", "the trail")
        } else {
            ("the lines", "the line")
        };
        let what = whose
            .as_ref()
            .map_or(all.to_owned(), |w| format!("{one} of {w}"));
        match self.shown {
            Change::To(true) => format!("Show {what}"),
            Change::To(false) => format!("Hide {what}"),
            _ if self.is_length() => {
                let whose = whose.map_or("the trails".to_owned(), |w| format!("the trail of {w}"));
                format!("Change the length of {whose}")
            }
            _ => format!("Change {what}"),
        }
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<LinesMeant, Error> {
        let sight = &around.0;
        let targets: Vec<Option<Whose>> = match &self.ghosts {
            None => vec![None],
            Some(ghosts) => {
                let whose = |key| match (key, sight.race) {
                    (GhostKey::Number(n), _) => Ok(Some(Whose::Own(n))),
                    (_, Some(r)) => Ok(Some(Whose::of(r.source, key))),
                    (_, None) => Err(Error::needs("track", "no track with ghosts is open")),
                };
                let keys = meant(ghosts, sight)?;
                keys.into_iter().map(whose).collect::<Result<_, _>>()?
            }
        };
        let count = self.ghosts.as_ref().map(|_| targets.len());
        let shown = given(self.shown, |on| Ok(Value::Flag(on)))?;
        let legend = given(self.legend, |on| Ok(Value::Flag(on)))?;
        let opacity = given(self.opacity, |v| {
            let v = within("opacity", v, OPACITIES)?;
            Ok(Value::Number((v * 100.0).round() as i32))
        })?;
        let through = given(self.through, |t| Ok(Value::Line(LineValue::Through(t))))?;
        let part = given(self.part, |p| Ok(Value::Line(LineValue::Part(p))))?;
        let ms = |field, limits| {
            move |s| {
                let s = within(field, s, limits)?;
                Ok(Value::Number((s * 1000.0).round() as i32))
            }
        };
        let next = given(self.next_s, ms("next_s", NEXT_S))?;
        let trail = given(self.trail_s, ms("trail_s", TRAIL_S))?;
        let colour = given(self.colour.clone(), |c| {
            if let LineColour::By(g) = &c {
                g.check()?;
            }
            Ok(Value::Line(LineValue::Colour(c)))
        })?;
        // Whoever says `as_all_others` tells a whole look: what is so already is no choice then.
        let is_told = self.as_all_others != Change::Keep;
        let set = |cx: &mut EditCx, whose, field, value: Option<Option<Value>>| {
            if let Some(v) = value
                && !(is_told && v == Some(cx.doc().line_now(whose, field)))
            {
                cx.set(Part::Line(whose, field), v);
            }
        };
        set(cx, None, LineField::Legend, legend);
        for whose in targets {
            if whose.is_some() && self.as_all_others == Change::To(true) {
                for field in LineField::OF_A_GHOST {
                    cx.set(Part::Line(whose, field), None);
                }
            }
            // The part first: the thickness and the strength are those of what is shown then.
            set(cx, whose, LineField::Part, part.clone());
            let now = cx.doc().line(whose);
            let [width, strength] = now.part.fields();
            let fields = [
                (LineField::Shown, shown.clone()),
                (LineField::NextMs, next.clone()),
                (LineField::TrailMs, trail.clone()),
                (width, self.width(&now)?),
                (strength, opacity.clone()),
                (LineField::Through, through.clone()),
                (LineField::Colour, colour.clone()),
            ];
            for (field, value) in fields {
                set(cx, whose, field, value);
            }
        }
        Ok(LinesMeant { count })
    }
}

/// How a line looks. All of it can be given to `lines.set` as it is, for the same ghost, and changes nothing then.
#[derive(Serialize)]
pub struct LineIs {
    /// Whether it is drawn.
    pub shown: bool,
    pub width: f64,
    pub width_in: WidthIn,
    pub opacity: f64,
    pub through: Through,
    pub part: LinePart,
    pub next_s: f64,
    pub trail_s: f64,
    pub colour: LineColour,
    /// Whether the ghost has no choice of its own.
    pub as_all_others: bool,
    pub legend: bool,
}

fn key_of(s: &State, ghost: Option<GhostRef>) -> Result<Option<GhostKey>, Error> {
    ghost.map(|g| resolve(&s.sight(), g)).transpose()
}

impl LinesGet {
    pub(crate) fn get(self, s: &Session) -> Result<LineIs, Error> {
        let s = s.state();
        let key = key_of(s, self.ghost)?;
        let race = || {
            let race = s.race.as_ref();
            race.ok_or_else(|| Error::needs("track", "no track with ghosts is open"))
        };
        let whose = match key {
            Some(k) => Some(Whose::of(race()?.source, k)),
            None => None,
        };
        let look = s.doc.line(whose);
        Ok(LineIs {
            shown: look.shown.unwrap_or(s.doc.lines_shown()),
            width: look.width.value(),
            width_in: look.width.of,
            opacity: (f64::from(look.opacity) * 100.0).round() / 100.0,
            through: look.through.unwrap_or_default(),
            part: look.part,
            next_s: look.next_s,
            trail_s: look.trail_s,
            colour: look.colour,
            as_all_others: !whose.is_some_and(|w| s.doc.has_own_line(w)),
            legend: s.doc.legend_shown(),
        })
    }
}

/// A colour of a legend, and what it stands for.
#[derive(Serialize)]
pub struct LegendStop {
    pub value: f64,
    pub colour: Rgb,
}

#[derive(Serialize)]
pub struct LegendIs {
    pub ghost: String,
    /// `null` for a line of one colour, and so is all that follows.
    pub by: Option<LineBy>,
    pub unit: Option<&'static str>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub stops: Vec<LegendStop>,
}

impl LinesGetLegend {
    pub(crate) fn get(self, s: &Session) -> Result<LegendIs, Error> {
        let s = s.state();
        let nobody = || Error::needs("ghost", "no ghost is followed");
        let key = match key_of(s, self.ghost)? {
            Some(k) => k,
            None => s.focus().ok_or_else(nobody)?.0,
        };
        if !s.is_ready() {
            let text = "the ghosts are still being read";
            return Err(Error::new(crate::error::Kind::NotReady, text));
        }
        let legend = s.legend(key, &mut Spreads::default());
        let of = |f: fn(&Legend) -> f64| legend.as_ref().map(f);
        let stops = legend.iter().flat_map(|l| {
            let [low, high] = l.range.map(f64::from);
            l.gradient.stops.iter().map(move |s| LegendStop {
                value: low + (high - low) * f64::from(s.at) / 1000.0,
                colour: s.colour,
            })
        });
        Ok(LegendIs {
            ghost: key.to_string(),
            by: legend.as_ref().map(|l| l.gradient.by),
            unit: legend.as_ref().map(|l| l.gradient.by.unit()),
            min: of(|l| l.range[0].into()),
            max: of(|l| l.range[1].into()),
            stops: stops.collect(),
        })
    }
}

#[cfg(test)]
mod tests;
