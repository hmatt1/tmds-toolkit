//! What somebody has chosen in the views, and finds as it was the next time (`docs/studio/library.md` 7.6). What belongs to the session is in
//! `tmds_session::choices`; both are stored in one record.
//!
//! Every view goes through its choices in one function ([`crate::viewers::SourceView::choices`]), **one line for each**: the same line tells
//! what is chosen and takes what was chosen another time. A new choice needs that line, a row in the table of `library.md`, and nothing else;
//! `stays_tests.rs` fails when a checkbox, a slider or a list of choices is added and nobody has decided whether it stays.

use serde_json::Value as Json;
use tmds_core::pieces::Environment;
use tmds_core::strings::Language;
use tmds_session::choices::{Changes, Choices};

use crate::viewers::Panels;

pub const LANGUAGES: [(&str, Language); 6] = [
    ("us", Language::Us),
    ("gb", Language::Gb),
    ("fr", Language::Fr),
    ("de", Language::De),
    ("es", Language::Es),
    ("it", Language::It),
];
pub const ENVIRONMENTS: [(&str, Environment); 3] = [
    ("stadium", Environment::Stadium),
    ("desert", Environment::Desert),
    ("rally", Environment::Rally),
];

/// Goes through the choices of a view, once.
#[derive(Default)]
pub struct Stays<'a> {
    /// These were chosen another time. Without them it is told what is chosen now.
    new: Option<&'a Changes>,
    /// What is not as usual.
    pub told: Choices,
    /// All that there are.
    pub names: Vec<String>,
    /// Those of which nothing can be said just now: what was known of them stays.
    pub unknown: Vec<String>,
}

impl<'a> Stays<'a> {
    pub fn take(new: &'a Changes) -> Self {
        Self {
            new: Some(new),
            ..Self::default()
        }
    }

    /// Whether this was chosen another time, or is to be as usual again.
    pub fn takes(&self, name: &str) -> bool {
        self.new.is_some_and(|n| n.contains_key(name))
    }

    pub fn takes_any(&self) -> bool {
        self.new.is_some_and(|n| !n.is_empty())
    }

    /// Whether it is told what is chosen, and nothing taken.
    pub fn is_told(&self) -> bool {
        self.new.is_none()
    }

    /// `to`: `None` as usual. `from`: `None` for what cannot be, which is as usual, too.
    fn each<T: PartialEq>(
        &mut self,
        name: &str,
        now: &mut T,
        usual: T,
        to: impl Fn(&T) -> Option<Json>,
        from: impl Fn(&Json) -> Option<T>,
    ) {
        self.names.push(name.to_owned());
        match self.new {
            None if *now != usual => {
                if let Some(v) = to(now) {
                    self.told.insert(name.to_owned(), v);
                }
            }
            None => {}
            Some(new) => {
                if let Some(v) = new.get(name) {
                    *now = v.as_ref().and_then(from).unwrap_or(usual);
                }
            }
        }
    }

    pub fn flag(&mut self, name: &str, now: &mut bool, usual: bool) {
        self.each(name, now, usual, |v| Some((*v).into()), Json::as_bool);
    }

    /// One of these, by its word.
    pub fn one_of<T: PartialEq + Clone>(
        &mut self,
        name: &str,
        now: &mut T,
        usual: T,
        all: &[(&str, T)],
    ) {
        let word = |v: &T| all.iter().find(|(_, x)| x == v).map(|(w, _)| (*w).into());
        let find = |v: &Json| {
            let word = v.as_str()?;
            all.iter().find(|(w, _)| *w == word).map(|(_, x)| x.clone())
        };
        self.each(name, now, usual, word, find);
    }

    /// In thousandths, so that a number that comes back is the same.
    pub fn number(&mut self, name: &str, now: &mut f32, usual: f32, limits: (f32, f32)) {
        let round = |v: f32| (f64::from(v) * 1000.0).round();
        let mut n = round(*now) as i64;
        let from = |v: &Json| {
            let v = v.as_f64()? as f32;
            let fits = (limits.0..=limits.1).contains(&v);
            fits.then(|| round(v) as i64)
        };
        let to = |n: &i64| Some((*n as f64 / 1000.0).into());
        self.each(name, &mut n, round(usual) as i64, to, from);
        if self.takes(name) {
            *now = (n as f64 / 1000.0) as f32;
        }
    }

    /// A word that is checked by whoever knows what it can be.
    pub fn word(&mut self, name: &str, now: &mut String, usual: &str, fits: impl Fn(&str) -> bool) {
        let from = |v: &Json| v.as_str().filter(|w| fits(w)).map(str::to_owned);
        let to = |w: &String| Some(w.as_str().into());
        self.each(name, now, usual.to_owned(), to, from);
    }

