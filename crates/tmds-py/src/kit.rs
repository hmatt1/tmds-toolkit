//! The parts that an environment is put together from (`docs/studio/training-environment.md`): what an agent sees, what it is paid for, when a
//! try ends. [`CATALOGUE`] is the only list of them; Python, the tests and the documents go by it.
//!
//! **A new part of ours** is an entry in [`CATALOGUE`], a name in [`Sense`], [`Term`] or [`Close`], and its lines in [`crate::observe`] or
//! [`crate::episode`]; both processors then have it.

use tmds_sim::{Buttons, TrackMap};

use crate::tree::V3;

/// The version of the kit's numbers: it goes up when the same settings, seeds and actions give others.
pub const KIT_VERSION: u32 = 1;
/// Updates of the race in a second (`docs/formats/physics.md`): the seconds of the settings are counted in them.
pub const UPDATES_PER_S: f32 = 59.826_17;
/// The most decisions that [`Sense::Pressed`] can look back.
pub const PRESSED: usize = 16;
/// Nothing that an agent sees is larger.
pub const LIMIT: f32 = 5.0;
/// Numbers of [`Sense::Car`].
pub const CAR: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Sees,
    Pays,
    Ends,
}

/// A setting: its name, its usual value, what it is.
pub type Setting = (&'static str, f64, &'static str);

/// A part as people know it.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub group: Group,
    pub name: &'static str,
    pub what: &'static str,
    /// Whether a player could know it from the screen. Only of senses.
    pub honest: bool,
    pub settings: &'static [Setting],
}

const fn sees(
    name: &'static str,
    honest: bool,
    settings: &'static [Setting],
    what: &'static str,
) -> Entry {
    Entry {
        group: Group::Sees,
        name,
        what,
        honest,
        settings,
    }
}
const fn pays(name: &'static str, settings: &'static [Setting], what: &'static str) -> Entry {
    Entry {
        group: Group::Pays,
        name,
        what,
        honest: true,
        settings,
    }
}
const fn ends(name: &'static str, settings: &'static [Setting], what: &'static str) -> Entry {
    Entry {
        group: Group::Ends,
        name,
        what,
        honest: true,
        settings,
    }
}

pub const CATALOGUE: &[Entry] = &[
    sees(
        "car",
        true,
        &[],
        "speed forward, left and up (/ 50 m/s), spin (/ 5 rad/s), how the car's axes lie to the sky, wheels that touch, time in the air (/ 1 s), \
         steering, slowed steering, lost grip, pull of the engine, gear (/ 5), on a trap",
    ),
    sees(
        "pressed",
        true,
        &[("last", 3.0, "decisions that it looks back, at most 16")],
        "what was done in the last decisions, the newest first: one 1 among as many numbers as there are actions, all 0 before the first",
    ),
    sees(
        "compass",
        true,
        &[],
        "where the next checkpoint is, as seen from the car: a direction (forward, left, up), and how far (/ 200 m, at most 3)",
    ),
    sees(
        "lidar",
        true,
        &[
            ("rays", 16.0, "in each fan, 1 to 256"),
            ("heights", 4.0, "fans one above the other, 1 to 16"),
            ("angle_deg", 180.0, "how wide a fan is"),
            (
                "low",
                -0.3,
                "how far the lowest fan looks down, for each metre ahead",
            ),
            ("high", 0.12, "how far the highest fan looks up"),
            ("far_m", 80.0, "nothing is seen beyond"),
            (
                "level",
                0.0,
                "1: the fans stay level when the car tilts. Of no use in a loop",
            ),
            (
                "slope",
                0.0,
                "1: also how the thing hit lies to the car: 1 like the road below, 0 a wall",
            ),
            (
                "surface",
                0.0,
                "1: also the kind of surface (/ 10), -0.1 where the game's files say nothing",
            ),
        ],
        "distances to the track around the car: 1 / (1 + metres / 20), 0 for nothing in sight",
    ),
    sees(
        "left",
        false,
        &[],
        "how far it is to drive to the finish (/ 1000 m), all laps",
    ),
    sees(
        "everything",
        false,
        &[],
        "all of `car`; the place (/ 300 m), the axes and the velocity in the world; the race's clock (/ 60 s); `left`; laps left; the clocks of the \
         ends, each from 0 to 1; and for each checkpoint whether it still counts",
    ),
    pays(
        "closer",
        &[
            (
                "per_m",
                0.1,
                "for each metre made good; as much is taken for each metre lost",
            ),
            (
                "shaped",
                0.0,
                "1: with the discount in it. Then standing still pays as well: see the documents",
            ),
        ],
        "getting closer to the finish over the track's surfaces. What a car cannot drive in that time is settled in the next decisions",
    ),
    pays("finish", &[("points", 10.0, "once")], "crossing the finish"),
    pays(
        "checkpoint",
        &[("points", 1.0, "for each that counts, and each lap")],
        "checkpoints and laps",
    ),
    pays(
        "time",
        &[("per_s", -0.1, "below 0, or it pays for being slow")],
        "time passing",
    ),
    pays(
        "speed",
        &[("per_m", 0.01, "for each metre driven, wherever to")],
        "driving, in any direction",
    ),
    pays(
        "crash",
        &[
            ("points", -0.5, "for each decision with a crash in it"),
            ("over_m_per_s", 5.0, "softer ones do not count"),
        ],
        "hitting something with the body",
    ),
    ends(
        "stuck",
        &[
            ("seconds", 5.0, "without getting closer to the finish"),
            ("metres", 2.0, "less than this is not getting closer"),
        ],
        "no closer to the finish for some time: a failure",
    ),
    ends(
        "time_limit",
        &[("seconds", 120.0, "from the begin of the try")],
        "out of time: only cut off, the task itself has not ended",
    ),
    ends(
        "off_track",
        &[(
            "seconds",
            2.0,
            "on the ground beside the track, or in the air",
        )],
        "away from the track for some time: a failure",
    ),
    ends(
        "upside_down",
        &[("seconds", 2.0, "on the roof")],
        "on the roof for some time: a failure",
    ),
];

