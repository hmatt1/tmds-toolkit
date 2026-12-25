# The input editor (M16, R5)

See which buttons a ghost was driven with, change them, and see at once what becomes of the drive. All of it is built. What was measured is at the end.
It builds on [session.md](session.md) (state, commands, undo), [driving.md](driving.md) (the simulation) and [lines.md](lines.md) (how lines look).

## 1. A run

A **run** is a ghost whose buttons can change. It has a number and a name like every ghost of the project (`g13`), so all that ghosts can do works for it: being shown, followed, painted, a line, a
start of its own, `ghosts.get`, `ghosts.get_buttons`, `ghosts.export`, `drive.take_over`.

| | Ghost of the project | Run |
|---|---|---|
| In the document | its file, which never changes | its **buttons**, one entry for each step, and the ghost it was copied from |
| Its drive | read from the file | driven again whenever the buttons are others |
| Undo keeps | the file | the buttons only: 7 KB for a minute |

- **`runs.add { of }`** makes one out of a ghost whose buttons give exactly its drive. The ghost stays as it is and is what the run is compared with. The run wears another paint, so that the two cars can be told apart. It opens the
  timeline only with `open: true`: a program that adds one leaves the person's window alone.
- **Variants:** `runs.add` of a run makes another one beside it, with its buttons, compared with the same ghost, and with a name of its own ("Drive 1, edited 2"). These are the branches of R5.5. A kept run that is edited again is called the same way.
- **Y behind the beginning is left out.** In a drive it can only have been pressed after the finish, where it does nothing. A run that finishes later would begin the race again there. The first line says so.
- **`runs.keep`** turns the run into an ordinary ghost with the same number, in one step. The ghost has the buttons up to where the drive ends; undo makes it a run again, with all of them.
  The library stores such a ghost like a kept drive, and takes it out again when that is undone: the run has everything that the file had. A run itself is in no library.
- **Closed with nothing changed** a run goes, without a step. It stays as long as anybody can still do something again with it: undoing everything and closing loses nothing.
- **`runs.discard`** takes it away. Undo brings it back.
- Closing the timeline throws nothing away: the run stays in the list. Only one in which nothing was changed goes by itself, without a trace in the undo steps.
- A changed run is named with the unsaved drives, before the page or the game is closed. One that was saved as a file is not, as long as it has the buttons of that file. A
  closed game sets every changed run aside as it is, with the buttons behind an early end, and it is back when a game is open again.

**Steps** are those of the ghost: step 0 is where the race clock starts, the countdown is -181 to -1. **The car at step *n* is as it was before the buttons of step *n* act**, as in the recording: the game writes a record before it moves the car. So a button of step 60 shows for
the first time at step 61, and **Drive from here** at step 60 leaves the buttons up to 59.

## 2. A change

Every change of the buttons is one of these commands, each on a run and in its steps:

| Command | What it does |
|---|---|
| `runs.set_presses` | replaces what some buttons do in a stretch. Drawing, pulling an edge, typing a step, deleting and pasting are all this |
| `runs.move_presses` | moves what they do there earlier or later |
| `runs.insert_steps` | makes room for more time. A button that is held on both sides of the place stays held |
| `runs.delete_steps` | takes time out; what is behind it moves up |
| `runs.hold_last` | the buttons of the last step stay held until the car has finished, and not a step longer. If that takes more than ten seconds, nothing happens |

- Left and right exclude each other in the game, up and down as well. Whatever is drawn last wins, and the other is let go there.
- A stretch behind the end makes the run longer, with nothing held in between.
- `restart` (Y) is refused: a run begins once.
- **A drag is one undo step**, as everywhere (`Studio::send_drag`). The view works out every change of a drag from how the buttons were when it began to move, so a press that is pulled over another one and back again leaves it
  whole, and a number that comes in with the press of the mouse is not lost.
- **Redo:** `edit.redo` does the caller's own undone steps again, until their next edit. Somebody else's change of the same thing is a `conflict`, as for undo.
- **Limits:** the presses of one call are together no longer than all eight buttons held for the whole stretch. At most 20 runs, and they count with what the project may take in memory.

**What happens then.** The document gets the new buttons. When the session settles after a command, each run whose buttons are others than the ones it was driven with is driven again: from the first
step that is not the same, which goes back to the last saved state before it (at most 60 steps), to the end. So undo, a program's call and a drag take the same way, and the result depends on nothing but the buttons.

