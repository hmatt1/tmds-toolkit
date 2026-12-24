//! Reads the formulas that people see (`tmds_sim::record`, `Equation::formula`) and works them out in plain numbers. It knows nothing of how the rules are
//! calculated, only what the words of the notation mean, so a formula that says something else than the game reckons is found.
//!
//! The game's numbers are cut to 4096ths after every operation. So with each value goes how far the game's may be from it at most, and a formula is right
//! if the game's result is within that.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};

use tmds_sim::record::{Equation, Input, Rule, Value};

/// A 4096th.
const ULP: f64 = 1.0 / 4096.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    /// The value, and how far off the game's may be.
    Number(f64, f64),
    Vector([f64; 3], f64),
    Flag(bool),
}

use Shown::{Flag, Number, Vector};

/// Why a text cannot be worked out.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// It is not in the notation: a mistake.
    Unreadable(String),
    /// It divides by nothing or by next to nothing, or its answer hangs on the rounding.
    Undefined,
}

type Answer<T> = Result<T, Problem>;

fn unreadable<T>(why: impl Into<String>) -> Answer<T> {
    Err(Problem::Unreadable(why.into()))
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    Literal(f64, f64),
    Name(String),
    Sign(char),
}

fn tokens(text: &str, is_rounded: bool) -> Answer<Vec<Token>> {
    let mut out = Vec::new();
    let all: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < all.len() {
        let c = all[i];
        let end = |i: usize, f: &dyn Fn(char) -> bool| {
            (i..all.len()).find(|k| !f(all[*k])).unwrap_or(all.len())
        };
        if c.is_whitespace() {
            i += 1;
        } else if c == '{' {
            let to = end(i, &|c| c != '}');
            out.push(Token::Name(all[i + 1..to].iter().collect()));
            i = to + 1;
        } else if c.is_ascii_digit() {
            let to = end(i, &|c| c.is_ascii_digit() || c == '.');
            let text: String = all[i..to].iter().collect();
            let v: f64 = text
                .parse()
                .map_err(|_| Problem::Unreadable(text.clone()))?;
            // A constant of a formula stands for a whole number of 4096ths, and some are one. A rounded number has as many decimals as `short` of the session gives it.
            let off = match (is_rounded, v) {
                (false, v) if (v / ULP).fract() == 0.0 => 0.0,
                (false, _) => 2.0 * ULP,
                (true, v) if v >= 100.0 => 0.051,
                (true, v) if v >= 1.0 => 0.0051,
                (true, _) => 0.000_051,
            };
            out.push(Token::Literal(v, off));
            i = to;
        } else if c.is_alphabetic() {
            let to = end(i, &|c| c.is_alphabetic() || c == '\'');
            out.push(Token::Word(all[i..to].iter().collect()));
            i = to;
        } else {
            out.push(Token::Sign(c));
            i += 1;
        }
    }
    Ok(out)
}

/// The inputs under one name: added if they are numbers or vectors.
fn input(inputs: &[Input], name: &str) -> Answer<Shown> {
    let real = |n: i32| f64::from(n) / 4096.0;
    let mut sum = None;
    for i in inputs.iter().filter(|i| i.name == name) {
        let v = match i.value {
            Value::Number(n) => Number(real(n), 0.0),
            Value::Count(n) => Number(n.into(), 0.0),
            Value::Vector(v) => Vector(v.map(real), 0.0),
            Value::Flag(f) => Flag(f),
        };
        sum = Some(match (sum, v) {
            (None, v) => v,
            (Some(a), v) => add(a, v, 1.0)?,
        });
    }
    sum.map_or_else(|| unreadable(format!("no {name} among the inputs")), Ok)
}

fn add(a: Shown, b: Shown, sign: f64) -> Answer<Shown> {
    match (a, b) {
        (Number(a, ea), Number(b, eb)) => Ok(Number(a + sign * b, ea + eb)),
        (Vector(a, ea), Vector(b, eb)) => {
            Ok(Vector([0, 1, 2].map(|k| a[k] + sign * b[k]), ea + eb))
        }
        (a, b) => unreadable(format!("{a:?} plus {b:?}")),
    }
}

