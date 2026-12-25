//! Builders for synthetic test inputs (no ROM data): a zip + `vfs.bin`/`vfs.dat` index, and a tiny NDS image.
#![allow(dead_code)]

use std::collections::HashMap;

/// A file to put in a synthetic zip.
pub struct SynthFile {
    pub name: &'static str,
    pub data: Vec<u8>,
    pub deflate: bool,
}

pub fn sample_files() -> Vec<SynthFile> {
    vec![
        SynthFile {
            name: "Graphics/Tracks/sta/Arch.nsbmd",
            data: b"arch model ".repeat(40),
            deflate: true,
        },
        SynthFile {
            name: "Graphics/Tracks/sta/Road.nsbmd",
            data: b"road".repeat(10),
            deflate: true,
        },
        SynthFile {
            name: "Scripts/config/vehicles.luac",
            data: (0u8..=255).collect(),
            deflate: false,
        },
        SynthFile {
            name: "Graphics/Tracks/des/Arch.nsbmd",
            data: b"desert arch".to_vec(),
            deflate: true,
        },
        SynthFile {
            name: "Empty.bin",
            data: Vec::new(),
            deflate: false,
        },
        SynthFile {
            name: "Scripts/sta/Road.nsbmd",
            data: b"x".repeat(3000),
            deflate: true,
        },
        // Its name ends as another one does, as many in the game's.
        SynthFile {
            name: "Scripts/config/oldvehicles.luac",
            data: b"old".to_vec(),
            deflate: false,
        },
    ]
}

/// A zip like `vfs.zip`: local records, central directory, EOCD, no comment.
/// Returns the zip and each record's offset relative to the start of the central directory.
pub fn build_zip(files: &[SynthFile]) -> (Vec<u8>, Vec<u32>) {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut rel_offsets = Vec::new();
    for f in files {
        let (method, payload) = if f.deflate {
            (8u16, miniz_oxide::deflate::compress_to_vec(&f.data, 6))
        } else {
            (0u16, f.data.clone())
        };
        let crc = crc32fast::hash(&f.data);
        let local_at = u32::try_from(out.len()).unwrap();
        let name = f.name.as_bytes();
        let csize = u32::try_from(payload.len()).unwrap();
        let usize_ = u32::try_from(f.data.len()).unwrap();
        let nlen = u16::try_from(name.len()).unwrap();
        // Local header.
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&csize.to_le_bytes());
        out.extend_from_slice(&usize_.to_le_bytes());
        out.extend_from_slice(&nlen.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(&payload);
        // Central record.
        rel_offsets.push(u32::try_from(central.len()).unwrap());
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&csize.to_le_bytes());
        central.extend_from_slice(&usize_.to_le_bytes());
        central.extend_from_slice(&nlen.to_le_bytes());
        central.extend_from_slice(&[0u8; 12]); // extra len, comment len, disk, internal attr, external attr
        central.extend_from_slice(&local_at.to_le_bytes());
        central.extend_from_slice(name);
    }
    let cd_offset = u32::try_from(out.len()).unwrap();
    let cd_size = u32::try_from(central.len()).unwrap();
    let count = u16::try_from(files.len()).unwrap();
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    (out, rel_offsets)
}

/// `vfs.dat` + `vfs.bin` built the way the ROM's index is (docs/formats/vfs.md §4.5): entries in order of first
/// appearance, siblings by increasing index, shared names, directories with word 0x7FFF.
pub fn build_index(names: &[&str], words: &[u32]) -> (Vec<u8>, Vec<u8>) {
    struct Node {
        name: String,
        parent: Option<usize>,
        word: Option<u16>,
    }
    let mut nodes: Vec<Node> = Vec::new();
    let mut by_prefix: HashMap<String, usize> = HashMap::new();
    for (k, full) in names.iter().enumerate() {
        let lower = full.to_ascii_lowercase();
        let parts: Vec<&str> = lower.split('/').collect();
        let mut parent = None;
        for d in 0..parts.len() {
            let prefix = parts[..=d].join("/");
            let idx = *by_prefix.entry(prefix).or_insert_with(|| {
                nodes.push(Node {
                    name: parts[d].to_owned(),
                    parent,
                    word: (d + 1 == parts.len()).then(|| u16::try_from(k).unwrap()),
                });
                nodes.len() - 1
            });
            parent = Some(idx);
        }
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let mut root_children = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        match n.parent {
            Some(p) => children[p].push(i),
            None => root_children.push(i),
        }
    }
    let mut next_sibling = vec![0xFFFFu16; nodes.len()];
    for list in children.iter().chain(std::iter::once(&root_children)) {
        for w in list.windows(2) {
            next_sibling[w[0]] = u16::try_from(w[1]).unwrap();
        }
    }
    let mut blob = Vec::new();
    let mut name_at: HashMap<String, u32> = HashMap::new();
    let mut bin = Vec::new();
    let first = |l: &Vec<usize>| l.first().map_or(0xFFFF, |&i| u16::try_from(i).unwrap());
    for v in [0u16, 0xFFFF, first(&root_children), 0xFFFF] {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    for (i, n) in nodes.iter().enumerate() {
        let off = *name_at.entry(n.name.clone()).or_insert_with(|| {
            let at = u32::try_from(blob.len()).unwrap();
            blob.extend_from_slice(n.name.as_bytes());
            blob.push(0);
            at
        });
        let word = n.word.unwrap_or(0x7FFF) | if off > 0xFFFF { 0x8000 } else { 0 };
        for v in [
            u16::try_from(off & 0xFFFF).unwrap(),
            next_sibling[i],
            first(&children[i]),
            word,
        ] {
            bin.extend_from_slice(&v.to_le_bytes());
        }
    }
    for w in words {
        bin.extend_from_slice(&w.to_le_bytes());
    }
    bin.extend_from_slice(&blob);
    let dat = format!("{}, {}, {}\r\n", nodes.len(), words.len(), blob.len()).into_bytes();
    (dat, bin)
}

/// A complete synthetic VFS: (dat, bin, zip).
pub fn build_vfs() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let files = sample_files();
    let (zip, words) = build_zip(&files);
    let names: Vec<&str> = files.iter().map(|f| f.name).collect();
    let (dat, bin) = build_index(&names, &words);
    (dat, bin, zip)
}

pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// Rewrites the header CRC-16 at 0x15E.
pub fn fix_header_crc(rom: &mut [u8]) {
    if rom.len() >= 0x160 {
        let crc = crc16(&rom[..0x15E]);
        rom[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
    }
}

/// A tiny NDS image: header, ARM9 blob, FNT, FAT, one ARM9 overlay, and files
/// `a.bin`, `vfs.dat`, `vfs.bin`, `vfs.zip`, `dir/b.txt`.
pub fn build_rom() -> Vec<u8> {
    let (dat, bin, zip) = build_vfs();
    let overlay = vec![0xAAu8; 32];
    let files: Vec<Vec<u8>> = vec![
        overlay,
        b"hello".to_vec(),
        dat,
        bin,
        zip,
        b"nested".to_vec(),
    ];

    // FNT: main table (2 dirs) then sub-tables.
    let mut root_sub = Vec::new();
    for name in ["a.bin", "vfs.dat", "vfs.bin", "vfs.zip"] {
        root_sub.push(u8::try_from(name.len()).unwrap());
        root_sub.extend_from_slice(name.as_bytes());
    }
    root_sub.push(0x80 | 3);
    root_sub.extend_from_slice(b"dir");
    root_sub.extend_from_slice(&0xF001u16.to_le_bytes());
    root_sub.push(0);
    let mut dir_sub = vec![5u8];
    dir_sub.extend_from_slice(b"b.txt");
    dir_sub.push(0);
    let mut fnt = Vec::new();
    fnt.extend_from_slice(&16u32.to_le_bytes());
    fnt.extend_from_slice(&1u16.to_le_bytes());
    fnt.extend_from_slice(&2u16.to_le_bytes());
    fnt.extend_from_slice(&u32::try_from(16 + root_sub.len()).unwrap().to_le_bytes());
    fnt.extend_from_slice(&5u16.to_le_bytes());
    fnt.extend_from_slice(&0xF000u16.to_le_bytes());
    fnt.extend_from_slice(&root_sub);
    fnt.extend_from_slice(&dir_sub);

    let mut rom = vec![0u8; 0x200];
    let arm9_at = rom.len();
    rom.extend_from_slice(&[0x11u8; 64]);
    let fnt_at = rom.len();
    rom.extend_from_slice(&fnt);
    let fat_at = rom.len();
    rom.extend_from_slice(&vec![0u8; files.len() * 8]);
    let ovt_at = rom.len();
    let mut ovt = Vec::new();
    for v in [0u32, 0x0210_0000, 32, 0, 0x0210_0000, 0x0210_0000, 0, 0] {
        ovt.extend_from_slice(&v.to_le_bytes());
    }
    rom.extend_from_slice(&ovt);
    for (id, f) in files.iter().enumerate() {
        let start = u32::try_from(rom.len()).unwrap();
        rom.extend_from_slice(f);
        let end = u32::try_from(rom.len()).unwrap();
        rom[fat_at + id * 8..fat_at + id * 8 + 4].copy_from_slice(&start.to_le_bytes());
        rom[fat_at + id * 8 + 4..fat_at + id * 8 + 8].copy_from_slice(&end.to_le_bytes());
    }

    let put32 = |rom: &mut Vec<u8>, at: usize, v: usize| {
        rom[at..at + 4].copy_from_slice(&u32::try_from(v).unwrap().to_le_bytes());
    };
    rom[0..7].copy_from_slice(b"TESTROM");
    rom[0x0C..0x10].copy_from_slice(b"TEST");
    rom[0x10..0x12].copy_from_slice(b"01");
    put32(&mut rom, 0x20, arm9_at);
    put32(&mut rom, 0x24, 0x0200_0000);
    put32(&mut rom, 0x28, 0x0200_0000);
    put32(&mut rom, 0x2C, 64);
    put32(&mut rom, 0x40, fnt_at);
    put32(&mut rom, 0x44, fnt.len());
    put32(&mut rom, 0x48, fat_at);
    put32(&mut rom, 0x4C, files.len() * 8);
    put32(&mut rom, 0x50, ovt_at);
    put32(&mut rom, 0x54, ovt.len());
    let total = rom.len();
    put32(&mut rom, 0x80, total);
    put32(&mut rom, 0x84, 0x200);
    fix_header_crc(&mut rom);
    rom
}

/// Small deterministic PRNG (xorshift64*), so the tests need no extra dependency.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next_u64() % u64::try_from(n.max(1)).unwrap()).unwrap()
    }
}
