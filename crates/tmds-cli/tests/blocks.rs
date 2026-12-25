//! `tmds blocks check`, `make` and `lift`, and driving on such blocks, as a visitor runs them. Those that need the ROM are ignored:
//! `TMDS_ROM=<rom> cargo test -p tmds-cli --test blocks -- --include-ignored`.

#[path = "../../tmds-core/tests/common/custom.rs"]
mod custom;

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let name = format!("tmds-QXVISITOR-blocks-{test}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        Self(dir)
    }
    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().expect("a path").to_owned()
    }
    fn file(&self, name: &str, bytes: &[u8]) -> String {
        std::fs::write(self.0.join(name), bytes).expect("a temporary file");
        self.path(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rom() -> String {
    let rom = std::env::var("TMDS_ROM").ok().filter(|v| !v.is_empty());
    rom.expect("TMDS_ROM is not set: this test needs the ROM")
}

/// Exit code, stdout, stderr.
fn tmds(args: &[&str]) -> (i32, String, String) {
    let done = Command::new(env!("CARGO_BIN_EXE_tmds"))
        .args(args)
        .output()
        .expect("tmds runs");
    let text = |b: Vec<u8>| String::from_utf8(b).expect("UTF-8");
    (
        done.status.code().unwrap(),
        text(done.stdout),
        text(done.stderr),
    )
}

fn good(args: &[&str]) -> String {
    let (code, out, err) = tmds(args);
    assert_eq!((code, &err[..]), (0, ""), "{args:?}: {out}");
    out
}

/// 8 x 8 squares of 4 m, up to `high` metres in the middle.
fn hill(high: f64) -> Value {
    let at = |i: i32| f64::from(4 * i - 16);
    let height = |x: i32, z: i32| high * f64::from(x * (8 - x) * z * (8 - z)) / 256.0;
    let corners: Vec<Value> = (0..81)
        .map(|n| json!([at(n / 9), height(n / 9, n % 9), at(n % 9)]))
        .collect();
    let mut triangles = Vec::new();
    for a in (0..72).filter(|a| a % 9 != 8) {
        triangles.push(json!([a, a + 1, a + 10, "tarmac"]));
        triangles.push(json!([a, a + 10, a + 9, 1]));
    }
    json!({ "corners": corners, "triangles": triangles })
}

fn block(high: f64) -> Value {
    json!({ "stands_for": "sta/0x02", "name": "Small hill", "unit": "m", "ground": hill(high), "raised": hill(high) })
}

fn glb(json: &str) -> Vec<u8> {
    let mut out = b"glTF\x02\0\0\0".to_vec();
    out.extend((20 + json.len() as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(json.as_bytes());
    out
}

/// A red square of 32 x 32 m, 1 m above the ground, seen from above.
fn red_square() -> Vec<u8> {
    let corners: [[f32; 3]; 4] = [
        [-16.0, 1.0, -16.0],
        [-16.0, 1.0, 16.0],
        [16.0, 1.0, 16.0],
        [16.0, 1.0, -16.0],
    ];
    let mut bin: Vec<u8> = corners
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    bin.extend([0u16, 1, 2, 0, 2, 3].iter().flat_map(|v| v.to_le_bytes()));
    let d = json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "Square", "mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
        "materials": [{"name": "red", "pbrMetallicRoughness": {"baseColorFactor": [1, 0, 0, 1]}}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [-16, 1, -16], "max": [16, 1, 16]},
            {"bufferView": 1, "componentType": 5123, "count": 6, "type": "SCALAR"},
        ],
        "bufferViews": [{"buffer": 0, "byteLength": 48}, {"buffer": 0, "byteOffset": 48, "byteLength": 12}],
        "buffers": [{"byteLength": bin.len()}],
    });
    let mut text = d.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut out = b"glTF\x02\0\0\0".to_vec();
    out.extend(((28 + text.len() + bin.len()) as u32).to_le_bytes());
    for (kind, part) in [(b"JSON", &text), (b"BIN\0", &bin)] {
        out.extend((part.len() as u32).to_le_bytes());
        out.extend(kind);
        out.extend(part);
    }
    out
}

/// The different blocks of one of the game's tracks, and whether each has one shape for both heights.
fn kinds_of(rom: &str, track: &str) -> std::collections::BTreeMap<String, bool> {
    use tmds_core::{
        rom::Rom,
        tracks::{PlaceOptions, TrackLibrary, TrackSource},
        vfs::Vfs,
    };
    let game = std::fs::read(rom).unwrap();
    let game = Rom::open(&game).unwrap();
    let vfs = Vfs::from_rom(&game).unwrap();
    let library = TrackLibrary::from_rom(&game, &vfs).unwrap();
    let mut all = TrackSource::with_track_table().into_iter();
    let source = all.find(|s| s.name() == track).expect("a track");
    let there = library
        .load(&vfs, &source, PlaceOptions::default())
        .unwrap();
    let e = there.placement.environment;
    let of = &library.catalog.env(e).pieces;
    let ids = there.placement.pieces.iter().map(|p| p.id);
    let name = |id: u8| format!("{}/0x{id:02x}", track.split('/').next().unwrap());
    ids.map(|id| (name(id), of[&id].has_one_shape())).collect()
}

/// Many flat squares above each other, each with a colour of its own: each becomes a small picture. No two of the first 124 colours are the same on a DS.
fn colours(from: usize, n: usize) -> Vec<u8> {
    let level = |k: usize| [0.0, 0.05, 0.2, 0.5, 1.0][k % 5];
    let red = red_square();
    let long = u32::from_le_bytes(red[12..16].try_into().unwrap()) as usize;
    let mut d: Value = serde_json::from_slice(&red[20..20 + long]).unwrap();
    let all = || 0..n;
    let mesh =
        |i| json!({"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": i}]});
    let paint = |i: usize| {
        let i = from + i;
        json!({"name": format!("c{i}"), "pbrMetallicRoughness": {"baseColorFactor": [level(i), level(i / 5), level(i / 25), 1]}})
    };
    d["scenes"][0]["nodes"] = all().collect::<Vec<_>>().into();
    d["nodes"] = all()
        .map(|i| json!({"mesh": i, "translation": [0, i, 0]}))
        .collect();
    d["meshes"] = all().map(mesh).collect();
    d["materials"] = all().map(paint).collect();
    let mut text = d.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let bin = &red[20 + long..];
    let mut out = b"glTF\x02\0\0\0".to_vec();
    out.extend(((20 + text.len() + bin.len()) as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend(bin);
    out
}

/// The person's own copy: lifted and painted blocks of all three environments at once, near and in the distance, on the ground and raised. The game's file stays as it is.
#[test]
#[ignore = "needs TMDS_ROM"]
fn several_painted_blocks_come_into_one_copy() {
    use tmds_core::{
        blocks::{BlockFile, Ground, lift::FIELDS},
        nsbmd::Nsbmd,
        rom::Rom,
        vfs::Vfs,
    };
    let (f, rom) = (Folder::new("several"), rom());
    let game = std::fs::read(&rom).unwrap();
    let all = [
        (
            "sta/0x02",
            "hill",
            Ground::Grass,
            ["straightground", "straightair"],
        ),
        (
            "sta/0xc9",
            "waves",
            Ground::Boost,
            ["speedtrapleftground", "speedtrapleftair"],
        ),
        ("des/0x02", "ramp", Ground::Sand, ["", ""]),
        ("ral/0x02", "hill", Ground::Boost, ["", ""]),
    ];
    let mut files = Vec::new();
    for (block, shape, ground, _) in &all {
        let file = |what: &str| f.path(&format!("{}-{what}.tmdsblock", block.replace('/', "-")));
        let (plain, painted) = (file("plain"), file("painted"));
        let lift = |more: &[&str], out: &str| {
            let args = ["blocks", "lift", "--game", &rom, "--name", block, "-o", out];
            good(&[&args, more].concat());
        };
        lift(&["--block", block, "--shape", shape], &plain);
        let first = BlockFile::read(&std::fs::read(&plain).unwrap()).unwrap();
        let mut recipe = first.recipe().unwrap().unwrap();
        recipe.made.clear();
        let mut fields = vec![None; FIELDS * FIELDS];
        fields[3 * FIELDS + 4] = Some(*ground);
        recipe.grounds = Some((1, fields));
        lift(&[&f.file("recipe.json", &recipe.write())], &painted);
        files.push(painted);
    }
    let copy = f.path("mine.nds");
    let mut args = vec!["blocks", "into-game", "--game", &rom, "-o", &copy];
    args.extend(files.iter().map(String::as_str));
    let text = good(&args);
    assert_eq!(text.matches("  Seen: yours.\n").count(), 4, "{text}");
    for part in [
        "All 2 of these blocks there on one track, on the ground and raised, take ",
        "The editor has about 787 for all that is on a track.",
        "All of them fit into a race together: it has room for 38 pictures of your own with 17392 bytes",
        "It is a whole game: for yourself, not for giving away",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
    // Nothing that the lifting rule has made is called a gap.
    assert!(!text.contains("almost meet"), "{text}");
    assert!(std::fs::read(&rom).unwrap() == game, "the game's file");

    let made = std::fs::read(&copy).unwrap();
    let (old, new) = (
        Rom::open(&game).unwrap(),
        Rom::parse_unverified(&made).unwrap(),
    );
    let (old, new) = (Vfs::from_rom(&old).unwrap(), Vfs::from_rom(&new).unwrap());
    let mut others = 0;
    for ((block, .., names), file) in all.iter().zip(&files) {
        let file = BlockFile::read(&std::fs::read(file).unwrap()).unwrap();
        for (raised, name) in names.iter().enumerate().filter(|n| !n.1.is_empty()) {
            let path = |end: &str| format!("graphics/tracks/{}/{name}{end}", &block[..3]);
            let read = |end: &str| new.read_path(&path(end)).unwrap();
            let shape = file.block.part(raised == 1).shape.as_ref().unwrap();
            assert!(read(".hzc")[..] == *shape.bytes(), "{}", path(".hzc"));
            for end in [".nsbmd", "_low.nsbmd"] {
                let (was, is) = (old.read_path(&path(end)).unwrap(), read(end));
                assert!(was != is, "{}", path(end));
                let count = |b: &[u8]| Nsbmd::parse(b).unwrap().model().unwrap().info.num_polygon;
                assert!(count(&is) > count(&was), "{}", path(end));
                others += 1;
            }
        }
    }
    assert_eq!(others, 8);
}

/// What the real game would do in silence is said here, and there is no copy: a picture that is missing, one block in the colours of another, a console that stands still.
#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_too_much_for_the_game_is_refused() {
    let (f, rom) = (Folder::new("too-much"), rom());
    let look = |name: &str, stands_for: &str, glb: Vec<u8>| {
        let v = json!({ "stands_for": stands_for, "name": name });
        let shapes = f.file("x.json", v.to_string().as_bytes());
        let (look, out) = (f.file("x.glb", &glb), f.path(&format!("{name}.tmdsblock")));
        good(&[
            "blocks",
            "make",
            &shapes,
            "-o",
            &out,
            "--game",
            &rom,
            "--ground-look",
            &look,
        ]);
        out
    };
    let copy = f.path("copy.nds");
    let into = |files: &[&str]| {
        tmds(&[&["blocks", "into-game", "--game", &rom, "-o", &copy], files].concat())
    };
    // 45 places in the Stadium: 25 pictures are fine, and 50 are not. The same 25 twice are.
    let (a, b) = (
        look("First", "sta/0x02", colours(0, 25)),
        look("Second", "sta/0xc9", colours(25, 25)),
    );
    let same = look("Same", "sta/0xca", colours(0, 25));
    let (code, _, err) = into(&[&a, &b]);
    for part in [
        "First, Second need 50 pictures of your own with ",
        " together. A race in Stadium has room for 45 pictures of your own with 34800 bytes",
        "is shown without a picture",
        "Leave a block out",
    ] {
        assert!(code == 1 && err.contains(part), "no {part:?} in {err}");
    }
    assert!(!Path::new(&copy).exists());
    let (code, text, err) = into(&[&a, &same]);
    assert_eq!((code, &err[..]), (0, ""));
    assert!(
        text.contains("They have 25 pictures of your own with "),
        "{text}"
    );
    std::fs::remove_file(&copy).unwrap();
    // One alone, and `check` says the same.
    let much = look("Much", "ral/0x4a", colours(0, 39));
    let (code, _, err) = into(&[&much]);
    assert!(code == 1 && err.contains("Much needs 39 pictures"), "{err}");
    let text = good(&["blocks", "check", &much, "--game", &rom]);
    assert!(
        text.contains("It does not come into a copy of the game as it is: Much needs 39 pictures"),
        "{text}"
    );
    let j = good(&["blocks", "check", &much, "--game", &rom, "--json"]);
    let j: Value = serde_json::from_str(&j).unwrap();
    assert_eq!(j["fits_into_the_game"], false);

    // Flat, so they pack well and there is room for them in the file. As many triangles as a block can have, in place of every block of one of the game's tracks.
    const N: usize = 32;
    let at = |i: usize| i as f64 * 32.0 / N as f64 - 16.0;
    let corners: Vec<Value> = (0..(N + 1) * (N + 1))
        .map(|k| json!([at(k / (N + 1)), 0, at(k % (N + 1))]))
        .collect();
    let mut triangles = Vec::new();
    for k in (0..N * (N + 1)).filter(|k| k % (N + 1) != N) {
        triangles.push(json!([k, k + 1, k + N + 2, "tarmac"]));
        triangles.push(json!([k, k + N + 2, k + N + 1, "tarmac"]));
    }
    let shape = json!({ "corners": corners, "triangles": triangles });
    let heavy: Vec<String> = kinds_of(&rom, "sta/extreme/4")
        .iter()
        .map(|(block, has_one)| {
            let mut v =
                json!({ "stands_for": block, "name": "Heavy", "unit": "m", "ground": shape });
            if !has_one {
                v["raised"] = shape.clone();
            }
            let v = f.file("x.json", v.to_string().as_bytes());
            let out = f.path(&format!("{}.tmdsblock", block.replace('/', "-")));
            good(&["blocks", "make", &v, "--game", &rom, "-o", &out]);
            out
        })
        .collect();
    let heavy: Vec<&str> = heavy.iter().map(String::as_str).collect();
    let (code, _, err) = into(&heavy);
    assert!(
        code == 1
            && err.contains("the game's track sta/")
            && err.contains(" KB more of its memory than before")
            && err.contains("freezes"),
        "{err}"
    );
    assert!(!Path::new(&copy).exists());

    // A gap in a shape that nobody has lifted is still said.
    let gap = json!({ "stands_for": "sta/0xc9", "name": "Gap", "unit": "m", "ground": {
        "corners": [[-16, 0, -16], [-16, 0, 16], [0, 0, 16], [0, 0, -16], [0.02, 0, -16], [0.02, 0, 16], [16, 0, 16], [16, 0, -16]],
        "triangles": [[0, 1, 2, 0], [0, 2, 3, 0], [4, 5, 6, 0], [4, 6, 7, 0]] } });
    let (v, gap) = (
        f.file("x.json", gap.to_string().as_bytes()),
        f.path("gap.tmdsblock"),
    );
    good(&["blocks", "make", &v, "--game", &rom, "-o", &gap]);
    let (code, text, _) = into(&[&gap]);
    assert!(code == 0 && text.contains("corners almost meet"), "{text}");
}

/// A look comes along into a copy of the game, also alone, and the block's file has it ready.
#[test]
#[ignore = "needs TMDS_ROM"]
fn looks_come_into_a_copy_of_the_game() {
    use tmds_core::{blocks::BlockFile, nsbmd::Nsbmd, rom::Rom, vfs::Vfs};
    let (f, rom) = (Folder::new("looks"), rom());
    let open = |path: &str| BlockFile::read(&std::fs::read(path).unwrap()).unwrap();
    let look = f.file("red.glb", &red_square());
    let into = |args: &[&str]| tmds(&[&["blocks", "into-game", "--game", &rom], args].concat());
    let make = |v: &Value, out: &str, more: &[&str]| {
        let shapes = f.file("x.json", v.to_string().as_bytes());
        let out = f.path(out);
        let first = ["blocks", "make", &shapes, "-o", &out];
        good(&[&first, more].concat());
        out
    };
    let with_game = ["--game", &rom, "--ground-look", &look];
    let named = |name: &str| json!({ "stands_for": "sta/0x02", "name": name });
    let red = make(&named("Red"), "red.tmdsblock", &with_game);

    // A look alone: seen, and one drives as before.
    let copy = f.path("red.nds");
    let (code, text, err) = into(&[&red, "-o", &copy]);
    assert_eq!((code, &err[..]), (0, ""), "{text}");
    for part in [
        "Driven on: the game's block, since yours is only a look\n",
        "Seen: yours on the ground; the game's at the other height.",
        "  - Its look on the ground: ",
        "  - Its look on the ground, in the distance: Nothing in it is marked",
        "\n18 of the game's 123 tracks change: sta/practice/2",
        "their medals and ghosts still fit",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
    assert!(!text.contains("You drive over your shape"), "{text}");
    let (game, bytes) = (std::fs::read(&rom).unwrap(), std::fs::read(&copy).unwrap());
    let (game, there) = (
        Rom::open(&game).unwrap(),
        Rom::parse_unverified(&bytes).unwrap(),
    );
    let (game, there) = (
        Vfs::from_rom(&game).unwrap(),
        Vfs::from_rom(&there).unwrap(),
    );
    let file = open(&red);
    for (path, is_far) in [("straightground", false), ("straightground_low", true)] {
        let path = format!("graphics/tracks/sta/{path}.nsbmd");
        let is = there.read_path(&path).unwrap();
        // The same as the block's file has ready.
        let (writer, ready) = file.ready_look(false, is_far).expect("a ready one");
        assert!(writer > 0 && is[..] == ready[..], "{path}");
        assert!(Nsbmd::parse(&is).unwrap().tex0.is_some());
    }
    for path in ["straightground.hzc", "straightair.nsbmd", "straightair.hzc"] {
        let path = format!("graphics/tracks/sta/{path}");
        assert!(
            there.read_path(&path).unwrap() == game.read_path(&path).unwrap(),
            "{path}"
        );
    }

    // With a shape on both heights and the look on one of them.
    let mut both = block(1.0);
    both["name"] = "Both".into();
    let both = make(&both, "both.tmdsblock", &with_game);
    let (code, text, _) = into(&[&both]);
    assert!(
        code == 0
            && text.contains("Driven on: yours\n")
            && text.contains("but see the game's where yours has no look:")
            && text.contains("no longer fit"),
        "{text}"
    );
    let text = good(&["blocks", "check", &both, "--game", &rom]);
    assert!(
        text.contains(
            "Its look comes along into a copy of the game.\n  - A DS draws on the ground 1 triangles and squares with 4 corners; on the ground, in the distance 1 "
        ),
        "{text}"
    );
    assert!(!text.contains("newer version"), "{text}");
    let j = good(&["blocks", "check", &red, "--game", &rom, "--json"]);
    let j: Value = serde_json::from_str(&j).unwrap();
    assert_eq!(j["looks_come_into_the_game"], true);
    let mut tracks = j["tracks_of_the_game"].as_array().unwrap().iter();
    let track = tracks
        .find(|t| t["would_change"] == true)
        .expect("one that changes");
    assert_eq!(
        (&track["would_change"], &track["other_ground"]),
        (&json!(true), &json!(false))
    );
    // Nothing of the game was found in it, and that proves nothing: no patch.
    let patch = f.path("red.bps");
    let (code, _, err) = into(&[&red, "--patch", &patch]);
    assert!(
        code == 1 && err.contains("no patch with Red: nobody can say"),
        "{err}"
    );

    // Another look without the game: the ready one of the old look is gone, and it is made on the way.
    let mut blue = red_square();
    let at = blue
        .windows(9)
        .position(|w| w == b"[1,0,0,1]")
        .expect("the colour");
    blue[at..at + 9].copy_from_slice(b"[0,0,1,1]");
    let blue = f.file("blue.glb", &blue);
    let version = ["--new-version-of", &red, "--ground-look", &blue];
    let two = make(&json!({}), "two.tmdsblock", &version);
    let file = open(&two);
    assert!(file.ready_look(false, false).is_none() && !file.has_unknown());
    assert_eq!(into(&[&two]).0, 0);

    // One that cannot be made is refused, with the way out; `check` says it and refuses nothing.
    let bad = f.file("bad.glb", &glb("{}"));
    let bad = make(
        &named("Bad"),
        "bad.tmdsblock",
        &["--game", &rom, "--raised-look", &bad],
    );
    let (code, _, err) = into(&[&bad, "-o", &f.path("bad.nds")]);
    assert!(
        code == 1
            && err.contains("Bad: its look raised can't be put into the game: ")
            && err.contains("--without raised-look")
            && !Path::new(&f.path("bad.nds")).exists(),
        "{err}"
    );
    let text = good(&["blocks", "check", &bad, "--game", &rom]);
    assert!(
        text.contains("does not come into a copy of the game as it is: its look raised"),
        "{text}"
    );
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_is_made_checked_and_changed() {
    let (f, rom) = (Folder::new("make"), rom());
    let shapes = f.file("hill.json", block(1.0).to_string().as_bytes());
    let one = f.path("one.tmdsblock");
    let text = good(&[
        "blocks",
        "make",
        &shapes,
        "--game",
        &rom,
        "-o",
        &one,
        "--date",
        "2026-12-24",
    ]);
    for part in [
        "Nothing of the game was found in it",
        "Small hill, version 1",
        "no longer fit",
        "sta/0x02, 1 x 1 x 1 cells",
        "128 triangles",
        "Grass 64, Tarmac 64",
        "up to 1.0 m away",
        "In the real game: 28 of its 123",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
    let bytes = std::fs::read(&one).unwrap();
    assert!(
        !bytes.windows(9).any(|w| w == b"QXVISITOR"),
        "nothing of this computer is in it"
    );
    let check = |path: &str, game: bool| -> Value {
        let mut args = vec!["blocks", "check", path, "--json"];
        if game {
            args.extend(["--game", &rom]);
        }
        serde_json::from_str(&good(&args)).expect("JSON")
    };
    let first = check(&one, true);
    assert_eq!(
        (&first["revision"], &first["changed"]),
        (&json!(1), &json!("2026-12-24"))
    );
    assert_eq!(first["something_of_the_game"], "nothing_found");
    assert_eq!(first["parts"][0]["findings"][0]["code"], "not_what_is_seen");
    let alone = check(&one, false);
    assert_eq!(
        (
            &alone["compared_with_the_game"],
            &alone["tracks_of_the_game"]
        ),
        (&json!(false), &Value::Null)
    );
    // Nothing is overwritten.
    let (code, _, err) = tmds(&["blocks", "make", &shapes, "--game", &rom, "-o", &one]);
    assert!(
        code == 1 && err.contains("nothing is ever overwritten"),
        "{err}"
    );
    assert_eq!(std::fs::read(&one).unwrap(), bytes);

    // A new version with a look: the shape's bytes stay, and with them every drive.
    let look = f.file(
        "hill.glb",
        &glb(r#"{"nodes": [{"name": "QXHILL"}], "images": [{"name": "C:/Users/jo/a.png"}]}"#),
    );
    let two = f.path("two.tmdsblock");
    let text = good(&[
        "blocks",
        "make",
        &shapes,
        "--game",
        &rom,
        "--new-version-of",
        &one,
        "--ground-look",
        &look,
        "-o",
        &two,
    ]);
    assert!(
        text.contains("every drive on it stays valid")
            && !text.contains("Drives on the version before")
            && text.contains("does not come into a copy of the game as it is")
            && text.contains("QXHILL")
            && text.contains("C:/Users/jo/a.png"),
        "{text}"
    );
    let second = check(&two, true);
    assert_eq!(
        (&second["id"], &second["revision"]),
        (&first["id"], &json!(2))
    );
    for i in [0, 1] {
        assert_eq!(second["parts"][i]["shape"], first["parts"][i]["shape"]);
    }
    // Somebody else's change is another block that says where it is from.
    let three = f.path("three.tmdsblock");
    good(&[
        "blocks",
        "make",
        "--game",
        &rom,
        "--based-on",
        &two,
        "-o",
        &three,
    ]);
    let third = check(&three, true);
    assert_ne!(third["id"], first["id"]);
    let theirs = json!([{ "id": first["id"], "revision": 2, "name": "Small hill", "author": null, "licence": null }]);
    assert_eq!(third["based_on"], theirs);

    // Whoever changes a block of the game has something of it in the file, and need not think of it.
    let hzc = std::fs::read(&rom).unwrap();
    let game = tmds_core::rom::Rom::open(&hzc).unwrap();
    let vfs = tmds_core::vfs::Vfs::from_rom(&game).unwrap();
    let mesh = vfs
        .read_path("graphics/tracks/sta/straightground.hzc")
        .unwrap();
    let mesh = tmds_core::hzc::Hzc::parse(&mesh).unwrap();
    let triangles: Vec<Value> = mesh
        .triangles
        .iter()
        .map(|t| json!([t[0], t[1], t[2], 0]))
        .collect();
    let mut corners = mesh.vertices.clone();
    corners[0][1] += 2000;
    let copied = json!({ "stands_for": "sta/0x02", "name": "Theirs", "unit": "raw", "ground": { "corners": corners, "triangles": &triangles } });
    let copied = f.file("copied.json", copied.to_string().as_bytes());
    let four = f.path("four.tmdsblock");
    let text = good(&["blocks", "make", &copied, "--game", &rom, "-o", &four]);
    assert!(
        text.contains(" triangles are exactly those of the game's block sta/0x02.\n"),
        "{text}"
    );
    assert!(text.contains("not for giving away"), "{text}");
    let fourth = check(&four, false);
    assert_eq!(fourth["says_made_from"], json!(["sta/0x02"]));
    assert_eq!(fourth["something_of_the_game"], "yes");
    // Lifted by half a metre and more: no triangle is left as it was, and it is still theirs.
    let lifted: Vec<[i32; 3]> = mesh
        .vertices
        .iter()
        .map(|v| [v[0], v[1] + 2048 + (v[0] / 5 + v[2] / 3) % 900, v[2]])
        .collect();
    let hill = json!({ "stands_for": "sta/0x02", "name": "Mine", "unit": "raw", "ground": { "corners": lifted, "triangles": triangles } });
    let hill = f.file("lifted.json", hill.to_string().as_bytes());
    let text = good(&[
        "blocks",
        "make",
        &hill,
        "--game",
        &rom,
        "-o",
        &f.path("lifted.tmdsblock"),
    ]);
    assert!(text.contains("where the game's block sta/0x02 has them, at other heights: it looks like that one, lifted."), "{text}");
    assert_eq!(
        check(&f.path("lifted.tmdsblock"), false)["something_of_the_game"],
        "yes"
    );
    // Nobody takes that back: neither a new version with another shape, nor a block based on it, with the game or without.
    for (how, with_game) in [
        ("--new-version-of", true),
        ("--new-version-of", false),
        ("--based-on", true),
        ("--based-on", false),
    ] {
        let five = f.path(&format!("five{how}{with_game}.tmdsblock"));
        let mut args = vec!["blocks", "make", &shapes, how, &four, "-o", &five];
        if with_game {
            args.extend(["--game", &rom]);
        }
        let text = good(&args);
        assert!(
            text.contains("The file says that it was made from the game's block sta/0x02"),
            "{text}"
        );
        assert!(text.contains("make it as a new block"), "{text}");
        let five = check(&five, true);
        assert_eq!(
            (&five["something_of_the_game"], &five["shape_copied_from"]),
            (&json!("yes"), &Value::Null)
        );
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn what_is_wrong_with_shapes_is_said() {
    let (f, rom) = (Folder::new("wrong"), rom());
    let out = f.path("x.tmdsblock");
    let tri = |t: Value| json!({ "corners": [[0, 0, 0], [0, 0, 9], [9, 0, 0]], "triangles": [t] });
    let of = |ground: Value| json!({ "stands_for": "sta/0x02", "name": "A", "unit": "m", "ground": ground });
    for (given, says) in [
        (json!([]), "an object"),
        (json!({ "name": "A" }), "which block it stands for"),
        (json!({ "stands_for": "sta/0x02" }), "needs a name"),
        (
            json!({ "stands_for": "sta/0x02", "name": "A", "size": [1, 2, 1], "unit": "m", "ground": hill(1.0) }),
            "it says that it covers 1 x 2 x 1 cells",
        ),
        (json!({ "stands_for": "2", "name": "A" }), "sta/0x02"),
        (
            json!({ "stands_for": "sta/0x02", "name": "A" }),
            "at least one shape or one look",
        ),
        (
            json!({ "stands_for": "sta/0xfe", "name": "A", "unit": "m", "ground": hill(1.0) }),
            "no block sta/0xfe",
        ),
        (
            json!({ "stands_for": "sta/0x02", "name": "A", "ground": hill(1.0) }),
            "\"unit\": \"m\"",
        ),
        (
            json!({ "stands_for": "sta/0x02", "name": "A", "licence": "mine" }),
            "CC-BY-SA-4.0",
        ),
        (
            json!({ "stands_for": "sta/0x02", "name": "A", "heigth": 3 }),
            "\"heigth\" is not known",
        ),
        (
            json!({ "stands_for": "sta/0x04", "name": "A", "unit": "m", "ground": hill(1.0), "raised": hill(1.0) }),
            "the same shape on the ground and raised",
        ),
        (of(tri(json!([0, 1, 2, "lava"]))), "no surface \"lava\""),
        (
            of(tri(json!([0, 1, 2]))),
            "triangle 0 is not three corners and a surface",
        ),
        (of(tri(json!([0, 1, 7, 0]))), "a corner that does not exist"),
        (of(tri(json!([0, 1, 2, 12]))), "surfaces are 0 to 11"),
        (
            of(json!({ "corners": [[0, 0]], "triangles": [] })),
            "corner 0 is not three numbers",
        ),
        (
            of(
                json!({ "corners": [[0, 0, 0], [0, 0, 1e30], [9, 0, 0]], "triangles": [[0, 1, 2, 0]] }),
            ),
            "256 m at most",
        ),
    ] {
        let file = f.file("x.json", given.to_string().as_bytes());
        let (code, _, err) = tmds(&["blocks", "make", &file, "--game", &rom, "-o", &out]);
        assert!(code == 1 && err.contains(says), "{given}: {err}");
        assert!(!Path::new(&out).exists());
    }
    let (code, _, err) = tmds(&["blocks", "check", &f.file("a.tmdsblock", b"PK")]);
    assert!(
        code == 1 && err.contains("a.tmdsblock: this is not a block of the toolkit"),
        "{err}"
    );
    assert!(!err.contains("QXVISITOR"), "{err}");
}

/// From a drive on a hill to the check: with the right block, with none, with another version, and with the track in the file.
#[test]
#[ignore = "needs TMDS_ROM"]
fn drives_find_their_blocks_again() {
    let (f, rom) = (Folder::new("drive"), rom());
    let make = |name: &str, high: f64| -> String {
        let shapes = f.file("x.json", block(high).to_string().as_bytes());
        let out = f.path(name);
        good(&["blocks", "make", &shapes, "--game", &rom, "-o", &out]);
        out
    };
    let (hill, higher) = (make("hill.tmdsblock", 0.5), make("higher.tmdsblock", 0.75));
    let list = f.file("b.txt", b"a:300 a+left:30 a:300");
    let (with, without) = (f.path("with.bin"), f.path("without.bin"));
    let on = "sta/practice/0";
    let drive = |out: &str, more: &[&str]| -> Value {
        let args = [
            &[
                "ghosts",
                "drive",
                &rom,
                on,
                &list,
                "-o",
                out,
                "--from-go",
                "--json",
            ],
            more,
        ]
        .concat();
        serde_json::from_str(&good(&args)).expect("JSON")
    };
    let plain = drive(&without, &[]);
    assert_eq!(
        (&plain["track"], &plain["on_track"], &plain["own_blocks"]),
        (&json!(on), &Value::Null, &json!([]))
    );
    let own = drive(&with, &["--block", &hill]);
    assert!(
        own["track"]
            .as_str()
            .unwrap()
            .starts_with("own/race/stadium/"),
        "{own}"
    );
    assert_eq!(
        (&own["on_track"], &own["own_blocks"][0]["stands_for"]),
        (&json!(on), &json!("sta/0x02"))
    );
    assert_ne!(
        std::fs::read(&with).unwrap(),
        std::fs::read(&without).unwrap()
    );

    let check = |file: &str, more: &[&str]| -> (i32, String, Value) {
        let (code, text, err) = tmds(&[&["ghosts", "check", &rom, file], more].concat());
        assert_eq!(err, "");
        let (_, json, _) = tmds(&[&["ghosts", "check", &rom, file, "--json"], more].concat());
        (code, text, serde_json::from_str(&json).expect("JSON"))
    };
    let (code, text, j) = check(&with, &["--block", &higher, "--block", &hill]);
    assert_eq!(
        (code, &j["check"], &j["track"], &j["on_track"]),
        (0, &json!("same"), &own["track"], &json!(on)),
        "{text}"
    );
    assert_eq!(j["own_blocks"], own["own_blocks"]);
    assert!(
        text.contains("sta/practice/0 with a block of your own in place of sta/0x02"),
        "{text}"
    );
    // Without it: which track, and what is missing.
    let (code, text, j) = check(&with, &[]);
    assert_eq!(
        (code, &j["reason"], &j["track"], &j["on_track"]),
        (3, &json!("no_block"), &Value::Null, &json!(on))
    );
    assert!(
        text.contains("Give the one for sta/0x02 with --block")
            && text.contains("in place of sta/0x02, race"),
        "{text}"
    );
    let (code, text, j) = check(&with, &["--block", &higher]);
    assert_eq!((code, &j["reason"]), (3, &json!("no_block")));
    assert!(
        text.contains("has another shape than the one of this drive"),
        "{text}"
    );
    // The game's own drive needs none, and another block does not disturb it.
    assert_eq!(check(&without, &["--block", &hill]).0, 0);

    // An own track with the hill, its layout in the file: the block is enough.
    let pieces = [
        [4, 0, 5, 0, 5],
        [2, 0, 5, 0, 7],
        [2, 0, 5, 0, 8],
        [2, 0, 5, 0, 9],
        [1, 0, 0, 0, 0],
    ];
    let own = custom::Packed {
        track_name: custom::name("QXSECRET"),
        environment: 0,
        pieces: pieces.to_vec(),
        ..custom::Packed::race()
    };
    let packed = f.file("own.trk", &own.pack());
    let mine = f.path("mine.bin");
    let args = [
        "ghosts",
        "drive",
        &rom,
        &packed,
        &list,
        "-o",
        &mine,
        "--from-go",
        "--packed",
        "--block",
        &hill,
        "--include-track",
    ];
    let text = good(&args);
    assert!(text.contains("can see which belong to one track"), "{text}");
    let (code, text, j) = check(&mine, &["--block", &hill]);
    assert!(
        code == 0 && text.contains("own track, in the file with a block of your own"),
        "{text}"
    );
    assert_eq!(j["includes_track"], true);
    let (code, _, j) = check(&mine, &[]);
    assert_eq!((code, &j["reason"]), (3, &json!("no_block")));
    // Without the layout it takes the track as well.
    good(&[
        "ghosts",
        "drive",
        &rom,
        &packed,
        &list,
        "-o",
        &mine,
        "--from-go",
        "--packed",
        "--block",
        &hill,
        "--force",
    ]);
    assert_eq!(check(&mine, &["--block", &hill]).2["reason"], "no_track");
    assert_eq!(check(&mine, &["--block", &hill, "--packed", &packed]).0, 0);

    // One of the game's with a hill on it stays the game's: its layout does not go into a file.
    let (code, _, err) = tmds(&[
        "ghosts",
        "drive",
        &rom,
        on,
        &list,
        "-o",
        &f.path("x.bin"),
        "--block",
        &hill,
        "--include-track",
    ]);
    assert!(code == 1 && err.contains("your own tracks"), "{err}");
    for (track, blocks, says) in [
        ("puz/easy/0", &[&hill][..], "puzzles cannot be driven"),
        ("des/easy/0", &[&hill], "des/easy/0 has no sta/0x02"),
        (on, &[&hill, &higher], "only one can take its place"),
    ] {
        let x = f.path("x.bin");
        let mut args = vec!["ghosts", "drive", &rom, track, &list, "-o", &x];
        blocks
            .iter()
            .for_each(|b| args.extend(["--block", b.as_str()]));
        let (code, _, err) = tmds(&args);
        assert!(code == 1 && err.contains(says), "{track}: {err}");
    }
}

/// Everything that goes without the game, so that it is tried everywhere: a new block with its size, versions, what is left out, whose it is, and what a stranger's file says.
#[test]
fn blocks_without_the_game() {
    let f = Folder::new("alone");
    let given = |high: f64, more: Value| -> String {
        let mut v = block(high);
        v.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        v.to_string()
    };
    let make = |out: &str, shapes: Option<&str>, more: &[&str]| {
        let out = f.path(out);
        let file = shapes.map(|s| f.file("x.json", s.as_bytes()));
        let mut args = vec!["blocks", "make"];
        args.extend(file.as_deref());
        args.extend(["-o", &out, "--date", "2026-12-24"]);
        args.extend(more);
        let (code, text, err) = tmds(&args);
        (code, text + &err, out)
    };
    let check = |path: &str| -> Value {
        serde_json::from_str(&good(&["blocks", "check", path, "--json"])).expect("JSON")
    };
    let (code, text, _) = make("a", Some(&given(1.0, json!({}))), &[]);
    assert!(code == 1 && text.contains("\"size\": [1, 1, 1]"), "{text}");
    let jo = json!({ "size": [1, 1, 1], "author": "Jo", "licence": "CC-BY-NC-4.0" });
    let (code, text, one) = make("one.tmdsblock", Some(&given(1.0, jo)), &[]);
    assert_eq!(code, 0, "{text}");
    for part in [
        "nobody can say here: its shapes are compared only with --game.",
        "Stadium's own blocks: half have up to 105, the largest 360",
        "Without --game nobody has compared it",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
    let first = check(&one);
    assert_eq!(
        (
            &first["something_of_the_game"],
            &first["compared_with_the_game"]
        ),
        (&json!("nobody_can_say"), &json!(false))
    );

    // Another shape: another version, and drives belong to the one before. Whose it is does not change on the way.
    let (_, text, two) = make(
        "two.tmdsblock",
        Some(&given(2.0, json!({}))),
        &["--new-version-of", &one],
    );
    assert!(
        text.contains("Drives on the version before don't count on this one. Keep that file"),
        "{text}"
    );
    let (code, text, _) = make(
        "b",
        Some(&given(2.0, json!({ "author": "Kim" }))),
        &["--new-version-of", &one],
    );
    assert!(
        code == 1 && text.contains("by Jo") && text.contains("--based-on instead"),
        "{text}"
    );
    let (code, text, _) = make(
        "c",
        Some(&given(2.0, json!({ "size": [2, 1, 1] }))),
        &["--new-version-of", &one],
    );
    assert!(code == 1 && text.contains("another size"), "{text}");

    // Based on it: who had a part in it stays said, and a licence that allows more is told.
    let kim = |licence: &str| {
        json!({ "name": "Large hill", "author": "Kim", "licence": licence }).to_string()
    };
    let (_, text, three) = make(
        "three.tmdsblock",
        Some(&kim("CC-BY-4.0")),
        &["--based-on", &two],
    );
    assert!(
        text.contains("Based on:   Small hill, version 2 by Jo, CC-BY-NC-4.0"),
        "{text}"
    );
    assert!(
        text.contains(
            "allows more than that of the block it is based on, or something else: ask Jo first"
        ),
        "{text}"
    );
    let (_, text, _) = make(
        "four.tmdsblock",
        Some(&kim("CC-BY-NC-4.0")),
        &["--based-on", &two],
    );
    assert!(!text.contains("allows more"), "{text}");
    let (_, text, five) = make("five.tmdsblock", None, &["--based-on", &three]);
    assert!(text.contains("Based on:   Large hill, version 1 by Kim, CC-BY-4.0\n  and that: Small hill, version 2 by Jo, CC-BY-NC-4.0"), "{text}");
    assert_eq!(check(&five)["based_on"].as_array().unwrap().len(), 2);

    // A look comes in and goes out again, and so does a shape.
    let names: Vec<Value> = (0..70)
        .map(|i| json!({ "name": format!("Part {i:02}") }))
        .collect();
    let look = json!({ "nodes": [{ "extras": { "tmds": { "role": "block", "block": "sta/0x02\u{1b}[31m" } } }], "meshes": names });
    let look = f.file("look.glb", &glb(&look.to_string()));
    let (_, text, six) = make(
        "six.tmdsblock",
        None,
        &["--new-version-of", &one, "--raised-look", &look],
    );
    assert!(
        text.contains("made from something unknown of the game") && !text.contains('\u{1b}'),
        "{text}"
    );
    assert!(
        text.contains("Part 49 and 20 more") && !text.contains("Part 50"),
        "{text}"
    );
    assert!(
        text.contains("a photo often says where and when it was taken"),
        "{text}"
    );
    let j = check(&six);
    assert_eq!(
        (
            &j["something_of_the_game"],
            &j["looks_made_from_unknown"],
            &j["names_in_looks_more"]
        ),
        (&json!("yes"), &json!(true), &json!(20))
    );
    assert_eq!(j["says_made_from"], json!([null]));
    let without = [
        "--new-version-of",
        &six,
        "--without",
        "raised-look",
        "--without",
        "raised-shape",
    ];
    let (_, text, seven) = make("seven.tmdsblock", None, &without);
    assert!(
        text.contains("Keep that file") && !text.contains("\nRaised:"),
        "{text}"
    );
    let j = check(&seven);
    assert_eq!(j["parts"].as_array().unwrap().len(), 1);
    assert_eq!(j["something_of_the_game"], "yes", "a version before was");
    let (code, text, _) = make(
        "d",
        None,
        &["--new-version-of", &seven, "--without", "ground-shape"],
    );
    assert!(
        code == 1 && text.contains("at least one shape or one look"),
        "{text}"
    );
}

/// A ready shape by name, the recipe that comes out of it, and the same block out of that again.
#[test]
#[ignore = "needs TMDS_ROM"]
fn a_block_is_lifted() {
    use tmds_core::blocks::{BlockFile, Ground, lift::FIELDS};
    let (f, rom) = (Folder::new("lift"), rom());
    let open = |path: &str| BlockFile::read(&std::fs::read(path).unwrap()).unwrap();
    let sums = |b: &BlockFile| {
        let parts = [&b.block.ground, &b.block.raised];
        parts.map(|p| p.shape.as_ref().map(|s| s.sum()))
    };
    let shape = |block: &str, shape: &str, out: &str, more: &[&str]| {
        let mut args = vec!["blocks", "lift", "--game", &rom, "--name", "Up"];
        args.extend(["--date", "2026-12-24", "--block", block, "--shape", shape]);
        args.extend(["-o", out]);
        args.extend(more);
        tmds(&args)
    };
    let one = f.path("one.tmdsblock");
    let (code, text, err) = shape("sta/0x02", "jump", &one, &[]);
    assert_eq!((code, &err[..]), (0, ""));
    for part in [
        "was made from the game's block sta/0x02",
        "on the ground, 140 km/h: flies, lands well",
        "raised, 259 km/h: flies, lands well",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
    // The recipe is known here, so nothing in the file is from a newer version.
    assert!(!text.contains("newer version"), "{text}");
    let first = open(&one);
    let recipe = first.recipe().unwrap().unwrap();
    // Two shapes, and what is seen of them.
    let names: Vec<&str> = recipe.made.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        ["ground.glb", "ground.hzc", "raised.glb", "raised.hzc"]
    );
    for (raised, part) in [(false, &first.block.ground), (true, &first.block.raised)] {
        assert!(recipe.has_made_look(raised, part.look.as_ref().unwrap()));
        assert!(!recipe.has_made_look(!raised, part.look.as_ref().unwrap()));
    }
    for part in [
        "The file says that it was made from the game's block sta/0x02.",
        "not for giving away",
        "Its look comes along into a copy of the game.\n  - A DS draws on the ground ",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
    // One sees what one drives on.
    assert!(
        !text.contains("floats")
            && !text.contains("sinks up to")
            && !text.contains("no look of its own"),
        "{text}"
    );
    let again = |recipe: &[u8], out: &str| {
        let recipe = f.file("recipe.json", recipe);
        tmds(&[
            "blocks", "lift", &recipe, "--game", &rom, "--name", "Up", "-o", out,
        ])
    };
    let two = f.path("two.tmdsblock");
    assert_eq!(again(&recipe.write(), &two).0, 0);
    assert_eq!(sums(&open(&two)), sums(&first));

    // Somebody has changed it by hand: `made` is of another shape then.
    let mut changed = recipe.clone();
    changed.heights[40] += 10;
    let three = f.path("three.tmdsblock");
    let (code, _, err) = again(&changed.write(), &three);
    assert!(
        code == 1 && err.contains("ground.hzc comes out otherwise"),
        "{err}"
    );
    changed.made.clear();
    // With a boost, and the engine off.
    let mut fields = vec![None; FIELDS * FIELDS];
    fields[3 * FIELDS + 4] = Some(Ground::Boost);
    fields[4 * FIELDS] = Some(Ground::EngineOff);
    changed.grounds = Some((1, fields));
    let (code, text, err) = again(&changed.write(), &three);
    assert_eq!((code, &err[..]), (0, ""));
    assert!(
        text.contains("SpeedBoost 2") && text.contains("the engine stays off until"),
        "{text}"
    );
    assert_ne!(sums(&open(&three)), sums(&first));

    // Holes, and an end that is open.
    let mut open_end = recipe.clone();
    open_end.made.clear();
    open_end.heights = (0..81).map(|n| (n / 9 * 25) as i16).collect();
    let mut holes = vec![false; FIELDS * FIELDS];
    holes[4 * FIELDS + 4] = true;
    open_end.holes = Some((1, holes));
    let (code, text, _) = again(&open_end.write(), &f.path("four.tmdsblock"));
    assert_eq!(code, 0);
    for part in [
        "leaves is 2.0 m higher than the road there: from there a car hits it",
        "On the ground there are no holes",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }

    // A dip changes nothing on the ground, so that stays the game's.
    let dip = f.path("dip.tmdsblock");
    let (code, text, _) = shape("sta/0x02", "dip", &dip, &["--height", "0.5"]);
    assert!(
        code == 0 && text.contains("on the ground: nothing changes there"),
        "{text}"
    );
    assert!(matches!(sums(&open(&dip)), [None, Some(_)]));
    // What cannot be, in a sentence, and no file.
    let no = f.path("no.tmdsblock");
    for (block, what, more, why) in [
        ("ral/0x02", "dip", &[][..], "no dip there"),
        ("sta/0x02", "loop", &[], "There are hill, ramp, jump"),
        ("sta/0x02", "hill", &["--height", "12"], "can be up to 11 m"),
        ("sta/0x02", "hill", &["--length", "40"], "up to 32 m long"),
        ("sta/0xfe", "hill", &[], "there is no block sta/0xfe"),
    ] {
        let (code, _, err) = shape(block, what, &no, more);
        assert!(code == 1 && err.contains(why), "{block} {what}: {err}");
    }
    assert!(!Path::new(&no).exists());
    // Too high: told, not refused.
    let (code, text, _) = shape("sta/0x02", "table", &no, &["--height", "11"]);
    assert!(
        code == 0 && text.contains("the car may sink into it"),
        "{text}"
    );
}

/// The whole way into a copy of the game: said first, then written, never over anything, and the patch gives the same.
#[test]
#[ignore = "needs TMDS_ROM"]
fn blocks_come_into_a_copy_of_the_game() {
    use tmds_core::{game_copy::bps, rom::Rom, vfs::Vfs};
    let (f, rom) = (Folder::new("copy"), rom());
    let made = |name: &str, stands_for: &str, high: f64, more: &[&str]| {
        let mut v =
            json!({ "stands_for": stands_for, "name": name, "unit": "m", "ground": hill(high) });
        if stands_for != "sta/0x02" {
            v["raised"] = hill(high);
        }
        let (shapes, out) = (
            f.file("x.json", v.to_string().as_bytes()),
            f.path(&format!("{name}.tmdsblock")),
        );
        good(
            &[
                &["blocks", "make", &shapes, "--game", &rom, "-o", &out],
                more,
            ]
            .concat(),
        );
        out
    };
    let into = |args: &[&str]| tmds(&[&["blocks", "into-game", "--game", &rom], args].concat());
    let (one, two) = (
        made("One", "sta/0x02", 1.0, &[]),
        made("Two", "sta/0xc9", 2.0, &[]),
    );

    // Without a place for it nothing is written.
    let (code, text, err) = into(&[&one, &two]);
    assert_eq!((code, &err[..]), (0, ""));
    for part in [
        "One, version 1, no licence said, takes the place of sta/0x02.\n  Driven on: yours on the ground; the game's at the other height\n  Seen: the game's block, since yours has no look. You drive over your shape, but see the game's",
        "Two, version 1, no licence said, takes the place of sta/0xc9.\n  Driven on: yours\n",
        "KB if it stands there on the ground and raised. If several touch each other, ",
        "\n  None of the game's tracks has sta/0xc9",
        "the game's editor first, which has 330 KB less than a race",
        "\n18 of the game's 123 tracks change: sta/practice/2",
        "Their medals and ghosts were driven on the game's blocks",
        "Room in the game: it fits, and 1",
        "The fullest of the game's races in Stadium has about 150 KB left",
        "Nothing was written",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }

    let (copy, patch) = (f.path("my.nds"), f.path("my.bps"));
    let (code, text, err) = into(&[&one, &two, "-o", &copy, "--patch", &patch]);
    assert_eq!((code, &err[..]), (0, ""), "{text}");
    assert!(
        text.contains("compared byte for byte")
            && text.contains("never on a DS, DSi or 3DS")
            && text.contains("copy your save, and call that the same")
            && text.contains("One: nobody has said a licence for it"),
        "{text}"
    );
    let (game, made_copy) = (std::fs::read(&rom).unwrap(), std::fs::read(&copy).unwrap());
    let small = std::fs::read(&patch).unwrap();
    assert!(
        small.len() < 8000 && bps::apply(&game, &small).unwrap() == made_copy,
        "{}",
        small.len()
    );
    let there = Rom::parse_unverified(&made_copy).unwrap();
    let there = Vfs::from_rom(&there).unwrap();
    let file = |path: &str| there.read_path(path).unwrap().into_owned();
    let shape = |path: &str| {
        let j: Value = serde_json::from_str(&good(&["blocks", "check", path, "--json"])).unwrap();
        j["parts"][0]["shape"]["sha1"].as_str().unwrap().to_owned()
    };
    let sum = |path: &str| tmds_core::rom::sha1_hex(&file(path));
    assert_eq!(sum("graphics/tracks/sta/straightground.hzc"), shape(&one));
    for path in ["speedtrapleftground", "speedtrapleftair"] {
        assert_eq!(sum(&format!("graphics/tracks/sta/{path}.hzc")), shape(&two));
    }

    // A block of Rally on pillars: what everybody should know who has raised ones beside each other.
    let turbo = f.file(
        "turbo.json",
        json!({ "stands_for": "ral/0x4c", "name": "Turbo", "unit": "m", "raised": hill(1.0) })
            .to_string()
            .as_bytes(),
    );
    let turbo_block = f.path("turbo.tmdsblock");
    let text = good(&["blocks", "make", &turbo, "--game", &rom, "-o", &turbo_block]);
    let note = "one of them can lose a pillar, and a car drives through it";
    assert!(
        text.contains(note) && !good(&["blocks", "check", &one, "--game", &rom]).contains(note),
        "{text}"
    );
    let j: Value = serde_json::from_str(&good(&[
        "blocks",
        "check",
        &turbo_block,
        "--game",
        &rom,
        "--json",
    ]))
    .unwrap();
    assert_eq!(j["has_pillars"], true);

    // Never over anything, and then the other one is not written either.
    let other = f.path("other.bps");
    let (code, _, err) = into(&[&one, "-o", &copy, "--patch", &other]);
    assert!(
        code == 1 && err.contains("nothing is ever overwritten") && !Path::new(&other).exists(),
        "{err}"
    );
    let (code, _, err) = into(&[&one, "-o", &rom]);
    assert!(
        code == 1 && err.contains("cannot be called like your game"),
        "{err}"
    );
    let (code, _, err) = into(&[&one, "-o", &other, "--patch", &other]);
    assert!(
        code == 1 && err.contains("two names") && !Path::new(&other).exists(),
        "{err}"
    );
    assert!(std::fs::read(&rom).unwrap() == game && std::fs::read(&copy).unwrap() == made_copy);

    // A copy is not the game: whoever opens it is told what it is.
    let (code, _, err) = tmds(&["blocks", "into-game", "--game", &copy, &one]);
    assert!(
        code == 1
            && err.contains("this is a changed copy of the game, or a damaged one")
            && err.contains("Open the original"),
        "{err}"
    );

    // Two for one number; and what has a look goes into no patch.
    let (code, _, err) = into(&[&one, &made("Three", "sta/0x02", 2.0, &[])]);
    assert!(
        code == 1 && err.contains("One and Three both stand for sta/0x02"),
        "{err}"
    );
    let look = f.file("look.glb", &red_square());
    let four = made("Four", "sta/0x02", 1.0, &["--ground-look", &look]);
    let (code, text, _) = into(&[&four]);
    assert!(
        code == 0 && text.contains("  Seen: yours on the ground"),
        "{text}"
    );
    let (code, _, err) = into(&[&four, "--patch", &other]);
    assert!(
        code == 1
            && err.contains("no patch with Four: nobody can say")
            && !Path::new(&other).exists(),
        "{err}"
    );

    // The patch alone says what everybody has to know, too; in it stands what the block's file says, and nothing of this computer.
    let mine = json!({ "author": "Kim <k&k>", "licence": "ask" }).to_string();
    let mine = f.file("mine.json", mine.as_bytes());
    let five = f.path("five.tmdsblock");
    good(&["blocks", "make", &mine, "--based-on", &one, "-o", &five]);
    let alone = f.path("alone.bps");
    let (code, text, err) = into(&[&five, "--patch", &alone]);
    assert_eq!((code, &err[..]), (0, ""), "{text}");
    for part in [
        "One, version 1 by Kim <k&k>, ask, takes",
        "nothing of the game was found in them",
        "never on a DS, DSi or 3DS",
        "Give the copy a name of its own",
        "One: its licence says to ask first. If it isn't yours, ask Kim <k&k> before",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
    let bytes = std::fs::read(&alone).unwrap();
    let has = |what: &str| bytes.windows(what.len()).any(|w| w == what.as_bytes());
    assert!(has(
        r#"<block name="One" version="1" stands-for="sta/0x02" author="Kim &lt;k&amp;k&gt;" licence="ask"/>"#
    ));
    assert!(
        has("never on a DS, DSi or 3DS")
            && has("copy your save")
            && !has("QXVISITOR")
            && !has("five.tmdsblock")
    );

    // A block with something of the game in it comes into a copy, and into no patch.
    let hzc = {
        let game = Rom::open(&game).unwrap();
        let bytes = Vfs::from_rom(&game)
            .unwrap()
            .read_path("graphics/tracks/sta/straightground.hzc")
            .unwrap()
            .into_owned();
        tmds_core::hzc::Hzc::parse(&bytes).unwrap()
    };
    let triangles: Vec<Value> = hzc
        .triangles
        .iter()
        .map(|t| json!([t[0], t[1], t[2], 0]))
        .collect();
    let theirs = json!({ "stands_for": "sta/0x02", "name": "Theirs", "unit": "raw", "ground": { "corners": hzc.vertices, "triangles": triangles } });
    let (theirs, six) = (
        f.file("theirs.json", theirs.to_string().as_bytes()),
        f.path("six.tmdsblock"),
    );
    good(&["blocks", "make", &theirs, "--game", &rom, "-o", &six]);
    assert_eq!(into(&[&six]).0, 0);
    let (code, _, err) = into(&[&six, "--patch", &other]);
    assert!(
        code == 1
            && err.contains("no patch with Theirs: something of the game is in it")
            && !Path::new(&other).exists(),
        "{err}"
    );

    // The copy cannot be written, but the patch was: that is said.
    let nowhere = f.0.join("nowhere").join("x.nds");
    let (code, _, err) = into(&[&one, "--patch", &other, "-o", nowhere.to_str().unwrap()]);
    assert!(
        code == 1
            && err.contains("The patch is there, and it is good: ")
            && err.contains("other.bps"),
        "{err}"
    );
    assert!(bps::apply(&game, &std::fs::read(&other).unwrap()).is_ok());
    let twice = format!("{}/./MY2.nds", f.0.to_str().unwrap());
    let (code, _, err) = into(&[&one, "-o", &f.path("my2.nds"), "--patch", &twice]);
    assert!(
        code == 1 && err.contains("two names") && !Path::new(&f.path("my2.nds")).exists(),
        "{err}"
    );

    // A save that would belong to the copy, and the game's own name: refused before anything is worked out.
    let save = f.file("Mine.sav", b"somebody's");
    let (code, _, err) = into(&[&one, "-o", &f.path("mine.nds")]);
    assert!(
        code == 1
            && err.contains("Mine.sav: this save would belong to the copy")
            && err.contains("only then copy your save"),
        "{err}"
    );
    assert!(
        !Path::new(&f.path("mine.nds")).exists() && std::fs::read(&save).unwrap() == b"somebody's"
    );
    let same = f.path(Path::new(&rom).file_name().unwrap().to_str().unwrap());
    let (code, _, err) = into(&[&one, "-o", &same]);
    assert!(
        code == 1 && err.contains("cannot be called like your game") && !Path::new(&same).exists(),
        "{err}"
    );

    // A file that cannot be the game is not read to its end.
    let large = f.path("large.nds");
    std::fs::File::create(&large)
        .unwrap()
        .set_len(3 << 30)
        .unwrap();
    let (code, _, err) = tmds(&["blocks", "into-game", "--game", &large, &one]);
    assert!(
        code == 1 && err.contains("more than the 33554432 it can have"),
        "{err}"
    );

    // What a car falls through is said here as well.
    let holes = json!({ "stands_for": "sta/0x02", "name": "Holes", "unit": "m", "ground": { "corners": [[-16, 0, -16], [-16, 0, 16], [16, 0, 16], [16, 0, -16]], "triangles": [[0, 2, 1, 0], [0, 3, 2, 0]] } });
    let (holes, seven) = (
        f.file("holes.json", holes.to_string().as_bytes()),
        f.path("seven.tmdsblock"),
    );
    good(&["blocks", "make", &holes, "--game", &rom, "-o", &seven]);
    let (_, text, _) = into(&[&seven]);
    assert!(text.contains("\n  - On the ground: "), "{text}");

    // `check` says it from the start.
    let j: Value =
        serde_json::from_str(&good(&["blocks", "check", &one, "--game", &rom, "--json"])).unwrap();
    assert_eq!(
        (&j["fits_into_the_game"], &j["looks_come_into_the_game"]),
        (&json!(true), &json!(false))
    );
    assert!(j["tracks_of_the_game"][0]["memory_more_kb"].is_i64());
    let text = good(&["blocks", "check", &four, "--game", &rom]);
    assert!(
        text.contains("Room in the game: it fits")
            && text.contains("Its look comes along into a copy of the game"),
        "{text}"
    );
}

/// Whoever has a look of their own learns before driving where it is not what one drives on, and what of the game is in it: in words with the place, and for programs.
#[test]
#[ignore = "needs TMDS_ROM"]
fn looks_are_compared_with_the_ground_and_the_game() {
    let (f, rom) = (Folder::new("compared"), rom());
    let square = f.file("red.glb", &red_square());
    let flat = json!({
        "corners": [[-16, 0, -16], [-16, 0, 16], [16, 0, 16], [16, 0, -16]],
        "triangles": [[0, 1, 2, "tarmac"], [0, 2, 3, "tarmac"]],
    });
    let make = |v: &Value, out: &str, more: &[&str]| {
        let shapes = f.file("x.json", v.to_string().as_bytes());
        let out = f.path(out);
        good(
            &[
                &["blocks", "make", &shapes, "--game", &rom, "-o", &out],
                more,
            ]
            .concat(),
        );
        out
    };
    let check = |file: &str, with_game: bool| -> (String, Value) {
        let game: &[&str] = if with_game { &["--game", &rom] } else { &[] };
        let text = good(&[&["blocks", "check", file], game].concat());
        let j = good(&[&["blocks", "check", file, "--json"], game].concat());
        (text, serde_json::from_str(&j).expect("JSON"))
    };

    // What is seen is a metre above the road.
    let v = json!({ "stands_for": "sta/0x02", "name": "Low", "unit": "m", "raised": flat });
    let low = make(&v, "low.tmdsblock", &["--raised-look", &square]);
    let (text, j) = check(&low, true);
    for part in [
        "the car sinks up to 1.0 m into what is seen, on about 1024 square metres, at x 0.2 m, y 0.0 m, z 0.2 m.",
        "nobody can say here: its look was compared with the game's, and has no pictures. Nothing was found, but a picture that was cut out",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
    let part = &j["parts"][0];
    let found = &part["findings"][0];
    assert_eq!(
        (
            &found["code"],
            &found["apart_raw"],
            &found["area"],
            &found["places"]
        ),
        (&json!("sinks_in"), &json!(4096), &json!(1024), &json!(1))
    );
    assert_eq!(found["at_raw"][1], 0);
    assert_eq!(part["seen_compared_with_driven"], true);
    assert_eq!(j["something_of_the_game"], "nobody_can_say");
    let compared = json!([{
        "height": "raised", "far": false, "pictures": 0, "pictures_not_read": 0, "pictures_of_the_game": [], "shapes": true, "shape_copied_from": null,
    }]);
    assert_eq!(j["looks_compared"], compared);
    // `into-game` says it as well, before anybody has to ask.
    let text = good(&["blocks", "into-game", &low, "--game", &rom]);
    assert!(
        text.contains("  - Raised: the car sinks up to 1.0 m"),
        "{text}"
    );

    // Without the game it is said that nobody has compared it.
    let (text, j) = check(&low, false);
    assert!(
        text.contains(
            "Whether one sees what one drives on, nobody can say here: that needs --game."
        ),
        "{text}"
    );
    assert_eq!(j["parts"][0]["seen_compared_with_driven"], false);
    assert_eq!(j["looks_compared"], Value::Null);

    // One of the game's looks from a program that keeps no notes: it is known all the same.
    let theirs = f.file("theirs.glb", &a_look_of_the_game(&rom));
    let v = json!({ "stands_for": "sta/0x07", "name": "Theirs" });
    let theirs = make(&v, "theirs.tmdsblock", &["--ground-look", &theirs]);
    let (text, j) = check(&theirs, true);
    assert_eq!(
        (&j["looks_made_from"], &j["something_of_the_game"]),
        (&json!([]), &json!("yes"))
    );
    let look = &j["looks_compared"][0];
    assert!(
        look["shape_copied_from"]["same_triangles"].as_u64() > Some(50),
        "{look}"
    );
    let pictures = look["pictures_of_the_game"].as_array().expect("a list");
    assert!(pictures.len() > 1 && pictures.iter().all(|p| p["is_the_same"] == true));
    for part in [
        "triangles of its look on the ground are exactly those of the game's ",
        "10 of the 11 pictures in its look on the ground are the game's.",
        "not for giving away",
    ] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
    // It is the game's own block in its own place: what is seen there is what the game shows.
    assert_eq!(j["parts"][0]["findings"], json!([]), "{text}");
    let patch = f.path("theirs.bps");
    let (code, _, err) = tmds(&[
        "blocks",
        "into-game",
        &theirs,
        "--game",
        &rom,
        "--patch",
        &patch,
    ]);
    assert!(
        code == 1 && err.contains("no patch with Theirs: ") && !Path::new(&patch).exists(),
        "{err}"
    );
}

/// The finish of the Stadium as this toolkit saves it, with everything renamed by which our notes are known.
fn a_look_of_the_game(rom: &str) -> Vec<u8> {
    use tmds_core::{cars::CarLibrary, rom::Rom, tracks::TrackLibrary, vfs::Vfs};
    use tmds_models::open::{Game, Subject};
    let data = std::fs::read(rom).expect("the ROM");
    let rom = Rom::open(&data).expect("the ROM");
    let vfs = Vfs::from_rom(&rom).expect("its files");
    let library = TrackLibrary::from_rom(&rom, &vfs).expect("its tracks");
    let read = |p: &str| vfs.read_path(p).ok().map(|b| b.into_owned());
    let game = Game {
        catalog: &library.catalog,
        cars: &CarLibrary::from_vfs(&vfs).expect("its cars"),
        colours: &tmds_models::race_colours(&read).expect("its colours"),
        read: &read,
    };
    let finish = Subject::Block {
        environment: tmds_core::pieces::Environment::Stadium,
        id: 0x07,
        turn: 0,
        raised: None,
    };
    let thing = finish.as_saved(&game, "race").expect("the finish");
    let saved = thing.write(tmds_models::Light::Game, thing.first_look());
    let mut glb = saved.expect("a file").bytes;
    let long = u32::from_le_bytes(glb[12..16].try_into().expect("four")) as usize;
    let words = &mut glb[20..20 + long];
    for at in 0..words.len() - 6 {
        if words[at..].starts_with(b"\"tmds\"") {
            words[at + 1..at + 5].copy_from_slice(b"none");
        }
    }
    glb
}

/// The block editor's paint: the real game would show road where the car drives on grass. That is refused with the way out, and `check` says it with the place. A plain hill is not refused, and
/// it is said that nobody sees it there.
#[test]
#[ignore = "needs TMDS_ROM"]
fn paint_that_nobody_would_see_is_refused() {
    use tmds_core::blocks::{BlockFile, Ground, lift::FIELDS};
    let (f, rom) = (Folder::new("paint"), rom());
    let hill = f.path("hill.tmdsblock");
    let lift = [
        "blocks", "lift", "--game", &rom, "--name", "Up", "--block", "sta/0x02", "--shape", "hill",
        "-o", &hill,
    ];
    good(&lift);
    let into = |file: &str, more: &[&str]| {
        tmds(&[&["blocks", "into-game", file, "--game", &rom], more].concat())
    };
    // With its look it is seen there.
    let (code, text, err) = into(&hill, &[]);
    assert_eq!((code, &err[..]), (0, ""));
    assert!(
        text.contains("Seen: yours.\n") && text.contains("A DS draws on the ground "),
        "{text}"
    );
    let bare = |file: &str, out: &str| {
        let out = f.path(out);
        good(&[
            "blocks",
            "make",
            "--game",
            &rom,
            "--new-version-of",
            file,
            "--without",
            "ground-look",
            "--without",
            "raised-look",
            "-o",
            &out,
        ]);
        out
    };
    // As the versions before made it, and the block editor still does.
    let (code, text, err) = into(&bare(&hill, "bare.tmdsblock"), &[]);
    assert_eq!((code, &err[..]), (0, ""));
    let says = "The real game does not show what you have lifted: one sees its own block as it was, and the car drives over your hill as if through the air.";
    assert!(text.contains(says), "{text}");

    let first = BlockFile::read(&std::fs::read(&hill).unwrap()).unwrap();
    let painted = |ground: Ground, out: &str| {
        let mut recipe = first.recipe().unwrap().unwrap();
        recipe.made.clear();
        let mut fields = vec![None; FIELDS * FIELDS];
        fields[3 * FIELDS + 4] = Some(ground);
        recipe.grounds = Some((1, fields));
        let recipe = f.file("recipe.json", &recipe.write());
        let out = f.path(out);
        good(&[
            "blocks", "lift", &recipe, "--game", &rom, "--name", "Green", "-o", &out,
        ]);
        out
    };
    let green = painted(Ground::Grass, "green.tmdsblock");
    let copy = f.path("green.nds");
    let (code, text, err) = into(&green, &[]);
    assert_eq!((code, &err[..]), (0, ""));
    assert!(!text.contains("drives on grass and sees road"), "{text}");
    let j = good(&["blocks", "check", &green, "--game", &rom, "--json"]);
    let j: Value = serde_json::from_str(&j).unwrap();
    assert_eq!(
        (&j["something_of_the_game"], &j["says_made_from"]),
        (&json!("yes"), &json!(["sta/0x02"]))
    );
    let ds = j["looks_on_the_ds"].as_array().unwrap();
    assert_eq!(ds.len(), 4, "near and far, at both heights");
    assert!(
        ds.iter()
            .all(|l| l["polygons"].as_u64() > Some(4)
                && l["corners"].as_u64() > l["polygons"].as_u64()),
        "{ds:?}"
    );
    // And never in a patch.
    let patch = f.path("green.bps");
    let (code, _, err) = into(&green, &["--patch", &patch]);
    assert!(
        code == 1 && err.contains("something of the game is in it") && !Path::new(&patch).exists(),
        "{err}"
    );
    let green = bare(&green, "plain-green.tmdsblock");
    let (code, _, err) = into(&green, &["-o", &copy]);
    for part in [
        "Green: its painted ground would not be seen. On the ground: in the real game one drives on grass and sees road,",
        "on about 16 square metres, at x ",
        "`tmds blocks lift` with the recipe.json out of its file makes it anew",
        "and `--ground-look`",
    ] {
        assert!(code == 1 && err.contains(part), "no {part:?} in {err}");
    }
    assert!(!Path::new(&copy).exists());
    let text = good(&["blocks", "check", &green, "--game", &rom]);
    assert!(
        text.contains("It does not come into a copy of the game as it is: its painted ground"),
        "{text}"
    );
    let j = good(&["blocks", "check", &green, "--game", &rom, "--json"]);
    let j: Value = serde_json::from_str(&j).unwrap();
    for part in j["parts"].as_array().unwrap() {
        let mut all = part["findings"].as_array().unwrap().iter();
        let found = all
            .find(|f| f["code"] == "other_ground_than_seen")
            .expect("it");
        assert_eq!((&found["area"], &found["places"]), (&json!(16), &json!(1)));
        assert!(
            found["at_raw"][1].as_i64() > Some(0),
            "up on the hill: {found}"
        );
    }
    // Road on the road is no other ground.
    let road = painted(Ground::Road, "road.tmdsblock");
    assert_eq!(into(&road, &[]).0, 0);
    // With looks of its own at both heights it is somebody's own to say what is seen.
    let square = f.file("red.glb", &red_square());
    let seen = f.path("seen.tmdsblock");
    let make = [
        "blocks",
        "make",
        "--game",
        &rom,
        "--new-version-of",
        &green,
        "--ground-look",
        &square,
        "--raised-look",
        &square,
        "-o",
        &seen,
    ];
    good(&make);
    let (code, _, err) = into(&seen, &[]);
    assert_eq!((code, &err[..]), (0, ""));
}
