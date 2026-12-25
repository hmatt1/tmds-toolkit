//! Blocks of one's own that a track carries with it (`docs/studio/track-builder.md` 9.3).
//!
//! **What is carried is what was done to a block of the game, and not the shape that came out:** the recipe has nothing of the game in it, and by rules that never change the
//! same shape comes out of it again. What the shape has to be, its checksum says. So a track loses nothing when its block is changed or deleted elsewhere.

use std::fmt;

use serde_json::{Map, Value, json};

use crate::blocks::{
    Base, Before, BlockFile, BlockId, BlockName, Licence, NotAllowed, OwnBlock, Part, Recipe,
    RecipeError, Thing, about, makers_allow,
};
use crate::pieces::Catalog;
use crate::rom::sha1;
use crate::tracks::KindSums;

/// So many different ones a track can have.
pub const MAX_OWN: usize = 32;

/// Which one of a track's own blocks. **It is made of all that is carried:** the same one is the same in every track and every state of it, and another one never is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OwnKey([u8; 16]);

impl fmt::Display for OwnKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl fmt::Debug for OwnKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl OwnKey {
    /// Only as it is written.
    pub fn parse(s: &str) -> Option<Self> {
        let key = Self(u128::from_str_radix(s, 16).ok()?.to_be_bytes());
        (key.to_string() == s).then_some(key)
    }
}

/// Why a block can't go into a track.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotCarried {
    #[error("{0} is not as it should be")]
    Field(&'static str),
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    #[error("it was not made from the block that it stands for")]
    OtherBase,
    #[error("its file doesn't say how it was made from a block of the game")]
    NoRecipe,
    #[error("somebody has changed its shape with another program")]
    OtherShape,
    #[error("it has a look of its own")]
    OwnLook,
}

/// Why a block that a track carries can't go to others with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotGiven {
    #[error(transparent)]
    Makers(#[from] NotAllowed),
    #[error("something is in it that this version doesn't know, and nobody can say what")]
    Unknown,
}

/// What a block is called that has gone to others without its name.
pub const NAMELESS: &str = "Block from a friend";

/// What its file says about a block besides what it is.
#[derive(Debug, Clone, PartialEq)]
pub struct About {
    pub id: BlockId,
    pub revision: u32,
    pub name: String,
    pub author: Option<String>,
    pub licence: Option<Licence>,
    pub based_on: Vec<Before>,
}

/// A block of one's own as a track carries it. It never changes: a changed one is another one.
#[derive(Clone)]
pub struct Carried {
    key: OwnKey,
    /// As it is in the file, with what this version doesn't know. And how many bytes that is there.
    json: Value,
    len: usize,
    stands_for: BlockName,
    sums: KindSums,
    recipe: Recipe,
    about: About,
}

impl PartialEq for Carried {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for Carried {}

/// Without the name, which can be personal.
impl fmt::Debug for Carried {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} in place of {}", self.key, self.stands_for)
    }
}

const SHAPES: [&str; 2] = ["ground.hzc", "raised.hzc"];

fn hex(sum: &[u8; 20]) -> String {
    sum.iter().map(|b| format!("{b:02x}")).collect()
}

/// `None` where there is no shape, which is the game's then.
fn said(sum: &[u8; 20]) -> Option<String> {
    (*sum != KindSums::NONE).then(|| hex(sum))
}

fn sum_in(json: &Map<String, Value>, key: &'static str) -> Result<[u8; 20], NotCarried> {
    let wrong = || NotCarried::Field(key);
    let text = match json.get(key) {
        None | Some(Value::Null) => return Ok(KindSums::NONE),
        Some(v) => v.as_str().filter(|t| t.is_ascii() && t.len() == 40),
    };
    let text = text.ok_or_else(wrong)?;
    let mut sum = KindSums::NONE;
    for (i, b) in sum.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).map_err(|_| wrong())?;
    }
    // One way to write it. And nothing has the checksum that means "none".
    let is_one = hex(&sum) == text && sum != KindSums::NONE;
    is_one.then_some(sum).ok_or_else(wrong)
}

