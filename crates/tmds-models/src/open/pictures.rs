//! Pictures out of a `.glb` from anywhere, in sizes that the DS has.

use std::io::Cursor;

use jpeg_decoder::{CodingProcess, PixelFormat};

use super::{Result, bad};

/// The longest side that is unpacked, and all pictures of a file together, in pixels.
const MAX_SIDE: usize = 4096;
pub const MAX_PIXELS: usize = 4 * MAX_SIDE * MAX_SIDE;
/// The longest side here: that of the game's own largest picture. The shortest one that the DS has.
const LONGEST: u32 = 512;
const SHORTEST: u32 = 8;
/// How often a JPEG may go over its picture, and how many pixels that may be in all: sixteen times for the largest one. Ten times are usual.
const MAX_STEPS: usize = 100;
const MAX_WORK: usize = 1 << 28;

/// 4 bytes a pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Unpacks one. `room`: how many pixels all of the file may still have.
pub fn read(bytes: &[u8], room: &mut usize) -> Result<Picture> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        png(bytes, room)
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        jpeg(bytes, room)
    } else {
        bad("it has a picture that is neither PNG nor JPEG. Save it with one of these")
    }
}

/// Before anything is unpacked.
fn take(room: &mut usize, width: usize, height: usize) -> Result<()> {
    if width == 0 || height == 0 {
        return bad("a picture in it is damaged");
    }
    if width > MAX_SIDE || height > MAX_SIDE {
        return bad(format!(
            "a picture in it has {width} x {height} pixels. At most {MAX_SIDE} x {MAX_SIDE} can be read"
        ));
    }
    match room.checked_sub(width * height) {
        Some(rest) => *room = rest,
        None => return bad("its pictures are too large together"),
    }
    Ok(())
}

fn png(bytes: &[u8], room: &mut usize) -> Result<Picture> {
    let damaged = |_| super::error("a picture in it is damaged");
    // Besides the picture itself.
    let limits = png::Limits { bytes: 16 << 20 };
    let mut d = png::Decoder::new_with_limits(Cursor::new(bytes), limits);
    d.set_ignore_text_chunk(true);
    d.set_ignore_iccp_chunk(true);
    d.set_transformations(png::Transformations::normalize_to_color8());
    let head = d.read_header_info().map_err(damaged)?;
    let (width, height) = (head.width, head.height);
    take(room, width as usize, height as usize)?;
    let mut r = d.read_info().map_err(damaged)?;
    let size = r.output_buffer_size();
    let most = width as usize * height as usize * 4;
    let Some(size) = size.filter(|s| *s <= most) else {
        return bad("a picture in it is damaged");
    };
    let mut raw = vec![0; size];
    let info = r.next_frame(&mut raw).map_err(damaged)?;
    if (info.width, info.height) != (width, height) {
        return bad("a picture in it is damaged");
    }
    let channels = info.color_type.samples();
    if channels == 4 {
        return whole(width, height, raw);
    }
    let pixels = raw.chunks_exact(channels).map(|p| match *p {
        [v] => [v, v, v, 255],
        [v, a] => [v, v, v, a],
        [r, g, b] => [r, g, b, 255],
        [r, g, b, a, ..] => [r, g, b, a],
        [] => [0; 4],
    });
    whole(width, height, pixels.flatten().collect())
}

fn jpeg(bytes: &[u8], room: &mut usize) -> Result<Picture> {
    let damaged = |_| super::error("a picture in it is damaged");
    // One can be sent in many steps, each over the whole picture, and a small file could have thousands.
    let steps = bytes.windows(2).filter(|b| *b == [0xFF, 0xDA]).count();
    let mut d = jpeg_decoder::Decoder::new(bytes);
    d.read_info().map_err(damaged)?;
    let Some(info) = d.info() else {
        return bad("a picture in it is damaged");
    };
    let (width, height) = (info.width, info.height);
    take(room, width.into(), height.into())?;
    let work = usize::from(width) * usize::from(height) * steps;
    if steps > MAX_STEPS || work > MAX_WORK {
        return bad("a picture in it is a JPEG in too many steps. Save it as PNG");
    }
    let is_grey = match info.pixel_format {
        // Of a kind for scanners, which takes several times its size to unpack.
        _ if info.coding_process == CodingProcess::Lossless => {
            return bad(
                "a picture in it is a lossless JPEG, which hardly any program reads. Save it as PNG",
            );
        }
        PixelFormat::L8 => true,
        PixelFormat::RGB24 => false,
        PixelFormat::L16 | PixelFormat::CMYK32 => {
            return bad(
                "a picture in it has colours for printing or for measuring. Save it as PNG",
            );
        }
    };
    let raw = d.decode().map_err(damaged)?;
    let rgba = if is_grey {
        raw.iter().flat_map(|&v| [v, v, v, 255]).collect()
    } else {
        let pixels = raw.as_chunks::<3>().0.iter();
        pixels.flat_map(|&[r, g, b]| [r, g, b, 255]).collect()
    };
    whole(width.into(), height.into(), rgba)
}

