//! Tracks in the form of TrackMania Nations Forever, made up from nothing for tests: no file of that game or of anybody was used for them, and none is in the repository.

#![allow(dead_code)]

/// What a made-up track has.
#[derive(Clone)]
pub struct Made {
    pub name: String,
    pub author: Option<String>,
    pub environment: String,
    /// Name, turn, cell and flags.
    pub blocks: Vec<(String, u8, [u8; 3], u32)>,
    pub laps: Option<u32>,
    pub is_locked: bool,
    pub has_mod: bool,
    pub is_extended: bool,
    /// The first block has a picture of somebody's own, and the last one the same.
    pub has_skins: bool,
    /// All classes have their other numbers.
    pub is_old: bool,
    pub is_packed: bool,
    /// Before the blocks: the stock of a puzzle and the medals.
    pub has_nodes: bool,
}

/// On the ground.
pub const GROUND: u32 = 1 << 12;
/// Plain road is a straight in this form, and a corner in that.
pub const STRAIGHT: u32 = 3;
pub const CORNER: u32 = 2;

impl Default for Made {
    fn default() -> Self {
        let road = |z: u8| {
            (
                "StadiumRoadMain".to_owned(),
                0,
                [10, 1, z],
                GROUND | STRAIGHT,
            )
        };
        let one = |name: &str, z: u8| (name.to_owned(), 0, [10, 1, z], GROUND);
        Self {
            name: "$o$f00Hills$z of $$5".into(),
            author: Some("$iJo".into()),
            environment: "Stadium".into(),
            blocks: vec![
                one("StadiumRoadMainStartLine", 5),
                road(6),
                road(7),
                one("StadiumRoadMainFinishLine", 8),
            ],
            laps: None,
            is_locked: false,
            has_mod: false,
            is_extended: false,
            has_skins: false,
            is_old: false,
            is_packed: true,
            has_nodes: true,
        }
    }
}

const END: u32 = 0xFACA_DE01;
const SKIP: u32 = 0x534B_4950;

#[derive(Default)]
struct Out {
    bytes: Vec<u8>,
    words: Vec<String>,
    has_words: bool,
}

impl Out {
    fn u32(&mut self, v: u32) -> &mut Self {
        self.bytes.extend(v.to_le_bytes());
        self
    }
    fn text(&mut self, s: &str) -> &mut Self {
        self.u32(s.len() as u32);
        self.bytes.extend(s.as_bytes());
        self
    }
    /// A word that is written once and then only named.
    fn word(&mut self, s: &str) -> &mut Self {
        if !std::mem::replace(&mut self.has_words, true) {
            self.u32(3);
        }
        match self.words.iter().position(|w| w == s) {
            Some(i) => self.u32(0x4000_0000 | (i as u32 + 1)),
            None => {
                self.words.push(s.to_owned());
                self.u32(0x4000_0000).text(s)
            }
        }
    }
    fn zeros(&mut self, n: usize) -> &mut Self {
        self.bytes.extend(std::iter::repeat_n(0, 4 * n));
        self
    }
    /// A file that belongs to it.
    fn file(&mut self, path: &str) -> &mut Self {
        self.bytes.push(3);
        self.bytes.extend([7; 32]);
        self.text(path);
        if !path.is_empty() {
            self.text("");
        }
        self
    }
    /// A chunk that can be left out.
    fn can_go(&mut self, id: u32, chunk: &[u8]) -> &mut Self {
        self.u32(id).u32(SKIP).u32(chunk.len() as u32);
        self.bytes.extend(chunk);
        self
    }
}

impl Made {
    fn id(&self, id: u32) -> u32 {
        let of = |usual: u32, old: u32| (id & 0xFFFF_F000 == usual).then_some(old | (id & 0xFFF));
        let old = of(0x0304_3000, 0x2400_3000)
            .or(of(0x0301_B000, 0x2403_C000))
            .or(of(0x0305_B000, 0x2400_C000))
            .or(of(0x0305_9000, 0x2403_A000));
        old.filter(|_| self.is_old).unwrap_or(id)
    }

