//! `tmds call`, `run`, `commands`, `rpc` and `mcp`: the studio's commands without its window, or with `--join` in the app that is open (`docs/studio/scripting.md`). What a command does is not here but in
//! `tmds-session`, and what a caller may do is in `tmds-rpc`.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{BufReader, Read, Write, stdin, stdout};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use clap::Args;
use serde_json::{Value as Json, json};
use tmds_rpc::desk::first_sentence;
use tmds_rpc::help::help;
use tmds_rpc::join::Joined;
use tmds_rpc::protocol::{
    End, Line, Lines, Message, as_json, guarded, quiet_panics, serve, serve_beside, serve_mcp,
};
use tmds_rpc::typed::{for_people, params_by, params_of};
use tmds_rpc::{Desk, Folder, Game, Headless, Mcp, Rights, library_place, never};
use tmds_session::{
    Error, FieldSpec, Kind, MAX_CALL, MAX_NAME, Options, Spec, clean_text, spec, specs, to_base64,
};

/// The game, or the app that is open, and what may be read and written.
#[derive(Args, Clone, Default)]
pub struct McpArgs {
    /// Your game file. `TMDS_GAME` can name it instead. It is only read.
    #[arg(long, value_name = "FILE", conflicts_with = "join")]
    game: Option<PathBuf>,
    /// Work in the app that is open, beside the person: there, press Programs and AI and let programs join. If several are open, --join=PROCESS says which one.
    #[arg(
        long,
        value_name = "PROCESS",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "0"
    )]
    join: Option<u32>,
    /// A folder whose ghosts and tables may be read. In calls they are called `folder/file.ghost`. For another name: NAME=DIR.
    #[arg(long, value_name = "DIR")]
    allow_read: Vec<String>,
    /// A folder into which ghosts and tables may be written.
    #[arg(long, value_name = "DIR")]
    allow_write: Vec<String>,
    /// Files may be replaced, where a call says `overwrite=true`.
    #[arg(long, requires = "allow_write")]
    allow_overwrite: bool,
    /// The ghosts in the app's library may be read. Nothing there is changed or deleted, whatever else is allowed.
    #[arg(long)]
    library: bool,
}

/// The studio that a command runs in: a new, empty one each time, or with `--join` the app.
#[derive(Args)]
pub struct StudioArgs {
    #[command(flatten)]
    host: McpArgs,
    /// Open this track first, like `sta/easy/0` or "Stadium B1".
    #[arg(long)]
    track: Option<String>,
    /// Put this ghost file on the track first. Can be given several times. In a studio of its own they are g1, g2 and so on, with the names of their files. In the
    /// app (--join) others may be there already: ghost=last means the one given last, and they go again when this program ends, unless a run was made of them or the
    /// person has kept or changed them.
    #[arg(long, value_name = "FILE", requires = "track")]
    ghost: Vec<PathBuf>,
}

/// What any call can have besides its parameters.
#[derive(Args)]
pub struct CallOptions {
    /// Say what would happen, and do not do it: for changes of ghosts and lines, and for what writes a file.
    #[arg(long)]
    dry_run: bool,
    /// Give names and tags of ghosts, too. Others may have written them.
    #[arg(long)]
    names: bool,
}

#[derive(Args)]
pub struct CallArgs {
    /// Its name, like `ghosts.list`. `tmds commands` has them all.
    method: String,
    /// Its parameters: `name=value`, inner fields with dots (`at.race_s=12.5`), several values by saying the name again. `name:=JSON` for anything else.
    args: Vec<String>,
    /// All parameters as JSON: the text itself, `@file`, or `-` for standard input.
    #[arg(long, value_name = "JSON", allow_hyphen_values = true)]
    params: Option<String>,
    #[command(flatten)]
    options: CallOptions,
    /// Print the answer as JSON on one line. An error is `{"error": ...}` then.
    #[arg(long)]
    json: bool,
    #[command(flatten)]
    studio: StudioArgs,
}

