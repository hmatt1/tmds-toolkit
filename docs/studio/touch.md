# Driving on a phone (R3.1)

How somebody drives with two thumbs, and what else a phone needs for it. The keys and the pad are in [scripting.md](scripting.md) and in the app's card *Keys*; the drive itself is the same whoever presses.

**State:** step 1 is built, and has been tried on no phone yet ([what to try](#to-try-on-a-phone)). The other steps are at the end.

## What the game asks of the fingers

It has only left, right, gas and brake, each on or off. From the buttons of 90 good drives, one on each race (`tools/emulator-trace`; found by a program, so their shortest taps are shorter than a thumb's):

| | |
|---|---|
| Gas | held 92 % of the time, and let go in **every** drive, about 24 times, mostly for a few steps |
| Brake | 2 % of the time. **Never together with the gas** |
| Steering | 60 % of the time, in 2.3 turns a second. Half of them are 10 steps or shorter (0.17 s) |
| From one side to the other | 1.6 times a second, half of the time within 4 steps (0.07 s) |

So one thumb is enough for gas and brake, and the other one has to get from left to right **without being lifted**.

## Steering

Three ways, tried with those drives and a made-up thumb that needs 5 steps to go down or up. How much of the time the car would be steered otherwise than wanted:

| | |
|---|---|
| Two fields with a fixed border | 6.3 % |
| One field whose border comes along with the thumb | 5.4 % |
| A thumb for each side, and the gas by itself | 2.2 % |

The thumb's numbers are guesses. With others (4 or 7 steps) the order stays the same. A slider with half steering makes no sense: the game has none.

- **The usual way:** the left thumb steers in one field. It lands on the left or right half, and that is the side. From then on the border follows it at 26 points, so 26 points back are the other side, wherever the thumb is. Lifted, the car goes straight. The right thumb has the gas, and the brake above it; it slides between them.
- **The one choice** (step 3), *Gas by itself*: a thumb for each side, both together brake. It is easier, and slower: every good drive lets go of the gas.

A thumb that lands up to 48 points beside a field means it: nobody looks where it lands. In the picture nothing is meant, and a small button has to be hit.

A finger keeps what it has begun, also when it leaves its field or slides over the picture. What a call, a notification or the system takes away counts as lifted. Nobody tells of every end. So all fingers are forgotten when the page is hidden or loses the keyboard, and when the phone is turned, or a thumb on the gas could be on the brake then; and in a browser each touch event says which fingers are really there, and any other is gone. If the page was in the background, the race is paused, as it is with keys.

## Where things are

The game's clock and speed are in the lower corners of the picture, where the thumbs are. So **nothing lies over the picture**:

- **On its side** the fields are left and right of it. On 844 x 390 that leaves 499 x 374 points for the picture: the shape of the DS screen, so nothing is missing that the game shows.
- **Upright** they are below it.
- **While somebody drives by touch** the rest of the app is gone: the row of views, the line at the bottom, the bar with its buttons. 
While the race stands, in a pause or after the finish, the fields and buttons **stay where they are**; what does nothing then is paler, and *Resume* is where *Pause* was. A bar under the picture has *Stop* and *Sound*, with an arrow as wide as a thumb for the card in which each sound has a switch, the music first. A card that comes up under somebody's fingers does nothing until all of them are lifted. *Keys* and *Physics* are not there: they are for a keyboard and a large screen. The app's own bars come back if there is a problem to tell of.

Small buttons, at least 44 points high as Apple and Google ask for: *Restart*, *Back 2 s*, *Checkpoint*, *Pause*, *Camera* and *Horn*. *Restart*, *Back 2 s* and *Checkpoint* cost time, or on a platform track a retry and with it a medal, so they are never next to a field: there are *Pause*, *Camera* and *Horn*.

Where whoever has keys is told which one helps, after a crash, on the roof, in a fall or off the track, *Checkpoint* **lights up**.

## When they appear

With the first touch, wherever in the app. On a laptop whose screen can be touched, the mouse presses the small buttons, too. They go with the first driving key, or when a pad is used, and come back with the next touch. That holds for a tablet with a keyboard and a laptop with a touch screen as well. Whoever never touches sees nothing new.

## The browser

| | |
|---|---|
| Double tap, pinch, pull to refresh, text selection, long press | switched off over the app (`touch-action`, `overscroll-behavior`, `user-select`) |
| Swipe back from the edge | Android: switched off. **iPhone: cannot be switched off**, so the steering keeps 20 points more away from the edge when it is held upright. On its side Safari's own distance for the notch has to do |
| Notch and rounded corners | Safari keeps the page out of them by itself as long as nobody asks for them (`viewport-fit`), and we don't |
| Full screen | Android: possible after a tap, and then the picture can be held sideways, too (step 3). [No iPhone can do it](https://bugs.webkit.org/show_bug.cgi?id=328773) for a page |
| Focus | a page gets it only when a finger is lifted. So fingers count without it, unlike keys |
| How soon a finger counts | eframe tells of it one picture later than of a key: it runs the app at `pointerdown`, before `touchstart` has said which finger it was. So `touch_web.rs` listens to `pointerdown` itself, before eframe |
| The graphics card | phones take it away from pages in the background. The canvas is white then, whatever the app draws, so the page itself says it, with a button to reload |
| Making the page larger | eframe keeps two fingers for the app, which zooms the track with them. For people who see badly the way is the phone's own magnifier for now; larger text in the app would be a choice of its own |

## The rest of the app on a phone

A window is a phone's if it is narrower than 560 points (upright), or lower than 460 and narrower than 1000 (on its side). In both the picture comes first, and around it is only what a thumb needs (`phone.rs`, `tracks/on_phone.rs`). As an installed app there are no browser bars, and all of the height they took goes to the picture; it works down to 360 x 560 and 640 x 300.

| | Before | Now |
|---|---|---|
| Height of the picture of a race at 844 x 390 | 65 to 130 | 285 |
| Rows of buttons above it at 390 x 844 | 4 or 5 | 2 |

- **On its side** the app's menu is a column at the left, with the way to the other races, to the details and to the cameras; *Play*, *Drive*, *More*, the ghosts and the sound are one at the right. It is held like the fields for driving.
- **Upright** the same is in two rows above the picture and one below it.
- **Finding a race:** the button with the name of the open one leads to the others. The list is below a part of the picture, or beside it, never over all of it. It moves with the thumb, and what is tapped is there, with *Drive*.
- **Other views** (Blocks, Cars and so on) are in a list behind the name of the one that is open. They have the usual small sizes inside: they are for looking into the game.
- **Large enough for a finger** (44 points) is everything in Tracks, the library and the first page, also on a tablet. Whether nobody has a mouse there is what the browser says (`pointer: coarse`), so a laptop whose screen can be touched stays as it is.
- **The first page** says what happens after *Add your game*: the phone shows its files. A `.zip` has to be opened there first. The page for a browser without WebGPU says what an iPhone and what an Android phone need.
- **Not on a phone:** *Fly around*, which needs keys; the physics lab; the editor of buttons on its side. Upright it is there, and small. The line at the bottom is there only if it has something to say.

What is only said when the mouse points at something is still never said.

## How well a phone keeps up

Nobody has measured it yet; that needs a phone.

- **WebGPU:** iPhones and iPads from Safari 26 on; Android from version 12 on in Chrome, with graphics from Qualcomm or ARM, on others not yet everywhere. The page says so where it is missing.
- **A phone has two or three pixels in a point.** The picture is then up to 1500 x 1120 pixels for a game made for 256 x 192. *Step 4:* if the race runs late for two seconds, the picture gets 3/4 of the pixels each way, then 1/2, and it is said once: "This phone is busy: the picture has fewer pixels now." It does not go up again in the same drive, or it would flicker. The physics always runs at the game's rate, whatever the picture does.
- **Heat:** the picture is drawn only as often as something changes, and stands while paused. *Smoother picture* is off as usual.

## How it is built

`crates/tmds-app/src/touch.rs` has the places, the fingers and the painting, `tracks/by_touch.rs` the picture and the bar between them. `Hands` in `keys.rs` asks it once a turn, before time goes by, beside the keys and the pad, and gives the session the same buttons. So a drive's buttons are stored like any others, and give exactly the drive.

## Steps

1. **Built:** both fields, the small buttons, both layouts, the browser's gestures, coming and going.
2. **Built:** the rest of the app, from the first page to the start line.
3. *Gas by itself*, full screen and holding the picture sideways on Android.
4. Fewer pixels when it is too slow.

## Tests

| | |
|---|---|
| `cargo test -p tmds-app touch` | places in many window sizes; fingers that slide, leave, are cancelled, tap within one picture; a whole race on a made-up track by touch, whose buttons give exactly that drive |
| `cargo test -p tmds-app on_phone` | with a ROM: eight sizes of phones and two of tablets, with and without browser bars; how much is left for the picture, that everything is large enough and within the window, that a list never takes all of the picture, turning |
| `write_phone_review_renders` | with a ROM: pictures of the whole way at 360 x 640, 390 x 844, 844 x 390 and on a tablet, and what is too small in them |
| `tests/browser/touch.py` | real Chrome and Edge as two phones, one on its side, and a tablet: touches that the browser itself makes. A race is looked for in the list, driven with both thumbs, interrupted, kept and driven again. It stops after some seconds; the whole race is in the first test |

## To try on a phone

1. Hold the gas and tap the steering twenty times: *Gas* stays lit.
2. Turn the phone with the gas held: the car rolls on, and does not brake.
3. With the gas held go to another app for ten seconds, and back: *Paused*, and no field is lit.
4. Rename a drive (**Details**, **Ghosts**): the phone's keyboard comes, and what is typed is there.

Only a person with a phone can tell, too: whether the thumbs find the fields without looking, whether 26 points are right, whether the brake is better above or beside the gas, the swipe on an iPhone, heat, and how it feels.
