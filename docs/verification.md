# Verification

The goal is tools whose output can be trusted, not tools that merely look right. These rules apply to every
format and feature.

## The game's code is the specification

The formats come from a byte-matching decompilation of TrackMania DS. Before a format is implemented:

1. Its spec (`docs/formats/<format>.md`) is written **directly from the game code**. Every field cites the
   function that reads it. Function names are the anchor, because line numbers move.
2. A reviewer checks the spec against the source ("spec gate").
3. Only then is the decoder written.

[The inventory](formats/inventory.md) is a map of what exists. It is not a spec: it was assembled quickly, and a
review found about ten errors in its first version.

## Levels

- **L1 Byte accounting.** Decoding every sample of the format in the ROM must account for every byte: each one
  belongs to a field, or to padding or trailing data the spec names. Unread bytes are an error. Where an encoder
  is cheap, decode then re-encode must reproduce the original bytes exactly.
- **L2 Agreement with the game.** Decoded values and derived maths (piece placement, fixed-point maths, ghost
  poses) equal what the game's own functions produce. This covers the ROM's samples and generated inputs
  across each format's whole range. The reference is the game's code, built for the host from a local
  decompilation checkout (`TMDS_DECOMP_DIR`), or for small leaf functions, the ROM's own ARM code run in an
  emulator. Reference harnesses stay simple (flat byte buffers, no logic of their own) so they can't share a
  mistake with the code under test.
- **L3 Visual agreement.** Rendering is compared side by side with the game running in melonDS, on chosen
  scenes: models in the game's car viewer and shop, track views from the start line.

Missing inputs (no ROM, no decompilation checkout) make the affected tests **skip loudly**; they never pass. CI
on GitHub has neither, so it runs formatting, lints, unit tests and the WebAssembly build, and the corpus and
reference tests run locally.

## Robustness

The web app accepts any file. Every decoder:
- returns typed errors and never panics on bad input;
- bounds every count it reads before allocating;
- is run against truncated and corrupted inputs (fuzzing).

## Exactness

- Fixed-point values (`fx32`, 20.12) stay integers throughout. They become floats only at the GPU boundary.
- `Fx32` has methods named after the NitroSDK functions they reproduce (`fx_mul`, `fx_div`, ...), each checked
  against the game, instead of operator overloads that hide the rounding.
- Where the game converts through `double` with `+ 0.5` truncation, the tools do the same.

## No game content in this repository

No ROM data, extracted assets, test samples taken from the ROM, or decompilation source. Tests read the user's
own ROM (`TMDS_ROM`, or a path given on the command line). The website bundles nothing from the game.

The one exception is documentation images: a few screenshots and renders of the tools at work (in
`docs/images/`, shown in the README). They are pictures of what the tools display, downscaled and compressed, never
the assets themselves: no texture sheets, models, files or hex dumps of game data.

Some game tables exist only as code (for example the editor footprint shapes). These are read from the user's
ROM at addresses pinned to the supported ROM's SHA-1, and checked against the game's functions, rather than being
copied into this repository.
