//! What the list says of a block of one's own, and what a drive says of the blocks it was made on (`docs/studio/own-blocks.md` 8.3 and 8.4). By these two a drive finds its block, and no
//! file has to be read for that. Pure.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use tmds_core::blocks::{BlockFile, BlockName, Shape};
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
    /// `sta/0x02`
    pub stands_for: String,
    /// The checksums of its shapes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raised: Option<String>,
    /// What a newer version has written there.
    #[serde(flatten)]
    pub more: serde_json::Map<String, serde_json::Value>,
}

impl BlockFacts {
    pub fn of(file: &BlockFile) -> Self {
        Self {
            id: file.id.to_string(),
            revision: file.revision,
            stands_for: file.stands_for().to_string(),
            ground: sum(file.block.ground.shape.as_ref()),
            raised: sum(file.block.raised.shape.as_ref()),
            more: serde_json::Map::new(),
        }
    }

    /// Whether a drive on this kind was made on this block: all shapes that were driven on are its.
    pub fn is_of(&self, kind: &DrivenOn) -> bool {
        let has = |wanted: &Option<String>, own: &Option<String>| wanted.is_none() || wanted == own;
        self.stands_for == kind.stands_for
            && has(&kind.ground, &self.ground)
            && has(&kind.raised, &self.raised)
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
