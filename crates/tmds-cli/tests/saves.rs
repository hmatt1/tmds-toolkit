//! The `tmds saves` commands as a visitor runs them, on save files written in the test with invented names: what they
//! print, their exit codes, and the marker test for privacy over everything on stdout and stderr
//! (`docs/formats/save.md` 8). The tests that place a track need the ROM: `TMDS_ROM=<rom> cargo test -p tmds-cli --test
//! saves -- --include-ignored`.

#[path = "../../tmds-core/tests/common/custom.rs"]
mod custom;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use custom::{
    AFTERWARDS, AUTHOR, HIDDEN, Image, Packed, Search, TABLES, TRACK, desmume_footer, flip, holds,
    marked, name, name_and_tail, named, search_all, slot_at,
};

/// In the path of every file here, as a visitor's name would be.
const FOLDER: &str = "FDQIXUVAJE";

/// A folder of its own for each test, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("{FOLDER}-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        Self(dir)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).expect("a temporary file");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Run {
    code: Option<i32>,
    out: String,
    err: String,
}

fn tmds(args: &[&str], files: &[&Path], rest: &[&str]) -> Run {
    let done = Command::new(env!("CARGO_BIN_EXE_tmds"))
        .arg("saves")
        .args(args)
        .args(files)
        .args(rest)
        .output()
        .expect("tmds runs");
    let text = |b: Vec<u8>| String::from_utf8(b).expect("UTF-8");
    Run {
        code: done.status.code(),
        out: text(done.stdout),
        err: text(done.stderr),
    }
}

fn show(file: &Path, rest: &[&str]) -> Run {
    tmds(&["show"], &[file], rest)
}

fn rom() -> PathBuf {
    std::env::var_os("TMDS_ROM")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .expect("TMDS_ROM is not set: this test needs the ROM; see docs/development.md")
}

/// Whether a text is one JSON value and nothing more (RFC 8259, but numbers are integers), keys not twice in an object.
/// The failure tells the place, not the text.
fn assert_json(text: &str) {
    let b = text.as_bytes();
    let end = json_value(b, 0);
    assert!(text[end..].trim().is_empty(), "text behind the JSON");
}

fn space(b: &[u8], mut at: usize) -> usize {
    while b.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    at
}

fn json_string(b: &[u8], at: usize) -> usize {
    assert!(b.get(at) == Some(&b'"'), "byte {at}: no string");
    let mut at = at + 1;
    loop {
        match b.get(at) {
            Some(b'"') => return at + 1,
            Some(b'\\') => match b.get(at + 1) {
                Some(b'"' | b'\\') => at += 2,
                Some(b'u') => {
                    let hex = &b[at + 2..at + 6];
                    assert!(hex.iter().all(u8::is_ascii_hexdigit), "byte {at}");
                    at += 6;
                }
                _ => panic!("byte {at}: bad escape"),
            },
            Some(c) if *c >= 0x20 => at += 1,
            _ => panic!("byte {at}: bad character"),
        }
    }
}

fn json_value(b: &[u8], at: usize) -> usize {
    let at = space(b, at);
    let end = match b.get(at) {
        Some(b'"') => json_string(b, at),
        Some(&open @ (b'[' | b'{')) => {
            let close = open + 2;
            let mut keys = Vec::new();
            let mut at = space(b, at + 1);
            if b.get(at) == Some(&close) {
                return space(b, at + 1);
            }
            loop {
                if open == b'{' {
                    let from = space(b, at);
                    at = json_string(b, from);
                    assert!(!keys.contains(&&b[from..at]), "byte {from}: a key twice");
                    keys.push(&b[from..at]);
                    at = space(b, at);
                    assert!(b.get(at) == Some(&b':'), "byte {at}: no colon");
                    at += 1;
                }
                at = json_value(b, at);
                match b.get(at) {
                    Some(b',') => at += 1,
                    Some(c) if *c == close => break at + 1,
                    _ => panic!("byte {at}: no comma or end"),
                }
            }
        }
        _ => {
            let len = b[at..]
                .iter()
                .take_while(|c| c.is_ascii_alphanumeric() || **c == b'-')
                .count();
            let word = std::str::from_utf8(&b[at..at + len]).unwrap();
            let number = word.parse::<i64>().is_ok_and(|n| n.to_string() == word);
            assert!(
                number || ["null", "true", "false"].contains(&word),
                "byte {at}: no value"
            );
            at + len
        }
    };
    space(b, end)
}

