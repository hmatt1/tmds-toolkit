//! Test-only writers for packed tracks and save images, and a small piece catalog, all invented (no ROM or save data).
//! They share nothing with what `tmds-core` writes (`NewTrack`, `SaveCopy`), so that each can check the other. The tests of `tmds-cli` include
//! this file by its path.
//!
//! Tests that compare bytes or names use `assert!(a == b)`, not `assert_eq!`, which would print them.
#![allow(dead_code)]

use std::collections::{BTreeSet, HashMap};

use tmds_core::pieces::{
    Catalog, CodeTables, EnvCatalog, Environment, Piece, PieceList, RoleSets, Shape,
};
use tmds_core::tracks::{Progression, ScenePreset, TrackCode, TrackLibrary};

// ---- Packed tracks. ----

/// Bits to bytes, the lowest first; the rest of the last byte is 0.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    used: usize,
}

impl Bits {
    fn put(&mut self, value: u32, width: usize) {
        for i in 0..width {
            if self.used.is_multiple_of(8) {
                self.bytes.push(0);
            }
            *self.bytes.last_mut().unwrap() |= ((value >> i & 1) as u8) << (self.used % 8);
            self.used += 1;
        }
    }
}

/// The fields of a packed track as numbers, any of which may be nonsense.
#[derive(Clone)]
pub struct Packed {
    pub track_name: [u8; 12],
    pub author_name: [u8; 12],
    pub laps: u8,
    pub platform: bool,
    pub environment: u8,
    pub time_of_day: u8,
    pub difficulty: u8,
    /// Year, month, day, hour, minute, hour again.
    pub date: [u8; 6],
    /// Author, gold, silver, bronze.
    pub times: [i32; 4],
    pub retries: [u8; 4],
    /// Id, rotation, x, y, z.
    pub pieces: Vec<[u8; 5]>,
    /// The piece count to write instead of the real one.
    pub count: Option<u8>,
    /// Set the unused bits behind the last piece.
    pub unused_bits: bool,
}

/// A name in its field, zeros behind it.
pub fn name(text: &str) -> [u8; 12] {
    name_and_tail(text, "")
}

/// A name, its 0, and leftover bytes behind it.
pub fn name_and_tail(text: &str, tail: &str) -> [u8; 12] {
    let mut out = [0; 12];
    out[..text.len()].copy_from_slice(text.as_bytes());
    if !tail.is_empty() {
        let at = text.len() + 1;
        out[at..at + tail.len()].copy_from_slice(tail.as_bytes());
    }
    out
}

impl Packed {
    /// A finished Stadium race on [`library`]'s pieces: start, road, checkpoint, finish.
    pub fn race() -> Self {
        Self {
            track_name: name("INVENTED 1"),
            author_name: name("NOBODY"),
            laps: 1,
            platform: false,
            environment: 0,
            time_of_day: 1,
            difficulty: 2,
            date: [10, 5, 17, 14, 3, 14],
            times: [20 << 12, 22 << 12, 25 << 12, 30 << 12],
            retries: [0xFF; 4],
            pieces: vec![
                [START, 0, 10, 0, 10],
                [ROAD, 1, 10, 0, 11],
                [CHECKPOINT, 0, 10, 0, 12],
                [FINISH, 3, 10, 0, 13],
            ],
            count: None,
            unused_bits: false,
        }
    }

    /// [`Packed::race`] with this many roads instead of its pieces, for a chosen size.
    pub fn roads(count: u8) -> Self {
        Self {
            pieces: (0..count)
                .map(|i| [ROAD, i % 4, i % 20, i / 20, 7])
                .collect(),
            ..Self::race()
        }
    }

