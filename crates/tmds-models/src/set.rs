//! A model with the files it is loaded with.

use tmds_core::nsbmd::{Nsbmd, bind};

use crate::adapter::ModelFiles;

/// A model and the files of its game load context.
pub struct LoadedSet {
    /// Game path (or file name for a dropped file).
    pub name: String,
    pub file: Nsbmd,
    pub context: Vec<(String, Nsbmd)>,
    /// Context models that could not be loaded, with the reason.
    pub missing: Vec<String>,
}

impl LoadedSet {
    pub fn files(&self) -> ModelFiles<'_> {
        ModelFiles {
            name: &self.name,
            file: &self.file,
            context: &self.context,
        }
    }
}

/// Parses a model and loads its context (`bind::game_load_context`) through `read` (game path → bytes).
pub fn load_set(
    name: &str,
    bytes: &[u8],
    read: impl Fn(&str) -> Option<Vec<u8>>,
) -> Result<LoadedSet, String> {
    let file = Nsbmd::parse(bytes).map_err(|e| e.to_string())?;
    let mut context = Vec::new();
    let mut missing = Vec::new();
    for n in bind::game_load_context(name) {
        let p = format!("graphics/{n}.nsbmd");
        match read(&p) {
            Some(b) => match Nsbmd::parse(&b) {
                Ok(f) => context.push((n, f)),
                Err(e) => missing.push(format!("{p}: {e}")),
            },
            None => missing.push(format!("{p}: not in the source")),
        }
    }
    Ok(LoadedSet {
        name: name.to_owned(),
        file,
        context,
        missing,
    })
}
