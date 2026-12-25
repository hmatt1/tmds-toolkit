//! `tmds saves add-track --track`: a track of the builder, out of its file, into a copy of a save. All of it needs the ROM:
//! `TMDS_ROM=<rom> cargo test -p tmds-cli --test built_tracks -- --include-ignored`.

#[path = "../../tmds-core/tests/common/custom.rs"]
mod custom;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use custom::Image;
use serde_json::{Value as Json, json};
use tmds_core::blocks::{BlockFile, BlockId, BlockName, OwnBlock, Part, Recipe};
use tmds_core::build::shared::GameTrack;
use tmds_core::build::{Block, Carried, Layout};
use tmds_core::cars::CarLibrary;
use tmds_core::pieces::Environment;
use tmds_core::rom::Rom;
use tmds_core::save::SaveFile;
use tmds_core::tracks::{CustomSource, PlaceOptions, TrackLibrary};
use tmds_core::vfs::Vfs;
use tmds_session::build::{BlockKit, BuiltTrack, DrivenHere, GameFiles, GoesAlong};
use tmds_session::{Caller, Session};
use tmds_sim::{Buttons, Drive, NO_PIECE, RunStart, SIM_VERSION, World};

/// Of the track in the test. Nobody but its owner has to know it.
const NAME: &str = "Quizzical \u{E9}lan";
/// In the path of every file here, as a visitor's name would be.
const FOLDER: &str = "FDQIXUVAJE";

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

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

fn rom() -> PathBuf {
    let path = std::env::var_os("TMDS_ROM").filter(|v| !v.is_empty());
    path.map(PathBuf::from)
        .expect("TMDS_ROM is not set: this test needs the ROM; see docs/development.md")
}

/// Exit code, what is printed, and what is said of a mistake. **No name and no path is in either.**
fn add(
    rom: &Path,
    save: &Path,
    track: &Path,
    out: &Path,
    rest: &[&str],
) -> (Option<i32>, String, String) {
    let done = Command::new(env!("CARGO_BIN_EXE_tmds"))
        .args(["saves", "add-track"])
        .args([rom, save])
        .arg("--out")
        .arg(out)
        .arg("--track")
        .arg(track)
        .args(rest)
        .output()
        .expect("tmds runs");
    let text = |b: Vec<u8>| String::from_utf8(b).expect("UTF-8");
    let (out, err) = (text(done.stdout), text(done.stderr));
    for word in [NAME, "uizzical", "UIZZICAL", FOLDER] {
        assert!(
            !out.contains(word) && !err.contains(word),
            "{word}: {out}{err}"
        );
    }
    (done.status.code(), out, err)
}

/// A straight track in the Stadium as its file has it, with the best time that somebody has who only holds A.
struct Straight {
    json: Json,
    time: u32,
    /// The hill for its roads, as a file has it.
    hill: Json,
}