fn size(v: [f64; 3]) -> f64 {
    v.iter().map(|c| c * c).sum::<f64>().sqrt()
}

fn most(v: [f64; 3]) -> f64 {
    v.iter().fold(0.0, |m, c| m.max(c.abs()))
}

fn mul(a: Shown, b: Shown) -> Answer<Shown> {
    let off = |a: f64, ea: f64, b: f64, eb: f64| a.abs() * eb + b.abs() * ea + ea * eb + ULP;
    match (a, b) {
        (Number(a, ea), Number(b, eb)) => Ok(Number(a * b, off(a, ea, b, eb))),
        (Vector(v, e), Number(n, en)) | (Number(n, en), Vector(v, e)) => {
            Ok(Vector(v.map(|c| c * n), off(most(v), e, n, en)))
        }
        (a, b) => unreadable(format!("{a:?} times {b:?}")),
    }
}

fn div(a: Shown, b: Shown) -> Answer<Shown> {
    let Number(b, eb) = b else {
        return unreadable(format!("divided by {b:?}"));
    };
    let left = b.abs() - eb;
    if left < 4.0 * ULP {
        return Err(Problem::Undefined);
    }
    match a {
        Number(a, ea) => Ok(Number(a / b, (ea + (a / b).abs() * eb) / left + ULP)),
        Vector(v, e) => {
            let q = v.map(|c| c / b);
            Ok(Vector(q, (e + most(q) * eb) / left + ULP))
        }
        a => unreadable(format!("{a:?} divided")),
    }
}

fn dot(a: Shown, b: Shown) -> Answer<Shown> {
    match (a, b) {
        (Vector(a, ea), Vector(b, eb)) => {
            let sum = (0..3).map(|k| a[k] * b[k]).sum();
            let off = 1.8 * (size(a) * eb + size(b) * ea) + 3.0 * ea * eb + ULP;
            Ok(Number(sum, off))
        }
        (a, b) => unreadable(format!("{a:?} dot {b:?}")),
    }
}

fn cross(a: Shown, b: Shown) -> Answer<Shown> {
    match (a, b) {
        (Vector(a, ea), Vector(b, eb)) => {
            let part = |i: usize, j: usize| a[i] * b[j] - a[j] * b[i];
            let off = 2.0 * (most(a) * eb + most(b) * ea + ea * eb) + ULP;
            Ok(Vector([part(1, 2), part(2, 0), part(0, 1)], off))
        }
        (a, b) => unreadable(format!("{a:?} crossed with {b:?}")),
    }
}

struct Reader<'a> {
    tokens: Vec<Token>,
    at: usize,
    inputs: &'a [Input],
    letters: Vec<(String, Shown)>,
    /// Two numbers were compared that rounding may have put in the other order.
    is_in_doubt: bool,
}

