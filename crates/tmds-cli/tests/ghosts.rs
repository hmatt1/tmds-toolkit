//! `tmds ghosts drive` and `check` as a visitor runs them: what they print, their exit codes, and what is in the files. They need the
//! ROM: `TMDS_ROM=<rom> cargo test -p tmds-cli --test ghosts -- --include-ignored`.

#[path = "../../tmds-core/tests/common/custom.rs"]
mod custom;

use std::path::{Path, PathBuf};
use std::process::Command;

struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("tmds-QXVISITOR-{test}-{}", std::process::id()));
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

fn rom() -> PathBuf {
    std::env::var_os("TMDS_ROM")
        .filter(|v| !v.is_empty())
        .expect("TMDS_ROM is not set: this test needs the ROM")
        .into()
}

/// Exit code, stdout, stderr.
fn tmds(command: &str, args: &[&Path], rest: &[&str]) -> (i32, String, String) {
    let done = Command::new(env!("CARGO_BIN_EXE_tmds"))
        .args(["ghosts", command])
        .arg(rom())
        .args(args)
        .args(rest)
        .output()
        .expect("tmds runs");
    let text = |b: Vec<u8>| String::from_utf8(b).expect("UTF-8");
    (
        done.status.code().unwrap(),
        text(done.stdout),
        text(done.stderr),
    )
}

/// The drive to the finish that was played in the real game: `tools/emulator-trace/cases`. The file says itself that it begins inside the
/// countdown.
fn rally() -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/emulator-trace/cases/rally-finish.txt"
    );
    std::fs::read_to_string(path).expect("the button file")
}

