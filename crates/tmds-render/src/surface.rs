//! Colours for what a car feels under its wheels.

/// Colours for the car's surface types 0..=11 (Tarmac, Grass, Gravel, Sand, Rumble, Dirt, Wood, SpeedBoost,
/// SpeedTrap, LoopDeLoop, HalfLoop, Stone; `docs/formats/hzc.md` §5), chosen to be told apart, not taken from the
/// game (which has none).
pub const SURFACE_COLORS: [[u8; 4]; 12] = [
    [170, 170, 170, 255], // Tarmac: grey
    [60, 200, 60, 255],   // Grass: green
    [200, 160, 90, 255],  // Gravel: tan
    [240, 220, 120, 255], // Sand: yellow sand
    [240, 60, 60, 255],   // Rumble: red
    [150, 100, 50, 255],  // Dirt: brown
    [210, 130, 40, 255],  // Wood: orange
    [40, 220, 240, 255],  // SpeedBoost: cyan
    [240, 40, 200, 255],  // SpeedTrap: magenta
    [120, 90, 255, 255],  // LoopDeLoop: violet
    [80, 140, 255, 255],  // HalfLoop: blue
    [235, 235, 235, 255], // Stone: white
];
/// Colour for "no surface" (−1, or a mesh without materials).
pub const NO_SURFACE_COLOR: [u8; 4] = [255, 255, 0, 255];
/// Colour for a value with no surface type (< −1 or ≥ 12).
pub const BAD_SURFACE_COLOR: [u8; 4] = [255, 0, 0, 255];

/// The colour of a per-triangle surface value.
#[must_use]
pub fn surface_color(value: i16) -> [u8; 4] {
    match usize::try_from(value) {
        Ok(i) => SURFACE_COLORS.get(i).copied().unwrap_or(BAD_SURFACE_COLOR),
        Err(_) if value == -1 => NO_SURFACE_COLOR,
        Err(_) => BAD_SURFACE_COLOR,
    }
}
