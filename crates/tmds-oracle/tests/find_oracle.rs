//! The game's own `PackedFileIndex::find` (`src/io/packed_file_index.cpp`), host-compiled from the
//! decompilation, run over a synthetic index and over the ROM's whole VFS.
//!
//! Both tests are ignored by default; run them with `-- --include-ignored`. They fail (never pass) when the game
//! code was not built (`TMDS_DECOMP_DIR` unset at build time) or `TMDS_ROM` is missing.

mod common;

use std::collections::{BTreeSet, HashSet};

use common::{central_directory, game_normalize_str, nitrofs_root_file, rom_bytes, synthetic_vfs};
use tmds_oracle::{FIND_PATH_MAX, GameIndex, OracleError, game_code_built, game_find};

/// The word index `find` returns for a directory: directories store `wordIndex` 0x7fff.
const DIR_WORD_INDEX: u32 = 0x7fff;

fn load(bin: &[u8], dat: &[u8]) -> GameIndex {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
    GameIndex::load(bin, dat).unwrap_or_else(|e| panic!("loading the index: {e}"))
}

#[test]
#[ignore = "needs TMDS_DECOMP_DIR at build time"]
fn game_find_on_synthetic_index() {
    let files = ["a\\b.bin", "a\\c\\d.bin", "e.bin", "a\\a", "dup", "dup"];
    for names_pad in [0, 0x1_0000] {
        let (bin, dat) = synthetic_vfs(&files, names_pad);
        let index = load(&bin, dat.as_bytes());
        let find = |p: &str| index.find(p).unwrap_or_else(|e| panic!("{p}: {e}"));

        for (k, path) in files.iter().enumerate().take(4) {
            assert_eq!(find(path), Some(k as u32), "{path} (pad {names_pad:#x})");
            assert_eq!(index.entry_word(k as u32), Some(1000 + k as u32));
        }
        // Two siblings with the same name: the first in the sibling chain wins.
        assert_eq!(find("dup"), Some(4));
        // Directories give the out-of-table word index 0x7fff.
        assert_eq!(find("a"), Some(DIR_WORD_INDEX));
        assert_eq!(find("a\\c"), Some(DIR_WORD_INDEX));
        assert_eq!(index.entry_word(DIR_WORD_INDEX), None);
        // find itself does no normalisation and no separator cleanup.
        for p in [
            "A\\b.bin",
            "a/b.bin",
            "a\\B.BIN",
            "",
            "\\",
            "\\a\\b.bin",
            "a\\b.bin\\",
            "a\\\\b.bin",
            "a\\",
            "e.bin\\x",
        ] {
            assert_eq!(find(p), None, "{p:?}");
        }
        assert!(matches!(
            index.find(&"a".repeat(FIND_PATH_MAX + 1)),
            Err(OracleError::BadPath(_))
        ));
        assert_eq!(game_find(&bin, &dat, "e.bin"), Ok(Some(2)));
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn game_find_resolves_every_zip_entry() {
    let rom = rom_bytes();
    let bin = nitrofs_root_file(&rom, "vfs.bin");
    let dat = nitrofs_root_file(&rom, "vfs.dat");
    let zip = nitrofs_root_file(&rom, "vfs.zip");
    let index = load(bin, dat);
    let counts = index.counts();
    let (cd_start, records) = central_directory(zip);
    assert_eq!(
        records.len(),
        counts.words as usize,
        "zip entries vs vfs.dat's word count"
    );

    let find = |p: &str| index.find(p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let queries: Vec<String> = records
        .iter()
        .map(|r| game_normalize_str(&r.name))
        .collect();
    let mut dirs = BTreeSet::new();
    for query in &queries {
        let mut at = 0;
        while let Some(i) = query[at..].find('\\') {
            dirs.insert(query[..at + i].to_string());
            at += i + 1;
        }
    }
    let known: HashSet<&str> = queries.iter().chain(&dirs).map(String::as_str).collect();

    let mut word_indices = HashSet::new();
    let mut variants = 0usize;
    for (record, query) in records.iter().zip(&queries) {
        let word_index =
            find(query).unwrap_or_else(|| panic!("the game's find returns null for {query:?}"));
        assert!(
            word_indices.insert(word_index),
            "{query:?}: word index {word_index} returned twice"
        );
        // dsPackedFile locates the record at entryWords[i] + the central directory's offset (packed_file.cpp).
        assert_eq!(
            index.entry_word(word_index).map(|w| w + cd_start),
            Some(record.offset),
            "{query:?}: the word does not point at the record named {:?}",
            record.name
        );

        // Variants: find does no normalisation (its callers do), stored names are lower case with '\'.
        let mut absent = vec![
            format!("\\{query}"),
            format!("{query}\\"),
            format!("{query}\\x"),
            query.replacen('\\', "\\\\", 1),
            query[..query.len() - 1].to_string(),
        ];
        if record.name != *query {
            absent.push(record.name.clone());
        }
        if query.contains('\\') {
            absent.push(query.replace('\\', "/"));
        }
        if query.bytes().any(|b| b.is_ascii_lowercase()) {
            absent.push(query.to_ascii_uppercase());
        }
        for p in &absent {
            if !known.contains(p.as_str()) && !p.is_empty() {
                assert_eq!(find(p), None, "variant {p:?} of {query:?}");
                variants += 1;
            }
        }
    }
    assert_eq!(word_indices.len(), records.len());

    for dir in &dirs {
        assert_eq!(find(dir), Some(DIR_WORD_INDEX), "directory {dir:?}");
        assert_eq!(
            find(&format!("{dir}\\")),
            None,
            "directory {dir:?} with a trailing separator"
        );
    }
    assert_eq!(index.entry_word(DIR_WORD_INDEX), None);
    for p in ["", "\\", "nope", "vfs.zip", "graphics\\nope.bin"] {
        assert_eq!(find(p), None, "{p:?}");
    }
    eprintln!(
        "find oracle: {} zip entries resolved, {} directories, {} variants rejected (counts {:?})",
        records.len(),
        dirs.len(),
        variants,
        counts
    );
}
