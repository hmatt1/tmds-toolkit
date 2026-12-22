//! L2 for M3 (c): tmds-core's text table (`tmds_core::strings`) against the game's own code host-built from the
//! decompilation (`tmds_oracle::m3::strings`): `TextTable::loadTokens` (part counts and sizes, bucket offsets and
//! first numbers), `textNameHash`, `textTableLoad`/`textTableReadPart` (the paths opened, every text of every part in
//! every language), `textTableFindId` + `textTableGetText` for every name, and misses and variants of every name.
//!
//! Not run: the region and language choice (`Application::readRegion`, `textTableDefaultLanguage`,
//! `textTableHasConsoleLanguage`: they need the cartridge file system and `OwnerInfo`); the region is passed in as 1,
//! the value tmds-core derives for the ROM (no `sku.bin`). `strings/download` (no reader in the main program).
//! Queries the game would answer by reading past the end of its name blob are refused by the oracle's gate and
//! counted (tmds-core answers "none" for them, `docs/formats/strings.md` 3).
//!
//! Ignored by default; fails (never passes) without a build with `TMDS_DECOMP_DIR` and without `TMDS_ROM`.

mod common;

use common::rom_bytes;
use tmds_core::rom::Rom;
use tmds_core::strings::{
    Language, Part, TextTable, Tokens, name_hash, region_from_sku, str_path, tokens_path,
};
use tmds_core::vfs::Vfs;
use tmds_oracle::m3::strings::GameTextTable;
use tmds_oracle::{OracleError, game_code_built};

fn built() {
    assert!(
        game_code_built(),
        "the game code was not built: set TMDS_DECOMP_DIR and rebuild"
    );
}

/// Every file under `strings/main/` in the VFS: (index path, bytes).
fn string_files() -> Vec<(String, Vec<u8>)> {
    let data = rom_bytes();
    let rom = Rom::open(&data).unwrap_or_else(|e| panic!("ROM: {e}"));
    let vfs = Vfs::from_rom(&rom).unwrap_or_else(|e| panic!("VFS: {e}"));
    let files: Vec<(String, Vec<u8>)> = vfs
        .files()
        .filter_map(|node| {
            let p = vfs.index().path(node);
            p.to_ascii_lowercase()
                .starts_with("strings/main/")
                .then(|| {
                    let b = vfs
                        .read(node)
                        .unwrap_or_else(|e| panic!("{p}: {e}"))
                        .into_owned();
                    (p, b)
                })
        })
        .collect();
    assert_eq!(files.len(), 19, "tokens.dat and 18 .str files");
    files
}

fn file<'a>(files: &'a [(String, Vec<u8>)], path: &str) -> &'a [u8] {
    &files
        .iter()
        .find(|(p, _)| p.eq_ignore_ascii_case(path))
        .unwrap_or_else(|| panic!("{path} is not in the VFS"))
        .1
}

