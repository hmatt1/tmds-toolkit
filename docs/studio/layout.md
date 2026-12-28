# Layout

How the app is arranged, and where everything is. **State: built, but for section 8.** What people can do is listed in [finding-things.md](finding-things.md); the rules for fingers are in [touch.md](touch.md).

**In short:** the app was arranged by kinds of game files (*Tracks, Blocks, Cars, Pictures, ...*), and everything that people come for was inside *Tracks*. Now it is arranged by what somebody wants to do.

## 1. The places

```
Home
|- Tracks ........... all races, platform tracks, puzzles and your tracks -> an open track
|- Replays .......... your drives, those of friends, trainings, medals   -> an open track
|- Build ............ your tracks | your blocks                          -> the builder, the block editor
|- Programs and AI .. programs that join; teaching a computer; ghosts that a program has made
|- Library .......... everything that is stored; the recycle bin; export and import
|- Explore the game . Blocks, Cars, Pictures, Sounds, Texts, Game files
'- Settings ......... what holds everywhere
```

- **Home.** At the top *Go on*: the track, or the page of the game, where somebody was the last time; the track that was built, if that was last. Below it large tiles: *Drive*, *Watch ghosts*, *Build*; smaller ones for the rest. Then what is new in the library, a click from being seen. Whoever comes from an older version has one line there in one visit, *What is new in 1.0.0*, which leads to the list of changes.
- **Tracks.** One list with a search, a picture of each track from above, the medal somebody has there and their best time. Filters: *All, Races, Platform, Puzzles, Yours*, and the environment.
- **Replays.** Every ghost that is stored, the newest first, with a picture of the track from above, its name and the time: *Watch* (there *Save as video* is beside *Drive*), *Save as a file*. Trainings are below them, and have a filter. The game's medal ghosts are a filter of the same page, and a button below the list leads there.
- **Build.** Tracks and own blocks side by side, on a phone below each other. Each half has one way to begin something new.
- **Programs and AI.** The switch that lets programs join, how to teach a computer to drive, with the trainings that are stored, and the ghosts that programs have made. It says plainly what does not work in a browser. It has the name that the owner has decided, which the guide and the answers of commands use as well; *AI* only where there is no room.
- **An open track** is what the view *Tracks* was: the picture, the list of tracks beside it, ghosts, details. It belongs to the place it was opened from.

**Why the place is called *Tracks* and not *Drive*:** an open track has the button **Drive**, which puts somebody at the wheel. With a place of the same name in the bar above it, one word would do two things on one screen. On Home, where there is no such button, the tile says *Drive*.

**Why the open track is one page and not three** (driving, watching, building each with its own): it is the same picture with the same ghosts, and whoever has just driven wants to watch, and whoever watches wants to drive. Three would each need two ways to the others.

## 2. The bar

- **On a computer** at the top: *Home, Tracks, Replays, Build, Programs and AI, Library, Explore the game*, and at the right end *+ Add file* and *Settings*. The place where one is stays marked, also with a track open.
- **On a phone, upright,** at the bottom, for the thumb: *Home, Tracks, Replays, Build, More*. *More* has the rest: *Programs and AI, Library, Explore the game, Settings, Add a file*.
- **With a track open on a phone the bar is away:** the lower edge belongs to *Play* and *Drive*, and a bar below them would be hit by mistake. The way back is at the top left, as everywhere.
- **On its side** the same is in the column at the left.
- **The line at the bottom** (*Renderer, Last load*) says nothing that people need. It is there only when it has something to say; the rest is in *Settings*, under *About*.

## 3. The way back

- **At the top left of every page but Home, below the bar:** an arrow with the name of where it leads (*< Tracks*), and beside it the name of the page.
- It leads **to where one came from**: from a track opened on Home to Home, from a track opened in Replays to Replays. From a place itself it leads to Home.
- **Out of the builder** it is the same: to the track that was open before, or, where none was, to the place.
- A phone's own "back" does the same, after it has closed what lies over the page ([touch.md](touch.md)).

## 4. Rules for every page

1. Its name says where one is, in the same words as the button that leads there.
2. **At most one main button,** in the accent colour. What is wanted less often is under *More*.
3. The same thing has the same word everywhere (section 5).
4. An empty list says what will be in it, and has the button that fills it.
5. What a finger needs to know is on the button and not under the pointer.
6. Something is set where it is seen, if it is about one picture (camera, time of day, markers), and in *Settings*, if it holds everywhere. What whoever drives needs at once (keys, sound, whom one races) is in the cards over the race as well: it is the same switch, and not another one.

7. **A message moves nothing,** since many come a moment after what they are about. On an open track, in the builder and in the block editor it lies over the picture; on every other page over the lower edge, and one that stays has room of its own below the page, so that the last line can be reached. No more than four are there at once, on a phone one.
8. **What only confirms something goes by itself,** after 6 seconds or more, by its length; not while the pointer is on it. What has an *Undo* or another button that is nowhere else stays until *OK*, and so does every mistake and everything about work that is not stored. The line about drives that are not stored can be made small over a picture, and never goes.

## 5. Words

