# TMDS Studio: plan and requirements

The toolkit can show everything in TrackMania DS. The next step turns it into a **studio**: drive and record your own
ghosts, direct replays with sound and effects, edit inputs, look inside the physics, export videos, script all of it,
and train AI drivers.

This page says what we build and how we know that it is done. Each part gets its own short design before its code.
Numbers such as `R3.2` are used in commits, tests and reviews.

## Ground rules

- **The game's code is the authority.** What the game does, we do exactly and prove it against the game's own code
  ([verification.md](../verification.md)). What we work out or add ourselves is labelled in the UI: *as in the game*,
  *worked out from the motion*, or *our addition*.
- **Simple first.** A new visitor sees a clean page. Power tools are one click away and never in the way.
- **One way to do a thing.** The UI, JSON-RPC, the command line and Python run the same commands.
- **Your files stay on your device.** Nothing is uploaded. The game file and your saves are never changed.
- **No game content in this repository**, as before. Files we write (ghosts, projects) hold no game data either.
- **Desktop, web and phone** for viewing. Where the web can't do something (such as a local server), the UI says so.

## What medal ghosts can and cannot do

A medal ghost in the game holds where the car was, **not which buttons were pressed**. So:

- Ghosts you drive or edit in the studio hold inputs. The input editor, exact forces and exact engine sound work
  fully for them.
- Medal ghosts can be watched, compared, styled and used as a target. Their forces and drifts are worked out from the
  motion, and labelled so.
- Finding inputs that reproduce a medal ghost is a search problem. It is an experiment for later (R10.9), not a promise.

## Architecture

| Crate | Job |
|---|---|
| `tmds-core` (exists) | Reads the game's formats |
| `tmds-sim` (new) | One whole race step of the game without drawing or sound: buttons, car, the nearby pieces and their order, collisions, triggers, laps, countdown, respawn. Exact and deterministic. Step, save state, restore, explain |
| `tmds-session` (new) | The open project: files, track, ghosts, camera, effects, timeline. Owns the clock and works without a window. Everything goes through **commands** with a JSON form |
| `tmds-render` (exists) | Draws; gains smoke, coloured lines, debug shapes and drawing without a window |
| `tmds-app` (exists) | The UI for desktop and web. Sends commands, shows state |
| `tmds-cli` (exists) | Runs the same commands without a window; JSON-RPC over standard input and output; MCP for AI assistants |
| `tmds-py` (new) | Python package: training environments for CleanRL and others |

Two decisions carry everything else:

1. **`tmds-sim` is exact.** With the same start and the same buttons, every number equals the game's, step by step. A saved state holds
   everything that can influence the future. Where the original would write outside its own memory, the simulation stops and says so.
2. **Commands come first.** A feature is finished only when it exists as a command, not only as a button. There are four kinds: **edits**
   (can be undone; a drag is one step), **view commands** (play, seek, camera; not undone), **jobs** (long work with progress and
   cancel) and **queries**. Views read the state and send commands; they cannot change it directly.

## Requirements

### R1 Opening files and the library
- R1.1 A start page with one clear thing to do: **add your game**. Once it is there, the start page is a small library:
  your game, your saves, your ghosts and projects, and single files.
- R1.2 One place accepts every file, by button or by dropping it anywhere. The toolkit recognises what it is and says what it did with it.
  Nobody has to choose a file type first.
- R1.3 Several saves side by side, each with a name you can change; switch, rename, replace and remove them. "Your
  tracks" shows which save a track is from.
- R1.4 Opening a single model or script never closes the game or a save. There is an obvious way back.
- R1.5 **Remembered between visits:** in the browser's own storage on the web, in the app's data folder on the
  desktop. The next visit opens straight into the game. Works offline after that, as far as the page itself is cached.
- R1.6 The page says plainly what is stored and where, how much room it takes, and has **Forget this** for each item and **Forget
  everything**. If the browser refuses or clears its storage, the app still works and says so.
- R1.7 Files are checked again when loaded from storage. A damaged one is explained and can be removed.
- R1.8 Saves are remembered like the game, without a question. Because they hold player names and leftovers of deleted tracks, a message says at once that
  the save is kept on this device, with **Don't keep it** beside it, and **Forget** later removes all of it.
- R1.9 **Export my library** and import it again, because a browser may clear its storage.
- R1.10 Measured: a new user has the game open after two actions; a returning user sees Tracks without any.
- R1.11 **Deleting ghosts can always be undone.** Deleted ghosts go to a **recycle bin**; only emptying the bin deletes. That is the person's alone, in the app: no command, script or
  assistant deletes a stored ghost for good or empties the bin, whatever rights it has.

