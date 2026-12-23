//! `tmds ghosts drive` and `check` as a visitor runs them: what they print, their exit codes, and what is in the files. They need the
//! ROM: `TMDS_ROM=<rom> cargo test -p tmds-cli --test ghosts -- --include-ignored`.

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

/// The drive to the finish that was played in the real game: `tools/emulator-trace/cases`. Its list begins 19 updates into the
/// countdown.
fn rally() -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/emulator-trace/cases/rally-finish.txt"
    );
    let list = std::fs::read_to_string(path).expect("the button file");
    format!("-:19\n{list}")
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_new_ghost_from_buttons_to_the_check() {
    let f = Folder::new("drive");
    let list = f.file("buttons.txt", rally().as_bytes());
    let out = f.0.join("new.bin");
    let track = Path::new("ral/easy/1");
    let o = out.to_str().unwrap();
    let (code, text, err) = tmds(
        "drive",
        &[track, &list],
        &["-o", o, "--driver", "Jo \"Speedy\"", "--skin", "4"],
    );
    assert_eq!((code, &err[..]), (0, ""), "{text}");
    // The real game's time: 28.797 s with the low bits cleared.
    assert!(text.contains("Finish:     0:28.80 (117980 raw)"), "{text}");
    assert!(text.contains("the race is over after update"), "{text}");
    let (code, text, _) = tmds("check", &[&out], &[]);
    assert_eq!(code, 0, "{text}");
    for part in [
        "Track:      ral/easy/1, race",
        "skin 4",
        "Jo \"Speedy\"",
        "Check:      the same",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
    // Names only when asked for.
    let (_, json, _) = tmds("check", &[&out], &["--json"]);
    assert!(
        json.contains("\"check\": \"same\"") && json.contains("\"has_driver_name\": true"),
        "{json}"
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
    tmds(
        "drive",
        &[track, &list],
        &[
            "-o",
            again.to_str().unwrap(),
            "--driver",
            "Jo \"Speedy\"",
            "--skin",
            "4",
        ],
    );
    assert_eq!(std::fs::read(&again).unwrap(), bytes);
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
    let (code, text, err) = tmds("drive", &[track, &list], &o);
    assert_eq!(code, 0, "{err}");
    assert!(text.contains("given up"), "{text}");
    let good = std::fs::read(&out).unwrap();
    for (at, part) in [
        (good.len() - 40, "damaged (its check value)"),
        (900, "damaged (the recording in front"),
    ] {
        let mut bytes = good.clone();
        bytes[at] ^= 0x40;
        let (code, text, _) = tmds("check", &[&f.file("damaged.bin", &bytes)], &[]);
        assert!(code == 1 && text.contains(part), "{text}");
    }
    // Without our block it is an ordinary ghost.
    let g = tmds_core::ghosts::Ghost::decode(&good).unwrap();
    let plain = &good[..g.stream_offset() + g.stream_len()];
    let (code, text, _) = tmds("check", &[&f.file("plain.bin", plain)], &[]);
    assert!(
        code == 0 && text.contains("It can be watched, not checked"),
        "{text}"
    );
}