#[test]
fn show_lists_the_slots() {
    let dir = Folder::new("show");
    let mut i = Image::default();
    i.save(0, &Packed::race().pack());
    let unfinished = Packed {
        times: [0; 4],
        track_name: name("\"A\\B"),
        author_name: [0; 12],
        date: [0; 6],
        ..Packed::roads(127)
    };
    i.save(12, &unfinished.pack());
    let platform = Packed {
        platform: true,
        retries: [2, 3, 4, 5],
        environment: 2,
        ..Packed::race()
    };
    i.save(59, &platform.pack());
    flip(&mut i.bytes, slot_at(59, 1) + 20);
    let file = dir.file("a.sav", &i.build());

    let run = show(&file, &[]);
    assert_eq!((run.code, run.err.as_str()), (Some(0), ""));
    let lines: Vec<&str> = run.out.lines().collect();
    assert_eq!(lines[0], "A save of TrackMania DS (raw), 65536 bytes");
    assert_eq!(lines[1], "3 custom tracks");
    assert_eq!(lines.len(), 6);
    for (line, parts) in lines[3..].iter().zip([
        vec![
            "   0  INVENTED 1",
            "NOBODY",
            "race",
            "Stadium",
            "0:20.00",
            "2010-05-17 14:03",
            "  readable",
        ],
        vec![
            "  12  \"A\\B",
            "(no name)",
            "127",
            "none",
            "not set",
            "not finished it yet; its date is not set",
        ],
        vec![
            "  59  ",
            "platform",
            "Rally",
            "2 retries",
            "readable; read from the second copy",
        ],
    ]) {
        for p in parts {
            assert!(line.contains(p), "a line lacks {p:?}");
        }
    }

    let run = show(&file, &["--json"]);
    assert_eq!((run.code, run.err.as_str()), (Some(0), ""));
    assert_json(&run.out);
    assert!(!run.out.contains("track_name") && !run.out.contains("INVENTED"));
    for part in [
        "\"slot\": 12, \"problem\": null, \"copy_used\": 1",
        "\"slot\": 59, \"problem\": null, \"copy_used\": 2",
        "\"author_time_raw\": 81920",
        "\"author_time_raw\": null",
        "\"author_retries\": 2",
        "\"last_saved\": null",
        "\"damaged\": false, ",
        "\"track_list_problem\": null",
    ] {
        let flat = run.out.replace('\n', "");
        assert!(flat.contains(part), "no {part}");
    }
    let run = show(&file, &["--json", "--names"]);
    assert_json(&run.out);
    assert!(
        run.out
            .contains("\"track_name\": \"\\\"A\\\\B\", \"author_name\": \"\"")
    );
    // Names need the JSON option they belong to.
    assert_eq!(show(&file, &["--names"]).code, Some(2));

    // No tracks.
    let file = dir.file("b.dsv", &{
        let mut b = Image::default().build()[..0x2000].to_vec();
        b.extend(desmume_footer(0x2000, 0));
        b
    });
    let run = show(&file, &[]);
    assert_eq!(run.code, Some(0));
    assert_eq!(
        run.out,
        "A save of TrackMania DS (DeSmuME), 8192 bytes\nThis save has no custom tracks\n"
    );
    let run = show(&file, &["--json"]);
    assert_json(&run.out);
}