#[derive(Args)]
pub struct RunArgs {
    /// A file with one call on each line, `{"method": "ghosts.list", "params": {}}`; `-` for standard input. Empty lines and those that begin with # are left
    /// out.
    script: String,
    /// Go on after an error. The exit code is that of the first one.
    #[arg(long)]
    keep_going: bool,
    #[command(flatten)]
    options: CallOptions,
    /// Print one line of JSON for each call: its `method`, and its `result` or its `error`.
    #[arg(long)]
    json: bool,
    #[command(flatten)]
    studio: StudioArgs,
}

#[derive(Args)]
pub struct CommandsArgs {
    /// The name of a command, for all about it; or words to look for.
    what: Vec<String>,
    /// Print JSON.
    #[arg(long)]
    json: bool,
}

fn fail(e: &Error, as_a_line: bool) -> ExitCode {
    if as_a_line {
        let _ = writeln!(stdout(), "{}", json!({ "error": as_json(e) }));
    } else {
        tell(e);
        let needs = |what: &str| e.data.iter().any(|(k, v)| *k == "needs" && *v == what);
        if needs("track") {
            let _ = writeln!(
                std::io::stderr(),
                "Open one first: --track sta/easy/0, or tracks.open in a script."
            );
        }
    }
    ExitCode::from(e.kind.exit_code())
}

/// An error for people.
fn tell(e: &Error) {
    let _ = writeln!(
        std::io::stderr(),
        "error: {} [{}]",
        e.message,
        e.kind.name()
    );
}

fn usage(text: impl Into<String>) -> Error {
    Error::invalid(text)
}

impl McpArgs {
    fn rights(&self) -> Result<Rights, Error> {
        // Rights only from here: not from the environment, a script or the current folder.
        let library = if self.library {
            let none = || {
                let text = "the app keeps no library on this computer";
                Error::unavailable("no_library", text)
            };
            Some(library_place().filter(|p| p.is_dir()).ok_or_else(none)?)
        } else {
            None
        };
        Ok(Rights {
            read: Folder::allow_all(&self.allow_read).map_err(usage)?,
            write: Folder::allow_all(&self.allow_write).map_err(usage)?,
            overwrite: self.allow_overwrite,
            library,
        })
    }

    /// The app that is open. `name`: how the person sees who has come.
    fn app(&self, name: &str) -> Result<Joined, Error> {
        let none = || Error::unavailable("no_app", "there is no place for the toolkit's data");
        let folder = tmds_rpc::join::folder().ok_or_else(none)?;
        // No process has the number 0 that anybody could join.
        Joined::new(&folder, self.join.filter(|p| *p != 0), name)
    }

    fn tracks(&self) -> Result<Option<Arc<dyn tmds_rpc::Tracks>>, Error> {
        let named = std::env::var_os("TMDS_GAME").filter(|v| !v.is_empty());
        let named = named.map(PathBuf::from);
        let Some(file) = self.game.as_ref().or(named.as_ref()) else {
            return Ok(None);
        };
        let game = Game::open(file);
        let game =
            game.map_err(|e| Error::new(Kind::RefusedFile, e).with("why", "not_the_game"))?;
        Ok(Some(Arc::new(game)))
    }
}

impl StudioArgs {
    /// Makes the studio that these name. `name`: what the person sees in the app, if it is that one.
    fn open(&self, name: &str) -> Result<Desk, Error> {
        let rights = self.host.rights()?;
        let mut desk = if self.host.join.is_some() {
            Desk::joined(self.host.app(name)?, rights)
        } else {
            Desk::new(Headless::new(self.host.tracks()?), rights)
        };
        let mut first =
            |method: &str, params: Json| desk.call(method, params, &Options::default(), &never);
        if let Some(track) = &self.track {
            first("tracks.open", json!({ "track": track }))?;
        }
        for file in &self.ghost {
            let bytes = std::fs::read(file);
            let bytes = bytes.map_err(|e| {
                Error::new(Kind::Failed, format!("reading {}: {e}", file.display()))
            })?;
            // As its file is called: so a table of them can be read.
            let stem = file.file_stem().unwrap_or_default().to_string_lossy();
            let name: String = clean_text(&stem).chars().take(MAX_NAME).collect();
            let mut params = json!({ "from": { "bytes": to_base64(&bytes) } });
            if !name.is_empty() {
                params["name"] = name.into();
            }
            if self.host.join.is_some() {
                params["while_you_are_here"] = true.into();
            }
            first("ghosts.import", params)?;
        }
        Ok(desk)
    }
}

