//! Tracks of other TrackMania games as they store them: `.Challenge.Gbx`, read as far as the list of blocks (`docs/studio/tmnf-import.md`, with the source of each part).
//!
//! Written from the public description of the format, for files from strangers: **every length is compared with what is there before anything is made of it**, nothing is
//! read twice, and a part that nobody has described ends the reading with an error instead of a guess. What comes behind the list of blocks is not taken apart. It is
//! only looked through for five marks ([`Challenge::is_locked`] and others).

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::bytes::{u16_at, u32_at, usize_from};

/// The largest file that is read.
pub const MAX_FILE: usize = 16 << 20;
/// The largest it may become when it is unpacked.
pub const MAX_BODY: usize = 32 << 20;
/// More blocks than this are no track that anybody has built by hand.
pub const MAX_BLOCKS: u32 = 100_000;
/// The longest name of a track, a block or a person, in bytes.
const MAX_NAME: usize = 1024;
/// So many different things can be in one file, at most.
const MAX_NODES: u32 = 1 << 20;

const CHALLENGE: u32 = 0x0304_3000;
const COLLECTOR_LIST: u32 = 0x0301_B000;
const PARAMETERS: u32 = 0x0305_B000;
const BLOCK_SKIN: u32 = 0x0305_9000;
/// Ends a list of chunks.
const END: u32 = 0xFACA_DE01;
/// Behind the number of a chunk that can be left out; its length follows.
const SKIP: u32 = 0x534B_4950;
/// The number of the environment, where it is not written as a word.
const STADIUM: u32 = 6;

/// Why a file was not read. None of these repeats anything out of the file but numbers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GbxError {
    #[error("this is no file of a TrackMania game (.Gbx)")]
    NotGbx,
    #[error("it is written in a form of the format (version {0}) that is not read here")]
    Version(u16),
    #[error("it is written as text; only the usual, binary form is read here")]
    Text,
    #[error("it is a file of a TrackMania game, but not a track (its kind is {0:08X})")]
    NotATrack(u32),
    #[error("it refers to other files, which no track does")]
    Refers,
    #[error("{what} is larger than the {limit} that are read")]
    TooLarge { what: &'static str, limit: usize },
    #[error("it is cut off or damaged: {0}")]
    Damaged(&'static str),
    #[error("it is damaged: what is packed in it can't be unpacked")]
    Unpack,
    /// The number of the chunk or of the kind of thing.
    #[error("it has a part ({0:08X}) before its blocks that is not known here")]
    Unknown(u32),
    #[error("there is no list of blocks in it")]
    NoBlocks,
}

/// A block as it stands in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub name: Arc<str>,
    /// Quarter turns, 0 to 3.
    pub turn: u8,
    pub cell: [u8; 3],
    pub flags: u32,
    /// It has a picture of somebody's own, or another author.
    pub has_skin: bool,
}

impl Placed {
    /// Which form of the block it is. For plain road: dead end, corner, straight and so on.
    pub fn variant(&self) -> u8 {
        (self.flags & 0x3F) as u8
    }

    /// Whether the game has put it there by itself: a pillar below a road, or the closed end of one.
    pub fn is_added_by_the_game(&self) -> bool {
        self.flags & 0x6000 != 0
    }
}

/// What is read of a track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Challenge {
    /// Without the signs for colours and styles.
    pub name: String,
    /// As the person calls themselves, without those signs. The name of their account is never taken over.
    pub author: Option<String>,
    /// `Stadium`, or another one's name. `None`: the file doesn't say it in words.
    pub environment: Option<String>,
    /// How many squares the ground has, and how many rows are above it.
    pub size: [u32; 3],
    pub blocks: Vec<Placed>,
    /// `None`: it is no track with laps, or that is not said.
    pub laps: Option<u32>,
    /// Its author has given it a password.
    pub is_locked: bool,
    /// It looks different from the game's own (a mod).
    pub has_mod: bool,
    /// It was made with an extension of the game, TMUnlimiter, which keeps the real track elsewhere in the file.
    pub is_extended: bool,
}