fn whole(width: u32, height: u32, rgba: Vec<u8>) -> Result<Picture> {
    if rgba.len() != width as usize * height as usize * 4 {
        return bad("a picture in it is damaged");
    }
    Ok(Picture {
        width,
        height,
        rgba,
    })
}

/// The size of a picture here: both sides one of 8, 16, 32 to 512, as near as can be. One that has such a size stays.
pub fn size_here(width: u32, height: u32) -> [u32; 2] {
    let longest = width.max(height).max(1);
    let shrink = (f64::from(LONGEST) / f64::from(longest)).min(1.0);
    [width, height].map(|side| {
        let side = (f64::from(side) * shrink).max(1.0);
        let power = side.log2().round() as u32;
        (1 << power).clamp(SHORTEST, LONGEST)
    })
}

impl Picture {
    /// The same in another size: each pixel is the mean of what lies under it. Colours that cannot be seen do not count. Row by row, or a large one would
    /// take four times its room.
    pub fn resized(&self, [width, height]: [u32; 2]) -> Self {
        let columns = shares(self.width, width);
        // For each old row the new ones that have a part of it.
        let mut parts = vec![Vec::new(); self.height as usize];
        for (new, all) in shares(self.height, height).iter().enumerate() {
            for &(old, share) in all {
                parts[old].push((new, share));
            }
        }
        // As shares of light, with the transparency worked in.
        let (wide, new_wide) = (self.width as usize, width as usize);
        let mut sums = vec![[0.0f32; 4]; new_wide * height as usize];
        let rows = self.rgba.as_chunks::<4>().0.chunks_exact(wide.max(1));
        for (row, parts) in rows.zip(&parts) {
            let narrow = columns.iter().map(|s| mean(s, |i| weighed(&row[i])));
            let narrow: Vec<[f32; 4]> = narrow.collect();
            for &(new, share) in parts {
                let to = &mut sums[new * new_wide..][..new_wide];
                for (to, p) in to.iter_mut().zip(&narrow) {
                    (0..4).for_each(|k| to[k] += p[k] * share);
                }
            }
        }
        let mut rgba = Vec::with_capacity(sums.len() * 4);
        for p in sums {
            let alpha = p[3];
            let of = |v: f32| if alpha > 0.0 { v / alpha } else { 0.0 };
            rgba.extend([of(p[0]), of(p[1]), of(p[2])].map(|v| v.round() as u8));
            rgba.push((alpha * 255.0).round() as u8);
        }
        Self {
            width,
            height,
            rgba,
        }
    }
}

fn weighed(&[r, g, b, a]: &[u8; 4]) -> [f32; 4] {
    let a = f32::from(a) / 255.0;
    let of = |v: u8| f32::from(v) * a;
    [of(r), of(g), of(b), a]
}

/// For each new pixel the old ones under it, with how much of it each covers.
fn shares(old: u32, new: u32) -> Vec<Vec<(usize, f32)>> {
    let step = f64::from(old) / f64::from(new);
    let one = |i: u32| {
        let (from, to) = (f64::from(i) * step, f64::from(i + 1) * step);
        let first = from.floor() as u32;
        let last = (to.ceil() as u32).min(old).max(first + 1);
        let covers = |k: u32| (f64::from(k + 1).min(to) - f64::from(k).max(from)).max(0.0) / step;
        let all = (first..last).map(|k| (k.min(old - 1) as usize, covers(k) as f32));
        all.collect()
    };
    (0..new).map(one).collect()
}

