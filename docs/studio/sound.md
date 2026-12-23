# Sound in the studio (M14)

How the sound of a race gets from the session to the loudspeaker. What the game plays, number by number: [race-sound.md](../formats/race-sound.md).

```
State --> Listening::turn --> steps of Heard --> Output --> Mixer --> samples
          tmds-session                           tmds-app/src/sounds
```

| Part | What it does |
|---|---|
| `tmds-session/src/heard.rs` | `Doing`: what can be heard of a car that is driven by its buttons, exact. `Guess`: the same of a plain recording, worked out. `Ears`: the game's rules, step by step |
| `tmds-session/src/listener.rs` | `GameCamera`: the game's own driving camera in whole numbers, also for R2.11. `seen_from`: a camera of ours as the ears |
| `tmds-session/src/sounds.rs` | the switches, the presets, `Listening`, and the commands `effects.set`, `effects.get`, `sound.set`, `sound.horn` |
| `sounds/mixer.rs` | `Mixer`: one step in, that step's samples out, the same every time |
| `sounds/feed.rs` | `Feed`: the delay and the fades, for a device that asks for samples itself |
| `sounds/output.rs` | the devices |
| `sounds/race.rs` | `RaceSound`: reads the game's files, and leads all of it once per pass of the UI |
| `sounds/panel.rs` | the button, the horn, and the switches |
| `tracks/sound.rs` | where the ears are, the card with the switches, the signs of the countdown |

## Rules

- **Off until somebody switches it on.** On or off and the volume are the person's (`Stage::sound`); they outlive the open game and are in no project. Which effects are
  on, and whose, is in the document and can be undone. It outlives the game as well, for as long as the program runs.
- **There is sound only while the race plays at 1x.** Anything else is silent after a fade of 10 ms.
- **After a jump** the last 300 steps are gone through in silence, so that engines and camera are as if one had listened all along. What began before and ends by itself is
  not heard. The sound begins in the turn after the jump: in a hidden window every turn is a jump, and there would be a blip each time.
- **Playing begins with the step where the clock stood**, and from the start always with step 0, so "go" is never lost, however late the first picture comes.
- **The followed ghost sounds like the player's car.** Its engine is the full one; the others share the simple engine of the nearest one. With *all ghosts* each has its own, up to 16 cars and
  32 placed sounds.
- **What can be heard of a ghost is worked out by a job** the first time somebody listens to it; until that is done it has an engine by its speed. A ghost with buttons is heard exactly
  if its check says that they give its recording to the last bit. What is used is what `effects.get` and the card say: `exact`, `worked_out`, or `ours`, which the game does not play for a ghost.
  32 ghosts are kept; the one that nobody has listened to for longest goes first.
- **The random crash sound** is chosen by the number of the step, so that the same moment always sounds the same.
- **The ears** are at the picture's camera. In the view of the whole track they are behind the followed car, or nothing would be heard. While nobody has turned the camera behind the car, and always for
  whoever drives, they are at the game's own, with its behaviour in jumps and loops.
- **The countdown** is a preference of whoever watches: `playback.set { countdown }`. The timeline then begins at step -181. It has its beeps and plain numbers; the lamps of the start are
  not switched yet.

| Preset | Effects |
|---|---|
| As in the game | all, of the followed ghost; the nearest other car's engine. The music is missing |
| Everything | all, of all ghosts |
| Quiet | checkpoints and countdown |

**While somebody drives,** their car is the followed one. Every update of the drive is worked out a second time with a trace, which takes 2 µs and changes nothing in the drive, and gives what the kept ghost will give. Pause,
**Back 2 s** and **Restart** are new beginnings.

## The devices

| | Windows, macOS | Web |
|---|---|---|
| Through | `cpal`. Its thread owns the mixer, and steps come through a channel. It asks for no memory | each step is an `AudioBuffer` that starts on the very sample on which the one before ends |
| Steps wait before they are heard | 4 while watching (67 ms), 2 while driving (33 ms) | 80 ms, 40 ms |
| The device's own delay, measured 2026-12-23 | 32 ms | 10 ms + 40 ms, as Chrome tells it |
| No new step comes | the last one is held for 6 more, then a fade | each step ends with a fade, which the next one takes away |
| Too many wait, after a hitch | after 8 steps in a row one is left out, until the delay is as before | the same |
| The device is lost | the new default device is tried, once in 10 seconds | |
| Not allowed to play | | it says so, and every click or key on the page tries again |

- **The web needs no `SharedArrayBuffer`.** That one exists only on pages that their server isolates with two headers, and GitHub Pages cannot send them. An `AudioWorklet` would work without it too, with
  messages, but needs a script of its own and gains nothing here: the steps come from the page's own thread anyway.
- **Linux:** no sound, as in the Sounds view.
- **Two fades do not fit into one step.** On the web the fade at the end of a step is cancelled when the next one follows, and with it everything planned after that moment: in the first step also
  the end of the rise. It is put back. Without that everything was silent, and no test but one in a browser noticed.

The Sounds view keeps its own player (`sounds/player.rs`). It plays one recording as it is, tells the position, and leaves the change of rate to the browser. On the
mixer it would need all of that again.

## Tests

- `tmds-session/tests/heard_vs_game.rs`: against the real game's logs, and the guesses without buttons against 90 drives ([oracle.md](../oracle.md), M14).
- `tmds-session/src/sound_tests.rs`: watching, jumping, the countdown, driving, the jobs.
- `tracks/sound_tests.rs`: the real UI, also in a phone's window: when the device is told what, and when it is let go.
- `sounds/race_tests.rs`: whole races from the session to the samples, and that a drive sounds the same live and kept. With `TMDS_LISTEN`, a folder, it writes the mixes as WAV files.
- `sounds/mixer.rs`, `feed.rs`, `output.rs`: pitch, volume, side, loops without a seam, no click at any change, the delay.
- In Chrome (headless, muted, a tap before the loudspeaker), by hand on 2026-12-23: no audio context before the sound is switched on; no gap and no part of a sample between steps; quiet about 20 ms after a click on
  Pause; the context closed when another view is shown; quiet within 60 ms in a hidden tab; taken away by the browser and brought back by a click.

No test makes a sound. In tests there is no device unless a test makes one up.

## Not done

- The choice is not kept between visits: the library's settings hold only what is kept of files so far. What there is to keep: `Stage::sound.volume`, `Transport::countdown`, and `Document::effect` for each `Effect`.
- The start's lamps, and the game's own pictures for 3, 2, 1 and go (package E).
- `ghosts.add_horn`: a horn on the timeline of a recorded ghost.
