# Sound in the studio (M14)

How the sound of a race gets from the session to the loudspeaker. What the game plays, number by number: [race-sound.md](../formats/race-sound.md).

```
State --> Listening::turn --> steps of Heard --> Output --> Mixer --> samples
          tmds-session                           tmds-app/src/sounds
```

| Part | What it does |
|---|---|
| `tmds-session/src/heard.rs` | `Doing`: what can be heard of a car that is driven by its buttons, exact. `Guess`: the same of a plain recording, worked out. `Ears`: the game's rules, step by step |
| `tmds-session/src/listener.rs` | How far and on which side a sound is. `seen_from`: a camera of ours as the ears. Else the ears are at the chosen camera of the game (`cameras.rs`) |
| `tmds-session/src/sounds.rs` | the switches, the presets, `Listening`, and the commands `effects.set`, `effects.get`, `sound.set`, `sound.horn` |
| `sounds/mixer.rs` | `Mixer`: one step in, that step's samples out, the same every time |
| `sounds/music.rs` | `Stream`: the environment's music at the device's rate, made from its notes ([sound.md](../formats/sound.md) 5) |
| `sounds/feed.rs` | `Feed`: the delay and the fades, for a device that asks for samples itself |
| `sounds/output.rs` | the devices |
| `sounds/race.rs` | `RaceSound`: reads the game's files, and leads all of it once per pass of the UI, for a race and for whoever builds a track |
| `sounds/panel.rs` | the button, the horn, and the switches |
| `tracks/sound.rs` | where the ears are, and the card with the switches |

## Rules

- **Off until somebody switches it on.** On or off and the volume are the person's (`Stage::sound`); they outlive the open game and are in no project. Which effects are
  on, and whose, is in the document and can be undone. It outlives the game as well. All of it is there the next time ([library.md](library.md) 7.4).
- **Never before the first click.** Also if the sound was on the last time: no device is opened, and nothing is said about that, until somebody has clicked, touched or pressed a key in this window (`sounds::has_clicked`). In a browser that very click wakes the
  audio context.
- **There is sound only while the race plays at 1x.** Anything else is silent after a fade of 10 ms. Whoever has the sound on and hears nothing is told why, over the picture: another speed, volume 0, every sound
  switched off, or a device that does not play. The card says it for a pause and while something loads, too.
- **After a jump** the last 300 steps are gone through in silence, so that engines and camera are as if one had listened all along. What began before and ends by itself is
  not heard. The sound begins in the turn after the jump: in a hidden window every turn is a jump, and there would be a blip each time. Only the 16 cars nearest at the moment that is jumped to
  are led up to it: with 100 ghosts that takes 2.4 ms, and took 12 to 18 with all of them.
- **Playing begins with the step where the clock stood**, and from the start always with step 0, so "go" is never lost, however late the first picture comes.
- **The followed ghost sounds like the player's car.** Its engine is the full one; the others share the simple engine of the nearest one. With *all ghosts* each has its own, up to 16 cars and
  32 placed sounds.
- **What can be heard of a ghost is worked out by a job** the first time somebody listens to it; until that is done it has an engine by its speed. A ghost with buttons is heard exactly
  if its check says that they give its recording to the last bit. What is used is what `effects.get` and the card say (`how`): `exact`, `worked_out`, or `ours`. Whether the game itself has it there is `in_the_game`: for a ghost it only plays the engine of the nearest one.
  32 ghosts are kept; the one that nobody has listened to for longest goes first. A job that fails is not tried again.
- **A run** ([editor.md](editor.md)) is nothing but its buttons, so it is always exact: worked out from its own start, buttons and balloon, as soon as it is driven to its end. Other buttons are another recording, and the job for the old one is called off. While
  somebody drags a press the run is another one in every turn; work begins only when it has been the same for two. Kept as a ghost, it is what it was.
- **The ground that this needs** is the track's collision shapes. The host reads the files (about 1 ms), and a job makes the shapes of them.
- **The random crash sound** is chosen by the number of the step, so that the same moment always sounds the same.
- **The ears** are at the picture's camera. In the view of the whole track they are behind the followed car, or nothing would be heard. While nobody has turned the camera behind the car, and always for
  whoever drives, they are at the game's own, with its behaviour in jumps and loops.
