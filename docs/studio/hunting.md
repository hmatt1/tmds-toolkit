# Hunting a track

Design, not built. For somebody who drives the same track fifty times to be a tenth of a second faster. The recycle bin ([library.md](library.md#15-the-recycle-bin-design-not-built)) comes first: nothing here deletes, it only moves
things there.

## 1. In short

- **Every finished drive is stored by itself.** No card, no question. One line says the time, what it is worth, and that it is stored.
- **R drives again, from anywhere,** also after the finish and while watching.
- **You race your own best,** see how many tries it has been, and a new best is celebrated in one line.
- **The keys are on the buttons,** and a quiet line reminds of them after a crash.
- **Hundreds of drives stay out of the way:** the best and the newest five are on the track, the rest is in the library, by track, and can be tidied up in one step.

## 2. How quickly one is driving again

Measured with the version of today (`4ef4352`) in Chrome without a window, four times each, on a computer that was busy with other things:

| | The new start is on the screen | The clock runs |
|---|---|---|
| R just behind the finish line | with the next picture | after 3.05 s |
| R with the card open | with the next picture | after 3.05 s |
| R underway | with the next picture | after 3.05 s |
| **Leave**, then the button **Drive** | with the next picture | after 3.06 s |
| R while watching | nothing happens | |

So the app costs nothing. **All of it is the game's countdown,** 181 steps. What costs time today is what comes before R: reading the card, deciding whether to keep the drive, finding the way back from watching.

**Aim:** with the next picture from everywhere, and **one second** to the start instead of three.

**A short countdown after R.** The first two seconds are worked out at once, without any button (121 steps, 0.2 ms), and one sees only the last one: *1*, *Go*. The drive has these steps in it like any other, so the ghost is as long as every other and starts at the same
moment. The first drive on a track, and **Drive**, keep the whole countdown. A switch in **Keys** has the whole one always.

## 3. Storing by itself

- **Stored is** what the person has driven to the finish, as soon as the car has rolled out behind the line, or at R, **Leave** or another track if that comes first. Until then the window warns before it is closed, as today.
- **The switch** *Store finished drives* is in the bar while one drives. It is on, and stays as somebody leaves it. With it off, or with the library's box unticked, everything is as today: the card with **Keep it**, and the last and the fastest finished drive of
  each track are held until somebody decides (`State::held`).
- **Unfinished drives are not stored.** A second switch in **More options**, *Unfinished ones, too*, is off. With it, a drive of five seconds or more is stored when somebody presses R or leaves. Such drives are never a best time and never raced by themselves. The newest 20 of a track
  stay; older ones move to the bin.
- **Drives of programs** are not stored by themselves. If a program keeps one, lists say *driven by a program* (`Block::driven_by_program()`), and it is **never** a best time, a try, or raced as *my best*.
- **Names** go on as today: Drive 42. A drive that gets a name of its own is never tidied away.

**What it says**, under *Finish!*, until R or for eight seconds; nothing has to be clicked:

| | Line |
|---|---|
| A new best | **New best, 0:00.42 faster** · stored as Drive 42 |
| The first finish | **Your first time here: 0:17.58** · stored as Drive 1 |
| Not faster | 0:00.18 slower than your best · stored as Drive 43 |
| A medal is near | …· 0:00.05 to gold *(only if less than half a second is missing)* |
| A new medal | **First gold here** · 0:00.42 faster · stored as Drive 42 |
| Went back on the way (6) | 0:17.02 with going back · stored as Drive 44 |
| No room | **Not stored: there is no room.** It is only here. · Save as a file · Empty the bin (38 MB) |
| Storage refused, box unticked | the card of today |

**Watch it** is in the row of buttons then, and **Pause** is grey.

## 4. R from anywhere

- While driving, paused, stopped, refused, at the finish: as today, but without a card.
- **While watching a race: R begins a drive.** It is a free key there. Not while a text is being typed or the editor is open.
- **What was driven is safe before R:** a finished drive is stored already, or held.
- **F is the cameras'** (branch `cameras`). No new key is needed here.

## 5. Buttons, keys, the hint

- **Each button of the bar has its key on it,** smaller: *Restart* `R`, *Checkpoint* `Backspace`, *Back 2 s* `B`, *Pause* `Esc`, and *Camera* `F` when that is there. It is the first key that somebody has chosen for it. After a pad was used, it is the pad's button. A window as narrow as a phone shows
  them only once a key was pressed.
- **Checkpoint is new.** It presses the game's X, so the clock runs on. Until the first checkpoint it is grey: X would be a restart there. Behind the finish, too.
- **The hint** is one line at the lower edge of the picture: *R restart · Backspace last checkpoint · B 2 seconds back*. What makes no sense at that moment is not in it. It never takes a click and never stops the clock.
  - It comes after **a crash** (the game's crash sound, and less than half the speed after it), **a standstill** (under 10 km/h for a second, though the race has begun), and **a fall** (three seconds without ground). These numbers are where to begin; recorded drives show whether they are right.
  - It goes after four seconds, or as soon as the car drives on.
  - After somebody has used one of these keys three times after a hint, it does not come any more. *Show hints* in **Keys** has it back. Both stay.

## 6. Tries, best times, whom one races

- **A try** begins when the clock does. **Back 2 s** and the checkpoint go on with the same one. *Drive from here* and programs are no tries.
- **Beside the clock:** *Try 37 · best 0:17.58*. The tries are counted for each track, over all visits.
- **My best** is the fastest finished drive of one's own on this track. Not counted: drives of programs, ghosts that came as a file, and drives in which somebody **went back** (**Back 2 s**, *Drive from here*): they are stored and named, *with going back*, since nobody can drive
  them in one go. Checkpoints do count, as in the game.
- To tell them apart, a stored ghost gets two fields: `from` (`drive`, `file`, `program`) and `helped`. Older ghosts without them count as one's own if they have our block and no program in it; **Not mine** in their row corrects that.
- **Against:** *My best*, *Gold* or *Nobody*, in the bar; a choice that stays (`tracks.race`). Without a best it is gold. A new best is raced from the next R on.
- Best times are never written down apart from the ghosts. If the best one is in the bin, the next one counts, and the bin's row says *your fastest there*.
- **The tries** are in the library's list, as `tries: { "sta/practice/0": 137 }`: an old version keeps what it does not know there, and *Forget everything*, also an old one, takes them along. They are written with the next stored drive, when somebody leaves, and at the latest
  after a minute. With the box unticked they are only counted until the window is closed.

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
- **On the track:** the best and the newest five, at most. Only the one that is raced drives along; the others are there, unticked. A drive that is stored while others are there sends the oldest of them back to the library, unless somebody has ticked, named or followed it. That is no step of anybody.
- **The library goes by track:** a row for each, with the number, the best time and the tries; behind it its ghosts, the fastest or the newest first. Only the rows in sight are worked out. The comparison in every picture (`on_track.rs`) looks at the open track's ghosts only,
  not at all of them.
- **Tidy up…** for one track or all: *Keep the 10 fastest* or *Keep only the fastest*. It says how many go before the click, and moves them to the bin as one change, with **Undo**. It never takes the best one, one with a name of its own, or one that somebody has kept by hand or locked.
- At 4,000 things a line on the page Library offers it. **Nothing is tidied up by itself,** but for unfinished drives (3).

## 8. Ctrl+Z, two windows, a full browser

- **Ctrl+Z never touches a drive that was stored by itself.** Nobody has done anything that could be undone, just as with ghosts that come out of the library. It takes back the last thing that somebody did. To be rid of a drive there is **Move to the bin**.
- **Keep it** by hand stays a step where it is still there (box unticked, switch off).
- **Two windows on one track:** both store, nothing is lost. Tries are added up, not overwritten. Both may call a drive *Drive 42*; two ghosts may have one name. A best from the other window is raced after the next look at the list.
- **Full:** the line in 3, at each finish, but R goes on as always. In the window the fastest and the last drive are held, and a warning comes before it is closed. **The best is never lost silently.**
- **The browser clears its storage:** as in library.md 7.2. After a new best the line says it once a visit: *Your browser may clear what it keeps. Save it as a file.*
- **A crash** loses at most the drive that has not rolled out yet, and a minute of counting.

## 9. What it touches in other branches

| Branch | What | Which first |
|---|---|---|
| `joined`: the ghost list | **Remove** on a stored ghost is **Move to the bin**. `do_to` for several has to be one change with one **Undo**, not one for each. **Bring all here** needs a limit, or a question from 20 on: a track can have hundreds. `State::held` stays, for where nothing is stored | before the bin |
| scripting | Who removed or renamed a ghost, from the session; `library.forget`, `put_back`, `delete`; `Block::driven_by_program()` in the lists | who it was: before the bin. The commands after it |
| `cameras` | **F**, and its button in the same row with its key on it | any time; the row is rebuilt here, so better before hunting |
| lines and trails | They are drawn for the ghosts on the track: at most six more than the medals | any time |
| session | A restart with a short countdown; a finished drive that is told of once; a ghost that comes and goes without a step; tries | with hunting |

Not read for this: the branches themselves. The table goes by what was said of them.

**Order:** `joined` → who removed it → the bin (its step 1) → `cameras` → hunting.

## 10. Steps and tests

1. **Keys on the buttons, Checkpoint, the hint, R while watching.** Needs nothing else, and can go first of all.
2. **Storing by itself,** the line, tries, *Against*, the short countdown. After the bin.
3. **The library by track,** tidying up.

Tests: whole-app ones for each line of 3; R in every state; a ghost with the short countdown is, step by step, the same as one for which nobody touched anything for two seconds, and passes our own check of its buttons; Ctrl+Z after five stored drives takes away none; 300 drives in one visit leave six on the track; no
program's drive and none *with going back* becomes a best; full, refused and two windows; the times of 2 and 7 again, in the browser script.

Sketches at 1280 and 390 points were made for this; they are not part of the repository.

## 11. Questions for the owner

| Question | Recommended |
|---|---|
| A short countdown after R: one second instead of three? | Yes, with a switch for the whole one. It is the only thing that makes a restart quicker |
| Does a drive in which somebody went back (**Back 2 s**, *Drive from here*) count as a best time? | No. It is stored and says so |
| Are unfinished drives stored? | No, with a switch (off) |
| Does R begin a drive while one is only watching? | Yes |
| Are tries counted over all visits, or only today's? | Over all visits; the box and *Forget everything* rule them like the rest |
| Tidying up: how many stay? | The 10 fastest, and everything with a name of its own |
