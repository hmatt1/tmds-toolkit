//! Parameters as people type them: `name=value`, read by what the command says of the field, so that nobody has to write JSON into a shell. And the other
//! way: answers for people.

use std::fmt::Write as _;

use serde_json::{Map, Value as Json};
use tmds_session::Spec;

/// What a field takes, whatever ways its schema has of saying so.
#[derive(Default)]
struct Takes<'a> {
    text: bool,
    words: Vec<&'a str>,
    number: bool,
    boolean: bool,
    null: bool,
    list: Option<&'a Json>,
    object: bool,
}

impl<'a> Takes<'a> {
    fn of(schema: &'a Json) -> Self {
        let mut out = Self::default();
        out.look(schema);
        out
    }

    fn look(&mut self, s: &'a Json) {
        for many in ["anyOf", "oneOf"] {
            for one in s[many].as_array().into_iter().flatten() {
                self.look(one);
            }
        }
        self.words.extend(
            s["enum"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Json::as_str),
        );
        self.words.extend(s["const"].as_str());
        let types: Vec<&str> = match &s["type"] {
            Json::Array(all) => all.iter().filter_map(Json::as_str).collect(),
            one => one.as_str().into_iter().collect(),
        };
        for t in types {
            match t {
                "string" => self.text = true,
                "number" | "integer" => self.number = true,
                "boolean" => self.boolean = true,
                "null" => self.null = true,
                "array" => self.list = Some(&s["items"]),
                _ => self.object = true,
            }
        }
    }

    /// Nothing but text: then every text is one, also `null`, `123` and `[x]`.
    fn only_text(&self) -> bool {
        self.text && self.list.is_none() && !self.object && !self.number && !self.boolean
    }
}

/// The schema of a field of an object, whichever of its forms has it.
fn field<'a>(schema: &'a Json, name: &str) -> Option<&'a Json> {
    let own = schema["properties"].get(name);
    own.or_else(|| {
        let forms = ["anyOf", "oneOf"]
            .into_iter()
            .filter_map(|m| schema[m].as_array())
            .flatten();
        forms.into_iter().find_map(|s| field(s, name))
    })
}

