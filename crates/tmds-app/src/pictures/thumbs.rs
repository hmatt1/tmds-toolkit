//! The list's small pictures: made for the rows in view, a few per frame, and only so many kept.

use std::collections::HashMap;

use eframe::egui;
use tmds_render::RgbaImage;
use web_time::{Duration, Instant};

use super::items::Item;

/// Time making small pictures may take per frame (at least one per frame).
const BUDGET: Duration = Duration::from_millis(8);
/// Kept at most, besides those in view. Each is at most [`MAX_SIZE`] pixels large: 100 KiB.
const MAX_KEPT: usize = 64;
/// Pixels of a small picture at most.
pub const MAX_SIZE: [u32; 2] = [136, 192];

struct Kept {
    /// `None`: it could not be made.
    texture: Option<egui::TextureHandle>,
    see_through: bool,
    used: u64,
}

#[derive(Default)]
pub struct Thumbs {
    kept: HashMap<Item, Kept>,
    frame: u64,
    wanted: Vec<Item>,
}

/// What there is of a small picture.
pub enum Thumb {
    Loading,
    /// The texture, its size, and whether one sees through it.
    Ready(egui::TextureId, egui::Vec2, bool),
    Failed,
}

impl Thumbs {
    /// A new frame, whose rows ask with [`Self::get`].
    pub fn begin(&mut self) {
        self.frame += 1;
        self.wanted.clear();
    }

    pub fn get(&mut self, item: Item) -> Thumb {
        let Some(k) = self.kept.get_mut(&item) else {
            self.wanted.push(item);
            return Thumb::Loading;
        };
        k.used = self.frame;
        match &k.texture {
            Some(t) => Thumb::Ready(t.id(), t.resolution_vec2(), k.see_through),
            None => Thumb::Failed,
        }
    }

    /// Makes what this frame's rows did not find, as long as there is time, and drops what was not seen for longest.
    pub fn load(
        &mut self,
        ctx: &egui::Context,
        mut make: impl FnMut(Item) -> Result<RgbaImage, String>,
    ) {
        if self.wanted.is_empty() {
            return;
        }
        let start = Instant::now();
        for (n, item) in std::mem::take(&mut self.wanted).into_iter().enumerate() {
            if n > 0 && start.elapsed() >= BUDGET {
                break;
            }
            let image = make(item).ok().map(|i| shrink(&i, MAX_SIZE));
            let alphas = image.iter().flat_map(|i| i.rgba.iter().skip(3).step_by(4));
            let see_through = alphas.into_iter().any(|a| *a < 255);
            let texture = image.filter(|i| i.width > 0 && i.height > 0).map(|i| {
                let size = [i.width as usize, i.height as usize];
                let image = egui::ColorImage::from_rgba_unmultiplied(size, &i.rgba);
                ctx.load_texture("small picture", image, egui::TextureOptions::LINEAR)
            });
            let used = self.frame;
            let kept = Kept {
                texture,
                see_through,
                used,
            };
            self.kept.insert(item, kept);
        }
        // The new ones are shown in the next frame, which asks for the rest.
        ctx.request_repaint();
        while self.kept.len() > MAX_KEPT {
            let oldest = self.kept.iter().min_by_key(|(_, k)| k.used);
            let Some((&item, k)) = oldest else { break };
            if k.used == self.frame {
                break;
            }
            self.kept.remove(&item);
        }
    }

    pub fn clear(&mut self) {
        self.kept.clear();
    }

    #[cfg(test)]
    pub fn count(&self) -> (usize, usize) {
        let failed = self.kept.values().filter(|k| k.texture.is_none()).count();
        (self.kept.len(), failed)
    }
}