### R2 Replay effects
Each effect is a separate switch, with a master switch for sound and one for effects. *Whose* means the
choice between **the followed ghost** and **all ghosts**.

| # | Effect | Kind | Whose |
|---|---|---|---|
| R2.1 | Engine of the nearest car, with pitch, stereo, distance | as in the game | yes |
| R2.2 | Full engine sound of the followed car: three layers by revs and gear. Exact means pitch, volume and timing, not the DS's own mixing | exact with inputs, else worked out | yes |
| R2.3 | Countdown: 3-2-1-go pictures, beeps, start lights | as in the game | |
| R2.4 | Checkpoint sound | exact moment; our addition for ghosts | yes |
| R2.5 | Skid sound | exact with inputs, else worked out | yes |
| R2.6 | Crash sounds | exact with inputs, else worked out | yes |
| R2.7 | Horn: a button, and on the timeline of recorded ghosts | our addition for ghosts | yes |
| R2.8 | Tyre smoke | exact with inputs, else worked out | yes |
| R2.9 | Brake and reverse lights; off by default for ghosts without inputs, where braking is a guess | exact with inputs, else worked out | yes |
| R2.10 | Boost pads: sound, widening view | worked out from the road surface | yes |
| R2.11 | Cameras: bumper, near and far chase, finish pull-back, on-board in loops, behaviour in jumps | as in the game | |
| R2.12 | The game's race display: digits, panels, splits, blinking final time | as in the game | |
| R2.13 | Slowly turning day sky (on by default); fades from and to white | as in the game | |
| R2.18 | The environment's music, from the game's notes | as in the game; stands while the race does | |

- R2.14 Sound starts off, with one visible button and a volume. Silent when paused, while jumping on the timeline, and at speeds other than 1x.
- R2.16 Rows with several effects have a switch for each: the pictures, beeps and lights of the countdown; boost sound and widening view; each camera
  behaviour; sky and fades.
- R2.17 One software mixer makes all sound, for listening and for video.
- R2.15 Presets: **As in the game**, **Everything**, **Signals only**. Your choice is remembered.

### R3 Driving and recording
- R3.1 Drive any track, with keyboard or gamepad. First the 90 races, then platform, puzzle and your own tracks as each is proven, then touch
  buttons on phones.
- R3.2 The car behaves exactly as in the game (R9.1). Countdown, checkpoints, laps, finish, respawn and restart too.
- R3.3 Race against any ghosts while you drive. Every finished or abandoned run can be kept as a ghost.
- R3.4 Ghosts are saved in **the game's own ghost format** ([ghosts.md](../formats/ghosts.md)), written the way the game writes it. What it has no
  room for (the buttons held in every step from the reset on, countdown included; start state, check values at each checkpoint, a fingerprint of the track's layout, car, skin,
  name, version) follows behind the recording, where the game's reader never
  looks and most medal ghosts have leftover bytes. So one file is both a normal game ghost and a complete studio ghost.
  - Without our part, or if it is damaged, the file is still watched like a medal ghost.
  - With it, loading replays the inputs and checks that they give the recorded drive.
  - Files are compared with the game's own writer and read back by the game's own reader. Ghosts in the game's format from
    elsewhere can be imported too; the user picks the track, since the format does not name it.
- R3.5 Take over from any moment of a recorded ghost and drive on from there.
- R3.6 Physics runs at the game's own rate, 59.83 steps per second on average, whatever the screen's. No step is ever missing from a recording.

### R4 Many ghosts
- R4.1 A ghost list per track: medals, recorded, imported and trained. Show or hide, follow, lock, rename, duplicate, reorder, remove.
- R4.2 Per ghost: name, skin, line colour, line style, name tag, transparency, and **start offset** (earlier or later, down to one step).
- R4.3 Select many: change any of these at once; sort, filter and group by medal, source, time or tag.
- R4.4 **CSV** import and export of the list, with one row per ghost and documented columns, checked before anything
  changes, with a preview and clear messages per row.
- R4.5 100 ghosts at 1920 x 1080 and 60 pictures per second on a named computer; more with simpler cars far away. The game's rule that hides
  overlapping cars applies to its three medals only.
- R4.6 Comparisons take offsets into account and say so (race time or timeline time).
- R4.7 A **project** file keeps the track, ghosts, looks, offsets, cameras and effects. Medal ghosts and built-in tracks are referred to, never copied into it. A
  track of your own is included only if you say so.

### R5 Input editor
- R5.1 A timeline of the **buttons** of a ghost, as the game reads them: left, right, accelerate, brake, down (used in the air), respawn, horn; from the
  countdown on; zoom from the whole run to single steps. Steering has no in-between values in the game.