fn fields(schema: &Json) -> Vec<&str> {
    let mut out: Vec<&str> = schema["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(n, _)| n.as_str())
        .collect();
    for many in ["anyOf", "oneOf"] {
        out.extend(
            schema[many]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(fields),
        );
    }
    out
}

fn value_of(name: &str, schema: &Json, text: &str) -> Result<Json, String> {
    let t = Takes::of(schema);
    if t.only_text() || t.words.contains(&text) {
        return Ok(text.into());
    }
    if text.starts_with(['{', '[']) && (t.list.is_some() || t.object) {
        return serde_json::from_str(text).map_err(|_| {
            format!(
                "{name} begins like JSON and is none. Shells often take the quotation marks away: write {name}.field=value, or put all parameters into a \
                 file for --params @file"
            )
        });
    }
    if t.boolean && matches!(text, "true" | "false") {
        return Ok((text == "true").into());
    }
    if t.null && !t.text && text == "null" {
        return Ok(Json::Null);
    }
    if t.number
        && let Ok(n @ Json::Number(_)) = serde_json::from_str(text)
    {
        return Ok(n);
    }
    if t.text {
        return Ok(text.into());
    }
    if let Some(items) = t.list {
        return Ok(vec![value_of(name, items, text)?].into());
    }
    let mut can = Vec::new();
    if t.boolean {
        can.push("true or false".to_owned());
    }
    if t.number {
        can.push("a number".to_owned());
    }
    if !t.words.is_empty() {
        can.push(format!("one of {}", t.words.join(", ")));
    }
    if t.object {
        let all: Vec<String> = fields(schema)
            .iter()
            .map(|f| format!("{name}.{f}=..."))
            .collect();
        can.push(format!("written by its fields: {}", all.join(", ")));
    }
    Err(format!("{name} is {}", can.join(", or ")))
}

/// Puts one `name=value` where it belongs.
fn put(
    into: &mut Json,
    schema: &Json,
    name: &str,
    path: &[&str],
    value: &dyn Fn(&Json) -> Result<Json, String>,
) -> Result<(), String> {
    let [first, rest @ ..] = path else {
        return Ok(());
    };
    let Some(sub) = field(schema, first) else {
        let all = fields(schema);
        let there = if all.is_empty() {
            "nothing".to_owned()
        } else {
            all.join(", ")
        };
        return Err(format!("there is no parameter {first}; there are: {there}"));
    };
    if into.is_null() {
        *into = Json::Object(Map::new());
    }
    let Json::Object(all) = into else {
        return Err(format!("{name} is there twice, in two forms"));
    };
    if !rest.is_empty() {
        return put(
            all.entry(*first).or_insert(Json::Null),
            sub,
            name,
            rest,
            value,
        );
    }
    let new = value(sub)?;
    match all.get_mut(*first) {
        None => {
            all.insert((*first).to_owned(), new);
        }
        // Once more: a list, if it can be one.
        Some(old) if Takes::of(sub).list.is_some() => {
            let as_list = |v: Json| match v {
                Json::Array(all) => all,
                one => vec![one],
            };
            let mut list = as_list(old.take());
            list.extend(as_list(new));
            *old = list.into();
        }
        Some(_) => return Err(format!("{name} is there twice")),
    }
    Ok(())
}

/// The parameters of a call out of `name=value`, `name:=JSON` and what was given as JSON before.
///
/// # Errors
/// What is wrong, in words for whoever typed it.
pub fn params_of(spec: &Spec, args: &[String], before: Json) -> Result<Json, String> {
    params_by(&spec.schema(), args, before)
}

/// The same for a command that only the app knows, by what it says about it.
///
/// # Errors
/// As [`params_of`].
pub fn params_by(schema: &Json, args: &[String], before: Json) -> Result<Json, String> {
    let mut out = match before {
        Json::Null => Json::Object(Map::new()),
        o @ Json::Object(_) => o,
        _ => return Err("--params is an object, like {\"ghosts\": \"gold\"}".into()),
    };
    for a in args {
        let (name, text) = a
            .split_once('=')
            .ok_or_else(|| format!("{a:?} has no =: parameters are written name=value"))?;
        let (name, is_json) = match name.strip_suffix(':') {
            Some(n) => (n, true),
            None => (name, false),
        };
        let path: Vec<&str> = name.split('.').collect();
        let value = |schema: &Json| {
            if is_json {
                let bad = |_| {
                    format!(
                        "{name}:= takes JSON, and this is none. For a text write {name}=... without the colon"
                    )
                };
                serde_json::from_str(text).map_err(bad)
            } else {
                value_of(name, schema, text)
            }
        };
        put(&mut out, schema, name, &path, &value)?;
    }
    Ok(out)
}

// --- for people ---------------------------------------------------------------------------------------------

fn is_plain(v: &Json) -> bool {
    !v.is_array() && !v.is_object()
}

/// Whether a field says what another one says in seconds: that is for programs.
fn is_twice(of: &Map<String, Json>, name: &str) -> bool {
    let stem = name.strip_suffix("_raw");
    stem.is_some_and(|s| of.contains_key(&format!("{s}_s")))
}

/// A value on one line. Control characters cannot be in an answer of ours, but a terminal is not to depend on that.
fn plain(v: &Json) -> String {
    match v {
        Json::Null => "-".into(),
        // Three digits are more than anybody can see. Programs get all of them.
        Json::Number(n) if n.is_f64() => {
            let rounded = format!("{:.3}", n.as_f64().unwrap_or_default());
            rounded.trim_end_matches('0').trim_end_matches('.').into()
        }
        Json::Bool(b) => if *b { "yes" } else { "no" }.into(),
        Json::String(s) => s.replace(|c: char| c.is_control() && c != '\n' && c != '\t', " "),
        Json::Array(all) if all.iter().all(is_plain) => {
            all.iter().map(plain).collect::<Vec<_>>().join(", ")
        }
        Json::Object(all) if all.values().all(is_plain) => {
            let fields = all
                .iter()
                .filter(|(k, v)| !v.is_null() && !is_twice(all, k))
                .map(|(k, v)| format!("{k} {}", plain(v)));
            fields.collect::<Vec<_>>().join(", ")
        }
        v => v.to_string(),
    }
}

/// An answer for people: a table for a list of things, and a line for everything else.
pub fn for_people(answer: &Json) -> String {
    let mut out = String::new();
    write_people(&mut out, answer, 0);
    if out.is_empty() {
        out.push_str("Done.\n");
    }
    out
}

fn write_people(out: &mut String, v: &Json, deep: usize) {
    let pad = "  ".repeat(deep);
    let Json::Object(all) = v else {
        let _ = writeln!(out, "{pad}{}", plain(v));
        return;
    };
    for (k, v) in all.iter().filter(|(k, _)| !is_twice(all, k)) {
        match v {
            Json::Array(rows) if !rows.is_empty() && rows.iter().all(Json::is_object) => {
                let _ = writeln!(out, "{pad}{k}:");
                table(out, rows, deep + 1);
            }
            Json::Object(inner) if !inner.values().all(is_plain) => {
                let _ = writeln!(out, "{pad}{k}:");
                write_people(out, v, deep + 1);
            }
            _ if k == "names_left_out" => {
                let _ = writeln!(out, "{pad}{k}: {} (--names shows them)", plain(v));
            }
            // The table that somebody has asked for.
            Json::String(s) if s.contains('\n') => {
                let _ = writeln!(out, "{pad}{k}:\n{}", s.trim_start_matches('\u{feff}'));
            }
            _ => {
                let _ = writeln!(out, "{pad}{k}: {}", plain(v));
            }
        }
    }
}

/// Columns that are the same for all and say nothing are left out.
fn table(out: &mut String, rows: &[Json], deep: usize) {
    let mut columns: Vec<&String> = Vec::new();
    for row in rows {
        let Json::Object(all) = row else { continue };
        for (k, v) in all.iter().filter(|(k, _)| !is_twice(all, k)) {
            let says = !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty());
            if says && !columns.contains(&k) {
                columns.push(k);
            }
        }
    }
    let cell = |row: &Json, k: &String| row.get(k).map_or(String::new(), plain);
    let wide = |k: &&String| {
        rows.iter()
            .map(|r| cell(r, k).chars().count())
            .chain([k.chars().count()])
            .max()
            .unwrap_or(0)
    };
    let widths: Vec<usize> = columns.iter().map(wide).collect();
    let mut line = |cells: Vec<String>| {
        let padded = cells
            .iter()
            .zip(&widths)
            .map(|(c, w)| format!("{c}{}", " ".repeat(w - c.chars().count())));
        let text = padded.collect::<Vec<_>>().join("  ");
        let _ = writeln!(out, "{}{}", "  ".repeat(deep), text.trim_end());
    };
    line(columns.iter().map(|k| (*k).clone()).collect());
    for row in rows {
        line(columns.iter().map(|k| cell(row, k)).collect());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tmds_session::spec;

    fn typed(method: &str, args: &[&str]) -> Result<Json, String> {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        params_of(spec(method).expect(method), &args, Json::Null)
    }

    #[test]
    fn values_are_what_their_field_takes() {
        for (method, args, want) in [
            // A text is always a text.
            (
                "ghosts.set",
                &["ghosts=g1", "name=null"][..],
                json!({ "ghosts": "g1", "name": "null" }),
            ),
            (
                "ghosts.set",
                &["ghosts=g1", "name=123"],
                json!({ "ghosts": "g1", "name": "123" }),
            ),
            (
                "ghosts.set",
                &["ghosts=g1", "name=[x] {y}"],
                json!({ "ghosts": "g1", "name": "[x] {y}" }),
            ),
            (
                "ghosts.set",
                &["ghosts=g1", "name=a=b"],
                json!({ "ghosts": "g1", "name": "a=b" }),
            ),
            (
                "ghosts.set",
                &["ghosts=g1", "name:=null"],
                json!({ "ghosts": "g1", "name": null }),
            ),
            (
                "ghosts.set",
                &["ghosts=g1", "shown=false", "skin=3", "opacity=0.5"],
                json!({ "ghosts": "g1", "shown": false, "skin": 3, "opacity": 0.5 }),
            ),
            (
                "ghosts.set",
                &["ghosts=g1", "skin=null"],
                json!({ "ghosts": "g1", "skin": null }),
            ),
            (
                "ghosts.set",
                &["ghosts=gold", "ghosts=g2"],
                json!({ "ghosts": ["gold", "g2"] }),
            ),
            (
                "ghosts.set",
                &["ghosts.tag=wet", "ghosts.faster_than_s=54.5"],
                json!({ "ghosts": { "tag": "wet", "faster_than_s": 54.5 } }),
            ),
            (
                "ghosts.set",
                &["ghosts=g1", "tags=wet"],
                json!({ "ghosts": "g1", "tags": ["wet"] }),
            ),
            (
                "ghosts.set",
                &["ghosts=g1", "tags=wet", "tags=5"],
                json!({ "ghosts": "g1", "tags": ["wet", "5"] }),
            ),
            (
                "playback.seek",
                &["at.race_s=12.5"],
                json!({ "at": { "race_s": 12.5 } }),
            ),
            (
                "playback.seek",
                &["at.of.ghost=g1", "at.of.step=60"],
                json!({ "at": { "of": { "ghost": "g1", "step": 60 } } }),
            ),
            (
                "ghosts.import",
                &["from.path=ghosts/a.ghost"],
                json!({ "from": { "path": "ghosts/a.ghost" } }),
            ),
            (
                "ghosts.export_csv",
                &["to=return"],
                json!({ "to": "return" }),
            ),
            (
                "lines.set",
                &["colour=own", "width=3"],
                json!({ "colour": "own", "width": 3 }),
            ),
            (
                "lines.set",
                &[
                    "colour.by=speed",
                    "colour.range.min=80",
                    "colour.range.max=250",
                ],
                json!({ "colour": { "by": "speed", "range": { "min": 80, "max": 250 } } }),
            ),
            (
                "runs.set_presses",
                &[
                    "run=last",
                    "from_step=0",
                    "to_step=60",
                    "presses=[]",
                    "buttons=left",
                    "buttons=brake",
                ],
                json!({ "run": "last", "from_step": 0, "to_step": 60, "presses": [], "buttons": ["left", "brake"] }),
            ),
        ] {
            assert_eq!(typed(method, args), Ok(want), "{args:?}");
        }
    }

    #[test]
    fn what_is_wrong_is_said_in_words() {
        for (method, args, says) in [
            (
                "ghosts.set",
                &["ghosts=g1", "shown=maybe"][..],
                "true or false",
            ),
            ("ghosts.set", &["ghosts=g1", "skin=red"], "a number"),
            ("ghosts.set", &["ghosts=g1", "skin=1", "skin=2"], "twice"),
            ("ghosts.set", &["gold"], "name=value"),
            ("ghosts.set", &["ghost=gold"], "there are: add_tags"),
            (
                "runs.set_presses",
                &["presses=[{button:left}]"],
                "quotation marks",
            ),
            ("ghosts.set", &["ghosts={tag:wet}"], "quotation marks"),
            ("ghosts.set", &["name:=Anna"], "without the colon"),
            ("playback.seek", &["at=12"], "at.race_s="),
            ("ghosts.select", &["how=all"], "set, add, remove"),
            ("playback.pause", &["x=1"], "nothing"),
        ] {
            let e = typed(method, args).expect_err("wrong");
            assert!(e.contains(says), "{args:?}: {e}");
        }
    }

    #[test]
    fn answers_can_be_read() {
        let text = for_people(
            &json!({ "count": 2, "ghosts": [{ "ghost": "g1", "job": null, "shown": true }, { "ghost": "g12", "job": null, "shown": false }] }),
        );
        assert_eq!(
            text,
            "count: 2\nghosts:\n  ghost  shown\n  g1     yes\n  g12    no\n"
        );
        assert_eq!(for_people(&json!({})), "Done.\n");
        let left = for_people(&json!({ "names_left_out": 3 }));
        assert_eq!(left, "names_left_out: 3 (--names shows them)\n");
        let times = json!({ "time_raw": 254728, "time_s": 62.189453125, "gaps": [{ "gap_raw": 4096, "gap_s": 1.0 }] });
        assert_eq!(for_people(&times), "gaps:\n  gap_s\n  1\ntime_s: 62.189\n");
        assert!(!for_people(&json!({ "a": "x\u{1b}[31m" })).contains('\u{1b}'));
    }
}
