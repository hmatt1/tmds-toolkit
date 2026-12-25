//! Which block has which number in a copy with added blocks, **so that a number never comes to mean another block** (`docs/studio/own-blocks.md` 7.9).
//!
//! A save knows nothing of a block but its number. If the next copy gave that to another one, every track with it would be another track, and nobody would notice. So:
//!
//! - Each copy has a list in it ([`LIST`]), an ordinary file of its archive.
//! - A copy that is made like an old one takes the old list over. **A number that was given once is never given to another block,** also when its block is gone.
//! - Without an old copy a block asks for a number by its own id and not by its turn. So the same block mostly has the same one everywhere, and if somebody forgets the old copy a number is
//!   rather missing than another block's. **That is a help and no promise:** two copies that were not made like each other can differ.

use serde_json::{Map, Value, json};

use super::beside::beside_as;
use super::{Beside, Change, CopyError, ForTheGame, GameCopy};
use crate::blocks::{BlockFile, BlockId, BlockName, OwnBlock, Shape, is_clear};
use crate::graphics2d::{CellBank, block_icon_image};
use crate::names::is_never_in_a_name;
use crate::pieces::{Catalog, Environment, PiecesError, collision_file, model_file};
use crate::rom::{Rom, RomError, sha1};
use crate::vfs::{Vfs, VfsError};

/// Where the list is. In a folder of the game, since the index has no other; no script asks for it.
pub const LIST: &str = "Scripts/config/tmds-blocks.json";
const FORMAT: &str = "tmds-numbers";
/// Only goes up for what has to be understood to give numbers rightly.
const NEEDS: u32 = 1;
const MAX_LIST: usize = 256 << 10;

/// Why no numbers can be given.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NumbersError {
    #[error(transparent)]
    Copy(#[from] CopyError),
    #[error("the old copy cannot be read: {0}")]
    Rom(#[from] RomError),
    #[error("the old copy cannot be read: {0}")]
    Vfs(#[from] VfsError),
    #[error("the old copy cannot be read: {0}")]
    Pieces(#[from] PiecesError),
    #[error("this is the game itself and no copy with blocks of your own")]
    TheGame,
    /// Somebody added blocks otherwise, or a tool has dropped the list.
    #[error(
        "the old copy has added blocks ({0}), but no list that says which ones. Nobody can know what these numbers mean, so nothing is made like it"
    )]
    NoList(String),
    #[error("the list of numbers in the old copy is damaged: {0}")]
    Damaged(&'static str),
    #[error(
        "the old copy was made by a newer version of this program, which knows more about numbers"
    )]
    Newer,
    /// Something else is there than the list says.
    #[error(
        "the old copy does not agree with its own list: {0} is not the block that stands there. Nothing is made like it"
    )]
    NotAsListed(BlockName),
    #[error("the block with the id {0} is there twice")]
    Twice(BlockId),
    /// One id for two different blocks: a file that was tampered with, or a mistake.
    #[error(
        "the block {id} stood beside {was} in the old copy, and now it stands for {is}. That cannot be the same block"
    )]
    AnotherBlock {
        id: BlockId,
        was: BlockName,
        is: BlockName,
    },
    #[error("there is no number left in {0} that was never given to a block")]
    NoneLeft(&'static str),
}

/// A block that has, or had, a number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Numbered {
    /// The environment and the number.
    pub number: BlockName,
    /// What it is known by, whatever it is called.
    pub id: BlockId,
    pub revision: u32,
    pub name: String,
    pub author: Option<String>,
    /// The block of the game that it was made after, in the same environment.
    pub stands_for: u8,
    /// The checksums of its shapes, on the ground and raised. `None`: the game's.
    pub shapes: [Option<[u8; 20]>; 2],
    /// It is in the copy. If not, its number is still nobody else's.
    pub is_there: bool,
    /// What a newer version has written besides.
    more: Map<String, Value>,
}

/// The list of a copy.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Numbers {
    list: Vec<Numbered>,
    more: Map<String, Value>,
}

/// A block whose number stayed, but not its shape: a track with it is another track now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    pub number: BlockName,
    /// The versions, before and now.
    pub revisions: [u32; 2],
}