/// Files of that game can have either of two numbers for the same kind of thing. This gives the usual one.
fn usual(id: u32) -> u32 {
    let kind = match id & 0xFFFF_F000 {
        0x2400_3000 => CHALLENGE,
        0x2403_C000 => COLLECTOR_LIST,
        0x2400_C000 => PARAMETERS,
        0x2403_A000 => BLOCK_SKIN,
        other => other,
    };
    kind | (id & 0xFFF)
}

type Result<T> = std::result::Result<T, GbxError>;

/// What stands where a name can stand.
#[derive(Debug, Clone)]
enum Word {
    Text(Arc<str>),
    Number(u32),
    None,
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    /// Words that were there already: later ones refer to them.
    words: Vec<Arc<str>>,
    has_words: bool,
    /// Things that were read already.
    nodes: BTreeSet<u32>,
    /// How many there can be.
    count: u32,
}

const CUT: GbxError = GbxError::Damaged("it ends too early");

impl<'a> Reader<'a> {
    fn new(data: &'a [u8], count: u32) -> Self {
        Self {
            data,
            at: 0,
            words: Vec::new(),
            has_words: false,
            nodes: BTreeSet::new(),
            count,
        }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(len).ok_or(CUT)?;
        let out = self.data.get(self.at..end).ok_or(CUT)?;
        self.at = end;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        let out = u16_at(self.data, self.at).ok_or(CUT)?;
        self.at += 2;
        Ok(out)
    }

    fn u32(&mut self) -> Result<u32> {
        let out = u32_at(self.data, self.at).ok_or(CUT)?;
        self.at += 4;
        Ok(out)
    }

    fn numbers(&mut self, n: usize) -> Result<()> {
        self.take(4 * n).map(drop)
    }

