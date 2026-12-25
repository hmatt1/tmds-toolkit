//! What the list says of a block of one's own, and what a drive says of the blocks it was made on (`docs/studio/own-blocks.md` 8.3 and 8.4). By these two a drive finds its block, and no
//! file has to be read for that. Pure.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use tmds_core::blocks::{BlockFile, BlockName, FromTheGame, GamesShapes, Shape};
use tmds_core::tracks::KindSums;
use tmds_sim::ghost::{Block, OwnGround};

use super::ghost::Print;

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn sum(shape: Option<&Shape>) -> Option<String> {
    shape.map(|s| hex(&s.sum()))
}

/// What a newer version has written in another form is as good as nothing, and no reason to lose the rest of the list.
pub fn if_known<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    d: D,
) -> Result<Option<T>, D::Error> {
    let written = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(written).ok())
}

/// One block. All of it can be read from its file again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockFacts {
    /// By this, two files are versions of one block.
    pub id: String,
    pub revision: u32,
    /// What it is called in its file. In the library it can have another name.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "if_known"
    )]
    pub name: Option<String>,
    /// `sta/0x02`
    pub stands_for: String,
    /// The checksums of its shapes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raised: Option<String>,
    /// Whether something of the game is in it, as [`FromTheGame::code`] says it. `None`: nobody has compared it with the game yet.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "if_known"
    )]
    pub of_the_game: Option<String>,
    /// It has a look of its own, in which there can be names.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_look: bool,
    /// What a newer version has written there.
    #[serde(flatten)]
    pub more: serde_json::Map<String, serde_json::Value>,
}

impl BlockFacts {
    /// `games`: the shapes of the game, if it is there. Without them nobody knows more than what the file says of itself.
    pub fn of(file: &BlockFile, games: Option<&GamesShapes>) -> Self {
        let answer = file.origin(games).answer();
        let is_known = games.is_some() || answer == FromTheGame::Yes;
        Self {
            id: file.id.to_string(),
            revision: file.revision,
            name: Some(file.name.clone()),
            stands_for: file.stands_for().to_string(),
            ground: sum(file.block.ground.shape.as_ref()),
            raised: sum(file.block.raised.shape.as_ref()),
            of_the_game: is_known.then(|| answer.code().to_owned()),
            has_look: file.looks_from_elsewhere().next().is_some(),
            more: serde_json::Map::new(),
        }
    }

    /// Something of the game is in it: it must not be passed on.
    pub fn is_the_games(&self) -> bool {
        self.of_the_game.as_deref() == Some(FromTheGame::Yes.code())
    }

    /// All of it was compared, and there is nothing of the game in it.
    pub fn is_nothing_of_the_game(&self) -> bool {
        self.of_the_game.as_deref() == Some(FromTheGame::NothingFound.code())
    }

    /// Then every drive on the one is as good on the other.
    pub fn has_same_shapes(&self, other: &Self) -> bool {
        let all = |b: &Self| (b.stands_for.clone(), b.ground.clone(), b.raised.clone());
        all(self) == all(other)
    }

    pub fn has_shape(&self) -> bool {
        self.ground.is_some() || self.raised.is_some()
    }

    /// Whether a drive on this kind can have been made on this block: all shapes that were driven on are its. **Where the drive names none, that can mean two things:** nobody drove on such a
    /// piece there, or it was the game's own shape. Then only the layout of the whole track tells.
    pub fn is_of(&self, kind: &DrivenOn) -> bool {
        let has = |wanted: &Option<String>, own: &Option<String>| wanted.is_none() || wanted == own;
        self.stands_for == kind.stands_for
            && has(&kind.ground, &self.ground)
            && has(&kind.raised, &self.raised)
    }

    /// The same without that doubt.
    pub fn is_exactly(&self, kind: &DrivenOn) -> bool {
        self.is_of(kind) && self.ground == kind.ground && self.raised == kind.raised
    }
}

/// A block that a drive was made on, by its shapes there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrivenOn {
    /// `sta/0x02`
    pub stands_for: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raised: Option<String>,
}

/// What a drive on blocks of one's own says of its track.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnBlocks {
    /// The same track with the game's blocks.
    pub plain: Print,
    pub blocks: Vec<DrivenOn>,
}

impl OnBlocks {
    /// `None`: only the game's.
    pub fn of(block: &Block) -> Option<Self> {
        // Each environment has its car.
        let environment = block.car;
        let OwnGround { plain, kinds } = block.own_ground.as_ref()?;
        let sum = |s: &[u8; 20]| (*s != KindSums::NONE).then(|| hex(s));
        let one = |k: &KindSums| DrivenOn {
            stands_for: BlockName {
                environment,
                id: k.stands_for,
            }
            .to_string(),
            ground: sum(&k.ground),
            raised: sum(&k.raised),
        };
        Some(Self {
            plain: Print(*plain),
            blocks: kinds.iter().map(one).collect(),
        })
    }
}
