//! `name.tmdsblock`: a block of one's own as a file (`docs/studio/own-blocks.md` 1).

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::zip::{entries, pack};
use super::{Look, OwnBlock, Part, Shape, ShapeError};
use crate::names::is_name;
use crate::pieces::{Catalog, Environment, PieceList};

/// The largest file.
pub const MAX_FILE: usize = 32 << 20;
/// The largest look, a `.glb`.
pub const MAX_LOOK: usize = 8 << 20;
const MAX_JSON: usize = 64 << 10;
/// Those of today are 7. The others are of later versions.
const MAX_ENTRIES: usize = 64;

const FORMAT: &str = "tmds-block";
/// The version of what is written here, and what a reader has to understand of it at least.
const VERSION: u32 = 1;
const NEEDS: u32 = 1;
const JSON: &str = "block.json";
/// The entries that this version knows, in the order in which they are written.
const SHAPES: [&str; 2] = ["ground.hzc", "raised.hzc"];
const LOOKS: [&str; 2] = ["ground.glb", "raised.glb"];
const FAR: [&str; 2] = ["ground-far.glb", "raised-far.glb"];

/// Why a file is no block, or cannot be used. The texts hold nothing of the file but the names of its entries.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FileError {
    #[error("a block has {} MB at most", MAX_FILE >> 20)]
    TooLong,
    #[error(
        "this is not a block of the toolkit, or it was damaged or packed again by another program"
    )]
    NotABlock,
    #[error(
        "this block was made by a newer version of the toolkit, and this one would not understand it"
    )]
    Newer,
    #[error("the block is damaged: {0} in block.json is not as it should be")]
    Field(&'static str),
    #[error("the block is damaged: {0} is there twice, or has a name that is not allowed")]
    Name(String),
    #[error("{0}: {1}")]
    Shape(&'static str, ShapeError),
    #[error("{0} is not a 3D model in one .glb file, or it was cut off")]
    Look(&'static str),
    #[error("{0} is too large: {most} MB at most", most = MAX_LOOK >> 20)]
    LookTooLong(&'static str),
    #[error("a block needs at least one shape or one look")]
    Nothing,
    #[error("there is no block {0} in the game's editor that it could stand for")]
    NoSuchBlock(BlockName),
    #[error("it says that it covers {}, but {name} covers {}", cells(*.says), cells(*.is))]
    OtherSize {
        name: BlockName,
        says: [u8; 3],
        is: [u8; 3],
    },
    #[error(
        "{0} has the same shape on the ground and raised, so there can be no other one for raised"
    )]
    OneShape(BlockName),
}

fn cells([x, y, z]: [u8; 3]) -> String {
    format!("{x} x {y} x {z} cells")
}

/// One of the game's blocks, as every command calls it: `sta/0x02`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockName {
    pub environment: Environment,
    pub id: u8,
}

impl fmt::Display for BlockName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let env = self.environment.short_name().to_ascii_lowercase();
        write!(f, "{env}/{:#04x}", self.id)
    }
}

impl BlockName {
    /// Only as it is written.
    pub fn parse(s: &str) -> Option<Self> {
        let (env, id) = s.split_once("/0x")?;
        let name = Self {
            environment: Environment::parse(env)?,
            id: u8::from_str_radix(id, 16).ok()?,
        };
        (name.to_string() == s).then_some(name)
    }
}

/// Made once, by chance. It says which files are versions of one block, and never whether a drive counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockId(pub [u8; 8]);

impl fmt::Display for BlockId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl BlockId {
    pub fn parse(s: &str) -> Option<Self> {
        let id = Self(u64::from_str_radix(s, 16).ok()?.to_be_bytes());
        (id.to_string() == s).then_some(id)
    }
}

/// A day, and no more: 2026-12-24.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day {
    year: u16,
    month: u8,
    day: u8,
}

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl Day {
    pub fn parse(s: &str) -> Option<Self> {
        let parts: Vec<&str> = s.split('-').collect();
        let [year, month, day] = parts[..] else {
            return None;
        };
        let day = Self {
            year: year.parse().ok()?,
            month: month.parse().ok()?,
            day: day.parse().ok()?,
        };
        let y = day.year;
        let is_leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
        let last = match day.month {
            2 => 28 + u8::from(is_leap),
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => 0,
        };
        let is_day = y >= 2000 && (1..=last).contains(&day.day) && day.to_string() == s;
        is_day.then_some(day)
    }
}

/// What others may do with it, as its author has said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Licence {
    Cc0,
    CcBy,
    CcBySa,
    CcByNc,
    /// Nobody may use it without asking.
    Ask,
    /// One that this version does not know. It counts as [`Licence::Ask`].
    Other(String),
}

