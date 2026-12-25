//! `tmds call`, `run`, `rpc` and `mcp` as programs start them, and the examples of `docs/scripting.md` as somebody copies them.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

const PAGE: &str = include_str!("../../../docs/scripting.md");

fn tmds() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tmds"));
    // Whoever runs the tests may have set it.
    c.env_remove("TMDS_GAME");
    // Nor may a test look at their library, or join an app that they have open.
    let nowhere = std::env::temp_dir().join("tmds-cli-no-library");
    for name in ["TMDS_LIBRARY_DIR", "LOCALAPPDATA", "HOME", "XDG_DATA_HOME"] {
        c.env(name, &nowhere);
    }
    c
}

/// A folder for one test, gone afterwards.
struct Room(PathBuf);

impl Room {
    fn new(name: &str) -> Self {
        let at = std::env::temp_dir().join(format!("tmds-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(at.join("ghosts")).expect("a folder");
        Self(at)
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn said(o: &Output) -> (String, String, Option<i32>) {
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (text(&o.stdout), text(&o.stderr), o.status.code())
}

/// The first block of this language behind a heading.
fn block(heading: &str, language: &str) -> String {
    let from = PAGE.split_once(heading).expect(heading).1;
    let from = from
        .split_once(&format!("```{language}\n"))
        .expect(language)
        .1;
    from.split_once("```").expect("an end").0.to_owned()
}

#[test]
fn exit_codes_and_where_errors_go() {
    for (args, code, says) in [
        (&["call", "app.hello"][..], 0, ""),
        (&["call", "no.such"], 2, "tmds commands"),
        (
            &["call", "ghosts.set", "ghosts=gold", "skin=red"],
            2,
            "a number",
        ),
        (&["call", "tracks.list"], 4, "--game"),
        (
            &["call", "ghosts.export_csv", "to.path=x/a.csv"],
            8,
            "--allow-write",
        ),
        (&["call", "playback.play"], 9, "playback.advance"),
        (
            &["call", "app.hello", "--allow-read", "no such folder"],
            2,
            "no folder",
        ),
        (&["commands", "ghosts.set"], 0, ""),
        (&["commands", "nothing has these words"], 3, "tmds commands"),
    ] {
        let (out, err, got) = said(&tmds().args(args).output().expect("runs"));
        assert_eq!(got, Some(code), "{args:?}: {err}");
        assert!(
            err.contains(says) && (code == 0) != out.is_empty(),
            "{args:?}: {out} {err}"
        );
    }
    // For programs all of it is on standard output.
    let (out, err, got) = said(
        &tmds()
            .args(["call", "tracks.list", "--json"])
            .output()
            .expect("runs"),
    );
    let e: serde_json::Value = serde_json::from_str(&out).expect(&out);
    assert_eq!(
        (&e["error"]["data"]["kind"], err.as_str(), got),
        (&"not_now".into(), "", Some(4))
    );
}

/// Without an app it says so, for people and for programs, and an app has its game already. An assistant's program starts all the same: the app may come later.
#[test]
fn joining_needs_an_app() {
    for args in [
        &["call", "app.hello", "--join"][..],
        &["call", "app.hello", "--join=1234"],
        &["rpc", "--join"],
    ] {
        let (out, err, code) = said(&tmds().args(args).output().expect("runs"));
        assert_eq!((code, out.as_str()), (Some(9), ""), "{args:?}: {err}");
        assert!(err.contains("press Programs"), "{args:?}: {err}");
    }
    for args in [
        &["rpc", "--join", "--game", "x.nds"][..],
        &["rpc", "--join=x"],
    ] {
        let (_, _, code) = said(&tmds().args(args).output().expect("runs"));
        assert_eq!(code, Some(2), "{args:?}");
    }
    let mut c = tmds();
    c.args(["mcp", "--join"]).stdin(Stdio::null());
    let (_, err, code) = said(&c.output().expect("runs"));
    assert_eq!((code, err.as_str()), (Some(0), ""));
}

/// Neither the variable for the game nor anything else in the surroundings gives a right.
#[test]
fn rights_come_from_the_command_line_alone() {
    let room = Room::new("rights");
    std::fs::write(room.0.join("s.jsonl"), "{\"method\": \"app.hello\"}\n").expect("writes");
    let run = tmds()
        .args(["run", "s.jsonl", "--json"])
        .current_dir(&room.0)
        .env("TMDS_ALLOW_WRITE", "ghosts")
        .output();
    let (out, ..) = said(&run.expect("runs"));
    let line: serde_json::Value = serde_json::from_str(&out).expect(&out);
    let rights = &line["result"]["rights"];
    assert_eq!(
        rights,
        &serde_json::json!({ "read": [], "write": [], "overwrite": false, "library": false })
    );
}

/// One question is enough for whoever writes a program: all commands, with what they take.
#[test]
fn all_commands_come_with_their_parameters() {
    let ask = |args: &[&str]| -> serde_json::Value {
        let (out, ..) = said(&tmds().args(args).output().expect("runs"));
        serde_json::from_str(&out).expect(&out)
    };
    let all = ask(&["commands", "--json"]);
    let all = all["commands"].as_array().expect("a list");
    assert!(all.len() > 60, "{}", all.len());
    for c in all {
        let is_whole = c["params"]["type"] == "object" && c["options"].is_object();
        assert!(is_whole && c["changes"].is_string(), "{c}");
    }
    let some = ask(&["commands", "gap", "--json"]);
    assert!(
        some["commands"]
            .as_array()
            .is_some_and(|c| !c.is_empty() && c.len() < 10)
    );
}

#[test]
fn a_script_stops_or_goes_on() {
    let room = Room::new("script");
    let script = "\u{feff}# A script\n\n{\"method\": \"playback.play\"}\n{\"method\": \"no.such\", \"id\": 7}\n{\"method\": \"sound.set\", \"params\": {\"volume\": 0.5}}\n";
    std::fs::write(room.0.join("s.jsonl"), script).expect("writes");
    let run = |more: &[&str]| {
        said(
            &tmds()
                .args(["run", "s.jsonl"])
                .args(more)
                .current_dir(&room.0)
                .output()
                .expect("runs"),
        )
    };
    let (out, err, code) = run(&[]);
    assert_eq!((out.lines().count(), code), (1, Some(9)), "{out}");
    assert!(
        out.starts_with("line 3: error") && err.contains("line 3"),
        "{out} {err}"
    );
    // On, with the code of the first error, and each answer with its method in its place.
    let (out, err, code) = run(&["--keep-going", "--json"]);
    let lines: Vec<serde_json::Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).expect(l))
        .collect();
    assert_eq!((lines.len(), code, err.as_str()), (3, Some(9), ""));
    assert_eq!(
        (&lines[1]["id"], &lines[1]["method"], &lines[1]["line"]),
        (&7.into(), &"no.such".into(), &4.into())
    );
    assert_eq!(lines[2]["result"]["volume"], 0.5);
}

/// It ends when its input does, and while it waits for the next line it answers what is there.
#[test]
fn a_program_talks_to_it() {
    let mut child = tmds()
        .arg("rpc")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("starts");
    let mut to = child.stdin.take().expect("a pipe");
    let mut from = BufReader::new(child.stdout.take().expect("a pipe"));
    for id in 1..4 {
        writeln!(
            to,
            r#"{{"jsonrpc":"2.0","id":{id},"method":"app.hello","params":{{"api":"0.1"}}}}"#
        )
        .expect("writes");
        let mut line = String::new();
        from.read_line(&mut line).expect("reads");
        let a: serde_json::Value = serde_json::from_str(&line).expect(&line);
        assert_eq!(
            (&a["id"], &a["result"]["studio"]),
            (&id.into(), &"own".into())
        );
    }
    drop(to);
    assert_eq!(child.wait().expect("ends").code(), Some(0));
}

/// Whoever reads the answers is gone: it does not wait for more.
#[test]
fn a_broken_pipe_ends_it() {
    let mut child = tmds()
        .arg("rpc")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("starts");
    drop(child.stdout.take());
    let mut to = child.stdin.take().expect("a pipe");
    let _ = writeln!(to, r#"{{"jsonrpc":"2.0","id":1,"method":"commands.list"}}"#);
    for _ in 0..600 {
        if let Some(status) = child.try_wait().expect("asks") {
            assert_eq!(status.code(), Some(0));
            let mut err = String::new();
            std::io::Read::read_to_string(&mut child.stderr.take().expect("a pipe"), &mut err)
                .expect("reads");
            assert_eq!(err, "");
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    child.kill().expect("ends");
    panic!("it waits for ever");
}

#[test]
fn an_assistants_client_talks_to_it() {
    let mut child = tmds()
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("starts");
    let mut to = child.stdin.take().expect("a pipe");
    let hello = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#;
    let told = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    let list = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    writeln!(to, "{hello}\n{told}\n{list}").expect("writes");
    drop(to);
    let (out, err, code) = said(&child.wait_with_output().expect("ends"));
    assert_eq!((out.lines().count(), code), (2, Some(0)), "{out}");
    assert!(
        err.contains("--game"),
        "it says why no track can be opened: {err}"
    );
}

/// The page has the fields that this version has, whoever has changed them.
#[test]
fn the_page_is_about_this_version() {
    for line in block("## 1. Drive a race with a script", "json")
        .lines()
        .filter(|l| !l.starts_with('#'))
    {
        let call: serde_json::Value = serde_json::from_str(line).expect(line);
        let method = call["method"].as_str().expect("a method");
        let page = said(
            &tmds()
                .args(["commands", method, "--json"])
                .output()
                .expect("runs"),
        )
        .0;
        let page: serde_json::Value = serde_json::from_str(&page).expect(method);
        for (name, _) in call["params"].as_object().into_iter().flatten() {
            assert!(
                page["params"]["properties"][name].is_object(),
                "{method} {name}"
            );
        }
    }
    let client: serde_json::Value =
        serde_json::from_str(&block("## 3. An AI assistant", "json")).expect("JSON");
    assert_eq!(client["mcpServers"]["tmds"]["args"][0], "mcp");
    assert!(PAGE.lines().filter(|l| l.starts_with("tmds ")).count() >= 4);
}

fn rom() -> String {
    std::env::var("TMDS_ROM").expect("set TMDS_ROM to the path of the ROM")
}

/// Every command on the page, as it is there, but for the game.
#[test]
#[ignore = "needs TMDS_ROM"]
fn the_examples_work_when_copied() {
    let room = Room::new("page");
    let in_room = |c: &mut Command| {
        said(
            &c.env("TMDS_GAME", rom())
                .current_dir(&room.0)
                .output()
                .expect("runs"),
        )
    };
    std::fs::write(
        room.0.join("first.jsonl"),
        block("## 1. Drive a race with a script", "json"),
    )
    .expect("writes");
    // The reader's own ghost, out of the app.
    let mine = "{\"method\": \"drive.start\"}\n{\"method\": \"drive.hold\", \"params\": {\"accelerate\": true}}\n{\"method\": \"drive.step\", \"params\": {\"steps\": 900}}\n{\"method\": \"drive.stop\", \"params\": {\"keep\": true}}\n{\"method\": \"ghosts.export\", \"params\": {\"ghost\": \"last\", \"to\": {\"path\": \"tables/mine.ghost\"}}}\n";
    std::fs::write(room.0.join("mine.jsonl"), mine).expect("writes");
    std::fs::create_dir(room.0.join("tables")).expect("a folder");
    let made = in_room(tmds().args([
        "run",
        "mine.jsonl",
        "--track",
        "Stadium B1",
        "--allow-write",
        "tables",
    ]));
    assert_eq!(made.2, Some(0), "{made:?}");
    std::fs::rename(room.0.join("tables/mine.ghost"), room.0.join("mine.ghost")).expect("moves");
    // Those that join the app are tried in `tmds-app`, which has one.
    let is_here = |l: &&str| l.starts_with("tmds ") && !l.contains(" --join");
    for line in PAGE.lines().filter(is_here) {
        let args: Vec<&str> = line.split_whitespace().skip(1).collect();
        let (out, err, code) = in_room(tmds().args(&args));
        assert_eq!((code, err.as_str()), (Some(0), ""), "{line}: {out}");
        assert!(!out.is_empty(), "{line}");
    }
    let ghost = |name: &str| {
        let file = room.0.join("ghosts").join(name);
        let (out, err, code) = said(
            &tmds()
                .arg("ghosts")
                .arg("check")
                .arg(rom())
                .arg(&file)
                .output()
                .expect("runs"),
        );
        assert_eq!(code, Some(0), "{name}: {out} {err}");
        out
    };
    ghost("first.ghost");
    let table = std::fs::read_to_string(room.0.join("tables/mine.csv")).expect("a table");
    assert!(table.contains("mine"), "by the file's name: {table}");
    // Python finds `tmds` where the page expects it: on the path.
    let own = Path::new(env!("CARGO_BIN_EXE_tmds"))
        .parent()
        .expect("a folder")
        .to_path_buf();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(std::iter::once(own).chain(std::env::split_paths(&path)))
        .expect("a path");
    std::fs::write(
        room.0.join("search.py"),
        block("## 2. Look for a faster line", "python"),
    )
    .expect("writes");
    let python = if cfg!(windows) { "python" } else { "python3" };
    // Without a game it says so, in a sentence.
    for game in [None, Some("no such file.nds")] {
        let mut c = Command::new(python);
        c.arg("search.py")
            .env("PATH", &path)
            .env_remove("TMDS_GAME");
        c.envs(game.map(|g| ("TMDS_GAME", g))).current_dir(&room.0);
        let (_, err, code) = said(&c.output().expect("runs"));
        assert!(
            code == Some(1) && !err.contains("Traceback") && !err.contains("ignored"),
            "{err}"
        );
        assert!(
            err.contains("TMDS_GAME") || err.contains("no such file.nds"),
            "{err}"
        );
    }
    let (out, err, code) = in_room(Command::new(python).arg("search.py").env("PATH", path));
    assert_eq!(code, Some(0), "{out} {err}");
    println!("{out}");
    let found = ghost("found.ghost");
    assert!(!found.contains("given up"), "{found}");
    // "With this seed it finds a drive that is faster than the gold medal."
    let last = out
        .lines()
        .find(|l| l.starts_with("finished: "))
        .expect(&out);
    let times: Vec<f64> = last
        .split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect();
    assert!(times.len() == 2 && times[0] < times[1], "{last}");
}

/// Ctrl+C or a power cut in the middle of writing: what is there is a whole file, the old one or the new one.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_killed_program_leaves_no_half_file() {
    let room = Room::new("killed");
    let file = room.0.join("ghosts/a.ghost");
    let is_there = || std::fs::metadata(&file).is_ok_and(|m| m.len() > 0);
    for i in 0..12 {
        let mut script = String::from(
            "{\"method\": \"drive.start\"}\n{\"method\": \"drive.hold\", \"params\": {\"accelerate\": true}}\n{\"method\": \"drive.step\", \"params\": {\"steps\": 2000}}\n{\"method\": \"drive.stop\", \"params\": {\"keep\": true}}\n",
        );
        let export = "{\"method\": \"ghosts.export\", \"params\": {\"ghost\": \"g1\", \"to\": {\"path\": \"ghosts/a.ghost\"}, \"overwrite\": true}}\n";
        script += &export.repeat(2000);
        std::fs::write(room.0.join("s.jsonl"), script).expect("writes");
        let args = [
            "run",
            "s.jsonl",
            "--track",
            "sta/practice/0",
            "--allow-write",
            "ghosts",
            "--allow-overwrite",
        ];
        let mut child = tmds()
            .args(args)
            .env("TMDS_GAME", rom())
            .current_dir(&room.0)
            .stdout(Stdio::null())
            .spawn()
            .expect("starts");
        // Until the first ghost is there as a whole, however long that takes on a busy computer: from then on one takes the place of the other. An empty file is
        // none: that is the one moment between taking the name and moving the first one there. And then for a moment that is another one each time.
        let since = std::time::Instant::now();
        while !is_there() {
            assert!(child.try_wait().expect("runs").is_none(), "it wrote none");
            assert!(since.elapsed() < Duration::from_secs(300), "it writes none");
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(3 + 7 * i));
        child.kill().expect("ends");
        child.wait().expect("ends");
        // Never is it half a ghost, and never none at all.
        assert!(is_there(), "round {i}: it is gone or empty");
        let check = tmds()
            .arg("ghosts")
            .arg("check")
            .arg(rom())
            .arg(&file)
            .output()
            .expect("runs");
        assert_eq!(check.status.code(), Some(0), "{}", said(&check).0);
        std::fs::remove_file(&file).expect("removes");
    }
}