    /// A text of any length that is there.
    fn bytes(&mut self) -> Result<&'a [u8]> {
        let len = usize_from(self.u32()?);
        self.take(len)
    }

    fn name(&mut self) -> Result<String> {
        let bytes = self.bytes()?;
        if bytes.len() > MAX_NAME {
            return Err(GbxError::Damaged("a name is far too long"));
        }
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    fn word(&mut self) -> Result<Word> {
        if !std::mem::replace(&mut self.has_words, true) && self.u32()? != 3 {
            return Err(GbxError::Damaged("its names are stored in an unknown way"));
        }
        let index = self.u32()?;
        if index == u32::MAX {
            return Ok(Word::None);
        }
        // The two highest bits say what it is, the others which one.
        let which = index & 0x3FFF_FFFF;
        match (index >> 30, which) {
            (0, number) => Ok(Word::Number(number)),
            (_, 0) => {
                let new: Arc<str> = self.name()?.into();
                self.words.push(Arc::clone(&new));
                Ok(Word::Text(new))
            }
            (_, n) => {
                let known = self.words.get(usize_from(n) - 1);
                let known = known.ok_or(GbxError::Damaged("a name refers to none"))?;
                Ok(Word::Text(Arc::clone(known)))
            }
        }
    }

    /// Name, collection and author of something.
    fn words(&mut self) -> Result<[Word; 3]> {
        Ok([self.word()?, self.word()?, self.word()?])
    }

    /// A file that belongs to it. Whether one is named.
    fn file(&mut self) -> Result<bool> {
        let version = self.u8()?;
        if version >= 3 {
            self.take(32)?;
        }
        let is_named = !self.bytes()?.is_empty();
        if is_named && version >= 1 {
            self.bytes()?;
        }
        Ok(is_named)
    }

    /// The length of a chunk that can be left out, if this one can.
    fn skips(&mut self) -> Result<Option<usize>> {
        if u32_at(self.data, self.at) != Some(SKIP) {
            return Ok(None);
        }
        self.at += 4;
        Ok(Some(usize_from(self.u32()?)))
    }

    /// Another thing inside this one, if there is one. Only those are known that can come before the blocks, and none of them holds another.
    fn node(&mut self) -> Result<bool> {
        let index = self.u32()?;
        if index == u32::MAX {
            return Ok(false);
        }
        if index > self.count {
            return Err(GbxError::Damaged("a part of it refers to none"));
        }
        if !self.nodes.insert(index) {
            return Ok(true);
        }
        let kind = usual(self.u32()?);
        loop {
            let id = self.u32()?;
            if id == END {
                return Ok(true);
            }
            if let Some(len) = self.skips()? {
                self.take(len)?;
                continue;
            }
            let id = usual(id);
            match (kind, id & 0xFFF) {
                _ if id & 0xFFFF_F000 != kind => return Err(GbxError::Unknown(id)),
                (COLLECTOR_LIST, 0x000) => {
                    for _ in 0..self.u32()? {
                        self.words()?;
                        self.numbers(1)?;
                    }
                }
                (PARAMETERS, 0x000) => self.numbers(8)?,
                (PARAMETERS, 0x001) => {
                    for _ in 0..4 {
                        self.bytes()?;
                    }
                }
                (PARAMETERS, 0x002) => self.numbers(16)?,
                (PARAMETERS, 0x003) => self.numbers(6)?,
                (PARAMETERS, 0x004) => self.numbers(5)?,
                (PARAMETERS, 0x005) => self.numbers(3)?,
                (PARAMETERS, 0x006) => {
                    let len = usize_from(self.u32()?).checked_mul(4).ok_or(CUT)?;
                    self.take(len)?;
                }
                (PARAMETERS, 0x007) => self.numbers(1)?,
                (PARAMETERS, 0x008) => self.numbers(2)?,
                // The author's own drive. In a stored track it is not there.
                (PARAMETERS, 0x00D) if self.u32()? == u32::MAX => {}
                (BLOCK_SKIN, 0x000) => {
                    self.bytes()?;
                    self.bytes()?;
                }
                (BLOCK_SKIN, 0x001) => {
                    self.bytes()?;
                    self.file()?;
                }
                (BLOCK_SKIN, 0x002) => {
                    self.bytes()?;
                    self.file()?;
                    self.file()?;
                }
                _ => return Err(GbxError::Unknown(id)),
            }
        }
    }
}

/// The part that is not packed.
struct Head {
    author: Option<String>,
    nodes: u32,
    /// Where the body begins, and whether it is packed.
    body: usize,
    is_packed: bool,
}

fn head(data: &[u8]) -> Result<Head> {
    if data.get(..3) != Some(b"GBX") {
        return Err(GbxError::NotGbx);
    }
    let mut r = Reader::new(data, 0);
    r.at = 3;
    let version = r.u16()?;
    if !(3..=6).contains(&version) {
        return Err(GbxError::Version(version));
    }
    if r.u8()? != b'B' {
        return Err(GbxError::Text);
    }
    if r.u8()? != b'U' {
        return Err(GbxError::Refers);
    }
    let is_packed = match r.u8()? {
        b'C' => true,
        b'U' => false,
        _ => return Err(GbxError::Damaged("it doesn't say whether it is packed")),
    };
    if version >= 4 {
        r.u8()?;
    }
    let kind = r.u32()?;
    if usual(kind) != CHALLENGE {
        return Err(GbxError::NotATrack(kind));
    }
    let mut author = None;
    if version >= 6 {
        let user = r.bytes()?;
        author = author_in(user);
    }
    let nodes = r.u32()?;
    if nodes > MAX_NODES {
        return Err(GbxError::TooLarge {
            what: "the number of its parts",
            limit: MAX_NODES as usize,
        });
    }
    if r.u32()? != 0 {
        return Err(GbxError::Refers);
    }
    Ok(Head {
        author,
        nodes,
        body: r.at,
        is_packed,
    })
}

