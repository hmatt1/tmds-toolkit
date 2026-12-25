# Driving on a phone (R3.1)

How somebody drives with two thumbs, and what else a phone needs for it. The keys and the pad are in [scripting.md](scripting.md) and in the app's card *Keys*; the drive itself is the same whoever presses.

**State:** steps 1 and 2 are built, and have been tried on no phone yet ([what to try](#to-try-on-a-phone)). The other steps are at the end.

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
- **The one choice**, *Gas by itself*: a thumb for each side, and the brake above both. The first thumb steers on, and a second one lets go of the gas for as long as it is down. It does not brake: thumbs overlap 4 to 5 times a minute when they change sides, and a brake that is held at a standstill goes backwards. So a thumb on each side is also how one stands still, as the platform tracks want it. It is **off at first**: easier, but slower, since every good drive lets go of the gas. A drive has the game's own buttons, with the gas as a thumb would hold it, and nothing else is stored. Keys and pads keep their own gas, behind the finish there is none, and a pause is not ended by it.

A thumb that lands up to 48 points beside a field means it: nobody looks where it lands. In the picture nothing is meant, and a small button has to be hit.

A finger keeps what it has begun, also when it leaves its field or slides over the picture. What a call, a notification or the system takes away counts as lifted. Nobody tells of every end. So all fingers are forgotten when the page is hidden or loses the keyboard, and when the phone is turned, or a thumb on the gas could be on the brake then; and in a browser each touch event says which fingers are really there, and any other is gone. If the page was in the background, the race is paused, as it is with keys.

## Where things are

The game's clock and speed are in the lower corners of the picture, where the thumbs are. So **nothing lies over the picture**:

- **On its side** the fields are left and right of it. On 844 x 390 that leaves 499 x 374 points for the picture: the shape of the DS screen, so nothing is missing that the game shows.
- **Upright** they are below it.
- **While somebody drives by touch** the rest of the app is gone: the row of views, the line at the bottom, the bar with its buttons. 
While the race stands, in a pause or after the finish, the fields and buttons **stay where they are**; what does nothing then is paler, and *Resume* is where *Pause* was. A bar under the picture has *Stop*, *Sound* with an arrow as wide as a thumb for the card in which each sound has a switch, the music first, and *Against*. A card that comes up under somebody's fingers does nothing until all of them are lifted. *Keys* and *Physics* are not there: they are for a keyboard and a large screen. The app's own bars come back if there is a problem to tell of. In the app for the computer the line that says that programs can join ([scripting.md](scripting.md) 8.4) stays above all of it, also while the race goes on: it would move the fields each time it came and went.

**After the finish** ([hunting.md](hunting.md) 3), when the drive is stored by itself:

- Gas and brake do nothing any more, so their whole field is one large **Restart**: the thumb that was on the gas drives again. Only after a second, and only for a finger that comes down after that: whoever has just come over the line still means the gas, and taps it once more. It doesn't wait until the car stands, or quick tries would be slower.
- **Watch** is where *Pause* was, and *Stop* asks nothing. The phone's "back" does the same as *Stop*, also while the car still rolls: there is nothing to pause any more, and the drive is stored all the same. The next "back" leaves the track.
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
| *Back*: Android's gesture and button, the iPhone's swipe from the edge | **no page can switch it off.** So while something is open the app has an entry of its own in the browser's history (`back_web.rs`), and "back" closes the last thing that has opened: a list, a card, a sheet, another page; and it pauses a race that runs. From a page it leads to the one before, up to *Home* ([layout.md](layout.md) 3). There is no entry on *Home*, and "back" leaves, as everywhere. A page that was opened from another one, as the recycle bin from the library, has an entry more; so has a test drive over the builder, and the builder over the list, and in the block editor the test drive, the tab *Ground* or a chosen point, and the editor itself. A browser jumps over an entry that a page adds without a touch, so it is added only after one: twice "back" without touching anything in between can leave the page. **It asks first in the middle of a race**, and if a drive is not stored; so it does when the page is loaded again. Safari on the iPhone probably never asks: Apple doesn't promise it, and nobody has tried. On an iPhone there is an entry only if there is a page before this one, since else nobody can swipe back at all. The steering keeps 20 points more away from the edge when the phone is held upright; on its side Safari's own distance for the notch has to do |
| Notch and rounded corners | Safari keeps the page out of them by itself as long as nobody asks for them (`viewport-fit`), and we don't |
| Full screen | Android: possible after a tap, and then the picture can be held sideways, too (step 3). [No iPhone can do it](https://bugs.webkit.org/show_bug.cgi?id=328773) for a page |
| Focus | a page gets it only when a finger is lifted. So fingers count without it, unlike keys |
| How soon a finger counts | eframe tells of it one picture later than of a key: it runs the app at `pointerdown`, before `touchstart` has said which finger it was. So `touch_web.rs` listens to `pointerdown` itself, before eframe |
| The graphics card | phones take it away from pages in the background. The canvas is white then, whatever the app draws, so the page itself says it, with a button to reload. It listens for that beside the app, and also says it if the card has finished nothing for 20 seconds while somebody looks (`index.html`), and takes that back if it answers after all: now and then nobody was told |
| Making the page larger | eframe keeps two fingers for the app, which zooms the track with them. For people who see badly the way is the phone's own magnifier for now; larger text in the app would be a choice of its own |

## The rest of the app on a phone

A window is a phone's if it is narrower than 560 points (upright), or if nobody has a mouse there and it is lower than 700 and wider than high (on its side): that also holds for small tablets and phones that unfold. In both the picture comes first, and around it is only what a thumb needs (`phone.rs`, `tracks/on_phone.rs`). As an installed app there are no browser bars, and all of the height they took goes to the picture; it works down to 360 x 560 and 640 x 300.

With a mouse a low window keeps the usual layout with everything in it, as a laptop with large letters has it (910 x 430).

| | Before | Now |
|---|---|---|
| Height of the picture of a race at 844 x 390 | 65 to 130 | 285 |
| Rows of buttons above it at 390 x 844 | 4 or 5 | 2 |
| The picture at 1024 x 560 without a mouse | 488 x 312 | 773 x 467 |
| The same at 884 x 640 | 348 x 316 | 633 x 547 |

- **Upright** the places of the app are in a bar at the bottom, but not with a track open: its own buttons are there, and in the row at the top are the way back, the other tracks, the details and the cameras.
- **On its side** the app's menu is a column at the left, with the way to the other races, to the details and to the cameras; *Play*, *Drive*, *More*, the ghosts and the sound are one at the right. It is held like the fields for driving.
- **Upright** the same is in two rows above the picture and one below it.
- **Finding a race:** the button with the name of the open one leads to the others. The list is below a part of the picture, or beside it, never over all of it. It moves with the thumb, and what is tapped is there, with *Drive*. *Close* is in its first row, and beside the two pages of the details also *Play* or *Pause*: the bar with it is gone then.
- **Other views** (Blocks, Cars and so on) are in a list behind the name of the one that is open. They have the usual small sizes inside: they are for looking into the game.
- **Large enough for a finger** (44 points) is everything in Tracks, the library and the first page, also on a tablet. Whether nobody has a mouse there is what the browser says (`pointer: coarse`), so a laptop whose screen can be touched stays as it is.
- **The first page** says what happens after *Add your game*: the phone shows its files. A `.zip` has to be opened there first. The page for a browser without WebGPU says what an iPhone and what an Android phone need.
- **Not on a phone:** *Fly around*, which needs keys; the physics lab; the editor of buttons on its side, below 640 points of height. Upright it is there, and small. Whoever turns the phone while editing is asked to turn it back, and nothing is lost. *More* says so in one sentence. The line at the bottom is there only if it has something to say.
- **One message at a time:** first a question, then what did not work, then what is not stored, then the newest of the rest, which is about what somebody has just done; after those what became of a drive, and last what can wait (whose the ghosts are). Each goes with *OK*, and the next one comes; *1 of 3* says that there are more. What nobody has seen yet is not cleared away when something new begins. Together they would leave nothing of the picture.
- ***Against*** is in the sheet of the ghosts, and under the picture while the race stands: without the name where there is no room for it. *Save as 3D model* is in the details; its card scrolls, with *Save* and *Close* always in sight.
- **The track builder** has the blocks in a row below the picture, and on its side in a column of two beside it; what the hand does is over the picture, there in one row. *Back* puts down a block that is being moved, leads from a test drive back to building, and then out of the builder: the track is stored by itself.
- **A new version** is told of in a line at the bottom, and on its side in the menu, where it takes nothing from the picture.
- **A single file**, as a `.glb`, is left by the way back at the top left or the phone's "back". On its side the picture has the room, and the file's facts are beside its bytes.
- **What two fingers and a double tap do** is said in the picture until somebody has dragged there.

What is only said when the mouse points at something is still never said.

## How well a phone keeps up

Nobody has measured it yet; that needs a phone.

- **WebGPU:** iPhones and iPads from Safari 26 on; Android from version 12 on in Chrome, with graphics from Qualcomm or ARM, on others not yet everywhere. The page says so where it is missing.
- **A phone has two or three pixels in a point.** The picture is then up to 1500 x 1120 pixels for a game made for 256 x 192. So a race that cannot keep up gets fewer (`tracks/fewer.rs`): 3/4 of the pixels each way, then 1/2. Only the track is drawn with fewer. What lies over it, the game's clock and speed as well, has all of them, and so have saved videos.
  - **Down quickly:** after a second in which most of the time went into pictures of more than 22 ms. It goes by that and not by the steps that came too late: the race makes those good, so a phone with 25 pictures a second has none.
  - **Up slowly:** only where a try begins, and after 20 fast seconds; if that was in vain, after 40, and so on.
  - **Not for nothing:** a slow picture can have other reasons, as a battery that is spared or a slow processor. If a picture does not get faster by a tenth, all pixels come back, and it is left at that for a minute, then two, and so on.
  - It is said once, and only if it has helped. *Fewer pixels when it is slow* switches it off, and that is remembered. The drive is the same to the last byte either way.
- **Heat:** nothing is painted while nothing moves: a track that is looked at, a race that waits, the library. Phones often have 90 or 120 pictures a second, and the game has 60 steps. So on a device without a mouse the next picture waits for the next step (`goes_on` in `host.rs`), which should leave about 65 a second. Measured in Chrome with 240 pictures a second: 80 to 100, and the processor busy 12 % of the time instead of 16 to 20. A touch is answered at once all the same.

## How it is built

`crates/tmds-app/src/touch.rs` has the places, the fingers and the painting, `tracks/by_touch.rs` the picture and the bar between them. `Hands` in `keys.rs` asks it once a turn, before time goes by, beside the keys and the pad, and gives the session the same buttons. So a drive's buttons are stored like any others, and give exactly the drive.

## Steps

1. **Built:** both fields, the small buttons, both layouts, the browser's gestures, coming and going.
2. **Built:** the rest of the app, from the first page to the start line.
3. **Built:** *Gas by itself*. Still to come: full screen and holding the picture sideways on Android.
4. **Built:** fewer pixels when it is too slow, and no pictures between two steps.

## Tests

| | |
|---|---|
| `cargo test -p tmds-app touch` | places in many window sizes; fingers that slide, leave, are cancelled, tap within one picture; a whole race on a made-up track by touch, whose buttons give exactly that drive |
| `cargo test -p tmds-app -- --include-ignored phone_tests` | with a ROM: phones and small tablets of many sizes, with and without browser bars, with a message and with the line about a stored drive, one after the other; the finish; a 3D model; how much is left for the picture, that everything is large enough, that whatever opens fits into the window or scrolls, that a list never takes all of the picture, *back*, turning, also while editing; and that a tap counts however slow the device is |
| `write_phone_review_renders` | with a ROM: pictures of the whole way at 360 x 640, 390 x 844, 844 x 390, 640 x 300, 960 x 520 and on a tablet, and what is too small in them |
| `tests/browser/blocks.py` | the same browsers and sizes, and a computer's: a block gets a hill and paint, is driven on and found again after the tab was closed at once; a track goes as a file from one browser to another; and a hill of one's own is built with, changed and deleted, and the track keeps it |
| `tests/browser/touch.py` | real Chrome and Edge as two phones, one on its side, a tablet and a small one: touches that the browser itself makes. A race is looked for in the list, driven with both thumbs, interrupted, paused by *back*, stored and driven again. It stops after some seconds; the whole race is in the first test |

## To try on a phone

1. Hold the gas and tap the steering twenty times: *Gas* stays lit.
2. Turn the phone with the gas held: the car rolls on, and does not brake.
3. With the gas held go to another app for ten seconds, and back: *Paused*, and no field is lit.
4. Rename a drive (**Details**, **Ghosts and lines**): the phone's keyboard comes, the field is still in sight above it, and what is typed is there.
5. Go *back* by the phone's own gesture or button: with a list open, with the list of the races, in the library, with the card for the sound, while the race runs (*Paused*), behind the finish, which leaves the wheel, and then with nothing open, which leads out of the track, to *Home*, and from there out of the page. Also as an installed app.
6. Android, installed: with nothing open and a drive that is not stored (*Store finished drives* off, under *Against*), and in the middle of a race that is paused: does "back" ask before the app is gone?
7. Open the page from a chat app, in the browser that it has inside: does *Add your game* find the file, and does "back" close a list?
8. iPhone, with a page before this one: two swipes from the edge in the middle of a race. The first one pauses. Does the second one ask, or is the drive gone?

Only a person with a phone can tell, too: whether the thumbs find the fields without looking, whether 26 points are right, whether the brake is better above or beside the gas, the swipe on an iPhone, heat, and how it feels.

## For the merges

What other branches bring that phones need to know of. Nothing of it is built here.

- What opens over the rest has to be known to *back*: a card of the race in `tracks/back.rs`, any other in `back` of `app.rs`.
- A new line above the bar takes its turn in `kept_line` (`tracks/drive.rs`), and tells `has_line` that it is there: the clock gives way to it.