#[test]
fn damage_is_said_and_other_files_fail() {
    let dir = Folder::new("damage");
    let good = marked(&Packed::race());
    // A damaged profile: warned about, the tracks still listed.
    let mut b = good.clone();
    flip(&mut b, TABLES[0] + 9);
    let run = show(&dir.file("a.sav", &b), &[]);
    assert_eq!(run.code, Some(0));
    assert!(
        run.out
            .contains("Warning: This save is damaged. The game would reset it")
    );
    assert!(
        run.out
            .contains("9 of 10 tables are good. Not: profile 1 (damaged)")
    );
    assert!(run.out.contains("7 custom tracks"));
    for part in [
        "   6  damaged. The game would drop it",
        "its 71 bytes do not fit its 4 pieces, which need 66",
        "piece 4 (id 1) is at cell (40, 0, 0), outside the 20 × 20 × 20 grid",
        "the second copy holds something else",
    ] {
        assert!(run.out.contains(part), "no {part:?}");
    }
    // A damaged list: no tracks at all.
    let mut b = good.clone();
    flip(&mut b, TABLES[9] + 9);
    let file = dir.file("b.sav", &b);
    let run = show(&file, &[]);
    assert_eq!(run.code, Some(0));
    assert!(
        run.out
            .contains("No tracks can be shown: the list of tracks is damaged")
    );
    assert!(!run.out.contains(TRACK));
    let run = show(&file, &["--json"]);
    assert_json(&run.out);
    assert!(run.out.contains("\"damaged\": true"));
    // Cut in the first copies.
    let run = show(&dir.file("c.sav", &good[..slot_at(5, 1)]), &[]);
    assert_eq!(run.code, Some(0));
    assert!(
        run.out
            .contains("   5  missing: the file is cut off after 5868 of 65536 bytes")
    );

    // No saves: one sentence, exit code 1.
    for (bytes, says) in [
        (vec![0xFF; 0x10000], "this save is empty"),
        (good[1..].to_vec(), "this is not a save of TrackMania DS"),
        (b"NocashGbaBackupMediaSavDataFile\x1A".to_vec(), "no$gba"),
        (Vec::new(), "the save file has no bytes in it"),
    ] {
        let run = show(&dir.file("d.sav", &bytes), &["--json"]);
        assert_eq!((run.code, run.out.as_str()), (Some(1), ""));
        assert!(run.err.starts_with("error: ") && run.err.contains(says));
        assert_eq!(run.err.lines().count(), 1);
    }
    let run = show(&dir.0.join("nothing.sav"), &[]);
    assert_eq!(run.code, Some(1));
    assert!(run.err.starts_with("error: reading the save file: "));
}

#[test]
fn a_track_that_cannot_be_shown_is_an_error_before_the_rom_is_read() {
    let dir = Folder::new("refused");
    let save = dir.file("a.sav", &marked(&Packed::race()));
    let no_rom = dir.0.join("no.nds");
    for (slot, says) in [
        ("0", "error: slot 0: no track is saved here"),
        ("3", "error: slot 3: no track is saved here"),
        ("6", "error: slot 6: damaged. The game would drop it"),
        ("7", "error: slot 7: its 71 bytes do not fit"),
        ("8", "error: slot 8: piece 4 (id 1) is at cell"),
        ("1", "error: reading the ROM: "),
    ] {
        let run = tmds(&["track"], &[&no_rom, &save], &[slot]);
        assert_eq!((run.code, run.out.as_str()), (Some(1), ""));
        assert!(run.err.starts_with(says), "slot {slot}");
    }
    assert_eq!(tmds(&["track"], &[&no_rom, &save], &["60"]).code, Some(2));

    let packed = |p: &Packed| dir.file("t.bin", &p.pack());
    let run = |file: &Path, rest: &[&str]| tmds(&["packed"], &[&no_rom, file], rest);
    let no_time = packed(&Packed {
        time_of_day: 3,
        ..Packed::race()
    });
    let r = run(&no_time, &[]);
    assert_eq!(r.code, Some(1));
    assert!(
        r.err
            .contains("packed track: its time of day has the value 3")
    );
    assert!(
        r.err
            .contains("none of rise (sunrise), day and set (sunset)")
    );
    assert!(
        r.err
            .contains("(pick one with --time-of-day: rise, day or set)")
    );
    let r = run(&no_time, &["--time-of-day", "set"]);
    assert!(r.err.starts_with("error: reading the ROM: "));
    let r = run(&no_time, &["--time-of-day", "noon"]);
    assert_eq!(r.err, "error: --time-of-day is one of rise, day and set\n");
    let r = run(&dir.file("t.bin", &[7; 60]), &[]);
    assert!(
        r.err
            .starts_with("error: packed track: its 60 bytes do not fit")
    );
    let r = run(&save, &[]);
    assert!(
        r.err
            .contains("the packed track has 65536 bytes, more than the 496")
    );
}

