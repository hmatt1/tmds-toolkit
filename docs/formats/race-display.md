# The race display

What the game shows over and around the race, from the decompilation, compared with pictures of the running game. The countdown and the lamps of the start (R2.3), the
digits, panels and split times (R2.12), the fades and the turning sky (R2.13).

Implemented in `tmds-session/src/over.rs` (what lies over the picture of a step: `State::over`), `tmds-session/src/race_display.rs` (the numbers of a step), `tmds-app/src/tracks/foreground.rs` with
`over.rs`, `race_display.rs` and `fade.rs` beside it (the game's pictures and their places) and `tmds-render/src/over.rs` (drawing them into the frame).

**For a film** nothing of this needs a window. `State::over(against, Audience::Film)` tells what belongs to a moment by its step alone, whether the clock runs or is set from picture to picture;
`Audience::Person` makes the exceptions for somebody before whom the race stands (6, 7). `Foreground::draws` gives the pictures for `Frame::over`. `Session::prepare_looks` has the ghosts' lamps, smoke and view
worked out and tells when all of it is there.

**How sure this is.** The signs are compared with 130 pictures of five drives in the real game (DesertC3, DesertD4, RallyB5, StadiumA1, StadiumC2), taken from 2 seconds before the start to
1 second after it. In every picture all pixels of the expected sign are where they should be, and no other sign is there. Colours differ by at most 5 of 255, which is how the emulator widens
the DS's 5 bits. The lamps are compared in three of these drives; Rally's start has none. Both by `tracks/over_rom_tests.rs`. Marked **(code)** is what those pictures do not contain.

The numbers of the race (5) are compared with **2123 pictures of fifteen drives**, both screens of each: the same buttons are driven in our simulation, and speed, laps, split, difference and clock have to be the
same, to the pixel, in the same update, also when they come, go and blink. All of them are: ahead and behind, at checkpoints, at the ends of laps and at the finish, and in reverse gear. The panels are compared in two
pictures in which what is behind them is the same as ours; there 98 and 94 % of the pixels are within 12 of 255, the rest are edges of the landscape. The lap counter from ten laps on is compared in a race that was told
to have eleven: the game's own have three at most, its editor allows twelve. By `tracks/race_display_tests.rs`.

## 1. Steps and pictures

A *step* is one update of the race; step 0 is the one in which the clock reaches 0 and the cars may go. The countdown is steps -180 to -1. Its clock begins at `0x3000` (3 seconds) and goes down by
`0x44` in each ([ghosts.md](ghosts.md) 5.1).

The pictures of the emulator are numbered by its updates. **Picture N shows step N - 2 of the trace, and all of it is of that one step:** sign, lamps, numbers and car, on both screens (measured with 889
pictures at first; [emulator-trace.md](../studio/emulator-trace.md)). An earlier version of this document had the car one update behind the sign. That was wrong: the car fits best at the same step in 63 of 73 pictures.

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

## 5. The numbers of the race (`src/overlay2/ov002_race_hud.cpp`, `src/hud/`)

`raceHudUpdate` is the last thing an update does, so all numbers of a picture, the speed as well, are of the same update as the sign of the countdown (section 1). All places are pixels of a screen; a cell's own offset comes on top.

| What | Screen | Place | Cells | When |
|---|---|---|---|---|
| Speed | upper | digits end at x 252, y 179, each 11 wide | `HUD/Cell/HUD_Small` 0-9 | always |
| Laps, `1/3` | upper | digits end at x 33 (50 from 10 laps on), y 179 | the same, 14 is the stroke | more than one lap |
| Split time | upper | begins at x 88, y 12 | `HUD/Cell/SplitTimeSprites` | 119 pictures from a checkpoint or the finish on |
| Its difference | upper | begins at x 88, y 31 | the same | with the split time |
| Race clock | **lower** | begins at x 75, y 95 | `Fonts/Cell/Font40`, black | always |
| Target and best time | **lower** | y 139 and 184, with a word above each | `Fonts/Cell/Font28`, black | always |
| Track and author | **lower** | middle x 128, y 35 and 50 | fonts | always |

All use the colours `HUD/Cell/HUD_UI_palette`.

- **Speed** (`Speedometer::update`, `Player::update`): the way between the car's places in two updates x 60 x 3.6, rounded down to whole km/h, without a unit. It is not the speed the car is driven with:
  after a crash or a landing the two can be 50 km/h apart. Zeros in front are left out. Three digits at most: past 999 the first one stays 9.
- **Laps** (`LapCounter`): each digit has a width of its own, the stroke 6. From right to left: number of laps, stroke, lap. The ten widths are in the game's program (`lapDigitWidths`, `src/hud/lap_counter.cpp`);
  we read them out of the visitor's ROM (`tmds-core/src/hud.rs`).
- **Times** (`SplitTimeDisplay::redraw`, `HudTimer::updateDigits`): `00:16:71`, always minutes, seconds, hundredths, all rounded down. A digit of the split takes 10 pixels, a colon 5, and there is a place of
  10 for a sign in front. In the race clock it is 15 and 8, without a sign.
- **While the countdown runs the clock shows `--:--:--`** (`hudTimerSetCountDown`).

### 5.1 The split (`raceHudShowSplitGhost`)

The first line is the clock at the checkpoint, white (cells 26-35, colon 36). The second is that minus the time of a ghost at the same point:

| Difference | Colour | Cells |
|---|---|---|
| 0 or less: ahead | cyan, with `-` | digits 0-9, colon 10, sign 12 |
| more: behind | red, with `+` | digits 13-22, colon 23, sign 24 |

- The ghost is the **target**: the medal that was chosen before the race, else the next one that the best time does not beat (`raceHudSetupTargets`, `getNextTargetTime`). Without a ghost its time counts as 0.
- `splitFrames` is 120, and the update that sets it counts down already. So the split is in 119 pictures.
- The end of a lap is a checkpoint like others. The finish shows a split, too, against the ghost's finish time.
- **What it shows depends on the kind of race** (`raceHudOnCheckpoint`, `raceHudShowSplitGhost`, `raceHudShowClock`, `raceHudShowRetries`; code):

| Race | Split | Lower screen |
|---|---|---|
| Quick race and campaign, against a medal | time and difference | clock |
| Track of the player's own (`difficulty` 6) | time only | clock |
| Platform track | none | **retries instead of the clock**, and they blink at the finish |
| Several players in turn | time, and the difference to the best other one, if there is one | |
| Several consoles | time only | |
| Puzzle, and test drive in the editor | none | clock, or retries on a platform track |

### 5.2 The finish (`raceHudOnFinish`)

The clock stops, and it **blinks**: 10 updates off, 10 on, for 1000 updates (`HudTimer::update`; it is there in the first 9). If the time is a new best one, it is put in the place of the best time, which
blinks as well. On a platform track the same goes for the number of retries, whose word stays, and for *Best* below it, where the word blinks as well (`RetriesPanel::update`). Compared with pictures of the running game (`the_retries_are_the_games`): the number
of retries in 162 moments of a drive with 2 of them; and that they and *Best* with its word are there and away in the same pictures as ours, from 64 updates before the finish to 25 after it. That is one gap of ten updates and the beginning of what
follows: after that this car is over the line again (below). The rest of the 1000 updates is from the code.

**Known difference.** On a track without laps **every** crossing of the finish line calls `raceHudOnFinish`, also after the finish (`RaceState::onFinishLine`), and then the 1000 updates begin anew. So the blinking of a car that rolls back over the line in
the run-out is out of step with ours from there on, by less than ten updates. (measured) PlatformA1 does that 26 updates after its finish.

### 5.3 The panels (`src/graphics/hud_backing.cpp`)

One texture, `speedobg` of the model `HUD/Backing` (64 x 32, black, about a fifth opaque, round corners), is stretched over quads under the digits. Upside down, and that of the laps also mirrored.

| Panel | Left, top, width, height | When |
|---|---|---|
| Speed | 197, 154, 64, 32 | always |
| Laps | -21 (-6 from 10 laps on), 154, 79, 32 | more than one lap |
| Split | 48, 0, 132, 60 | with the split |
| Split without a difference | 48, 3, 132, 35 | the same |

The panels of the speed and of the laps reach over the screen's side, so their outer corners are not to be seen. The height is laid out with 43 instead of 42.67 units for a pixel, so that all of them are
0.8 % taller than here, seen from the middle of the screen.

## 6. The race display in our picture

**There is only one picture**, and what the game has on its lower screen has to be on it, or is left out.

- **The clock is ours in its place and its digits.** The game's black ones are made for a white card, which would hide a large part of the picture. We take the white digits and the panel of the game's own
  split time and put them into the lower left corner, cut off at the side like the panel of the laps. On a track with laps it is above that.
- **Target, best time, track and author are left out.** They are in the app's own panels. That holds for a puzzle, too, where the game's target is gold and *Best* the time in the save (`src/overlay2/ov002_race_hud.cpp:1038`).
- **On a platform track the retries are where the clock would be,** as on the game's lower screen: its word *Retries* in its own font (`Font20`, there black on white, here white), and the number in the digits of the speed. They blink
  at the finish as the time does, and there is no split. For a ghost that is watched they go up in the picture in which the car jumps back, by its buttons, or else by the jumps of the recording. If neither gives as many as its file says, they are
  there from the finish on. A ghost of which nobody knows them shows its time.
- **In a frame of another shape the panels go to its edges**, and nothing is bent: speed to the lower right corner, clock and laps to the lower left one, the split to the middle of the upper edge. The game's
  panels reach over the side of the screen, and so they do here.
- **The difference is to the ghost that the person has chosen to compare with**, which can be one of their own, and it is there on every track. In the game it is a medal, and on tracks of one's own there is none
  (5.1). Without a ghost, only the time is shown.
- **For a ghost that is watched the display is ours altogether:** the game has it for whoever drives. In a replay it takes no notice of checkpoints (`raceTrackOnCheckpoint`), and the results lie over it. The speed is
  then worked out from the way between two records, by the game's own formula for ghosts ([ghosts.md](ghosts.md)).
- **Where the race stands the final time is always there**, also if somebody pauses while it blinks, so that it can be read. In a film it blinks by its step.
- `effects.get` and the card tell two things apart: how sure something is (`how`; the display is `partly_ours`, because of the clock), and whether the game has it there at all (`in_the_game`).

## 7. Fades from and to white (`src/graphics/brightness_fade.cpp`)

One brightness for all that is on a screen, the race display as well: 0 is normal, `0x1000` is white. A fade moves it by `0xF6` in every frame of the console, so it takes 17. The console knows 16 steps
(`setBrightness`, brightness >> 8): each colour goes so many sixteenths of the way to white. In the pictures it is that, to a fifth of a sixteenth, in all 16 steps and on both screens.

| | When | What there is |
|---|---|---|
| **To white** (`RaceModeRace::update`) | 100 updates after the player's finish | the race **stands still**, picture and numbers, for all 17 frames |
| **From white** (`RaceState::restart`) | right after that | the results, and behind them the **replay**, which begins at step 0 without a countdown |
| **From white** | after "Retry", which also goes to white | the menu "Select an Opponent", with the start behind it |

- **A race itself never fades in,** but for a platform track after *Retry* (below). When the opponent is chosen (`GhostSelectScreen::leave`) it begins at normal brightness, the first time and every other time. (An earlier version of this document had it come from white
  after the results. That was a wrong conclusion from `RaceState::restart`, which also runs behind the menus.)
- **From white it is quicker than it should be:** both times the game has just loaded something and makes up for the frames, so the pictures are white, then 11, 11 and 1 sixteenths, then normal. That is four frames, not 17.
- **On a platform track** there is no menu for an opponent: after *Retry* the countdown itself comes from white, over 17 updates. Ours begins without a fade there, too: whoever presses Restart wants to drive.
- Restarting with the button (Y) or going back to a checkpoint (X) does not fade.

Measured with `StadiumA1-fades`, 226 pictures of both screens from the finish to the next race.

**In our app:**

- **For whoever drives** a race begins without a fade, as in the game. After its end it goes to white in 17 updates, and comes back from white behind the card with the results. The game has a replay there, we have the
  last picture, and we take 17 updates for that, too. The card is there from the start of that, and every button works at once.
- **For whoever watches** a race comes from white where its timeline begins, over the first 16 steps, as the game's replay does; in the game that is quicker. With the countdown it is ours altogether.
- It depends on the step alone (`State::white`), but for that after a drive, where no steps go by any more. **For a person** (`Audience::Person`) it is only there where the race plays from its start at the game's speed: whoever
  goes into its first steps by a step or a jump, or looks at them slowly, wants to see them. A pause changes nothing, so going on does not flash. A video never has it: it
  could only be at the beginning, and chats and folders would show a white picture of the video.

## 8. The turning sky (`trackSceneUpdateSky`, `src/overlay2/ov002_track_scene.cpp:375`)

Only the three skies of the day turn ([tracks.md](tracks.md) 4.2, 4.3). Every update of the race adds `skySpinSpeed` to the angle: 2 in Stadium, 1 in Desert and Rally. A pause stops it, a restart does not turn it back.
Compared with the game in all 6255 steps of three drives by day (`the_sky_turns_as_fast_as_the_games`).

**In our app** the angle belongs to the step: how far it has turned since the countdown began, from the angle in the track's file. So a moment always has the same sky, also in a film. How fast it turns is exact;
where it stands is ours: in the game it depends on how long the menu was open. While the race stands so does the sky, and nothing is drawn for it alone.

**Which time of day the game shows.** In a normal race it does not go by the track's file: each profile goes round sunrise, day and sunset with every race that it starts. So all pictures from a new profile are at sunrise,
whatever the track, and those by day (`*-daytime`) were set to it ([emulator-trace.md](../studio/emulator-trace.md)). Our tests compare at the time of day that the pictures have.
