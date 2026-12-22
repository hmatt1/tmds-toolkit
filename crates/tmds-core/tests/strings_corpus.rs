//! Strings corpus tests against the user's own ROM: both `tokens.dat` sets and all 36 `.str` files parse with every
//! byte accounted for (L1), every name looks itself up, and the census matches `docs/formats/strings.md` §8. Ignored
//! by default; run with `TMDS_ROM=<rom> cargo test -p tmds-core --test strings_corpus -- --include-ignored`. When
//! included and `TMDS_ROM` is missing they fail, never pass.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use tmds_core::lua::{self, Value};
use tmds_core::rom::Rom;
use tmds_core::strings::{
    Language, Part, REGION_WITHOUT_SKU, TextTable, Tokens, names_equal, parse_str, region_from_sku,
};
use tmds_core::vfs::Vfs;

fn env_path(var: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => panic!("{var} is not set: corpus tests need the ROM ({var}); see docs/development.md"),
    }
}

fn rom_bytes() -> &'static [u8] {
    static R: OnceLock<Vec<u8>> = OnceLock::new();
    R.get_or_init(|| {
        let path = env_path("TMDS_ROM");
        std::fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
    })
}

fn with_vfs<T>(f: impl FnOnce(&Rom<'_>, &Vfs<'_>) -> T) -> T {
    let rom = Rom::open(rom_bytes()).expect("TMDS_ROM is the supported ROM");
    let vfs = Vfs::from_rom(&rom).expect("VFS");
    f(&rom, &vfs)
}

struct Set {
    tokens_len: usize,
    tokens: Tokens,
    /// (part, language) → bytes.
    strs: BTreeMap<(Part, Language), Vec<u8>>,
}

fn load_set(vfs: &Vfs<'_>, folder: &str) -> Set {
    let t = vfs
        .read_path(&format!("{folder}/tokens.dat"))
        .expect("tokens.dat")
        .into_owned();
    let tokens = Tokens::parse(&t).unwrap_or_else(|e| panic!("{folder}/tokens.dat: {e}"));
    let mut strs = BTreeMap::new();
    for p in Part::ALL {
        for l in Language::ALL {
            let path = format!("{folder}/{}/{}.str", p.folder(), l.code());
            let b = vfs
                .read_path(&path)
                .unwrap_or_else(|e| panic!("{path}: {e}"));
            strs.insert((p, l), b.into_owned());
        }
    }
    Set {
        tokens_len: t.len(),
        tokens,
        strs,
    }
}

fn check_set(set: &Set, want: (usize, [u16; 3], [u32; 3], usize, usize, usize, usize)) {
    let t = &set.tokens;
    let (len, counts, sizes, blob, empty_buckets, largest, fold_pairs) = want;
    assert_eq!(set.tokens_len, len);
    assert_eq!(t.part_counts, counts);
    assert_eq!(t.part_sizes, sizes);
    assert_eq!(t.blob_len(), blob);
    assert_eq!(
        t.bucket_bytes.iter().filter(|&&b| b == 0).count(),
        empty_buckets
    );
    assert_eq!(
        t.bucket_bytes.iter().copied().max().map(usize::from),
        Some(largest)
    );
    // Every name finds itself, except later copies of a name equal under the 0xDF fold (the first wins).
    let mut shadowed = 0;
    for (id, r) in t.records.iter().enumerate() {
        assert!(
            r.name
                .iter()
                .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'_')),
            "{:?}",
            r.name
        );
        let found = t.find_id(&r.name).expect("own name");
        if found != id {
            assert!(found < id && names_equal(&t.records[found].name, &r.name));
            shadowed += 1;
        }
        // Upper case finds the same; a longer name misses.
        assert_eq!(t.find_id(&r.name.to_ascii_uppercase()), Some(found));
        let mut longer = r.name.clone();
        longer.push(b'q');
        if let Some(other) = t.find_id(&longer) {
            assert!(names_equal(&t.records[other].name, &longer));
        }
    }
    assert_eq!(shadowed, fold_pairs);
    // .str files: entry counts, no trailing bytes, buffer sizes (all checked by parse_str), no empty text, and
    // only space or printable bytes (no control byte, nothing in 0x7F..=0x9F).
    for ((p, l), bytes) in &set.strs {
        let texts = parse_str(bytes, t, *p).unwrap_or_else(|e| panic!("{p:?}/{l:?}: {e}"));
        assert_eq!(
            texts.len(),
            usize::from(t.part_counts[usize::from(p.number())])
        );
        for text in &texts {
            assert!(!text.is_empty(), "{p:?}/{l:?}: empty text");
            assert!(
                text.iter()
                    .all(|&c| c == b' ' || (0x21..=0x7E).contains(&c) || c >= 0xA0),
                "{p:?}/{l:?}: {text:?}"
            );
        }
    }
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn main_and_download_sets_match_spec() {
    with_vfs(|rom, vfs| {
        let main = load_set(vfs, "strings/Main");
        check_set(
            &main,
            (
                15_896,
                [16, 557, 180],
                [718, 9_253, 4_561],
                15_366,
                16,
                195,
                2,
            ),
        );
        let dl = load_set(vfs, "strings/download");
        check_set(
            &dl,
            (6_024, [16, 207, 106], [718, 2_884, 2_166], 5_494, 66, 92, 0),
        );
        // No sku.bin in the NitroFS: the region is 1 (spec §5).
        assert!(
            rom.files()
                .iter()
                .all(|f| !f.path.eq_ignore_ascii_case("sku.bin"))
        );
        assert_eq!(region_from_sku(None), REGION_WITHOUT_SKU);
    });
}

#[test]
#[ignore = "needs TMDS_ROM"]
fn every_text_resolves_and_shop_keys_are_frontend() {
    with_vfs(|_, vfs| {
        let set = load_set(vfs, "strings/Main");
        for l in Language::ALL {
            let mut table = TextTable::new(set.tokens.clone());
            for p in Part::ALL {
                table.load_part(p, &set.strs[&(p, l)]).expect("str");
            }
            for id in 0..set.tokens.records.len() {
                assert!(
                    table.is_loaded(id) && !table.text(id).is_empty(),
                    "{l:?} {id}"
                );
            }
        }
        // `BlockShop` name keys (column 5): all 106 resolve, all to part 1 (spec §7).
        let chunk = vfs
            .read_path("Scripts/config/BlockShop.luac")
            .expect("BlockShop");
        let chunk = lua::Chunk::parse(&chunk).expect("chunk");
        let ev = lua::evaluate(&chunk).expect("evaluate");
        let Some(Value::Table(shop)) = ev.global(b"BlockShop") else {
            panic!("no BlockShop table");
        };
        let mut keys = 0;
        for (_, row) in ev.entries(shop) {
            let Value::Table(row) = row else { continue };
            let name = ev
                .entries(row)
                .find(|(k, _)| *k == Value::Number(5 << 12))
                .map(|(_, v)| v);
            let Some(Value::String(s)) = name else {
                panic!("row without a name key");
            };
            let key = ev.str(s);
            let id = set
                .tokens
                .find_id(key)
                .unwrap_or_else(|| panic!("{} does not resolve", String::from_utf8_lossy(key)));
            assert_eq!(set.tokens.records[id].part, Part::FrontEnd);
            keys += 1;
        }
        assert_eq!(keys, 106);
    });
}