impl Reader<'_> {
    /// Takes these words, if they come next.
    fn words(&mut self, words: &str) -> bool {
        let n = words.split(' ').count();
        let next = self.tokens.get(self.at..self.at + n);
        let same = |(t, w): (&Token, &str)| matches!(t, Token::Word(x) if x == w);
        let found = next.is_some_and(|t| t.iter().zip(words.split(' ')).all(same));
        self.at += if found { n } else { 0 };
        found
    }

    fn sign(&mut self, c: char) -> bool {
        let found = self.tokens.get(self.at) == Some(&Token::Sign(c));
        self.at += usize::from(found);
        found
    }

    fn rest(&self) -> String {
        format!("{:?}", &self.tokens[self.at.min(self.tokens.len())..])
    }

    fn need(&mut self, found: bool, what: &str) -> Answer<()> {
        if found {
            Ok(())
        } else {
            unreadable(format!("{what} is missing before {}", self.rest()))
        }
    }

    fn vector(&self, name: &str) -> Answer<[f64; 3]> {
        match input(self.inputs, name)? {
            Vector(v, _) => Ok(v),
            v => unreadable(format!("{name} is {v:?}")),
        }
    }

    // ---- values ----

    /// A sum, and what it is kept within.
    fn value(&mut self) -> Answer<Shown> {
        let mut v = self.sum()?;
        loop {
            let before = self.at;
            if !self.sign(',') {
                return Ok(v);
            }
            if self.words("at least") {
                let low = self.sum()?;
                v = within(v, Some(low), None)?;
            } else if self.words("at most") {
                let high = self.sum()?;
                v = within(v, None, Some(high))?;
            } else if self.words("between") {
                let low = self.sum()?;
                let found = self.words("and");
                self.need(found, "and")?;
                let high = self.sum()?;
                v = within(v, Some(low), Some(high))?;
            } else if self.words("x and z between") {
                let low = self.sum()?;
                let found = self.words("and");
                self.need(found, "and")?;
                let high = self.sum()?;
                let (Vector(c, e), Number(low, _), Number(high, _)) = (&v, low, high) else {
                    return unreadable("only a place has x and z");
                };
                v = Vector(
                    [c[0].clamp(low, high), c[1], c[2].clamp(low, high)],
                    e + 2.0 * ULP,
                );
            } else {
                // The next number of a vector.
                self.at = before;
                return Ok(v);
            }
        }
    }

    fn sum(&mut self) -> Answer<Shown> {
        let mut v = self.product()?;
        loop {
            if self.sign('+') {
                v = add(v, self.product()?, 1.0)?;
            } else if self.sign('−') {
                v = add(v, self.product()?, -1.0)?;
            } else {
                return Ok(v);
            }
        }
    }

    fn product(&mut self) -> Answer<Shown> {
        let mut v = self.factor()?;
        loop {
            if self.sign('×') {
                v = mul(v, self.factor()?)?;
            } else if self.sign('/') {
                v = div(v, self.factor()?)?;
            } else if self.sign('·') {
                v = dot(v, self.factor()?)?;
            } else if self.words("crossed with") {
                v = cross(v, self.factor()?)?;
            } else {
                return Ok(v);
            }
        }
    }

    fn factor(&mut self) -> Answer<Shown> {
        if self.sign('−') {
            return Ok(match self.factor()? {
                Number(n, e) => Number(-n, e),
                Vector(v, e) => Vector(v.map(|c| -c), e),
                Flag(_) => return unreadable("minus yes"),
            });
        }
        if self.words("how far") {
            let v = self.factor()?;
            let found = self.words("is from");
            self.need(found, "is from")?;
            let low = self.factor()?;
            let found = self.words("to");
            self.need(found, "to")?;
            let high = self.factor()?;
            let range = add(high, low.clone(), -1.0)?;
            if !matches!(range, Number(r, _) if r > 8.0 * ULP) {
                return Err(Problem::Undefined);
            }
            let part = div(add(v, low, -1.0)?, range)?;
            return within(part, Some(Number(0.0, 0.0)), Some(Number(1.0, 0.0)));
        }
        for (words, of) in [
            ("the direction of", 0),
            ("the height part of", 1),
            ("the level part of", 2),
            ("the height of", 3),
        ] {
            if !self.words(words) {
                continue;
            }
            let Vector(v, e) = self.factor()? else {
                return unreadable(format!("{words} something that is no vector"));
            };
            return match of {
                0 => {
                    let long = size(v);
                    // The game has the length in whole 4096ths, which counts for a short one.
                    let length = ULP / long;
                    if long < 1.0e-9 && e == 0.0 {
                        // The game's own answer for no direction at all.
                        return Ok(Vector([0.0, 0.0, 1.0], ULP));
                    }
                    if long < 8.0 * ULP {
                        return Err(Problem::Undefined);
                    }
                    Ok(Vector(
                        v.map(|c| c / long),
                        3.5 * e / long + length + 2.0 * ULP,
                    ))
                }
                1 => Ok(Vector([0.0, v[1], 0.0], e)),
                2 => Ok(Vector([v[0], 0.0, v[2]], e)),
                _ => Ok(Number(v[1], e)),
            };
        }
        self.with_what_follows()
    }

    /// Something, and the words behind it.
    fn with_what_follows(&mut self) -> Answer<Shown> {
        let mut v = self.atom()?;
        loop {
            if self.sign('²') {
                v = mul(v.clone(), v)?;
            } else if self.words("in the car's directions") {
                v = self.laid_out(v, ["left", "up", "forward"])?;
            } else if self.words("in the car's old directions") {
                v = self.laid_out(v, ["old_left", "old_up", "old_forward"])?;
            } else if self.words("as seen from the car") {
                v = self.seen_from_the_car(v)?;
            } else if self.words("stretched by") {
                let (Vector(a, ea), Vector(b, eb)) = (v, self.atom()?) else {
                    return unreadable("only vectors are stretched by vectors");
                };
                let off = most(a) * eb + most(b) * ea + ea * eb + ULP;
                v = Vector([0, 1, 2].map(|k| a[k] * b[k]), off);
            } else if self.words("turned by") {
                let angle = self.factor()?;
                let found = self.words("about");
                self.need(found, "about")?;
                let axis = self.atom()?;
                v = turned(v, angle, axis)?;
            } else {
                return Ok(v);
            }
        }
    }

    fn laid_out(&self, v: Shown, names: [&str; 3]) -> Answer<Shown> {
        let Vector(v, e) = v else {
            return unreadable("only a vector has directions");
        };
        let axes = [
            self.vector(names[0])?,
            self.vector(names[1])?,
            self.vector(names[2])?,
        ];
        let part = |k: usize| (0..3).map(|i| v[i] * axes[i][k]).sum::<f64>();
        let long = axes.iter().map(|a| most(*a)).sum::<f64>();
        Ok(Vector([part(0), part(1), part(2)], long * e + 2.0 * ULP))
    }

    fn seen_from_the_car(&self, v: Shown) -> Answer<Shown> {
        let Vector(v, e) = v else {
            return unreadable("only a vector is seen from the car");
        };
        let [l, u, f] = [
            self.vector("left")?,
            self.vector("up")?,
            self.vector("forward")?,
        ];
        let x = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let by = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f64>();
        let volume = by(l, x(u, f));
        if volume.abs() < 0.3 {
            return Err(Problem::Undefined);
        }
        let seen = [by(v, x(u, f)), by(v, x(f, l)), by(v, x(l, u))].map(|c| c / volume);
        // The game's own inverse is cut at several places.
        Ok(Vector(
            seen,
            6.0 * e + (4.0 + 12.0 * most(v)) * ULP / volume.abs(),
        ))
    }

    fn atom(&mut self) -> Answer<Shown> {
        let Some(token) = self.tokens.get(self.at).cloned() else {
            return unreadable("it ends too early");
        };
        self.at += 1;
        match token {
            Token::Literal(v, off) => Ok(Number(v, off)),
            Token::Name(name) => input(self.inputs, &name),
            Token::Word(w) if w == "yes" || w == "no" => Ok(Flag(w == "yes")),
            Token::Word(w) => {
                let known = self.letters.iter().find(|(l, _)| *l == w);
                known.map_or_else(
                    || unreadable(format!("what is {w}?")),
                    |(_, v)| Ok(v.clone()),
                )
            }
            Token::Sign('|') => {
                let v = self.sum()?;
                let found = self.sign('|');
                self.need(found, "|")?;
                match v {
                    Number(n, e) => Ok(Number(n.abs(), e)),
                    Vector(v, e) => Ok(Number(size(v), 1.8 * e + ULP)),
                    Flag(_) => unreadable("the size of yes"),
                }
            }
            Token::Sign('(') => {
                let first = self.value()?;
                if self.sign(')') {
                    return Ok(first);
                }
                let mut all = vec![first];
                while self.sign(',') {
                    all.push(self.value()?);
                }
                let found = self.sign(')');
                self.need(found, ")")?;
                match all[..] {
                    [Number(x, a), Number(y, b), Number(z, c)] => {
                        Ok(Vector([x, y, z], a.max(b).max(c)))
                    }
                    _ => unreadable("a vector has three numbers"),
                }
            }
            Token::Sign(c) => unreadable(format!("{c} at a wrong place, before {}", self.rest())),
        }
    }

    // ---- yes or no ----

    fn answer(&mut self) -> Answer<bool> {
        let mut is = self.both()?;
        while self.words("or") {
            is |= self.both()?;
        }
        Ok(is)
    }

    fn both(&mut self) -> Answer<bool> {
        let mut is = self.comparison()?;
        while self.words("and") {
            is &= self.comparison()?;
        }
        Ok(is)
    }

    fn comparison(&mut self) -> Answer<bool> {
        if self.words("one of") {
            let Some(Token::Name(name)) = self.tokens.get(self.at).cloned() else {
                return unreadable("one of what?");
            };
            self.at += 1;
            let kinds = [
                ("is a boost", Value::Count(7)),
                ("is a speed trap", Value::Count(8)),
                ("is a loop", Value::Count(9)),
                ("is a half loop", Value::Count(10)),
                ("is yes", Value::Flag(true)),
            ];
            let kind = kinds.into_iter().find(|(words, _)| self.words(words));
            let Some((_, wanted)) = kind else {
                return unreadable("one of them is what?");
            };
            let mut all = self.inputs.iter().filter(|i| i.name == name);
            return Ok(all.any(|i| i.value == wanted));
        }
        let a = self.sum()?;
        let kinds = ["is not above", "is not below", "is above", "is below", "is"];
        let Some(kind) = kinds.into_iter().position(|words| self.words(words)) else {
            return match a {
                Flag(f) => Ok(f),
                a => unreadable(format!("{a:?} is no answer")),
            };
        };
        let (a, b) = (a, self.sum()?);
        let (Number(a, ea), Number(b, eb)) = (a, b) else {
            return unreadable("only numbers are compared");
        };
        self.is_in_doubt |= ea + eb > 0.0 && (a - b).abs() <= ea + eb + 2.0 * ULP;
        Ok(match kind {
            0 => a <= b,
            1 => a >= b,
            2 => a > b,
            3 => a < b,
            _ => (a - b).abs() <= ea + eb,
        })
    }

    fn is_done(&self) -> Answer<()> {
        if self.at >= self.tokens.len() {
            Ok(())
        } else {
            unreadable(format!("left over: {}", self.rest()))
        }
    }
}

