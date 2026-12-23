//! What somebody has chosen for themselves, whatever game is open: the driving keys, how the picture moves, the sound, and how the lines of all
//! ghosts look. For a host that remembers it (`docs/studio/library.md`).
//!
//! Each choice has a name of its own ([`names`]), such as `sound.volume`, and only what is not as usual is told. So a host can store them one by
//! one, and need not touch what it does not know. They come back from outside: whatever a command would not take is as if nobody had chosen.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value as Json, json};
use tmds_core::ghosts::Medal;

use crate::commands::{CameraSet, Command, EffectsSet, LinesSet, PlaybackSet, SoundSet};
use crate::document::{Document, Part, Value};
use crate::history::Caller;
use crate::keys::{Does, Keys};
use crate::lines::{LineColour, LineField, LinePart, LineValue, WidthIn};
use crate::session::Session;
use crate::sounds::{Effect, Loudness, Preset};

/// Choices by their names.
pub type Choices = BTreeMap<String, Json>;
/// What has become of them. `None`: as usual again.
pub type Changes = BTreeMap<String, Option<Json>>;

/// Where the names begin that are the session's. Everything else in a host's record is somebody else's.
pub const GROUPS: [&str; 9] = [
    "keys",
    "smooth",
    "countdown",
    "speed",
    "sound",
    "effects",
    "lines",
    "camera",
    "medals",
];

/// The parts of a line's look. Those of one row only make sense together.
const LINES: [&[&str]; 7] = [
    &["shown"],
    &["width", "width_in"],
    &["opacity"],
    &["through"],
    &["part", "next_s"],
    &["colour"],
    &["legend"],
];

/// How the camera behind the car is turned, as `camera.set` has it.
const CAMERA: [&str; 3] = ["yaw_deg", "pitch_deg", "distance"];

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
        Effect::BoostView => "boost_view",
    }
}

/// Everything that can be chosen, by its name.
pub fn names() -> Vec<String> {
    let own = ["smooth", "countdown", "speed", "sound.on", "sound.volume"];
    let mut all: Vec<String> = own.map(str::to_owned).into();
    all.extend(CAMERA.map(|f| format!("camera.{f}")));
    all.extend(Medal::ALL.map(|m| format!("medals.{}", m.name())));
    all.extend(Does::ALL.map(|d| format!("keys.{}", word(d))));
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
        if self.lines_shown() {
            put("shown", true.into());
        }
        if !self.legend_shown() {
            put("legend", false.into());
        }
        if look.width != WidthIn::Screen.usual() {
            put("width", look.width.value().into());
            put("width_in", json!(look.width.of));
        }
        if let Some(Value::Number(n)) = self.get(Part::Line(None, LineField::Opacity))
            && *n != 100
        {
            put("opacity", (f64::from(*n) / 100.0).into());
        }
        if let Some(t) = look.through {
            put("through", json!(t));
        }
        if let Some(Value::Line(LineValue::Part(..))) = self.get(Part::Line(None, LineField::Part))
        {
            let usual = Self::default().line(None);
            if look.part != LinePart::Whole || look.next_s != usual.next_s {
                put("part", json!(look.part));
                put("next_s", look.next_s.into());
            }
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
        for m in Medal::ALL {
            let shown = s.doc.medal_shown(m);
            if shown != Document::default().medal_shown(m) {
                all.insert(format!("medals.{}", m.name()), shown.into());
            }
        }
        let (now, usual) = (s.stage.sound, Loudness::default());
        if now.on != usual.on {
            all.insert("sound.on".into(), now.on.into());
        }
        if now.volume != usual.volume {
            all.insert("sound.volume".into(), now.volume.into());
        }
        for e in Effect::ALL {
            let (now, usual) = (s.doc.effect(e), Preset::AsInTheGame.switch(e));
            let name = effect_name(e);
            if now.on != usual.on {
                all.insert(format!("effects.{name}.on"), now.on.into());
            }
            if now.whose != usual.whose {
                all.insert(format!("effects.{name}.whose"), json!(now.whose));
            }
        }
        s.doc.chosen_lines(&mut |name, value| {
            all.insert(format!("lines.{name}"), value);
        });
        all
    }

    /// These were chosen another time, or in another window. That is how things are, and no step of anybody. What nobody could choose here is as
    /// usual; names that are not known are left alone.
    pub fn set_choices(&mut self, new: &Changes) {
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
        self.set_medals(new);
        for field in ["on", "volume"] {
            self.choose_fields::<SoundSet>("sound", &[field], new);
        }
        for e in Effect::ALL {
            let (name, usual) = (effect_name(e), Preset::AsInTheGame.switch(e));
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
        for fields in LINES {
            self.choose_fields::<LinesSet>("lines", fields, new);
        }
    }

    /// Everything is as usual again.
    pub fn forget_choices(&mut self) {
        self.set_choices(&names().into_iter().map(|n| (n, None)).collect());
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
        fields: &[&str],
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
        let value = |f: &str| {
            let value = match new.get(&path(f)) {
                Some(v) => v.as_ref(),
                None => now.get(&path(f)),
            };
            (f.to_owned(), value.cloned().unwrap_or(Json::Null))
        };
        let reset = fields.iter().map(|f| ((*f).to_owned(), Json::Null));
        if !self.choose::<C>(fields.iter().map(|f| value(f)).collect()) {
            self.choose::<C>(reset.collect());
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
        for (medal, on) in [("gold", false), ("silver", true), ("bronze", true)] {
            call(s, "ghosts.set", json!({ "ghosts": medal, "shown": on }));
        }
        call(s, "sound.set", json!({ "on": true, "volume": 0.31 }));
        for e in Effect::ALL {
            let usual = Preset::AsInTheGame.switch(e);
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
            "stops": [{ "at": 0.0, "colour": "#102030" }, { "at": 0.333, "colour": "#ffffff" }, { "at": 1.0, "colour": "#000000" }],
        });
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
            "lines.next_s",
            "lines.colour",
        ] {
            let mut s = session();
            s.set_choices(&all_new(&before));
            s.set_choices(&one(bad, Some(json!(-7))));
            let mut left = s.choices();
            assert!(!left.contains_key(bad), "{bad}");
            let mut wanted = before.clone();
            for of in [&mut left, &mut wanted] {
                of.retain(|n, _| n != bad && n != "lines.width_in" && n != "lines.part");
            }
            assert_eq!(left, wanted, "{bad}");
        }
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
