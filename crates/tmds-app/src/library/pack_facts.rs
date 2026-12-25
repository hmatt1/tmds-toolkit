//! What the list says of a pack with the tries of a training (`docs/studio/crowds.md`), so that no file has to be read for its row. Pure.

use serde::{Deserialize, Serialize};
use tmds_sim::pack::{FINISHED, Pack};

/// One pack. All of it can be read from its file again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackFacts {
    pub tries: u32,
    pub finished: u32,
    /// What a newer version has written there.
    #[serde(flatten)]
    pub more: serde_json::Map<String, serde_json::Value>,
}

impl PackFacts {
    pub fn of(pack: &Pack) -> Self {
        let finished = pack.rows().iter().filter(|r| r.end == FINISHED);
        Self {
            tries: pack.rows().len() as u32,
            finished: finished.count() as u32,
            more: serde_json::Map::new(),
        }
    }
}

/// The track of the game that they were driven on, by its name in the files.
pub fn track_of(pack: &Pack) -> Option<String> {
    let name = pack.common().track.name.as_deref()?;
    super::ghost::race(name).map(|t| t.name())
}