/// Searches everything a command printed. Failures name the word and the command, not the output.
fn search(run: &Run, what: &str, names_allowed: bool) {
    assert!(!run.out.is_empty() || !run.err.is_empty(), "{what}: silent");
    static WORDS: OnceLock<Search> = OnceLock::new();
    let words = WORDS.get_or_init(search_all);
    for (part, text) in [("stdout", &run.out), ("stderr", &run.err)] {
        assert!(!holds(text, FOLDER), "{what}: the path on {part}");
        for k in words.find(text) {
            let place = HIDDEN.get(k).map_or("a name", |h| h.0);
            let allowed = k >= HIDDEN.len() && names_allowed && part == "stdout";
            assert!(allowed, "{what}: {place} on {part}");
        }
    }
}

/// The marker image and damaged forms of it.
fn marked_files(dir: &Folder, base: &Packed) -> Vec<PathBuf> {
    let good = marked(base);
    let mut files = vec![good.clone(), good[1..].to_vec(), good[..0x8900].to_vec()];
    files.push(good[..0x1200].to_vec());
    files.push(good[..0xC00].to_vec());
    for t in [0, 3, 8, 9] {
        let mut b = good.clone();
        flip(&mut b, TABLES[t] + 9);
        files.push(b);
    }
    for slot in [1, 2, 5] {
        let mut b = good.clone();
        flip(&mut b, slot_at(slot, 1) + 60);
        files.push(b.clone());
        flip(&mut b, slot_at(slot, 2) + 60);
        files.push(b);
    }
    let mut long = good.clone();
    long.extend(AFTERWARDS.repeat(9).as_bytes());
    files.push(long);
    let mut odd = good;
    odd.extend(desmume_footer(5, 0));
    files.push(odd);
    files
        .iter()
        .enumerate()
        .map(|(k, b)| dir.file(&format!("{k}.sav"), b))
        .collect()
}

#[test]
fn no_word_gets_out_without_a_rom() {
    let dir = Folder::new("markers");
    let files = marked_files(&dir, &Packed::race());
    let no_rom = dir.0.join("no.nds");
    let (mut runs, mut with_names) = (0, 0);
    for (k, file) in files.iter().enumerate() {
        let text = show(file, &[]);
        search(&text, &format!("show {k}"), true);
        search(&show(file, &["--json"]), &format!("show {k} --json"), false);
        let names = show(file, &["--json", "--names"]);
        search(&names, &format!("show {k} --json --names"), true);
        with_names += usize::from(holds(&text.out, TRACK) && holds(&names.out, AUTHOR));
        runs += 3;
        for slot in 0..9 {
            let run = tmds(&["track"], &[&no_rom, file], &[&slot.to_string(), "--json"]);
            assert_eq!(run.code, Some(1));
            search(&run, &format!("track {k} {slot}"), false);
            runs += 1;
        }
        // Not a packed track, whatever it is.
        let run = tmds(&["packed"], &[&no_rom, file], &[]);
        search(&run, &format!("packed {k}"), false);
        runs += 1;
    }
    // A save that is not there, a folder instead of one, and mistakes on the command line.
    for path in [dir.0.join("none.sav"), dir.0.clone()] {
        search(&show(&path, &[]), "show without a file", false);
        search(
            &tmds(&["track"], &[&path, &path], &["1"]),
            "track without files",
            false,
        );
        runs += 2;
    }
    assert_eq!((files.len(), runs), (17, 17 * 13 + 4));
    // All but the shifted file and the two without a list; the shortest has slots 1 and 2 only.
    assert_eq!(with_names, 14);
}