impl CallOptions {
    /// With what a line of a script says itself.
    fn over(&self, own: Options) -> Options {
        Options {
            dry_run: self.dry_run || own.dry_run,
            names: self.names || own.names,
            ..own
        }
    }
}

/// `--join 1234` is `--join=1234`: no command and no file is called by a number alone, and clap would take it for one.
pub fn with_joined_number(args: impl Iterator<Item = OsString>) -> Vec<OsString> {
    let mut out: Vec<OsString> = Vec::new();
    let mut is_open = true;
    for a in args {
        let is_number = a
            .to_str()
            .is_some_and(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()));
        match out.last_mut() {
            Some(last) if is_open && is_number && last == "--join" => {
                last.push("=");
                last.push(a);
            }
            _ => {
                // Behind this everything is what it is.
                is_open &= a != "--";
                out.push(a);
            }
        }
    }
    out
}

// --- call ---------------------------------------------------------------------------------------------------

fn given(params: Option<&str>) -> Result<Json, Error> {
    let text = match params {
        None => return Ok(Json::Null),
        Some("-") => {
            let mut text = String::new();
            let read = stdin().take(MAX_CALL as u64).read_to_string(&mut text);
            read.map_err(|e| usage(format!("standard input: {e}")))?;
            text
        }
        Some(p) => match p.strip_prefix('@') {
            Some(file) => {
                std::fs::read_to_string(file).map_err(|e| usage(format!("reading {file}: {e}")))?
            }
            None => p.to_owned(),
        },
    };
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
        let text = format!("--params is no JSON: {e}. Shells often take quotation marks away: a file, --params @file, has none of that");
        usage(text)
    })
}

pub fn call(a: &CallArgs) -> ExitCode {
    quiet_panics();
    let run = || {
        let none = || {
            Error::new(
                Kind::NoSuchCommand,
                format!(
                    "there is no command {:?}: tmds commands has them all",
                    a.method
                ),
            )
        };
        let own = spec(&a.method);
        if own.is_none() && a.studio.host.join.is_none() {
            return Err(none());
        }
        let given = given(a.params.as_deref())?;
        let typed = |schema: &Json| params_by(schema, &a.args, given.clone()).map_err(usage);
        let options = a.options.over(Options::default());
        // What is typed wrongly is said before anything is opened.
        let params = own.map(|s| params_of(s, &a.args, given.clone()).map_err(usage));
        let params = params.transpose()?;
        let mut desk = a.studio.open("tmds call")?;
        let params = match params {
            Some(p) => p,
            // The app may be a newer one, which has it, and says what it takes.
            None => {
                let about = json!({ "method": a.method });
                let about = desk.call("commands.get", about, &Options::default(), &never);
                match about {
                    Ok(about) => typed(&about["params"])?,
                    Err(e) if e.kind == Kind::NotFound => {
                        // Its own words say which of the two is old, if one is.
                        return desk.call(&a.method, Json::Null, &options, &never);
                    }
                    Err(e) => return Err(e),
                }
            }
        };
        // What cannot work without a second call is a script.
        desk.call(&a.method, params, &options, &never)
    };
    match guarded(run).0 {
        Ok(answer) => {
            let text = if a.json {
                format!("{answer}\n")
            } else {
                for_people(&answer)
            };
            let _ = stdout().write_all(text.as_bytes());
            ExitCode::SUCCESS
        }
        Err(e) => {
            let code = fail(&e, a.json);
            if !a.json && e.kind == Kind::Invalid {
                let _ = writeln!(
                    std::io::stderr(),
                    "tmds commands {} says what it takes.",
                    a.method
                );
            }
            code
        }
    }
}

// --- run ----------------------------------------------------------------------------------------------------