- R5.2 Draw, move, stretch, copy, paste, insert and delete presses; type exact steps; undo and redo without limit.
- R5.3 **Instant feedback:** after a change, the first second that differs is drawn within 50 ms, and the rest of the line follows at once,
  without blocking the page. The target for a whole minute is set when the simulation's speed is measured, for desktop and web. A newer change cancels the older one.
- R5.4 The old line stays visible for comparison, with the difference in time at each checkpoint and at the finish.
- R5.5 Branches: keep several versions of a run, name them, compare them, and go back.
- R5.6 Medal ghosts show their recorded steering, read-only. The editor explains why they have no buttons, and offers to start a new run beside one.

### R6 JSON-RPC
- R6.1 Everything the UI can do and show is a documented JSON-RPC 2.0 method or event: open files, choose views, ghosts, camera,
  playback, effects, editing, physics, export, screenshots.
- R6.2 **Parity is tested:** each command has a method, a schema, documentation and a test. Views get read-only state and a way to send commands, so the compiler catches a button
  without one. Only window layout and focus are exempt, in a written list.
- R6.3 Desktop: off until switched on, on this computer and for this user only, over a pipe and not a port, so that no website reaches it. Also over standard input and output.
  Access to files is limited to folders the user allows, and replacing a file needs a right of its own.
- R6.4 Web: the same methods from the page's own JavaScript.
- R6.6 Works while the window is hidden or minimised.
- R6.7 Names of ghosts and tracks are passed on as data, never as instructions, and only to whoever asks for them.
- R6.5 Batches, subscriptions to changes, progress and cancelling for long work, stable error codes, version negotiation.

### R7 Video export
- R7.1 Export a replay as **.mp4** (H.264, with AAC sound where the system has it), from the chosen camera, ghosts, effects and lines.
- R7.2 Resolution, frame rate, quality, start and end; preview of length and approximate size; progress and cancel.
- R7.3 Rendered frame by frame, so that a slow computer gives the same smooth video. Sound stays in step.
- R7.4 Uses the system's or the browser's own encoder. Before starting it says whether sound is included. Where there is no encoder, it offers numbered PNG pictures
  and a WAV file.
- R7.5 Names, labels and the race display are in the video exactly as on the screen, or left out by choice.

### R8 Lines
- R8.1 Thickness, from a hair line to a ribbon, in the world or constant on the screen; transparency; before, behind or both.
- R8.2 Colour: one colour, or a **gradient by speed** with colours, stops and range you choose, and a legend in km/h. Default green,
  yellow, red. Colour-blind-safe presets.
- R8.3 Gradients by other values too: acceleration, slide, height, time gained or lost against another ghost.
- R8.4 Per ghost or for all, and kept in projects.

### R9 Physics lab
- R9.1 `tmds-sim` equals the game's own code step by step: all three cars, every surface, crashes, jumps, loops, boosts and respawn, over all 90 races with
  generated buttons and long random runs, across piece borders and after restarts. Any difference is a bug, not a tolerance.
- R9.8 A second witness: at least six runs traced in an emulator from the real program agree in every step, among them each car, a loop, a crash, a boost, a respawn and a landing.
- R9.2 Step forward and back by one step, and by one stage within a step, using the stages the game's own code has.
- R9.3 Overlays, each a switch: forces as arrows, speed, wheel contact, collision shapes and the triangle being touched, surface,
  grip limit, checkpoint planes.
- R9.4 **Explain this step:** the equations in readable form with this step's numbers put in, units, and a plain sentence for each. Each value lists what it was made
  from, and recomputing it from that gives the same number.
- R9.5 Graphs over time for any value, linked with the timeline; compare two ghosts.
- R9.6 Try it: change grip, gravity or engine power and see the line change. Clearly marked *not the game's physics*, and never mixed up with
  real times.
- R9.7 Short lessons, such as why a car drifts or how a boost works, that set up a track, a moment and the overlays.

