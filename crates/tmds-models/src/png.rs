//! The pictures inside a `.glb`: PNG with 8 bits a channel, packed. Reading knows only what is written here.

use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const RGB: u8 = 2;
const RGBA: u8 = 6;
/// Largest side of a texture on the DS.
const MAX_SIDE: u32 = tmds_render::limits::MAX_TEXTURE_SIDE;

/// How hard it packs, of 10. **Measured** with the game's pictures: 8 takes five times as long, three quarters of the time that all of a block's file takes, and makes that 2 to 4 % smaller.
/// While somebody changes a block a look is made after each change.
const PACKS: u8 = 4;

/// `rgba` has 4 bytes a pixel. A picture without any transparency is saved without it.
pub fn write(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let opaque = rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let (kind, channels) = if opaque { (RGB, 3) } else { (RGBA, 4) };
    let mut raw = Vec::with_capacity(rgba.len() + height as usize);
    for line in rgba.chunks_exact((width as usize * 4).max(1)) {
        raw.push(0); // no filter
        for p in line.as_chunks::<4>().0 {
            raw.extend_from_slice(&p[..channels]);
        }
    }
    let mut head = Vec::with_capacity(13);
    head.extend(width.to_be_bytes());
    head.extend(height.to_be_bytes());
    head.extend([8, kind, 0, 0, 0]);
    let mut out = SIGNATURE.to_vec();
    chunk(&mut out, b"IHDR", &head);
    chunk(&mut out, b"IDAT", &compress_to_vec_zlib(&raw, PACKS));
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(data);
    let check = crc32fast::hash(&out[start..]);
    out.extend(check.to_be_bytes());
}

/// Width, height and RGBA.
pub fn read(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), &'static str> {
    let mut rest = bytes.strip_prefix(&SIGNATURE).ok_or("not a PNG")?;
    let mut head = None;
    let mut data = Vec::new();
    loop {
        let (len, r) = rest.split_first_chunk::<4>().ok_or("cut off")?;
        let len = u32::from_be_bytes(*len) as usize;
        let body = r.get(..len.saturating_add(4)).ok_or("cut off")?;
        let (check, r) = r[len + 4..].split_first_chunk::<4>().ok_or("cut off")?;
        if crc32fast::hash(body) != u32::from_be_bytes(*check) {
            return Err("a wrong check value");
        }
        rest = r;
        match &body[..4] {
            b"IHDR" => head = Some(<[u8; 13]>::try_from(&body[4..]).map_err(|_| "a bad header")?),
            b"IDAT" => data.extend_from_slice(&body[4..]),
            b"IEND" => break,
            _ => return Err("a part that we do not write"),
        }
    }
    let h = head.ok_or("no header")?;
    let side = |k: usize| u32::from_be_bytes([h[k], h[k + 1], h[k + 2], h[k + 3]]);
    let (width, height) = (side(0), side(4));
    let sides = 1..=MAX_SIDE;
    if !sides.contains(&width) || !sides.contains(&height) {
        return Err("a size that no texture has");
    }
    let channels = match h[8..] {
        [8, RGB, 0, 0, 0] => 3,
        [8, RGBA, 0, 0, 0] => 4,
        _ => return Err("a kind of picture that we do not write"),
    };
    let line = 1 + width as usize * channels;
    let size = line * height as usize;
    let raw =
        decompress_to_vec_zlib_with_limit(&data, size).map_err(|_| "it cannot be unpacked")?;
    if raw.len() != size {
        return Err("the wrong number of pixels");
    }
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for l in raw.chunks_exact(line) {
        if l[0] != 0 {
            return Err("a filter that we do not write");
        }
        for p in l[1..].chunks_exact(channels) {
            rgba.extend_from_slice(&p[..3]);
            rgba.push(p.get(3).copied().unwrap_or(255));
        }
    }
    Ok((width, height, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_and_in_again() {
        let clear: Vec<u8> = (0..16 * 8 * 4).map(|v| (v * 7) as u8).collect();
        let mut opaque = clear.clone();
        opaque.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        for (p, kind) in [(clear, RGBA), (opaque, RGB)] {
            let png = write(16, 8, &p);
            assert_eq!(png[25], kind);
            assert_eq!(read(&png), Ok((16, 8, p)));
        }
    }

    #[test]
    fn damage_is_an_error() {
        let png = write(8, 8, &[9; 256]);
        for n in 0..png.len() {
            assert!(read(&png[..n]).is_err());
            let mut bad = png.clone();
            bad[n] ^= 0x10;
            assert!(read(&bad).is_err(), "byte {n}");
        }
    }
}