fn within(v: Shown, low: Option<Shown>, high: Option<Shown>) -> Answer<Shown> {
    let Number(mut v, mut e) = v else {
        return unreadable("only a number is kept within something");
    };
    for (limit, sign) in [(low, 1.0), (high, -1.0)] {
        match limit {
            None => {}
            Some(Number(l, el)) => {
                if (l - v) * sign > 0.0 {
                    // Close to the limit either may be the one.
                    e = el.max(e - (l - v).abs());
                    v = l;
                } else {
                    e = e.max(el - (l - v).abs());
                }
            }
            Some(_) => return unreadable("a limit is a number"),
        }
    }
    Ok(Number(v, e + ULP))
}

/// Turned as a screw is, about an axis through the origin.
fn turned(v: Shown, angle: Shown, axis: Shown) -> Answer<Shown> {
    let (Vector(v, e), Number(angle, ea), Vector(axis, _)) = (v, angle, axis) else {
        return unreadable("a vector is turned by an angle about a vector");
    };
    let long = size(axis);
    // No axis: the game takes the direction forward, and turns by nothing.
    let n = if long < 1.0e-9 {
        [0.0, 0.0, 1.0]
    } else {
        axis.map(|c| c / long)
    };
    let (sin, cos) = angle.sin_cos();
    let along: f64 = (0..3).map(|k| n[k] * v[k]).sum();
    let side = [
        n[1] * v[2] - n[2] * v[1],
        n[2] * v[0] - n[0] * v[2],
        n[0] * v[1] - n[1] * v[0],
    ];
    let turned = [0, 1, 2].map(|k| v[k] * cos + side[k] * sin + n[k] * along * (1.0 - cos));
    // The game's sine table has 4096 places for a whole turn. The axis is worse known the shorter the spin is.
    let place = std::f64::consts::TAU / 4096.0;
    let axis = if long < 1.0e-9 {
        0.0
    } else {
        (2.0 * ULP / long.min(1.0)).min(2.0)
    };
    let off = e + size(v) * (place + ea + axis * angle.abs()) + 6.0 * ULP;
    Ok(Vector(turned, off))
}

