//! What somebody has chosen for themselves, whatever game is open: the driving keys, the cameras, how the picture moves, the sound, how the
//! lines of all ghosts look, and how trainings are shown. For a host that remembers it (`docs/studio/library.md`).
//!
//! Each choice has a name of its own ([`names`]), such as `sound.volume`, and only what is not as usual is told. So a host can store them one by
//! one, and need not touch what it does not know. They come back from outside: whatever a command would not take is as if nobody had chosen.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value as Json, json};
use tmds_core::ghosts::Medal;

use crate::cameras::{CameraChoice, CarCamera, Habits};
use crate::commands::{CameraSet, Command, EffectsSet, LinesSet, PlaybackSet, SoundSet};
use crate::crowd::{CrowdTaste, MAX_TRIES_SHOWN, USUAL_TRIES};
use crate::document::{Document, Part, Value};
use crate::history::Caller;
use crate::keys::{Does, Keys};
use crate::lines::{LineColour, LineField, LinePart};
use crate::physics::Lab;
use crate::session::Session;
use crate::sounds::{Effect, Loudness, usual};

/// Choices by their names.
pub type Choices = BTreeMap<String, Json>;
/// What has become of them. `None`: as usual again.
pub type Changes = BTreeMap<String, Option<Json>>;

/// Where the names begin that are the session's. Everything else in a host's record is somebody else's.
pub const GROUPS: [&str; 11] = [
    "keys",
    "smooth",
    "countdown",
    "speed",
    "sound",
    "effects",
    "lines",
    "camera",
    "medals",
    "physics",
    "crowds",
];

const MUSIC: &str = "effects.music.on";

/// Without all of these only the signals are left, or nothing.
const MORE_THAN_SIGNALS: [Effect; 6] = [
    Effect::Engine,
    Effect::NearestEngine,
    Effect::Skid,
    Effect::Crash,
    Effect::Horn,
    Effect::BoostSound,
];

/// What was stored before there was music does not speak of it. Whoever had chosen "Signals only" then, or no sound at all, does not want any: that is added.
/// Whether it was so. [`Session::choices`] always speaks of the music when these are off.
pub fn without_music(stored: &mut Choices) -> bool {
    let is_so = lacks_music(stored);
    if is_so {
        stored.insert(MUSIC.into(), false.into());
    }
    is_so
}

/// Only the signals are left, or nothing, and nothing is said of the music.
fn lacks_music(all: &Choices) -> bool {
    let is_on = |e: &Effect| {
        let on = all.get(&format!("effects.{}.on", effect_name(*e)));
        on.and_then(Json::as_bool).unwrap_or(usual(*e).on)
    };
    !all.contains_key(MUSIC) && !MORE_THAN_SIGNALS.iter().any(is_on)
}

/// Of these choices those of programs were taken out. If that was the music, it is as usual, and has to be said where [`without_music`] would take it for old.
pub(crate) fn say_the_music(all: &mut Choices) {
    if lacks_music(all) {
        all.insert(MUSIC.into(), usual(Effect::Music).on.into());
    }
}

/// Whether this is the name of a choice about one of these effects.
pub(crate) fn is_about(name: &str, which: impl Fn(Effect) -> bool) -> bool {
    let of = name
        .strip_prefix("effects.")
        .and_then(|n| n.split('.').next());
    of.is_some_and(|n| {
        Effect::ALL
            .into_iter()
            .any(|e| effect_name(e) == n && which(e))
    })
}

/// The parts of a line's look. Those of one row only make sense together.
///
/// `lines.set` has one thickness and one strength, which are those of what is shown. Here lines and trails have their own, and so are both there again, whichever
/// of them is shown the next time.
const LINES: [&[&str]; 11] = [
    &["shown"],
    &["width", "width_in"],
    &["opacity"],
    &["trail_width", "trail_width_in"],
    &["trail_opacity"],
    &["through"],
    // After those that are told together with a part.
    &["part"],
    &["next_s"],
    &["trail_s"],
    &["colour"],
    &["legend"],
];

/// What a name in [`LINES`] is called by `lines.set`, and the part that has to be shown for it.
fn line_field(name: &str) -> (&str, Option<LinePart>) {
    match name.strip_prefix("trail_") {
        Some(own @ ("width" | "width_in" | "opacity")) => (own, Some(LinePart::Trail)),
        _ if matches!(name, "width" | "width_in" | "opacity") => (name, Some(LinePart::Whole)),
        _ => (name, None),
    }
}

/// How trainings are shown at first, as `crowds.set` has it.
const CROWDS: [&str; 3] = ["crowds.colour", "crowds.lines", "crowds.most"];