- **The music** is that of the environment, as in the game ([sound.md](../formats/sound.md) 5.7). Every step says that it is heard (`Sound::Music`), and the mixer lets it go on from where it was. So it stands while the race does, and
  is not touched by a restart or a jump. At a restart it does not stop for a moment, neither at the wheel nor while a race is watched, nor through X and Y on a platform track: the other sounds fade within a step, and it goes on, as in the game. After a jump there is a gap, as for all sounds. The game lets it go on while the race is paused, after the finish and in the replay, which the card says. When the device is let go, after 10 seconds without a sound, it is forgotten, and begins anew.
  It is mixed before anything is cut off: the DS cuts off the sum ([sound.md](../formats/sound.md) 5.6). For a video from the middle of a race `Mixer::skip_music` brings it to where it is after so many steps, without making the sound in between.
  It belongs to nobody, so it has no *whose*.
- **The countdown** is a preference of whoever watches: `playback.set { countdown }`. The timeline then begins at step -181. Its beeps, its pictures and the lamps of the start have a switch
  each; what is seen of it is in [race-display.md](../formats/race-display.md).

| Preset | Effects |
|---|---|
| As in the game | the music; all of the followed ghost; the nearest other car's engine |
| Everything | the music; all of all ghosts |
| Signals only (`quiet`) | checkpoints and countdown |

Whoever had chosen **Signals only**, or no sound at all, before there was music does not hear any now: what they stored does not speak of it (`choices::without_music`). Since then it always does when these sounds are off.

The switches also have effects that are not heard: `countdown_pictures`, `start_lamps`, `race_display`, `fades`, `turning_sky`, `tyre_smoke`, `car_lights` and `guessed_braking`. That the view widens on boost pads is the camera's (`camera.choose`, `boosts`). They have presets of their own
(`effects.set { seen }`), and neither kind changes the other. The card has a side for each, **Hear** and **See**.

| Preset of what is seen | Effects |
|---|---|
| As in the game (`as_in_the_game`) | all, of the followed ghost or of the car that is driven. The game shows a ghost none of it but the sky, which the card says |
| Everything (`everything`) | the same, with smoke and lamps of all cars. Guessed braking stays off: it is too often wrong |
| Nothing extra (`nothing`) | only 3, 2, 1, go and the start's lamps, or nobody would know when to go. Whoever drives has time, speed and checkpoints in the app's own words |

**While somebody drives,** their car is the followed one. Every update of the drive is worked out a second time with a trace, which takes 2 µs and changes nothing in the drive, and gives what the kept ghost will give. Pause,
**Back 2 s** and **Restart** are new beginnings for everything but the music. The card with the volume stops the car, so whoever moves the slider there hears a short beep as loud as everything will be.

## While somebody builds

In the game's track editor there is no music, but a background sound: one for each environment, 12 seconds long, which goes round from its first sample (`amb_stadium/ambient` and so on). It goes on through a test drive there. What
somebody does has short sounds. The game plays all of them at its full volume, and so do we; the person's volume counts for them as for everything.

There is no race then, so nothing gives steps. `RaceSound::builds` makes them by the clock: about 30 times a second as many as are due, with the background sound in each, and what was asked for until that is over. They go the same way into the same
mixer. So nothing is opened anew for a test drive, and the background sound does not stop for a moment between the two, nor in the drive's pause. A test drive is heard as any race; only where its steps say *music*, the background sound is put.

**Its switch is the one for the music.** In the game it has one of its own (`ambient` in the profile), but nobody hears both at once, and whoever wants no music while they drive will hardly want this. So it is off with **Signals only**, too, and for whoever had no
music before. The short sounds have no switch: they are heard as long as the sound is on.

**In a puzzle they are our addition.** There the game has the race's music while somebody builds, and none of these sounds: blocks are put down in silence ([formats/sound.md](../formats/sound.md) 2, 5.7). With us a puzzle sounds as the rest of the builder does, and the card beside **Sound** says that
it is ours (`while_building` in `sounds/panel.rs`).

**What the builder calls,** all on `TracksView`:

| When | Call |
|---|---|
| In every pass in which it is shown and no test drive is on | `self.builder_sound_turn(ui.ctx(), env)`, instead of `sound_turn`. It asks for the next picture itself |
| Somebody puts a block down, takes one away, turns one, or it cannot be | `self.sound.play(BuildSound::Place)`, `Delete`, `Rotate`, `NotPossible`: once each, before that pass's turn if possible |
| A test drive begins | `self.sound.test_drive()`, once, before its race is shown. From then on `sound_turn` as for every race; not `builder_sound_turn`, which ends it |
| Somebody goes back to building | nothing: the next `builder_sound_turn` does it |
| Nobody builds any more, or the builder is left out of a test drive | `self.sound.over()`, instead of `hide` |

`hide` in between, as when a panel covers the picture, makes it silent and forgets nothing but what was asked for. The game plays *Place* for undo and redo as well, and when a block has no room to turn not *Not possible*, but a crash (`driving/collision_wood_1`).

## The devices

