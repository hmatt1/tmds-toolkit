# Many ghosts on a track (M13, R4)

A list of all ghosts of the open track, with a switch each; how each of them looks and when it starts; the same for many at once; and all of it as a table. It builds on
[session.md](session.md) (commands, undo), [lines.md](lines.md) (how lines look) and [library.md](library.md) (where ghosts are kept). A project file (R4.7) is not part of it.

## 1. The panel

**Details**, at the right of the picture, has two pages now: **Track** with what was there, and **Ghosts and lines** with the list (**Ghosts**, where a phone has no room for the longer name). On a phone a page is as large as the window. Once there are more ghosts than the medals, the
rows of ghosts in the bar are gone, whatever their number, and one row says whom the clock is about and opens the list. With the medals alone the bar is as it was.

```
 [ Track ] [ Ghosts and lines (8) ]
 5 of 8 shown  [ Show all ] [ Hide all ]  Find and sort
 Show                    Follow
 [x] # Gold       0:52.84   ( )
       medal     -0:01.20
 [x] # Mine       0:54.04   (o)       the clock, the camera and the differences are about this one
       drive
 [x] # Drive 2    0:55.10   ( )   <-  clicked: what can be done with it is below the list
       drive     +0:01.06
 [ ] # From Anna  0:57.31   ( )
       file      +0:03.27
 Select several  [ Select none ]
 ----------------------------------
 Drive 2
 Drive from here  Save as a file  Rename  Remove
 Compare with it
 Looks   paint, colour, see-through, name over the car, its driven line
 Tags
 More    copy, lock, up, down, and when it starts: [-60] [-10] [-1] [+1] [+10] [+60]  With the clock
 ----------------------------------
 Lines, cars and times                driven lines, detailed cars, the checkpoints
 As a table                           save as CSV, open a CSV
```

- **The tries of a training** are no ghosts of this list: each training has one row above it, with a card of its own ([crowds.md](crowds.md)).
- **For beginners** there is a name, a time and a switch for each, and a circle for the one that is followed. The rest is there once a ghost has been clicked, and for one's own ghost while it is followed. *Find and sort* and the table are there with more ghosts than the medals.
- **The difference** is that to the followed ghost, in race time: each counted from its own start, whenever that was. If the two do not start together, the details offer **On the timeline** as well, which is who is
  ahead on the track at that place, and every number says which of the two it is (R4.6).
- **Several:** Ctrl and a click adds one, Shift and a click takes all up to there; on a phone **Select several** does it. *Find and sort* narrows the list by name, kind and tag, and **Select these** takes all it shows. The page then
  says "12 ghosts" instead of a name, and what is done there is done for all of them, in one undo step. Where they are not the same it says *(different)* and shows nobody's value as if it were everybody's.
- **What is not in view is not removed.** With *Find and sort* some of the selected ones may be out of the list: then it says "4 ghosts, 2 not in view", and the button **Remove 2 of them**. Medals stay as well, since they can only be hidden.
- **The list goes to whoever is followed or selected** from elsewhere, if they are out of sight. Whoever scrolls it is left alone.
- **Sorted** by name, time, start or kind the list only looks different. **Keep this order** makes it the ghosts' own order, which is also that of names and cars that lie over each other. It is changed by **Up** and **Down**, too; nothing is dragged.
- **Where the options are:** the driven lines and **Detailed cars** are on the page of the ghosts, below the list; whether cars that overlap are hidden, whether there are names at all and the glide between moments stay under **More options** on the page of the track.
- **Older ghosts** of the library do not come by themselves (`library.md`). Below the list **Bring all here** brings them.

## 2. What a ghost has

| Part | Values | Default |
|---|---|---|
| name | 1 to 64 letters; a medal keeps its own | |
| `skin` | 0 to 15 | from its file; a medal's by the game's rule |
| `colour` | `#ff8800`: its line, its name and its marks | one of six in turn |
| `opacity` | 0.05 to 1: how solid its car is. In 31 steps, as the console has them; below 1 it has no shadow, and is drawn after all others, the farthest first | 1 |
| `name_tag` | whether its name is over the car | yes |
| `offset_steps` | when it starts, 60 steps are about a second | 0 |
| `tags` | up to 8, each 1 to 24 letters | none |
| `locked` | no edit but showing it, its place in the list, and unlocking | no |
| place in the list | | medals, then by age |

