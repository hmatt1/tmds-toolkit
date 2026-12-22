//! The ROM's own `VEC_DotProduct` / `VEC_CrossProduct` (ARM code) under Unicorn, against small Rust references.
//! Needs `--features unicorn` and `TMDS_ROM`; ignored by default.
#![cfg(feature = "unicorn")]

mod common;

use common::rom_bytes;
use tmds_oracle::rom_arm::RomArm9;

/// Reference for NitroSDK `VEC_DotProduct` (fx_vec.c): the three fx64 products summed, plus 0x800, shifted
/// right by 12 (arithmetic), truncated to 32 bits. The ARM code sums in 64-bit registers, so the sum wraps.
fn ref_dot(a: [i32; 3], b: [i32; 3]) -> i32 {
    let p = |i: usize| i64::from(a[i]) * i64::from(b[i]);
    (p(0)
        .wrapping_add(p(1))
        .wrapping_add(p(2))
        .wrapping_add(0x800)
        >> 12) as i32
}

/// Reference for NitroSDK `VEC_CrossProduct` (fx_vec.c): each component `(fx64 p - fx64 q + 0x800) >> 12`.
fn ref_cross(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    let m = |x: i32, y: i32| i64::from(x) * i64::from(y);
    let c = |p: i64, q: i64| (p.wrapping_sub(q).wrapping_add(0x800) >> 12) as i32;
    [
        c(m(a[1], b[2]), m(a[2], b[1])),
        c(m(a[2], b[0]), m(a[0], b[2])),
        c(m(a[0], b[1]), m(a[1], b[0])),
    ]
}

/// Boundary values: rounding edges around 0.5 (0x800), one (0x1000), and the ends of the range.
const EDGES: [i32; 16] = [
    0,
    1,
    -1,
    0x7ff,
    0x800,
    0x801,
    -0x7ff,
    -0x800,
    -0x801,
    0x1000,
    -0x1000,
    0x7fff_f000,
    i32::MAX,
    i32::MIN,
    i32::MIN + 1,
    0x0001_6a0a, // ~sqrt(2) in 20.12
];

/// A deterministic xorshift generator with a random magnitude per value, so small and large values both occur.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn fx(&mut self) -> i32 {
        let r = self.next();
        (r as i32) >> (r >> 59) // shift right by 0..31
    }
    fn vec(&mut self) -> [i32; 3] {
        [self.fx(), self.fx(), self.fx()]
    }
}

fn cases() -> Vec<([i32; 3], [i32; 3])> {
    let mut cases = Vec::new();
    for &x in &EDGES {
        for &y in &EDGES {
            cases.push(([x, x, x], [y, y, y]));
            cases.push(([x, 0, 0], [y, 0, 0]));
            cases.push(([x, y, 0], [y, x, 1]));
            cases.push(([0, x, y], [x, -1, y]));
        }
    }
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..20_000 {
        cases.push((rng.vec(), rng.vec()));
    }
    cases
}

#[test]
#[ignore = "needs TMDS_ROM (and --features unicorn)"]
fn rom_vec_dot_product_matches_reference() {
    let mut cpu = RomArm9::from_rom(&rom_bytes()).expect("loading the ARM9 binary");
    let cases = cases();
    // Negative controls: references that drop the rounding, or saturate instead of keeping the low 32 bits, must
    // disagree somewhere. That shows the cases reach those edges and the comparison can fail. (Wrapping of the
    // 64-bit sum itself cannot change the result: only bits 12..43 of the sum survive. The reference wraps only to
    // avoid Rust's overflow panic.)
    let sum = |a: [i32; 3], b: [i32; 3]| {
        (0..3)
            .map(|i| i128::from(a[i]) * i128::from(b[i]))
            .sum::<i128>()
    };
    let truncating = |a: [i32; 3], b: [i32; 3]| (sum(a, b) >> 12) as i32;
    let saturating = |a: [i32; 3], b: [i32; 3]| {
        ((sum(a, b) + 0x800) >> 12).clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32
    };
    let (mut truncating_differs, mut saturating_differs) = (0, 0);
    for (a, b) in &cases {
        let rom = cpu.vec_dot_product(*a, *b).expect("running VEC_DotProduct");
        assert_eq!(rom, ref_dot(*a, *b), "VEC_DotProduct({a:?}, {b:?})");
        truncating_differs += usize::from(rom != truncating(*a, *b));
        saturating_differs += usize::from(rom != saturating(*a, *b));
    }
    assert!(
        truncating_differs > 0,
        "the cases do not reach the rounding edge"
    );
    assert!(
        saturating_differs > 0,
        "the cases do not reach 32-bit overflow"
    );
    eprintln!(
        "VEC_DotProduct: {} cases agree; a reference without rounding would differ on {truncating_differs}, a \
         saturating one on {saturating_differs}",
        cases.len()
    );
}

#[test]
#[ignore = "needs TMDS_ROM (and --features unicorn)"]
fn rom_vec_cross_product_matches_reference() {
    let mut cpu = RomArm9::from_rom(&rom_bytes()).expect("loading the ARM9 binary");
    let cases = cases();
    for (a, b) in &cases {
        let rom = cpu
            .vec_cross_product(*a, *b)
            .expect("running VEC_CrossProduct");
        assert_eq!(rom, ref_cross(*a, *b), "VEC_CrossProduct({a:?}, {b:?})");
    }
    eprintln!("VEC_CrossProduct: {} cases agree", cases.len());
}
