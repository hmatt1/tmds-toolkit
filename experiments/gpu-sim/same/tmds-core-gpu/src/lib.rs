//! tmds-core as the driving sees it on the GPU. Everything is the real crate's, but `fx::sin_cos_folded`: the real one makes its
//! table on first use behind a `OnceLock`, and that is `std`, which a GPU does not have. Here the compiler makes the same table.
//! `gpu-sim arithmetic` compares the two for every angle that matters.

pub use real::*;

pub mod tracks {
    pub use real::tracks::*;

    pub mod fx {
        pub use real::tracks::fx::*;

        /// `sin_cos_table`, made at compile time.
        pub static TABLE: [(i16, i16); SIN_COS_ENTRIES] = table();

        /// sin(2 pi k / 4096) for k from 0 to 1024, by its series, which is exact to about 1e-16 there.
        const fn sine(k: usize) -> i16 {
            let x = 2.0 * std::f64::consts::PI * (k as f64) / (SIN_COS_ENTRIES as f64);
            let (mut term, mut sum, mut n) = (x, x, 1);
            while n < 14 {
                term = -term * x * x / ((2 * n * (2 * n + 1)) as f64);
                sum += term;
                n += 1;
            }
            (4096.0 * sum + 0.5) as i16
        }

        const fn table() -> [(i16, i16); SIN_COS_ENTRIES] {
            const QUARTER: usize = SIN_COS_ENTRIES / 4;
            let mut t = [(0, 0); SIN_COS_ENTRIES];
            let mut k = 0;
            while k < QUARTER {
                let (s, c) = (sine(k), sine(QUARTER - k));
                t[k] = (s, c);
                t[k + QUARTER] = (c, -s);
                t[k + 2 * QUARTER] = (-s, -c);
                t[k + 3 * QUARTER] = (-c, s);
                k += 1;
            }
            t
        }

        /// The real function's own lines, but for the table.
        pub fn sin_cos_folded(rad: i32) -> Option<(i32, i32)> {
            let idx = angle_index_folded(rad)?;
            let e = usize::try_from(idx >> 4).ok()?;
            TABLE.get(e).map(|&(s, c)| (i32::from(s), i32::from(c)))
        }
    }
}