- **At once, in the same frame**, up to 12 000 steps (200 seconds) behind the change, which is longer than any medal's drive. What is longer goes on in the next turns, as many steps in each, without a thread, and is read once at the end. Until then its line
  and its times end where it has been driven to, and there is no file of it (`not_ready`).
- The result is made a recording in the game's format and read like any other, so there is one way to draw, compare and export a ghost, not two.

**What it comes to**, always in words, never as an error:

| | What is said |
|---|---|
| It finishes | the time, and how much was won or lost against the original at every checkpoint and at the finish |
| It does not finish any more | "It does not reach the finish: the buttons end at 0:27.10." The timeline goes on, so that more can be drawn; beside it is **Hold the last buttons until the finish**, grey where that does not help |
| A checkpoint is missed | "Checkpoint 3 is not reached any more." |
| A sixth near piece | "It ends at 0:12.40: too many blocks are close to the car there, and the real game would go wrong." |
| X before the first checkpoint | "It ends at 0:02.10: before the first checkpoint, X goes back to the start." |

## 3. The timeline

While it is open it is under the picture in place of the bar. Its cursor **is** the clock of the race: moving through it moves the cars, and playing moves the cursor.

```
 Play  <  >  1/4x 1/2x 1x | -  +  All | Drive from here  Undo  Redo  Draw Select  Copy Paste Delete  Insert time  Take time out | Volume  Keep as a ghost  Discard  Close
 [Drive 3, edited 2 ]  New variant   Drive 3, edited 0:28.32  (Drive 3, edited 2 0:27.90)
 Finish 0:27.90  -0:00.42   Not the same as Drive 3 from 0:12.40 on.
 ------------------------------------------------------------------------------------------------------------------------------------------------
              -3        -2        -1       0:00      0:01      0:02      0:03       0:04      0:05   |  0:06      0:07      0:08
                                                                        1 -0:00.10                   |          2 -0:00.31         Finish -0:00.42
 Left         .  .  .  .  .  .  .  .  .  .  .  .  [====]  .  .  .  .  .  .  .  .  .  .  .  [==]  .  .  | .  .  .  .  .  .  .  .  .  .  .  .  .
 Right        .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  [=======]  .  .  .  .  .  .  .  .  .  .  | .  [==========]  .  .  .  .  .  .  .
 Accelerate   .  .  .  .  .  [==============================================================]  .  .  . [==========================================]
 Brake        .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  [====]  | .  .  .  .  .  .  .  .  .  .  .  .  .  .
 Down (air)   .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  | .  .  .  .  .  .  .  .  .  .  .  .  .  .
 Back to cp.  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  | .  .  .  .  .  .  .  .  .  .  .  .  .  .
 Horn         .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  .  | .  .  .  .  .  .  .  .  .  .  .  .  .  .
 [=========================================== the whole run, and the part that is seen ===============]
 Step 114 - 87 km/h (-12) - 2.3 m from the original      Left   from step [ 12 ]  to [ 45 ]     33 steps
```

| With the mouse or a finger | |
|---|---|
| Drag in a row where nothing is | draws a press |
| Drag the end of a bar | makes it longer or shorter |
| Drag a bar | moves it in time |
| Click a bar | selects it: its steps can be typed, copied, deleted |
| Click where nothing is | presses the button for one step, and goes there |
| Click or drag in the ruler; click with **Select** | goes there |
| Point at the name of a row | says what the button does |
| Drag with Shift, or with **Select** switched on | selects a stretch of time, all buttons of it |
| Wheel | zooms round the pointer, from the whole run to 12 points for a step; with Shift it goes along |
| Drag in the lowest strip | goes along the run |

Nothing changes before the mouse has moved by 4 points, and what is pulled moves by as much as the mouse does: a click on the end of a bar only selects it.

**Keys:** arrows one step (Shift: 60), Space plays, Delete, Ctrl+C, Ctrl+X, Ctrl+V at the cursor, Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z, Escape selects nothing. Copied presses are text, so they can be pasted into another run or another window.

The speed is a surface behind the rows, the original's a thin curve. The checkpoints and the finish are lines through all rows; in the ruler stands which one it is, and what was won or lost there. Nothing stands there where
nothing has changed. The first line says the same for the finish, and how the run ends. Its room depends on the window's width alone: a timeline that moves when the result gets longer would slip away under the finger.

