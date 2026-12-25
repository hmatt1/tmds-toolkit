//! From the picture's red, green and blue to what encoders take: brightness for every pixel, colour for every 2 x 2 (**NV12**).
//!
//! We do this ourselves and leave it to nobody: systems and browsers choose between two sets of factors (BT.601 and BT.709) by rules of their own, and a
//! film that is made with one and played with the other has other reds and greens. Here it is always BT.709 with brightness from 16 to
//! 235, and the file says so.
//!
//! In whole numbers, so that the shader (`nv12.wgsl`) and this give the same bytes.

/// How the pixels of a picture lie in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pixels {
    /// Red, green, blue and a fourth byte that is not looked at, for each pixel.
    Rgba,
    /// First the brightness of all pixels, then for every 2 x 2 of them two bytes of colour.
    Nv12,
}

impl Pixels {
    /// The bytes of a picture.
    #[must_use]
    pub fn bytes(self, (w, h): (u32, u32)) -> usize {
        let all = w as usize * h as usize;
        match self {
            Self::Rgba => all * 4,
            Self::Nv12 => all / 2 * 3,
        }
    }
}

/// The factors, times 65 536 x 219 / 255 for the brightness and 65 536 x 224 / 255 for the colours. The latter add up to 0: grey has no colour.
const Y: [i32; 3] = [11_966, 40_254, 4_064];
const CB: [i32; 3] = [-6_596, -22_189, 28_785];
const CR: [i32; 3] = [28_785, -26_145, -2_640];

fn dot(f: [i32; 3], c: [i32; 3]) -> i32 {
    f[0] * c[0] + f[1] * c[1] + f[2] * c[2]
}

/// Turns an RGBA picture with even sides into NV12. `out` is emptied first. `false`: `rgba` is not `w x h` pixels, or a side is odd.
///
/// A colour stands for two rows, and for a column with half of its neighbours: players take it to lie on the left one of its two columns.
#[must_use]
pub fn to_nv12(size: (u32, u32), rgba: &[u8], out: &mut Vec<u8>) -> bool {
    let (w, h) = (size.0 as usize, size.1 as usize);
    out.clear();
    let odd = !w.is_multiple_of(2) || !h.is_multiple_of(2);
    if w == 0 || odd || rgba.len() != Pixels::Rgba.bytes(size) {
        return false;
    }
    let pixels = rgba.as_chunks::<4>().0;
    out.reserve_exact(Pixels::Nv12.bytes(size));
    out.extend(pixels.iter().map(|&[r, g, b, _]| {
        let c = [r, g, b].map(i32::from);
        ((dot(Y, c) + (16 << 16) + (1 << 15)) >> 16) as u8
    }));
    for two in pixels.chunks_exact(2 * w) {
        let (upper, lower) = two.split_at(w);
        // Both rows of a column.
        let sum = |x: usize| {
            let (a, b) = (upper[x], lower[x]);
            [0, 1, 2].map(|i| i32::from(a[i]) + i32::from(b[i]))
        };
        let mut left = sum(0);
        for x in (0..w).step_by(2) {
            let (here, right) = (sum(x), sum(x + 1));
            let c = [0, 1, 2].map(|i| left[i] + 2 * here[i] + right[i]);
            for f in [CB, CR] {
                out.push(((dot(f, c) + (128 << 19) + (1 << 18)) >> 19) as u8);
            }
            left = right;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(c: [u8; 3]) -> [u8; 3] {
        let rgba = [c[0], c[1], c[2], 77].repeat(16);
        let mut out = Vec::new();
        assert!(to_nv12((4, 4), &rgba, &mut out));
        assert_eq!(out.len(), 24);
        assert!(out[..16].iter().all(|y| *y == out[0]));
        assert!(out[16..].chunks(2).all(|c| c == &out[16..18]));
        [out[0], out[16], out[17]]
    }

    /// As in the standard's own formula, worked out with real numbers.
    #[test]
    fn colours_are_those_of_bt_709() {
        let steps = [0u8, 1, 17, 64, 127, 128, 200, 254, 255];
        for r in steps {
            for g in steps {
                for b in steps {
                    let c = [r, g, b].map(|v| f64::from(v) / 255.0);
                    let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                    let want = [
                        16.0 + 219.0 * y,
                        128.0 + 224.0 * (c[2] - y) / 1.8556,
                        128.0 + 224.0 * (c[0] - y) / 1.5748,
                    ];
                    for (got, want) in flat([r, g, b]).into_iter().zip(want) {
                        assert!((f64::from(got) - want).abs() < 0.52, "{r} {g} {b}: {want}");
                    }
                }
            }
        }
        assert_eq!(flat([0, 0, 0]), [16, 128, 128]);
        assert_eq!(flat([255, 255, 255]), [235, 128, 128]);
        // The well-known ones. With BT.601 red would be 81, 90, 240.
        assert_eq!(flat([255, 0, 0]), [63, 102, 240]);
    }

    /// Red on the left up to a column, black after it: where the colour changes says where it lies.
    #[test]
    fn colour_lies_on_the_left_column() {
        let picture = |red: usize| -> Vec<u8> {
            let row = (0..8).flat_map(|x| [if x < red { 255 } else { 0 }, 0, 0, 255]);
            row.collect::<Vec<u8>>().repeat(2)
        };
        let cr = |red| {
            let mut out = Vec::new();
            assert!(to_nv12((8, 2), &picture(red), &mut out));
            [out[17], out[19], out[21], out[23]].map(|c| i32::from(c) - 128)
        };
        // Column 2 has half of its colour from itself and a quarter from each side.
        assert_eq!(cr(2), [112, 28, 0, 0]);
        assert_eq!(cr(3), [112, 84, 0, 0]);
        assert_eq!(cr(4), [112, 112, 28, 0]);
    }

    #[test]
    fn another_size_than_said_is_refused() {
        let mut out = vec![1];
        for (size, bytes) in [((4, 4), 63), ((3, 4), 48), ((4, 3), 48), ((0, 0), 0)] {
            assert!(!to_nv12(size, &vec![0; bytes], &mut out));
            assert!(out.is_empty());
        }
    }
}