fn read(text: &str, inputs: &[Input], is_flag: bool, is_rounded: bool) -> Answer<Shown> {
    let mut letters = Vec::new();
    let parts: Vec<&str> = text.split(';').collect();
    let (last, before) = parts.split_last().expect("there is always one");
    let reader = |text: &str, letters: &Vec<(String, Shown)>| {
        Ok(Reader {
            tokens: tokens(text, is_rounded)?,
            at: 0,
            inputs,
            letters: letters.clone(),
            is_in_doubt: false,
        })
    };
    for part in before {
        let Some((letter, text)) = part.split_once('=') else {
            return unreadable(format!("no letter in {part}"));
        };
        let mut r = reader(text, &letters)?;
        let v = r.value()?;
        r.is_done()?;
        letters.push((letter.trim().to_owned(), v));
    }
    let mut r = reader(last, &letters)?;
    let v = if is_flag {
        let is = r.answer()?;
        if r.is_in_doubt {
            return Err(Problem::Undefined);
        }
        Flag(is)
    } else {
        r.value()?
    };
    r.is_done()?;
    Ok(v)
}

/// The most common one of several surfaces, as the words say it: of equally many the lowest number, which the rule's sentence says.
fn most_common(inputs: &[Input], name: &str) -> Shown {
    let all = || inputs.iter().filter(|i| i.name == name).map(|i| i.value);
    let count = |v: Value| all().filter(|w| *w == v).count();
    let mut best: Option<(usize, i32)> = None;
    for v in all() {
        let Value::Count(n) = v else { continue };
        let c = count(v);
        if best.is_none_or(|(most, least)| c > most || c == most && n < least) {
            best = Some((c, n));
        }
    }
    Number(best.map_or(-1.0, |(_, n)| n.into()), 0.0)
}

