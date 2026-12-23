//! What the physics lab holds on the GPU for a picture: three layers of lines and triangles, made anew with every step or camera that is shown. They
//! are part of the picture, so a film has them, too.

use tmds_render::{GpuOverlay, LineOverlay, OverlayDraw, Renderer};

/// The layers, in the order they are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// The shapes around the car. They change only every few steps.
    Shapes,
    /// Hidden by what is before it.
    Behind,
    /// Over everything.
    Over,
}

#[derive(Default)]
pub struct HeldLab {
    layers: [Option<GpuOverlay>; 3],
    /// Why something cannot be shown.
    pub error: Option<String>,
}

impl HeldLab {
    /// Shows this in a layer from now on, or nothing.
    pub fn put(&mut self, renderer: &mut Renderer, layer: Layer, o: &LineOverlay) {
        let slot = &mut self.layers[layer as usize];
        if o.lines.is_empty() && o.filled.is_empty() {
            *slot = None;
            return;
        }
        match renderer.upload_overlay(o) {
            Ok(g) => *slot = Some(g),
            Err(e) => self.fail(&e.to_string()),
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn is_empty(&self) -> bool {
        self.layers.iter().all(Option::is_none)
    }

    fn fail(&mut self, error: &str) {
        self.layers = [None, None, None];
        self.error = Some(format!("The physics lab's lines cannot be shown: {error}"));
    }

    /// Lets go of all of it if something turned out not to fit. Whether something has.
    pub fn drop_failed(&mut self) -> bool {
        let error = self.layers.iter().flatten().find_map(|g| g.work().error());
        if let Some(e) = &error {
            self.fail(&e.to_string());
        }
        error.is_some()
    }

    pub fn draws(&self) -> impl Iterator<Item = OverlayDraw<'_>> {
        let over = self.layers.len() - 1;
        let all = self.layers.iter().enumerate();
        all.filter_map(move |(i, g)| {
            Some(OverlayDraw {
                depth_test: i != over,
                ..OverlayDraw::new(g.as_ref()?)
            })
        })
    }
}