fn straight(rom: &Path) -> Straight {
    let data = std::fs::read(rom).expect("reading TMDS_ROM");
    let rom = Rom::open(&data).expect("the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("VFS");
    let library = Arc::new(TrackLibrary::from_rom(&rom, &vfs).expect("tracks"));
    let env = Environment::Stadium;
    let block = |id, z| Block {
        id,
        cell: [10, 0, z],
        turn: u8::from(id == 0x02),
        own: None,
    };
    // This road lies across at first.
    let mut all = vec![block(0x04, 16)];
    all.extend((9..16).rev().map(|z| block(0x02, z)));
    all.push(block(0x07, 8));
    let layout = Layout::from_blocks(env, &all).expect("few");
    let kit = BlockKit::new(Arc::clone(&library));
    let track = BuiltTrack {
        name: NAME.into(),
        layout,
        laps: 2,
    };
    let print = kit.fingerprint(&track);

    let packed = track.layout.to_track(1, false).expect("packs");
    let options = PlaceOptions::default();
    let placed = tmds_core::custom::CustomTrack::load(
        &library,
        &vfs,
        CustomSource::PackedFile,
        &packed,
        None,
        options,
    );
    let placed = placed.expect("a track").track;
    let cars = CarLibrary::from_vfs(&vfs).expect("cars");
    let world = World::load(&vfs, &library, &cars, &placed).expect("a world");
    let start = RunStart {
        before: Buttons::NONE,
        piece_ahead: NO_PIECE,
    };
    let mut drive = Drive::new(world, start);
    drive
        .extend(&[Buttons::ACCELERATE; 1500])
        .expect("possible");
    drive.advance(usize::MAX);
    let time = drive.finish_time().expect("it gets there").unsigned_abs();

    let hex: String = print.iter().map(|b| format!("{b:02x}")).collect();
    let rows = all.iter().map(|b| {
        json!([
            format!("sta/0x{:02x}", b.id),
            b.cell[0],
            b.cell[1],
            b.cell[2],
            b.turn
        ])
    });
    let json = json!({
        "format": "tmds-track", "version": 1, "needs": 1, "id": "0102030405060708",
        "name": NAME, "changed": 1, "environment": "stadium", "laps": 2,
        "blocks": rows.collect::<Vec<_>>(),
        "times": [{
            "layout": hex, "kind": "race", "time_raw": time, "retries": 0,
            "drive": { "sim": SIM_VERSION, "skin": 0, "balloon": 0, "before": 0, "ahead": NO_PIECE, "buttons": [[Buttons::ACCELERATE.0, 1500]] },
        }],
        "before": [],
    });

    let name = BlockName {
        environment: env,
        id: 0x02,
    };
    let cells = [1, 1];
    let mut heights = vec![0; tmds_core::blocks::lift::points(cells)];
    heights[40] = 100;
    let mut recipe = Recipe::new(name, cells, heights);
    let read = |p: &str| {
        vfs.read_path(p)
            .map(|b| b.into_owned())
            .map_err(|e| e.to_string())
    };
    let made = recipe.make(&library.catalog, &read).expect("a hill");
    recipe.note(&made);
    let part = |shape| Part {
        shape,
        ..Part::default()
    };
    let own = OwnBlock {
        environment: env,
        stands_for: 0x02,
        ground: part(made.ground),
        raised: part(made.raised),
    };
    let mut file = BlockFile::new(own, BlockId([7; 8]), "Hill", [1; 3]);
    file.set_recipe(&recipe);
    let hill = Carried::of(&file)
        .expect("all of it is in its recipe")
        .json()
        .clone();
    Straight { json, time, hill }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_track_of_the_builder_goes_into_a_copy_with_its_time() {
    let rom = rom();
    let dir = Folder::new("built");
    let save = dir.file("a.sav", &Image::default().build());
    let good = straight(&rom);
    let raw = i32::try_from(good.time).expect("a time");
    let mut n = 0;
    let mut try_it = |json: &Json, rest: &[&str]| {
        n += 1;
        let track = dir.file(&format!("{n}.tmdstrack"), json.to_string().as_bytes());
        let out = dir.0.join(format!("{n}.sav"));
        let (code, says, err) = add(&rom, &save, &track, &out, rest);
        let header = std::fs::read(&out).ok().map(|b| {
            let save = SaveFile::parse(&b).expect("a save");
            save.track(0).expect("the track").header.clone()
        });
        (code, says + &err, header)
    };
    let (code, says, header) = try_it(&good.json, &[]);
    assert_eq!(code, Some(0), "{says}");
    assert!(
        says.contains("The track is in slot 0 of the new file: 9 blocks, Stadium"),
        "{says}"
    );
    assert!(
        says.contains("Your best time here goes along\nIn the game: Solo, Custom"),
        "{says}"
    );
    let h = header.expect("a new file");
    assert_eq!(h.track_name.text(), "QUIZZICAL");
    assert_eq!([h.times.author, h.times.gold], [raw, raw + 0x2000]);
    assert_eq!((h.lap_count, h.author_name.text()), (1, ""));

    // A time that these buttons don't give, one that was not driven in one go, and one on another layout: none of them is the author's.
    let mut faster = good.json.clone();
    faster["times"][0]["time_raw"] = (good.time - 1).into();
    let mut pieces = good.json.clone();
    pieces["times"][0]["not_in_one_go"] = 1.into();
    let mut bare = good.json.clone();
    bare["times"][0]
        .as_object_mut()
        .expect("a time")
        .remove("drive");
    let mut other = good.json.clone();
    other["blocks"][8][0] = "sta/0x02".into();
    other["blocks"]
        .as_array_mut()
        .expect("blocks")
        .push(json!(["sta/0x07", 10, 0, 7, 0]));
    let stays = "Your best time here can't be driven once more";
    for (json, why) in [
        (&faster, stays),
        (&bare, stays),
        (&pieces, "was not driven in one go"),
        (
            &other,
            "Nobody has driven it to the finish here as it is now",
        ),
    ] {
        let (code, says, header) = try_it(json, &["--name", "ON!"]);
        assert_eq!(code, Some(0), "{says}");
        assert!(
            says.contains(why) && says.contains("In the game: Editor, Load."),
            "{says}"
        );
        let h = header.expect("a new file");
        assert!(h.track_name.text() == "ON!" && !h.has_author_run());
    }

    // A block of one's own is not in anybody's game, and a solution belongs to its puzzle.
    let mut own = good.json.clone();
    (own["needs"], own["version"]) = (4.into(), 4.into());
    own["own"] = json!([good.hill]);
    own["wears"] = json!([[2, 1, 0]]);
    let (code, says, header) = try_it(&own, &[]);
    assert!(code == Some(1) && header.is_none(), "{says}");
    assert!(
        says.starts_with("error: --track: it has blocks of your own"),
        "{says}"
    );
    // With a copy of the game it can go, and its time stays if any place has another block there than here.
    let data = std::fs::read(&rom).expect("reading TMDS_ROM");
    let game = Rom::open(&data).expect("the supported ROM");
    let vfs = Vfs::from_rom(&game).expect("VFS");
    let library = TrackLibrary::from_rom(&game, &vfs).expect("tracks");
    let cars = CarLibrary::from_vfs(&vfs).expect("cars");
    let kit = BlockKit::new(Arc::new(library));
    let file = good.json.to_string();
    let (track, record) = kit.read_with_times(file.as_bytes()).expect("a track");
    let on = GameFiles {
        vfs: &vfs,
        cars: &cars,
    };
    for (is_as_built, driven) in [(true, DrivenHere::Yes), (false, DrivenHere::No)] {
        let made = kit
            .for_a_copy(&track, &record, is_as_built, on)
            .expect("it goes");
        assert_eq!(made.driven, driven);
        assert_eq!(made.packed.header.has_author_run(), is_as_built);
    }
    for (json, why) in [
        (
            json!({ "format": "tmds-track", "version": 9, "needs": 9 }),
            "a newer version",
        ),
        (json!({ "name": NAME }), "this is no track of TMDS Studio"),
    ] {
        let (code, says, header) = try_it(&json, &[]);
        assert!(
            code == Some(1) && header.is_none() && says.contains(why),
            "{says}"
        );
    }
    // A solution of a puzzle, as it is stored, and as a friend shares it: that file has only what differs from the puzzle.
    let library = Arc::new(TrackLibrary::from_rom(&game, &vfs).expect("tracks"));
    let puzzles = library.puzzles(&vfs);
    let short = puzzles[0].source.name();
    let with_all = BlockKit::new(library).with_puzzles(puzzles);
    with_all.set_games_tracks(GameTrack::all(&vfs).expect("its tracks"));
    let mut s = Session::default();
    s.set_blocks(Some(Arc::new(with_all)));
    let solve = json!({ "puzzle": short, "open": true });
    s.call(Caller::Person, "build.solve", solve)
        .expect("a puzzle");
    // One block of its own, where there is room.
    let got = s
        .call(Caller::Person, "build.get", json!({}))
        .expect("it is open");
    let block = got["puzzle"]["to_build_with"][0]["block"].clone();
    let mut cells = (0..400).map(|n| [n % 20, 0, n / 20]);
    let is_put = cells.any(|cell| {
        let blocks = json!([{ "block": block, "cell": cell, "rotation": 0 }]);
        let put = json!({ "blocks": blocks });
        s.call(Caller::Person, "build.place", put).is_ok()
    });
    assert!(is_put);
    let shared = s.share_track(1, &GoesAlong::default()).expect("a file");
    let stored = s.track_to_store(1).expect("a file");
    for file in [stored, shared.bytes] {
        let file: Json = serde_json::from_slice(&file).expect("JSON");
        assert_eq!(file["solves"], short);
        let (code, says, header) = try_it(&file, &["--name", "ON!"]);
        assert!(code == Some(1) && header.is_none(), "{says}");
        assert!(says.contains("a solution of a puzzle"), "{says}");
    }

    let nameless = json!("\u{65E5}\u{672C}");
    let mut odd = good.json.clone();
    odd["name"] = nameless;
    let (code, says, _) = try_it(&odd, &[]);
    assert!(
        code == Some(1) && says.contains("Give it one with --name"),
        "{says}"
    );
    let (code, says, _) = try_it(&good.json, &["--packed", "x"]);
    assert!(code == Some(2) && says.starts_with("error: "), "{says}");
}
