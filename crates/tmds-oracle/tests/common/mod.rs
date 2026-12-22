//! Shared helpers for the oracle tests: environment, a minimal NitroFS root lookup, a minimal zip central
//! directory walk, and a synthetic `vfs.bin` builder. Deliberately small and independent of `tmds-core`, so the
//! oracle tests do not share code with what they will check.
#![allow(dead_code)]

use std::collections::BTreeMap;

/// SHA-1 of the supported ROM (TrackMania DS, USA).
pub const SUPPORTED_ROM_SHA1: &str = "cb3d7bc711edd63b3a079375bbab719d8f6f1ade";

/// The supported ROM's bytes from `TMDS_ROM`. Panics (failing the test) when unset or not the supported ROM:
/// a reference test must never pass without its input.
pub fn rom_bytes() -> Vec<u8> {
    let path = std::env::var_os("TMDS_ROM")
        .filter(|p| !p.is_empty())
        .expect("TMDS_ROM is not set: point it at the TrackMania DS (USA) ROM");
    let rom =
        std::fs::read(&path).unwrap_or_else(|e| panic!("reading TMDS_ROM {}: {e}", path.display()));
    let sha1 = sha1_smol::Sha1::from(&rom).digest().to_string();
    assert_eq!(
        sha1, SUPPORTED_ROM_SHA1,
        "TMDS_ROM is not the supported ROM (TrackMania DS, USA)"
    );
    rom
}

pub fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(b[at..at + 2].try_into().unwrap())
}

pub fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// A file in the NitroFS root directory, by name (standard NDS header FNT at 0x40, FAT at 0x48).
pub fn nitrofs_root_file<'a>(rom: &'a [u8], name: &str) -> &'a [u8] {
    let fnt = u32_at(rom, 0x40) as usize;
    let fat = u32_at(rom, 0x48) as usize;
    // Root directory's main-table entry: sub-table offset, first file id.
    let mut at = fnt + u32_at(rom, fnt) as usize;
    let mut id = u16_at(rom, fnt + 4) as usize;
    loop {
        let tag = rom[at];
        assert_ne!(tag, 0, "{name} is not in the NitroFS root directory");
        let len = usize::from(tag & 0x7f);
        let entry_name = &rom[at + 1..at + 1 + len];
        at += 1 + len;
        if tag & 0x80 != 0 {
            at += 2; // a subdirectory: its id follows
            continue;
        }
        if entry_name == name.as_bytes() {
            let start = u32_at(rom, fat + 8 * id) as usize;
            let end = u32_at(rom, fat + 8 * id + 4) as usize;
            return &rom[start..end];
        }
        id += 1;
    }
}

/// A central directory record: its offset in the zip and its file name.
pub struct CentralRecord {
    pub offset: u32,
    pub name: String,
}

/// The zip's central directory start and its records, in order (from the end-of-central-directory record).
pub fn central_directory(zip: &[u8]) -> (u32, Vec<CentralRecord>) {
    let eocd = (0..=zip.len() - 22)
        .rev()
        .find(|&i| zip[i..i + 4] == *b"PK\x05\x06")
        .expect("no end-of-central-directory record");
    let count = usize::from(u16_at(zip, eocd + 10));
    let start = u32_at(zip, eocd + 16);
    let mut at = start as usize;
    let mut records = Vec::with_capacity(count);
    for _ in 0..count {
        assert_eq!(
            &zip[at..at + 4],
            b"PK\x01\x02",
            "bad central directory record at {at:#x}"
        );
        let name_len = usize::from(u16_at(zip, at + 28));
        let extra_len = usize::from(u16_at(zip, at + 30));
        let comment_len = usize::from(u16_at(zip, at + 32));
        let name = String::from_utf8(zip[at + 46..at + 46 + name_len].to_vec())
            .expect("non-UTF-8 zip name");
        records.push(CentralRecord {
            offset: at as u32,
            name,
        });
        at += 46 + name_len + extra_len + comment_len;
    }
    (start, records)
}