/// The picture made small enough for `most`, each pixel the mean of those it stands for. A transparent pixel counts for its
/// alpha only.
fn shrink(image: &RgbaImage, most: [u32; 2]) -> RgbaImage {
    let (w, h) = (image.width, image.height);
    if w == 0 || h == 0 || (w <= most[0] && h <= most[1]) {
        return image.clone();
    }
    let ratio = (f64::from(most[0]) / f64::from(w)).min(f64::from(most[1]) / f64::from(h));
    let side = |v: u32| ((f64::from(v) * ratio).round() as u32).max(1);
    let (width, height) = (side(w), side(h));
    // The pixels that pixel `i` of `n` stands for, out of `of`.
    let span = |i: u32, n: u32, of: u32| {
        let at = |i: u32| u64::from(i) * u64::from(of);
        let n = u64::from(n);
        (at(i) / n) as u32..(at(i + 1).div_ceil(n) as u32).min(of)
    };
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let (mut sum, mut alpha, mut count) = ([0u32; 3], 0u32, 0u32);
            for sy in span(y, height, h) {
                for sx in span(x, width, w) {
                    let [r, g, b, a] = image.pixel(sx, sy).unwrap_or_default();
                    for (s, c) in sum.iter_mut().zip([r, g, b]) {
                        *s += u32::from(c) * u32::from(a);
                    }
                    alpha += u32::from(a);
                    count += 1;
                }
            }
            rgba.extend(sum.map(|s| (s / alpha.max(1)) as u8));
            rgba.push((alpha / count.max(1)) as u8);
        }
    }
    RgbaImage {
        width,
        height,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> RgbaImage {
        let rgba = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        RgbaImage {
            width,
            height,
            rgba: rgba.flat_map(|(x, y)| f(x, y)).collect(),
        }
    }

    #[test]
    fn small_pictures_are_means() {
        let stripes = image(256, 384, |x, _| {
            if x % 2 == 0 {
                [200, 0, 0, 255]
            } else {
                [100, 0, 0, 255]
            }
        });
        let s = shrink(&stripes, [128, 192]);
        assert_eq!((s.width, s.height), (128, 192));
        assert!(
            s.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [150, 0, 0, 255])
        );
        // What is transparent gives no colour.
        let half = image(256, 2, |x, _| {
            if x % 2 == 0 {
                [80, 80, 80, 255]
            } else {
                [0; 4]
            }
        });
        let s = shrink(&half, [128, 192]);
        assert_eq!(s.pixel(5, 0), Some([80, 80, 80, 127]));
        // Small ones and uneven ratios.
        let small = image(10, 10, |_, _| [1; 4]);
        assert_eq!(shrink(&small, [128, 192]), small);
        let s = shrink(&image(300, 1, |_, _| [9, 9, 9, 255]), [128, 192]);
        assert_eq!((s.width, s.height), (128, 1));
        assert!(s.rgba.as_chunks::<4>().0.iter().all(|p| p[0] == 9));
        assert_eq!(shrink(&image(0, 5, |_, _| [0; 4]), [1, 1]).width, 0);
    }

    /// Only so many are kept, but never fewer than are in view, or each frame would make them again.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_oldest_are_dropped() {
        let ctx = egui::Context::default();
        let mut t = Thumbs::default();
        let show = |t: &mut Thumbs, items: std::ops::Range<usize>| {
            for frame in 0.. {
                t.begin();
                let mut loading = false;
                for i in items.clone() {
                    loading |= matches!(t.get(Item::Image(i)), Thumb::Loading);
                }
                if !loading {
                    break;
                }
                assert!(frame < 1000, "never ready");
                t.load(&ctx, |_| Ok(image(2, 2, |_, _| [1; 4])));
            }
        };
        show(&mut t, 0..10);
        show(&mut t, 100..150);
        assert_eq!(t.count(), (60, 0));
        show(&mut t, 200..230);
        assert_eq!(t.count().0, MAX_KEPT);
        assert!(!t.kept.contains_key(&Item::Image(0)), "the oldest");
        assert!(t.kept.contains_key(&Item::Image(200)));
        show(&mut t, 300..400);
        assert_eq!(t.count().0, 100, "all in view stay");
        // One that cannot be made is not tried in every frame.
        t.begin();
        t.get(Item::Text);
        t.load(&ctx, |_| Err("broken".into()));
        t.begin();
        assert!(matches!(t.get(Item::Text), Thumb::Failed));
        assert!(t.wanted.is_empty());
        t.clear();
        assert_eq!(t.count(), (0, 0));
    }
}
