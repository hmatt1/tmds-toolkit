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
- **The one choice** (step 2), *Gas by itself*: a thumb for each side, both together brake. It is easier, and slower: every good drive lets go of the gas.

A thumb that lands up to 48 points beside a field means it: nobody looks where it lands. In the picture nothing is meant, and a small button has to be hit.

A finger keeps what it has begun, also when it leaves its field or slides over the picture. What a call, a notification or the system takes away counts as lifted. Nobody tells of every end. So all fingers are forgotten when the page is hidden or loses the keyboard, and when the phone is turned, or a thumb on the gas could be on the brake then; and in a browser each touch event says which fingers are really there, and any other is gone. If the page was in the background, the race is paused, as it is with keys.

## Where things are

The game's clock and speed are in the lower corners of the picture, where the thumbs are. So **nothing lies over the picture**:

- **On its side** the fields are left and right of it. On 844 x 390 that leaves 499 x 374 points for the picture: the shape of the DS screen, so nothing is missing that the game shows.
- **Upright** they are below it.
- **While somebody drives by touch** the rest of the app is gone: the row of views, the line at the bottom, the bar with its buttons. 
While the race stands, in a pause or after the finish, the fields and buttons **stay where they are**; what does nothing then is paler, and *Resume* is where *Pause* was. A bar under the picture has *Stop*, *Sound* with an arrow as wide as a thumb for the card in which each sound has a switch, the music first, and *Against*. A card that comes up under somebody's fingers does nothing until all of them are lifted. *Keys* and *Physics* are not there: they are for a keyboard and a large screen. The app's own bars come back if there is a problem to tell of.

**After the finish** ([hunting.md](hunting.md) 3), when the drive is stored by itself:

- Gas and brake do nothing any more, so their whole field is one large **Restart**: the thumb that was on the gas drives again. Only after a second, and only for a finger that comes down after that: whoever has just come over the line still means the gas, and taps it once more. It doesn't wait until the car stands, or quick tries would be slower.
- **Watch it** is where *Pause* was, and *Stop* asks nothing.
- What the app has to say (*1 finished drive is not stored*, *Ask my browser to keep them*) lies over the picture, above the clock, with buttons of 44 points. The app's bars don't come back for it, or the picture would move just when somebody has finished. On its side there is no room above the clock, so it lies over it there: the time is at the top, too.
- The bar under the picture has *Against* as well, and in its list the switches *A short countdown after a restart* and *Store finished drives*, which are on the card *Keys* otherwise. The list lies over the fields: a finger in it presses none of them.


Small buttons, at least 44 points high as Apple and Google ask for: *Restart*, *Back 2 s*, *Checkpoint*, *Pause*, *Camera* and *Horn*. *Restart*, *Back 2 s* and *Checkpoint* cost time, or on a platform track a retry and with it a medal, so they are never next to a field: there are *Pause*, *Camera* and *Horn*. **In a test drive** of a track that somebody builds ([track-builder.md](track-builder.md) 2.4) there is one more, *Back to building*, also in the row that is not next to a field. It is there all the time, and there is no *Stop* then.

Where whoever has keys is told which one helps, after a crash, on the roof, in a fall or off the track, *Checkpoint* **lights up**. Not any more behind the finish: there *Restart* is what helps, and it is large.

## When they appear

With the first touch, wherever in the app. On a laptop whose screen can be touched, the mouse presses the small buttons, too. They go with the first driving key, or when a pad is used, and come back with the next touch. That holds for a tablet with a keyboard and a laptop with a touch screen as well. Whoever never touches sees nothing new.

## The browser