impl Licence {
    /// Those there are to choose from.
    pub const ALL: [Self; 5] = [Self::Cc0, Self::CcBy, Self::CcBySa, Self::CcByNc, Self::Ask];

    pub fn name(&self) -> &str {
        match self {
            Self::Cc0 => "CC0-1.0",
            Self::CcBy => "CC-BY-4.0",
            Self::CcBySa => "CC-BY-SA-4.0",
            Self::CcByNc => "CC-BY-NC-4.0",
            Self::Ask => "ask",
            Self::Other(name) => name,
        }
    }

    /// One of [`Licence::ALL`].
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.name() == s)
    }
}

/// It was made by changing one of the game's blocks: then something of the game is in it, and it is not shared.
#[derive(Debug, Clone, PartialEq)]
pub struct MadeFrom {
    pub block: BlockName,
    pub shape: bool,
    pub look: bool,
    more: Map<String, Value>,
}

impl MadeFrom {
    pub fn new(block: BlockName, shape: bool, look: bool) -> Self {
        Self {
            block,
            shape,
            look,
            more: Map::new(),
        }
    }
}

/// Of which version of somebody's block it is a change.
#[derive(Debug, Clone, PartialEq)]
pub struct BasedOn {
    pub id: BlockId,
    pub revision: u32,
    more: Map<String, Value>,
}

/// A block with what its file says about it.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockFile {
    pub block: Arc<OwnBlock>,
    pub id: BlockId,
    /// From 1 on.
    pub revision: u32,
    pub name: String,
    pub author: Option<String>,
    /// `None`: nobody has said anything.
    pub licence: Option<Licence>,
    pub changed: Option<Day>,
    /// The footprint of the game's block in cells, so that a file can be checked without the game.
    pub size: [u8; 3],
    /// **What the file says of itself.** Whoever has the game compares ([`super::copied_from`]).
    pub made_from: Option<MadeFrom>,
    pub based_on: Option<BasedOn>,
    version: u32,
    /// What this version does not know. It is kept.
    more: Map<String, Value>,
    other: Vec<(String, Arc<[u8]>)>,
}

impl BlockFile {
    /// A new block, in its first version.
    pub fn new(block: OwnBlock, id: BlockId, name: &str, size: [u8; 3]) -> Self {
        Self {
            block: Arc::new(block),
            id,
            revision: 1,
            name: name.to_owned(),
            author: None,
            licence: None,
            changed: None,
            size,
            made_from: None,
            based_on: None,
            version: VERSION,
            more: Map::new(),
            other: Vec::new(),
        }
    }

    pub fn stands_for(&self) -> BlockName {
        BlockName {
            environment: self.block.environment,
            id: self.block.stands_for,
        }
    }

    /// A change of somebody else's block: another block, which says where it came from. Author and licence were theirs to say, and are empty.
    pub fn as_ones_own(&self, id: BlockId) -> Self {
        Self {
            id,
            revision: 1,
            author: None,
            licence: None,
            based_on: Some(BasedOn {
                id: self.id,
                revision: self.revision,
                more: Map::new(),
            }),
            ..self.clone()
        }
    }

    /// Names of entries that this version does not know. They are kept.
    pub fn unknown_entries(&self) -> impl Iterator<Item = &str> {
        self.other.iter().map(|(name, _)| name.as_str())
    }

    /// The names of the entries of its looks, with the looks.
    pub fn looks(&self) -> impl Iterator<Item = (&'static str, &Look)> {
        let parts = [&self.block.ground, &self.block.raised];
        let near = LOOKS.into_iter().zip(parts.map(|p| p.look.as_ref()));
        let far = FAR.into_iter().zip(parts.map(|p| p.far.as_ref()));
        near.chain(far)
            .filter_map(|(name, look)| Some((name, look?)))
    }

    // ---- reading ----

    /// Reads a file from anywhere. Everything is checked that can be checked without the game ([`BlockFile::fits`]).
    ///
    /// # Errors
    /// [`FileError`].
    pub fn read(bytes: &[u8]) -> Result<Self, FileError> {
        if bytes.len() > MAX_FILE {
            return Err(FileError::TooLong);
        }
        let all = entries(bytes, MAX_ENTRIES).ok_or(FileError::NotABlock)?;
        let Some(((JSON, at), rest)) = all.split_first().map(|(f, r)| ((f.0, f.1.clone()), r))
        else {
            return Err(FileError::NotABlock);
        };
        if at.len() > MAX_JSON {
            return Err(FileError::NotABlock);
        }
        let json: Value = serde_json::from_slice(&bytes[at]).map_err(|_| FileError::NotABlock)?;
        let Value::Object(mut json) = json else {
            return Err(FileError::NotABlock);
        };
        if json.remove("format") != Some(Value::from(FORMAT)) {
            return Err(FileError::NotABlock);
        }
        let mut number = |key: &'static str| {
            let v = json.remove(key).as_ref().and_then(Value::as_u64);
            let v = v.and_then(|v| u32::try_from(v).ok()).filter(|v| *v > 0);
            v.ok_or(FileError::Field(key))
        };
        // Before anything else: a newer file may be quite different.
        if number("needs")? > NEEDS {
            return Err(FileError::Newer);
        }
        let (version, revision) = (number("version")?, number("revision")?);

