//! Blocks of one's own on a track that is built here (`docs/studio/track-builder.md` 9): what a command calls them, and what is driven on there.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Deserializer};
use serde_json::{Value as Json, json};
use tmds_core::blocks::{BlockFile, OwnBlock, RecipeError};
use tmds_core::build::{Carried, Layout, MAX_OWN, NotCarried, OwnKey};

use super::commands::change;
use super::file::refused;
use super::{BlockKit, block_name};
use crate::commands::{Around, BuildWear, Done, Edit};
use crate::document::EditCx;
use crate::error::{Error, Kind};
use crate::shape::Shape;

/// A file of the game by its path, for whoever has the game.
pub type ReadFile = Box<dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync>;

/// So many bytes the own blocks of a track can take in its file, and as many those of each state from before ([`super::MAX_TRACK_FILE`] has room for all). A hill on one cell takes 0.5
/// to 2 KB, so 32 of them always fit, painted all over; and 16 of the largest blocks that anybody has made so far.
pub(super) const ROOM: usize = 128 << 10;

/// `why` a track takes no more of them.
const FULL: &str = "own_blocks_full";

/// So many are kept once they are made. A track has 32 at most, and one is about 20 KB.
const MADE: usize = 300;

#[derive(Default)]
pub(super) struct Shapes {
    read: Option<ReadFile>,
    made: Mutex<BTreeMap<OwnKey, Result<Arc<OwnBlock>, RecipeError>>>,
}

/// A block of one's own as a command names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnRef {
    /// One that the track has already.
    Key(OwnKey),
    /// A new one.
    This(Arc<Carried>),
}

impl<'de> Deserialize<'de> for OwnRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let wrong = |why: String| serde::de::Error::custom(why);
        match Json::deserialize(d)? {
            Json::String(s) => {
                let key = OwnKey::parse(&s).map(Self::Key);
                key.ok_or_else(|| wrong("a block of your own is named as build.get says it".into()))
            }
            json => {
                let own = Carried::read(&json);
                let own = own.map_err(|e| wrong(format!("this block of your own: {e}")));
                Ok(Self::This(Arc::new(own?)))
            }
        }
    }
}

impl Shape for OwnRef {
    fn schema() -> Json {
        json!({ "description": "A block of one's own: one that the track has, by its `own` in `build.get`; or a new one, as a track's file has it in `own`.",
            "oneOf": [{ "type": "string" }, { "type": "object" }] })
    }
}

/// Where only the game's blocks have room.
pub(super) fn only_the_games(text: &str) -> Error {
    Error::invalid(text).with("why", "own_blocks")
}

/// Why a file's own block can't be used.
pub(super) fn cannot_be_read(why: &NotCarried) -> Error {
    match why {
        NotCarried::Recipe(e) if e.is_newer() => super::file::is_newer(),
        why => {
            let text = format!("this track has a block of somebody's own that is damaged: {why}");
            refused("own_block", text)
        }
    }
}

impl BlockKit {
    /// With the game's files, to make blocks of one's own out of what was done to them.
    pub fn with_files(self, read: ReadFile) -> Self {
        Self {
            shapes: Shapes {
                read: Some(read),
                ..Shapes::default()
            },
            ..self
        }
    }

    /// What is driven on of a block of one's own.
    ///
    /// # Errors
    /// `refused_file` if this game doesn't make of it what its checksums say.
    pub fn shapes_of(&self, own: &Arc<Carried>) -> Result<Arc<OwnBlock>, Error> {
        let Some(read) = &self.shapes.read else {
            let text = "the game's files are not there to make a block of your own";
            return Err(Error::new(Kind::NotReady, text));
        };
        let made = &self.shapes.made;
        let made = || made.lock().unwrap_or_else(PoisonError::into_inner);
        let known = made().get(&own.key()).cloned();
        let shapes = known.unwrap_or_else(|| {
            let new = own.make(&self.library.catalog, read).map(Arc::new);
            let mut all = made();
            if all.len() >= MADE {
                all.clear();
            }
            all.insert(own.key(), new.clone());
            new
        });
        shapes.map_err(|e| match e {
            e if e.is_newer() => super::file::is_newer(),
            e => {
                let of = own.stands_for();
                let text =
                    format!("your game can't make a block of somebody's own in place of {of}: {e}");
                refused("own_block", text)
            }
        })
    }

    /// A block that a track carries as a file of its own, for whoever changes it further.
    ///
    /// # Errors
    /// Those of [`BlockKit::shapes_of`].
    pub fn file_of(&self, own: &Arc<Carried>) -> Result<BlockFile, Error> {
        let block = self.shapes_of(own)?;
        let of = own.stands_for();
        let catalog = &self.library.catalog;
        let piece = catalog.env(of.environment).pieces.get(&of.id);
        let shape = piece.and_then(|p| catalog.shape(p));
        let shape = shape.ok_or_else(|| Error::new(Kind::Internal, "there is no such block"))?;
        Ok(own.file(OwnBlock::clone(&block), shape.size))
    }

