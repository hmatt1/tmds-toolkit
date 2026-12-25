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

/// From how much light on a colour is 1, 2, 3 and so on. Worked out once with [`to_linear`]'s curve the other way round: a power is not the same to the last bit on all
/// computers, and one of these lies so near to a step that it would matter.
const FIRST: [u16; 31] = [
    162, 345, 610, 966, 1421, 1981, 2652, 3440, 4350, 5386, 6555, 7859, 9303, 10891, 12627, 14514,
    16556, 18757, 21120, 23648, 26344, 29212, 32253, 35472, 38871, 42452, 46219, 50174, 54320,
    58659, 63194,
];

/// The DS colour nearest to amounts of light. [`to_linear`] and back is the same colour.
#[must_use]
pub fn from_linear(c: [u16; 3]) -> Rgb5 {
    let [r, g, b] = c.map(|v| FIRST.partition_point(|f| *f <= v) as u8);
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

    /// The steps are those of the curve.
    #[test]
    fn colours_are_the_nearest_ones() {
        for v in 0..=u16::MAX {
            let light = f64::from(v) / 65535.0;
            let shown = if light <= 0.003_130_8 {
                light * 12.92
            } else {
                1.055 * light.powf(1.0 / 2.4) - 0.055
            };
            // `expand6` leaves out 1: 0, 3, 5, ... 63.
            let nearest = (shown * 63.0 - 1.0) / 2.0;
            let is = f64::from(from_linear([v; 3]).r);
            assert!(
                (is - nearest.max(0.0)).abs() <= 0.5 + 1e-5,
                "{v}: {is}, {nearest}"
            );
        }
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
