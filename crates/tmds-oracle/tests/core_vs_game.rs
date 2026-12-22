//! L2: tmds-core's VFS lookup against the game's own code, on the ROM's whole index and on synthetic indices.
//!
//! tmds-core's `VfsIndex::find` = the game's `normalizePath` + `PackedFileIndex::find`. The oracle runs both game
//! functions, host-built from the decompilation (`normalizePath` is cut out of `src/io/file_system.cpp` at build
//! time, see `build.rs`). Not run: the copy `FileSystem::open`/`exists`/`getFileSize` make into `char buf[0x80]`
//! before `normalizePath`, which truncates long paths; that and the other intentional differences are pinned
//! down by `intentional_divergences` below.
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR` (and, for the ROM test,
//! `TMDS_ROM`).

mod common;

use std::collections::BTreeSet;

use common::{central_directory, game_normalize, nitrofs_root_file, rom_bytes, synthetic_vfs};
use tmds_core::vfs::{NodeKind, VfsDat, VfsIndex};
use tmds_oracle::{GameIndex, OracleError, game_code_built, game_normalize_path};

/// The word index the game's `find` gives a directory (`wordIndex` 0x7fff).
const DIR_WORD_INDEX: u32 = 0x7fff;

/// What the core's lookup says, in the game's terms: the word index of the entry it ends on.
fn core_word_index(index: &VfsIndex, path: &str) -> Option<u32> {
    let node = index.find(path)?;
    match index.kind(node)? {
        NodeKind::File { word } => Some(u32::from(word)),
        NodeKind::Dir => Some(DIR_WORD_INDEX),
    }
}

/// The game's lookup: `normalizePath` then `PackedFileIndex::find`, both the game's code.
fn game_word_index(game: &GameIndex, path: &str) -> Option<u32> {
    game.find_bytes(&game_normalize(path.as_bytes()))
        .unwrap_or_else(|e| panic!("game find {path:?}: {e}"))
}

fn built() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
}

/// Both indices from a synthetic `vfs.bin`/`vfs.dat` (our own bytes).
fn synthetic_pair(files: &[&str]) -> (GameIndex, VfsIndex) {
    let (bin, dat) = synthetic_vfs(files, 0);
    let game = GameIndex::load(&bin, dat.as_bytes()).unwrap_or_else(|e| panic!("game index: {e}"));
    let core = VfsIndex::parse(
        &bin,
        VfsDat::parse(dat.as_bytes()).unwrap_or_else(|e| panic!("vfs.dat: {e}")),
    )
    .unwrap_or_else(|e| panic!("vfs.bin: {e}"));
    (game, core)
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn core_find_agrees_with_game_find() {
    built();
    let rom = rom_bytes();
    let bin = nitrofs_root_file(&rom, "vfs.bin");
    let dat = nitrofs_root_file(&rom, "vfs.dat");
    let zip = nitrofs_root_file(&rom, "vfs.zip");

    let game = GameIndex::load(bin, dat).unwrap_or_else(|e| panic!("game index: {e}"));
    let core = VfsIndex::parse(
        bin,
        VfsDat::parse(dat).unwrap_or_else(|e| panic!("vfs.dat: {e}")),
    )
    .unwrap_or_else(|e| panic!("vfs.bin: {e}"));

    // Queries: every zip name as stored (mixed case, '/'), every directory, and variants of each.
    let (_, records) = central_directory(zip);
    let mut queries = BTreeSet::new();
    for r in &records {
        let name = r.name.clone();
        let mut at = 0;
        while let Some(i) = name[at..].find('/') {
            queries.insert(name[..at + i].to_string());
            at += i + 1;
        }
        queries.insert(name.to_ascii_uppercase());
        queries.insert(name.replace('/', "\\"));
        queries.insert(format!("/{name}"));
        queries.insert(format!("{name}/"));
        queries.insert(name.replacen('/', "//", 1));
        queries.insert(name[..name.len() - 1].to_string());
        queries.insert(format!("{name}x"));
        queries.insert(format!("{name}\u{e9}"));
        queries.insert(name);
    }
    for p in [
        "",
        "/",
        "\\",
        "nope",
        "vfs.zip",
        "graphics",
        "graphics/",
        "GRAPHICS",
        "a/b/c",
        "Graphics/\u{c9}",
    ] {
        queries.insert(p.to_string());
    }

    let mut checked = 0usize;
    let mut found = 0usize;
    for q in &queries {
        let expected = game_word_index(&game, q);
        let actual = core_word_index(&core, q);
        assert_eq!(actual, expected, "lookup of {q:?}: core vs game");
        checked += 1;
        found += usize::from(expected.is_some());
    }
    assert!(found >= records.len(), "every zip entry must resolve");
    eprintln!(
        "core vs game (normalizePath + find, both the game's code): {checked} queries agree ({found} resolve)"
    );
}

/// The game's `normalizePath` on every single byte: `/` becomes `\`, ASCII `A-Z` lower case, everything else
/// (bytes >= 0x80 included) unchanged. That is the rule tmds-core implements (`VfsIndex::find`).
#[test]
#[ignore = "needs TMDS_DECOMP_DIR at build time"]
fn game_normalize_path_byte_rule() {
    built();
    for b in 1..=0xffu8 {
        let expected = match b {
            b'/' => b'\\',
            b'A'..=b'Z' => b + 32,
            _ => b,
        };
        assert_eq!(
            game_normalize(&[b'x', b, b'Y']),
            [b'x', expected, b'y'],
            "byte {b:#04x}"
        );
    }
    // Every byte in one string (the loop runs over strlen).
    let all: Vec<u8> = (1..=0xffu8).collect();
    let out = game_normalize(&all);
    assert_eq!(out.len(), all.len());
}

/// On a synthetic index with a one-character name for every ASCII byte (upper case included, which no
/// normalized query can match) and some non-ASCII names, core and game agree on every one-character query and on
/// two-level paths with mixed separators.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR at build time"]
fn core_find_agrees_with_game_on_every_ascii_byte() {
    built();
    let mut owned: Vec<String> = (1..0x80u8)
        .filter(|&b| b != b'/' && b != b'\\')
        .map(|b| char::from(b).to_string())
        .collect();
    owned.extend(["\u{e9}", "\u{c9}", "\u{df}", "\u{3a9}"].map(String::from));
    owned.push("dir\\sub\\file.bin".into());
    let files: Vec<&str> = owned.iter().map(String::as_str).collect();
    let (game, core) = synthetic_pair(&files);

    let mut queries: Vec<String> = (1..0x80u8).map(|b| char::from(b).to_string()).collect();
    queries.extend(
        [
            "\u{e9}",
            "\u{c9}",
            "\u{df}",
            "\u{3a9}",
            "\u{3c9}",
            "DIR/Sub\\FILE.bin",
            "dir\\sub/file.bin",
            "dir//sub/file.bin",
        ]
        .map(String::from),
    );
    let mut resolved = 0usize;
    for q in &queries {
        let core_hit = core_word_index(&core, q);
        assert_eq!(core_hit, game_word_index(&game, q), "{q:?}");
        resolved += usize::from(core_hit.is_some());
    }

    // Not vacuous: both sides actually resolve, and to the right entries. (File k has word index k.)
    let word = |name: &str| {
        files
            .iter()
            .position(|f| *f == name)
            .and_then(|k| u32::try_from(k).ok())
    };
    // Every one-character ASCII query but '/' and '\' resolves (upper case folds to lower), plus é, É, ß, Ω
    // and one of the two-level paths.
    assert_eq!(resolved, 125 + 4 + 2, "queries that resolve");
    assert_eq!(core_word_index(&core, "A"), word("a"), "upper case folds");
    assert_ne!(word("a"), word("A"));
    assert_eq!(core_word_index(&core, "\u{e9}"), word("\u{e9}"));
    assert_eq!(core_word_index(&core, "\u{c9}"), word("\u{c9}"));
    assert_ne!(word("\u{e9}"), word("\u{c9}"), "É does not fold to é");
    assert_eq!(core_word_index(&core, "\u{3c9}"), None, "ω does not fold");
    assert_eq!(
        core_word_index(&core, "DIR/Sub\\FILE.bin"),
        word("dir\\sub\\file.bin")
    );
    assert!(word("dir\\sub\\file.bin").is_some());
}

/// Where tmds-core deliberately differs from what the oracle can run, pinned down so a change is noticed.
#[test]
#[ignore = "needs TMDS_DECOMP_DIR at build time"]
fn intentional_divergences() {
    built();
    // A file whose path is exactly 0x80 bytes: "d\" + 126 x's.
    let long = format!("d\\{}", "x".repeat(126));
    assert_eq!(long.len(), 0x80);
    // Word indices: a.bin 0, long 1, é 2.
    let (game, core) = synthetic_pair(&["a.bin", &long, "\u{e9}"]);

    // 1. Embedded NUL. tmds-core treats the path as a C string and cuts it at the first NUL; the oracle refuses
    //    the path, because a C caller could not pass those bytes at all.
    assert_eq!(core_word_index(&core, "a.bin\0junk"), Some(0));
    assert!(matches!(
        game_normalize_path(b"a.bin\0junk"),
        Err(OracleError::BadPath(_))
    ));

    // 2. Bytes >= 0x80. The game's normalizePath leaves them alone (signed char: they reach isupper as negative
    //    ints, which MSL's isupper rejects), as tmds-core does. tmds-core only takes UTF-8 (`&str`), so a lone
    //    byte >= 0x80 (Latin-1 "É" = 0xC9) can only be given to the game's side.
    assert_eq!(game_normalize(b"\xc9A"), b"\xc9a");
    // é is in the index and both sides find it; É is not, and neither side folds it to é.
    assert_eq!(core_word_index(&core, "\u{e9}"), Some(2));
    assert_eq!(game_word_index(&game, "\u{e9}"), Some(2));
    assert_eq!(core_word_index(&core, "\u{c9}"), None);
    assert_eq!(game_word_index(&game, "\u{c9}"), None);

    // 3. Paths of 0x80 bytes or more. FileSystem::open/exists/getFileSize copy at most 0x80 bytes into
    //    `char buf[0x80]` (then write the NUL one byte past it, a game bug), so the game would open `long` for
    //    `long + "/more"`. tmds-core does not truncate (and the oracle does not run that copy), so both find
    //    nothing for the longer path and both find the file at exactly 0x80 bytes.
    let longer = format!("{long}/more");
    assert_eq!(core_word_index(&core, &longer), None);
    assert_eq!(game_word_index(&game, &longer), None);
    assert_eq!(core_word_index(&core, &long), Some(1));
    assert_eq!(game_word_index(&game, &long), Some(1));
}
