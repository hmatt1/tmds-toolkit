//! The lines that a picture holds on the GPU, each under a name. Whose they are and what they mean it does not know; for the ghosts' that is
//! in `ghost_lines.rs`. A line that knows its way up and its steps is drawn as a ribbon, in the look that somebody has given it last
//! ([`HeldLines::dress`]). Looks, colours and the clock need no other upload.

use std::cell::Cell;
use std::collections::BTreeMap;

use tmds_render::{GpuOverlay, LineOverlay, OverlayDraw, Renderer, RibbonLook, RibbonPoint};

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
    /// The step that the picture shows.
    clock: Cell<f32>,
    /// Grows whenever a line comes or goes.
    changes: u64,
    /// Why they cannot be shown.
    pub error: Option<String>,
    failed: bool,
}

impl HeldLines {
    /// Holds a line from now on, in place of the one that had this name.
    pub fn put(&mut self, renderer: &mut Renderer, id: LineId, line: &LineOverlay) {
        match renderer.upload_overlay(line) {
            Ok(line) => {
                self.held.insert(id, line);
                self.changes += 1;
            }
            Err(e) => self.fail(&e.to_string()),
        }
    }

    /// Holds a line from now on that has nothing yet and grows ([`HeldLines::grow`]), with room for its last `most` points.
    pub fn put_growing(&mut self, renderer: &mut Renderer, id: LineId, most: usize) {
        match renderer.growing_ribbon(most) {
            Ok(line) => {
                self.held.insert(id, line);
                self.changes += 1;
            }
            Err(e) => self.fail(&e.to_string()),
        }
    }

    /// See [`Renderer::grow`].
    pub fn grow(
        &mut self,
        renderer: &mut Renderer,
        id: LineId,
        anew: bool,
        points: impl Iterator<Item = RibbonPoint>,
    ) {
        if let Some(line) = self.held.get_mut(&id) {
            renderer.grow(line, anew, points);
        }
    }

    /// How a line looks from now on.
    pub fn dress(&self, id: LineId, look: RibbonLook) {
        if let Some(line) = self.held.get(&id) {
            line.set_look(look);
        }
    }

    /// What the colours of a line stand for, for the start and the end of each of its pieces.
    pub fn set_values(
        &self,
        renderer: &mut Renderer,
        id: LineId,
        values: impl ExactSizeIterator<Item = [f32; 2]>,
    ) {
        if let Some(line) = self.held.get(&id) {
            renderer.set_values(line, values);
        }
    }

    /// The step that the next picture shows, for lines of which only a part is seen.
    pub fn set_clock(&self, step: f32) {
        self.clock.set(step);
    }

    pub fn holds(&self, id: LineId) -> bool {
        self.held.contains_key(&id)
    }

    /// Another number: other lines are held.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// Lets go of all others.
    pub fn keep(&mut self, wanted: impl Fn(LineId) -> bool) {
        let before = self.held.len();
        self.held.retain(|id, _| wanted(*id));
        self.changes += u64::from(self.held.len() != before);
    }

    /// Lets go of all of them. Whatever went wrong with them is forgotten.
    pub fn clear(&mut self) {
        self.held.clear();
        self.changes += 1;
        self.error = None;
    }

    fn fail(&mut self, error: &str) {
        self.held.clear();
        self.changes += 1;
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
        let clock = self.clock.get();
        lines.iter().filter_map(move |l| {
            let line = self.held.get(&l.id)?;
            line.set_clock(clock);
            Some(OverlayDraw {
                depth_test: !l.through,
                ..OverlayDraw::new(line)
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
