# The input editor (M16, R5)

See which buttons a ghost was driven with, change them, and see at once what becomes of the drive. Everything here is built but 6. What was measured is at the end.
It builds on [session.md](session.md) (state, commands, undo), [driving.md](driving.md) (the simulation) and [lines.md](lines.md) (how lines look).

## 1. A run

A **run** is a ghost whose buttons can change. It has a number and a name like every ghost of the project (`g13`), so all that ghosts can do works for it: being shown, followed, painted, a line, a
start of its own, `ghosts.get`, `ghosts.get_buttons`, `ghosts.export`, `drive.take_over`.

| | Ghost of the project | Run |
|---|---|---|
| In the document | its file, which never changes | its **buttons**, one entry for each step, and the ghost it was copied from |
| Its drive | read from the file | driven again whenever the buttons are others |
| Undo keeps | the file | the buttons only: 7 KB for a minute |

- **`runs.edit`** makes one out of a ghost whose buttons give exactly its drive. The ghost stays as it is and is what the run is compared with. The run wears another paint, so that the two cars can be told apart.
- **`runs.keep`** turns the run into an ordinary ghost with the same number, in one step. Undo makes it a run again.
- **`runs.discard`** takes it away. Undo brings it back.
- Closing the timeline throws nothing away: the run stays in the list. Only one in which nothing was changed goes by itself, without a trace in the undo steps.
- A changed run is named with the unsaved drives, before the page or the game is closed. A game that is closed sets it aside as a ghost with the buttons it has by then.

**Steps** are those of the ghost: step 0 is where the race clock starts, the countdown is -181 to -1. The car at step *n* is what the buttons up to and including step *n* have made of it.

## 2. A change

Every change of the buttons is one of four commands, each on a run and in its steps:

| Command | What it does |
|---|---|
| `runs.set_presses` | replaces what some buttons do in a stretch. Drawing, pulling an edge, typing a step, deleting and pasting are all this |
| `runs.move_presses` | moves what they do there earlier or later |
| `runs.insert_steps` | makes room for more time. A button that is held on both sides of the place stays held |
| `runs.delete_steps` | takes time out; what is behind it moves up |

- Left and right exclude each other in the game, up and down as well. Whatever is drawn last wins, and the other is let go there.
- A stretch behind the end makes the run longer, with nothing held in between.
- `restart` (Y) is refused: a run begins once.
- **A drag is one undo step**, as everywhere (`Studio::send_drag`). The view works out every change of a drag from how the buttons were when it began, so a press that is pulled over another one and back again leaves it whole.

**What happens then.** The document gets the new buttons. When the session settles after a command, each run whose buttons are others than the ones it was driven with is driven again: from the first
step that is not the same, which goes back to the last saved state before it (at most 60 steps), to the end. So undo, a program's call and a drag take the same way, and the result depends on nothing but the buttons.

- **At once, in the same frame**, up to 6000 steps (100 seconds) behind the change. What is longer goes on in the next turns, 6000 steps each, without a thread; a newer change simply begins again from where it differs.
- The result is made a recording in the game's format and read like any other, so there is one way to draw, compare and export a ghost, not two.

**What it comes to**, always in words, never as an error:

| | What is said |
|---|---|
| It finishes | the time, and how much was won or lost against the original at every checkpoint and at the finish |
| It does not finish any more | "It does not reach the finish: the buttons end at 0:27.10." The timeline goes on, so that more can be drawn |
| A checkpoint is missed | "Checkpoint 3 is not reached any more." |
| A sixth near piece | "It ends at 0:12.40: too many blocks are close to the car there, and the real game would go wrong." |
| X before the first checkpoint | "It ends at 0:02.10: before the first checkpoint, X goes back to the start." |

## 3. The timeline

While it is open it is under the picture in place of the bar. Its cursor **is** the clock of the race: moving through it moves the cars, and playing moves the cursor.

```
 Play  <  >  1/4x 1/2x 1x | -  +  All | Drive from here  Undo  Draw Select  Copy Paste Delete  Insert time  Take time out | Keep as a ghost  Discard  Close
 Finish 0:27.90  -0:00.42   Not the same as Drive 3 from 0:12.40 on.
 ------------------------------------------------------------------------------------------------------------------------------------------------
              -3        -2        -1       0:00      0:01      0:02      0:03       0:04      0:05   |  0:06      0:07      0:08
                                                                        1 -0:00.10                   |          2 -0:00.31         Finish -0:00.42
 Left         .  .  .  .  .  .  .  .  .  .  .  .  [====]  .  .  .  .  .  .  .  .  .  .  .  [==]  .  .  | .  .  .  .  .  .  .  .  .  .  .  .  .
 Right        .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  [=======]  .  .  .  .  .  .  .  .  .  .  | .  [==========]  .  .  .  .  .  .  .
 Accelerate   .  .  .  .  .  [==============================================================]  .  .  . [==========================================]
 Brake        .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  [====]  | .  .  .  .  .  .  .  .  .  .  .  .  .  .
 Down (air)   .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  | .  .  .  .  .  .  .  .  .  .  .  .  .  .
 Checkpoint   .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  | .  .  .  .  .  .  .  .  .  .  .  .  .  .
 Horn         .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  | .  .  .  .  .  .  .  .  .  .  .  .  .  .
 [=========================================== the whole run, and the part that is seen ===============]
 Left   from step [ 12 ]  to [ 45 ]     33 steps                         Each bar is a button that is held. Draw in a row, or pull the end of a bar.
```