The thickness and everything else of a line is `lines.set`'s. Each part is changed and undone by itself. A medal has all of it but the name, for one track.

- **A lock** holds against every edit, whoever sends it, in one place (`History::edit`): looks, buttons of a run, removal. If one of many is locked nothing happens to any of them, and the error names it. What is
  done in the library is done all the same, and the lock stays, also on what undo brings back. Nor can a step be undone or done again that has changed a ghost which was locked since.
- **A copy** of a ghost shares its recording. Of a medal it is only a reference: nothing of the game's is copied. Copies are for looking at a drive twice, with other looks or starts; the library does not keep them.

## 3. Commands

| Command | |
|---|---|
| `ghosts.set` | also `colour`, `opacity`, `name_tag`, `tags`, `add_tags`, `remove_tags`, `locked`; `offset_by_steps` moves each from where it is, and `offset_each_steps` starts each one that much later than the one before |
| `ghosts.select` | `ghosts`, `how`: `set`, `add` or `remove`. Without ghosts nobody is selected. Not undone; `"selected"` means them everywhere |
| `ghosts.duplicate`, `ghosts.move` | `move` puts ghosts `before` or `after` another one, in the order in which they are named: that is sorting, too |
| `ghosts.export_csv`, `ghosts.preview_csv`, `ghosts.import_csv` | see 4 |
| `ghosts.get_gaps` | the differences at every place, `by` `race` or `timeline` |

**A filter is a name.** Wherever ghosts are named, `{ "kind": "drive", "tag": "wet", "name": "ann", "finished": true, "faster_than_s": 54 }` names those for which all of it is so. On a platform track the time does not count: there `"retries_at_most": 2` finds the good ones, and none whose retries nobody knows.

## 4. The table