pub fn entry(group: Group, name: &str) -> Option<&'static Entry> {
    CATALOGUE
        .iter()
        .find(|e| e.group == group && e.name == name)
}

/// A part that somebody has picked: its name, and all of its settings in the order of the catalogue.
#[derive(Debug, Clone, PartialEq)]
pub struct Picked {
    pub name: String,
    pub settings: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Sense {
    Car,
    Pressed,
    Compass,
    Lidar,
    Left,
    Everything,
}

/// A sense with its place among the numbers that an agent sees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct See {
    pub what: Sense,
    pub at: u32,
    pub width: u32,
    /// The part's shape: 1 to 3 numbers, unused ones 0.
    pub shape: [u32; 3],
    /// Of a lidar: where its rays begin in [`Kit::rays`], and its settings.
    pub first: u32,
    pub far_m: f32,
    pub level: bool,
    pub slope: bool,
    pub surface: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Term {
    Closer,
    Finish,
    Checkpoint,
    Time,
    Speed,
    Crash,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pay {
    pub what: Term,
    pub weight: f32,
    /// `shaped`, or `over_m_per_s`.
    pub set: f32,
}

/// Why a try ended. The numbers are those of `infos["end"]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum End {
    #[default]
    None = 0,
    Finished = 1,
    /// A sixth near piece: nobody knows what the real game does from here on.
    Refused = 2,
    Stuck = 3,
    TimeLimit = 4,
    OffTrack = 5,
    UpsideDown = 6,
    /// A user's own function.
    Own = 7,
}

pub const ENDS: [&str; 8] = [
    "none",
    "finished",
    "refused",
    "stuck",
    "time_limit",
    "off_track",
    "upside_down",
    "own",
];

impl End {
    pub const ALL: [End; 8] = [
        End::None,
        End::Finished,
        End::Refused,
        End::Stuck,
        End::TimeLimit,
        End::OffTrack,
        End::UpsideDown,
        End::Own,
    ];
    /// The task is over: there is nothing after it.
    pub fn is_ended(self) -> bool {
        matches!(
            self,
            End::Finished | End::Stuck | End::OffTrack | End::UpsideDown
        )
    }
    /// Only cut off: the car could have driven on.
    pub fn is_cut(self) -> bool {
        matches!(self, End::TimeLimit | End::Refused)
    }
}

/// An end that somebody has picked, in updates. `finished` and `refused` are always there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Close {
    pub what: End,
    pub updates: u32,
    pub metres: f32,
}

/// Everything that was picked, for one track.
#[derive(Debug, Clone, PartialEq)]
pub struct Kit {
    /// What each action holds.
    pub actions: Vec<Buttons>,
    /// Updates that a decision lasts.
    pub steps: u32,
    /// Up to this many decisions at random, before the agent takes over.
    pub vary: u32,
    pub sees: Vec<See>,
    pub critic: Vec<See>,
    pub pays: Vec<Pay>,
    pub ends: Vec<Close>,
    /// The discount for a decision; only [`Term::Closer`] with `shaped` asks for it.
    pub gamma: f32,
    /// The directions of all lidars' rays: forward, left, up.
    pub rays: Vec<V3>,
}

fn setting(entry: &Entry, picked: &Picked, name: &str) -> f64 {
    let i = entry.settings.iter().position(|s| s.0 == name);
    i.and_then(|i| picked.settings.get(i).copied())
        .unwrap_or_default()
}