impl Carried {
    /// Out of a track's file. Whether it can be made only a game can tell ([`Carried::make`]).
    ///
    /// # Errors
    /// [`NotCarried::Field`], [`NotCarried::Recipe`], [`NotCarried::OtherBase`].
    pub fn read(json: &Value) -> Result<Self, NotCarried> {
        let wrong = |field: &'static str| NotCarried::Field(field);
        let o = json.as_object().ok_or_else(|| wrong("the whole of it"))?;
        let name = o.get("stands_for").and_then(Value::as_str);
        let stands_for = name.and_then(BlockName::parse);
        let stands_for = stands_for.ok_or_else(|| wrong("stands_for"))?;
        let sums = KindSums {
            stands_for: stands_for.id,
            ground: sum_in(o, "ground")?,
            raised: sum_in(o, "raised")?,
        };
        if (sums.ground, sums.raised) == (KindSums::NONE, KindSums::NONE) {
            return Err(wrong("ground"));
        }
        let recipe = o.get("recipe").filter(|r| r.is_object());
        let recipe = recipe.ok_or_else(|| wrong("recipe"))?;
        let recipe = Recipe::read(recipe.to_string().as_bytes())?;
        match recipe.base {
            Base::Game(name) if name == stands_for => {}
            Base::Game(_) => return Err(NotCarried::OtherBase),
            Base::File => return Err(RecipeError::Newer("a base of one's own".into()).into()),
        }
        let revision = o.get("revision").and_then(Value::as_u64);
        let revision = revision.and_then(|r| u32::try_from(r).ok());
        let text = |key: &'static str| about::text(o.get(key), key).map_err(|_| wrong(key));
        let about = About {
            id: about::id(o.get("id")).ok_or_else(|| wrong("id"))?,
            revision: revision
                .filter(|r| *r > 0)
                .ok_or_else(|| wrong("revision"))?,
            name: text("name")?.ok_or_else(|| wrong("name"))?,
            author: text("author")?,
            licence: text("licence")?.map(about::licence),
            based_on: about::based_on(o.get("based_on").cloned()).map_err(|_| wrong("based_on"))?,
        };
        let text = json.to_string();
        let sum = sha1(text.as_bytes());
        Ok(Self {
            len: text.len(),
            key: OwnKey(std::array::from_fn(|i| sum[i])),
            json: json.clone(),
            stands_for,
            sums,
            recipe,
            about,
        })
    }

    /// Out of a block's file, as it is now. Its looks don't go along: they come out of the recipe as well.
    ///
    /// # Errors
    /// Without a recipe that made all of it, there is nothing to carry.
    pub fn of(file: &BlockFile) -> Result<Self, NotCarried> {
        let recipe = file.recipe().ok_or(NotCarried::NoRecipe)??;
        let block = &file.block;
        for (is_raised, part) in [(false, &block.ground), (true, &block.raised)] {
            let mut shape = part.shape.iter();
            if shape.any(|s| !recipe.has_made(is_raised, s)) {
                return Err(NotCarried::OtherShape);
            }
        }
        let is_made = |name: &str, sum: &[u8; 20]| recipe.made.get(name) == Some(&hex(sum));
        if file.looks().any(|(name, l)| !is_made(name, &l.sum())) {
            return Err(NotCarried::OwnLook);
        }
        let sum = |p: &Part| p.shape.as_ref().map_or(KindSums::NONE, |s| s.sum());
        let sums = KindSums {
            stands_for: block.stands_for,
            ground: sum(&block.ground),
            raised: sum(&block.raised),
        };
        let about = About {
            id: file.id,
            revision: file.revision,
            name: file.name.clone(),
            author: file.author.clone(),
            licence: file.licence.clone(),
            based_on: file.based_on.clone(),
        };
        Self::read(&written(file.stands_for(), &sums, &recipe, &about))
    }

    /// The same one without anything that this version doesn't know: for what comes from somebody else.
    pub fn only_known(&self) -> Self {
        let mut about = self.about.clone();
        about.based_on.iter_mut().for_each(Before::forget_unknown);
        let json = written(self.stands_for, &self.sums, &self.recipe, &about);
        // Nothing in it is new.
        Self::read(&json).unwrap_or_else(|_| self.clone())
    }

    /// Whether its maker, or one before, has said something about it for others: then they are named wherever it goes, as they have asked for.
    pub fn names_its_makers(&self) -> bool {
        self.about.licence.is_some() || !self.about.based_on.is_empty()
    }