pub fn run(a: &RunArgs) -> ExitCode {
    quiet_panics();
    let input: Result<Box<dyn Read>, Error> = match a.script.as_str() {
        "-" => Ok(Box::new(stdin())),
        file => std::fs::File::open(file)
            .map(|f| Box::new(f) as Box<dyn Read>)
            .map_err(|e| usage(format!("opening {file}: {e}"))),
    };
    let ready = input.and_then(|i| Ok((i, a.studio.open("tmds run")?)));
    let (input, mut desk) = match ready {
        Ok(r) => r,
        Err(e) => return fail(&e, a.json),
    };
    let mut code = 0;
    for (n, line) in Lines::new(BufReader::new(input), MAX_CALL).enumerate() {
        let at = format!("line {}", n + 1);
        let read = match line {
            Line::TooLong => Err(Error::too_large("bytes in a line", MAX_CALL)),
            Line::Text(text) => {
                let text = text
                    .strip_prefix(b"\xef\xbb\xbf")
                    .unwrap_or(&text)
                    .trim_ascii();
                if text.is_empty() || text[0] == b'#' {
                    continue;
                }
                read_line(text)
            }
        };
        let (method, id, (result, broke)) = match read {
            Ok(m) => {
                let run = || {
                    desk.call(
                        &m.method,
                        m.params.clone(),
                        &a.options.over(m.options),
                        &never,
                    )
                };
                (m.method.clone(), m.id, guarded(run))
            }
            Err(e) => (String::new(), None, (Err(e), false)),
        };
        let mut out = String::new();
        match &result {
            _ if a.json => {
                let mut line = json!({ "line": n + 1, "method": method });
                if let Some(id) = id {
                    line["id"] = id;
                }
                match &result {
                    Ok(r) => line["result"] = r.clone(),
                    Err(e) => line["error"] = as_json(e),
                }
                let _ = writeln!(out, "{line}");
            }
            Ok(r) => {
                let _ = write!(
                    out,
                    "{method}\n{}",
                    for_people(r)
                        .lines()
                        .fold(String::new(), |all, l| all + "  " + l + "\n")
                );
            }
            // In its place among the answers.
            Err(e) => {
                let _ = writeln!(out, "{at}: error: {} [{}]", e.message, e.kind.name());
            }
        }
        if stdout().write_all(out.as_bytes()).is_err() {
            // Nobody reads it any more.
            return ExitCode::from(code);
        }
        if let Err(e) = result {
            if code == 0 {
                code = e.kind.exit_code();
            }
            if broke || !a.keep_going {
                if !a.json {
                    // What is wrong stands among the answers already.
                    let _ = writeln!(std::io::stderr(), "Stopped at {at}.");
                }
                break;
            }
        }
    }
    ExitCode::from(code)
}

fn read_line(text: &[u8]) -> Result<Message, Error> {
    let json = serde_json::from_slice(text).map_err(|_| {
        usage("this is no call: write {\"method\": \"ghosts.list\", \"params\": {}} on one line")
    })?;
    Message::read(json, false)
        .map_err(|(_, e)| usage(e["message"].as_str().unwrap_or("this is no call")))
}

// --- rpc ----------------------------------------------------------------------------------------------------

pub fn rpc(studio: &StudioArgs) -> ExitCode {
    quiet_panics();
    let mut desk = match studio.open("tmds rpc") {
        Ok(d) => d,
        Err(e) => return fail(&e, false),
    };
    // In the app others do something, too, and that is told as it happens.
    let end = match desk.events() {
        Some(events) => serve_beside(&mut desk, stdin(), stdout(), &events),
        None => serve(&mut desk, stdin(), stdout()),
    };
    match end {
        End::Done | End::Gone => ExitCode::SUCCESS,
        End::Broken => ExitCode::from(Kind::Internal.exit_code()),
    }
}

