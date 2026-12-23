//! The lines that a picture holds on the GPU, each under a name. Whose they are and what they mean it does not know; for the ghosts' that is
//! in `ghost_lines.rs`.

use std::collections::BTreeMap;

use tmds_render::{GpuOverlay, LineOverlay, OverlayDraw, Renderer};

/// Names a line for as long as it is held. Whoever puts it there chooses the number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LineId(pub u64);

/// A line in a frame.
#[derive(Clone, Copy, Debug)]
pub struct LineDraw {
    pub id: LineId,
    /// Not hidden by what is in front of it.
    pub through: bool,
}

#[derive(Default)]
pub struct HeldLines {
    held: BTreeMap<LineId, GpuOverlay>,
    /// Why they cannot be shown.
    pub error: Option<String>,
    failed: bool,
}

impl HeldLines {
    /// Holds a line from now on, in place of the one that had this name.
    pub fn put(&mut self, renderer: &mut Renderer, id: LineId, line: &LineOverlay) {
        match renderer.upload_overlay(line) {
            Ok(g) => {
                self.held.insert(id, g);
            }
            Err(e) => self.fail(&e.to_string()),
        }
    }

    pub fn holds(&self, id: LineId) -> bool {
        self.held.contains_key(&id)
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// Lets go of all others.
    pub fn keep(&mut self, wanted: impl Fn(LineId) -> bool) {
        self.held.retain(|id, _| wanted(*id));
    }

    /// Lets go of all of them. Whatever went wrong with them is forgotten.
    pub fn clear(&mut self) {
        self.held.clear();
        self.error = None;
    }

    fn fail(&mut self, error: &str) {
        self.held.clear();
        self.error = Some(format!("The driven lines cannot be shown: {error}"));
        self.failed = true;
    }

    /// Lets go of all of them if one turned out not to fit. Whether one has.
    pub fn drop_failed(&mut self) -> bool {
        let error = self.held.values().find_map(|g| g.work().error());
        if let Some(e) = &error {
            self.fail(e);
        }
        error.is_some()
    }

    /// Whether they have failed since the last call.
    pub fn take_failed(&mut self) -> bool {
        std::mem::take(&mut self.failed)
    }

    /// Those of a frame that are there. All are in the world's space, so however many they are, they take one place among the renderer's
    /// matrices.
    pub fn draws<'a>(&'a self, lines: &'a [LineDraw]) -> impl Iterator<Item = OverlayDraw<'a>> {
        lines.iter().filter_map(|l| {
            Some(OverlayDraw {
                depth_test: !l.through,
                ..OverlayDraw::new(self.held.get(&l.id)?)
            })
        })
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn len(&self) -> usize {
        self.held.len()
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn get(&self, id: LineId) -> Option<&GpuOverlay> {
        self.held.get(&id)
    }
}