| | |
|---|---|
| Double tap, pinch, pull to refresh, text selection, long press | switched off over the app (`touch-action`, `overscroll-behavior`, `user-select`) |
| Swipe back from the edge | Android: switched off. **iPhone: cannot be switched off**, so the steering keeps 20 points more away from the edge when it is held upright. On its side Safari's own distance for the notch has to do |
| Notch and rounded corners | Safari keeps the page out of them by itself as long as nobody asks for them (`viewport-fit`), and we don't |
| Full screen | Android: possible after a tap, and then the picture can be held sideways, too (step 2). [No iPhone can do it](https://bugs.webkit.org/show_bug.cgi?id=328773) for a page |
| Focus | a page gets it only when a finger is lifted. So fingers count without it, unlike keys |
| How soon a finger counts | eframe tells of it one picture later than of a key: it runs the app at `pointerdown`, before `touchstart` has said which finger it was. So `touch_web.rs` listens to `pointerdown` itself, before eframe |
| The graphics card | phones take it away from pages in the background. The canvas is white then, whatever the app draws, so the page itself says it, with a button to reload |
| Making the page larger | eframe keeps two fingers for the app, which zooms the track with them. For people who see badly the way is the phone's own magnifier for now; larger text in the app would be a choice of its own |

## The rest of the app on a phone

What stands between a visitor and a race, the worst first. Seen at 390 x 844 and 844 x 390:

1. Driving: "needs a keyboard or a gamepad". *Step 1.*
2. On its side the race has 65 to 130 points of height left, under four rows of buttons.
3. The help over the picture speaks of right-drag, wheel and arrow keys. On its side it covers all of the picture.
4. *How to drive* lists keys.
5. Most buttons are 24 to 30 points high, and close together: the boxes of the ghosts, `<` and `>`, the cameras.
6. Nine views in two rows, though somebody who wants to drive needs one. *List*, where the races are, looks like any other.
7. The line at the bottom says "Renderer: wgpu / Vulkan" and is cut off.
8. The first page says "drop the file anywhere on this window".
9. What is only said when the mouse points at something is never said.

## How well a phone keeps up

Nobody has measured it yet; that needs a phone.

- **WebGPU:** iPhones and iPads from Safari 26 on; Android from version 12 on in Chrome, with graphics from Qualcomm or ARM, on others not yet everywhere. The page says so where it is missing.
- **A phone has two or three pixels in a point.** The picture is then up to 1500 x 1120 pixels for a game made for 256 x 192. *Step 3:* if the race runs late for two seconds, the picture gets 3/4 of the pixels each way, then 1/2, and it is said once: "This phone is busy: the picture has fewer pixels now." It does not go up again in the same drive, or it would flicker. The physics always runs at the game's rate, whatever the picture does.
- **Heat:** the picture is drawn only as often as something changes, and stands while paused. *Smoother picture* is off as usual.

## How it is built

`crates/tmds-app/src/touch.rs` has the places, the fingers and the painting, `tracks/by_touch.rs` the picture and the bar between them. `Hands` in `keys.rs` asks it once a turn, before time goes by, beside the keys and the pad, and gives the session the same buttons. So a drive's buttons are stored like any others, and give exactly the drive.

## Steps

1. **Built:** both fields, the small buttons, both layouts, the browser's gestures, coming and going.
2. *Gas by itself*, full screen and holding the picture sideways on Android, larger buttons while the race stands, the reminder after a crash.
3. Fewer pixels when it is too slow.
4. The rest of the app, in the order above.

## Tests

| | |
|---|---|
| `cargo test -p tmds-app touch` | places in many window sizes; fingers that slide, leave, are cancelled, tap within one picture; a whole race on a made-up track by touch, whose buttons give exactly that drive |
| `tests/browser/touch.py` | real Chrome and Edge as a phone, upright and on its side: touches that the browser itself makes, both thumbs, double tap and pull, and the stored drive driven again. It stops after some seconds; the whole race is in the test above |

## To try on a phone

1. Hold the gas and tap the steering twenty times: *Gas* stays lit.
2. Turn the phone with the gas held: the car rolls on, and does not brake.
3. With the gas held go to another app for ten seconds, and back: *Paused*, and no field is lit.
4. Rename a drive (**Details**, **Ghosts**): the phone's keyboard comes, and what is typed is there.

Only a person with a phone can tell, too: whether the thumbs find the fields without looking, whether 26 points are right, whether the brake is better above or beside the gas, the swipe on an iPhone, heat, and how it feels.