/// The studio for an assistant.
pub fn mcp(a: &McpArgs) -> ExitCode {
    quiet_panics();
    if a.join.is_some() {
        let rights = match a.rights() {
            Ok(r) => r,
            Err(e) => return fail(&e, false),
        };
        // Its client starts it long before anybody asks for anything: the app is looked for when a studio is opened.
        let (join, which) = (a.join, McpArgs::default());
        let join = Box::new(move |name: &str| {
            McpArgs {
                join,
                ..which.clone()
            }
            .app(name)
        });
        serve_mcp(&mut Mcp::joined(join, rights), stdin(), stdout());
        return ExitCode::SUCCESS;
    }
    let ready = a.rights().and_then(|r| Ok((r, a.tracks()?)));
    let (rights, tracks) = match ready {
        Ok(r) => r,
        Err(e) => return fail(&e, false),
    };
    if tracks.is_none() {
        // Clients show it, or keep it where somebody looks when nothing works.
        let _ = writeln!(
            std::io::stderr(),
            "No game: start with --game and your game file, or no track can be opened."
        );
    }
    serve_mcp(&mut Mcp::new(tracks, rights), stdin(), stdout());
    ExitCode::SUCCESS
}

// --- commands -----------------------------------------------------------------------------------------------

pub fn commands(a: &CommandsArgs) -> ExitCode {
    let mut desk = Desk::new(Headless::new(None), Rights::default());
    if let [name] = &a.what[..]
        && let Some(s) = spec(name)
    {
        let text = if a.json {
            let all = desk.call(
                "commands.get",
                json!({ "method": s.name }),
                &Options::default(),
                &never,
            );
            all.unwrap_or_default().to_string() + "\n"
        } else {
            page(s)
        };
        let _ = stdout().write_all(text.as_bytes());
        return ExitCode::SUCCESS;
    }
    let find = (!a.what.is_empty()).then(|| a.what.join(" "));
    if a.json {
        // All about each, so that whoever writes a program needs to ask only once.
        let mut ask = |method: &str, params: Json| {
            let all = desk.call(method, params, &Options::default(), &never);
            all.unwrap_or_default()
        };
        let found = ask("commands.list", json!({ "find": find.unwrap_or_default() }));
        let found = found["commands"].as_array().into_iter().flatten();
        let all = found.map(|c| ask("commands.get", json!({ "method": c["method"] })));
        let all: Vec<Json> = all.collect();
        let _ = writeln!(stdout(), "{}", json!({ "commands": all }));
        return ExitCode::SUCCESS;
    }
    let words: Vec<String> = a.what.iter().map(|w| w.to_lowercase()).collect();
    let fits = |s: &&Spec| {
        let text = format!("{} {}", s.name, s.words()).to_lowercase();
        words.iter().all(|w| text.contains(w))
    };
    let mut all: Vec<&Spec> = specs().filter(fits).collect();
    if all.is_empty() {
        let e = Error::new(
            Kind::NotFound,
            "no command has these words; tmds commands lists them all",
        );
        return fail(&e, false);
    }
    all.sort_by_key(|s| s.name.split('.').next());
    let mut out = String::new();
    let mut group = "";
    for s in all {
        let own = s.name.split('.').next().unwrap_or_default();
        if own != group {
            out += if group.is_empty() { "" } else { "\n" };
            group = own;
        }
        let _ = writeln!(out, "{:<22} {}", s.name, first_sentence(&s.words()));
    }
    let _ = write!(
        out,
        "\ntmds commands NAME says all about one, with an example.\n"
    );
    let _ = stdout().write_all(out.as_bytes());
    ExitCode::SUCCESS
}

/// What a field takes, in a word or two.
fn takes(f: &FieldSpec) -> String {
    fn of(s: &Json) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for many in ["anyOf", "oneOf"] {
            out.extend(s[many].as_array().into_iter().flatten().flat_map(of));
        }
        out.extend(
            s["enum"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Json::as_str)
                .map(str::to_owned),
        );
        out.extend(s["const"].as_str().map(str::to_owned));
        match s["type"].as_str() {
            Some("string") => out.push("text".into()),
            Some("array") => out.push(format!("list of {}", of(&s["items"]).join("|"))),
            Some("object") => {
                let fields = s["properties"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(k, _)| k.as_str());
                out.push(format!("{{{}}}", fields.collect::<Vec<_>>().join(", ")));
            }
            Some("boolean") => out.push("true|false".into()),
            Some(t) => out.push(t.into()),
            None => {}
        }
        out
    }
    let mut all: Vec<String> = Vec::new();
    for t in of(&(f.schema)()) {
        if !all.contains(&t) {
            all.push(t);
        }
    }
    all.join(" | ")
}

