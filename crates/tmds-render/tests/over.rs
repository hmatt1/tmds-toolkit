//! Headless pictures over a frame (made up, no ROM data): in the DS's pixels at any size, only their own part, and nothing where they are
//! transparent. Skipped with a loud message when the machine has no GPU adapter (fails instead with `TMDS_REQUIRE_GPU=1`). Native only.
#![cfg(not(target_arch = "wasm32"))]

mod common;

use common::gpu;
use tmds_render::over::limits;
use tmds_render::{
    Camera, OverDraw, OverFit, RenderError, RenderModel, Renderer, RgbaImage, RgbaTexture, presets,
};

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
/// Its colour must not be seen anywhere.
const NONE: [u8; 4] = [255, 0, 255, 0];

/// Two rows of three: red, nothing, blue; blue, red, nothing.
fn picture() -> RgbaTexture {
    RgbaTexture {
        name: "made up".into(),
        width: 3,
        height: 2,
        rgba: [RED, NONE, BLUE, BLUE, RED, NONE].concat(),
    }
}

/// An empty frame of this size with the picture at (100, 50) of the DS screen.
fn draw(r: &mut Renderer, size: [u32; 2], part: Option<[u32; 4]>) -> (RgbaImage, [u8; 4]) {
    let target = r.create_target(size[0], size[1]).expect("target");
    let empty = r.upload(&RenderModel::default()).expect("empty model");
    let scene = presets::neutral(Camera::default());
    r.render(&target, &empty, &scene).expect("render");
    let ground = pollster::block_on(r.read_rgba(&target)).expect("readback");
    let image = r.upload_texture(&picture()).expect("upload");
    let mut d = OverDraw::new(&image, [100, 50]);
    d.part = part.unwrap_or(d.part);
    r.draw_over(&target, &[d]).expect("draws");
    assert_eq!(r.take_error(), None);
    assert_eq!(target.frame().error(), None);
    let after = pollster::block_on(r.read_rgba(&target)).expect("readback");
    (after, ground.pixel(0, 0).expect("a pixel"))
}

/// A frame that is drawn with fewer pixels than it is shown with: what lies over it is the same to the last pixel, and the frame reaches every edge.
#[test]
fn what_lies_over_a_smaller_frame_keeps_its_pixels() {
    let Some(shared) = gpu("what_lies_over_a_smaller_frame_keeps_its_pixels") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let shown = [780, 585];
    let (all, ground) = draw(&mut r, shown, None);
    let empty = r.upload(&RenderModel::default()).expect("empty model");
    let image = r.upload_texture(&picture()).expect("upload");
    let over = OverDraw::new(&image, [100, 50]);
    let scene = presets::neutral(Camera::default());
    for size in [[585, 439], [390, 293], [1, 1], shown] {
        let target = r.create_target_shown(size, shown).expect("target");
        assert_eq!([target.width(), target.height()], size);
        assert_eq!(target.shown_size(), shown);
        r.render(&target, &empty, &scene).expect("render");
        // Without anything over it as well, and not on top of the last one.
        r.draw_over(&target, &[over]).expect("draws");
        r.draw_over(&target, &[]).expect("nothing over it");
        let bare = pollster::block_on(r.read_rgba(&target)).expect("readback");
        if size != shown {
            assert!(bare.is_uniform(), "{size:?}");
            assert_eq!(bare.pixel(0, 0), Some(ground), "{size:?}");
        }
        r.render(&target, &empty, &scene).expect("render");
        r.draw_over(&target, &[over]).expect("draws");
        assert_eq!((r.take_error(), target.frame().error()), (None, None));
        let now = pollster::block_on(r.read_rgba(&target)).expect("readback");
        assert_eq!([now.width, now.height], shown);
        assert!(now.rgba == all.rgba, "{size:?}: another picture");
    }
    let e = r.create_target_shown([10, 10], [0, 10]);
    assert!(matches!(e, Err(RenderError::TargetSize { .. })));
}

/// The colour in the middle of a pixel of the DS screen.
fn at(image: &RgbaImage, x: f32, y: f32) -> [u8; 4] {
    let f = OverFit::new([image.width, image.height], [0.5, 0.5]);
    let px = f.left + (x + 0.5) * f.scale;
    let py = f.top + (y + 0.5) * f.scale;
    image.pixel(px as u32, py as u32).expect("in the frame")
}

#[test]
fn a_picture_has_the_dss_pixels_at_any_size() {
    let Some(shared) = gpu("a_picture_has_the_dss_pixels_at_any_size") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    for size in [[256, 192], [768, 576], [1164, 617], [390, 844], [900, 420]] {
        let (image, ground) = draw(&mut r, size, None);
        let scale = OverFit::new(size, [0.5, 0.5]).scale;
        let rows = [[RED, ground, BLUE], [BLUE, RED, ground]];
        for (y, row) in rows.iter().enumerate() {
            for (x, want) in row.iter().enumerate() {
                let is = at(&image, 100.0 + x as f32, 50.0 + y as f32);
                // Below twice the size a pixel of the DS may have none of the frame for itself.
                let off = is.iter().zip(want).map(|(a, b)| a.abs_diff(*b)).max();
                let allowed = if scale < 2.0 { 100 } else { 0 };
                assert!(off <= Some(allowed), "{size:?} {x} {y}: {is:?}");
            }
        }
        // Around it nothing has changed.
        for (x, y) in [(98.0, 50.0), (104.0, 51.0), (101.0, 48.0), (101.0, 53.0)] {
            assert_eq!(at(&image, x, y), ground, "{size:?} {x} {y}");
        }
        // Nowhere the transparent pixels' colour, also not on their sides.
        let px = image.rgba.as_chunks::<4>().0;
        let f = OverFit::new(size, [0.5, 0.5]);
        let touched = px.iter().filter(|p| **p != ground).count() as f32;
        let whole = 4.0 * f.scale * f.scale;
        // A rim of a pixel of the frame around each at most.
        assert!(touched >= whole * 0.9, "{size:?}: {touched} of {whole}");
        assert!(
            touched <= 4.0 * (f.scale + 2.0).powi(2),
            "{size:?}: {touched}"
        );
        if f.scale.fract() == 0.0 {
            let clean = |p: &&[u8; 4]| ![RED, BLUE, ground].contains(*p);
            assert_eq!(
                px.iter().filter(clean).count(),
                0,
                "{size:?}: no colour in between"
            );
        }
    }
}

#[test]
fn a_part_of_a_picture_is_only_that_part() {
    let Some(shared) = gpu("a_part_of_a_picture_is_only_that_part") else {
        return;
    };
    let mut r = Renderer::new(&shared.device, &shared.queue);
    let (image, ground) = draw(&mut r, [640, 480], Some([1, 1, 1, 1]));
    assert_eq!(at(&image, 100.0, 50.0), RED);
    for (x, y) in [(99.0, 50.0), (101.0, 50.0), (100.0, 49.0), (100.0, 51.0)] {
        assert_eq!(at(&image, x, y), ground, "{x} {y}");
    }
    // None at all is no work, and too many are refused.
    let target = r.create_target(64, 64).expect("target");
    r.draw_over(&target, &[]).expect("nothing to do");
    let image = r.upload_texture(&picture()).expect("upload");
    let many = vec![OverDraw::new(&image, [0, 0]); limits::MAX_OVER_DRAWS + 1];
    let e = r.draw_over(&target, &many);
    assert!(matches!(e, Err(RenderError::TooLarge { .. })), "{e:?}");
    // More than there was room for at first.
    r.draw_over(&target, &many[1..]).expect("draws");
    assert_eq!(r.take_error(), None);
}
