//! The track editor's own small pictures of the blocks, for the list: one texture per environment, made once when its list
//! is shown and freed with the next one's or when the view is hidden.

use eframe::egui;
use tmds_core::graphics2d::{BlockIcons, Image};
use tmds_core::pieces::Environment;

/// Pixels, and points in the list.
pub const SIDE: usize = 32;
/// Pictures side by side in the texture: 16 rows of them hold every id.
const COLUMNS: usize = 16;

pub struct Icons {
    pub env: Environment,
    /// Which ids have a picture.
    has: [bool; 256],
    texture: Option<egui::TextureHandle>,
    /// Why there are none.
    pub error: Option<String>,
}

impl Icons {
    /// The pictures of `env`, or an empty set with the reason.
    pub fn new(ctx: &egui::Context, env: Environment, icons: Result<BlockIcons, String>) -> Self {
        let read = icons.and_then(|icons| sheet(|id| icons.icon(id).map_err(|e| e.to_string())));
        let (texture, has, error) = match read {
            Ok((image, has)) => {
                let options = egui::TextureOptions::NEAREST;
                let texture = ctx.load_texture("block pictures", image, options);
                (Some(texture), has, None)
            }
            Err(e) => (None, [false; 256], Some(e)),
        };
        Self {
            env,
            has,
            texture,
            error,
        }
    }

    /// The texture and where in it a block's picture is, if it has one.
    pub fn get(&self, id: u8) -> Option<(egui::TextureId, egui::Rect)> {
        let texture = self.texture.as_ref()?;
        let id = Some(usize::from(id)).filter(|i| self.has[*i])?;
        let cell = 1.0 / COLUMNS as f32;
        let at = egui::pos2((id % COLUMNS) as f32, (id / COLUMNS) as f32) * cell;
        Some((
            texture.id(),
            egui::Rect::from_min_size(at, egui::Vec2::splat(cell)),
        ))
    }
}

/// All pictures in one, each at the place of its id, and which ids have one.
fn sheet(
    icon: impl Fn(u8) -> Result<Option<Image>, String>,
) -> Result<(egui::ColorImage, [bool; 256]), String> {
    let side = COLUMNS * SIDE;
    let mut sheet = egui::ColorImage::filled([side, side], egui::Color32::TRANSPARENT);
    let mut has = [false; 256];
    for id in 0..=255u8 {
        let Some(image) = icon(id)? else { continue };
        has[usize::from(id)] = true;
        let (column, row) = (usize::from(id) % COLUMNS, usize::from(id) / COLUMNS);
        // Of another size than all of the ROM's: what fits, in the middle.
        let (w, h) = (image.width() as usize, image.height() as usize);
        let [left, top] = [w, h].map(|v| SIDE.saturating_sub(v) / 2);
        for y in 0..h.min(SIDE - top) {
            for x in 0..w.min(SIDE - left) {
                if let Some([r, g, b, 255]) = image.pixel(x as u32, y as u32) {
                    let at = (column * SIDE + left + x, row * SIDE + top + y);
                    sheet[at] = egui::Color32::from_rgb(r, g, b);
                }
            }
        }
    }
    Ok((sheet, has))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use tmds_core::graphics2d::{Characters, Depth, Palette, compose_tiles};

    /// A red picture of `side` tiles a side.
    fn picture(side: usize) -> Image {
        let chars = Characters::from_raw(Depth::Four, &vec![0x11; 32 * side * side], side as u16);
        let palette = Palette::from_raw(Depth::Four, &[0, 0, 0x1F, 0]).expect("a palette");
        compose_tiles(&chars.expect("tiles"), &palette, side, 0).expect("a picture")
    }

    /// The picture of a block is where the list looks for it.
    #[test]
    fn every_block_has_its_own_place() {
        let made = sheet(|id| {
            // One of the wrong size must not reach into the next one's place.
            Ok(match id {
                3 => Some(picture(4)),
                20 => Some(picture(5)),
                255 => Some(picture(1)),
                _ => None,
            })
        });
        let (image, has) = made.expect("pictures");
        let ctx = egui::Context::default();
        let icons = Icons {
            env: Environment::Desert,
            has,
            texture: Some(ctx.load_texture("t", image.clone(), egui::TextureOptions::NEAREST)),
            error: None,
        };
        let mut painted = 0;
        for id in 0..=255u8 {
            let Some((_, uv)) = icons.get(id) else {
                continue;
            };
            let side = image.resolution()[0] as f32;
            let [x0, y0] = [uv.min.x, uv.min.y].map(|v| (v * side) as usize);
            assert_eq!((uv.size() * side).x as usize, SIDE);
            let place = (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x0 + x, y0 + y)));
            let red = place.filter(|p| image[*p] == egui::Color32::RED).count();
            assert_eq!(red, if id == 255 { 8 * 8 } else { 32 * 32 }, "{id}");
            painted += red;
        }
        // Nothing anywhere else.
        let all = image.pixels().iter().filter(|p| p.a() > 0).count();
        assert_eq!((painted, all), (2 * 32 * 32 + 8 * 8, painted));
        assert!(icons.get(4).is_none());
    }

    #[test]
    fn files_that_cannot_be_read_leave_none() {
        let ctx = egui::Context::default();
        let icons = Icons::new(&ctx, Environment::Rally, Err("broken".into()));
        assert_eq!(icons.error.as_deref(), Some("broken"));
        assert!((0..=255).all(|id| icons.get(id).is_none()));
    }
}