fn mean(shares: &[(usize, f32)], of: impl Fn(usize) -> [f32; 4]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for (i, share) in shares {
        let p = of(*i);
        for k in 0..4 {
            out[k] += p[k] * share;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_those_of_the_ds() {
        for (from, to) in [
            ([16, 512], [16, 512]),
            ([1024, 1024], [512, 512]),
            ([2048, 1024], [512, 256]),
            ([250, 130], [256, 128]),
            ([4096, 3], [512, 8]),
            ([1, 1], [8, 8]),
        ] {
            assert_eq!(size_here(from[0], from[1]), to, "{from:?}");
        }
    }

    #[test]
    fn a_smaller_picture_is_the_mean() {
        // Red and blue columns; the lower half cannot be seen.
        let pixel = |i: u32| match (i / 16 < 8, i % 2) {
            (true, 0) => [200, 0, 0, 255],
            (true, _) => [0, 0, 100, 255],
            _ => [9, 99, 9, 0],
        };
        let p = Picture {
            width: 16,
            height: 16,
            rgba: (0..256).flat_map(pixel).collect(),
        };
        let small = p.resized([8, 8]);
        let at = |x: usize, y: usize| &small.rgba[(y * 8 + x) * 4..][..4];
        assert_eq!(at(3, 1), [100, 0, 50, 255]);
        assert_eq!(at(3, 6), [0, 0, 0, 0]);
        // Larger, each pixel is there four times, and the same size is the same picture.
        let large = p.resized([32, 32]);
        assert_eq!(large.rgba[..8], [200, 0, 0, 255, 200, 0, 0, 255]);
        let seen = |p: &Picture| p.rgba[..16 * 8 * 4].to_vec();
        assert_eq!(seen(&p.resized([16, 16])), seen(&p));
    }

    #[test]
    fn a_lie_about_the_size_takes_no_memory() {
        // A PNG of 60000 x 60000, which has only its first lines.
        let mut lie = crate::png::write(8, 8, &[7; 256]);
        lie[16..24].copy_from_slice(&[0, 0, 0xEA, 0x60, 0, 0, 0xEA, 0x60]);
        let check = crc32fast::hash(&lie[12..29]);
        lie[29..33].copy_from_slice(&check.to_be_bytes());
        let mut room = MAX_PIXELS;
        let e = read(&lie, &mut room).expect_err("too large").to_string();
        assert!(e.contains("60000 x 60000"), "{e}");
        assert_eq!(room, MAX_PIXELS);
        let good = crate::png::write(8, 8, &[7; 256]);
        let mut little = 63;
        assert!(read(&good, &mut little).is_err());
        assert_eq!(read(&good, &mut room).expect("a picture").rgba, [7; 256]);
        for n in 0..good.len() {
            let _ = read(&good[..n], &mut room);
        }
    }

    /// Made up: 16 x 16, the left half red, the right one blue. One in a single step, one in ten with half the colours.
    const JPEGS: [&[&str]; 2] = [
        &[
            "ffd8ffdb0043000302020302020303030304030304050805050404050a070706080c0a0c0c0b0a0b0b0d0e12100d0e110e0b0b1016101113141515150c0f1718161418121415",
            "14ffdb00430103040405040509050509140d0b0d1414141414141414141414141414141414141414141414141414141414141414141414141414141414141414141414141414",
            "ffc00011080010001003011100021101031101ffc40014000100000000000000000000000000000008ffc40014100100000000000000000000000000000000ffc40016010101",
            "0100000000000000000000000000090807ffc40014110100000000000000000000000000000000ffda000c03010002110311003f00253242163e2e01be41a1f2403e2e01beff",
            "d9",
        ],
        &[
            "ffd8ffdb0043000302020302020303030304030304050805050404050a070706080c0a0c0c0b0a0b0b0d0e12100d0e110e0b0b1016101113141515150c0f1718161418121415",
            "14ffdb00430103040405040509050509140d0b0d1414141414141414141414141414141414141414141414141414141414141414141414141414141414141414141414141414",
            "ffc20011080010001003012200021101031101ffc40014000100000000000000000000000000000007ffc4001501010100000000000000000000000000000406ffda000c0301",
            "0002100310000001243e413e55efffc40014100100000000000000000000000000000020ffda00080101000105021fffc4001811000203000000000000000000000000000006",
            "4382c2ffda0008010301013f017182d93fffc40018110002030000000000000000000000000000064382c1ffda0008010201013f01599aba7fffc40014100100000000000000",
            "000000000000000020ffda0008010100063f021fffc40014100100000000000000000000000000000020ffda0008010100013f211fffda000c03010002000300000010afffc4",
            "0014110100000000000000000000000000000000ffda0008010301013f1037ffc40014110100000000000000000000000000000000ffda0008010201013f100fffc400141001",
            "00000000000000000000000000000020ffda0008010100013f101fffd9",
        ],
    ];

    fn jpegs() -> [Vec<u8>; 2] {
        JPEGS.map(|lines| {
            let digits = lines.concat();
            let two = |i| u8::from_str_radix(&digits[i..i + 2], 16).expect("two digits");
            (0..digits.len()).step_by(2).map(two).collect()
        })
    }

    #[test]
    fn jpegs_are_read() {
        for bytes in jpegs() {
            let mut room = 256;
            let p = read(&bytes, &mut room).expect("a picture");
            assert_eq!((p.width, p.height, room), (16, 16, 0));
            for (x, colour) in [(2, [200, 0, 0, 255]), (13, [0, 0, 100, 255])] {
                let is = &p.rgba[(5 * 16 + x) * 4..][..4];
                let far = is.iter().zip(colour).map(|(a, b)| a.abs_diff(b)).max();
                assert!(far <= Some(12), "{is:?} is not {colour:?}");
            }
            assert!(read(&bytes, &mut 255).is_err());
        }
        // The same last step again and again.
        let [_, mut many] = jpegs();
        let last = many.windows(2).rposition(|b| b == [0xFF, 0xDA]);
        let step = many[last.expect("a step")..many.len() - 2].to_vec();
        (0..MAX_STEPS).for_each(|_| many.extend(&step));
        let e = read(&many, &mut 256).expect_err("too many").to_string();
        assert!(e.contains("too many steps"), "{e}");
        // Fewer, on a picture that says it is large: nothing is unpacked for that.
        let [_, mut large] = jpegs();
        let frame = large.windows(2).position(|b| b == [0xFF, 0xC2]);
        large[frame.expect("a frame") + 5..][..4].copy_from_slice(&[0x10, 0, 0x10, 0]);
        (0..8).for_each(|_| large.extend(&step));
        let begun = std::time::Instant::now();
        let e = read(&large, &mut MAX_PIXELS.clone()).expect_err("too many");
        assert!(e.to_string().contains("too many steps"), "{e}");
        assert!(begun.elapsed().as_millis() < 100);
    }

    #[test]
    fn four_of_the_largest_are_enough() {
        let mut room = MAX_PIXELS;
        (0..4).for_each(|_| take(&mut room, 4096, 4096).expect("room for it"));
        let e = take(&mut room, 8, 8).expect_err("no more").to_string();
        assert!(e.contains("too large together"), "{e}");
    }

    /// Scanners make lossless ones. The numbers of one are looked at, and then no memory is taken.
    #[test]
    fn a_lossless_jpeg_is_refused() {
        let [mut one, _] = jpegs();
        let frame = one.windows(2).position(|b| b == [0xFF, 0xC0]);
        let frame = frame.expect("a frame");
        one[frame + 1] = 0xC3;
        // Those have no tables for their three colours.
        (0..3).for_each(|k| one[frame + 12 + 3 * k] = 0);
        let e = read(&one, &mut 256).expect_err("lossless").to_string();
        assert!(e.contains("lossless") && e.contains("PNG"), "{e}");
    }

    /// On the web a panic would end the whole app.
    #[test]
    fn a_damaged_jpeg_never_breaks_anything() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % below as u64) as usize
        };
        for good in jpegs() {
            for n in 0..good.len() {
                let _ = read(&good[..n], &mut MAX_PIXELS.clone());
            }
            for _ in 0..4_000 {
                let mut b = good.clone();
                for _ in 0..=next(4) {
                    let at = next(b.len());
                    match next(4) {
                        0 => b[at] = [0, 1, 0x7F, 0x80, 0xFF][next(5)],
                        1 => b[at] ^= 1 << next(8),
                        2 => b.truncate(at + 2),
                        _ => b[at] = next(256) as u8,
                    }
                }
                // Not larger than that, so that it is quick.
                let _ = read(&b, &mut (1 << 16));
            }
        }
    }
}