| With the mouse or a finger | |
|---|---|
| Drag in a row where nothing is | draws a press |
| Drag the end of a bar | makes it longer or shorter |
| Drag a bar | moves it in time |
| Click a bar | selects it: its steps can be typed, copied, deleted |
| Click where nothing is, drag in the ruler | goes there |
| Drag with Shift, or with **Select** switched on | selects a stretch of time, all buttons of it |
| Wheel | zooms round the pointer, from the whole run to 8 points for a step; with Shift it goes along |
| Drag in the lowest strip | goes along the run |

**Keys:** arrows one step (Shift: 60), Space plays, Delete, Ctrl+C, Ctrl+X, Ctrl+V at the cursor, Ctrl+Z, Escape selects nothing. Copied presses are text, so they can be pasted into another run or another window.

The speed is a surface behind the rows, the original's a thin curve. The checkpoints and the finish are lines through all rows; in the ruler stands which one it is, and what was won or lost there. Nothing stands there where
nothing has changed. The first line says the same for the finish, and how the run ends. Its room depends on the window's width alone: a timeline that moves when the result gets longer would slip away under the finger.

**A ghost without buttons**, a medal above all, has its recorded steering instead of the rows, which nobody can change, and one sentence: "The game does not record which buttons were pressed, only how the wheels were
turned." Beside it is **Drive your own and edit it**: when that drive is kept, the timeline makes way for it and its **Edit**. A ghost whose buttons do not give its drive shows them, and says why they cannot be edited.

**Below 860 points** the rows are higher and a finger does not draw: it goes along the timeline or selects a bar. Buttons do the rest: **Press Left here**, **Start** and **End** one step earlier or later, **Delete**.

## 4. In the picture

- The run's line is drawn in full and the original's faintly, whether lines are switched on or not. Other ghosts keep their own choice.
- Where the two part there is a ring with "Not the same from here".
- The line is uploaded again in the frame of the change.

## 5. Drive on by hand

**Drive from here** is `drive.take_over` at the cursor. When the ghost is a run, `drive.stop { keep }` puts what was driven into **the same run**, as one undo step, and the timeline is open again. What was behind the
cursor is gone from it, until it is undone. After Stop without keeping, the run is as before.

## 6. For later

**Trying variants** (thousands, by a script) is a query, so it never touches the document or the undo steps:

```
runs.try { run, until_step?, variants: [ { changes: [ { from_step, to_step, buttons?, presses } ] }, ... ] }
      -> { tried, results: [ { finish_time_raw, splits, step, position, speed, stopped }, ... ] }
```

What it needs is there: a change is a plain function from buttons to buttons (`Rewrite::apply`), and a drive can be copied and driven from its last saved state without a session. The variants of one call share one copy, and a call
stops at a limit of steps and says how many it has tried, so that the window never stands still. On a desktop a thread can take them, since `World` can be shared.

**Branches** (R5.5) are runs beside each other: `runs.edit` of a run opens it, and a copy of a run is a run. Names and comparing are there already.

## 7. Files

| File | What |
|---|---|
| `tmds-session/src/runs.rs` | the run, the four changes, driving again, what it comes to, the commands |
| `tmds-app/src/tracks/editor/mod.rs` | the panel: buttons, the line of results, the words, the narrow form |
| `tmds-app/src/tracks/editor/timeline.rs` | places, painting, and what a gesture means |
| `tmds-app/src/widgets.rs` | the surface that is dragged on, and the field for a step |
| `tmds-app/src/keys.rs` | the editor's keys |
| `tmds-app/src/tracks/editor/clip.rs` | copied presses as text |

## 8. Measured

A drive of one minute on `ral/easy/1` with the gas held, on the computer of [session.md](session.md) 17 (release build, medians of 60 changes; in brackets what 95 % stay under):

| The change is at | Driven again and read, in the session | With the whole frame, until the graphics card has drawn it |
|---|---|---|
| the countdown | 2.4 ms (2.6) | 3.6 ms (3.9) |
| the start | 2.5 ms (3.2) | 4.1 ms (4.6) |
| the middle | 1.1 ms (1.3) | 2.3 ms (2.8) |
| the end | 0.2 ms (0.3) | 1.3 ms (1.7) |

In Chrome (WebGPU, 240 pictures a second), pulling a press of the 0:28.80 drive for two seconds: the longest frame took 6.1 ms in the 7th second of the race and 7.4 ms at its start, with everything the page does in it but the
graphics card's own work.