    /// Nothing can be said of it now.
    pub fn cannot_say(&mut self, name: &str) {
        self.names.push(name.to_owned());
        self.unknown.push(name.to_owned());
    }

    /// The side panels, as they are where both fit beside the picture. In a narrow window one is opened for a moment, and that is no choice.
    /// `names`: of the list and of the details, where there are both.
    pub fn panels(&mut self, names: [Option<&str>; 2], open: &mut Option<Panels>, width: &mut f32) {
        // Given, but not drawn yet: they are still known.
        let is_known = Panels::toggles_beside(*width) || *width == Panels::LEFT_SO;
        if self.new.is_none() && (!is_known || open.is_none()) {
            names.into_iter().flatten().for_each(|n| self.cannot_say(n));
            return;
        }
        if self.new.is_some() {
            if !names.iter().flatten().any(|n| self.takes(n)) {
                return;
            }
            if !is_known {
                // What is open in a narrow window says nothing of a wide one.
                *open = None;
            }
            // Whether they fit is seen when they are drawn.
            *width = Panels::LEFT_SO;
        }
        let p = open.get_or_insert(Panels {
            list: true,
            info: true,
        });
        if let Some(name) = names[0] {
            self.flag(name, &mut p.list, true);
        }
        if let Some(name) = names[1] {
            self.flag(name, &mut p.info, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Clone, Debug, PartialEq)]
    struct View {
        on: bool,
        language: Language,
        turn: f32,
        word: String,
    }

    fn view() -> View {
        View {
            on: true,
            language: Language::Us,
            turn: 0.5,
            word: "first".into(),
        }
    }

    fn choices(v: &mut View, s: &mut Stays<'_>) {
        s.flag("a.on", &mut v.on, true);
        s.one_of("a.language", &mut v.language, Language::Us, &LANGUAGES);
        s.number("a.turn", &mut v.turn, 0.5, (0.0, 2.0));
        s.word("a.word", &mut v.word, "first", |w| w.len() < 9);
    }

    fn told(v: &mut View) -> Choices {
        let mut s = Stays::default();
        choices(v, &mut s);
        s.told
    }

    #[test]
    fn a_line_tells_and_takes() {
        let mut v = view();
        assert_eq!(told(&mut v), Choices::new());
        let mut other = View {
            on: false,
            language: Language::De,
            turn: 1.0 / 3.0,
            word: "second".into(),
        };
        let all = told(&mut other);
        assert_eq!(
            json!(all),
            json!({ "a.on": false, "a.language": "de", "a.turn": 0.333, "a.word": "second" })
        );
        let new: Changes = all
            .iter()
            .map(|(k, x)| (k.clone(), Some(x.clone())))
            .collect();
        choices(&mut v, &mut Stays::take(&new));
        assert_eq!(told(&mut v), all);
        // One by one, and back again.
        choices(&mut v, &mut Stays::take(&[("a.on".into(), None)].into()));
        assert!(v.on && v.language == Language::De);
        // What cannot be is as usual.
        for bad in [
            json!(7),
            json!("klingon, a long word"),
            json!(null),
            json!([]),
        ] {
            let mut v = other.clone();
            let new: Changes = all.keys().map(|k| (k.clone(), Some(bad.clone()))).collect();
            choices(&mut v, &mut Stays::take(&new));
            assert_eq!(v, view(), "{bad}");
        }
    }

    /// What a phone or a small window makes of the panels is nobody's choice.
    #[test]
    fn panels_are_told_where_both_fit() {
        let names = [Some("a.list"), Some("a.details")];
        let shut = Panels {
            list: false,
            info: true,
        };
        let told = |open: Option<Panels>, width| {
            let (mut open, mut s) = (open, Stays::default());
            s.panels(names, &mut open, &mut { width });
            (s.told.into_keys().collect::<Vec<_>>(), s.unknown.len())
        };
        assert_eq!(told(Some(shut), 1280.0), (vec!["a.list".to_owned()], 0));
        assert_eq!(told(Some(shut), 400.0), (vec![], 2));
        assert_eq!(told(None, 0.0), (vec![], 2));
        let new: Changes = [("a.list".to_owned(), Some(false.into()))].into();
        let mut open = None;
        Stays::take(&new).panels(names, &mut open, &mut 0.0);
        assert_eq!(open, Some(shut));
        // Known before they are drawn, or "Usual settings" would not know of them.
        let mut s = Stays::default();
        s.panels(names, &mut open, &mut { Panels::LEFT_SO });
        assert_eq!(s.told.into_keys().collect::<Vec<_>>(), ["a.list"]);
        // What is open on a phone just now is not taken for the other one's choice.
        let mut open = Some(Panels {
            list: true,
            info: false,
        });
        Stays::take(&new).panels(names, &mut open, &mut 400.0);
        assert_eq!(open, Some(shut));
    }
}