fn wrapped(out: &mut String, text: &str, pad: &str) {
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && pad.len() + line.chars().count() + word.chars().count() > 98 {
            let _ = writeln!(out, "{pad}{line}");
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    let _ = writeln!(out, "{pad}{line}");
}

/// All about one command.
fn page(s: &Spec) -> String {
    let what = match (s.changes(), s.can_be_undone()) {
        ("nothing", _) => "changes nothing",
        ("view", _) => "changes what is open, played, driven or looked at",
        (_, true) => "changes ghosts, runs or lines; edit.undo takes it back",
        (_, false) => "changes ghosts, runs or lines",
    };
    let mut out = format!("{}: {what}\n\n", s.name);
    wrapped(&mut out, &s.words(), "  ");
    if !s.fields.is_empty() {
        out += "\nParameters:\n";
    }
    for f in s.fields {
        let need = if f.optional { "" } else { ", needed" };
        let _ = writeln!(out, "  {} ({}{need})", f.name, takes(f));
        wrapped(&mut out, f.doc, "      ");
    }
    let Some(h) = help(s.name) else { return out };
    out += "\nComes back:\n";
    wrapped(&mut out, h.returns, "  ");
    if let Some(needs) = h.place.words() {
        out += "\nOnly with:\n";
        wrapped(&mut out, needs, "  ");
    }
    if !h.strangers.is_empty() {
        out += "\nTexts that others may have written, only with --names:\n";
        wrapped(&mut out, &h.strangers.join(", "), "  ");
    }
    let _ = writeln!(
        out,
        "\nExample, as a line of a script:\n  {{\"method\": \"{}\", \"params\": {}}}",
        s.name, h.example
    );
    out
}

/// So that a script can be written with an editor that knows nothing: what `tmds run` reads.
#[cfg(test)]
mod tests {
    use std::io::BufRead;

    use super::*;

    #[test]
    fn every_command_has_a_page() {
        for s in specs() {
            let page = page(s);
            assert!(
                page.contains("Comes back:") && page.contains("Example"),
                "{}",
                s.name
            );
            assert!(page.lines().all(|l| !l.ends_with(' ')), "{}", s.name);
        }
    }

    #[test]
    fn a_line_of_a_script_can_be_one_of_json_rpc() {
        for good in [
            r#"{ "method": "ghosts.list" }"#,
            r#"{ "jsonrpc": "2.0", "id": 4, "method": "ghosts.list", "params": {} }"#,
        ] {
            assert_eq!(
                read_line(good.as_bytes()).expect(good).method,
                "ghosts.list"
            );
        }
        for bad in [
            "ghosts.list",
            "[]",
            "{}",
            r#"{ "method": "x", "name": 1 }"#,
            r#"{ "method": "x", "jsonrpc": "1.0" }"#,
        ] {
            assert_eq!(
                read_line(bad.as_bytes()).expect_err(bad).kind,
                Kind::Invalid
            );
        }
    }

    #[test]
    fn a_number_behind_join_is_its_process() {
        let joined = |line: &str| {
            let all = with_joined_number(line.split(' ').map(OsString::from));
            let all: Vec<String> = all
                .into_iter()
                .map(|a| a.into_string().expect("text"))
                .collect();
            all.join(" ")
        };
        for (typed, is) in [
            (
                "tmds call --join 1234 app.hello",
                "tmds call --join=1234 app.hello",
            ),
            (
                "tmds call app.hello --join 1234",
                "tmds call app.hello --join=1234",
            ),
            ("tmds call --join app.hello", "tmds call --join app.hello"),
            ("tmds call --join=1 2", "tmds call --join=1 2"),
            ("tmds x -- --join 5", "tmds x -- --join 5"),
        ] {
            assert_eq!(joined(typed), is);
        }
    }

    /// Reading a file line by line needs no more than a line of memory.
    #[test]
    fn long_scripts_are_read_as_they_run() {
        let text = "# one\n\n{}\n".repeat(3);
        let lines = BufReader::new(text.as_bytes()).lines().count();
        assert_eq!(Lines::new(text.as_bytes(), 10).count(), lines);
    }
}