    /// Everything that can be packed.
    pub fn body(&self) -> Vec<u8> {
        let mut o = Out::default();
        o.u32(self.id(0x0304_300D))
            .word("StadiumCar")
            .word("Vehicles")
            .word("Nadeo");
        o.u32(self.id(0x0304_3011));
        if self.has_nodes {
            o.u32(1)
                .u32(self.id(0x0301_B000))
                .u32(self.id(0x0301_B000))
                .u32(1);
            o.word("StadiumRoadMain")
                .word("Stadium")
                .word("Nadeo")
                .u32(12)
                .u32(END);
            o.u32(2).u32(self.id(0x0305_B000));
            o.u32(self.id(0x0305_B001))
                .text("Tip")
                .text("")
                .text("")
                .text("");
            o.u32(self.id(0x0305_B004))
                .zeros(5)
                .u32(self.id(0x0305_B008))
                .zeros(2);
            o.can_go(self.id(0x0305_B00A), &[0; 28]).u32(END);
        } else {
            o.u32(u32::MAX).u32(u32::MAX);
        }
        o.u32(6);
        let laps = self.laps.map_or([0, 1], |n| [1, n]);
        o.can_go(self.id(0x0304_3018), &laps.map(u32::to_le_bytes).concat());
        o.u32(self.id(0x0304_301F));
        o.word("made-up-track")
            .word(&self.environment)
            .word("the.account")
            .text(&self.name);
        o.word("Day").word(&self.environment).word("Nadeo");
        o.u32(32)
            .u32(32)
            .u32(32)
            .u32(0)
            .u32(1)
            .u32(self.blocks.len() as u32);
        for (i, (name, turn, cell, flags)) in self.blocks.iter().enumerate() {
            if i == 1 {
                // One that is none, and is not counted.
                o.word("Unassigned1");
                o.bytes.extend([0; 4]);
                o.u32(u32::MAX);
            }
            let has_skin = self.has_skins && (i == 0 || i + 1 == self.blocks.len());
            o.word(name);
            o.bytes.push(*turn);
            o.bytes.extend(cell);
            o.u32(flags | if has_skin { 0x8000 } else { 0 });
            if has_skin {
                o.word("somebody").u32(3);
                if i == 0 {
                    o.u32(self.id(0x0305_9000))
                        .u32(self.id(0x0305_9002))
                        .text("Hello");
                    o.file("Skins\\Any\\Mine.zip").file("").u32(END);
                }
            }
        }
        // Behind the blocks comes what is not taken apart, also what nobody knows.
        o.u32(0x0304_3022).u32(1);
        if self.has_mod {
            let mut file = Out::default();
            file.file("Skins\\Stadium\\Mod\\Mine.zip");
            o.can_go(self.id(0x0304_3019), &file.bytes);
        }
        if self.is_locked {
            let mut hash = [9; 20];
            hash[16..].copy_from_slice(&5u32.to_le_bytes());
            o.can_go(self.id(0x0304_3029), &hash);
        }
        if self.is_extended {
            o.can_go(0x3F00_1001, &[1, 2, 3]);
        }
        o.u32(END);
        o.bytes
    }

    pub fn file(&self) -> Vec<u8> {
        around(&self.body(), self.is_packed, self)
    }
}

/// A file with this body.
pub fn around(body: &[u8], is_packed: bool, of: &Made) -> Vec<u8> {
    let mut user = Out::default();
    match &of.author {
        None => drop(user.u32(0)),
        Some(author) => {
            let mut chunk = Out::default();
            chunk
                .u32(1)
                .u32(0)
                .text("the.account")
                .text(author)
                .text("World|Somewhere")
                .text("");
            // A large one before it, with the mark for that.
            user.u32(2).u32(of.id(0x0304_3007)).u32(0x8000_0000 | 5);
            user.u32(of.id(0x0304_3008)).u32(chunk.bytes.len() as u32);
            user.bytes.extend([1; 5]);
            user.bytes.extend(chunk.bytes);
        }
    }
    let mut o = Out::default();
    o.bytes.extend(b"GBX\x06\x00BU");
    o.bytes.push(if is_packed { b'C' } else { b'U' });
    o.bytes.push(b'R');
    o.u32(of.id(0x0304_3000)).u32(user.bytes.len() as u32);
    o.bytes.extend(user.bytes);
    o.u32(4).u32(0);
    if is_packed {
        let packed = pack(body);
        o.u32(body.len() as u32).u32(packed.len() as u32);
        o.bytes.extend(packed);
    } else {
        o.bytes.extend(body);
    }
    o.bytes
}

/// An LZO1X stream that repeats nothing: one run with all bytes, and the end. At least 19 bytes.
pub fn pack(bytes: &[u8]) -> Vec<u8> {
    let more = bytes.len() - 18;
    let zeros = (more - 1) / 255;
    let mut out = vec![0];
    out.extend(std::iter::repeat_n(0, zeros));
    out.push((more - 255 * zeros) as u8);
    out.extend(bytes);
    out.extend([0x11, 0, 0]);
    out
}
