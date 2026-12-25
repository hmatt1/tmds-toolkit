//! `name.tmdsblock`: a block of one's own as a file (`docs/studio/own-blocks.md` 1).

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::recipe::{RECIPE, Recipe, RecipeError};
use super::{Look, OwnBlock, Part, Shape, ShapeError};
use crate::names::is_name;
use crate::pieces::{Catalog, Environment, PieceList};
use crate::plain_zip::{entries, pack};

/// The largest file.
pub const MAX_FILE: usize = 64 << 20;
/// The largest look, a `.glb`.
pub const MAX_LOOK: usize = 8 << 20;
const MAX_JSON: usize = 256 << 10;
/// Those of today are 7. The others are of later versions.
const MAX_ENTRIES: usize = 256;
/// So many blocks can have been changed one after the other.
const MAX_BEFORE: usize = 100;

const FORMAT: &str = "tmds-block";
/// The version of what is written here, and what a reader has to understand of it at least.
const VERSION: u32 = 1;
const NEEDS: u32 = 1;
const JSON: &str = "block.json";
/// The entries that this version knows, in the order in which they are written.
const SHAPES: [&str; 2] = ["ground.hzc", "raised.hzc"];
const LOOKS: [&str; 2] = ["ground.glb", "raised.glb"];
const FAR: [&str; 2] = ["ground-far.glb", "raised-far.glb"];
/// Looks in the DS's own form, on the ground and raised, near and far; and the field that says what each was made of.
const READY: [[&str; 2]; 2] = [
    ["ground.nsbmd", "ground-far.nsbmd"],
    ["raised.nsbmd", "raised-far.nsbmd"],
];
const DS: &str = "ds";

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

    /// Whether a change of something can have this licence, if that had `before`. Where nobody has said anything, or it says to ask, only *ask* keeps to it.
    pub fn may_follow(&self, before: Option<&Self>) -> bool {
        match before {
            Some(Self::Cc0) => true,
            Some(Self::CcBy) => *self != Self::Cc0,
            Some(Self::CcBySa) => *self == Self::CcBySa,
            Some(Self::CcByNc) => matches!(self, Self::CcByNc | Self::Ask),
            None | Some(Self::Ask | Self::Other(_)) => *self == Self::Ask,
        }
    }
}

/// Why a block may not be given to others. The texts go on from the block's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotAllowed {
    #[error("whoever made it wants to be asked first")]
    Asks,
    #[error("it is based on a block whose maker wants to be asked first, or has said nothing")]
    BaseAsks,
    #[error("its licence allows more than that of a block it is based on")]
    AllowsMore,
    #[error("it has no licence yet, and one that it is based on asks for the same as its own")]
    NoLicence,
}

/// Whether the makers of a block have said that others may have it (`docs/studio/own-blocks.md` 1.1). Whether something of the game is in it is another question. **A change of
/// somebody's block has no licence of its own at first:** what counts then is what the makers of all those before it have said, and one who has said nothing has not said yes.
///
/// # Errors
/// [`NotAllowed`].
pub fn makers_allow(licence: Option<&Licence>, based_on: &[Before]) -> Result<(), NotAllowed> {
    let asks = |l: &Licence| matches!(l, Licence::Ask | Licence::Other(_));
    if licence.is_some_and(asks) {
        return Err(NotAllowed::Asks);
    }
    let before = || based_on.iter().map(|b| b.licence.as_ref());
    if before().any(|l| l.is_none_or(asks)) {
        return Err(NotAllowed::BaseAsks);
    }
    // Some licences hold for whatever is made of the block, too.
    let is_free = |l: Option<&Licence>| matches!(l, Some(Licence::Cc0 | Licence::CcBy));
    let keeps_to = |l: Option<&Licence>| match licence {
        Some(own) => own.may_follow(l),
        None => is_free(l),
    };
    match (before().all(keeps_to), licence) {
        (true, _) => Ok(()),
        (false, Some(_)) => Err(NotAllowed::AllowsMore),
        (false, None) => Err(NotAllowed::NoLicence),
    }
}

/// Something of the game that a block can be made from: one of its blocks, `sta/0x02`, or one of its cars, `rally/3`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Thing {
    Block(BlockName),
    /// Its skins are counted from 1 to 16, as the game shows them.
    Car(Environment, u8),
}

impl fmt::Display for Thing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Block(name) => name.fmt(f),
            Self::Car(e, skin) => write!(f, "{}/{skin}", e.name().to_ascii_lowercase()),
        }
    }
}

