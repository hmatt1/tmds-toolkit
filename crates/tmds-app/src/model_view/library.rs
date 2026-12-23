//! The game's files by the names the game has for them, and a model with the files it is loaded with. No UI: pictures that are drawn
//! without a window need this, too.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use tmds_core::nsbmd::{Nsbmd, bind};

use super::adapter::ModelFiles;
use crate::data_source::DataSource;

/// The game's name of an entry: `vfs/graphics/Cars/...` → `graphics/cars/...` (the VFS index is lower case).
pub fn game_path(entry_path: &str) -> String {
    entry_path
        .strip_prefix("vfs/")
        .unwrap_or(entry_path)
        .replace('\\', "/")
        .to_ascii_lowercase()
}

/// Case-insensitive access to the source's game files by game path.
#[derive(Clone)]
pub struct Library {
    source: Option<Rc<dyn DataSource>>,
    index: Rc<LibraryIndex>,
}

struct LibraryIndex {
    /// Game path → entry path.
    by_game_path: HashMap<String, String>,
    /// Model files (game paths, sorted).
    models: Vec<String>,
}

/// The last source's index, kept while the source lives.
type CachedIndex = Option<(Weak<dyn DataSource>, Rc<LibraryIndex>)>;

thread_local! {
    static LIBRARY: RefCell<CachedIndex> = const { RefCell::new(None) };
}

impl Library {
    /// The library of a source; the index is built once per source and shared by later viewers.
    pub fn new(source: Option<Rc<dyn DataSource>>) -> Self {
        let Some(src) = source else {
            return Self {
                source: None,
                index: Rc::new(LibraryIndex {
                    by_game_path: HashMap::new(),
                    models: Vec::new(),
                }),
            };
        };
        let index = LIBRARY.with(|l| {
            let mut l = l.borrow_mut();
            if let Some((weak, index)) = l.as_ref()
                && weak.upgrade().is_some_and(|s| Rc::ptr_eq(&s, &src))
            {
                return Rc::clone(index);
            }
            let index = Rc::new(Self::build(src.as_ref()));
            *l = Some((Rc::downgrade(&src), Rc::clone(&index)));
            index
        });
        Self {
            source: Some(src),
            index,
        }
    }

    fn build(src: &dyn DataSource) -> LibraryIndex {
        let mut by_game_path = HashMap::new();
        for e in src.entries() {
            if e.path.starts_with("vfs/") {
                by_game_path.insert(game_path(&e.path), e.path.clone());
            }
        }
        let mut models: Vec<String> = by_game_path
            .keys()
            .filter(|p| p.ends_with(".nsbmd"))
            .cloned()
            .collect();
        models.sort();
        LibraryIndex {
            by_game_path,
            models,
        }
    }

    /// The bytes of a game file (`graphics/tracks/sta/texturebatch.nsbmd`).
    pub fn read(&self, game_path: &str) -> Option<Vec<u8>> {
        let entry = self
            .index
            .by_game_path
            .get(&game_path.to_ascii_lowercase())?;
        self.source
            .as_ref()?
            .read(entry)
            .ok()
            .map(std::borrow::Cow::into_owned)
    }

    pub fn has_source(&self) -> bool {
        self.source.is_some()
    }

    /// Every model file (game paths, sorted).
    pub fn model_paths(&self) -> &[String] {
        &self.index.models
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_source::LoadedFile;

    #[test]
    fn library_index_is_built_once_per_source() {
        // B12: a second viewer on the same source reuses the index.
        let src: Rc<dyn DataSource> =
            Rc::new(LoadedFile::new("a.nsbmd".into(), vec![0; 4], "00".into()));
        let a = Library::new(Some(Rc::clone(&src)));
        let b = Library::new(Some(Rc::clone(&src)));
        assert!(Rc::ptr_eq(&a.index, &b.index));
        let other: Rc<dyn DataSource> =
            Rc::new(LoadedFile::new("b.nsbmd".into(), vec![0; 4], "00".into()));
        let c = Library::new(Some(other));
        assert!(!Rc::ptr_eq(&a.index, &c.index));
    }
}
