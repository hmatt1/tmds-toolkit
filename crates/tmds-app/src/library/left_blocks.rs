//! Changed blocks that were not stored when a browser's tab went, and how they are written down for the next visit. As with tracks ([`super::left_tracks`]), but their files are
//! no text.

use serde::{Deserialize, Serialize};
use tmds_session::own_blocks::LeftBlock;
use tmds_session::{from_base64, to_base64};

use super::index::Meant;
use super::left_tracks::Left;

/// The form of the text. One of a newer version is left alone.
const FORM: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Text {
    form: u32,
    blocks: Vec<One>,
}

#[derive(Serialize, Deserialize)]
struct One {
    base: Option<Meant>,
    file: Option<String>,
    /// Its name, and the recipe, which is text itself.
    now: Option<(String, String)>,
}

impl Left for LeftBlock {
    const PLACE: &'static str = "tmds-toolkit.blocks.";

    fn to_text(all: &[Self]) -> String {
        let one = |b: &Self| One {
            base: b.item.clone(),
            file: b.file.as_deref().map(to_base64),
            now: b.now.as_ref().map(|(name, recipe)| {
                let recipe = String::from_utf8_lossy(recipe).into_owned();
                (name.clone(), recipe)
            }),
        };
        let text = Text {
            form: FORM,
            blocks: all.iter().map(one).collect(),
        };
        serde_json::to_string(&text).unwrap_or_default()
    }

    fn from_text(text: &str) -> Option<Vec<Self>> {
        let text: Text = serde_json::from_str(text).ok()?;
        let one = |o: One| {
            Some(Self {
                item: o.base,
                file: match o.file {
                    Some(f) => Some(from_base64(&f)?),
                    None => None,
                },
                now: o.now.map(|(name, recipe)| (name, recipe.into_bytes())),
            })
        };
        if text.form != FORM {
            return None;
        }
        text.blocks.into_iter().map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_is_read_again() {
        let all = vec![
            LeftBlock {
                item: Some(("bf4".into(), "ab".repeat(20))),
                file: Some(vec![0, 255, 80, 75]),
                now: Some(("\u{e4}h \"x\"".into(), b"{ \"version\": 1 }\n".to_vec())),
            },
            LeftBlock {
                item: None,
                file: None,
                now: Some(("New".into(), b"{}".to_vec())),
            },
            LeftBlock {
                item: None,
                file: Some(vec![1]),
                now: None,
            },
        ];
        let text = LeftBlock::to_text(&all);
        assert_eq!(LeftBlock::from_text(&text), Some(all));
        for bad in [
            "",
            "[]",
            "{\"form\":2,\"blocks\":[]}",
            "{\"form\":1,\"blocks\":[{\"base\":null,\"file\":\"!\",\"now\":null}]}",
        ] {
            assert_eq!(LeftBlock::from_text(bad), None, "{bad}");
        }
    }
}