impl Thing {
    /// Only as it is written: whatever else stands in a stranger's file is never shown.
    pub fn parse(s: &str) -> Option<Self> {
        let block = BlockName::parse(s).map(Self::Block);
        let car = || {
            let (car, skin) = s.split_once('/')?;
            let skin = skin.parse().ok().filter(|n| (1..=16).contains(n))?;
            let car = Self::Car(Environment::parse(car)?, skin);
            (car.to_string() == s).then_some(car)
        };
        block.or_else(car)
    }
}

/// What of the game was changed to make it: then something of the game is in it, and it is not shared. **What nobody here understands counts, and is kept:** a later version
/// may say more, and saying nothing about it would be wrong.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MadeFrom {
    list: Vec<Value>,
    /// It is no list at all, but whatever stands in `list` alone.
    is_odd: bool,
}

impl MadeFrom {
    fn read(v: Option<Value>) -> Self {
        let (list, is_odd) = match v {
            None | Some(Value::Null) => (Vec::new(), false),
            Some(Value::Array(list)) => (list, false),
            Some(odd) => (vec![odd], true),
        };
        Self { list, is_odd }
    }

    fn json(&self) -> Value {
        match &self.list[..] {
            [] => Value::Null,
            [odd] if self.is_odd => odd.clone(),
            list => Value::Array(list.to_vec()),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// `None` for what this version does not understand.
    pub fn things(&self) -> impl Iterator<Item = Option<Thing>> {
        self.list.iter().map(thing_of)
    }

    /// Notes it. What is there stays: nobody can take back that something was made from the game.
    pub fn add(&mut self, thing: Thing, shape: bool, look: bool) {
        self.is_odd = false;
        let is_it = |v: &&mut Value| thing_of(v) == Some(thing);
        if let Some(Value::Object(o)) = self.list.iter_mut().find(is_it) {
            for (key, is_so) in [("shape", shape), ("look", look)] {
                if is_so {
                    o.insert(key.into(), true.into());
                }
            }
            return;
        }
        let key = match thing {
            Thing::Block(_) => "block",
            Thing::Car(..) => "car",
        };
        let one = json!({ key: thing.to_string(), "shape": shape, "look": look });
        self.list.push(one);
    }
}

impl MadeFrom {
    /// Something of the game that nobody can name.
    pub fn add_unknown(&mut self) {
        if !self.things().any(|t| t.is_none()) {
            self.is_odd = false;
            self.list.push(json!({ "look": true }));
        }
    }
}

fn thing_of(v: &Value) -> Option<Thing> {
    let at = |key| v.get(key).and_then(Value::as_str).and_then(Thing::parse);
    at("block").or_else(|| at("car"))
}

/// A version of somebody's block that this one is a change of, with what they had said about it: whoever has the file can see whom to ask, also when theirs is gone.
#[derive(Debug, Clone, PartialEq)]
pub struct Before {
    pub id: BlockId,
    pub revision: u32,
    pub name: Option<String>,
    pub author: Option<String>,
    pub licence: Option<Licence>,
    more: Map<String, Value>,
}

impl Before {
    pub(crate) fn json(&self) -> Value {
        let mut o = self.more.clone();
        o.insert("id".into(), self.id.to_string().into());
        o.insert("revision".into(), self.revision.into());
        o.insert("name".into(), json!(self.name));
        o.insert("author".into(), json!(self.author));
        let licence = self.licence.as_ref().map(Licence::name);
        o.insert("licence".into(), json!(licence));
        Value::Object(o)
    }

    /// What this version doesn't know.
    pub(crate) fn forget_unknown(&mut self) {
        self.more.clear();
    }
}

/// What a file says about a block in words. A track that carries one says it in the same ones ([`crate::build::Carried`]).
pub(crate) mod about {
    use super::{Before, BlockId, FileError, Licence, MAX_BEFORE, Value, is_name};

    /// `None` where nothing is said.
    pub fn text(v: Option<&Value>, key: &'static str) -> Result<Option<String>, FileError> {
        match v {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if is_name(s) => Ok(Some(s.clone())),
            _ => Err(FileError::Field(key)),
        }
    }

    pub fn id(v: Option<&Value>) -> Option<BlockId> {
        v.and_then(Value::as_str).and_then(BlockId::parse)
    }

    pub fn licence(l: String) -> Licence {
        Licence::parse(&l).unwrap_or(Licence::Other(l))
    }

    pub fn based_on(v: Option<Value>) -> Result<Vec<Before>, FileError> {
        let wrong = || FileError::Field("based_on");
        let all = match v {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(all)) if all.len() <= MAX_BEFORE => all,
            _ => return Err(wrong()),
        };
        let before = |v: Value| -> Result<Before, FileError> {
            let Value::Object(mut o) = v else {
                return Err(wrong());
            };
            let revision = o.remove("revision").as_ref().and_then(Value::as_u64);
            let revision = revision.and_then(|r| u32::try_from(r).ok());
            let id = id(o.remove("id").as_ref());
            let is_right = id.zip(revision.filter(|r| *r > 0));
            let (id, revision) = is_right.ok_or_else(wrong)?;
            let mut said = |key| text(o.remove(key).as_ref(), key).map_err(|_| wrong());
            let (name, author, licence) = (said("name")?, said("author")?, said("licence")?);
            Ok(Before {
                id,
                revision,
                name,
                author,
                licence: licence.map(self::licence),
                more: o,
            })
        };
        all.into_iter().map(before).collect()
    }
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
    pub made_from: MadeFrom,
    /// The block it is a change of, then the one that was a change of, and so on.
    pub based_on: Vec<Before>,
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
            made_from: MadeFrom::default(),
            based_on: Vec::new(),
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
        let before = Before {
            id: self.id,
            revision: self.revision,
            name: Some(self.name.clone()),
            author: self.author.clone(),
            licence: self.licence.clone(),
            more: Map::new(),
        };
        let earlier = self.based_on.iter().cloned();
        Self {
            id,
            revision: 1,
            author: None,
            licence: None,
            based_on: std::iter::once(before).chain(earlier).collect(),
            ..self.clone()
        }
    }

