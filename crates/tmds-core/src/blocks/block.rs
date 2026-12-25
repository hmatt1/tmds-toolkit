//! A block of one's own (`docs/studio/own-blocks.md` 1).

use std::sync::Arc;

use serde_json::Value;

use super::Shape;
use crate::pieces::Environment;
use crate::rom::sha1;

/// How something looks: the `.glb` as it came. Nothing of it is ever drawn here.
#[derive(Clone, PartialEq, Eq)]
pub struct Look(Arc<[u8]>);

/// Not megabytes.
impl std::fmt::Debug for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}

/// `glTF`, the version and the length of all; then the length of the first part and `JSON`.
const HEAD: usize = 12;
const PART_HEAD: usize = 8;
/// The words of a larger list are not read: it would take many times as much memory.
const MAX_WORDS: usize = 4 << 20;

/// What stands in a `.glb` in words. Blender writes the names of people and folders there, so they are shown before anybody shares it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Words {
    /// The names of objects, shapes, materials and pictures, and what is said about maker and copyright. Each once, sorted.
    pub names: Vec<String>,
    /// The game's blocks and cars that our own notes name, like `sta/0x02` and `rally/3`: it was made by changing them.
    pub from_game: Vec<String>,
}

impl Look {
    pub fn new(glb: &[u8]) -> Self {
        Self(glb.into())
    }

    /// Only one that says that it is a `.glb`, and is as long as it says.
    pub fn read(glb: &[u8]) -> Option<Self> {
        let word = |at: usize| Some(u32::from_le_bytes(glb.get(at..at + 4)?.try_into().ok()?));
        let is_whole = usize::try_from(word(8)?).ok()? == glb.len();
        let is_one = glb.starts_with(b"glTF") && word(4) == Some(2) && is_whole;
        is_one.then(|| Self::new(glb))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn sum(&self) -> [u8; 20] {
        sha1(&self.0)
    }

    /// `None`: they cannot be read.
    pub fn words(&self) -> Option<Words> {
        let len = self.0.get(HEAD..HEAD + 4)?;
        let len = usize::try_from(u32::from_le_bytes(len.try_into().ok()?)).ok()?;
        let from = HEAD + PART_HEAD;
        if self.0.get(HEAD + 4..from)? != b"JSON" || len > MAX_WORDS {
            return None;
        }
        let json = self.0.get(from..from.checked_add(len)?)?;
        let mut words = Words::default();
        collect(&serde_json::from_slice(json).ok()?, "", false, &mut words);
        for list in [&mut words.names, &mut words.from_game] {
            list.sort_unstable();
            list.dedup();
        }
        Some(words)
    }
}

/// `serde_json` goes no deeper than 128, so this doesn't either. `is_free`: inside of what other programs may write as they like.
fn collect(v: &Value, key: &str, is_free: bool, out: &mut Words) {
    match v {
        Value::Object(o) => {
            for (k, v) in o {
                // Our own notes: nothing personal, and what they say is known.
                if k == "tmds" && is_free {
                    let of = ["block", "car"].map(|k| v.get(k).and_then(Value::as_str));
                    out.from_game
                        .extend(of.into_iter().flatten().map(str::to_owned));
                    continue;
                }
                collect(v, k, is_free || k == "extras", out);
            }
        }
        Value::Array(a) => a.iter().for_each(|v| collect(v, key, is_free, out)),
        Value::String(s) => {
            // Whole pictures can stand in the text of an address.
            let is_name = matches!(key, "name" | "copyright" | "uri") || is_free;
            if is_name && !s.is_empty() && !s.starts_with("data:") {
                out.names.push(s.clone());
            }
        }
        _ => {}
    }
}

/// A block as it stands on the ground, or raised. **What is not here is the game's.**
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Part {
    /// What is driven on.
    pub shape: Option<Shape>,
    pub look: Option<Look>,
    /// In the distance. Without it the near look is shown there, too.
    pub far: Option<Look>,
}

/// A block that wears the number of one of the game's: from that one it has its footprint, its role, its pillars and where a car is put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnBlock {
    pub environment: Environment,
    /// The number of the game's block.
    pub stands_for: u8,
    /// For both heights, where the game has only one shape ([`crate::pieces::Piece::has_one_shape`]).
    pub ground: Part,
    pub raised: Part,
}

impl OwnBlock {
    pub fn part(&self, is_raised: bool) -> &Part {
        if is_raised {
            &self.raised
        } else {
            &self.ground
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `.glb` with nothing but this list in it.
    fn glb(json: &str) -> Vec<u8> {
        let mut out = b"glTF\x02\0\0\0".to_vec();
        out.extend(((HEAD + PART_HEAD + json.len()) as u32).to_le_bytes());
        out.extend((json.len() as u32).to_le_bytes());
        out.extend(b"JSON");
        out.extend(json.as_bytes());
        out
    }

    #[test]
    fn the_words_in_a_model_are_found() {
        let json = r#"{"asset": {"version": "2.0", "generator": "Some program", "copyright": "Jo", "extras": {"author": "Jo", "tmds": {"version": 1}}},
            "nodes": [{"name": "Hill", "extras": {"tmds": {"role": "block", "block": "sta/0x02"}, "path": "C:/Users/jo/hill.blend"}}],
            "materials": [{"name": "Grass"}, {"name": "Grass"}, {"name": ""}],
            "images": [{"uri": "data:image/png;base64,AAAA"}, {"name": "jo's photo", "mimeType": "image/png"}]}"#;
        let words = Look::read(&glb(json)).unwrap().words().unwrap();
        let names = [
            "C:/Users/jo/hill.blend",
            "Grass",
            "Hill",
            "Jo",
            "jo's photo",
        ];
        assert_eq!(words.names, names);
        assert_eq!(words.from_game, ["sta/0x02"]);
        assert_eq!(Look::new(&glb("{")).words(), None);
        assert_eq!(Look::new(b"glTF").words(), None);
        let deep = "[".repeat(100_000);
        assert_eq!(Look::new(&glb(&deep)).words(), None);
        for bad in [&b"glTF"[..], b"PK", &glb("{}")[..20]] {
            assert_eq!(Look::read(bad), None);
        }
    }
}