/// Sine and cosine by their series: the computer's own are not the same everywhere.
fn sine_cosine(angle: f64) -> (f64, f64) {
    let (mut s, mut c, mut term) = (0.0, 0.0, 1.0);
    for n in 0..40 {
        match n % 4 {
            0 => c += term,
            1 => s += term,
            2 => c -= term,
            _ => s -= term,
        }
        term *= angle / f64::from(n + 1);
    }
    (s, c)
}

/// All of a picked part's settings, checked against the catalogue.
fn checked<'a>(
    group: Group,
    picked: &'a Picked,
) -> Result<(&'static Entry, impl Fn(&str) -> f64 + 'a), String> {
    let entry =
        entry(group, &picked.name).ok_or_else(|| format!("there is no part {:?}", picked.name))?;
    if picked.settings.len() != entry.settings.len()
        || !picked.settings.iter().all(|v| v.is_finite())
    {
        return Err(format!("{}: every setting must be a number", entry.name));
    }
    Ok((entry, move |name: &str| setting(entry, picked, name)))
}

fn whole(what: &str, value: f64, from: u32, to: u32) -> Result<u32, String> {
    if value.fract() != 0.0 || value < f64::from(from) || value > f64::from(to) {
        return Err(format!(
            "{what} must be a whole number from {from} to {to}, not {value}"
        ));
    }
    Ok(value as u32)
}

fn senses(
    picked: &[Picked],
    actions: usize,
    track: &TrackMap,
    rays: &mut Vec<V3>,
) -> Result<Vec<See>, String> {
    let mut out: Vec<See> = Vec::new();
    let mut at = 0;
    // The order is the catalogue's, whatever somebody wrote first.
    for e in CATALOGUE.iter().filter(|e| e.group == Group::Sees) {
        let mut same = picked.iter().filter(|p| p.name == e.name);
        let Some(p) = same.next() else { continue };
        if same.next().is_some() {
            return Err(format!("{} is picked twice", e.name));
        }
        let (_, get) = checked(Group::Sees, p)?;
        let mut see = See {
            what: Sense::Car,
            at,
            width: 0,
            shape: [0; 3],
            first: rays.len() as u32,
            far_m: 0.0,
            level: false,
            slope: false,
            surface: false,
        };
        (see.what, see.shape) = match e.name {
            "car" => (Sense::Car, [CAR as u32, 0, 0]),
            "pressed" => {
                let last = whole("pressed: last", get("last"), 1, PRESSED as u32)?;
                (Sense::Pressed, [last, actions as u32, 0])
            }
            "compass" => (Sense::Compass, [4, 0, 0]),
            "left" => (Sense::Left, [1, 0, 0]),
            "everything" => (
                Sense::Everything,
                [(CAR + 24 + track.triggers.len()) as u32, 0, 0],
            ),
            _ => {
                let n = whole("lidar: rays", get("rays"), 1, 256)?;
                let heights = whole("lidar: heights", get("heights"), 1, 16)?;
                let (angle, low, high) = (get("angle_deg"), get("low"), get("high"));
                if !(0.0..=360.0).contains(&angle) || low > high || low < -20.0 || high > 20.0 {
                    return Err("lidar: angle_deg is from 0 to 360, and low not above high".into());
                }
                if !(1.0..=1000.0).contains(&get("far_m")) {
                    return Err("lidar: far_m is from 1 to 1000".into());
                }
                see.far_m = get("far_m") as f32;
                (see.level, see.slope, see.surface) = (
                    get("level") != 0.0,
                    get("slope") != 0.0,
                    get("surface") != 0.0,
                );
                for h in 0..heights {
                    let up = if heights == 1 {
                        (low + high) / 2.0
                    } else {
                        low + (high - low) * f64::from(h) / f64::from(heights - 1)
                    };
                    for k in 0..n {
                        // A whole round has no two rays the same way; otherwise the outermost lie on the edges, left first.
                        let part = match n {
                            1 => 0.0,
                            _ if angle == 360.0 => 0.5 - f64::from(k) / f64::from(n),
                            _ => 0.5 - f64::from(k) / f64::from(n - 1),
                        };
                        let (s, c) = sine_cosine(part * angle.to_radians());
                        let long = (1.0 + up * up).sqrt();
                        rays.push([(c / long) as f32, (s / long) as f32, (up / long) as f32]);
                    }
                }
                let channels = 1 + u32::from(see.slope) + u32::from(see.surface);
                (Sense::Lidar, [heights, n, channels])
            }
        };
        see.width = see.shape.iter().filter(|n| **n > 0).product();
        at += see.width;
        out.push(see);
    }
    if out.len() < picked.len() {
        let unknown = picked
            .iter()
            .find(|p| entry(Group::Sees, &p.name).is_none());
        return Err(format!(
            "there is no sense {:?}",
            unknown.map_or("?", |p| &p.name)
        ));
    }
    Ok(out)
}