/// The formula of an equation, worked out.
pub fn formula(e: &Equation) -> Answer<Shown> {
    worked_out(e.formula(), e)
}

/// Any text, with the numbers of an equation.
pub fn worked_out(text: &str, e: &Equation) -> Answer<Shown> {
    if let Some(name) = text.strip_prefix("the most common of {") {
        return Ok(most_common(&e.inputs, name.trim_end_matches('}')));
    }
    read(text, &e.inputs, matches!(e.result, Value::Flag(_)), false)
}

/// What is shown with this step's rounded numbers, worked out. `text`: the session's `Text::numbers`. Only what gives a number or a vector.
pub fn with_rounded_numbers(text: &str, e: &Equation) -> Answer<Shown> {
    read(text, &e.inputs, false, true)
}

/// Whether the reasons of an equation hold: every part of the sentence that has a number in it.
pub fn reasons(e: &Equation) -> Answer<()> {
    let text = e.why();
    let text = text.strip_prefix("because ").unwrap_or(text);
    for part in text.split([',', ':']).filter(|p| p.contains('{')) {
        let part = part.trim().trim_start_matches("and ");
        let mut r = Reader {
            tokens: tokens(part, false)?,
            at: 0,
            inputs: &e.inputs,
            letters: Vec::new(),
            is_in_doubt: false,
        };
        let holds = r.answer()?;
        r.is_done()?;
        if !holds && !r.is_in_doubt {
            return unreadable(format!("this does not hold: {part}"));
        }
    }
    Ok(())
}

/// How far a shown value is from the game's, and how far it may be. `None` for yes and no that agree.
pub fn compare_with(shown: &Shown, game: Value) -> Result<Option<(f64, f64, f64)>, String> {
    let real = |n: i32| f64::from(n) / 4096.0;
    match (shown, game) {
        (Number(v, e), Value::Number(n)) => {
            Ok(Some(((v - real(n)).abs(), e + 2.0 * ULP, real(n).abs())))
        }
        (Number(v, e), Value::Count(n)) => {
            Ok(Some(((v - f64::from(n)).abs(), *e, f64::from(n).abs())))
        }
        (Vector(v, e), Value::Vector(w)) => {
            let w = w.map(real);
            let off = most([0, 1, 2].map(|k| v[k] - w[k]));
            Ok(Some((off, e + 2.0 * ULP, most(w))))
        }
        (Flag(a), Value::Flag(b)) if *a == b => Ok(None),
        (a, b) => Err(format!("{a:?} is not {b:?}")),
    }
}

