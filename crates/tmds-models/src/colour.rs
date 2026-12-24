//! Colours at the corners of a model. The DS multiplies colours as they are shown. glTF wants the ones of the corners as amounts
//! of light (linear), while pictures stay as they are shown (sRGB).

use tmds_render::Rgb5;
use tmds_render::formula::expand6;

/// A DS colour as the amounts of light that glTF wants, 65535 being all of it.
#[must_use]
pub fn to_linear(c: Rgb5) -> [u16; 3] {
    c.to_array().map(|v| {
        // As the renderer shows it: 6 bits of 63.
        let shown = f32::from(expand6(v)) / 63.0;
        let light = if shown <= 0.040_45 {
            shown / 12.92
        } else {
            ((shown + 0.055) / 1.055).powf(2.4)
        };
        (light * 65535.0).round() as u16
    })
}

/// The DS colour nearest to amounts of light. [`to_linear`] and back is the same colour.
#[must_use]
pub fn from_linear(c: [u16; 3]) -> Rgb5 {
    let [r, g, b] = c.map(|v| {
        let light = f32::from(v) / 65535.0;
        let shown = if light <= 0.003_130_8 {
            light * 12.92
        } else {
            1.055 * light.powf(1.0 / 2.4) - 0.055
        };
        // `expand6` leaves out 1: 0, 3, 5, ... 63.
        ((shown * 63.0 - 1.0) / 2.0).round().clamp(0.0, 31.0) as u8
    });
    Rgb5::new(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_survives() {
        for v in 0..32 {
            let c = Rgb5::new(v, 31 - v, v / 2);
            assert_eq!(from_linear(to_linear(c)), c);
        }
        assert_eq!(to_linear(Rgb5::WHITE), [65535; 3]);
        assert_eq!(to_linear(Rgb5::BLACK), [0; 3]);
    }

    /// Other programs multiply light, the DS multiplies what is shown. How far apart that is at most (models.md 4).
    #[test]
    fn the_other_way_to_multiply_is_a_little_darker() {
        let light = |s: f32| {
            if s <= 0.040_45 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        let shown = |l: f32| {
            if l <= 0.003_130_8 {
                l * 12.92
            } else {
                1.055 * l.powf(1.0 / 2.4) - 0.055
            }
        };
        let (mut darker, mut brighter) = (0.0f32, 0.0f32);
        for t in 0..=63 {
            for v in 0..=63 {
                let (t, v) = (t as f32 / 63.0, v as f32 / 63.0);
                let d = shown(light(t) * light(v)) - t * v;
                darker = darker.max(-d);
                brighter = brighter.max(d);
            }
        }
        println!("darker by {darker}, brighter by {brighter}");
        assert!(darker < 0.03 && brighter < 0.001);
    }
}
