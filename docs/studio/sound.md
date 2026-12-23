# Sound in the studio (M14)

How the sound of a race gets from the session to the loudspeaker. What the game plays, number by number: [race-sound.md](../formats/race-sound.md).

```
State ──> Listening::turn ──> steps of Heard ──> Output ──> Mixer ──> samples
          tmds-session                           tmds-app/src/sounds
```

| Part | What it does |
|---|---|
| `tmds-session/src/heard.rs` | `Motion`: what can be heard of one ghost, from its buttons (exact) or from its recording (worked out). `Ears`: the game's rules, step by step |
| `tmds-session/src/listener.rs` | `GameCamera`: the game's own driving camera in whole numbers, also for R2.11. `seen_from`: a camera of ours as the ears |
| `tmds-session/src/sounds.rs` | the switches, the presets, `Listening`, and the commands `effects.set`, `effects.get`, `sound.set` |
| `sounds/mixer.rs` | `Mixer`: one step in, that step's samples out, the same every time |
| `sounds/feed.rs` | `Feed`: the fixed delay, for a device that asks for samples itself |
| `sounds/output.rs` | the devices |
| `sounds/race.rs` | `RaceSound`: reads the game's files, and leads all of it once per turn |
| `sounds/panel.rs` | the button and the switches |

## Rules

- **Off until somebody switches it on.** On or off and the volume are the person's (`Stage::sound`); they outlive the open game and are in no project. Which effects are
  on, and whose, belongs to the project and can be undone.
- **There is sound only while the race plays at 1x.** Anything else is silent within a step.
- **After a jump** the last 300 steps are gone through in silence, so that engines and camera are as if one had listened all along. What began before and ends by itself is
  not heard. The sound begins in the turn after the jump: in a hidden window every turn is a jump, and there would be a blip each time.
- **The followed ghost sounds like the player's car.** Its engine is the full one; the others share the simple engine of the nearest one. With *all ghosts* each has its own, up to 16 cars and
  32 placed sounds.
- **A ghost with buttons is driven again** when it is first heard. Only if that gives its recording to the last bit are its sounds called `exact`.
- **The random crash sound** is chosen by the number of the step, so that the same moment always sounds the same.

| Preset | Effects |
|---|---|
| As in the game | all, of the followed ghost; the nearest other car's engine |
| Everything | all, of all ghosts |
| Quiet | checkpoints and countdown |

## The devices

- **Windows, macOS:** `cpal`. Its thread owns the mixer; steps come through a channel. It begins when 4 steps wait (67 ms), holds the last step for up to 6 when none comes, and then waits for 4
  again. If more than 10 wait, it skips to the newest 4.
- **Web:** each step becomes an `AudioBuffer` that starts exactly where the one before ends, 80 ms ahead. This needs no `SharedArrayBuffer`. That one exists only on pages that their server isolates with two
  headers, and GitHub Pages cannot send them. An `AudioWorklet` would work without it too, with messages, but needs a script of its own and gains nothing here: the steps
  come from the page's own thread anyway.
- **Linux:** none, as in the Sounds view.

The Sounds view keeps its own player (`sounds/player.rs`). It plays one recording as it is, tells the position, and leaves the change of rate to the browser. On the
mixer it would need all of that again.

## Not connected yet

`RaceSound` and the panel are complete and tested but nobody calls them. It takes:

1. **After the clock has moved** (`Host::turn_by`, after `session.advance`), or in the view that has the camera:
   `sound.turn(session.state(), rom, |race| world, view)`. `rom` is the `Rc<RomSource>`, `world` the track as it is driven on, `view` the picture's camera. With `None` for the view the ears are at the
   game's camera behind the followed car.
2. **Where the game is closed** (`Host::close_game`): `sound.close_game()`.
3. **In the ghost bar:** `sounds::panel::button(ui, &studio)`; in the side panel `sounds::panel::panel(ui, &studio, sound.error())`.

For somebody at the wheel `Listening` is not enough: there is no recording yet. `Ears` and `GameCamera` can be led directly, with a `Moment` for each update, as `Motion::from_buttons` makes them.

## Tests

- `tmds-session/tests/heard_vs_game.rs`: against the real game's logs, and the guesses without buttons against 90 drives ([oracle.md](../oracle.md), M14).
- `sounds/race_tests.rs`: whole races from the session to the samples, and the panel. With `TMDS_LISTEN`, a folder, it writes the mixes as WAV files.
- `sounds/mixer.rs`, `feed.rs`: pitch, volume, side, loops without a seam, no click at any change, the delay.

No test makes a sound.
