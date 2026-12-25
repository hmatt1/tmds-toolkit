//! `tmds blocks add-to-game --like`, as a visitor runs it: `TMDS_ROM=<rom> cargo test -p tmds-cli --test add_to_game -- --include-ignored`.

use std::path::{Path, PathBuf};
use std::process::Command;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("tmds-add-to-game-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        Self(dir)
    }
    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().expect("a path").to_owned()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Exit code, and all that was said.
fn tmds(args: &[&str]) -> (i32, String) {
    let done = Command::new(env!("CARGO_BIN_EXE_tmds"))
        .args(args)
        .output()
        .expect("tmds runs");
    let text = [done.stdout, done.stderr].concat();
    (
        done.status.code().unwrap(),
        String::from_utf8(text).expect("UTF-8"),
    )
}

/// As long as it is not offered nobody finds it by chance.
#[test]
fn it_is_not_offered_yet() {
    let (code, text) = tmds(&["blocks", "--help"]);
    assert!(
        code == 0 && text.contains("into-game") && !text.contains("add-to-game"),
        "{text}"
    );
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_copy_like_an_old_one_keeps_the_numbers() {
    let rom = std::env::var("TMDS_ROM").ok().filter(|v| !v.is_empty());
    let rom = rom.expect("TMDS_ROM is not set: this test needs the ROM");
    let f = Folder::new();
    let made = |name: &str, high: f64, more: &[&str]| {
        let shapes = format!(
            r#"{{"stands_for": "sta/0x02", "name": "{name}", "unit": "m", "ground": {{"corners": [[-16, 0, -16], [-16, 0, 16], [16, {high}, 0]], "triangles": [[0, 1, 2, 0]]}}}}"#
        );
        std::fs::write(f.path("x.json"), shapes).unwrap();
        let out = f.path(&format!("{name}{high}.tmdsblock"));
        let (code, text) = tmds(
            &[
                &[
                    "blocks",
                    "make",
                    &f.path("x.json"),
                    "--game",
                    &rom,
                    "-o",
                    &out,
                ],
                more,
            ]
            .concat(),
        );
        assert_eq!(code, 0, "{text}");
        out
    };
    let add = |args: &[&str]| tmds(&[&["blocks", "add-to-game", "--game", &rom], args].concat());
    let (hill, dip) = (made("Hill", 1.0, &[]), made("Dip", 2.0, &[]));
    let (one, two) = (f.path("one.nds"), f.path("two.nds"));
    let (code, text) = add(&[&hill, &dip]);
    assert!(
        code == 0 && text.contains("Nothing was written") && text.contains("give it with --like"),
        "{text}"
    );
    let number = |text: &str, name: &str| -> String {
        let line = text
            .lines()
            .find(|l| l.contains(&format!(": {name}, version")));
        line.unwrap_or_else(|| panic!("{name}: {text}"))
            .trim()
            .split(':')
            .next()
            .unwrap()
            .to_owned()
    };
    let (code, first) = add(&[&hill, &dip, "-o", &one]);
    assert!(
        code == 0 && first.contains("Keep it: the next copy needs it"),
        "{first}"
    );

    // Like it, without the dip, with a new version of the hill whose shape is another, and with one more.
    let higher = made("Hill", 3.0, &["--new-version-of", &hill]);
    let bump = made("Bump", 1.5, &[]);
    let old = std::fs::read(&one).unwrap();
    let (code, then) = add(&[&bump, &higher, "--like", &one, "-o", &two]);
    assert_eq!(code, 0, "{then}");
    assert_eq!(number(&then, "Hill"), number(&first, "Hill"));
    assert_ne!(number(&then, "Bump"), number(&first, "Dip"));
    for part in [
        "(as in the old copy)",
        "Its shape is not that of version 1",
        "(new)",
        "MISSING",
        "never given to other blocks",
        "Never put such a save into your real game",
        "in the save of the old copy",
    ] {
        assert!(then.contains(part), "no {part:?} in {then}");
    }
    assert_eq!(
        number(&then[then.find("MISSING").unwrap()..], "Dip"),
        number(&first, "Dip")
    );
    assert!(!then.contains("give it with --like"), "{then}");
    assert!(
        std::fs::read(&one).unwrap() == old,
        "the old copy is only read"
    );
    // Back again.
    let (_, back) = add(&[&dip, "--like", &two]);
    assert_eq!(number(&back, "Dip"), number(&first, "Dip"));
    assert!(back.contains("its number from before"), "{back}");

    // A copy with replaced blocks: said, since nothing in the game does.
    let instead = f.path("instead.nds");
    assert_eq!(
        tmds(&["blocks", "into-game", &hill, "--game", &rom, "-o", &instead]).0,
        0
    );
    let (code, text) = add(&[&dip, "--like", &instead]);
    assert!(
        code == 0 && text.contains("were replaced: sta/0x02"),
        "{text}"
    );

    for (args, why) in [
        (&[&hill[..], "--like", &rom][..], "this is the game itself"),
        (&[&hill, &hill], "Hill is there twice"),
        (&[&hill, "--like", &hill], "the old copy cannot be read"),
        (
            &[&hill, "--like", &one, "-o", &two],
            "nothing is ever overwritten",
        ),
        (
            &[&hill, "--like", &one, "-o", &f.path("ONE.nds")],
            "cannot be called like the old one",
        ),
    ] {
        let (code, text) = add(args);
        assert!(code == 1 && text.contains(why), "{why}: {text}");
    }
    assert!(Path::new(&two).exists());
}