/// What the author calls themselves. It is nice to have: whatever is wrong there, nothing else depends on it.
fn author_in(user: &[u8]) -> Option<String> {
    let count = u32_at(user, 0)?;
    let mut at = usize_from(count).checked_mul(8)?.checked_add(4)?;
    let entries = user.get(4..at)?;
    for e in entries.as_chunks::<8>().0 {
        // The highest bit says that it is a large one.
        let len = usize_from(u32_at(e, 4)? & 0x7FFF_FFFF);
        let end = at.checked_add(len)?;
        let chunk = user.get(at..end)?;
        at = end;
        if usual(u32_at(e, 0)?) != CHALLENGE + 8 {
            continue;
        }
        let mut r = Reader::new(chunk, 0);
        r.numbers(2).ok()?;
        // The name of the account.
        r.bytes().ok()?;
        let name = without_styles(&r.name().ok()?);
        return Some(name).filter(|n| !n.is_empty());
    }
    None
}

fn unpacked(data: &[u8], head: &Head) -> Result<Vec<u8>> {
    let mut r = Reader::new(data, 0);
    r.at = head.body;
    let too_large = GbxError::TooLarge {
        what: "what is packed in it",
        limit: MAX_BODY,
    };
    if !head.is_packed {
        let rest = r.data.get(r.at..).unwrap_or_default();
        return Ok(rest.to_vec());
    }
    let len = usize_from(r.u32()?);
    if len > MAX_BODY {
        return Err(too_large);
    }
    let packed = r.bytes()?;
    // No LZO stream gives more than 255 bytes for one.
    if len > packed.len().saturating_mul(256) {
        return Err(GbxError::Unpack);
    }
    let mut out = vec![0; len];
    match lzo::decompress_into(packed, &mut out) {
        Ok(n) if n == len => Ok(out),
        _ => Err(GbxError::Unpack),
    }
}

/// The list of blocks and what stands before it in the same chunk.
struct List {
    environment: Word,
    name: String,
    size: [u32; 3],
    blocks: Vec<Placed>,
}

fn list(r: &mut Reader<'_>, is_old: bool) -> Result<List> {
    // The author here is the name of the account.
    let [_, environment, _] = r.words()?;
    let name = without_styles(&r.name()?);
    r.words()?;
    let size = [r.u32()?, r.u32()?, r.u32()?];
    r.u32()?;
    let version = if is_old { 0 } else { r.u32()? };
    let count = r.u32()?;
    if count > MAX_BLOCKS {
        return Err(GbxError::TooLarge {
            what: "the number of its blocks",
            limit: MAX_BLOCKS as usize,
        });
    }
    let mut blocks = Vec::new();
    while blocks.len() < usize_from(count) {
        let name = match r.word()? {
            Word::Text(name) => name,
            _ => return Err(GbxError::Damaged("a block has no name")),
        };
        let turn = r.u8()?;
        if turn > 3 {
            return Err(GbxError::Damaged("a block is turned too often"));
        }
        let cell = [r.u8()?, r.u8()?, r.u8()?];
        let (flags, is_none) = match version {
            0 => {
                let f = r.u16()?;
                (u32::from(f), f == u16::MAX)
            }
            _ => {
                let f = r.u32()?;
                (f, f == u32::MAX)
            }
        };
        if is_none {
            // It stands in the list and is none, and does not count.
            continue;
        }
        let has_skin = flags & 0x8000 != 0;
        if has_skin {
            r.word()?;
            r.node()?;
        }
        if version > 0 && flags & 0x10_0000 != 0 {
            r.node()?;
        }
        blocks.push(Placed {
            name,
            turn,
            cell,
            flags,
            has_skin,
        });
    }
    Ok(List {
        environment,
        name,
        size,
        blocks,
    })
}

/// What single marks in the file say about it.
#[derive(Default)]
struct Marks {
    laps: Option<u32>,
    is_locked: bool,
    has_mod: bool,
    is_extended: bool,
}

