//! The container: a `.glb` is a short header, a description in JSON, and one block of bytes that the description points into by
//! "views" (stretches of bytes) and "accessors" (numbers in a view).

use std::collections::HashMap;

use serde_json::{Value, json};

pub const MAGIC: [u8; 4] = *b"glTF";
pub const JSON: [u8; 4] = *b"JSON";
pub const BIN: [u8; 4] = *b"BIN\0";

/// glTF's numbers for what an accessor holds.
pub const U16: u32 = 5123;
pub const U32: u32 = 5125;
pub const F32: u32 = 5126;
/// What a view is for.
const CORNERS: u32 = 34962;
const INDICES: u32 = 34963;

/// The block of bytes while it grows, and what points into it.
#[derive(Default)]
pub struct Bin {
    bytes: Vec<u8>,
    pub views: Vec<Value>,
    pub accessors: Vec<Value>,
    /// The views by their length and check value, to find the same bytes again: a block that is turned differs only in its colours.
    known: HashMap<(usize, u32, bool), Vec<(usize, usize)>>,
}

impl Bin {
    /// Of numbers, the accessor that is there already with the same bytes.
    fn numbers(
        &mut self,
        bytes: &[u8],
        target: u32,
        describe: impl FnOnce(usize) -> Value,
    ) -> usize {
        let key = (bytes.len(), crc32fast::hash(bytes), target == INDICES);
        let found = self.known.get(&key).into_iter().flatten();
        let at = |(at, _): &&(usize, usize)| self.bytes[*at..*at + bytes.len()] == *bytes;
        let new = found.into_iter().find(at).map(|(_, view)| *view);
        let view = new.unwrap_or_else(|| {
            let view = self.view(bytes, Some(target));
            let begins = self.bytes.len() - bytes.len();
            self.known.entry(key).or_default().push((begins, view));
            view
        });
        let accessor = describe(view);
        let known = self
            .accessors
            .iter()
            .rposition(|a| new.is_some() && *a == accessor);
        known.unwrap_or_else(|| {
            self.accessors.push(accessor);
            self.accessors.len() - 1
        })
    }

    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        // Every number has to begin at a multiple of its size.
        pad(&mut self.bytes, 0);
        let mut v = json!({"buffer": 0, "byteOffset": self.bytes.len(), "byteLength": bytes.len()});
        if let Some(t) = target {
            v["target"] = t.into();
        }
        self.bytes.extend_from_slice(bytes);
        self.views.push(v);
        self.views.len() - 1
    }

    /// A file inside the file. The view.
    pub fn file(&mut self, bytes: &[u8]) -> usize {
        self.view(bytes, None)
    }

    /// One set of numbers for each corner. With `range`, its smallest and largest are written down, too, which glTF asks for with
    /// places. The accessor.
    pub fn floats<const N: usize>(&mut self, all: &[[f32; N]], range: bool) -> usize {
        let bytes: Vec<u8> = all.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        let ends = |start: f32, pick: fn(f32, f32) -> f32| -> Vec<f32> {
            (0..N)
                .map(|k| all.iter().map(|v| v[k]).fold(start, pick))
                .collect()
        };
        self.numbers(&bytes, CORNERS, |view| {
            let mut a = json!({
                "bufferView": view, "componentType": F32, "count": all.len(), "type": format!("VEC{N}"),
            });
            if range {
                a["min"] = ends(f32::INFINITY, f32::min).into();
                a["max"] = ends(f32::NEG_INFINITY, f32::max).into();
            }
            a
        })
    }

    /// One colour for each corner, as light. The accessor.
    pub fn colours(&mut self, all: &[[u16; 3]]) -> usize {
        // With a fourth number, since each colour has to begin at a multiple of 4 bytes.
        let bytes: Vec<u8> = all
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], u16::MAX])
            .flat_map(u16::to_le_bytes)
            .collect();
        self.numbers(&bytes, CORNERS, |view| {
            json!({
                "bufferView": view, "componentType": U16, "normalized": true, "count": all.len(), "type": "VEC4",
            })
        })
    }

    /// Which corners the triangles have, of `corners` in all. The accessor.
    pub fn indices(&mut self, all: &[u32], corners: usize) -> usize {
        // The highest number of a size must not be used.
        let small = corners < usize::from(u16::MAX);
        let bytes: Vec<u8> = if small {
            all.iter().flat_map(|&i| (i as u16).to_le_bytes()).collect()
        } else {
            all.iter().flat_map(|i| i.to_le_bytes()).collect()
        };
        self.numbers(&bytes, INDICES, |view| {
            let size = if small { U16 } else { U32 };
            json!({"bufferView": view, "componentType": size, "count": all.len(), "type": "SCALAR"})
        })
    }

    /// The whole file. `None` if it is too large for the format (4 GiB).
    pub fn finish(mut self, mut description: Value) -> Option<Vec<u8>> {
        pad(&mut self.bytes, 0);
        description["bufferViews"] = self.views.into();
        description["accessors"] = self.accessors.into();
        description["buffers"] = json!([{"byteLength": self.bytes.len()}]);
        let mut text = description.to_string().into_bytes();
        pad(&mut text, b' ');
        let total = 12 + 8 + text.len() + 8 + self.bytes.len();
        let mut out = Vec::with_capacity(total);
        out.extend(MAGIC);
        out.extend(2u32.to_le_bytes());
        out.extend(u32::try_from(total).ok()?.to_le_bytes());
        for (kind, data) in [(JSON, text), (BIN, self.bytes)] {
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(kind);
            out.extend(data);
        }
        Some(out)
    }
}

fn pad(bytes: &mut Vec<u8>, with: u8) {
    bytes.resize(bytes.len().next_multiple_of(4), with);
}