**A ghost without buttons**, a medal above all, has its recorded steering instead of the rows, which nobody can change, and one sentence: "The game does not record which buttons were pressed, only how the wheels were
turned." Beside it is **Drive your own and edit it**: when that drive is kept, the timeline makes way for it and its **Edit**. A ghost whose buttons do not give its drive shows them, and says why they cannot be edited.

**The numbers at the white line** are the car's before that step: the step, the speed, how much faster or slower the original was at the same moment, and how far away it was.

**Variants** are beside the name of the run, each with its finish. The name is typed over. Going to another one leaves the view where it is.

**Below 860 points** the rows are higher and a finger does not draw: it goes along the timeline or selects a bar. Buttons do the rest: **Press Left here**, **Start** and **End** one step earlier or later, **Delete**. On a phone the choice
of cameras makes room for the picture while the timeline is open.

## 4. In the picture

- The run's line is drawn in full and the original's faintly, whether lines are switched on or not, and also if trails are chosen. Other ghosts keep their own choice.
- Where the two part there is a ring with "Not the same from here".
- The line is uploaded again in the frame of the change.

## 5. Drive on by hand

**Drive from here** is `drive.take_over` at the cursor. When the ghost is a run, `drive.stop { keep }` puts what was driven into **the same run**, as one undo step, and the timeline is open again. What was behind the
cursor is gone from it, until it is undone; after **Drive again** the whole run is replaced. The button says which of the two it is. After Stop without keeping, the run is as before.

## 6. Trying variants

For programs that search for a better run: a query, so it never touches the document or the undo steps.

```
runs.try { run, until_step?, at_step?, most_steps?, variants: [ { changes: [ { from_step, to_step, presses, buttons? } ] }, ... ] }
      -> { tried, best, results: [ { state, step, finish_time_s, retries, progress_m, splits, car: { step, position_m, velocity_m_per_s, kmh, direction } }, ... ] }
```

- Each variant is the run with these changes, one after the other, as `runs.set_presses` makes them. It is driven from its first other button on: the state before that comes from the run. It ends at the finish, at `until_step`, or where a run ends.
- **At the finish it ends:** `step` is the one behind it, and what the car crosses while it rolls out is in no list, also for a variant that changes nothing before it.
- **`best`** is the number of the best result: whoever finishes before whoever does not; two that finish by `Score::rank` as everywhere, so on a platform track by retries first; two that do not by `progress_m`. Of several that are as good it is the first, so a program that puts the run as it is first changes nothing without a gain.
- **`at_step`** says where to look: the place in u, `velocity` as three numbers in u per second, the way the car goes (not always the way it looks), and `kmh` as the speedometer has it, in whole numbers, which is too coarse for a search. All of it
  is before that step. `runs.get { at_step }` says the same of the run itself.
- **A call stops** after `most_steps`, and `tried` says how many variants it has come to; the rest goes with the next call. The window stands still for that long. Without it 10 000 steps are driven, about 10 ms, so that a program that calls
  again at once leaves the person a picture that still moves. Up to 100 000 are possible, for when nobody looks: then one call takes up to a tenth of a second.
- **What is copied and compared counts, too,** 1500 buttons as a step, and the changes of one variant are together no longer than one of every button of the longest run (`too_large`).
- What wins is made with `runs.set_presses`, and only that is a step.

## 7. Files

| File | What |
|---|---|
| `tmds-session/src/runs.rs` | the run, its changes, driving again, what it comes to, variants, the commands |
| `tmds-app/src/tracks/editor/mod.rs` | the panel: buttons, the line of results, the words, the narrow form |
| `tmds-app/src/tracks/editor/timeline.rs` | places, painting, and what a gesture means |
| `tmds-app/src/widgets.rs` | the surface that is dragged on, the fields for a step and for a name |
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

Longer runs, changed at the start: 180 seconds are driven and read in 6 ms, all in one; of 600 seconds the first 200 are there after 7 ms and the whole after 29 ms.

`runs.try` on the same drive, one processor core, in variants a second with everything a call does, with `most_steps` at its highest. A call as it is by default takes 9 to 11 ms:

| Changed at | Reported 100 steps later, stopped at 120 | To the end of the minute |
|---|---|---|
| the start | 8 600 | 410 |
| the middle | 9 200 | 630 |