/// clap repeats an argument it did not expect. Here that can be a path with the visitor's name in it.
#[test]
fn mistyped_commands_do_not_repeat_paths() {
    let dir = Folder::new("mistakes");
    let save = dir.file(&format!("{FOLDER}.sav"), &marked(&Packed::race()));
    let path = save.to_str().expect("a path in UTF-8");
    let (json, option) = (format!("--json={path}"), format!("--{path}"));
    for (args, says) in [
        // The two of the review: a ROM too many, and slot and save swapped.
        (vec!["show", path, path], "an argument too many"),
        (
            vec!["track", path, "1", path],
            "a value does not fit: <SLOT>",
        ),
        (vec!["track", path, path, "1", path], "an argument too many"),
        (
            vec!["track", path, path, "60"],
            "a value does not fit: <SLOT>",
        ),
        (vec!["track", path, path], "something is missing: <SLOT>"),
        (vec!["packed", path], "something is missing: <FILE>"),
        (vec!["packed", path, path, path], "an argument too many"),
        (vec!["show"], "something is missing: <SAVE>"),
        (
            vec!["show", path, "--names"],
            "something is missing: --json",
        ),
        (vec!["show", path, json.as_str()], "error: "),
        (vec!["show", path, option.as_str()], "an unknown one"),
        (vec![path], "there is no such command"),
        (vec![path, "show"], "there is no such command"),
    ] {
        let run = tmds(&args, &[], &[]);
        assert_eq!((run.code, run.out.as_str()), (Some(2), ""), "{says}");
        assert!(
            run.err.starts_with("error: ") && run.err.contains(says),
            "{says}"
        );
        assert!(run.err.contains("tmds saves track <ROM> <SAVE> <SLOT>"));
        assert!(!run.err.contains(".sav"), "{says}");
        search(&run, says, false);
    }
    // An option's value is checked by the command itself.
    let run = tmds(&["track", path, path, "1", "--time-of-day", path], &[], &[]);
    assert_eq!(run.code, Some(1));
    search(&run, "--time-of-day", false);
    // Help still works, everywhere.
    for (args, code) in [
        (vec!["--help"], 0),
        (vec!["-h"], 0),
        (vec!["help", "track"], 0),
        (vec!["show", "--help"], 0),
        (vec!["track", path, "--help"], 0),
        (vec![], 2),
    ] {
        let run = tmds(&args, &[], &[]);
        assert_eq!(run.code, Some(code));
        let text = if code == 0 { &run.out } else { &run.err };
        assert!(text.contains("Usage: "));
        search(&run, "help", false);
    }
}

