//! Training agents to drive: many cars at once, with progress, observations and rewards, for Python and
//! [Gymnasium](https://gymnasium.farama.org/). The design is `docs/studio/training.md`; how to use it, `docs/training.md`.
//!
//! Everything but the module `python` works, and is tested, without Python.

pub mod cars;
pub mod course;
pub mod episode;
pub mod keep;
pub mod kit;
pub mod made_up;
pub mod observe;
#[cfg(feature = "python")]
mod python;
pub mod setup;
pub mod tree;
pub mod way;

/// A number for the source of all that decides what a car sees, is paid and does. The kernels for a graphics card are built by themselves; they
/// carry it as well, so stale ones are noticed.
pub const SOURCE: u64 = number_of(&[
    include_str!("episode.rs"),
    include_str!("kit.rs"),
    include_str!("made_up.rs"),
    include_str!("observe.rs"),
    include_str!("tree.rs"),
    include_str!("way.rs"),
]);

/// 63 bits of a sum over texts: torch has no unsigned numbers of 64, and a kernel hands it over as one of torch's.
pub const fn number_of(files: &[&str]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    let mut f = 0;
    while f < files.len() {
        let bytes = files[f].as_bytes();
        let mut i = 0;
        // Eight at a time, or the compiler complains how long it takes.
        while i + 8 <= bytes.len() {
            let mut word = 0u64;
            let mut k = 0;
            while k < 8 {
                word = word << 8 | bytes[i + k] as u64;
                k += 1;
            }
            hash = (hash ^ word).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            hash ^= hash >> 29;
            i += 8;
        }
        while i < bytes.len() {
            hash = (hash ^ bytes[i] as u64).wrapping_mul(0x0100_0000_01B3);
            i += 1;
        }
        f += 1;
    }
    hash >> 1
}
