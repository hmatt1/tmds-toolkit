//! No command of `tmds` writes over a game, a save, or a file that it reads, also with `--force`. As somebody runs them who has mixed up two files. The commands that
//! write into a folder need the ROM: `TMDS_ROM=<rom> cargo test -p tmds-cli --test never_over -- --include-ignored`.

#[path = "../../tmds-core/tests/common/custom.rs"]
mod custom;

use std::path::{Path, PathBuf};
use std::process::Command;

use custom::{Image, Packed};

struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tmds-never-{test}-{}", std::process::id()));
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

/// What all DS games begin with, as far as it matters here. It is none.
fn made_up_game() -> Vec<u8> {
    let mut bytes = vec![7; 0x4000];
    bytes[0x15c..0x15e].copy_from_slice(&0xcf56_u16.to_le_bytes());
    bytes
}

fn made_up_save() -> Vec<u8> {
    let mut i = Image::default();
    i.save(0, &Packed::race().pack());
    i.build()
}

/// The command fails with these words, and nothing of `file` has changed.
fn refuses(args: &[&Path], file: &Path, words: &str) {
    let before = std::fs::read(file).expect("it is there");
    let done = Command::new(env!("CARGO_BIN_EXE_tmds"))
        .args(args)
        .output()
        .expect("tmds runs");
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    assert!(!done.status.success(), "{args:?}");
    assert!(said.contains(words), "{args:?}: {said}");
    assert!(said.contains("also not with --force"), "{said}");
    assert!(
        std::fs::read(file).expect("it is still there") == before,
        "{args:?}"
    );
}

const GAME: &str = "a game is never written over";
const SAVE: &str = "a save is never written over";
const INPUT: &str = "one of the files that the command reads";

fn p(text: &str) -> &Path {
    Path::new(text)
}

#[test]
fn a_ghost_is_not_written_over_what_it_is_made_from() {
    let f = Folder::new("drive");
    let (rom, list) = (
        f.file("game.nds", &made_up_game()),
        f.file("list.txt", b"gas"),
    );
    let save = f.file("mine.sav", &made_up_save());
    let track = f.file("track.bin", &Packed::race().pack());
    // Somebody's other game and save, under names that say nothing.
    let (copy, old) = (
        f.file("a.ghost", &made_up_game()),
        f.file("b.ghost", &made_up_save()),
    );
    std::fs::create_dir(f.0.join("in")).expect("a folder");
    let round_about = f.0.join("in").join("..").join("game.nds");
    let hard = f.0.join("hard.txt");
    std::fs::hard_link(&list, &hard).expect("a second name");
    let own = |more: &[&Path], to: &Path, file: &Path, words: &str| {
        for force in [true, false] {
            let mut args = vec![p("ghosts"), p("drive"), &*rom];
            args.extend(more);
            args.extend([p("-o"), to]);
            args.extend(force.then_some(p("--force")));
            refuses(&args, file, words);
        }
    };
    let race = [p("sta/easy/0"), &*list];
    own(&race, &rom, &rom, GAME);
    own(&race, &round_about, &rom, GAME);
    own(&race, &copy, &copy, GAME);
    own(&race, &save, &save, SAVE);
    own(&race, &old, &old, SAVE);
    own(&race, &list, &list, INPUT);
    own(&race, &hard, &list, INPUT);
    own(&[p("0"), &list, p("--save"), &save], &save, &save, SAVE);
    own(&[&track, &list, p("--packed")], &track, &track, INPUT);
    if cfg!(windows) {
        own(&race, &f.0.join("GAME.NDS"), &rom, GAME);
        own(&race, &f.0.join("LIST.TXT"), &list, INPUT);
    }
}

#[test]
fn a_model_is_not_written_over_a_game_or_a_save() {
    let f = Folder::new("model");
    let rom = f.file("game.bin", &made_up_game());
    let hard = f.0.join("game.glb");
    std::fs::hard_link(&rom, &hard).expect("a second name");
    let save = f.file("save.glb", &made_up_save());
    for (to, words) in [(&hard, GAME), (&save, SAVE)] {
        let args = [
            p("models"),
            p("export"),
            &*rom,
            p("sta/0x07"),
            to,
            p("--force"),
        ];
        refuses(&args, to, words);
        refuses(&args[..5], to, words);
    }
}

/// A command that is added one day has to write in the same way.
#[test]
fn no_command_writes_past_the_one_place() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in std::fs::read_dir(src).expect("the sources") {
        let file = file.expect("an entry").path();
        let text = std::fs::read_to_string(&file).expect("text");
        // Tests may write what they like.
        let program = text.split("#[cfg(test)]").next().unwrap_or("");
        let ways = [
            "fs::write(",
            "File::create",
            "OpenOptions",
            "fs::copy(",
            "fs::rename(",
        ];
        let found = ways.iter().find(|w| program.contains(**w));
        let is_the_place = file.ends_with("writing.rs");
        assert_eq!(
            found.is_some(),
            is_the_place,
            "{}: {found:?}",
            file.display()
        );
    }
}

/// These write many files, under names of their own. One of them may be there already, and be something else.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_written_into_a_folder_spares_games_and_saves() {
    let rom = std::env::var_os("TMDS_ROM").filter(|v| !v.is_empty());
    let rom = PathBuf::from(rom.expect("TMDS_ROM is not set: this test needs the ROM"));
    let f = Folder::new("folders");
    let first_file = |dir: &Path| -> PathBuf {
        let mut at = dir.to_owned();
        while at.is_dir() {
            let mut all: Vec<_> = std::fs::read_dir(&at)
                .expect("a folder")
                .map(|e| e.expect("an entry").path())
                .collect();
            all.sort();
            at = all.swap_remove(0);
        }
        at
    };
    for (n, (command, more)) in [
        (["images", "export"], &["download"][..]),
        (["sounds", "export"], &["horn_00/horn"]),
        (
            ["model", "textures"],
            &["graphics/cars/rally/3/lod0shop.nsbmd"],
        ),
        (["vfs", "extract"], &[]),
    ]
    .into_iter()
    .enumerate()
    {
        let dir = f.0.join(n.to_string());
        let mut args = vec![p(command[0]), p(command[1]), &*rom];
        // The model's name comes before the folder.
        if command[0] == "model" {
            args.extend([p(more[0]), &*dir]);
        } else {
            args.push(&dir);
            args.extend(more.iter().map(|m| p(m)));
        }
        args.push(p("--force"));
        let done = Command::new(env!("CARGO_BIN_EXE_tmds"))
            .args(&args)
            .output();
        let done = done.expect("tmds runs");
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{command:?}: {said}");
        let file = first_file(&dir);
        for (bytes, words) in [(made_up_game(), GAME), (made_up_save(), SAVE)] {
            std::fs::write(&file, bytes).expect("writes");
            refuses(&args, &file, words);
        }
        // Something harmless is written over, as was asked for.
        std::fs::write(&file, "mine").expect("writes");
        let done = Command::new(env!("CARGO_BIN_EXE_tmds"))
            .args(&args)
            .output();
        assert!(done.expect("tmds runs").status.success());
        assert_ne!(std::fs::read(&file).expect("there"), b"mine");
    }
}
