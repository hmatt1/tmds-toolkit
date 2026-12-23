# The race display

What the game shows over and around the race, from the decompilation, compared with pictures of the running game. So far: the countdown and the lamps of the start (R2.3). The digits,
panels and split times follow (R2.12).

Implemented in `tmds-session/src/over.rs` (which sign and lamp belong to a step), `tmds-app/src/tracks/over.rs` (the game's pictures and their places) and `tmds-render/src/over.rs` (drawing
them into the frame).

**How sure this is.** The signs are compared with 130 pictures of five drives in the real game (DesertC3, DesertD4, RallyB5, StadiumA1, StadiumC2), taken from 2 seconds before the start to
1 second after it. In every picture all pixels of the expected sign are where they should be, and no other sign is there. Colours differ by at most 5 of 255, which is how the emulator widens
the DS's 5 bits. The lamps are compared in three of these drives; Rally's start has none. Both by `tracks/over_rom_tests.rs`. Marked **(code)** is what those pictures do not contain.

## 1. Steps and pictures

A *step* is one update of the race; step 0 is the one in which the clock reaches 0 and the cars may go. The countdown is steps -180 to -1. Its clock begins at `0x3000` (3 seconds) and goes down by
`0x44` in each ([ghosts.md](ghosts.md) 5.1).

The pictures of the emulator are numbered by its updates. The picture after an update shows **that update's sign and lamp, and the car of the update before**. So on the DS the sign is a sixtieth of a second
ahead of the car. We show all of a step in one picture.

## 2. Countdown (`src/hud/countdown_display.cpp:90-127`)

One sprite in the middle of the upper screen, from the cells `HUD/Cell/HUD_Small` with the colours `HUD/Cell/HUD_UI_palette` ([graphics-2d.md](graphics-2d.md) 2.5, 3.4). Its position is
**(128, 75)** (`CountdownDisplay::create`, `0x80000`, `0x4b000`); the cells lie below and around it.

| Clock | Steps | Cell | Shows | Size, upper left corner |
|---|---|---|---|---|
| above `0x2000` | -180 to -121 | 12 | 3 | 16 x 24 at (120, 75) |
| above `0x1000` | -120 to -61 | 11 | 2 | 16 x 24 at (120, 75) |
| above 0 | -60 to -1 | 10 | 1 | 8 x 24 at (125, 75) |
| 0 | 0 to 59 | 13 | GO! | 56 x 24 at (100, 75) |

- Each change is in the step in which the countdown beeps ([race-sound.md](race-sound.md) 3.4).
- "GO!" stays for 60 updates (`goFrames`). In the pictures it is there in step 59 and gone in step 69, the next one that was taken.
- Nothing fades or moves.
- In the very first update, step -181, nothing is there yet (code). **We show the 3 there as well**: a race that waits to be driven or played stands at this step.

## 3. The start's lamps (`RaceState::updateCountdown`, `src/race/race_state.cpp:414-473`)

The start piece's shader has a strength for each of three lamp materials; which starts have them, and what a lamp does to its material, is in [tracks.md](tracks.md) 5.4 and [nds-3d.md](nds-3d.md) 11.

| Clock | Steps | Red | Amber | Green |
|---|---|---|---|---|
| above `0x1000` | up to -61 | 13 | 0 | 0 |
| above 0 | -60 to -1 | 0 | 13 | 0 |
| 0 | from 0 on | 0 | 0 | 13 |

So red for both 3 and 2, amber for 1, green for "GO!". Nothing puts the green one out before the next countdown (code).

## 4. In a frame of another size or shape

Ours to decide, as the game has only one screen.

- A DS screen is laid into the frame as large as it fits, and a DS pixel is as large as it is there. That can be 3.2 of the frame's pixels: a DS pixel keeps sharp sides, and only the frame's
  pixels on such a side get a colour in between. At whole numbers no colour is in between.
- What is left over of the frame goes to the sides by the place of each thing: the signs stay in the middle, and at 75/192 of the height.
- If the game's files cannot be read, the signs are plain numbers.