    /// What somebody has done to a block of the game to make this one, if the file says so.
    pub fn recipe(&self) -> Option<Result<Recipe, RecipeError>> {
        let entry = self.other.iter().find(|(name, _)| name == RECIPE)?;
        Some(Recipe::read(&entry.1))
    }

    /// Puts it into the file, in place of the one that is there.
    pub fn set_recipe(&mut self, recipe: &Recipe) {
        self.other
            .retain(|(name, _)| !name.eq_ignore_ascii_case(RECIPE));
        self.other.push((RECIPE.into(), recipe.write().into()));
    }

    /// A look that is in the file in the DS's own form, and which writer made it. **`None` as well if it was made of another look than the one that counts there:** somebody with an
    /// older version has changed that. Nobody has looked into it here, and what it says of itself can be wrong.
    pub fn ready_look(&self, is_raised: bool, is_far: bool) -> Option<(u32, &Arc<[u8]>)> {
        let name = READY[usize::from(is_raised)][usize::from(is_far)];
        let look = self.block.look_at(is_raised, is_far)?;
        let is = self.more.get(DS)?.get(ds_key(name))?;
        let writer = u32::try_from(is.get("writer")?.as_u64()?).ok()?;
        let is_of_it = is.get("from")?.as_str()? == hex(&look.sum());
        let mut all = self.other.iter();
        let entry = all.find(|(n, _)| n.eq_ignore_ascii_case(name))?;
        (is_of_it && writer > 0).then_some((writer, &entry.1))
    }

    /// Puts one into the file that was made of the look that counts there, in place of the one that is there. Without such a look nothing happens.
    pub fn set_ready_look(&mut self, is_raised: bool, is_far: bool, writer: u32, bytes: Arc<[u8]>) {
        let name = READY[usize::from(is_raised)][usize::from(is_far)];
        let Some(from) = self.block.look_at(is_raised, is_far).map(Look::sum) else {
            return;
        };
        self.remove_ready_look(name);
        self.other.push((name.into(), bytes));
        let all = self.more.entry(DS).or_insert_with(|| json!({}));
        if !all.is_object() {
            *all = json!({});
        }
        all[ds_key(name)] = json!({ "from": hex(&from), "writer": writer });
    }

    /// Takes those out that were made of another look, after a look has changed.
    pub fn remove_old_ready_looks(&mut self) {
        for (is_raised, names) in [false, true].into_iter().zip(READY) {
            for (is_far, name) in [false, true].into_iter().zip(names) {
                if self.ready_look(is_raised, is_far).is_none() {
                    self.remove_ready_look(name);
                }
            }
        }
    }

