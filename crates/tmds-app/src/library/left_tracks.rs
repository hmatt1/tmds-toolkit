//! Tracks that were not stored when their game was closed, or when a browser's tab went, and how they are written down for the next visit.

use serde::{Deserialize, Serialize};
use tmds_session::build::MAX_TRACK_FILE;

use super::index::Meant;

/// The form of the text. One of a newer version is left alone.
const FORM: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftTrack {
    /// Its thing in the library, with the bytes that it was built on.
    pub base: Option<Meant>,
    pub bytes: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Text {
    form: u32,
    tracks: Vec<One>,
}

/// The file of a track is text itself.
#[derive(Serialize, Deserialize)]
struct One {
    base: Option<Meant>,
    file: String,
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn to_text(all: &[LeftTrack]) -> String {
    let one = |t: &LeftTrack| One {
        base: t.base.clone(),
        file: String::from_utf8_lossy(&t.bytes).into_owned(),
    };
    let text = Text {
        form: FORM,
        tracks: all.iter().map(one).collect(),
    };
    serde_json::to_string(&text).unwrap_or_default()
}

/// `None`: it is not ours, or of a newer version. Whether each is a track is seen when it is opened.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn from_text(text: &str) -> Option<Vec<LeftTrack>> {
    let text: Text = serde_json::from_str(text).ok()?;
    let one = |o: One| LeftTrack {
        base: o.base,
        bytes: o.file.into_bytes(),
    };
    let is_short = |t: &LeftTrack| t.bytes.len() <= MAX_TRACK_FILE;
    let all = text.tracks.into_iter().map(one).filter(is_short);
    (text.form == FORM).then(|| all.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_is_read_again() {
        let all = vec![
            LeftTrack {
                base: Some(("tf4".into(), "ab".repeat(20))),
                bytes: "{\"name\":\"\u{e4}h \\\"x\\\"\"}".into(),
            },
            LeftTrack {
                base: None,
                bytes: b"{}".to_vec(),
            },
        ];
        assert_eq!(from_text(&to_text(&all)), Some(all));
        for bad in ["", "[]", "{\"form\":2,\"tracks\":[]}", "{\"form\":1}"] {
            assert_eq!(from_text(bad), None, "{bad}");
        }
    }
}
