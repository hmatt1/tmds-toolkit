//! A block of one's own (`docs/studio/own-blocks.md` 1).

use std::sync::Arc;

use serde_json::Value;

use super::{Shape, Thing};
use crate::pieces::Environment;
use crate::rom::sha1;

/// How something looks: the `.glb` as it came. Nothing of it is ever drawn here. It keeps its checksum: every piece that wears it is called by that.
#[derive(Clone, PartialEq, Eq)]
pub struct Look(Arc<[u8]>, [u8; 20]);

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
    /// The game's blocks and cars that our own notes name: it was made by changing them.
    pub from_game: Vec<Thing>,
    /// Such a note is there, but nobody can say what it names. **What stands there is never shown:** it can be anything.
    pub from_unknown: bool,
}

impl Look {
    pub fn new(glb: &[u8]) -> Self {
        Self(glb.into(), sha1(glb))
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
        self.1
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
        let json: Value = serde_json::from_slice(json).ok()?;
        collect(&json, "", false, &mut words);
        for node in json
            .get("nodes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            note(node.get("extras").and_then(|e| e.get("tmds")), &mut words);
        }
        words.names.sort_unstable();
        words.names.dedup();
        words.from_game.sort_unstable();
        words.from_game.dedup();
        Some(words)
    }
}

/// What our note at an object says. Only things of the game have one with a role: also those that are neither a block nor a car.
fn note(note: Option<&Value>, out: &mut Words) {
    let Some(note) = note else { return };
    let named: Vec<&Value> = ["block", "car"]
        .iter()
        .filter_map(|k| note.get(k))
        .collect();
    for v in &named {
        match v.as_str().and_then(Thing::parse) {
            Some(thing) => out.from_game.push(thing),
            None => out.from_unknown = true,
        }
    }
    out.from_unknown |= named.is_empty() && note.get("role").is_some();
}

/// `serde_json` goes no deeper than 128, so this doesn't either. `is_free`: inside of what other programs may write as they like.
fn collect(v: &Value, key: &str, is_free: bool, out: &mut Words) {
    match v {
        Value::Object(o) => {
            for (k, v) in o {
                // Our own notes: nothing personal, and what they say is known.
                if k == "tmds" && is_free {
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

    /// The look that counts there. Without one for the distance that is the near one.
    pub fn look_at(&self, is_raised: bool, is_far: bool) -> Option<&Look> {
        let part = self.part(is_raised);
        let far = part.far.as_ref().filter(|_| is_far);
        far.or(part.look.as_ref())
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
        assert_eq!(words.from_game, [Thing::parse("sta/0x02").unwrap()]);
        assert!(!words.from_unknown);
        // Whatever stands in a note: it is one of the game's things, or something unknown, and is never told.
        let of = |note: &str| {
            let json = format!(r#"{{"nodes": [{{"extras": {{"tmds": {note}}}}}]}}"#);
            let words = Look::new(&glb(&json)).words().unwrap();
            assert_eq!(words.names, [""; 0]);
            (words.from_game.len(), words.from_unknown)
        };
        assert_eq!(of(r#"{"role": "car", "car": "rally/16"}"#), (1, false));
        for odd in [
            r#""sta/0x02\u001b[2J""#,
            r#""rally/17""#,
            r#""rally/03""#,
            r#""Rally/3""#,
            "5",
            "null",
            r#"["sta/0x02"]"#,
        ] {
            assert_eq!(
                of(&format!(r#"{{"role": "block", "block": {odd}}}"#)),
                (0, true),
                "{odd}"
            );
        }
        assert_eq!(of(r#"{"role": "model"}"#), (0, true));
        assert_eq!(of(r#"{"version": 1}"#), (0, false));
        assert_eq!(Look::new(&glb("{")).words(), None);
        assert_eq!(Look::new(b"glTF").words(), None);
        let deep = "[".repeat(100_000);
        assert_eq!(Look::new(&glb(&deep)).words(), None);
        for bad in [&b"glTF"[..], b"PK", &glb("{}")[..20]] {
            assert_eq!(Look::read(bad), None);
        }
    }
}