fn setup(files: &[(String, Vec<u8>)]) -> (Tokens, GameTextTable<'_>) {
    let tokens = Tokens::parse(file(files, &tokens_path()))
        .unwrap_or_else(|e| panic!("tmds-core tokens: {e}"));
    let list: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_slice()))
        .collect();
    let region = region_from_sku(None) as i32;
    let game = GameTextTable::new(&list, region).unwrap_or_else(|e| panic!("game TextTable: {e}"));
    (tokens, game)
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn tokens_and_hashes_agree() {
    built();
    let files = string_files();
    let (tokens, game) = setup(&files);
    let h = game.header().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(h.region, 1);
    assert_eq!(
        h.part_counts,
        tokens.part_counts.map(u32::from),
        "partCounts"
    );
    assert_eq!(h.part_sizes, tokens.part_sizes, "partSizes");
    for b in 0..=255u8 {
        let (off, first) = tokens.bucket(b);
        assert_eq!(
            (
                h.bucket_offsets[usize::from(b)],
                h.bucket_first_ids[usize::from(b)]
            ),
            (off, first),
            "bucket {b}: offset and first number"
        );
    }
    assert_eq!(game.records().len(), tokens.records.len());
    for (i, (g, c)) in game.records().iter().zip(&tokens.records).enumerate() {
        assert_eq!(
            (g.part, &g.name, g.offset),
            (c.part.number(), &c.name, c.offset),
            "record {i}"
        );
        let gh = game.record_hashes()[i];
        assert_eq!(
            gh,
            u32::from(name_hash(&c.name)),
            "record {i}: textNameHash({:?})",
            c.name
        );
        assert_eq!(
            gh,
            u32::from(c.bucket),
            "record {i}: stored in its hash's bucket"
        );
    }
    eprintln!(
        "tokens.dat: header, 256 buckets and {} record hashes identical",
        tokens.records.len()
    );
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn every_name_in_every_language() {
    built();
    let files = string_files();
    let (tokens, mut game) = setup(&files);
    let n = tokens.records.len();
    let (mut lookups, mut texts, mut nonempty) = (0usize, 0usize, 0usize);
    for language in Language::ALL {
        for part in Part::ALL {
            let opened = game
                .load(language as u8, part.number())
                .unwrap_or_else(|e| panic!("{language:?} {part:?}: {e}"));
            let mut expected = vec![str_path(Part::Common, language).into_bytes()];
            if part != Part::Common {
                expected.push(str_path(part, language).into_bytes());
            }
            assert_eq!(
                opened, expected,
                "{language:?} {part:?}: files the game opened"
            );
            let mut core = TextTable::new(tokens.clone());
            core.load_part(
                Part::Common,
                file(&files, &str_path(Part::Common, language)),
            )
            .unwrap_or_else(|e| panic!("{e}"));
            if part != Part::Common {
                core.load_part(part, file(&files, &str_path(part, language)))
                    .unwrap_or_else(|e| panic!("{e}"));
            }
            for r in &tokens.records {
                let g = game
                    .find_id(&r.name)
                    .unwrap_or_else(|e| panic!("find {:?}: {e}", r.name));
                let c = tokens.find_id(&r.name).map_or(-1, |i| i as i32);
                assert_eq!(
                    g,
                    c,
                    "textTableFindId({:?})",
                    String::from_utf8_lossy(&r.name)
                );
                let gt = game.text_of(g).unwrap_or_else(|e| panic!("{e}"));
                let ct = tokens.find_id(&r.name).map_or(&[][..], |i| core.text(i));
                assert_eq!(
                    gt,
                    ct,
                    "{language:?} {part:?}: text of {:?}",
                    String::from_utf8_lossy(&r.name)
                );
                lookups += 1;
            }
            for id in 0..n {
                let gt = game.text_of(id as i32).unwrap_or_else(|e| panic!("{e}"));
                assert_eq!(gt, core.text(id), "{language:?} {part:?}: text {id}");
                texts += 1;
                nonempty += usize::from(!gt.is_empty());
            }
            assert_eq!(game.text_of(-1).unwrap(), b"");
            game.unload().unwrap_or_else(|e| panic!("{e}"));
        }
    }
    eprintln!(
        "6 languages x 3 loads: {lookups} lookups and {texts} texts by number identical ({nonempty} non-empty)"
    );
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_DECOMP_DIR"]
fn misses_and_variants() {
    built();
    let files = string_files();
    let (tokens, game) = setup(&files);
    let mut queries: Vec<Vec<u8>> = vec![Vec::new()];
    for r in &tokens.records {
        let name = &r.name;
        queries.push(name.to_ascii_uppercase());
        queries.push([name.as_slice(), b"x"].concat());
        queries.push([name.as_slice(), b"_zz"].concat());
        queries.push([b"x", name.as_slice()].concat());
        queries.push([name.as_slice(), b" extra"].concat());
        queries.push(name[..name.len().saturating_sub(1)].to_vec());
    }
    for i in 0..4000 {
        queries.push(format!("zq{i}").into_bytes());
        queries.push(format!("Q_{i:x}").into_bytes());
    }
    let (mut run, mut hits, mut refused) = (0usize, 0usize, 0usize);
    let mut refused_buckets = std::collections::BTreeSet::new();
    for q in &queries {
        let c = tokens.find_id(q).map_or(-1, |i| i as i32);
        match game.find_id(q) {
            Ok(g) => {
                assert_eq!(g, c, "textTableFindId({:?})", String::from_utf8_lossy(q));
                run += 1;
                hits += usize::from(g >= 0);
            }
            Err(OracleError::StringsRejected(_)) => {
                assert_eq!(
                    c,
                    -1,
                    "{:?}: refused by the gate, but tmds-core finds it",
                    String::from_utf8_lossy(q)
                );
                refused += 1;
                refused_buckets.insert(name_hash(q));
                let gh = game.name_hash(q).unwrap();
                assert_eq!(
                    gh,
                    u32::from(name_hash(q)),
                    "textNameHash({:?})",
                    String::from_utf8_lossy(q)
                );
            }
            Err(e) => panic!("{:?}: {e}", String::from_utf8_lossy(q)),
        }
    }
    eprintln!(
        "{} queries: {run} run by the game and identical ({hits} hits), {refused} refused by the gate (walk would \
         pass the end of the blob; buckets {refused_buckets:?}; tmds-core answers none)",
        queries.len()
    );
    assert!(run > queries.len() / 2);
}