/// The cases that say "nothing": their formula is 0, so a result of 0 each time is all there is to test. Every other case has to have had more.
pub const NOTHING: [(Rule, &str); 15] = [
    (Rule::StepsOnHalfLoop, "0"),
    (Rule::TrapPull, "0"),
    (Rule::Drive, "0"),
    (Rule::Gas, "0"),
    (Rule::Braking, "0"),
    (Rule::DirectionHoldTime, "0"),
    (Rule::Coasting, "0"),
    (Rule::Moving, "(0, 0, 0)"),
    (Rule::TurnAngle, "0"),
    (Rule::WallTurn, "(0, 0, 0)"),
    (Rule::NoseDrops, "(0, 0, 0)"),
    (Rule::Springs, "(0, 0, 0)"),
    (Rule::NextAccelerator, "0"),
    (Rule::NextBrake, "0"),
    (Rule::NextSteering, "0"),
];

/// What was found out about the formulas so far.
#[derive(Default)]
pub struct Proof {
    /// How often each case of each rule was at work, and how sharply it was tested at best: how far off it could have been, as a part of the result.
    pub cases: BTreeMap<(Rule, &'static str), (usize, f64)>,
    /// The inputs that changed a result when they alone were changed, in the calculation and in the formula.
    pub matters: BTreeSet<(Rule, &'static str)>,
    pub wrong: Vec<String>,
    /// The cases that were at work after such a change.
    pub reached: BTreeSet<(Rule, &'static str)>,
    changed: BTreeMap<(Rule, &'static str), usize>,
}

/// So often each input of each case is changed.
const CHANGES: usize = 400;

impl Proof {
    /// The formula and the reasons with the equation's own numbers.
    pub fn check(&mut self, e: &Equation) {
        let at = (e.rule, e.formula());
        match test(e, e.result) {
            Ok(sharp) => {
                let seen = self.cases.entry(at).or_insert((0, f64::INFINITY));
                seen.0 += 1;
                seen.1 = seen.1.min(sharp);
            }
            Err(None) => {}
            Err(Some(why)) => self.complain(&why, e),
        }
        if let Err(Problem::Unreadable(why)) = reasons(e) {
            self.complain(&format!("{:?}: {why}", e.why()), e);
        }
    }

    /// Changes one input after the other, and looks whether the formula goes along with the calculation.
    pub fn change_inputs(&mut self, e: &Equation) {
        for i in 0..e.inputs.len() {
            let name = e.inputs[i].name;
            let n = self.changed.entry((e.rule, name)).or_default();
            if *n >= CHANGES && self.matters.contains(&(e.rule, name)) {
                continue;
            }
            *n += 1;
            for value in others(name, e.inputs[i].value) {
                let mut other = e.clone();
                other.inputs[i].value = value;
                other.result = other.recompute();
                match test(&other, other.result) {
                    Ok(_) => {
                        self.reached.insert((e.rule, other.formula()));
                        if other.result != e.result {
                            self.matters.insert((e.rule, name));
                        }
                    }
                    Err(None) => {}
                    Err(Some(why)) => self.complain(&format!("{name} changed: {why}"), &other),
                }
            }
        }
    }

    fn complain(&mut self, why: &str, e: &Equation) {
        if self.wrong.len() < 10 {
            let text = e.formula();
            let inputs: Vec<_> = e.inputs.iter().map(|i| (i.name, i.value)).collect();
            self.wrong
                .push(format!("{:?}: {why}\n   {text}\n   {inputs:?}", e.rule));
        }
    }

    /// How often each case was at work, and how sharply it was tested.
    pub fn print(&self) {
        for ((r, f), (n, sharp)) in &self.cases {
            println!("{n:9} {sharp:8.5} {}: {f}", r.name());
        }
        println!("cases never at work: {:?}", self.never());
        println!("always 0: {:?}", self.always_zero());
        println!("inputs without effect: {:?}", self.idle());
    }

    pub fn join(&mut self, other: Self) {
        for (at, (n, sharp)) in other.cases {
            let seen = self.cases.entry(at).or_insert((0, f64::INFINITY));
            *seen = (seen.0 + n, seen.1.min(sharp));
        }
        self.matters.extend(other.matters);
        self.reached.extend(other.reached);
        self.wrong.extend(other.wrong);
    }

    /// The inputs whose change never changed anything.
    pub fn idle(&self) -> Vec<(Rule, &'static str)> {
        let all = Rule::ALL.iter();
        let all = all.flat_map(|&r| r.input_names().iter().map(move |n| (r, *n)));
        all.filter(|at| !self.matters.contains(at)).collect()
    }

    /// The cases whose formula could be wrong by more than this part of the result, and nobody would see it.
    pub fn blunt(&self, most: f64) -> Vec<(Rule, &'static str)> {
        let all = self.cases.iter();
        // Infinite: see [`Proof::always_zero`].
        let blunt = all.filter(|(_, (_, sharp))| sharp.is_finite() && *sharp > most);
        blunt.map(|(at, _)| *at).collect()
    }

    /// The cases whose result was 0 each time: their formula was not tested for anything else.
    pub fn always_zero(&self) -> Vec<(Rule, &'static str)> {
        let zero = self.cases.iter().filter(|c| c.1.1.is_infinite());
        zero.map(|(at, _)| *at).collect()
    }

    /// The cases that were never at work.
    pub fn never(&self) -> Vec<(Rule, &'static str)> {
        let all = Rule::ALL
            .iter()
            .flat_map(|&r| r.cases().map(move |f| (r, f)));
        all.filter(|at| !self.cases.contains_key(at)).collect()
    }
}

/// `Ok`: how sharp the test was. `Err(None)`: nothing can be said here.
fn test(e: &Equation, result: Value) -> Result<f64, Option<String>> {
    let shown = formula(e).map_err(|p| match p {
        Problem::Undefined => None,
        Problem::Unreadable(why) => Some(why),
    })?;
    match compare_with(&shown, result).map_err(Some)? {
        None => Ok(0.0),
        Some((off, may, size)) if off <= may => Ok(if size > 0.0 {
            may / size
        } else {
            f64::INFINITY
        }),
        Some((off, may, _)) => Err(Some(format!(
            "off by {off}, not within {may}: {shown:?}, but {result:?}"
        ))),
    }
}

/// Other values an input could have had.
fn others(name: &str, value: Value) -> Vec<Value> {
    match value {
        // Wheels do not turn further.
        Value::Number(n) if name.ends_with("steering") => [n + 512, n - 512, 0]
            .map(|n| Value::Number(n.clamp(-4095, 4096)))
            .into(),
        Value::Number(n) => vec![
            Value::Number(n + n / 8 + 64),
            Value::Number(n - n / 8 - if n > 128 { 64 } else { 0 }),
            Value::Number(0),
        ],
        Value::Count(n) if name == "surface" => [0, 7, 8, 9, 10]
            .into_iter()
            .filter(|s| *s != n)
            .map(Value::Count)
            .collect(),
        Value::Count(n) if name == "hits" => vec![Value::Count(n + 1)],
        Value::Count(n) => vec![Value::Count(n + 1), Value::Count(n - 1)],
        Value::Flag(f) => vec![Value::Flag(!f)],
        Value::Vector([x, y, z]) if name == "up" => {
            vec![
                Value::Vector([x + 512, y - 512, z]),
                Value::Vector([x, -y, z]),
            ]
        }
        Value::Vector([x, y, z]) => vec![
            Value::Vector([x + 512, y, z]),
            Value::Vector([x, y - 512, z]),
            Value::Vector([x, y, z + 512]),
        ],
    }
}