    pub fn pack(&self) -> Vec<u8> {
        let mut b = Bits::default();
        for i in 0..12 {
            b.put(self.track_name[i].into(), 8);
            b.put(self.author_name[i].into(), 8);
        }
        b.put(self.laps.into(), 8);
        b.put(self.platform.into(), 1);
        b.put(self.retries[0].into(), 8);
        b.put(self.environment.into(), 2);
        b.put(self.time_of_day.into(), 2);
        b.put(self.difficulty.into(), 4);
        for (v, width) in self.date.iter().zip([7, 4, 5, 5, 6, 6]) {
            b.put((*v).into(), width);
        }
        for t in self.times {
            for byte in t.to_be_bytes() {
                b.put(byte.into(), 8);
            }
        }
        for r in &self.retries[1..] {
            b.put((*r).into(), 8);
        }
        let count = self.count.unwrap_or(self.pieces.len() as u8);
        b.put(count.into(), 7);
        for p in &self.pieces {
            for (v, width) in p.iter().zip([8, 2, 6, 6, 6]) {
                b.put((*v).into(), width);
            }
        }
        if self.unused_bits {
            while !b.used.is_multiple_of(8) {
                b.put(1, 1);
            }
        }
        b.bytes
    }
}

// ---- Save images. ----

pub const IMAGE: usize = 0x10000;
/// Offsets of the ten tables, then of what follows them (save.md §1).
pub const TABLES: [usize; 11] = [
    0, 0x6B, 0x94, 0x3F8, 0x463, 0x48C, 0x7F0, 0x85B, 0x884, 0xBE8, 0xC39,
];
/// Payload bits of the ten tables (save.md §4).
pub const TABLE_BITS: [usize; 10] = [803, 289, 6861, 803, 289, 6861, 803, 289, 6861, 600];

/// Where a slot's copy (1 or 2) begins.
pub fn slot_at(slot: usize, copy: usize) -> usize {
    [0xD00, 0x8500][copy - 1] + slot * 0x1FC
}

/// Writes a record at a byte offset of the image, with markers and check value; returns the offset behind it.
pub fn write_record(image: &mut [u8], start: usize, payload: impl Iterator<Item = bool>) -> usize {
    let (mut at, mut bit, mut register) = (start, 0, 1u32);
    let mut put = |v: bool, register: &mut u32| {
        if bit == 0 {
            if at.is_multiple_of(0x100) {
                image[at] = 0x44;
                image[at + 1] = 0x3A;
                at += 2;
            }
            image[at] = 0;
        }
        image[at] |= u8::from(v) << bit;
        bit += 1;
        if bit == 8 {
            bit = 0;
            at += 1;
        }
        *register = *register << 1 | u32::from(v);
        if *register & 0x8000_0000 != 0 {
            *register ^= 0x04C1_1DB7;
        }
    };
    for v in payload {
        put(v, &mut register);
    }
    let check = register;
    for i in 0..32 {
        put(check >> i & 1 != 0, &mut register);
    }
    at + usize::from(bit != 0)
}

pub fn bits_of(bytes: &[u8]) -> impl Iterator<Item = bool> + '_ {
    bytes
        .iter()
        .flat_map(|b| (0..8).map(move |i| b >> i & 1 != 0))
}