/// What somebody asks for, before it is checked against a track.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub actions: Vec<Buttons>,
    pub steps: u32,
    pub vary_s: f64,
    pub look_ahead_s: f64,
    pub sees: Vec<Picked>,
    pub critic: Vec<Picked>,
    pub pays: Vec<Picked>,
    pub ends: Vec<Picked>,
}

impl Kit {
    pub fn new(asked: &Asked, track: &TrackMap) -> Result<Self, String> {
        let actions = &asked.actions;
        if actions.is_empty() || actions.len() > 255 {
            return Err("there must be from 1 to 255 actions".into());
        }
        if !actions.iter().all(|b| b.is_possible()) {
            return Err("an action holds buttons that cannot be held together".into());
        }
        if asked.steps == 0 || asked.steps > 600 {
            return Err("a decision lasts from 1 to 600 steps of the game".into());
        }
        let decision_s = asked.steps as f32 / UPDATES_PER_S;
        let gamma = 1.0 - decision_s / asked.look_ahead_s as f32;
        if !(gamma > 0.0 && gamma < 1.0) {
            return Err(format!(
                "look_ahead_s must be longer than a decision, which is {decision_s:.3} s"
            ));
        }
        if !(0.0..=60.0).contains(&asked.vary_s) {
            return Err("vary_s is from 0 to 60 seconds".into());
        }
        let updates = |s: f64| (s as f32 * UPDATES_PER_S).round() as u32;
        let mut rays = Vec::new();
        let sees = senses(&asked.sees, actions.len(), track, &mut rays)?;
        let critic = senses(&asked.critic, actions.len(), track, &mut rays)?;
        let mut pays: Vec<Pay> = Vec::new();
        for p in &asked.pays {
            let (e, get) = checked(Group::Pays, p)?;
            let (what, weight, set) = match e.name {
                "closer" => (Term::Closer, get("per_m"), get("shaped")),
                "finish" => (Term::Finish, get("points"), 0.0),
                "checkpoint" => (Term::Checkpoint, get("points"), 0.0),
                "time" => (Term::Time, get("per_s"), 0.0),
                "speed" => (Term::Speed, get("per_m"), 0.0),
                _ => (Term::Crash, get("points"), get("over_m_per_s")),
            };
            if pays.iter().any(|p| p.what == what) {
                return Err(format!("{} is picked twice", e.name));
            }
            pays.push(Pay {
                what,
                weight: weight as f32,
                set: set as f32,
            });
        }
        let mut ends: Vec<Close> = Vec::new();
        for p in &asked.ends {
            let (e, get) = checked(Group::Ends, p)?;
            let what = match e.name {
                "stuck" => End::Stuck,
                "time_limit" => End::TimeLimit,
                "off_track" => End::OffTrack,
                _ => End::UpsideDown,
            };
            if !(get("seconds") > 0.0 && get("seconds") <= 36_000.0) {
                return Err(format!(
                    "{}: seconds must be above 0, and at most ten hours",
                    e.name
                ));
            }
            if ends.iter().any(|x| x.what == what) {
                return Err(format!("{} is picked twice", e.name));
            }
            ends.push(Close {
                what,
                updates: updates(get("seconds")).max(1),
                metres: if what == End::Stuck {
                    get("metres") as f32
                } else {
                    0.0
                },
            });
        }
        Ok(Self {
            actions: actions.clone(),
            steps: asked.steps,
            vary: (asked.vary_s as f32 / decision_s).round() as u32,
            sees,
            critic,
            pays,
            ends,
            gamma,
            rays,
        })
    }

    /// How many numbers an agent sees.
    pub fn width(sees: &[See]) -> usize {
        sees.last().map_or(0, |s| (s.at + s.width) as usize)
    }

    /// Of each sense its name, where its numbers begin, and its shape: for Python.
    pub fn parts(sees: &[See]) -> Vec<(String, u32, Vec<u32>)> {
        sees.iter()
            .map(|s| {
                let name = format!("{:?}", s.what).to_lowercase();
                let shape = s.shape.iter().copied().filter(|n| *n > 0);
                (name, s.at, shape.collect())
            })
            .collect()
    }

    pub fn decision_s(&self) -> f32 {
        self.steps as f32 / UPDATES_PER_S
    }

    /// The most updates of a try, 10 minutes without a limit: so much of it is kept for a ghost.
    pub fn longest(&self) -> u32 {
        let limit = self.ends.iter().find(|e| e.what == End::TimeLimit);
        limit.map_or((600.0 * UPDATES_PER_S) as u32, |e| e.updates)
    }
}