impl Marks {
    /// A chunk that can be left out, with what is in it.
    fn see(&mut self, id: u32, chunk: &[u8]) {
        match usual(id) {
            0x0304_3014 => {
                // A number and the password, which is empty if there is none.
                self.is_locked |= u32_at(chunk, 4).is_some_and(|len| len > 0);
            }
            0x0304_3029 => self.is_locked |= chunk.iter().take(16).any(|b| *b != 0),
            0x0304_3018 if u32_at(chunk, 0) == Some(1) => self.laps = u32_at(chunk, 4),
            0x0304_3019 => {
                self.has_mod |= Reader::new(chunk, 0).file().unwrap_or(false);
            }
            0x3F00_1000..=0x3F00_1003 => self.is_extended = true,
            _ => {}
        }
    }

    /// Looks for them behind the blocks, where the rest is not taken apart: by their number and the word that follows.
    fn look_for(&mut self, rest: &[u8]) {
        let mark = SKIP.to_le_bytes();
        for (at, _) in rest.windows(4).enumerate().filter(|(_, w)| *w == mark) {
            let id = at.checked_sub(4).and_then(|at| u32_at(rest, at));
            let len = u32_at(rest, at + 4).map(usize_from);
            let (Some(id), Some(len)) = (id, len) else {
                continue;
            };
            let from = at + 8;
            // Nothing of it is long, but for what the extension keeps.
            let chunk = rest.get(from..from.saturating_add(len).min(rest.len()));
            self.see(id, chunk.unwrap_or_default());
        }
    }
}

/// Reads a track.
///
/// # Errors
/// Why it is not read: it is no track, larger than the limits, damaged, or has a part that is not known here.
pub fn read(data: &[u8]) -> Result<Challenge> {
    if data.len() > MAX_FILE {
        return Err(GbxError::TooLarge {
            what: "the file",
            limit: MAX_FILE,
        });
    }
    let head = head(data)?;
    let body = unpacked(data, &head)?;
    let mut r = Reader::new(&body, head.nodes);
    let mut marks = Marks::default();
    let list = loop {
        let id = r.u32()?;
        if id == END {
            return Err(GbxError::NoBlocks);
        }
        if let Some(len) = r.skips()? {
            marks.see(id, r.take(len)?);
            continue;
        }
        match usual(id) {
            0x0304_300D => drop(r.words()?),
            0x0304_3011 => {
                r.node()?;
                r.node()?;
                r.numbers(1)?;
            }
            0x0304_3012 => drop(r.bytes()?),
            0x0304_3013 => break list(&mut r, true)?,
            0x0304_301F => break list(&mut r, false)?,
            id => return Err(GbxError::Unknown(id)),
        }
    };
    marks.look_for(body.get(r.at..).unwrap_or_default());
    let environment = match list.environment {
        Word::Text(name) => Some(name.to_string()),
        Word::Number(STADIUM) => Some("Stadium".to_owned()),
        Word::Number(_) | Word::None => None,
    };
    Ok(Challenge {
        name: list.name,
        author: head.author,
        environment,
        size: list.size,
        blocks: list.blocks,
        laps: marks.laps,
        is_locked: marks.is_locked,
        has_mod: marks.has_mod,
        is_extended: marks.is_extended,
    })
}

/// A name without the signs for colours, styles and links: `$f00Hills` is *Hills*. `$$` is one `$`.
pub fn without_styles(name: &str) -> String {
    let mut out = String::new();
    let mut all = name.chars().peekable();
    while let Some(c) = all.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match all.next() {
            Some('$') => out.push('$'),
            Some('l' | 'L' | 'h' | 'H') if all.peek() == Some(&'[') => {
                // The address of a link.
                all.by_ref().find(|c| *c == ']');
            }
            Some(c) if c.is_ascii_hexdigit() => {
                for _ in 0..2 {
                    all.next_if(char::is_ascii_hexdigit);
                }
            }
            _ => {}
        }
    }
    out.trim().to_owned()
}

/// Made-up files, for all tests here.
#[cfg(test)]
#[path = "../tests/common/gbx.rs"]
pub(crate) mod made_up;

#[cfg(test)]
#[path = "gbx_tests.rs"]
mod tests;
