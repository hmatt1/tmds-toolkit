//! The game's fade from and to white over all of a frame, its race display as well (`docs/formats/race-display.md` 7). When and how white is the
//! session's to say (`State::over`).

use tmds_render::RgbaTexture;

use super::held_over::{PictureDraw, PictureId};

/// After the race display's.
pub const WHITE: PictureId = PictureId(5);
/// Pixels of one step on the picture that holds all of them.
const STEP: u32 = 4;
const STEPS: u32 = 16;

/// The sixteen steps side by side, each so many sixteenths opaque, as the DS mixes them.
pub fn steps() -> RgbaTexture {
    let row = (1..=STEPS).flat_map(|k| {
        let alpha = (k * 255 + STEPS / 2) / STEPS;
        std::iter::repeat_n([255, 255, 255, alpha as u8], STEP as usize)
    });
    let row: Vec<u8> = row.flatten().collect();
    RgbaTexture {
        name: "white".into(),
        width: STEP * STEPS,
        height: STEP,
        rgba: row.repeat(STEP as usize),
    }
}

/// So many sixteenths white over everything; `None` for none.
pub fn draw(white: u8) -> Option<PictureDraw> {
    let step = u32::from(white).min(STEPS).checked_sub(1)?;
    Some(PictureDraw {
        id: WHITE,
        part: Some([step * STEP, 0, STEP, STEP]),
        at: [0, 0],
        room: [0.5, 0.5],
        fills: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_step_is_white() {
        let t = steps();
        assert_eq!((t.width, t.height, t.rgba.len()), (64, 4, 64 * 4 * 4));
        assert_eq!(t.rgba[..4], [255, 255, 255, 16]);
        assert_eq!(t.rgba[t.rgba.len() - 4..], [255; 4]);
    }
}