/// What the game does to a path before the lookup: its own `normalizePath` (`src/io/file_system.cpp`), host-built
/// by the oracle (not a transcription). Panics (failing the test) when the game code was not built or the path
/// has an interior NUL.
pub fn game_normalize(path: &[u8]) -> Vec<u8> {
    tmds_oracle::game_normalize_path(path)
        .unwrap_or_else(|e| panic!("the game's normalizePath on {path:?}: {e}"))
}

/// [`game_normalize`] for text; the result must still be UTF-8 (it is whenever bytes >= 0x80 are left alone).
pub fn game_normalize_str(path: &str) -> String {
    String::from_utf8(game_normalize(path.as_bytes()))
        .unwrap_or_else(|e| panic!("normalizePath({path:?}) is not UTF-8: {e}"))
}

/// A synthetic `vfs.bin`/`vfs.dat` (our own bytes, not ROM data) holding `files` (paths with `\`), in that order.
/// File k gets `wordIndex` k and word `1000 + k`; directories get `wordIndex` 0x7fff as in the ROM. A repeated
/// path adds a second file node with the same name after the first. `names_pad` bytes of zeros go before the
/// names, to push name offsets past 0x10000 (bit 16 then comes from `wordIndex & 0x8000`).
pub fn synthetic_vfs(files: &[&str], names_pad: usize) -> (Vec<u8>, String) {
    struct Node {
        name: String,
        children: Vec<usize>,
        word: Option<u16>,
    }
    let mut nodes = vec![Node {
        name: String::new(),
        children: Vec::new(),
        word: None,
    }];
    for (k, path) in files.iter().enumerate() {
        let parts: Vec<&str> = path.split('\\').collect();
        let mut at = 0;
        for (depth, part) in parts.iter().enumerate() {
            let last = depth + 1 == parts.len();
            let existing = nodes[at]
                .children
                .iter()
                .copied()
                .find(|&c| nodes[c].name == *part && nodes[c].word.is_none());
            at = match existing {
                Some(c) if !last => c,
                _ => {
                    let word = last.then_some(k as u16);
                    nodes.push(Node {
                        name: part.to_string(),
                        children: Vec::new(),
                        word,
                    });
                    let id = nodes.len() - 1;
                    nodes[at].children.push(id);
                    id
                }
            };
        }
    }
    let mut names = vec![0u8; names_pad];
    let mut name_offsets = BTreeMap::new();
    for (i, node) in nodes.iter().enumerate().skip(1) {
        name_offsets.insert(i, names.len());
        names.extend_from_slice(node.name.as_bytes());
        names.push(0);
    }
    // Node i (i >= 1) is entries[i - 1]; links are entry indices.
    let link = |n: Option<&usize>| n.map_or(0xffff, |&n| (n - 1) as u16);
    let mut next_sibling = vec![0xffffu16; nodes.len()];
    for node in &nodes {
        for pair in node.children.windows(2) {
            next_sibling[pair[0]] = link(Some(&pair[1]));
        }
    }
    let mut bin = Vec::new();
    let mut push = |v: u16| bin.extend_from_slice(&v.to_le_bytes());
    push(0);
    push(0xffff);
    push(link(nodes[0].children.first()));
    push(0xffff);
    for (i, node) in nodes.iter().enumerate().skip(1) {
        let name = name_offsets[&i];
        let high = if name >= 0x1_0000 { 0x8000 } else { 0 };
        push((name & 0xffff) as u16);
        push(next_sibling[i]);
        push(link(node.children.first()));
        push(node.word.unwrap_or(0x7fff) | high);
    }
    for k in 0..files.len() {
        bin.extend_from_slice(&(1000 + k as u32).to_le_bytes());
    }
    bin.extend_from_slice(&names);
    let dat = format!("{}, {}, {}", nodes.len() - 1, files.len(), names.len());
    (bin, dat)
}