/// Numbers for the blocks of a new copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Given {
    /// In the order of the blocks.
    pub numbers: Vec<BlockName>,
    /// The list for the new copy.
    pub next: Numbers,
    /// These are in the old copy and not among the new ones.
    pub missing: Vec<Numbered>,
    pub changed: Vec<Changed>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<[u8; 20]> {
    let is_it = s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let mut out = [0; 20];
    for (i, o) in out.iter_mut().enumerate().filter(|_| is_it) {
        *o = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    is_it.then_some(out)
}

fn sums(block: &OwnBlock) -> [Option<[u8; 20]>; 2] {
    [&block.ground, &block.raised].map(|p| p.shape.as_ref().map(Shape::sum))
}

impl Numbered {
    fn of(file: &BlockFile, number: BlockName) -> Self {
        Self {
            number,
            id: file.id,
            revision: file.revision,
            name: file.name.clone(),
            author: file.author.clone(),
            stands_for: file.block.stands_for,
            shapes: sums(&file.block),
            is_there: true,
            more: Map::new(),
        }
    }

    /// The block beside which it stands.
    pub fn beside(&self) -> BlockName {
        BlockName {
            environment: self.number.environment,
            id: self.stands_for,
        }
    }

    fn read(v: &Value) -> Option<Self> {
        let mut o = v.as_object()?.clone();
        let mut text = |key: &str| match o.remove(key) {
            None | Some(Value::Null) => Some(None),
            Some(Value::String(s))
                if s.chars().count() <= 64 && !s.chars().any(is_never_in_a_name) =>
            {
                Some(Some(s))
            }
            Some(_) => None,
        };
        let number = BlockName::parse(&text("number")??)?;
        let stands_for = BlockName::parse(&text("beside")??)?;
        let id = BlockId::parse(&text("id")??)?;
        let (name, author) = (text("name")??, text("author")?);
        let mut sum = |key: &str| match text(key)? {
            None => Some(None),
            Some(s) => Some(Some(unhex(&s)?)),
        };
        let shapes = [sum("ground")?, sum("raised")?];
        let revision = u32::try_from(o.remove("revision")?.as_u64()?).ok()?;
        let is_there = o.remove("is_there")?.as_bool()?;
        let is_one = stands_for.environment == number.environment && stands_for.id != number.id;
        is_one.then_some(Self {
            number,
            id,
            revision,
            name,
            author,
            stands_for: stands_for.id,
            shapes,
            is_there,
            more: o,
        })
    }

    fn json(&self) -> Value {
        let sum = |s: &Option<[u8; 20]>| s.as_ref().map(|s| hex(s));
        let mut o = self.more.clone();
        for (key, v) in [
            ("number", json!(self.number.to_string())),
            ("beside", json!(self.beside().to_string())),
            ("id", json!(self.id.to_string())),
            ("revision", json!(self.revision)),
            ("name", json!(self.name)),
            ("author", json!(self.author)),
            ("ground", json!(sum(&self.shapes[0]))),
            ("raised", json!(sum(&self.shapes[1]))),
            ("is_there", json!(self.is_there)),
        ] {
            o.insert(key.into(), v);
        }
        Value::Object(o)
    }
}

impl Numbers {
    /// Every block that has a number, or had one.
    pub fn list(&self) -> &[Numbered] {
        &self.list
    }

    /// The number of a block in this copy, **if it is this very one, shapes included.** Whoever brings a track of the toolkit into a save for a copy has to ask this for that copy.
    pub fn number_of(&self, file: &BlockFile) -> Option<BlockName> {
        let is_it = |n: &&Numbered| {
            n.is_there
                && n.id == file.id
                && n.shapes == sums(&file.block)
                && n.beside() == file.stands_for()
        };
        self.list.iter().find(is_it).map(|n| n.number)
    }

    fn parse(bytes: &[u8]) -> Result<Self, NumbersError> {
        let damaged = NumbersError::Damaged;
        if bytes.len() > MAX_LIST {
            return Err(damaged("it is too long"));
        }
        let text = std::str::from_utf8(bytes).map_err(|_| damaged("it is no text"))?;
        let v: Value = serde_json::from_str(text).map_err(|_| damaged("it is no JSON"))?;
        is_clear(text).map_err(damaged)?;
        let Value::Object(mut o) = v else {
            return Err(damaged("it is no JSON object"));
        };
        if o.remove("format") != Some(json!(FORMAT)) {
            return Err(damaged("it is something else"));
        }
        match o.remove("needs").and_then(|n| n.as_u64()) {
            Some(n) if n <= u64::from(NEEDS) => {}
            Some(_) => return Err(NumbersError::Newer),
            None => return Err(damaged("needs")),
        }
        let Some(Value::Array(all)) = o.remove("blocks") else {
            return Err(damaged("blocks"));
        };
        let list: Option<Vec<Numbered>> = all.iter().map(Numbered::read).collect();
        let list = list.ok_or(damaged("a block in it"))?;
        for (i, n) in list.iter().enumerate() {
            if list[..i]
                .iter()
                .any(|o| o.number == n.number || o.id == n.id)
            {
                return Err(damaged("a number or a block is there twice"));
            }
        }
        Ok(Self { list, more: o })
    }

    /// The list as a file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut o = self.more.clone();
        o.insert("format".into(), json!(FORMAT));
        o.insert("needs".into(), json!(NEEDS));
        let all: Vec<Value> = self.list.iter().map(Numbered::json).collect();
        o.insert("blocks".into(), all.into());
        format!("{:#}\n", Value::Object(o)).into_bytes()
    }

    /// The numbers of an old copy, compared with what is in it. A copy in which blocks were only replaced has none.
    ///
    /// # Errors
    /// [`NumbersError`]. **Rather nothing than a guess:** a list that is missing, damaged, or says something else than the copy is no list.
    pub fn of_copy(copy: &[u8], game: &Rom<'_>) -> Result<Self, NumbersError> {
        // Only what has the game's header, with something else in it.
        match Rom::open(copy) {
            Ok(_) => return Err(NumbersError::TheGame),
            Err(RomError::ChangedCopy { .. }) => {}
            Err(e) => return Err(e.into()),
        }
        let rom = Rom::parse_unverified(copy)?;
        let there = Vfs::from_rom(&rom)?;
        let old = Vfs::from_rom(game)?;
        Self::read(
            &there,
            &Catalog::from_rom(&rom, &there)?,
            &old,
            &Catalog::from_rom(game, &old)?,
        )
    }

    /// The same of files that were read already: those of the copy, and the game's.
    ///
    /// # Errors
    /// As [`Numbers::of_copy`].
    pub fn read(
        there: &Vfs<'_>,
        copied: &Catalog,
        game: &Vfs<'_>,
        catalog: &Catalog,
    ) -> Result<Self, NumbersError> {
        let mut added = Vec::new();
        for environment in Environment::ALL {
            let (of, was) = (copied.env(environment), catalog.env(environment));
            let new = of.pieces.keys().filter(|id| !was.pieces.contains_key(id));
            added.extend(new.map(|id| BlockName {
                environment,
                id: *id,
            }));
        }
        let names = |all: &[BlockName]| {
            let all: Vec<String> = all.iter().map(BlockName::to_string).collect();
            all.join(", ")
        };
        if there.find(LIST).is_none() {
            return if added.is_empty() {
                Ok(Self::default())
            } else {
                Err(NumbersError::NoList(names(&added)))
            };
        }
        let numbers = Self::parse(&there.read_path(LIST)?)?;
        for n in &numbers.list {
            let not = NumbersError::NotAsListed(n.number);
            let (of, was) = (
                copied.env(n.number.environment),
                catalog.env(n.number.environment),
            );
            let old = was.pieces.get(&n.stands_for);
            let old = old
                .filter(|_| !was.pieces.contains_key(&n.number.id))
                .ok_or(not.clone())?;
            let Some(new) = of.pieces.get(&n.number.id).filter(|_| n.is_there) else {
                if n.is_there || of.pieces.contains_key(&n.number.id) {
                    return Err(not);
                }
                continue;
            };
            // Its shapes, or the game's where it has none.
            let e = n.number.environment;
            let models =
                |p: &crate::pieces::Piece| [p.ground_model(e), p.raised_models(e).first().cloned()];
            let has_one = old.has_one_shape();
            for (i, (mine, theirs)) in models(new).into_iter().zip(models(old)).enumerate() {
                let sum = |v: &Vfs<'_>, m: &Option<String>| -> Option<[u8; 20]> {
                    Some(sha1(&v.read_path(&collision_file(m.as_ref()?)).ok()?))
                };
                let own = n.shapes[if has_one { 0 } else { i }];
                let is = sum(there, &mine);
                if new.shape_id != old.shape_id || is != own.or_else(|| sum(game, &theirs)) {
                    return Err(not);
                }
            }
        }
        if let Some(other) = added
            .iter()
            .find(|a| !numbers.list.iter().any(|n| n.number == **a))
        {
            return Err(NumbersError::NotAsListed(*other));
        }
        Ok(numbers)
    }

    /// Numbers for these blocks. Who had one keeps it. `free`: the numbers that a block can have at all in an environment.
    ///
    /// # Errors
    /// [`NumbersError::Twice`], [`NumbersError::AnotherBlock`], [`NumbersError::NoneLeft`].
    pub fn give(
        &self,
        files: &[BlockFile],
        free: &dyn Fn(Environment) -> Vec<u8>,
    ) -> Result<Given, NumbersError> {
        let mut next = self.clone();
        next.list.iter_mut().for_each(|n| n.is_there = false);
        let mut changed = Vec::new();
        let mut numbers: Vec<Option<BlockName>> = Vec::new();
        for (i, file) in files.iter().enumerate() {
            if files[..i].iter().any(|f| f.id == file.id) {
                return Err(NumbersError::Twice(file.id));
            }
            let known = next.list.iter_mut().find(|n| n.id == file.id);
            numbers.push(known.as_ref().map(|n| n.number));
            let Some(known) = known else { continue };
            if known.beside() != file.stands_for() {
                return Err(NumbersError::AnotherBlock {
                    id: file.id,
                    was: known.beside(),
                    is: file.stands_for(),
                });
            }
            let mut now = Numbered::of(file, known.number);
            if now.shapes != known.shapes {
                changed.push(Changed {
                    number: known.number,
                    revisions: [known.revision, now.revision],
                });
            }
            now.more = std::mem::take(&mut known.more);
            *known = now;
        }
        // The new ones last: nobody takes the number that an old one has.
        for (file, number) in files.iter().zip(&mut numbers) {
            if number.is_some() {
                continue;
            }
            let environment = file.block.environment;
            let all = free(environment);
            let is_taken = |id: u8| {
                next.list
                    .iter()
                    .any(|n| n.number == BlockName { environment, id })
            };
            let from = u64::from_be_bytes(file.id.0)
                .checked_rem(all.len() as u64)
                .unwrap_or(0) as usize;
            let id = all[from..]
                .iter()
                .chain(&all[..from])
                .find(|id| !is_taken(**id));
            let id = *id.ok_or(NumbersError::NoneLeft(environment.name()))?;
            let given = BlockName { environment, id };
            next.list.push(Numbered::of(file, given));
            *number = Some(given);
        }
        let is_gone = |n: &&Numbered| n.is_there && !files.iter().any(|f| f.id == n.id);
        let missing = self.list.iter().filter(is_gone).cloned().collect();
        Ok(Given {
            numbers: numbers.into_iter().flatten().collect(),
            next,
            missing,
            changed,
        })
    }
}