| Word | Means | Not any more |
|---|---|---|
| **Drive** | take the wheel | *Race it*, *Play* for a drive |
| **Watch** | see a ghost on its track | *Show it*, *Watch it* |
| **Play**, **Pause** | the clock of what is watched | |
| **Ghost** | a drive that can be watched | *run*, *replay* for a single one |
| **Test drive** | a drive out of the builder, of which only the best time stays | |
| **Your tracks**, **Your blocks** | what somebody has built, wherever it is stored | *own* |
| **Save as ...** | makes a file outside of the app | *Export* for a single thing |
| **Keep** | stores something in the library | |

*Ghosts and lines* and *Programs and AI* were decided by the owner and stay.

## 6. Where everything goes

Checked against each row of [finding-things.md](finding-things.md) 1. **Open track** means: as it is today.

| What | Before | Now |
|---|---|---|
| drive a race, platform track or puzzle | *Tracks*, list | **Tracks**, a track; **Home**, *Go on* |
| race against myself; drives are stored | open track | open track; whether they are stored: **Settings** |
| medal ghosts | open track | open track; **Replays**, *Medals* |
| times at checkpoints, lines by speed | open track, *Ghosts and lines* | the same |
| why the car slid (physics) | open track | the same |
| change a drive, take the wheel in the middle | open track | the same |
| send a drive to a friend | open track; *Library* | the same, and **Replays** |
| open a friend's drive | *+ Add file*, or drop it | the same, and **Replays**, *Add a ghost* |
| many ghosts: looks, tags, table | open track, a ghost's name | the same |
| save a video | open track | the same: **Replays**, *Watch*, and it is in the bar |
| display, smoke, lights | open track, beside *Sound* | the same |
| build a track; build on one of the game's | *Tracks*, list and details | **Build**; open track, details |
| the missing blocks of a puzzle | a puzzle's details | the same |
| race on my track | builder, *More* | the same, and **Tracks**, *Yours* |
| tracks from my save | *Tracks*, *Your tracks* | **Tracks**, *Yours*, and **Build** |
| give a track to somebody | builder; *Library* | the same, and **Build** |
| make a block, change one | *Blocks*, *Change this block* | **Build**, *Your blocks*; **Explore the game**, *Blocks* |
| drive on my block | the block's page | the same |
| into the real game | `tmds`; the block's page | the same |
| blocks, cars, pictures, sounds, texts, files | the buttons at the top | **Explore the game** |
| a track or model as a 3D file | details; the model's page | the same |
| my Blender model in the game | drop the `.glb` | the same |
| time of day, shapes to drive on, own words in the game's letters | *More options*; *Pictures* | the same |
| scripts and AI | *Programs and AI*, at the bottom | **Programs and AI**; its card over the race: *More...* in the line that says who is there |
| library, recycle bin, export, room | *Library* | **Library** |
| language of names; what is driven against; keys; gas by itself; fewer pixels; volume | in many places | **Settings**; keys and volume also where one drives |
| how to use it; something wrong | start page, *Library* | **Settings**, *About*; start page |
| version, renderer, how long loading took | the line at the bottom | **Settings**, *About* |

**What must not change:** links (`#track=`), `--view` with its names (`Tracks` is the open track, `Files` the game's files), all commands and their names, and what is remembered. A link, `--view` or a file that is dropped leads straight to its page, past Home. What was remembered as the last view is what *Go on* leads to.

### What came with the merge for 1.0.0

| What | Where |
|---|---|
| **Trainings**: one row above the ghosts of a track, with a card (colours, lines, a slider, *Keep this one*) | open track, *Ghosts and lines*; in the lists of **Replays** and **Programs and AI** a row of their own, *Watch* opens the track with them |
| opening a `.ghostpack`; packs that are stored | **Replays**, *Add a ghost*, which takes both; **Programs and AI**, *Add a training*; or drop it; **Library** as a kind of its own |
| how to train one (`docs/training.md`: a program for Python) | **Programs and AI**, a link beside that to the guide for scripts |
| the page of a track of Nations Forever | a page of its own like that of any file that is opened; its track is then among *Your tracks* |
| ***Into the real game*** from a track, and from a block | where *Share it* is: in the builder under *More*; **Build**, beside each track; the page of a block |

## 7. How it was built

In one go, since the bar needs all of its places at once: the open track is the view *Tracks* as it was, and the places are pages above it (`places.rs`, `tracks/pick.rs`). Whatever opened a track, a ghost or a file before still does so in the same way.

## 8. Later

- **A filter by track** in *Replays*.
- **The list beside an open track** repeats *Tracks*, with *Build a track*, *Your tracks* and *Names in*. With *Tracks* it could be shorter, or closed at first.
- **What is new** on Home without what somebody has seen already.
- **Pictures of tracks out of saves and of puzzles without a start:** the latter have none, as there is nothing to drive on.
- **Words** of section 5 in the builder: *Race it* could be *Drive on it*.
- **The pictures in the README and the guide** show the old bar.

- **Nobody has watched a newcomer yet.** Three people who do not know the app, with three tasks (*beat the bronze ghost; show me your last drive as a video; build a track with a jump*), would say more than this page.
- Pictures of the tracks are drawn from above, out of the shapes that cars drive on. Pictures as the game draws them would be nicer and cost seconds for each track.
