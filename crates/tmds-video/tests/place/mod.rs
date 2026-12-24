//! What the tests with Windows' encoder share: a folder of their own, and the made-up film in it.

// Not every user needs all of it.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use tmds_video::media_foundation::MediaFoundation;
use tmds_video::{Film, IfThere, Quality, Ratio, Settings};

use super::made_up::{Beeper, Painter};

/// An empty folder, gone afterwards.
pub struct Place(pub PathBuf);

impl Place {
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tmds-video-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    /// Once the threads are done that write and remove them.
    pub fn files(&self) -> Vec<String> {
        assert!(tmds_video::beside::wait_for_all(
            std::time::Duration::from_secs(60)
        ));
        let all = std::fs::read_dir(&self.0).expect("the folder");
        let name = |f: std::io::Result<std::fs::DirEntry>| {
            f.expect("a file")
                .file_name()
                .to_string_lossy()
                .into_owned()
        };
        let mut all: Vec<String> = all.map(name).collect();
        all.sort();
        all
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn settings(size: (u32, u32), rate: u32, steps: std::ops::Range<i64>) -> Settings {
    Settings {
        size,
        rate: Ratio { num: rate, den: 1 },
        quality: Quality::Good,
        from_step: steps.start,
        to_step: steps.end,
        speed: Ratio::ONE,
        sound: true,
    }
}

pub fn film(s: &Settings, to: &Path, if_there: IfThere) -> Film<Painter, Beeper, MediaFoundation> {
    let encoder = MediaFoundation::new(s, to, if_there).expect("an encoder");
    let sound = s.sound.then(|| Beeper { clock: s.clock() });
    Film::new(s, Painter::new(s.size), sound, encoder, None).expect("a film")
}
