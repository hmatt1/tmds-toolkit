//! `tmds models export` as somebody calls it. What is in the files: `crates/tmds-models/tests/game.rs`.

use std::path::PathBuf;
use std::process::{Command, Output};

fn models(what: &str, args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tmds"));
    c.args(["models", what]).args(args);
    c.output().expect("tmds runs")
}

fn export(args: &[&str]) -> Output {
    models("export", args)
}

fn error(o: &Output) -> String {
    assert!(!o.status.success());
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// What is wrong is said before the game is even looked for.
#[test]
fn mistakes_are_said_first() {
    let end = export(&["no.nds", "sta/0x07", "a.blend"]);
    assert!(error(&end).contains(".glb"));
    let what = error(&export(&["no.nds", "sta", "a.glb"]));
    assert!(what.contains("a block like sta/0x07"), "{what}");
    let time = export(&["no.nds", "sta/easy/0", "a.glb", "--time-of-day", "noon"]);
    assert!(error(&time).contains("rise, day and set"));
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_and_a_track_are_written_and_nothing_is_replaced_unasked() {
    let rom = std::env::var("TMDS_ROM").expect("TMDS_ROM is not set: see docs/development.md");
    let dir = std::env::temp_dir().join(format!("tmds-models-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let file: PathBuf = dir.join("a.glb");
    let to = file.to_str().expect("a path");
    let done = export(&[&rom, "sta/0x07", to, "--collision"]);
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    let said = String::from_utf8_lossy(&done.stdout).into_owned();
    assert!(said.starts_with("wrote FinishDonut: "), "{said}");
    let first = std::fs::read(&file).expect("there");
    assert!(first.starts_with(b"glTF"));
    // It needs no game to say what it is.
    let said = models("check", &[to]);
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    for line in [
        "Saved by this toolkit, and not changed since: sta/0x07",
        "260 triangles, 1 objects, 11 pictures",
        "What is driven on: ",
        "On a DS: At most 13 % of the 2048",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
    let half = dir.join("half.glb");
    std::fs::write(&half, &first[..first.len() / 2]).expect("written");
    let why = error(&models("check", &[half.to_str().expect("a path")]));
    assert!(why.contains("can't be opened: it is cut off"), "{why}");
    let again = error(&export(&[&rom, "sta/easy/0", to]));
    assert!(again.contains("--force"), "{again}");
    assert_eq!(std::fs::read(&file).expect("there"), first);
    let done = export(&[&rom, "Stadium B1", to, "--force", "--time-of-day", "day"]);
    assert!(done.status.success());
    assert!(String::from_utf8_lossy(&done.stdout).starts_with("wrote Stadium B1: "));
    assert_ne!(std::fs::read(&file).expect("there"), first);
    let car = error(&export(&[&rom, "rally/3", to, "--force", "--collision"]));
    assert!(car.contains("only blocks and tracks"), "{car}");
    std::fs::remove_dir_all(&dir).expect("gone");
}
