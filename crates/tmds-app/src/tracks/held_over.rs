//! The pictures over the frame that a picture holds on the GPU, each under a name: signs, digits, whatever the game draws in two dimensions. What
//! they mean it does not know; that is in `over.rs`.

use std::collections::BTreeMap;

use tmds_render::{GpuImage, OverDraw, Renderer, RgbaTexture};

/// Names a picture for as long as it is held. Whoever puts it there chooses the number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PictureId(pub u32);

/// A picture in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureDraw {
    pub id: PictureId,
    /// Which part of it, in its pixels: left, top, width, height. `None`: all.
    pub part: Option<[u32; 4]>,
    /// The upper left corner of that, in pixels of a DS screen.
    pub at: [i32; 2],
    /// Where that screen lies in a frame of another shape: see [`tmds_render::OverFit::new`].
    pub room: [f32; 2],
    /// See [`OverDraw::fills`].
    pub fills: bool,
}

#[derive(Default)]
pub struct HeldOver {
    held: BTreeMap<PictureId, GpuImage>,
    /// Why they cannot be shown.
    pub error: Option<String>,
}

impl HeldOver {
    /// Holds a picture from now on, in place of the one that had this name.
    pub fn put(&mut self, renderer: &mut Renderer, id: PictureId, image: &RgbaTexture) {
        match renderer.upload_texture(image) {
            Ok(g) => {
                self.held.insert(id, g);
            }
            Err(e) => self.fail(&e.to_string()),
        }
    }

    fn fail(&mut self, error: &str) {
        self.held.clear();
        self.error = Some(format!("The game's signs cannot be shown: {error}"));
    }

    /// Lets go of all of them if one turned out not to fit. Whether one has.
    pub fn drop_failed(&mut self) -> bool {
        let error = self.held.values().find_map(|g| g.work().error());
        if let Some(e) = &error {
            self.fail(e);
        }
        error.is_some()
    }

    /// Those of a frame that are there, the last one on top.
    pub fn draws(&self, all: &[PictureDraw]) -> Vec<OverDraw<'_>> {
        let one = |d: &PictureDraw| {
            let all = OverDraw::new(self.held.get(&d.id)?, d.at);
            Some(OverDraw {
                room: d.room,
                fills: d.fills,
                part: d.part.unwrap_or(all.part),
                ..all
            })
        };
        all.iter().filter_map(one).collect()
    }
}
