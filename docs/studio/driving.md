# Driving live: `Driver`, and the commands that use it

For whoever writes the session (`tmds-session`) and the driving view. `tmds_sim::Driver` is done and tested; the commands below are a proposal
on top of commands.md, R3, and session.md, §6 (both in the session's branch).

## 1. What `Driver` is

Real time and held buttons in, updates of the race out. It has no clock, no keyboard, no threads and no floating point, and builds for
`wasm32`. The same calls give the same drive to the last bit, on every computer.

| Call | |
|---|---|
| `Driver::new(world)` | At the start, before the countdown. **Every driver begins paused** |
| `Driver::take_over(drive, update)` | Goes on from any update of a drive: `Block::drive(world)` of a ghost, advanced in a job |
| `press(buttons)`, `release(buttons)` | Whenever a key or a pad's button goes down or up. A press lasts at least one update; one that is up and down again between two updates is seen as a new press. A keyboard's repeat changes nothing |
| `release_all()` | The window lost the focus, or the keyboard goes elsewhere. What no update has read yet is forgotten, too |
| `turn(elapsed) -> Turn` | Once per frame, with the real time since the last one. Drives what is due, **at most 3 updates**. `turn.events()`: what happened in each; `turn.late`: how many updates there was no time for |
| `update()` | Exactly one update, without time, also while paused: for scripts and tests |
| `pause()`, `resume()` | After a pause the steering, gas and brake that are held count; X, Y and R have to be pressed anew |
| `back(updates)` | Back in time. `Driver::updates_in(Duration)` turns seconds into updates. It goes back over a restart, too, so it undoes a Y pressed by mistake |
| `restart() -> Drive` | From the start, whatever the state. Gives back what was driven until now, to keep it |
| `status()` | `Paused`, `Driving`, `Refused { piece }`, `Over`, `Full` |
| `state()`, `step()` | The car and the race; the timeline's step: record *n* is step *n*, the countdown is negative |
| `drive()` | All that was driven. `ghost::write_ghost(driver.drive(), &about)` makes a ghost of it **at any moment** after the "go" |

**Time.** 30 631 updates in 512 seconds, 59.826171875 a second, counted in whole numbers, so nothing adds up wrongly. If a turn is late by more than 3
updates, the race is that much later than real time: a slow computer drives in slow motion. **No update is ever left out.**

**`back` and Y.** Y is the game's own: a button of the drive, which the ghost's buttons hold only as their beginning. `restart()` is ours: a new `Drive`.

**Left and right together** follow the game: the one held longer wins, two pressed at once cancel. Keyboard and pad together: the host presses a button when
the first of its keys goes down, and releases it when the last goes up.

## 2. The sixth near piece

`Status::Refused` is an event the view answers. The game itself would write outside its own memory here; the update is **not driven**, the car stands where it
was, and `turn` does nothing until one of these:

| The person | Call |
|---|---|
| "Go back two seconds" (the first choice) | `back(Driver::updates_in(Duration::from_secs(2)))`; drives on at once, so `pause()` first to give time for a breath |
| X or Y | `press`: goes on by itself, as in the game |
| tries again with other buttons | `resume()`: the same update once more; it can be refused again |

It happens about once in 600 hours of ordinary driving ([collision.md](../formats/collision.md) §3.4).

## 3. The session

It holds an `Option<Driver>` in the Transport. While there is one, the clock follows it (`driver.step()`), and other ghosts are shown at the same step.

| Command | What it does |
|---|---|
| `drive.start` | Makes the world (a job: the track is placed already, its collision map takes some milliseconds), `Driver::new`, and `resume` when the view is ready. The balloon variant is chosen here, and goes into the world |
| `drive.take_over { ghost, at }` | `at` is a step: update = step + 181. A job advances the ghost's `Drive`; then `Driver::take_over`. Only for a ghost that was checked as `same`: on one that differs, the car would be elsewhere than in the picture. It waits paused |
| `drive.hold { left: true, ... }` | `press` for each true, `release` for each false. `respawn`, `restart` and `horn` act when they go from false to true |
| `drive.pause`, `drive.resume`, `drive.restart` | The calls of the same name. `drive.restart` returns the old drive: keep it when it has a finish or was asked for |
| `drive.back { steps }` | **New.** `back` |
| `drive.stop { keep, name, include_track }` | `into_drive`; with `keep` a ghost from `write_ghost`, an edit of its own. **`include_track` is new:** only for an own track, only when the person said yes. Never for a layout that is one of the game's |
| `playback.step`, `playback.advance { steps }` | While driving: `update()` so many times, with the buttons held |
| `drive.get` | **New.** `status` with `piece`, step, race time, checkpoints, respawns, `late` of the last second |

**Every frame:** `turn(elapsed)`, then the events. The app's keys go straight to `press` and `release` through the session, not as commands in the
log: 60 a second would drown it. What happened is in the drive itself.

**Events:** `drive.checkpoint`, `drive.finished` from `Events`; new: `drive.refused` with the piece, `drive.put_back`. The horn is `Events::horn`, engine and crashes
`Events::step`.

**Errors:** `needs_buttons` for a ghost without them, `busy` as designed, and for a changed car `WriteError::ModifiedCar`: "a drive with changed physics
is never a ghost".

**When nobody can see it:** `pause()`. A hidden tab gives no frames, and the time of a pause is never driven afterwards.

## 4. What goes into a file

`About { skin, driver, date_utc, with_track }`: only what the person says. Track, kind, balloon variant and car come from the world. For `ghosts.export` with another
name or look: `ghost::write_again(file, &about)`, which keeps the drive and every part it does not know.

The fingerprint does **not** hold the kind (race or platform), and counts the pieces **in the order of the race**:
[studio-ghost.md](../formats/studio-ghost.md) §2.5. `TrackLayout::of(&track).fingerprint()` is the one place that works it out.

## 5. Not there yet

- Slow motion on purpose, and pictures between two updates on a fast screen. Both need only the last two states; the drive would not change.
- Touch controls and choosing keys: the app's.
- Several attempts of one session as ghosts: `Drive::attempts()` and `Drive::only(i)` give each of them. An attempt can have 30 minutes; when a session gets longer
  than that, the earlier attempts are forgotten to make room.