CSV as in [RFC 4180](https://www.rfc-editor.org/rfc/rfc4180), UTF-8, one row for each ghost, the first row with the names of the columns. Commas, semicolons or tabs are taken, as spreadsheets write them. The order of rows and columns says nothing.

| Column | | |
|---|---|---|
| `ghost` | needed | `gold`, `g12`: its number in this visit |
| `track`, `id` | what the row means | `sta/easy/0`; a hash of the drive, `x` and ten digits, so that no spreadsheet makes a number of it |
| `kind`, `time`, `retries` | only read; `retries` only on a platform track, and empty if nobody knows them | they are for whoever reads the table, and are not looked at when it comes back |
| `name`, `shown`, `skin`, `colour`, `opacity`, `name_tag`, `start_steps`, `tags`, `locked` | | as in 2; `yes` or `no`, the opacity in percent, tags with a space between them |
| `line`, `line_colour` | | `yes`, `no`; `own` or a colour. `gradient` stays as it is |

- **An empty cell and a missing column change nothing**; `default` puts a part back.
- **A table from another day.** Numbers are given anew with every visit, and `gold` is on every track. So a ghost is found by its `id`, whatever number it has now. A table of another track is refused, by name. A row whose ghost is gone is a bad row, and
  says that it can be deleted. Copies of one ghost have the same `id`; if their numbers do not all fit, nobody can tell which is which, and those rows are refused. Without `track` and `id`, in a table by hand, the numbers count, and the preview says that it cannot tell.
- **First the preview:** each ghost by its name, with every value as it would be and as it is now, so that a name `007` that has become `7` is seen; and for each bad row its number, its column and what is possible there. One bad row, and nothing is taken. Then one undo step for
  all of it. More than 500 ghosts shown on a track is a bad row, too.
- **Formulas.** A name can come from a stranger's file. A text that a spreadsheet would run (`=`, `+`, `-`, `@` and their wide forms, also behind a separator inside of it) is written with `'` before it, and read without. So is a name that is the word `default`.
- **Limits:** 1 MiB, 2000 rows, 64 columns, 1000 letters in a cell. A message never repeats what stands in a cell.

## 5. What survives a reload

| | |
|---|---|
| **Built: in the library's record of the ghost** | skin, colour, opacity, name tag, start, tags, lock, and whether its line is shown and its one colour. One optional field, `look`, beside `on` and `ghost`: version 1 stays, and an older toolkit keeps the field without knowing it. Everything in it is checked as if a program had sent it, each field by itself: one that cannot be read costs nothing but itself. Only what somebody has changed is written, so what a newer toolkit has put there stays. It is not in an exported library, as dates are not |
| **For the project file** | the order (it is among ghosts, not of one), copies, looks of medals, what is selected, thickness and gradients of lines |

A look goes into the library when nobody holds the pointer down any more, for all ghosts that have changed at once. What could not be stored is tried again every few seconds. Another window that is open at the same time does not follow; the look that was changed last is kept.
Forgotten and brought back by the message's **Undo**, a ghost is the same one as before, with its number, its look and its lock, however many went together and whatever was done since.

## 6. Speed

Measured on 2026-12-23 on the owner's computer (Ryzen 9 9950X, RTX 5070 Ti, Windows 11), release build, `sta/easy/0`, 1920 x 1080, the race playing from behind the car, 300 pictures in a row, each until the graphics card
was done. **60 pictures a second leave 16.7 ms.** Names over the cars were on, as they are at first; one that finds no room is left out. Not in a browser, and not in a window that the screen shows.

| Whole view with its bar and the list open | Median | 95 % under |
|---|---|---|
| 1 car | 0.9 ms | 1.2 ms |
| 101 cars | 2.2 ms | 2.6 ms |
| 101 cars and 101 driven lines | 2.0 ms | 2.6 ms |
| 101 cars that can be seen through | 2.7 ms | 3.3 ms |
| 100 ghosts changed in every picture, as a slider does | 2.9 ms | 3.8 ms |
| 501 cars | 7.8 ms | 12.3 ms |
| 501 cars and 501 driven lines | 10.9 ms | 12.9 ms |
| 501 cars that can be seen through | 10.4 ms | 11.8 ms |
| 500 ghosts changed in every picture | 12.2 ms | 16.0 ms |

- **On a busier computer**, the same day with three emulators running and the changes of the review in: 101 cars 2.5 to 2.7 ms (95 % under 3.4 ms), see-through 2.8 to 3.7 ms (4.5 ms), 501 cars 9.1 to 9.5 ms (11.3 ms), see-through 13.3 to 15.3 ms (17.8 ms), and 500 ghosts changed in every picture
  17.4 to 18.4 ms, which is more than there is. The picture alone, which the review has not touched, was slower by the same share.
- **Since 2026-12-25** only the 200 nearest cars are drawn one by one with all their parts and shadows, and besides them those whose lamps or smoke are shown. All others are the game's simple cars without shadows, drawn together
  (`garage.rs`, `NEAREST`). Up to 200 cars nothing is different. **Detailed cars** still switches to the simple ones by hand.
- The list paints only the rows that can be seen, and works out its order once for each change.
- The commands alone, for 500 ghosts at once: a change of all 1.3 ms, starts in a row 0.7 ms, a new order 0.7 ms, undo 0.6 ms, the table out 0.6 ms and its preview 1.5 ms.

**Before and after that,** the same computer at 27 to 99 % load, ghosts that all differ a little, the picture without the page, detailed cars, behind the car, median (with more ghosts than can be shown today; the limits were raised for it):

| Ghosts | Before | After | After, with all lines |
|---|---|---|---|
| 500 | 7 ms | 2.6 ms | 4.6 ms |
| 1000 | 14 to 16 ms | 3.3 to 3.6 ms | 8.7 ms |
| 5000 | 73 to 92 ms | 12 ms | 44 ms |

To repeat: `what_a_crowd_costs`, `a_crowd_with_its_list_takes`, `a_crowd_of_ghosts_takes` and, in `tmds-session`, `what_five_hundred_cost`.