        let mut parts: [Part; 2] = Default::default();
        let mut other = Vec::new();
        // On Windows two names that differ in their case are one.
        let mut names: HashSet<String> = HashSet::from([JSON.to_owned()]);
        for (name, at) in rest {
            let bytes = &bytes[at.clone()];
            if !is_entry(name) || !names.insert(name.to_ascii_lowercase()) {
                return Err(FileError::Name(shown(name)));
            }
            let is_it = |known: &&str| known.eq_ignore_ascii_case(name);
            let known =
                |names: [&'static str; 2]| names.iter().position(is_it).map(|i| (i, names[i]));
            if let Some((i, name)) = known(SHAPES) {
                let shape = Shape::read(bytes).map_err(|e| FileError::Shape(name, e))?;
                parts[i].shape = Some(shape);
            } else if let Some((i, name)) = known(LOOKS) {
                parts[i].look = Some(look(name, bytes)?);
            } else if let Some((i, name)) = known(FAR) {
                parts[i].far = Some(look(name, bytes)?);
            } else {
                other.push(((*name).to_owned(), bytes.into()));
            }
        }
        let has_any = |p: &Part| p.shape.is_some() || p.look.is_some() || p.far.is_some();
        if !parts.iter().any(has_any) {
            return Err(FileError::Nothing);
        }

        let text = |json: &mut Map<String, Value>, key: &'static str| match json.remove(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if is_name(&s) => Ok(Some(s)),
            _ => Err(FileError::Field(key)),
        };
        let json = &mut json;
        let block = |json: &mut Map<String, Value>, key: &'static str| {
            let name = json.remove(key);
            let name = name.as_ref().and_then(Value::as_str);
            name.and_then(BlockName::parse).ok_or(FileError::Field(key))
        };
        let id = |json: &mut Map<String, Value>| {
            let id = json.remove("id");
            id.as_ref().and_then(Value::as_str).and_then(BlockId::parse)
        };
        let stands_for = block(json, "stands_for")?;
        let size = json.remove("size");
        let size = size.as_ref().and_then(Value::as_array).and_then(|a| {
            let one = |v: &Value| {
                u8::try_from(v.as_u64()?)
                    .ok()
                    .filter(|n| (1..=20).contains(n))
            };
            let all: Option<Vec<u8>> = a.iter().map(one).collect();
            <[u8; 3]>::try_from(all?).ok()
        });
        let object = |json: &mut Map<String, Value>, key: &'static str| match json.remove(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Object(o)) => Ok(Some(o)),
            _ => Err(FileError::Field(key)),
        };
        let made_from = object(json, "made_from")?.map(|mut o| {
            let mut is = |key| o.remove(key).as_ref().and_then(Value::as_bool);
            let (shape, look) = (is("shape"), is("look"));
            let wrong = || FileError::Field("made_from");
            Ok(MadeFrom {
                block: block(&mut o, "block").map_err(|_| wrong())?,
                shape: shape.ok_or_else(wrong)?,
                look: look.ok_or_else(wrong)?,
                more: o,
            })
        });
        let based_on = object(json, "based_on")?.map(|mut o| {
            let revision = o.remove("revision").as_ref().and_then(Value::as_u64);
            let revision = revision.and_then(|r| u32::try_from(r).ok());
            let is_right = id(&mut o).zip(revision.filter(|r| *r > 0));
            let (id, revision) = is_right.ok_or(FileError::Field("based_on"))?;
            let more = o;
            Ok(BasedOn { id, revision, more })
        });
        let licence = text(json, "licence")?;
        let changed =
            text(json, "changed")?.map(|d| Day::parse(&d).ok_or(FileError::Field("changed")));
        let [ground, raised] = parts;
        Ok(Self {
            id: id(json).ok_or(FileError::Field("id"))?,
            revision,
            name: text(json, "name")?.ok_or(FileError::Field("name"))?,
            author: text(json, "author")?,
            licence: licence.map(|l| Licence::parse(&l).unwrap_or(Licence::Other(l))),
            changed: changed.transpose()?,
            size: size.ok_or(FileError::Field("size"))?,
            made_from: made_from.transpose()?,
            based_on: based_on.transpose()?,
            block: Arc::new(OwnBlock {
                environment: stands_for.environment,
                stands_for: stands_for.id,
                ground,
                raised,
            }),
            version,
            more: std::mem::take(json),
            other,
        })
    }

    /// Whether it can stand for the game's block that it names.
    ///
    /// # Errors
    /// [`FileError::NoSuchBlock`], [`FileError::OtherSize`], [`FileError::OneShape`].
    pub fn fits(&self, catalog: &Catalog) -> Result<(), FileError> {
        let name = self.stands_for();
        let piece = catalog.env(name.environment).pieces.get(&name.id);
        let piece = piece.filter(|p| p.list == PieceList::TopFolder);
        let size = piece.and_then(|p| Some((p, catalog.shape(p)?.size)));
        let (piece, is) = size.ok_or(FileError::NoSuchBlock(name))?;
        if is != self.size {
            let says = self.size;
            return Err(FileError::OtherSize { name, says, is });
        }
        if piece.has_one_shape() && self.block.raised != Part::default() {
            return Err(FileError::OneShape(name));
        }
        Ok(())
    }

    // ---- writing ----

    /// The file. It is read again before it is given out, so whatever a reader would refuse is refused here.
    ///
    /// # Errors
    /// [`FileError`].
    pub fn write(&self) -> Result<Vec<u8>, FileError> {
        let json = self.json();
        let parts = [&self.block.ground, &self.block.raised];
        let mut all: Vec<(&str, &[u8])> = vec![(JSON, json.as_bytes())];
        for (name, part) in SHAPES.into_iter().zip(parts) {
            all.extend(part.shape.iter().map(|s| (name, s.bytes())));
        }
        all.extend(self.looks().map(|(name, look)| (name, look.bytes())));
        all.extend(self.other.iter().map(|(name, b)| (name.as_str(), &b[..])));
        let bytes = pack(&all).ok_or(FileError::TooLong)?;
        match Self::read(&bytes)? {
            again if again == *self => Ok(bytes),
            _ => Err(FileError::NotABlock),
        }
    }

    /// `block.json`: one field on each line, those that nobody knows at the end.
    fn json(&self) -> String {
        let made_from = self.made_from.as_ref().map(|m| {
            let mut o = m.more.clone();
            o.insert("block".into(), m.block.to_string().into());
            o.insert("shape".into(), m.shape.into());
            o.insert("look".into(), m.look.into());
            Value::Object(o)
        });
        let based_on = self.based_on.as_ref().map(|b| {
            let mut o = b.more.clone();
            o.insert("id".into(), b.id.to_string().into());
            o.insert("revision".into(), b.revision.into());
            Value::Object(o)
        });
        let known = [
            ("format", json!(FORMAT)),
            ("version", json!(self.version.max(VERSION))),
            ("needs", json!(NEEDS)),
            ("id", json!(self.id.to_string())),
            ("revision", json!(self.revision)),
            ("name", json!(self.name)),
            ("author", json!(self.author)),
            ("licence", json!(self.licence.as_ref().map(Licence::name))),
            ("changed", json!(self.changed.map(|d| d.to_string()))),
            ("stands_for", json!(self.stands_for().to_string())),
            ("size", json!(self.size)),
            ("made_from", json!(made_from)),
            ("based_on", json!(based_on)),
        ];
        let more = self.more.iter().map(|(k, v)| (k.as_str(), v.clone()));
        let lines = known.into_iter().chain(more);
        let lines: Vec<String> = lines.map(|(k, v)| format!("  {}: {v}", json!(k))).collect();
        format!("{{\n{}\n}}\n", lines.join(",\n"))
    }
}

/// Letters, figures, `.`, `_`, `-` and `/`: 1 to 64 of them. No name is ever used as a path.
fn is_entry(name: &str) -> bool {
    let is_right = |b: u8| b.is_ascii_alphanumeric() || b"._-/".contains(&b);
    (1..=64).contains(&name.len()) && name.bytes().all(is_right)
}

fn shown(name: &str) -> String {
    let name = name.chars().take(64);
    name.map(|c| {
        if crate::names::is_never_in_a_name(c) {
            '?'
        } else {
            c
        }
    })
    .collect()
}

/// `glTF`, version 2, and as long as it says.
fn look(name: &'static str, bytes: &[u8]) -> Result<Look, FileError> {
    if bytes.len() > MAX_LOOK {
        return Err(FileError::LookTooLong(name));
    }
    Look::read(bytes).ok_or(FileError::Look(name))
}

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;