    fn remove_ready_look(&mut self, name: &str) {
        self.other.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        if let Some(Value::Object(all)) = self.more.get_mut(DS) {
            all.remove(ds_key(name));
            if all.is_empty() {
                self.more.remove(DS);
            }
        }
    }

    /// Whether the ready look of this name is one that this version understands.
    fn knows_ready_look(&self, name: &str) -> bool {
        let at = |i: usize, k: usize| self.ready_look(i == 1, k == 1).is_some();
        (0..2).any(|i| (0..2).any(|k| READY[i][k] == name && at(i, k)))
    }

    /// Whether all that is said about ready looks is understood.
    fn knows_ds(&self, v: &Value) -> bool {
        let is_known = |(key, v): (&String, &Value)| {
            let fields = v.as_object().map_or(0, Map::len);
            fields == 2 && self.knows_ready_look(&format!("{key}.nsbmd"))
        };
        v.as_object().is_some_and(|all| all.iter().all(is_known))
    }

    /// Names of entries that this version does not know, or that belong to a look which is no longer there. They are kept.
    pub fn unknown_entries(&self) -> impl Iterator<Item = &str> {
        let is_known = |(name, bytes): &&(String, Arc<[u8]>)| {
            self.knows_ready_look(name)
                || name == RECIPE && Recipe::read(bytes).is_ok_and(|r| r.is_understood())
        };
        let unknown = self.other.iter().filter(move |e| !is_known(e));
        unknown.map(|(name, _)| name.as_str())
    }

    /// Whether anything is in it that this version does not know: nobody can say here what that is.
    pub fn has_unknown(&self) -> bool {
        let mut more = self.more.iter();
        self.unknown_entries().next().is_some() || more.any(|(k, v)| k != DS || !self.knows_ds(v))
    }

    /// The names of the entries of its looks, with the looks.
    pub fn looks(&self) -> impl Iterator<Item = (&'static str, &Look)> {
        let parts = [&self.block.ground, &self.block.raised];
        let near = LOOKS.into_iter().zip(parts.map(|p| p.look.as_ref()));
        let far = FAR.into_iter().zip(parts.map(|p| p.far.as_ref()));
        near.chain(far)
            .filter_map(|(name, look)| Some((name, look?)))
    }

    /// Those of them that did not come out of its recipe: somebody has made them elsewhere. In the others there is nothing but the game's.
    pub fn looks_from_elsewhere(&self) -> impl Iterator<Item = (&'static str, &Look)> {
        let recipe = self.recipe().and_then(Result::ok);
        let made = recipe.filter(Recipe::is_understood).map(|r| r.made);
        let made = made.unwrap_or_default();
        let is_made = move |name: &str, look: &Look| made.get(name) == Some(&hex(&look.sum()));
        self.looks()
            .filter(move |(name, look)| !is_made(name, look))
    }