/// `"key": value` of our flat JSON.
fn value(json: &str, key: &str) -> String {
    let start = json
        .find(&format!("\"{key}\": "))
        .unwrap_or_else(|| panic!("no {key} in {json}"));
    let rest = &json[start + key.len() + 4..];
    let end = rest.find([',', '\n', '}']).unwrap();
    rest[..end].trim_matches('"').to_owned()
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_new_ghost_from_buttons_to_the_check() {
    let f = Folder::new("drive");
    let list = f.file("buttons.txt", rally().as_bytes());
    let out = f.0.join("new.bin");
    let track = Path::new("ral/easy/1");
    let o = out.to_str().unwrap();
    let all = [
        "-o",
        o,
        "--driver",
        "Jo \"Speedy\"",
        "--skin",
        "4",
        "--date",
        "2026-12-23",
    ];
    let (code, text, err) = tmds("drive", &[track, &list], &all);
    assert_eq!((code, &err[..]), (0, ""), "{text}");
    // The real game's time: 28.797 s with the low bits cleared.
    assert!(text.contains("Finish:     0:28.80 (117980 raw)"), "{text}");
    assert!(text.contains("the race is over after update"), "{text}");
    assert!(text.contains("begins at update 19"), "{text}");
    let (code, text, _) = tmds("check", &[&out], &[]);
    assert_eq!(code, 0, "{text}");
    for part in [
        "Track:      ral/easy/1, race",
        "skin 4",
        "driven on 2026-12-23 (UTC)",
        "there is a name in the file; --names shows it",
        "Check:      the same",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
    // Names only when asked for.
    assert!(!text.contains("Speedy"), "{text}");
    let (_, text, _) = tmds("check", &[&out], &["--names"]);
    assert!(text.contains("Driver:     Jo \"Speedy\""), "{text}");
    let (_, json, _) = tmds("check", &[&out], &["--json"]);
    assert_eq!(
        (value(&json, "check"), value(&json, "reason")),
        ("same".into(), "null".into())
    );
    assert_eq!(
        (value(&json, "has_driver_name"), value(&json, "date_utc")),
        ("true".into(), "2026-12-23".into())
    );
    assert!(!json.contains("Speedy"), "{json}");
    let (_, json, _) = tmds("check", &[&out], &["--json", "--names"]);
    assert!(json.contains("Jo \\\"Speedy\\\""), "{json}");
    // Nothing of this computer is in the file, and the same command gives the same file.
    let bytes = std::fs::read(&out).unwrap();
    assert!(!bytes.windows(9).any(|w| w == b"QXVISITOR"));
    let (code, _, err) = tmds("drive", &[track, &list], &["-o", o]);
    assert!(code != 0 && err.contains("--force"), "{err}");
    assert_eq!(std::fs::read(&out).unwrap(), bytes, "it was written over");
    let again = f.0.join("again.bin");
    let mut same = all;
    same[1] = again.to_str().unwrap();
    tmds("drive", &[track, &list], &same);
    assert_eq!(std::fs::read(&again).unwrap(), bytes);
}

/// The list of a real drive without the line that says where it begins: the command says what may be wrong.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_list_of_the_emulator_tool_is_recognised() {
    let f = Folder::new("list");
    let bare = rally().replace("# begins at update 19\n", "");
    let list = f.file("bare.txt", bare.as_bytes());
    let out = f.0.join("x.bin");
    let track = Path::new("ral/easy/1");
    let o = ["-o", out.to_str().unwrap(), "--force"];
    let (_, text, _) = tmds("drive", &[track, &list], &o);
    assert!(
        text.contains("given up") && text.contains("try --from 19 or --from 17"),
        "{text}"
    );
    let (_, text, _) = tmds(
        "drive",
        &[track, &list],
        &[&o[..], &["--from", "19"]].concat(),
    );
    assert!(
        text.contains("0:28.80") && !text.contains("try --from"),
        "{text}"
    );
    let (_, text, _) = tmds("drive", &[Path::new("ral/easy/2"), &list], &o);
    assert!(text.contains("made for ral/easy/1"), "{text}");
    let (code, _, err) = tmds(
        "drive",
        &[track, &list],
        &[&o[..], &["--from", "182"]].concat(),
    );
    assert!(code != 0 && err.contains("0 to 181"), "{err}");
    // From the "go", nothing is pressed in the last update of the countdown: a turn does not begin early.
    let turn = f.file("turn.txt", b"a+left:300");
    let (code, ..) = tmds("drive", &[track, &turn], &[&o[..], &["--from-go"]].concat());
    assert_eq!(code, 0);
    let bytes = std::fs::read(&out).unwrap();
    let g = tmds_core::ghosts::Ghost::decode(&bytes).unwrap();
    let tmds_sim::ghost::Extra::Good(b) = tmds_sim::ghost::read_extra(&bytes, &g) else {
        panic!("no block");
    };
    assert_eq!(b.buttons.iter().take_while(|b| b.0 == 0).count(), 181);
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_wrong_is_said() {
    let f = Folder::new("wrong");
    let list = f.file("buttons.txt", b"a:300 a+left:20 a:100");
    let out = f.0.join("x.bin");
    let o = ["-o", out.to_str().unwrap()];
    let track = Path::new("sta/practice/0");
    for (text, part) in [
        ("a:100", "--from-go"),
        ("a:400 x:1 a:50", "put the car back to the start"),
        ("a:3 left+right:2", "never sees both"),
    ] {
        let bad = f.file("bad.txt", text.as_bytes());
        let (code, _, err) = tmds("drive", &[track, &bad], &o);
        assert!(code != 0 && err.contains(part), "{text:?}: {err}");
        assert!(!out.exists());
    }
    let (code, _, err) = tmds(
        "drive",
        &[track, &list],
        &[&o[..], &["--include-track"]].concat(),
    );
    assert!(code != 0 && err.contains("your own tracks"), "{err}");
    let (code, text, err) = tmds("drive", &[track, &list], &o);
    assert_eq!(code, 0, "{err}");
    assert!(text.contains("given up"), "{text}");
    let good = std::fs::read(&out).unwrap();
    let flipped = |at: usize| {
        let mut bytes = good.clone();
        bytes[at] ^= 0x40;
        bytes
    };
    let dos: Vec<u8> = good
        .iter()
        .flat_map(|&b| {
            if b == b'\n' {
                vec![b'\r', b'\n']
            } else {
                vec![b]
            }
        })
        .collect();
    let as_text = String::from_utf8_lossy(&good).into_owned().into_bytes();
    // Without our block it is an ordinary ghost.
    let g = tmds_core::ghosts::Ghost::decode(&good).unwrap();
    let plain = good[..g.stream_offset() + g.stream_len()].to_vec();
    // Every answer, in words, in JSON and as an exit code.
    for (bytes, code, check, reason, words) in [
        (good.clone(), 0, "same", "null", "the same"),
        (
            flipped(good.len() - 40),
            1,
            "damaged",
            "block",
            "damaged (its check value)",
        ),
        (
            flipped(900),
            1,
            "damaged",
            "block",
            "damaged (the recording in front",
        ),
        (
            dos,
            1,
            "damaged",
            "text_transfer",
            "damaged by a text transfer",
        ),
        (
            as_text,
            1,
            "damaged",
            "text_transfer",
            "damaged by a text transfer",
        ),
        (
            b"no ghost at all".to_vec(),
            1,
            "damaged",
            "not_a_ghost",
            "not a ghost file",
        ),
        (
            plain,
            3,
            "not_checked",
            "no_buttons",
            "It can be watched, not checked",
        ),
    ] {
        let file = f.file("some.bin", &bytes);
        let (c, text, err) = tmds("check", &[&file], &[]);
        assert!(
            c == code && text.contains(words) && err.is_empty(),
            "{reason}: {c} {text} {err}"
        );
        let (c, json, _) = tmds("check", &[&file], &["--json"]);
        assert_eq!(
            (c, value(&json, "check"), value(&json, "reason")),
            (code, check.into(), reason.into()),
            "{json}"
        );
        assert!(json.contains("\"message\": \""), "{json}");
    }
}

/// An own track: a race of the game with one road more, so that it is none of the game's. Its name must not appear anywhere.
#[test]
#[ignore = "needs TMDS_ROM"]
fn own_tracks_are_driven_and_found_again() {
    let f = Folder::new("own");
    let data = std::fs::read(rom()).unwrap();
    let rom = tmds_core::rom::Rom::open(&data).unwrap();
    let vfs = tmds_core::vfs::Vfs::from_rom(&rom).unwrap();
    let tracks = tmds_core::tracks::TrackLibrary::from_rom(&rom, &vfs).unwrap();
    let source = tmds_core::tracks::TrackSource::parse("sta/practice/0").unwrap();
    let table = tracks
        .load(&vfs, &source, Default::default())
        .unwrap()
        .table;
    let mut own = custom::Packed {
        track_name: custom::name("QXSECRET"),
        author_name: custom::name("QXAUTHOR"),
        laps: table.lap_count,
        environment: 0,
        pieces: table
            .pieces
            .iter()
            .map(|p| [p.id, p.rotation, p.cell[0], p.cell[1], p.cell[2]])
            .collect(),
        ..custom::Packed::race()
    };
    let same_as_the_games = f.file("same.trk", &own.pack());
    own.pieces.push([1, 0, 0, 0, 0]);
    let packed = f.file("own.trk", &own.pack());
    let mut image = custom::Image::default();
    image.save(7, &own.pack());
    let save = f.file("some.sav", &image.build());
    let save = save.to_str().unwrap();
    let list = f.file("buttons.txt", b"a:300");
    let out = f.0.join("own.bin");
    let o = ["-o", out.to_str().unwrap(), "--force", "--from-go"];
    let hidden = |text: &str| {
        for secret in ["QXSECRET", "QXAUTHOR", "QXVISITOR"] {
            assert!(
                !text.replace(out.to_str().unwrap(), "").contains(secret),
                "{text}"
            );
        }
    };
    // From the save.
    let (code, text, err) = tmds(
        "drive",
        &[Path::new("7"), &list],
        &[&o[..], &["--save", save]].concat(),
    );
    assert_eq!((code, &err[..]), (0, ""), "{text}");
    hidden(&text);
    let from_save = std::fs::read(&out).unwrap();
    // Without the track there is nothing to check with; with the save, or the packed file, there is.
    let (code, json, _) = tmds("check", &[&out], &["--json"]);
    assert_eq!(
        (code, value(&json, "check"), value(&json, "reason")),
        (3, "not_checked".into(), "no_track".into())
    );
    let p = packed.to_str().unwrap();
    for (with, name) in [
        (["--save", save], "slot 7"),
        (["--packed", p], "packed track"),
    ] {
        let (code, text, _) = tmds("check", &[&out], &with);
        assert!(
            code == 0 && text.contains(&format!("Track:      {name}, race")),
            "{text}"
        );
        hidden(&text);
    }
    // The packed file gives the same ghost.
    let (code, ..) = tmds(
        "drive",
        &[&packed, &list],
        &[&o[..], &["--packed"]].concat(),
    );
    assert_eq!((code, std::fs::read(&out).unwrap()), (0, from_save.clone()));
    // With the track in it, the file is enough.
    let (code, text, _) = tmds(
        "drive",
        &[&packed, &list],
        &[&o[..], &["--packed", "--include-track"]].concat(),
    );
    assert!(
        code == 0 && text.contains("its layout is in the file"),
        "{text}"
    );
    let (code, text, _) = tmds("check", &[&out], &[]);
    assert!(
        code == 0 && text.contains("own track, in the file"),
        "{text}"
    );
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.len() > from_save.len() && !bytes.windows(2).any(|w| w == b"QX"));
    // A copy of one of the game's tracks is recognised, and not put into a file.
    let (_, text, _) = tmds(
        "drive",
        &[&same_as_the_games, &list],
        &[&o[..], &["--packed", "--include-track"]].concat(),
    );
    assert!(text.contains("the game's own sta/practice/0"), "{text}");
    let (code, text, _) = tmds("check", &[&out], &[]);
    assert!(
        code == 0 && text.contains("Track:      sta/practice/0"),
        "{text}"
    );
    // Messages do not repeat a save's path.
    for args in [&["--save", save][..], &["--save", "QXVISITOR/none.sav"]] {
        let (code, _, err) = tmds("drive", &[Path::new("61"), &list], &[&o[..], args].concat());
        assert!(code != 0 && !err.contains("QXVISITOR"), "{err}");
    }
}