/// How the camera behind the car is turned, as `camera.set` has it.
const CAMERA: [&str; 3] = ["yaw_deg", "pitch_deg", "distance"];

/// Which camera goes with the car.
const WHICH_CAMERA: &str = "camera.which";

/// What the cameras do by themselves, for whoever drives and for whoever watches, as `camera.choose` has it.
fn habits(c: &mut CameraChoice) -> [(&'static str, &mut bool); 10] {
    let [d, w] = [&mut c.driving, &mut c.watching].map(|h: &mut Habits| {
        let Habits {
            loops,
            jumps,
            boosts,
            finish,
            reversing,
        } = h;
        [loops, jumps, boosts, finish, reversing]
    });
    let [a, b, c, d, e] = d;
    let [f, g, h, i, j] = w;
    [
        ("camera.driving.loops", a),
        ("camera.driving.jumps", b),
        ("camera.driving.boosts", c),
        ("camera.driving.finish", d),
        ("camera.driving.reversing", e),
        ("camera.watching.loops", f),
        ("camera.watching.jumps", g),
        ("camera.watching.boosts", h),
        ("camera.watching.finish", i),
        ("camera.watching.reversing", j),
    ]
}

/// The physics lab: whether it is open, and its switches as `physics.set_overlays` has them.
fn lab(l: &mut Lab) -> [(&'static str, &mut bool); 9] {
    let o = &mut l.overlays;
    [
        ("open", &mut l.is_open),
        ("forces", &mut o.forces),
        ("speed", &mut o.speed),
        ("contacts", &mut o.contacts),
        ("grip", &mut o.grip),
        ("collision", &mut o.collision),
        ("surface", &mut o.surface),
        ("checkpoints", &mut o.checkpoints),
        ("hit_lines", &mut o.hit_lines),
    ]
}

/// A name as it is written outside.
fn word(of: impl serde::Serialize) -> String {
    match serde_json::to_value(of) {
        Ok(Json::String(s)) => s,
        _ => String::new(),
    }
}

/// As `effects.set` calls it.
fn effect_name(e: Effect) -> &'static str {
    match e {
        Effect::Music => "music",
        Effect::Engine => "engine",
        Effect::NearestEngine => "nearest_engine",
        Effect::Checkpoint => "checkpoint",
        Effect::Skid => "skid",
        Effect::Crash => "crash",
        Effect::Horn => "horn",
        Effect::BoostSound => "boost_sound",
        Effect::CountdownBeeps => "countdown_beeps",
        Effect::CountdownPictures => "countdown_pictures",
        Effect::StartLamps => "start_lamps",
        Effect::RaceDisplay => "race_display",
        Effect::Fades => "fades",
        Effect::TurningSky => "turning_sky",
        Effect::TyreSmoke => "tyre_smoke",
        Effect::CarLights => "car_lights",
        Effect::GuessedBraking => "guessed_braking",
    }
}

/// Everything that can be chosen, by its name.
pub fn names() -> Vec<String> {
    let own = ["smooth", "countdown", "speed", "sound.on", "sound.volume"];
    let mut all: Vec<String> = own.map(str::to_owned).into();
    all.extend(CAMERA.map(|f| format!("camera.{f}")));
    all.push(WHICH_CAMERA.into());
    all.extend(CROWDS.map(str::to_owned));
    all.extend(habits(&mut CameraChoice::default()).map(|(f, _)| f.to_owned()));
    all.extend(Medal::ALL.map(|m| format!("medals.{}", m.name())));
    all.extend(Does::ALL.map(|d| format!("keys.{}", word(d))));
    all.extend(lab(&mut Lab::default()).map(|(f, _)| format!("physics.{f}")));
    for e in Effect::ALL {
        let name = effect_name(e);
        all.push(format!("effects.{name}.on"));
        if e.has_whose() {
            all.push(format!("effects.{name}.whose"));
        }
    }
    let lines = LINES.iter().copied().flatten();
    all.extend(lines.map(|f| format!("lines.{f}")));
    all
}

/// What was changed between the two.
pub fn changes(from: &Choices, to: &Choices) -> Changes {
    let gone = from.keys().filter(|k| !to.contains_key(*k));
    let gone = gone.map(|k| (k.clone(), None));
    let other = to.iter().filter(|(k, v)| from.get(*k) != Some(v));
    gone.chain(other.map(|(k, v)| (k.clone(), Some(v.clone()))))
        .collect()
}

impl Document {
    /// A new project with what somebody has chosen for themselves, not for one game: the sounds, how the lines of all ghosts look, and which
    /// medals' ghosts are shown.
    pub(crate) fn choices_only(&self) -> Self {
        let effects = Effect::ALL.into_iter();
        let effects = effects.flat_map(|e| [Part::EffectOn(e), Part::EffectOfAll(e)]);
        let lines = LineField::ALL.map(|f| Part::Line(None, f));
        let mut new = Self::default();
        let medals = Medal::ALL.map(Part::MedalShown);
        for part in effects.chain(lines).chain(medals) {
            if let Some(slot) = self.slot(part) {
                new.put(part, Some(slot));
            }
        }
        new
    }

    /// How the lines of all ghosts look, where that is not as usual.
    fn chosen_lines(&self, put: &mut impl FnMut(&str, Json)) {
        let look = self.line(None);
        let usual = Self::default();
        if self.lines_shown() {
            put("shown", true.into());
        }
        if !self.legend_shown() {
            put("legend", false.into());
        }
        for (part, names) in [
            (LinePart::Whole, ["width", "width_in", "opacity"]),
            (
                LinePart::Trail,
                ["trail_width", "trail_width_in", "trail_opacity"],
            ),
        ] {
            let [now, usual] = [self, &usual].map(|d| d.line_as(None, part));
            let [width, width_in, opacity] = names;
            if now.width != usual.width {
                put(width, now.width.value().into());
                put(width_in, json!(now.width.of));
            }
            if now.opacity != usual.opacity {
                let hundredths = (f64::from(now.opacity) * 100.0).round();
                put(opacity, (hundredths / 100.0).into());
            }
        }
        if let Some(t) = look.through {
            put("through", json!(t));
        }
        let usual = usual.line(None);
        if look.part != usual.part {
            put("part", json!(look.part));
        }
        if look.next_s != usual.next_s {
            put("next_s", look.next_s.into());
        }
        if look.trail_s != usual.trail_s {
            put("trail_s", look.trail_s.into());
        }
        if look.colour != LineColour::Own {
            put("colour", json!(look.colour));
        }
    }
}

impl Session {
    /// Everything that is not as usual.
    pub fn choices(&self) -> Choices {
        let s = self.state();
        let mut all = Choices::new();
        for (d, keys) in s.keys.chosen() {
            all.insert(format!("keys.{}", word(d)), json!(keys));
        }
        let t = &s.stage.transport;
        for (name, on) in [("smooth", t.smooth), ("countdown", t.countdown)] {
            if on {
                all.insert(name.into(), true.into());
            }
        }
        if t.speed != 1.0 {
            all.insert("speed".into(), t.speed.into());
        }
        // Rounded, or a turn that comes back would be another one.
        let round = |v: f64, to: f64| (v * to).round() / to;
        let b = s.stage.behind;
        let camera = [
            round(f64::from(b.yaw).to_degrees() % 360.0, 10.0),
            round(f64::from(b.pitch).to_degrees(), 10.0),
            round(b.distance.into(), 100.0),
        ];
        for ((field, now), usual) in CAMERA.iter().zip(camera).zip([0.0, 0.0, 1.0]) {
            if now != usual {
                all.insert(format!("camera.{field}"), now.into());
            }
        }
        let (mut now, mut usual_cameras) = (s.stage.cameras, CameraChoice::default());
        if now.camera != usual_cameras.camera {
            all.insert(WHICH_CAMERA.into(), json!(now.camera));
        }
        for ((name, now), (_, usual)) in
            habits(&mut now).into_iter().zip(habits(&mut usual_cameras))
        {
            if now != usual {
                all.insert(name.into(), (*now).into());
            }
        }
        let (mut now, mut usual_lab) = (s.stage.lab, Lab::default());
        for ((name, now), (_, usual)) in lab(&mut now).into_iter().zip(lab(&mut usual_lab)) {
            if now != usual {
                all.insert(format!("physics.{name}"), (*now).into());
            }
        }
        let (now, usual_crowds) = (s.stage.crowds, CrowdTaste::default());
        let [colour, lines, most] = CROWDS;
        if now.look.by != usual_crowds.look.by {
            all.insert(colour.into(), json!(now.look.by));
        }
        if now.look.lines != usual_crowds.look.lines {
            all.insert(lines.into(), now.look.lines.into());
        }
        if let Some(n) = now.most {
            all.insert(most.into(), n.into());
        }
        for m in Medal::ALL {
            let shown = s.doc.medal_shown(m);
            if shown != Document::default().medal_shown(m) {
                all.insert(format!("medals.{}", m.name()), shown.into());
            }
        }
        let (now, at_first) = (s.stage.sound, Loudness::default());
        if now.on != at_first.on {
            all.insert("sound.on".into(), now.on.into());
        }
        if now.volume != at_first.volume {
            all.insert("sound.volume".into(), now.volume.into());
        }
        for e in Effect::ALL {
            let (now, usual) = (s.doc.effect(e), usual(e));
            let name = effect_name(e);
            if now.on != usual.on {
                all.insert(format!("effects.{name}.on"), now.on.into());
            }
            if now.whose != usual.whose {
                all.insert(format!("effects.{name}.whose"), json!(now.whose));
            }
        }
        let is_on = |e: &Effect| s.doc.effect(*e).on;
        if !MORE_THAN_SIGNALS.iter().any(is_on) {
            // As usual or not: see `without_music`.
            all.insert(MUSIC.into(), is_on(&Effect::Music).into());
        }
        s.doc.chosen_lines(&mut |name, value| {
            all.insert(format!("lines.{name}"), value);
        });
        all
    }

    /// These were chosen another time, or in another window. That is how things are, and no step of anybody. What nobody could choose here is as
    /// usual; names that are not known are left alone.
    pub fn set_choices(&mut self, new: &Changes) {
        // Whatever programs have made of them.
        if !crate::guests::IN_A_BROWSER {
            let before = &mut self.state_mut().guests.before;
            before.retain(|name, _| !new.contains_key(name));
        }
        self.set_chosen_keys(new);
        for name in ["smooth", "countdown"] {
            if let Some(on) = new.get(name) {
                let on = on.as_ref().and_then(Json::as_bool).unwrap_or(false);
                self.choose::<PlaybackSet>(Map::from_iter([(name.into(), on.into())]));
            }
        }
        if let Some(speed) = new.get("speed") {
            let set = |v: Json| Map::from_iter([("speed".to_owned(), v)]);
            let speed = speed.clone().filter(Json::is_number);
            if !speed.is_some_and(|v| self.choose::<PlaybackSet>(set(v))) {
                self.choose::<PlaybackSet>(set(1.0.into()));
            }
        }
        for field in CAMERA {
            if let Some(v) = new.get(&format!("camera.{field}")) {
                let set = |v: Json| {
                    let of = ("of".to_owned(), "behind".into());
                    Map::from_iter([of, (field.to_owned(), v)])
                };
                if !self.choose::<CameraSet>(set(v.clone().unwrap_or(Json::Null))) {
                    self.choose::<CameraSet>(set(Json::Null));
                }
            }
        }
        self.set_cameras(new);
        self.set_lab(new);
        self.set_crowds(new);
        self.set_medals(new);
        for field in ["on", "volume"] {
            self.choose_fields::<SoundSet>("sound", &[field], new);
        }
        for e in Effect::ALL {
            let (name, usual) = (effect_name(e), usual(e));
            let on = new.get(&format!("effects.{name}.on"));
            let on = on.map(|v| v.as_ref().and_then(Json::as_bool).unwrap_or(usual.on));
            let whose = new.get(&format!("effects.{name}.whose"));
            let whose = whose.filter(|_| e.has_whose()).map(|v| {
                let whose = v.clone().and_then(|v| serde_json::from_value(v).ok());
                whose.unwrap_or(usual.whose)
            });
            if on.is_some() || whose.is_some() {
                let to = json!({ "on": on, "whose": whose });
                self.choose::<EffectsSet>(Map::from_iter([(name.into(), to)]));
            }
        }
        self.set_lines(new);
    }

    fn set_lines(&mut self, new: &Changes) {
        // A thickness is taken for the part that is shown, so another one may be shown on the way.
        let part = self.state().doc.line(None).part;
        for fields in LINES {
            self.choose_fields::<LinesSet>("lines", fields, new);
            if fields == ["part"] && !new.contains_key("lines.part") {
                self.choose::<LinesSet>(Map::from_iter([("part".into(), json!(part))]));
            }
        }
    }

    /// Everything is as usual again.
    pub fn forget_choices(&mut self) {
        self.set_choices(&names().into_iter().map(|n| (n, None)).collect());
    }

    fn set_cameras(&mut self, new: &Changes) {
        let mut usual = CameraChoice::default();
        let mut is_new = false;
        let now = &mut self.state_mut().stage.cameras;
        if let Some(which) = new.get(WHICH_CAMERA) {
            let which = which.clone().and_then(|v| serde_json::from_value(v).ok());
            now.camera = which.unwrap_or(CarCamera::default());
            is_new = true;
        }
        for ((name, now), (_, usual)) in habits(now).into_iter().zip(habits(&mut usual)) {
            if let Some(on) = new.get(name) {
                *now = on.as_ref().and_then(Json::as_bool).unwrap_or(*usual);
                is_new = true;
            }
        }
        if is_new {
            self.turned();
        }
    }

    /// Not by its commands: they need an open track.
    fn set_lab(&mut self, new: &Changes) {
        let mut usual = Lab::default();
        let mut is_new = false;
        let now = &mut self.state_mut().stage.lab;
        for ((name, now), (_, usual)) in lab(now).into_iter().zip(lab(&mut usual)) {
            if let Some(on) = new.get(&format!("physics.{name}")) {
                *now = on.as_ref().and_then(Json::as_bool).unwrap_or(*usual);
                is_new = true;
            }
        }
        if is_new {
            self.turned();
        }
    }

    /// For the next one that is opened: one that is there stays as it is.
    fn set_crowds(&mut self, new: &Changes) {
        let usual = CrowdTaste::default();
        let now = &mut self.state_mut().stage.crowds;
        let [colour, lines, most] = CROWDS;
        if let Some(v) = new.get(colour) {
            let by = v.clone().and_then(|v| serde_json::from_value(v).ok());
            now.look.by = by.unwrap_or(usual.look.by);
        }
        if let Some(v) = new.get(lines) {
            let on = v.as_ref().and_then(Json::as_bool);
            now.look.lines = on.unwrap_or(usual.look.lines);
        }
        if let Some(v) = new.get(most) {
            let n = v.as_ref().and_then(Json::as_u64);
            let n = n.and_then(|n| usize::try_from(n).ok());
            now.most = n.filter(|n| (1..=MAX_TRIES_SHOWN).contains(n) && *n != USUAL_TRIES);
        }
    }

    /// They are shown on every track, so none has to be open.
    fn set_medals(&mut self, new: &Changes) {
        let usual = Document::default();
        let shown = Medal::ALL.map(|m| {
            let v = new.get(&format!("medals.{}", m.name()))?;
            let on = v.as_ref().and_then(Json::as_bool);
            Some((m, on.filter(|on| *on != usual.medal_shown(m))))
        });
        if shown.iter().all(Option::is_none) {
            return;
        }
        let set = self.edit_at_start("Medals", |cx| {
            for (m, on) in shown.into_iter().flatten() {
                cx.set(Part::MedalShown(m), on.map(Value::Flag));
            }
            Ok(())
        });
        debug_assert!(set.is_ok(), "they can always be shown");
    }

    fn set_chosen_keys(&mut self, new: &Changes) {
        let mut chosen = self.state().keys.chosen();
        let mut is_new = false;
        for d in Does::ALL {
            let Some(keys) = new.get(&format!("keys.{}", word(d))) else {
                continue;
            };
            is_new = true;
            match keys.clone().and_then(|k| serde_json::from_value(k).ok()) {
                Some(keys) => chosen.insert(d, keys),
                None => chosen.remove(&d),
            };
        }
        if is_new {
            self.state_mut().keys = Keys::with(chosen);
            self.turned();
        }
    }

    /// Fields that only make sense together: if they are not taken as they are, all of them are as usual. What of them is not new stays.
    fn choose_fields<C: DeserializeOwned + Into<Command>>(
        &mut self,
        group: &str,
        fields: &[&'static str],
        new: &Changes,
    ) {
        let path = |f: &str| format!("{group}.{f}");
        if !fields.iter().any(|f| new.contains_key(&path(f))) {
            return;
        }
        let now = if fields.len() > 1 {
            self.choices()
        } else {
            Choices::new()
        };
        let value = |f: &'static str| {
            let value = match new.get(&path(f)) {
                Some(v) => v.as_ref(),
                None => now.get(&path(f)),
            };
            (f, value.cloned().unwrap_or(Json::Null))
        };
        let set = |s: &mut Self, all: &[(&str, Json)]| {
            let mut params = Map::new();
            for (f, v) in all {
                let (name, part) = if group == "lines" {
                    line_field(f)
                } else {
                    (*f, None)
                };
                params.insert(name.to_owned(), v.clone());
                if let Some(p) = part {
                    params.insert("part".into(), json!(p));
                }
            }
            s.choose::<C>(params)
        };
        let all: Vec<_> = fields.iter().map(|f| value(f)).collect();
        if !set(self, &all) {
            let reset: Vec<_> = fields.iter().map(|f| (*f, Json::Null)).collect();
            set(self, &reset);
        }
    }

    /// Whether the command has taken it. Not by [`Session::call`], which would bring every command there is into the web version: 470 KB.
    fn choose<C: DeserializeOwned + Into<Command>>(&mut self, params: Map<String, Json>) -> bool {
        let command = serde_json::from_value::<C>(params.into());
        command.is_ok_and(|c| self.run(Caller::Start, c.into()).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Caller::Person;
    use crate::made_up;
    use crate::names::GhostKey;
    use crate::sounds::ForWhom;

    fn session() -> Session {
        let mut s = Session::default();
        s.open_race(Some(made_up::race()));
        s
    }

    fn call(s: &mut Session, name: &str, params: Json) {
        s.call(Person, name, params)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }

    fn open_training(s: &mut Session) {
        let pack = made_up::pack(&made_up::ground(), 30);
        s.open_crowd("Night run", pack.into()).expect("opens");
    }

    /// Something else than usual for everything there is.
    fn choose_all(s: &mut Session) {
        for (i, d) in Does::ALL.into_iter().enumerate() {
            let keys = json!([format!("F{}", i + 1)]);
            call(s, "drive.set_keys", json!({ "does": d, "keys": keys }));
        }
        call(
            s,
            "playback.set",
            json!({ "smooth": true, "countdown": true, "speed": 0.5 }),
        );
        call(
            s,
            "camera.set",
            json!({ "of": "behind", "yaw_deg": -123.4, "pitch_deg": 21.7, "distance": 2.35 }),
        );
        call(s, "camera.choose", json!({ "camera": "bumper" }));
        for (when, on) in [("driving", false), ("watching", true)] {
            call(
                s,
                "camera.choose",
                json!({ "when": when, "loops": on, "jumps": on, "boosts": on, "finish": on, "reversing": false }),
            );
        }
        call(s, "physics.open", json!({}));
        call(
            s,
            "physics.set_overlays",
            json!({ "forces": false, "speed": false, "contacts": false, "grip": false, "collision": true, "surface": true, "checkpoints": true, "hit_lines": true }),
        );
        for (medal, on) in [("gold", false), ("silver", true), ("bronze", true)] {
            call(s, "ghosts.set", json!({ "ghosts": medal, "shown": on }));
        }
        open_training(s);
        let crowd = s.state().crowds().last().expect("a training").number;
        let few = json!({ "crowd": crowd, "colour": "points", "lines": true, "most": 7 });
        call(s, "crowds.set", few);
        call(s, "sound.set", json!({ "on": true, "volume": 0.31 }));
        for e in Effect::ALL {
            let usual = usual(e);
            let mut to = json!({ "on": !usual.on });
            if e.has_whose() {
                to["whose"] = match usual.whose {
                    ForWhom::All => "followed".into(),
                    ForWhom::Followed => "all".into(),
                };
            }
            call(s, "effects.set", json!({ effect_name(e): to }));
        }
        let colours = json!({
            "by": "slide", "range": { "min": -5.0, "max": 60.5 },
            "stops": [{ "share": 0.0, "colour": "#102030" }, { "share": 0.333, "colour": "#ffffff" }, { "share": 1.0, "colour": "#000000" }],
        });
        call(
            s,
            "lines.set",
            json!({ "part": "trail", "width": 12.5, "width_in": "screen", "opacity": 0.35, "trail_s": 4.5 }),
        );
        call(
            s,
            "lines.set",
            json!({
                "shown": true, "width": 1.25, "width_in": "world", "opacity": 0.45, "through": "faint",
                "part": "next", "next_s": 7.5, "colour": colours, "legend": false,
            }),
        );
    }

    fn all_new(c: &Choices) -> Changes {
        changes(&Choices::new(), c)
    }

    #[test]
    fn everything_comes_back() {
        let mut s = session();
        assert_eq!(s.choices(), Choices::new(), "nothing is told of the usual");
        choose_all(&mut s);
        let chosen = s.choices();
        let told: Vec<&String> = chosen.keys().collect();
        let mut all = names();
        all.sort();
        let group = |n: &String| n.split('.').next().is_some_and(|g| GROUPS.contains(&g));
        assert!(all.iter().all(group));
        assert_eq!(told, all.iter().collect::<Vec<_>>());
        // As text and back, as a host has it.
        let text = serde_json::to_string(&chosen).expect("text");
        let back: Choices = serde_json::from_str(&text).expect("the same");
        let mut other = session();
        other.set_choices(&all_new(&back));
        assert_eq!(other.choices(), chosen);
        assert_eq!(other.state().doc.line(None), s.state().doc.line(None));
        assert_eq!(other.state().keys, s.state().keys);
        // Nobody has done anything that could be undone.
        call(&mut other, "edit.undo", json!({}));
        assert_eq!(other.choices(), chosen);
        // Another game, or none: they are nobody's but the person's.
        other.close_game();
        assert_eq!(other.choices(), chosen);
        other.open_race(Some(made_up::race()));
        assert_eq!(other.choices(), chosen);
        other.forget_choices();
        assert_eq!(other.choices(), Choices::new());
        assert_eq!(other.state().doc.line(None), Document::default().line(None));
    }

    /// Whatever is written there, one bad value takes no other with it.
    #[test]
    fn what_cannot_be_is_left_out() {
        let mut s = session();
        choose_all(&mut s);
        let good = s.choices();
        let bad = [
            Json::Null,
            json!("glowing"),
            json!(-1),
            json!(1.0e300),
            json!([[[]]]),
            json!(["A", "B", "C", "D", "E"]),
            json!(["Ctrl+A"]),
            json!({ "by": "luck" }),
            json!({ "by": "speed", "stops": [], "range": "shown", "new": 1 }),
            json!("x".repeat(100_000)),
        ];
        // Those that only make sense together go together.
        let pair = |name: &str| {
            let field = name.strip_prefix("lines.");
            let of = LINES.iter().find(|l| field.is_some_and(|f| l.contains(&f)));
            of.map_or(vec![name.to_owned()], |l| {
                l.iter().map(|f| format!("lines.{f}")).collect()
            })
        };
        for name in names() {
            for value in &bad {
                let mut all = good.clone();
                all.insert(name.clone(), value.clone());
                all.insert("from.the.future".into(), json!(7));
                let mut other = session();
                other.set_choices(&all_new(&all));
                let mut now = other.choices();
                let mut wanted = good.clone();
                for n in pair(&name) {
                    now.remove(&n);
                    wanted.remove(&n);
                }
                assert_eq!(now, wanted, "{name} as {value:.40}");
            }
        }
    }

    /// "Signals only" from before there was music stays that, and so does silence. Who chose music with them now has it the next time.
    #[test]
    fn signals_only_stays_without_music() {
        let quiet = |s: &mut Session, more: Json| {
            call(s, "effects.set", json!({ "preset": "quiet" }));
            call(s, "effects.set", more);
            s.choices()
        };
        let mut s = session();
        let signals = quiet(&mut s, json!({}));
        let silence = quiet(
            &mut s,
            json!({ "checkpoint": { "on": false }, "countdown_beeps": { "on": false } }),
        );
        for now in [signals, silence] {
            assert_eq!(now[MUSIC], json!(false));
            let mut old = now.clone();
            old.remove(MUSIC);
            assert!(without_music(&mut old));
            assert_eq!(old, now);
            assert!(!without_music(&mut old), "once");
        }
        // Everybody else gets it.
        for name in ["effects.horn.on", "effects.engine.on"] {
            let mut old = quiet(&mut s, json!({}));
            old.retain(|n, _| n != MUSIC && n != name);
            assert!(!without_music(&mut old), "{name}");
        }
        assert!(!without_music(&mut Choices::new()));
        let mut chosen = quiet(&mut s, json!({ "music": { "on": true } }));
        assert_eq!(chosen[MUSIC], json!(true));
        assert!(!without_music(&mut chosen));
        let mut other = session();
        other.set_choices(&all_new(&chosen));
        assert!(other.state().doc.effect(Effect::Music).on);
        assert_eq!(other.choices(), chosen);
    }

    /// Another window has changed one thing: only that is changed here, and half of a pair goes with the other half that is there.
    #[test]
    fn changes_leave_the_rest_alone() {
        let mut s = session();
        choose_all(&mut s);
        let before = s.choices();
        let one = |name: &str, to: Option<Json>| Changes::from([(name.to_owned(), to)]);
        s.set_choices(&one("lines.width", Some(json!(2.0))));
        s.set_choices(&one("sound.volume", None));
        s.set_choices(&one("effects.horn.on", None));
        let mut wanted = before.clone();
        wanted.insert("lines.width".into(), json!(2.0));
        wanted.remove("sound.volume");
        wanted.remove("effects.horn.on");
        assert_eq!(s.choices(), wanted);
        let news = changes(&before, &wanted);
        assert_eq!(news.len(), 3);
        assert_eq!(news["sound.volume"], None);
        let mut other = session();
        other.set_choices(&all_new(&before));
        other.set_choices(&news);
        assert_eq!(other.choices(), wanted);
        // What cannot be is as usual, whatever was chosen here before.
        for bad in [
            "sound.volume",
            "lines.width",
            "lines.trail_width",
            "lines.trail_opacity",
            "lines.next_s",
            "lines.trail_s",
            "lines.colour",
        ] {
            let mut s = session();
            s.set_choices(&all_new(&before));
            s.set_choices(&one(bad, Some(json!(-7))));
            let mut left = s.choices();
            assert!(!left.contains_key(bad), "{bad}");
            let mut wanted = before.clone();
            for of in [&mut left, &mut wanted] {
                of.retain(|n, _| n != bad && !n.ends_with("width_in"));
            }
            assert_eq!(left, wanted, "{bad}");
        }
    }

    /// Lines and trails have a thickness, a strength and a length of their own, and none is lost while the other is shown. Nor does it matter that a change
    /// comes in from another window while a trail is shown here.
    #[test]
    fn lines_and_trails_are_both_kept() {
        let mut s = session();
        let trail = json!({ "part": "trail", "width": 1.5, "opacity": 0.4, "trail_s": 9.0 });
        call(&mut s, "lines.set", trail);
        call(
            &mut s,
            "lines.set",
            json!({ "part": "driven", "width": 6.0, "next_s": 12.0 }),
        );
        let chosen = s.choices();
        assert_eq!(chosen["lines.trail_width"], json!(1.5));
        assert_eq!(chosen["lines.trail_width_in"], json!("world"));
        assert_eq!(chosen["lines.width"], json!(6.0));
        let mut other = session();
        other.set_choices(&all_new(&chosen));
        assert_eq!(other.choices(), chosen);
        call(&mut other, "lines.set", json!({ "part": "trail" }));
        let look = other.state().doc.line(None);
        assert_eq!((look.width.value(), look.trail_s), (1.5, 9.0));
        let one = Changes::from([("lines.width".to_owned(), Some(json!(2.0)))]);
        other.set_choices(&one);
        assert_eq!(
            other.state().doc.line(None),
            look,
            "the trail is still shown, as it was"
        );
        assert_eq!(other.choices()["lines.width"], json!(2.0));
        // As the release before the trails has stored it.
        let old = json!({ "lines.part": "next", "lines.next_s": 7.5, "lines.width": 4.0, "lines.width_in": "screen",
            "lines.colour": { "by": "speed", "stops": [{ "at": 0.0, "colour": "#102030" }, { "at": 1.0, "colour": "#ffffff" }] } });
        let old: Choices = serde_json::from_value(old).expect("choices");
        let mut s = session();
        s.set_choices(&all_new(&old));
        let look = s.state().doc.line(None);
        assert_eq!(
            (look.part, look.next_s, look.width.value()),
            (LinePart::Next, 7.5, 4.0)
        );
        assert!(look.gradient().is_some_and(|g| g.stops.len() == 2));
    }

    /// The next training is shown as the person has chosen it for the last one. What a program chooses is only for that one, nor is a part of the training for the next.
    #[test]
    fn trainings_are_shown_as_the_last_one() {
        let mut s = session();
        let set = |s: &mut Session, who: Caller, params: Json| {
            let n = s.state().crowds().last().expect("a training").number;
            let mut all = json!({ "crowd": n });
            all.as_object_mut()
                .expect("fields")
                .extend(params.as_object().expect("fields").clone());
            s.call(who, "crowds.set", all).expect("sets");
        };
        let last = |s: &Session| {
            let c = s.state().crowds().last().expect("a training");
            (c.look().by, c.look().lines, c.most(), c.part())
        };
        open_training(&mut s);
        let usual = last(&s);
        let program = Caller::Connection(1);
        set(
            &mut s,
            program,
            json!({ "colour": "time", "lines": true, "most": 3 }),
        );
        open_training(&mut s);
        assert_eq!(last(&s), usual);
        assert_eq!(s.choices(), Choices::new());
        set(
            &mut s,
            Person,
            json!({ "colour": "training", "lines": true, "most": 10, "part": [0, 0.5] }),
        );
        open_training(&mut s);
        assert_eq!(last(&s), (crate::CrowdBy::Training, true, 10, [0.0, 1.0]));
        assert_eq!(s.choices()["crowds.most"], json!(10));
        // All of a small one is no wish for few of a large one.
        set(&mut s, Person, json!({ "most": 30 }));
        assert!(!s.choices().contains_key("crowds.most"));
        open_training(&mut s);
        assert_eq!(last(&s).2, USUAL_TRIES);
    }

    /// The look of one ghost is not for all.
    #[test]
    fn a_single_ghosts_line_is_no_choice() {
        let mut s = session();
        let one = json!({ "ghosts": ["gold"], "shown": true, "width": 9.0 });
        call(&mut s, "lines.set", one);
        assert_eq!(s.choices(), Choices::new());
        assert!(
            s.state()
                .line(GhostKey::Medal(tmds_core::ghosts::Medal::Gold))
                .shown
                == Some(true)
        );
    }
}
