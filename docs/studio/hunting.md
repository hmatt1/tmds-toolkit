# Hunting a track

Design, reviewed. **Built so far: the keys on the buttons, Checkpoint, and the hint after a crash** (5), **storing by itself** (3, what came out differently is in 3.1), **my best, *Against* and *Mine*** (6.1), **and R from anywhere, the short countdown and the tries** (6.2). For somebody who drives the same track fifty times to be a tenth of a second faster. The recycle bin
([library.md](library.md#15-the-recycle-bin)) has to be live before the rest: nothing here deletes, it only moves things there.

## 1. In short

- **Every finished drive is stored by itself.** No card, no question. One line says the time, what it is worth, and that it is stored.
- **R drives again, from anywhere,** also after the finish and while watching.
- **You race your own best,** see how many tries it has been, and a new best is celebrated in one line.
- **No finished drive is ever lost silently,** also when nothing can be stored.
- **Hundreds of drives stay out of the way:** the best and the newest five are on the track, the rest is in the library, by track, and can be tidied up in one step.

## 2. How quickly one is driving again

Measured with `4ef4352` in Chrome without a window, four times each, on a computer that was busy with other things:

| | The new start is on the screen | The clock runs |
|---|---|---|
| R just behind the finish line | with the next picture | after 3.05 s |
| R with the card open | with the next picture | after 3.05 s |
| R underway | with the next picture | after 3.05 s |
| **Leave**, then the button **Drive** | with the next picture | after 3.06 s |
| R while watching | nothing happens | |

So the app costs nothing. **All of it is the game's countdown,** 181 steps. What costs time today is what comes before R: reading the card, deciding whether to keep the drive, finding the way back from watching.

**Aim:** with the next picture from everywhere, and **one second** to the start instead of three.

**A short countdown after R.** The first two seconds are worked out at once (121 steps, 0.2 ms), and one sees only the last one: *1*, *Go*. The drive has these steps in it like any other, so the ghost is as long as every other and starts at the same moment.

**Does a car start as well?** Tried on all 90 races, with the car compared to the last bit at every step of the first four seconds:

| Held before the "go" | Against the same held for all three seconds |
|---|---|
| Gas or brake for one second, for 0.2 s, or only from the "go" on | **the same in all 90** |
| Steering for one second | not the same: what the car feels of the steering follows slowly. After 1.7 s it is all there in 60 races, in the other 30 only at the end |

So the gas needs no time, and whoever steers straight away loses nothing if the two seconds are worked out **with the pedals and the steering that are held when R is pressed**: who holds a direction then has all of it. Only who begins to steer in the last second has less of it than with three. The switch says so:
*A short countdown after a restart. If you like to turn the wheels before the start, switch it off or hold the key while you press R.* (Steering came out differently: 6.2.) It is in **Keys**, on, and stays. The first drive on a track, and **Drive**, keep the whole countdown.

## 3. Storing by itself

- **Stored is** what the person has driven to the finish.
- **When: wherever the session asks for a finished drive** (`Session::finished`), so that no way out is forgotten: the car has rolled out; R; **Back 2 s** from behind the line; **Leave**; another track; a closed game; *Drive from here*; a program that takes the wheel; a page that is hidden or closed.
  It is one function, and it takes the drive as it is. It never goes through `keep`: with a run open that would put the drive into the run. What somebody drives for a run is the run's, as today, and stored by itself besides.
- **Every finished drive is held in the window until it is written.** A drive of 30 seconds has 36 KB; a thousand of them are no burden. Not one or two of each track (`State::held`), but all.
  - *Stored as Drive 42* is only said once it **is** written; in a browser: once the browser has taken it ([library.md](library.md#72-limits-and-clearing) 7.2). Until then: *Drive 42 is being stored.*
  - If it cannot be written, it is tried again after each finish, when the bin was emptied or something deleted, and when somebody comes back to the window.
  - **One line stays until that is done,** also after R and on other tracks: *28 drives are only here.* **Save them as a file** · **Empty the bin (38 MB)**. The file is a library with these drives in it. The warning before the page is left has the same number.
- **The switch** *Store finished drives* is in the bar while one drives. It is on, and stays as somebody leaves it. With it off, or with the library's box unticked, everything is as today: the card with **Keep it**. Then, too, all finished drives are held until somebody decides or closes the window.
- **Unfinished drives are not stored.** There is no switch for that at first.
- **Drives of programs** are not stored by themselves. If a program keeps one, lists say *driven by a program* (`Block::driven_by_program()`), and it is **never** a best time, a try, or raced as *my best*.
- **Names** go on as today: Drive 42.

**What it says**, under *Finish!*, until R or for eight seconds; nothing has to be clicked:

| | Line |
|---|---|
| A new best | **New best, 0:00.42 faster** · stored as Drive 42 |
| As fast as the best | As fast as your best · stored as Drive 43. *The earlier one stays the best.* |
| The first finish | **Your first time here: 0:17.58** · stored as Drive 1 |
| Not faster | 0:00.18 slower than your best · stored as Drive 43 |
| A medal is near | …· 0:00.05 to gold *(only if less than half a second is missing)* |
| A new medal | **First gold here** · 0:00.42 faster · stored as Drive 42 |
| Not driven in one go (6) | 0:17.02 with going back · stored as Drive 44 |
| No room | 0:17.40 · **not stored: there is no room** *(and the line above, which stays)* |
| Storage refused, box unticked | the card of today |

**Watch it** is in the row of buttons then, and **Pause** is grey. After the first drive that is stored in a browser, the line has **Ask my browser to keep them** once (library.md 7.2): it is the moment at which somebody has something to lose.

### 3.1 What came out

Built is all of 3, the lines about the best time with 6. In the code: `finished.rs` in the session, `library/hunting.rs` and `tracks/finish_line.rs` in the app.

| Design | Built, and why |
|---|---|
| All finished drives are held in the session | Until the app has taken them, and besides until they are written. The app makes each a ghost that is *only open*, which there was already: so it is named in every question, it is on the Library page, and it comes onto its track, written or not |
| With the switch off all finished drives are held, too | As before: the last and the fastest of each track. The published rule for them is newer than this design |
| *Store finished drives* is in the bar | It is on the card **Keys**, beside *Remind me of the keys*: the row is full at 1,000 points, and nobody switches this twice |
| **Watch it** in the row, and **Pause** grey | **Watch it** is in the place of **Pause**: no button more |
| The line under the finish is there for eight seconds | Until R, going back or leaving. The picture stands then, and whoever has looked away has not missed it |
| *28 drives are only here* | *28 finished drives are not stored: your library is full.* Everywhere it is **stored** or **not stored**. With what helps: **Empty the bin**, or **Make room…** if the library has its 1,000 things |
| | **Nothing that comes by itself changes the size of the picture while somebody drives.** Messages lie over it, and come when the car stands; the line above comes at once, without its buttons, and so does a question that somebody waits for |
| | A pause, a window without the keyboard and a hidden page behind the line hand the drive over as well: whoever stands there is done with it |
| **Watch it** in the place of **Pause** | A click there does nothing for the first half second: it was meant for the other one |
| Each drive is written when it is finished | One after the other, in their order, and not the next one before the last is there. If one fails, the others wait with it |
| By touch ([touch.md](touch.md)) | Behind the line gas and brake give their place to one large **Restart**, after a second, for a finger that comes down then. **Watch it** is in *Pause*'s place, **Stop** asks nothing, *Against* and the switch are in the bar under the picture. Messages lie over the picture there as well |
| Only a gamepad | Nothing that comes by itself needs a click, and RB drives again. **Watch it**, **Stop** and the lists need a mouse for now |
| A page that is closed right behind the line | A browser's database answers too late then. The drive goes into `localStorage`, which takes it at once, and the next visit stores it and says so. It is only there from the moment the tab is hidden until everything is written, and *Forget everything* takes it along. Chromium writes `localStorage` to the disk only some seconds later, or up to a minute: if the whole browser is killed or crashes within that time, this drive is lost. A version before this one doesn't know of it: if it is the next one to be opened and forgets everything, that one drive stays, without a name |
| The library's list can't be read | Then all finished drives are held and named (*not stored*), and the list is read again after each finish. Nothing goes into `localStorage` meanwhile, since nobody knows yet whether the box is ticked. Two drives can have the same name afterwards, as with two windows (8) |
| | The window of the desktop program waits until the drive is written, and closes by itself. It asks only if that can't be done |

Where there is less room in `localStorage`, the newest are left there and the next visit says how many are missing, and that the tab they were driven in may still be open. A place is only emptied if it is as it was read: the other tab may be there still. What begins in another way is a newer version's and stays. **The text begins with `finished 2` as soon as one of the drives is on a track that somebody has built:** a version with hunting and without the builder reads only `finished 1`, would take such a line for a broken one, and empty the place with it. Whether anything is left there is for the library's box alone, not for the switch. **Known limit:** a drive that waits there and is stored, and then deleted for good in another tab before the place is emptied, comes back once.

**A full library** (1,000 things outside the bin, until an export can be several files; **the last 50 places are not for drives that are stored by themselves,** so that a library full of them keeps out no track that somebody has built; the line says so: *the last 50 places in your library are kept for tracks you build*): nothing is lost. The line says *3 finished drives are not stored: your library is full*, **Save them as a file** and **Make room…** are beside it, and as soon as something is moved to the bin the next one goes in.
**Make room…** is the beginning of tidying up (7): it shows the 100 oldest drives that nobody has touched, of all tracks, and moves them to the bin as one change with one **Undo**. How many drives can't be judged, since their track is not open, is said on the card, and they stay. The table of 7 says what stays, and all solutions of one puzzle count as one track there (3.2); besides, every drive stays that was the best when it was driven, which has the first of each medal in it. Only drives that are known to be in one go take one of these places, and nothing goes of which nobody knows how it was driven (`going` in the list). *Untouched* is a mark of its own in the list, `by_itself`: a name, looks, **Mine**, **Save as a file** or the way back out of the bin take it away for good, and what was kept by a click never has it. What the card shows is looked at again at the click. In the library
and on their tracks they are there like any other, as only open; what they are not is safe from a crash. A thousand finished drives are some six hours of nothing but finishing, so export in several files comes right after this, and before tidying up.

**On its track** are the best and the newest five of those that were stored by themselves and that nobody has touched. Whatever else is there keeps its place, with a five of its own. One that was brought there goes back when a newer one comes, by the rules of 7, and nothing takes that for removing. They come without a tick, but for the best; a tick is remembered for as long as the window is open, and is no reason to stay. **Bring all here** asks from 20 on.

**Two marks are written from now on,** so that later nobody has to guess: `from` in the list, and part 3 in the file (6).

### 3.2 The drive that solves a puzzle (built)

*Drive* in the builder is a test drive, of which only the best time stays. **On a puzzle it is more:** in the game that drive is the puzzle. So its finish is stored like any other, by the name of the solution that it was driven on (`puz/easy/0/<fingerprint>`), or of the puzzle itself if nothing is placed.

| | Built | Why |
|---|---|---|
| **The card stays,** with one line more: *Stored as Drive 12* | instead of the line of 3 | *Back to building* and *Next puzzle* have to be somewhere |
| **With *Store finished drives* off,** or where nothing can be stored | only the best time stays, with its buttons, in the solution. Nobody is asked | else everybody would be asked about a drive whenever they go back to building |
| **Nobody drives along,** and it is no try | for that there is *Race it* | the game has nobody there either |

- **Never stored:** *Drive from here*, a program's drive, and a test drive on a track of one's own. The time in the solution stays besides: it is there also when the ghost is in the bin.
- **It can always be watched,** also once the solution was changed or deleted: a stored drive on a solution has the layout in its own file (part 1 of our block, [studio-ghost.md](../formats/studio-ghost.md) 2.3). *Watch it* opens the solution as it was then, to look at and to drive on, but not in the builder. In the library it is *an earlier state of your solution of Puzzle A1*. Drives from before this (2026-12-25) have none: they wait until the solution is like that again, and it says so.
- **The layout never leaves the library.** The blocks that a puzzle gives are the game's. *Save as a file*, an exported library and `ghosts.export` leave it out (`tmds_sim::ghost::to_give_away`, asked in `State::file_of` and `bundle::write`), without a question. So somebody else needs the solution, as before. What was given away and comes back is known: the list has its hash (`library/laid_out.rs`). **A version from before does not know this rule:** it opens and keeps such a file, but if a drive is saved as a file there, the layout is in it.
- **In the code:** `Wheel::solves` in the session says which drive it is, and `persons_finish` in `kept.rs` lets it through where finished drives are stored. All that asks `Wheel::is_test` is as before.

**Making room goes by the puzzle** (`Judged` in `library/best.rs`). Every block that somebody moves makes another layout, and so another track. If each of them kept its ten best, and those on a layout that is gone could not be judged, whoever builds and drives by turns would fill the library with what nobody can clear away in one step. So:

- **All solutions of one puzzle count as one track,** also those that were changed or deleted since: of all of them together the ten best stay, the first finish, and every one that was the best when it was driven. The puzzle's best never goes. The card says so: *All your solutions of one puzzle count as one track.*
- **And the best one on each solution as it is laid out now:** that is the one that somebody races, however slow it is beside those on other layouts.
- **What follows from it:** the best drive on a layout that a solution does not have any more can go, if ten others on that puzzle are better and it was never the best of them all. Its time stays in the solution, which has those of 50 layouts, also of *Race it*: whoever drives on a solution that is here leaves the time there, in the builder or not.
- **The puzzle as it is given is a track of its own,** as before. A drive there is much slower, and would otherwise be the first to go.
- **Which puzzle it was** is in `on`, and if that is missing the car's start says it, as in [more-tracks.md](more-tracks.md) 3.7. As long as neither is known, the drive stays.
- As everywhere, what goes is in the recycle bin, with one **Undo**, until a person empties that. **If drives were waiting for that room,** they take it at once, since they are nowhere else; Undo then brings back as many as there is room for, says so, and the others stay in the bin.

## 4. R from anywhere

- While driving, paused, stopped, refused, at the finish: as today, but without a card.
- **While watching a race: R begins a drive.** It is a free key there. **Not with a run open in the editor,** and not while a text is being typed.
- **What was driven is safe before R:** a finished drive is stored already, or held.
- **F is the cameras'**, and on the pad *View (Select)* changes the camera, and the right shoulder button restarts. No new key is needed here.

## 5. Buttons, keys, the hint (built)

On branch `bin`; how it works is in [app.md](../app.md) and `tracks/drive_hint.rs`. What came out:

- **Each button has its key beside the word,** the first one that somebody has chosen, as it is printed on their keyboard; after a pad was used, the pad's. As many as fit without another row: all at 1,000 points and more, *Restart* and what else is short in a window as narrow as a phone.
- **Checkpoint** is the game's X. Until there is one to go back to, the button is called *To the start*. In a pause and behind the finish it is grey: the game does nothing with it there.
- **The hint** *Backspace: last checkpoint · R: restart* comes when the car gets nowhere for 1.5 s, lies on its roof for 1 s, or is in the air or off the track for 4 s; the limits come from 90 good drives. Once in a try, three times in a window, and not any more once somebody has used the checkpoint's key. The checkpoint, a restart and going back in time take it away, and driving on after three seconds.
- Still to come with this design: *Try 37 · best 0:17.58* beside the clock, and *Against* in the bar.

## 6. Tries, best times, whom one races

- **A try** begins when the clock does. **Back 2 s** and the checkpoint go on with the same one. *Drive from here* and programs are no tries.
- **Beside the clock:** *Try 37 · best 0:17.58*. The tries are counted for each track, over all visits.
- **My best** is the fastest finished drive of one's own on this track **that was driven in one go**. Of two as fast as each other it is the earlier one. Checkpoints count, as in the game.
- **Not driven in one go** is what somebody has gone back in (**Back 2 s**), what goes on from another drive (*Drive from here*), and what was changed in the editor. Such ghosts are stored and named, *with going back*, but are no best: nobody can drive them like that.
  - **Built.** It is written into the ghost's own block, so that it goes along with the file: **part 3, "not in one go"**, a u32 of bits: 1 went back, 2 goes on from another drive, 4 changed by hand, 8 was paused, 16 driven step by step, or a part of it; others are kept as they are. **Paused alone is still one go,** as in the game; every other bit, also one that nobody knows here, is not. Bit 15 is not set: whoever does not know the part can still drive the buttons.
    Part 1 is the track's layout, part 2 *driven by a program* (branch `training`). Without the part it is **unknown**, and nothing is said about it: that is every drive from before.
- **Whose it is** is in the list (**written since storing by itself is there**): `from`: `drive`, `file` or `program`. `program` is what a program has driven or put together here; **a ghost file that a program brings is from `file`**, since nobody knows who has driven it. Nothing of a program's is stored by itself: it is on the list when the person keeps it. Without it (every ghost from before this version) it is not known: a drive that was kept looks like a friend's file. Such a ghost is raced and shown like any other, but is not *my best* until somebody says so:
  **Mine** and **Not mine** are in its row, and once, on a track that has some, *5 older ghosts are here. Are they yours?* **All mine** · **Let me choose**.
- **Against:** *My best*, *Gold* or *Nobody*, in the bar; a choice that stays (`tracks.race`). Without a best it is gold. A new best is raced from the next R on.
- Best times are never written down apart from the ghosts. If the best one is in the bin, the next one counts, and the bin's row says *your fastest there*.
- **The tries** are in the library's list, as `tries: { "sta/practice/0": 137 }`: an old version keeps what it does not know there, and *Forget everything*, also an old one, takes them along. They are written with the next stored drive, when somebody leaves, and at the latest
  after a minute. With the box unticked they are only counted until the window is closed.

### 6.1 What came out

Built. In the code: `rival.rs` in the session, `library/best.rs` in the app. The tries and what is beside the clock are in 6.2.

**What is better is said in one place,** `score.rs` in the session: `Score::rank`, less is better, and the words beside it (*0:00.42 faster*, *0:00.05 to gold*). Nothing else compares two of one's drives: not the finish line, not whom one races, not the bin, not making room.

- **On a platform track the fewest retries come first,** and only between as many the time (`more-tracks.md` 1): *New best, 1 retry fewer*, *1 retry to gold*, *As good as your best*. One test goes through all places with a slower drive that has fewer retries (`the_fewest_retries_win_everywhere`).
- **Retries that nobody knows are not none.** A version that does not know them drops them from the list, as it does with how a drive was driven (`going`). Then each file is read once, for both, and the list gets all of it in one change (`Links::known`, `Edit::Know`). Until all are read nobody is told of a best on that track. A drive whose file does not say them is no best, and making room leaves it alone.
- Of two alike the earlier one stays the best, on every track.
- **What is unclear is not claimed.** A ghost whose file can't be read just now keeps the time that the list has. If its retries or how it was driven are missing as well, or the list itself, nobody says *New best* or *Your first time here*, and *Against* says that the best is not known yet. Only a damaged file is left out.
- **Before the version of the physics is ever raised** (`SIM_VERSION`), `best.rs` needs a rule for bests of the older one: nobody may be able to drive them any more. It has none yet.
- A drive belongs to its track by the fingerprint of the layout, as `Links::places` finds it; a slot of a save is only where the track lies.

| Design | Built, and why |
|---|---|
| *Against* is in the bar | From 640 points on. Below that it is on the card **Keys**: the bar on a phone has no room for another button. It says whom one races, and the list has the times |
| *My best*, *Gold*, *Nobody* | A ghost of somebody else's that is followed is raced instead, or nobody could race a friend any more. It is the first in the list then. Who chooses another one races that |
| *Nobody* | Nobody is on the track, whatever is ticked. What a finish is beside one's best is still said |
| Only the one that is raced drives along | And those that the person has ticked. The best is ticked for watching, but whoever races gold does not have it beside them, and a new best is not there before it is raced. Gold, which is ticked as long as nobody has said anything, is left out beside one's own best |
| **Mine** and **Not mine** are in its row | A box **Mine** on the card below the list, for stored ghosts with a finish. A program's has none |
| Asked once on a track | *3 ghosts here don't say who drove them. Are they yours?* **All mine** · **Let me choose**. After that it is `asked` in the list, and nobody asks again |
| *My best* needs part 3 | A ghost without it counts if somebody says that it is theirs: they know. The file is read once for that, and until then nothing is said of a best |
| A library from a friend | The file says where its ghosts are from. Whatever is in the library already, it is asked once for the whole file: *Whose drives are these?* **Mine** · **A friend's**. Without an answer they are nobody's best, and no track asks about them. There is no silent way to a wrong best |
| | A run that is kept without a change is the drive of whoever drove its original, and so is where it is from |
| *Gold* on a platform track | It is not in the list: the game has no ghosts there. Without a best nobody is raced |
| **All mine** | With one **Undo** in its message, as **Mine** for a whole library has |
| Two that are as fast as each other | To the last bit, not to the hundredth that is shown |

### 6.2 R from anywhere, the short countdown, the tries: what came out

In the code: `tries.rs` in the session, `library/tries.rs` and `tracks/tries_line.rs` in the app.

**The short countdown is a drive like any other.** The first 120 steps go the way every step goes, only at once, with the pedals that are held at R. The next one comes with the first picture: it says *1*, beeps, and the clock runs a second later. Nothing marks such a drive, neither its file nor the lists. `a_short_countdown_gives_the_same_drive_on_every_track` compares it on all 120 tracks that can be driven with one of three seconds in which somebody holds the same pedals all the time and steers from the last second on: buttons, every state, checkpoints, cameras and the ghost's file.

**Steering that is held only counts from the last second on.** 2 had it for all three, so that whoever holds a direction has all of it. But somebody who crashes in a left bend and presses R still has *Left* down, and lets go of it a moment later. Two seconds of full left were in the car then all at once. The wheels straighten in time; what does not is a value that follows the steering slowly and brakes the car in fast bends (`slowed_steering`). Measured with *Left* let go 0.2 s after R and the recorded drives from the go on, on 90 races and a platform track:

| Left over from the bend | Of that value at the go | 0.01 s or more apart after 3 s | 90% of the tracks no farther behind than |
|---|---|---|---|
| Two seconds of it at once | 39% | on 27 of 91, from 0.011 s ahead to 0.045 s behind | 0.022 s |
| **Only from the last second on** | 5% | on 1 | 0.003 s |
| All three seconds, let go after 0.2 s | 2% | on 1, the same one | 0.001 s |

On that one track the drive is so close to something that any difference is enough. In the first second after the go nobody loses anything in any case: it only brakes a car that is fast. Whoever likes to turn the wheels for longer before the start has the switch.

| Design | Built, and why |
|---|---|
| R while watching begins a drive | The very first one on a track has the whole countdown, as the button **Drive** always has; whoever has tried there before, also in another visit, has the short one. The gas that is held then counts for all of the countdown |
| Not with a run open, nor while a text is typed | Nor with a list open or a card that waits for an answer: **Save as video**, **Save as 3D model**, *What this table changes*. A new card of that kind calls `keys::waits_for_an_answer` in every pass in which it is seen |
| *or hold the key while you press R* | No more, see above |
| The switch is in **Keys** | By touch it is in the list *Against*, beside *Store finished drives* |
| Programs | `drive.restart` has all of the countdown, unless they ask for `short` |
| *Try 37 · best 0:17.58* beside the clock | Right above it, where there is room at every width. In the countdown it is the try that is about to begin. Without a best there is only the number; the first try needs none, and there is never a try 0. Nothing is said as long as the library's list has not been read |
| | **How far, and how close:** at a new start, until two seconds after it, *Try 36: to checkpoint 2 of 3* and below it *0:00.15 behind your best* are above that; in a narrow picture *Checkpoint 2 of 3* and *0:00.15 behind*. No line reaches the car, which is in the middle. It is about the try before, if that has not finished: the last checkpoint or end of a lap that it has got to, compared with one's own best there, whomever one races. A try that has got to no checkpoint has no line. On a platform track, after going back, or if the best is not on the track, the time is left out. It is stored nowhere |
| X before the first checkpoint, or at the only ring | A new try, as the game sees it. It has the game's own countdown, which is in the drive |
| What counts | `Wheel::counts` says it for storing, holding and tries alike. A drive that goes on from another one is stored, but is no try; begun again it is one |
| Written with the next stored drive, when somebody leaves, after a minute | Never in the middle of a bend. With the next stored drive, in a pause, when somebody leaves the wheel or closes the window, and when the page is hidden (`host/goes.rs`). At a restart, if they have waited for a minute: not at every one of twenty. After five minutes without any of that also underway |
| With the box unticked they are only counted until the window is closed | If somebody ticks it before that, those of this window are written as well, as with everything else that waits for the box |
| Two windows add up | What is written is always added (`Edit::Tries`), never set |
| | An exported library does not have the tries. If the list is damaged and made again, they are lost |
| By a gamepad alone | RB begins again at the wheel, but not while watching: the pad is only read while somebody drives |

**For the merge with the phone** (`touch.md` has its list): R while watching is in `keys::race`, and belongs into `ghost_keys` there, with `may_drive` and `keys::is_asked`. How high the line above the clock is, is in `TracksView::lower_edge`, and with it in the free place for messages (`FreePlace`): whoever works that out anew has to count it in.

## 7. Hundreds of ghosts

Measured in a release build without a GPU, on the same busy computer:

| Things in the library | The list | A picture of the track, all but drawing | The page Library | One more ghost, on the disk | …in Chrome |
|---|---|---|---|---|---|
| 5 | 2 KB | 0.2 ms | 0.1 ms | 7 ms | 4 ms |
| 300 | 135 KB | 0.4 ms | 2.5 ms | 11 ms | |
| 1,000 | 443 KB | 0.9 ms | 9 ms | 16 ms | 5 ms |
| 3,000 | 1.3 MB | 2.5 ms | **33 ms** | 34 ms | 6 ms |
| 8,000 | 3.5 MB | 8.2 ms | **92 ms** | 109 ms | 11 ms |

- **An hour** on a track of 20 seconds gives at most about 160 finished drives, 4 MB. The limit of 5,000 things (library.md 15.5) is some 30 hours of nothing but finishing.
- **On the track:** the best and the newest five, at most. Only the one that is raced drives along; the others are there, unticked.
- **Sending one back to the library must not look like forgetting it.** `on_track.rs` takes a ghost that is missing on its track for one that somebody has removed. So the host sends it back itself, and lets go of the link first. Only a ghost goes back
  - that is surely written in the library, under this name and these looks,
  - that has no run open or unsaved,
  - that is in no step of anybody, so that Ctrl+Z never misses it,
  - and that nobody has ticked, followed, named or races.

  If none can go, there is one more on the track for now.
- **The library goes by track:** a row for each, with the number, the best time and the tries; behind it its ghosts, the fastest or the newest first. Only the rows in sight are worked out. The comparison in every picture (`on_track.rs`) looks at the open track's ghosts only,
  not at all of them.
- At 4,000 things a line on the page Library offers tidying up. **Nothing is tidied up by itself.**

**Tidy up…** for one track or all: *Keep the 10 fastest* or *Keep only the fastest*. **The list of what goes is shown before the click,** each with a tick that can be taken out. It moves them to the bin as one change, with **Undo**. What always stays:

| Stays | Why |
|---|---|
| The 10 fastest (or the one), and whatever is as fast as the last of them | |
| The first finish on the track, and the first drive of each medal | One does not get them again |
| A name of its own, a tag, other looks, a lock | Somebody has cared for it |
| What is shown, followed or raced just now | It would go before one's eyes |
| What came as a file, or was saved as one | It is not from hunting |
| What was put back from the bin | Somebody wanted it back |
| Every ghost without `from`: all that was kept by a click before this version | Nobody knows |
| What fits more than one track, or none | Not certain where it belongs |

So only drives go that were stored by themselves and that nobody has touched since.

## 8. Ctrl+Z, two windows, a full browser

- **Ctrl+Z never touches a drive that was stored by itself.** Nobody has done anything that could be undone, just as with ghosts that come out of the library. It takes back the last thing that somebody did. To be rid of a drive there is **Move to the bin**.
- **Keep it** by hand stays a step where it is still there (box unticked, switch off).
- **Two windows on one track:** both store, nothing is lost. Tries are added up, not overwritten. Both may call a drive *Drive 42*; two ghosts may have one name. A best from the other window is raced after the next look at the list.
- **Full, or storage that does not answer:** 3. If it fails at the twentieth drive and somebody drives until the forty-eighth, all of them are there: twenty stored, twenty-eight in the window, and the line has said so all the time.
- **The browser clears its storage:** as in library.md 7.2.
- **A crash** loses what is only in the window, which the line has named, and a minute of counting.

## 9. What it touches in other branches

| Branch | What | Which first |
|---|---|---|
| `joined`: the ghost list | **Remove** on a stored ghost is **Move to the bin**. `do_to` for several has to be one change with one **Undo**, not one for each. **Bring all here** needs a limit, or a question from 20 on. `State::held` becomes a list of all finished drives that are not written | before the bin |
| scripting | Who removed or renamed a ghost, from the session; `library.forget`, `put_back`, `delete`; *driven by a program* in the lists | who it was: before the bin. The commands after it |
| `training` | Part 2 of the block. **Part 3 is taken here** | any time |
| `cameras` | **F**, *View (Select)* and the right shoulder button (`Pad::name` and `Pad::commands` are beside each other, with a test); its button in the same row (`Fit` counts it in) | any time |
| lines and trails | They are drawn for the ghosts on the track: at most six more than the medals | any time |
| session | A restart with a short countdown; finished drives that are told of once; a ghost that comes and goes without a step; tries | with storing by itself |

Not read for this: the branches themselves. The table goes by what was said of them.

## 10. Steps and tests

1. **The keys** (5). Built.
2. Who removed a ghost; the bin (library.md 15.9), and that live.
3. (a) **Storing by itself:** every way out, all held until written, the line, ghosts that go back to the library, part 3 and `from` written. Built (`finished_tests.rs`, `hunting_tests.rs`, and the visitor who hunts in `walk.js`).
   (b) My best, what the line says of it, *Against*, *Mine*. Built (`rival_tests.rs`). (c) R while watching, the short countdown, tries. Built (`tries_tests.rs`, one in the session and two in the app).
4. **The library by track,** and tidying up last.

Tests: whole-app ones for each line of 3; **each way out of a finished drive stores it once, with a run open and without**; storage that fails at drive 20 and works again at 48, with R all the time: forty-eight are stored, in order, and none twice; R in every state; a ghost with the short countdown is, step by step, the same as
one for which nobody touched anything for two seconds, and one with a direction held at R the same as with three seconds of it; Ctrl+Z after five stored drives takes away none; 300 drives in one visit leave six on the track, and no list says that any was forgotten; each row of the table in 7 stays; no program's drive, none that
was not driven in one go and none that is not known to be one's own becomes a best; ties; two windows; the times of 2 and 7 again, in the browser script.

## 11. Decided, until the owner says otherwise

| Question | Answer |
|---|---|
| A short countdown after R: one second instead of three? | Yes, with a switch, which says what is different with steering (2) |
| Does a drive in which somebody went back count as a best time? | No. It is stored and says so |
| Are unfinished drives stored? | No, and there is no switch at first |
| Does R begin a drive while one is only watching? | Yes, but not with a run open |
| Are tries counted over all visits? | Yes; the box and *Forget everything* rule them like the rest |
| Tidying up: how many stay? | The 10 fastest, and everything in the table of 7 |

**Where this differs from the review:** a drive that was changed in the editor is not a best either, so part 3 has bits and not only *went back*. And older ghosts count as one's own only after somebody has said so, instead of by default: a friend's file has our block, too.