/// The ROM's error quotes the header and the SHA-1 of what it was given, which can be a save.
#[test]
fn a_save_in_the_roms_place_is_not_quoted() {
    let dir = Folder::new("swapped");
    let save = dir.file("a.sav", &marked(&Packed::race()));
    let packed = dir.file(
        "t.bin",
        &named(&Packed::race(), name(TRACK), name(AUTHOR)).pack(),
    );
    for run in [
        tmds(&["track"], &[&save, &save], &["1"]),
        tmds(&["packed"], &[&packed, &packed], &[]),
        tmds(&["packed"], &[&save, &packed], &["--json", "--names"]),
    ] {
        assert_eq!((run.code, run.out.as_str()), (Some(1), ""));
        let want =
            "error: the file given as the ROM is not the supported one, TrackMania DS (USA)\n";
        assert_eq!(run.err, want);
        search(&run, "a save as the ROM", false);
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn tracks_are_shown_and_no_word_gets_out() {
    let rom = rom();
    let dir = Folder::new("rom");
    // Real blocks of the first environment, so that the tracks can be placed.
    let (base, rally_start) = {
        let data = std::fs::read(&rom).expect("reading TMDS_ROM");
        let rom = tmds_core::rom::Rom::open(&data).expect("the supported ROM");
        let vfs = tmds_core::vfs::Vfs::from_rom(&rom).expect("VFS");
        let catalog = tmds_core::pieces::Catalog::from_rom(&rom, &vfs).expect("catalog");
        let roles = &catalog.envs[0].roles;
        let first = |s: &std::collections::BTreeSet<u8>| *s.first().expect("a block");
        let base = Packed {
            pieces: vec![
                [first(&roles.start), 0, 10, 0, 4],
                [first(&roles.checkpoint), 0, 10, 0, 9],
                [first(&roles.finish), 0, 10, 0, 14],
            ],
            ..Packed::race()
        };
        (base, first(&catalog.envs[2].roles.start))
    };
    let track = |file: &Path, slot: u8, rest: &[&str]| {
        let slot = slot.to_string();
        let mut args = vec![slot.as_str()];
        args.extend(rest);
        tmds(&["track"], &[&rom, file], &args)
    };
    let (mut shown, mut refused) = (0, 0);
    let files = marked_files(&dir, &base);
    // The good one, one cut off, one with a damaged list, one whose slot 1 is read from the second copy, and one with a
    // footer that does not fit.
    for k in [0, 3, 8, 9, 16] {
        let file = &files[k];
        for slot in 1..9 {
            for (rest, names) in [
                (&[][..], true),
                (&["--json"], false),
                (&["--json", "--names"], true),
            ] {
                let run = track(file, slot, rest);
                search(&run, &format!("track {k} {slot} {rest:?}"), names);
                if run.code == Some(0) {
                    shown += 1;
                    // What the slot has to tell: in the text and in the JSON.
                    let second = run
                        .out
                        .contains("read from the second copy, the first is damaged");
                    assert_eq!(second, k == 9 && slot == 1);
                    let differ = run.out.contains("the second copy holds something else");
                    assert_eq!(differ, k != 3 && slot == 4, "file {k} slot {slot}");
                    if rest.is_empty() {
                        assert!(run.out.contains(&format!("slot {slot}: T")));
                        assert!(run.out.contains("Pieces: 3 "));
                        assert!(run.out.contains("and the author has finished it"));
                        assert!(!run.out.contains("Before it can be raced"));
                    } else {
                        assert_json(&run.out);
                        assert!(run.out.contains("\"missing\": [],"));
                        assert!(run.out.contains("\"slot_notes\": ["));
                    }
                } else {
                    assert_eq!((run.code, run.out.as_str()), (Some(1), ""));
                    refused += 1;
                }
            }
        }
    }
    assert_eq!(shown + refused, 5 * 8 * 3);
    // Slots 1, 2, 4 and 5 are good in the good file.
    assert!(shown >= 30, "{shown} shown");

    // A bare packed track: unfinished, with tails, at another time of day.
    let bare = Packed {
        times: [0; 4],
        pieces: base.pieces[..2].to_vec(),
        time_of_day: 3,
        ..named(
            &base,
            name_and_tail("T", "TAILTRACKS"),
            name_and_tail("A", "TAILAUTHOR"),
        )
    };
    let file = dir.file("t.bin", &bare.pack());
    let packed = |rest: &[&str]| tmds(&["packed"], &[&rom, &file], rest);
    for (rest, names) in [
        (vec!["--time-of-day", "set"], true),
        (vec!["--time-of-day", "set", "--json"], false),
        (vec!["--time-of-day", "set", "--json", "--names"], true),
    ] {
        let run = packed(&rest);
        assert_eq!(run.code, Some(0));
        search(&run, "packed", names);
        assert!(run.out.contains("No finish"));
        assert_eq!(
            rest.len() == 2,
            run.out.contains("Before it can be raced to the end:")
        );
        assert!(
            run.out
                .contains("The author has not finished this track yet")
        );
        assert!(rest.len() == 2 || run.out.contains("\"shown_time_of_day\": \"set\""));
    }
    search(&packed(&[]), "packed", false);

    // In Rally the race puts a piece 57 first. The start keeps the number it is stored under, as in the list of pieces.
    let rally = Packed {
        environment: 2,
        pieces: vec![[rally_start, 0, 5, 0, 5], [57, 0, 15, 0, 15]],
        ..base
    };
    let file = dir.file("r.bin", &rally.pack());
    let run = tmds(&["packed"], &[&rom, &file], &[]);
    assert_eq!(run.code, Some(0));
    assert!(run.out.contains("Start: piece 0, car at"));
    let run = tmds(&["packed"], &[&rom, &file], &["--json"]);
    assert!(run.out.contains("\"start\": {\"stored_index\": 0, "));
    assert!(
        run.out
            .contains("\"pieces\": [\n  {\"stored_index\": 1, \"id\": 57,")
    );
    println!("saves track: {shown} shown, {refused} refused; no hidden word printed");
}