| | Windows, macOS | Web |
|---|---|---|
| Through | `cpal`. Its thread owns the mixer, and steps come through a channel. It asks for no memory | each step is an `AudioBuffer` that starts on the very sample on which the one before ends |
| Steps wait before they are heard | 4 while watching (67 ms), 2 while driving (33 ms) | 80 ms, 40 ms |
| The device's own delay, measured 2026-12-23 | 32 ms | 10 ms + 40 ms, as Chrome tells it |
| No new step comes | the last one is held for 6 more, then a fade | each step ends with a fade, which the next one takes away |
| It goes on after such a gap | with a fade, and a crash goes on where it was held up. Only what was silenced begins anew | the same |
| Too many wait, after a hitch | after 8 steps in a row one is left out, until the delay is as before | the same |
| It is opened | by a thread of its own, which then keeps it: 24 to 29 ms the first time and 13 to 21 ms after that (measured), in which nothing is heard | at once |
| The device is lost | the new default device is tried, up to 4 times in 10 seconds, and half a second later if there is none | |
| Nothing is heard for 10 seconds | it is let go, and opened again with the next sound. Not while somebody is at the wheel | the context sleeps. The same at the wheel |
| Nobody asks for sound any more, as in a minimised window | its thread closes it by itself, 15 seconds after the last step, or 5 minutes at the wheel | the context sleeps while the tab is hidden |
| Not allowed to play | | it says so, and every click or key on the page tries again |

- **The web needs no `SharedArrayBuffer`.** That one exists only on pages that their server isolates with two headers, and GitHub Pages cannot send them. An `AudioWorklet` would work without it too, with
  messages, but needs a script of its own and gains nothing here: the steps come from the page's own thread anyway.
- **Linux:** no sound, as in the Sounds view.
- **When a browser lets something be heard.** All want a click or a key first. Chrome and Firefox are content with one at any time. Safari wanted `resume()` inside the click's own handler
  (WebKit's `AudioContext::willBeginPlayback`, until some version we have not found out); its current source asks for a click a few seconds ago (`hasTransientActivation`). eframe runs the app inside
  `pointerup`, but not inside a finger's `touchend` or a key's event. So the page has **one** context, made and woken in a handler of the page itself while the person's pointer or keyboard is on the sound's button,
  or while the sound is on. It is never closed, only put to sleep. If a key woke it that was not meant for the sound, it sleeps again after a second. Not tried in Safari.
- **The web's fades are a plain type** (`Fades` in `output.rs`): it knows what the browser has been told and how high the sound stands, and a test follows its curve sample by sample. Two rules
  cost us a mistake each. Two fades do not fit into one step: what cancels the fade at a step's end also cancels the end of a rise before it, which has to be told again. And a new beginning may only
  cancel what comes **after** it, or the old sound is cut off instead of fading.

The Sounds view keeps its own player (`sounds/player.rs`). It plays one recording as it is, tells the position, and leaves the change of rate to the browser. On the
mixer it would need all of that again.

- **A device that hangs** while it is opened cannot be stopped, only waited for. After three seconds that is said, and there is never a second thread before the first has got through, however often the sound is switched off and on. A
  device that fails asks for a picture, so that it is said although nothing moves.

## Tests

- `tmds-session/tests/heard_vs_game.rs`: against the real game's logs, and the guesses without buttons against 90 drives ([oracle.md](../oracle.md), M14).
- `tmds-session/src/sound_tests.rs`: watching, jumping, the countdown, driving, the jobs.
- `tracks/sound_tests.rs`: the real UI, also in a phone's window: when the device is told what, and when it is let go. And building, a test drive and back, without the builder.
- `sounds/race_tests.rs`: whole races from the session to the samples, and that a drive sounds the same live and kept. With `TMDS_LISTEN`, a folder, it writes the mixes as WAV files.
- `sounds/mixer.rs`, `feed.rs`, `output.rs`: pitch, volume, side, loops without a seam, no click at any change, the delay, a crash across a gap. The made-up device takes only sounds that are among its recordings, and
  mixes them, so `tracks/sound_tests.rs` can look for clicks after a restart, a jump, a pause and another speed.
- In Chrome (headless, muted, a tap before the loudspeaker), by hand on 2026-12-23: no audio context before the sound is switched on; no gap and no part of a sample between steps; quiet about 20 ms after a click on
  Pause; asleep when another view is shown and after a long pause; quiet within 0.1 s in a hidden tab; taken away by the browser and brought back by a click; one context in all, made inside the click, also with a finger; no
  jump in five restarts.

No test makes a sound. In tests there is no device unless a test makes one up.

## Not done

- `ghosts.add_horn`: a horn on the timeline of a recorded ghost.