    /// The same block without the looks that came out of its recipe: they can be made again, and take many times the room of all the rest. `None`: it has none, or one from elsewhere.
    pub fn without_made_looks(&self) -> Option<Self> {
        self.looks().next()?;
        if self.looks_from_elsewhere().next().is_some() {
            return None;
        }
        let mut recipe = self.recipe()?.ok()?;
        let mut out = self.clone();
        let mut block = OwnBlock::clone(&self.block);
        for part in [&mut block.ground, &mut block.raised] {
            (part.look, part.far) = (None, None);
        }
        for name in LOOKS.into_iter().chain(FAR) {
            recipe.made.remove(name);
        }
        out.block = Arc::new(block);
        out.set_recipe(&recipe);
        out.remove_old_ready_looks();
        Some(out)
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
        let all = entries(bytes, MAX_ENTRIES).map_err(|_| FileError::NotABlock)?;
        let Some(((JSON, at), rest)) = all.split_first().map(|(f, r)| ((f.0, f.1.clone()), r))
        else {
            return Err(FileError::NotABlock);
        };
        if at.len() > MAX_JSON {
            return Err(FileError::NotABlock);
        }
        let text = std::str::from_utf8(&bytes[at]).map_err(|_| FileError::NotABlock)?;
        let json: Value = serde_json::from_str(text).map_err(|_| FileError::NotABlock)?;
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
        is_clear(text).map_err(FileError::Field)?;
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
        // Nothing can be a file and a folder.
        let is_folder = |n: &String| {
            let mut all = names.iter();
            all.any(|m| {
                m.strip_prefix(n.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            })
        };
        if let Some(name) = names.iter().find(|n| is_folder(n)) {
            return Err(FileError::Name(name.clone()));
        }
        let has_any = |p: &Part| p.shape.is_some() || p.look.is_some() || p.far.is_some();
        if !parts.iter().any(has_any) {
            return Err(FileError::Nothing);
        }

        let text = |json: &mut Map<String, Value>, key: &'static str| {
            about::text(json.remove(key).as_ref(), key)
        };
        let json = &mut json;
        let block = |json: &mut Map<String, Value>, key: &'static str| {
            let name = json.remove(key);
            let name = name.as_ref().and_then(Value::as_str);
            name.and_then(BlockName::parse).ok_or(FileError::Field(key))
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
        let made_from = MadeFrom::read(json.remove("made_from"));
        let based_on = about::based_on(json.remove("based_on"))?;
        let licence = text(json, "licence")?;
        let changed =
            text(json, "changed")?.map(|d| Day::parse(&d).ok_or(FileError::Field("changed")));
        let [ground, raised] = parts;
        Ok(Self {
            id: about::id(json.remove("id").as_ref()).ok_or(FileError::Field("id"))?,
            revision,
            name: text(json, "name")?.ok_or(FileError::Field("name"))?,
            author: text(json, "author")?,
            licence: licence.map(about::licence),
            changed: changed.transpose()?,
            size: size.ok_or(FileError::Field("size"))?,
            made_from,
            based_on,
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
        let based_on: Vec<Value> = self.based_on.iter().map(Before::json).collect();
        let based_on = Some(based_on).filter(|b| !b.is_empty());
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
            ("made_from", self.made_from.json()),
            ("based_on", json!(based_on)),
        ];
        let more = self.more.iter().map(|(k, v)| (k.as_str(), v.clone()));
        let lines = known.into_iter().chain(more);
        let lines: Vec<String> = lines.map(|(k, v)| format!("  {}: {v}", json!(k))).collect();
        format!("{{\n{}\n}}\n", lines.join(",\n"))
    }
}

/// What `ds` calls the entry `ground.nsbmd`.
fn ds_key(name: &str) -> &str {
    name.trim_end_matches(".nsbmd")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Letters, figures, `.`, `_`, `-` and `/`: 1 to 64 of them. No part between two `/` is empty, `.` or `..`. No name is ever used as a path here, but whoever unpacks the file
/// with another program does that.
fn is_entry(name: &str) -> bool {
    let is_right = |b: u8| b.is_ascii_alphanumeric() || b"._-/".contains(&b);
    (1..=64).contains(&name.len())
        && name.bytes().all(is_right)
        && name.split('/').all(|p| !matches!(p, "" | "." | ".."))
}

/// Whether a list means the same to everybody and comes back as it was: no field is there twice, and no whole number is so large that it would be changed. `text` is JSON
/// already.
pub(crate) fn is_clear(text: &str) -> Result<(), &'static str> {
    let b = text.as_bytes();
    // For each open object the names in it; none for a list.
    let mut open: Vec<Option<HashSet<String>>> = Vec::new();
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        match c {
            b'{' => open.push(Some(HashSet::new())),
            b'[' => open.push(None),
            b'}' | b']' => {
                open.pop();
            }
            b'"' => {
                let from = i;
                i += 1;
                while b.get(i).is_some_and(|c| *c != b'"') {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                let end = i + 1;
                let is_name = text
                    .get(end..)
                    .is_some_and(|t| t.trim_start().starts_with(':'));
                if let (true, Some(Some(names))) = (is_name, open.last_mut()) {
                    // A name can be written in several ways.
                    let name = text.get(from..end).map(serde_json::from_str::<String>);
                    if !names.insert(name.and_then(Result::ok).unwrap_or_default()) {
                        return Err("a field that is there twice");
                    }
                }
            }
            b'-' | b'0'..=b'9' => {
                let len = b[i..]
                    .iter()
                    .take_while(|c| matches!(c, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'))
                    .count();
                let number = &text[i..i + len];
                let is_whole = !number.contains(['.', 'e', 'E']);
                if is_whole && number.parse::<i64>().is_err() && number.parse::<u64>().is_err() {
                    return Err("a number that is too large, and has to be a text,");
                }
                i += len - 1;
            }
            _ => {}
        }
        i += 1;
    }
    Ok(())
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