/// A save in the making.
#[derive(Clone)]
pub struct Image {
    pub bytes: Vec<u8>,
    pub sizes: [u16; 60],
    /// Per profile: its name, then the eight hot-seat names.
    pub people: [[&'static str; 9]; 3],
}

impl Default for Image {
    fn default() -> Self {
        Self {
            bytes: vec![0xFF; IMAGE],
            sizes: [0; 60],
            people: [["PLAYER"; 9]; 3],
        }
    }
}

impl Image {
    /// Writes a track into both copies of a slot and enters its size, as the game saves one.
    pub fn save(&mut self, slot: usize, packed: &[u8]) {
        self.write_copy(slot, 1, packed);
        self.write_copy(slot, 2, packed);
        self.sizes[slot] = packed.len() as u16;
    }

    pub fn write_copy(&mut self, slot: usize, copy: usize, packed: &[u8]) {
        write_record(&mut self.bytes, slot_at(slot, copy), bits_of(packed));
    }

    /// The finished image: the tables are written now.
    pub fn build(&self) -> Vec<u8> {
        let mut out = self.bytes.clone();
        for (i, (&at, &bits)) in TABLES.iter().zip(&TABLE_BITS).enumerate() {
            let payload = self.table(i, bits);
            let end = write_record(&mut out, at, payload.into_iter());
            assert_eq!(end, TABLES[i + 1], "table {i}");
        }
        out
    }

    fn table(&self, i: usize, bits: usize) -> Vec<bool> {
        if i == 9 {
            let all = self.sizes.iter();
            return all
                .flat_map(|s| (0..10).map(move |b| s >> b & 1 != 0))
                .collect();
        }
        // Some pattern that is not all zeros.
        let mut out: Vec<bool> = (0..bits).map(|b| (b * 7 + i).is_multiple_of(3)).collect();
        if i.is_multiple_of(3) {
            // Bit 24: the profile's name; bit 109: the hot-seat names. Each a 4-bit length and 10 characters.
            for (k, text) in self.people[i / 3].iter().enumerate() {
                let mut b = Bits::default();
                b.put(text.len() as u32, 4);
                for c in 0..10 {
                    let c = text.as_bytes().get(c).copied().unwrap_or(b' ');
                    b.put(c.into(), 8);
                }
                let at = if k == 0 { 24 } else { 109 + 84 * (k - 1) };
                out.splice(at..at + 84, bits_of(&b.bytes).take(84));
            }
        }
        out
    }
}

/// DeSmuME's footer for data of this length.
pub fn desmume_footer(padded: u32, version: u32) -> Vec<u8> {
    let mut out = vec![b'x'; 82];
    for v in [padded, padded, 3, 2, 0x10000, version] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(b"|-DESMUME SAVE-|");
    assert_eq!(out.len(), 122);
    out
}

// ---- A library with a few invented pieces, the same in every environment. ----

pub const ROAD: u8 = 1;
/// Two cells wide: at x = 0 it sticks out of the grid.
pub const WIDE: u8 = 2;
pub const START: u8 = 4;
pub const FINISH: u8 = 7;
pub const MULTILAP: u8 = 23;
pub const CHECKPOINT: u8 = 24;

pub fn library() -> TrackLibrary {
    let piece = |id: u8, shape_id: i32| Piece {
        id,
        shape_id,
        cost: 1,
        env_cost: 1,
        name1: Some(format!("Block{id}")),
        name2: None,
        list: PieceList::TopFolder,
        walk_index: usize::from(id),
        tp_name: None,
        combo_parts: None,
        ground_offset: [0, 4096, 0],
        raised_offset: [0; 3],
        direction: [0, 0, -0xFFF],
        trigger: Default::default(),
        marker_entries: 0,
    };
    let mut roles = RoleSets::default();
    roles.start.insert(START);
    roles.finish.insert(FINISH);
    roles.multilap.insert(MULTILAP);
    roles.checkpoint.insert(CHECKPOINT);
    let env = |env: Environment| EnvCatalog {
        env,
        pieces: [ROAD, WIDE, START, FINISH, MULTILAP, CHECKPOINT]
            .map(|id| (id, piece(id, i32::from(id == WIDE))))
            .into_iter()
            .collect(),
        folders: Vec::new(),
        shape_names: Default::default(),
        unreached_tp: Vec::new(),
        shop: Vec::new(),
        roles: roles.clone(),
    };
    let shape = |id: u8, sx: u8| Shape {
        id,
        size: [sx, 1, 1],
        unk_0b: 0,
        grid_address: 0,
        grid: vec![1; usize::from(sx)],
    };
    TrackLibrary {
        catalog: Catalog {
            code: CodeTables {
                shapes: vec![shape(0, 1), shape(1, 2)],
                roles: [roles.clone(), roles.clone(), roles.clone()],
                model_offsets: Vec::new(),
            },
            envs: Environment::ALL.map(env).to_vec(),
        },
        code: TrackCode {
            y_offset: [0; 3],
            rotation_angles: [0, 0x1922, 0x3244, 0x4B66],
            pillar_heights: [1, 2, 4, 8],
        },
        presets: [[ScenePreset::default(); 3]; 3],
        chase1: Default::default(),
        progression: Progression::default(),
    }
}

/// A collision mesh of one upward triangle at a piece's own height.
pub fn floor() -> tmds_core::hzc::Hzc {
    let mut o = Vec::new();
    for v in [0x010Cu16, 3, 1, 0] {
        o.extend_from_slice(&v.to_le_bytes());
    }
    let (near, far) = (-0x10000i32, 0x30000i32);
    for v in [near, 0, near, near, 0, far, far, 0, near] {
        o.extend_from_slice(&v.to_le_bytes());
    }
    for v in [0u16, 1, 2, 0, 0] {
        o.extend_from_slice(&v.to_le_bytes());
    }
    tmds_core::hzc::Hzc::parse(&o).unwrap()
}

// ---- The marker test for privacy (save.md §8): a different word in every place, and the search for one. ----

/// The two words that may be told, as names only. Like the hidden ones they are made of letters that no other output
/// has in this order: the search looks for pieces of them.
pub const TRACK: &str = "TRXEQUZOVA";
pub const AUTHOR: &str = "AWJOXIVEQK";

/// The words that must never be told, by the place they are put in, which is what a failing test names.
pub const HIDDEN: [(&str, &str); 13] = [
    ("a profile's name", PROFILE),
    ("a hot-seat name", HOT_SEAT),
    ("the tail of a track's name", TRACK_TAIL),
    ("the tail of an author's name", AUTHOR_TAIL),
    ("a deleted track", DELETED),
    ("a deleted track's author", DELETED_AUTHOR),
    ("a differing second copy", SECOND),
    ("a differing second copy's author", SECOND_AUTHOR),
    ("a slot's remainder", REMAINDER),
    ("a damaged track", BROKEN),
    ("a damaged track's author", BROKEN_AUTHOR),
    ("an unused place", UNUSED),
    ("what follows the save", AFTERWARDS),
];
const PROFILE: &str = "PRQXOJIVUK";
const HOT_SEAT: &str = "HTZUQEXAJO";
const TRACK_TAIL: &str = "TKVEZOQYXI";
const AUTHOR_TAIL: &str = "AUQJIXOZEV";
const DELETED: &str = "DLYXUQAVOJ";
const DELETED_AUTHOR: &str = "DWZIJOXEKA";
const SECOND: &str = "SQYXAJUVOK";
const SECOND_AUTHOR: &str = "SWQOZIXUJE";
const REMAINDER: &str = "RMJUXEVOQA";
const BROKEN: &str = "BKXIZAQUVO";
const BROKEN_AUTHOR: &str = "BWJEXOQIZU";
const UNUSED: &str = "UNVOXIQAJU";
pub const AFTERWARDS: &str = "AFXUJOZIQE";

pub fn flip(bytes: &mut [u8], at: usize) {
    bytes[at] ^= 0x10;
}

pub fn named(base: &Packed, track: [u8; 12], author: [u8; 12]) -> Packed {
    Packed {
        track_name: track,
        author_name: author,
        ..base.clone()
    }
}

/// An image with every word but the last in its place, all tracks made from `base`. Slot 1: a plain track. 2: names
/// with tails. 3: deleted. 4: a second copy that differs. 5: a remainder behind it. 6: both copies damaged. 7: a size
/// that does not fit. 8: a piece that cannot be drawn. [`AFTERWARDS`] is for the end of a longer file.
pub fn marked(base: &Packed) -> Vec<u8> {
    let mut people = [HOT_SEAT; 9];
    people[0] = PROFILE;
    let mut i = Image {
        people: [people; 3],
        ..Image::default()
    };
    let plain = named(base, name(TRACK), name(AUTHOR));
    for slot in [1, 4, 5] {
        i.save(slot, &plain.pack());
    }
    let tails = named(
        base,
        name_and_tail("T", TRACK_TAIL),
        name_and_tail("A", AUTHOR_TAIL),
    );
    i.save(2, &tails.pack());
    let deleted = named(base, name(DELETED), name(DELETED_AUTHOR));
    i.save(3, &deleted.pack());
    i.sizes[3] = 0;
    let second = named(base, name(SECOND), name(SECOND_AUTHOR));
    i.write_copy(4, 2, &second.pack());
    let broken = named(base, name(BROKEN), name(BROKEN_AUTHOR));
    i.save(6, &broken.pack());
    for copy in [1, 2] {
        let behind = slot_at(5, copy) + 200;
        i.bytes[behind..behind + 10].copy_from_slice(REMAINDER.as_bytes());
        flip(&mut i.bytes, slot_at(6, copy) + 60);
    }
    let mut long = plain.pack();
    long.extend([0; 5]);
    i.save(7, &long);
    let mut bad = plain;
    bad.pieces.push([ROAD, 0, 40, 0, 0]);
    i.save(8, &bad.pack());
    for at in [0xC50, 0xFD00] {
        i.bytes[at..at + 10].copy_from_slice(UNUSED.as_bytes());
    }
    i.build()
}

/// Letters of a word that count as a leak of it.
const PIECE: usize = 4;
/// Where bytes were replaced by a sign for what cannot be shown: this many in a row, and this many of them still there.
const BLURRED: usize = 7;
const CLEAR: usize = 3;
/// In a stream of [`Search`]: the sign for a character that cannot be shown, and anything that is no byte.
const UNKNOWN: u16 = 0x100;
const NO_BYTE: u16 = 0x101;

/// The bytes that `word` alone decides when it begins at bit `shift` of a byte (lowest bit first, as saves are written).
fn shifted(word: &str, shift: u32) -> Vec<u8> {
    let b = word.as_bytes();
    if shift == 0 {
        return b.to_vec();
    }
    b.windows(2)
        .map(|w| w[0] >> (8 - shift) | w[1] << shift)
        .collect()
}

/// Looks for words in a text, in any of the forms in which bytes of a save could get there: [`PIECE`] letters of a word
/// in a row are enough, or one more at the seven bit shifts (the names of a profile are not byte-aligned), next to each
/// other or with another byte between each two (the two names of a packed track). The text is read as characters (as they are,
/// and with escapes undone), as a list of numbers in decimal or hex, and as runs of hex digits.
pub struct Search {
    /// Pieces and the number of their word; for text with upper-case letters only.
    exact: HashMap<[u8; PIECE], usize>,
    folded: HashMap<[u8; PIECE], usize>,
    /// By word.
    blurred: Vec<Vec<[u8; BLURRED]>>,
}

impl Search {
    pub fn new(words: &[&str]) -> Self {
        let (mut exact, mut folded) = (HashMap::new(), HashMap::new());
        let blurred = words.iter().map(|word| {
            let bytes = (0..8).map(|shift| shifted(word, shift));
            bytes
                .flat_map(|b| {
                    b.windows(BLURRED)
                        .map(|w| w.try_into().unwrap())
                        .collect::<Vec<_>>()
                })
                .collect()
        });
        let blurred = blurred.collect();
        for (k, word) in words.iter().enumerate() {
            for shift in 0..8 {
                for w in shifted(word, shift).windows(PIECE) {
                    let piece: [u8; PIECE] = w.try_into().unwrap();
                    let old = exact.insert(piece, k);
                    assert!(
                        old.is_none_or(|o| o == k),
                        "words {old:?} and {k} are alike"
                    );
                    folded.insert(piece.map(|b| b.to_ascii_uppercase()), k);
                }
            }
        }
        Self {
            exact,
            folded,
            blurred,
        }
    }

    /// The numbers of the words of which the text holds a piece.
    pub fn find(&self, text: &str) -> BTreeSet<usize> {
        let mut out = BTreeSet::new();
        let latin1 = |t: &str| -> Vec<u16> {
            t.chars()
                .map(|c| match c {
                    char::REPLACEMENT_CHARACTER => UNKNOWN,
                    c => u8::try_from(c).map_or(NO_BYTE, u16::from),
                })
                .collect()
        };
        let chars = |t: &str| latin1(&t.to_ascii_uppercase());
        // Bytes read as UTF-8 where they happened to be.
        let utf8 = |t: &str| -> Vec<u16> {
            let mut out = Vec::new();
            for c in t.chars() {
                if c == char::REPLACEMENT_CHARACTER {
                    out.push(UNKNOWN);
                } else {
                    out.extend(c.to_string().bytes().map(u16::from));
                }
            }
            out
        };
        let mut characters = |t: &str| {
            scan(&chars(t), &self.folded, &mut out);
            if t.contains(char::REPLACEMENT_CHARACTER) {
                scan_blurred(&latin1(t), &self.blurred, &mut out);
                scan_blurred(&utf8(t), &self.blurred, &mut out);
            }
        };
        characters(text);
        if text.contains('\\') {
            characters(&unescaped(text));
        }
        let (mut decimal, mut hex) = (Vec::new(), Vec::new());
        for part in text.split(|c: char| !c.is_ascii_alphanumeric()) {
            if part.is_empty() {
                continue;
            }
            let digits = part
                .strip_prefix("0x")
                .or_else(|| part.strip_prefix('x'))
                .unwrap_or(part);
            decimal.push(part.parse::<u8>().map_or(NO_BYTE, u16::from));
            hex.push(u8::from_str_radix(digits, 16).map_or(NO_BYTE, u16::from));
            if digits.len() >= 2 * PIECE && digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                for from in [0, 1] {
                    let pairs = digits.as_bytes()[from..].as_chunks::<2>().0.iter();
                    let run: Vec<u16> = pairs
                        .map(|d| std::str::from_utf8(d).unwrap())
                        .map(|d| u16::from_str_radix(d, 16).unwrap())
                        .collect();
                    scan(&run, &self.exact, &mut out);
                }
            }
        }
        scan(&decimal, &self.exact, &mut out);
        scan(&hex, &self.exact, &mut out);
        out
    }
}

fn scan(stream: &[u16], pieces: &HashMap<[u8; PIECE], usize>, out: &mut BTreeSet<usize>) {
    for step in [1, 2] {
        for w in stream.windows((PIECE - 1) * step + 1) {
            let at: [u16; PIECE] = std::array::from_fn(|i| w[i * step]);
            // Most of a long output is one number again and again.
            if at.iter().any(|&v| v != at[0]) && at.iter().all(|&v| v < UNKNOWN) {
                out.extend(pieces.get(&at.map(|v| v as u8)));
            }
        }
    }
}

/// Looks for [`BLURRED`] bytes in a row of which some have become [`UNKNOWN`], at least [`CLEAR`] have not, and all the
/// unknown ones could not be shown.
fn scan_blurred(stream: &[u16], words: &[Vec<[u8; BLURRED]>], out: &mut BTreeSet<usize>) {
    for step in [1, 2] {
        for w in stream.windows((BLURRED - 1) * step + 1) {
            let at: [u16; BLURRED] = std::array::from_fn(|i| w[i * step]);
            let unknown = at.iter().filter(|&&v| v == UNKNOWN).count();
            if unknown == 0 || BLURRED - unknown < CLEAR {
                continue;
            }
            for (k, runs) in words.iter().enumerate() {
                let same = |run: &[u8; BLURRED]| {
                    at.iter().zip(run).all(|(&v, &b)| {
                        v == u16::from(b) || (v == UNKNOWN && !(0x20..0x7F).contains(&b))
                    })
                };
                if runs.iter().any(same) {
                    out.insert(k);
                }
            }
        }
    }
}

/// The text with the escapes of Rust and JSON undone, as far as they stand for bytes.
fn unescaped(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('\\') {
        out.push_str(before);
        let digits = |s: &str, n: usize| {
            let hex = s
                .get(..n)
                .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))?;
            char::from_u32(u32::from_str_radix(hex, 16).ok()?)
        };
        let braces = after
            .strip_prefix("u{")
            .and_then(|s| s.split_once('}'))
            .and_then(|(h, s)| Some((digits(h, h.len())?, s)));
        let fixed = |sign: char, n: usize| {
            let s = after.strip_prefix(sign)?;
            Some((digits(s, n)?, &s[n..]))
        };
        let simple = || {
            let c = after.chars().next()?;
            let meant = match c {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                '0' => '\0',
                c => c,
            };
            Some((meant, &after[c.len_utf8()..]))
        };
        let Some((c, s)) = braces
            .or_else(|| fixed('x', 2))
            .or_else(|| fixed('u', 4))
            .or_else(simple)
        else {
            return out;
        };
        out.push(c);
        rest = s;
    }
    out.push_str(rest);
    out
}

/// Whether a text holds a piece of a word ([`Search`]).
pub fn holds(text: &str, word: &str) -> bool {
    !Search::new(&[word]).find(text).is_empty()
}

/// The search for everything hidden, then the two names: a number below [`HIDDEN`]'s length is a hidden word's.
pub fn search_all() -> Search {
    let words: Vec<&str> = HIDDEN.iter().map(|h| h.1).chain([TRACK, AUTHOR]).collect();
    Search::new(&words)
}