### R10 AI training
- R10.1 `tmds-py`: a Python package with **Gymnasium** environments (single and vector) that work in [CleanRL](https://docs.cleanrl.dev/)'s
  single-file style with little or no change.
- R10.2 Fast: thousands of cars in parallel on the processor, each in its own world, no graphics. Python is called once per batch and step, never per car.
  The target per processor core is set when the simulation's speed is measured. Published benchmarks, with the
  command to repeat them.
- R10.12 Physics runs on all processor cores first. Whether a GPU version is worth it is decided by a measurement: [gpu-training.md](gpu-training.md).
- R10.10 A plain `Sim` below the environments, for research beyond them: step, read and set the whole state, copy, run a batch.
- R10.11 The supported Gymnasium versions are named and tested. A made-up track lets tests and first steps run without the game.
- R10.3 Reproducible: seeds, exact states, saved and restored; the environment has a version in its name.
- R10.4 Choices with good defaults: observations (state, rays to the road edge, path ahead, pixels later), actions (as the
  game's buttons), rewards (progress, time, or your own Python over the whole batch), start states, track sets for training and testing.
- R10.5 Examples in CleanRL style: PPO first, then a second algorithm, with expected learning curves, checked by a short run in the tests.
- R10.6 **Watch them learn:** the app shows many agents at once, live or from a log: coloured by reward, best run highlighted, a slider over
  the course of training.
- R10.7 Every episode can become a ghost: watch it, edit it, export it as video.
- R10.8 A beginner's guide: what an agent, a reward and an episode are, with the app as the illustration.
- R10.9 Experiments for later: finding inputs for medal ghosts, learning from recorded ghosts, self-play.

### R11 Command line and AI assistants
- R11.1 `tmds` runs every command without a window: simulate, edit, manage ghosts, render pictures and video, train and evaluate.
- R11.2 `--json` everywhere, stable exit codes, script files, and help good enough to work from alone.
- R11.3 `tmds rpc` (standard input and output) and `tmds mcp`, an [MCP](https://modelcontextprotocol.io/) server, so that an AI assistant
  can operate the studio. Joining the desktop app that is open is its next part.
- R11.4 The optional assistant is **your** choice of program. The studio contains no AI service, no key and no network access.
- R11.5 Anything that deletes or overwrites says so in its description and can be tried with `--dry-run`.

## Order of work

First what is quickly useful, while the physics is being built; then driving, and everything that rests on it.

| Step | Milestone | First version | Later |
|---|---|---|---|
| 0 | Trials | Playback as commands; a ten-second video on each system; one run traced in an emulator | |
| 1 | M11 Session and commands | Tracks first, then the other views; undo; projects | |
| 1 | M12 Library (R1) | Game, several saves, single files, remembered | Working offline |
| 1 | M13 Lines and ghosts (R4, R8) | Medals and imported ghosts, looks, offsets, bulk changes, CSV, speed gradient | Other gradients |
| 1 | M14 Sound and effects (R2) | Countdown, checkpoint sound, cameras, engine, race display, sky, fades, horn | Exact skids, smoke, crashes, lights and engine from inputs |
| 1 | M10 Physics (R9.1, R9.8) | The 90 races, with the hook that explains each stage | Platform tracks (*done*, [more-tracks.md](more-tracks.md)), puzzle and own tracks |
| 2 | M15 Driving and recording (R3) | Keyboard and gamepad, race your own ghost | Touch |
| 3 | M16 Input editor (R5) | Edit with an instant line, compare | Branches |
| 3 | M17 Physics lab (R9) | Stepping, forces, collisions, explained equations | Graphs, try-it, lessons |
| 3 | M18 Scripting (R6, R11) | JSON-RPC, MCP, command line; each feature brings its commands from the start | |
| 3 | M19 Video (R7) | Silent, then with sound | |
| 4 | M20 AI training (R10) | `Sim`, environments, PPO example, watching agents | More algorithms, training slider |

Steps with the same number can overlap. Each milestone goes live on its own when it is ready. "Later" is still planned, not dropped.

## Files from strangers

Ghosts, projects, CSV files and scripts may come from anybody:

- Every count and length has a limit that is checked first; a run has a longest length.
- Projects never open a path or network address by themselves.
- Scripts are lists of commands, never program code.
- CSV cells that a spreadsheet would run as a formula are made harmless.

## When a part is done

1. Its short design was reviewed before the code.
2. What the game does is compared with the game's own code, in numbers.
3. It has commands, schemas, documentation and tests, and works from the command line.
4. An independent review found nothing serious left.
5. It was tried in the real desktop app and in a real browser, at normal and phone size.
6. The README explains it in plain words.

## Decisions taken as a default

Say so if you want one of them otherwise; each can still be changed cheaply before its milestone starts.

1. The game file is **copied into the app's own storage** by default, with a visible note and a **Forget** button. **Settled by the owner:** saves are kept, too.
2. Sound is off until you switch it on.
3. Ghosts use the game's own ghost format, with our additions behind the recording. The studio does not write into game saves
   or game files.
4. Phones get viewing, driving and simple editing. The input editor, physics lab and training are made for larger screens.
5. Physics changes (R9.6) can never produce a time that looks like a real one.
6. **Settled by the owner:** the site stays at hmatt1.github.io/tmds-toolkit. The owner's other project pages share its browser storage, so
   everything we store has our own name, and we only ever delete what is ours.
7. **Settled by the owner:** the physics may be checked against the real game in the owner's melonDS workbench, from outside through its API, with
   a copy of the game and separate settings.