    /// The same one for others. **It is put together out of what may go along, and is not this one less something:** the block of the game that it stands for, how high its points are, its
    /// grounds and holes, the checksums, id and revision, and what its makers have said. Nothing of the game's shape is in any of that. Its name, and who has made it, only if
    /// `with_names`, or if its makers have to be named.
    ///
    /// # Errors
    /// [`NotGiven`]: then the track can't be given either, since without the block it is another one.
    pub fn to_give(&self, with_names: bool) -> Result<Self, NotGiven> {
        let about = &self.about;
        makers_allow(about.licence.as_ref(), &about.based_on)?;
        let r = &self.recipe;
        if !r.is_understood() {
            return Err(NotGiven::Unknown);
        }
        let mut recipe = Recipe::new(self.stands_for, r.cells, r.heights.clone());
        recipe.lift_rule = r.lift_rule;
        (recipe.grounds, recipe.holes) = (r.grounds.clone(), r.holes.clone());
        let is_named = with_names || self.names_its_makers();
        let mut based_on = about.based_on.clone();
        based_on.iter_mut().for_each(Before::forget_unknown);
        let about = About {
            id: about.id,
            revision: about.revision,
            name: match is_named {
                true => about.name.clone(),
                false => NAMELESS.to_owned(),
            },
            author: about.author.clone().filter(|_| is_named),
            licence: about.licence.clone(),
            based_on,
        };
        let json = written(self.stands_for, &self.sums, &recipe, &about);
        Self::read(&json).map_err(|_| NotGiven::Unknown)
    }

    pub fn key(&self) -> OwnKey {
        self.key
    }

    /// Of a track's file.
    pub fn json(&self) -> &Value {
        &self.json
    }

    pub fn stands_for(&self) -> BlockName {
        self.stands_for
    }

    /// The checksums of what is driven on. **They alone tell which track it is on.**
    pub fn sums(&self) -> KindSums {
        self.sums
    }

    pub fn recipe(&self) -> &Recipe {
        &self.recipe
    }

    pub fn about(&self) -> &About {
        &self.about
    }

    /// So many bytes in a track's file, with what is between it and the next one.
    pub fn len_in_file(&self) -> usize {
        self.len + 1
    }

    /// About so many bytes of memory.
    pub fn size(&self) -> usize {
        size_of::<Self>() + 4 * self.len
    }

    /// A block's file again, for whoever changes it further. `block`: what [`Carried::make`] has made of it. `size`: its footprint in the game.
    pub fn file(&self, block: OwnBlock, size: [u8; 3]) -> BlockFile {
        let mut file = BlockFile::new(block, self.about.id, &self.about.name, size);
        file.revision = self.about.revision;
        file.author.clone_from(&self.about.author);
        file.licence.clone_from(&self.about.licence);
        file.based_on.clone_from(&self.about.based_on);
        file.made_from
            .add(Thing::Block(self.stands_for), true, false);
        file.set_recipe(&self.recipe_with_sums());
        file
    }

    /// The recipe, and what has to come out of it.
    fn recipe_with_sums(&self) -> Recipe {
        let mut recipe = self.recipe.clone();
        let sums = [&self.sums.ground, &self.sums.raised];
        let sums = SHAPES.iter().zip(sums);
        let sums = sums.filter_map(|(name, s)| Some(((*name).to_owned(), said(s)?)));
        recipe.made = sums.collect();
        recipe
    }

    /// Makes what is driven on out of a game. It has the game's looks. `read`: a file of the game by its path.
    ///
    /// # Errors
    /// As [`Recipe::make`]; [`RecipeError::OtherShape`] if what comes out is not what the checksums say.
    pub fn make(
        &self,
        catalog: &Catalog,
        read: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    ) -> Result<OwnBlock, RecipeError> {
        let lifted = self.recipe_with_sums().make(catalog, read)?;
        let part = |shape| Part {
            shape,
            ..Part::default()
        };
        Ok(OwnBlock {
            environment: self.stands_for.environment,
            stands_for: self.stands_for.id,
            ground: part(lifted.ground),
            raised: part(lifted.raised),
        })
    }
}

/// One way to write it, so that the same block is the same one ([`OwnKey`]).
fn written(stands_for: BlockName, sums: &KindSums, recipe: &Recipe, about: &About) -> Value {
    let mut recipe = recipe.clone();
    // The checksums beside it say it, and the looks are none of a track's business.
    recipe.made.clear();
    // Where a road ends the heights say.
    recipe.forget_open_ends();
    let based_on: Vec<Value> = about.based_on.iter().map(Before::json).collect();
    json!({
        "stands_for": stands_for.to_string(),
        "ground": said(&sums.ground),
        "raised": said(&sums.raised),
        // What it writes can be read.
        "recipe": serde_json::from_slice::<Value>(&recipe.write()).unwrap_or_default(),
        "id": about.id.to_string(),
        "revision": about.revision,
        "name": about.name,
        "author": about.author,
        "licence": about.licence.as_ref().map(Licence::name),
        "based_on": Some(based_on).filter(|b| !b.is_empty()),
    })
}

#[cfg(test)]
#[path = "own_tests.rs"]
pub(crate) mod tests;