/// The numbers of an environment that a block can be given: those that no catalogue and no program code knows, and whose icon has room for a picture.
fn free_numbers(vfs: &Vfs<'_>, catalog: &Catalog, environment: Environment) -> Vec<u8> {
    let of = catalog.env(environment);
    let path = format!(
        "Graphics/2DSprites/Common/{}.ncer",
        block_icon_image(environment)
    );
    let cells = vfs
        .read_path(&path)
        .ok()
        .and_then(|b| CellBank::parse(&b).ok());
    let has_room = |id: &u8| {
        let cell = cells.as_ref().and_then(|c| c.cells().get(usize::from(*id)));
        cell.is_some_and(|c| c.objs().len() == 1 && c.tile_range().1 == 32 * 32)
    };
    let is_free = |id: &u8| !of.pieces.contains_key(id) && of.roles_of(*id).is_empty();
    (1..u8::MAX).filter(is_free).filter(has_room).collect()
}

/// A copy of the game with these blocks beside the game's, numbered like an old copy (or none), and its list in it. The copy is read again, and its list has to be found in it.
///
/// # Errors
/// [`NumbersError`].
pub fn add_to_game(
    rom: &Rom<'_>,
    catalog: &Catalog,
    files: &[BlockFile],
    old: &Numbers,
) -> Result<(GameCopy, Given), NumbersError> {
    let vfs = Vfs::from_rom(rom)?;
    let given = old.give(files, &|e| free_numbers(&vfs, catalog, e))?;
    // Whoever adds one sees the block that it was made after, for now.
    let blocks = files.iter().map(|f| f.block.clone());
    let blocks: Vec<ForTheGame> = blocks.map(ForTheGame::without_looks).collect();
    let ids: Vec<u8> = given.numbers.iter().map(|n| n.id).collect();
    let Beside {
        changes,
        mut added,
        names,
    } = beside_as(rom, &vfs, catalog, &blocks, &ids)?;
    if names != given.numbers {
        return Err(CopyError::Wrong("a block has another number").into());
    }
    added.push(Change {
        path: LIST.into(),
        bytes: given.next.to_bytes(),
    });
    let copy = GameCopy::with_new(rom, &changes, &added)?;
    if Numbers::of_copy(copy.bytes(), rom)? != given.next {
        return Err(CopyError::Wrong("the list of numbers").into());
    }
    Ok((copy, given))
}

/// The game's own blocks that have other files in a copy, shape or look. Their numbers are the game's, and yet a track with them is another one elsewhere.
///
/// # Errors
/// [`NumbersError`]: it cannot be read.
pub fn replaced_in(
    copy: &[u8],
    game: &Rom<'_>,
    catalog: &Catalog,
) -> Result<Vec<BlockName>, NumbersError> {
    let rom = Rom::parse_unverified(copy)?;
    let (there, old) = (Vfs::from_rom(&rom)?, Vfs::from_rom(game)?);
    let mut out = Vec::new();
    for environment in Environment::ALL {
        for (id, p) in &catalog.env(environment).pieces {
            let models = p.models(environment);
            let files = models
                .iter()
                .flat_map(|m| [collision_file(m), model_file(m)]);
            let is_other = |f: String| there.read_path(&f).ok() != old.read_path(&f).ok();
            if files.into_iter().any(is_other) {
                out.push(BlockName {
                    environment,
                    id: *id,
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "numbers_tests.rs"]
mod tests;