    /// Whether a road of it ends higher or lower than that of the game's block does: whatever is beside it would not meet it. `None`: nobody has worked out yet where the roads end
    /// ([`BlockKit::fits`]).
    pub fn has_open_end(&self, own: &Carried) -> Option<bool> {
        let level = self.to_change(own.stands_for(), "".into())?;
        let ends = self.ends_of(&level)?;
        let recipe = own.recipe();
        let is_up = |p: usize| recipe.heights.get(p).is_none_or(|h| *h != 0);
        Some(level.cells != recipe.cells || ends.points().any(is_up))
    }

    /// Whether a track with these blocks can be stored.
    ///
    /// # Errors
    /// `too_large`, with `why`: `own_blocks_full`.
    pub fn has_room_for(&self, layout: &Layout) -> Result<(), Error> {
        have_room(layout)
    }

    /// Whether all of a layout's own blocks can be made, and are not too many.
    pub(super) fn can_make_all(&self, layout: &Layout) -> Result<(), Error> {
        have_room(layout)?;
        let all = layout.own();
        all.iter()
            .try_for_each(|(o, _)| self.shapes_of(o).map(drop))
    }

    /// The track gets the block that a command names, if it doesn't have it yet.
    pub(super) fn own_of(&self, layout: &mut Layout, own: &OwnRef) -> Result<OwnKey, Error> {
        match own {
            OwnRef::Key(key) => {
                let text = "the track doesn't have this block of your own any more";
                let none = || Error::new(Kind::NotFound, text).with("field", "own");
                layout.carried(*key).map(|_| *key).ok_or_else(none)
            }
            OwnRef::This(own) => {
                self.shapes_of(own).map_err(|e| e.with("field", "own"))?;
                Ok(layout.carry(Arc::clone(own)))
            }
        }
    }
}

/// Whether a track's own blocks are not too many, and don't take too much room in its file: then nothing ever has to go for them.
///
/// # Errors
/// `too_large`.
pub(super) fn have_room(layout: &Layout) -> Result<(), Error> {
    if layout.own().len() > MAX_OWN {
        let what = "different blocks of one's own on a track";
        return Err(Error::too_large(what, MAX_OWN).with("why", FULL));
    }
    if layout.own_len() > ROOM {
        let what = "bytes in what the blocks of one's own on a track are made of";
        return Err(Error::too_large(what, ROOM).with("why", FULL));
    }
    Ok(())
}

/// After every edit: what stands nowhere any more goes, and there is room for the rest.
pub(super) fn tidy(layout: &mut Layout) -> Result<(), Error> {
    layout.tidy();
    have_room(layout)
}

/// Those of a track, in an answer. A name can be personal: only for who asks for it.
pub(super) fn told(layout: &Layout, names: bool) -> Vec<Json> {
    let env = layout.environment();
    let one = |(own, count): (&Arc<Carried>, usize)| {
        let block = block_name(env, own.stands_for().id);
        let mut out = json!({ "own": own.key().to_string(), "block": block, "count": count });
        if names {
            out["name"] = own.about().name.as_str().into();
        }
        out
    };
    layout.own().into_iter().map(one).collect()
}

impl Edit for BuildWear {
    type Out = Done;

    fn words(&self) -> String {
        match (&self.own, self.blocks.len()) {
            (Some(_), 1) => "Put a block of your own there".to_owned(),
            (Some(_), n) => format!("Put a block of your own in {n} places"),
            (None, _) => "Put the game's block back".to_owned(),
        }
    }

    fn run(self, cx: &mut EditCx, around: &Around<'_>) -> Result<Done, Error> {
        if self.blocks.is_empty() {
            return Err(Error::invalid("name at least one block").with("field", "blocks"));
        }
        change(cx, around, self.track, |kit, record, t| {
            let puzzle = kit.puzzle_of(record)?.map(|p| &**p);
            let mut new = t.layout.clone();
            let own = self.own.as_ref().map(|o| kit.own_of(&mut new, o));
            let own = own.transpose()?;
            for b in &self.blocks {
                let place = b.find(&new)?;
                kit.may_take(puzzle, place)?;
                if !new.wear(place, own) {
                    let of = own.and_then(|key| new.carried(key)).map(|o| o.stands_for());
                    let of = of.map_or_else(String::new, |of| of.to_string());
                    let text = format!(
                        "this block of your own stands for {of}, and not for {}",
                        b.block
                    );
                    return Err(Error::invalid(text).with("why", "stands_for_another"));
                }
            }
            kit.is_loaded_as_before(&t.layout, &new)?;
            t.layout = new;
            Ok(())
        })?;
        Ok(Done {})
    }
}
