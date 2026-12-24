# The sound of a race

Which sounds a race makes, when, how loud, how high and from which side, in the game's own whole numbers. The recordings themselves are in
[sound.md](sound.md). Our code: `tmds-session/src/heard.rs` (sections 1 to 4 and 6), `listener.rs` and `cameras.rs` (5), `tmds-core/src/sound/race.rs` (the
game's tables), `tmds-app/src/sounds/mixer.rs` (7).

**How sure this is.** Sections 1 to 6 are compared with logs of the real game: five drives (DesertC3, DesertD4, RallyB5, StadiumA1,
StadiumC2), every call the game made to its sound library. All **268 sounds** begin and end in the same step, and all **125 268 numbers** (volume,
pan and pitch of every sound after every step) are the same ([oracle.md](../oracle.md), M14). Marked **(code)** is what those drives do not contain and
what is only read: the horn, putting the car back, loops on surface 9, a camera that swings round or a car that lies on its roof. Section 7 is about the DS's own mixing: volume and pan are measured at its sound channels, the rest is read.

Paths are those of the decompilation. *fx* is a number with 12 bits after the point: `0x1000` is 1.0. `a * b` of two fx numbers is
rounded, `(a·b + 0x800) >> 12`. A *step* is one update of the race, 512 / 30 631 s. `TICK` is `0x44`, a step on the race clock.

## 1. What there is

| Sound | Recording | Whose | Placed | Section |
|---|---|---|---|---|
| Engine, three layers | `CAR_IDLE`, `CAR_LOW`, `CAR_MED` | the player's car | yes | 2.1 |
| Simple engine | `CAR_IDLE`, `CAR_MED` | the nearest other car | yes | 2.2 |
| Skids | `SKID_TARMAC`, `SKID_DIRT` | the player's car | yes | 3.1 |
| Crashes | `COLLISION_METAL_1` to `3`, `COLLISION_WOOD_1` | the player's car | yes | 3.2 |
| Horn | `HORN` of the skin | the player's car | yes | 3.3 |
| Checkpoint, end of a lap | `CHECKPOINT` of the environment | the player | no | 3.4 |
| Boost pad | `SPEEDBOOST` of the environment | the player | no | 3.4 |
| Countdown | `COUNTDOWN_1`, `COUNTDOWN_2` | nobody | no | 3.4 |
| Music | none: notes for the game's instruments | nobody | no | [sound.md](sound.md) 5 |

So a ghost beside the player has an engine, and nothing else. A sound that is not placed plays at 127 (126 for the library, section 4),
in the middle, as recorded.

**Order in one update:** X, Y and the horn's button, in this order (`updateRace`); the car's physics, in which the boost sound begins; `LocalPlayer::update` with revolutions,
skids and crashes; the trigger lines (checkpoint); the camera; `carAudioUpdate` with the other car's engine, then the player's; the
countdown; and at the end `WorldSounds::update` and `SoundSystem::update`, which work out volume and pan from what is known by then.

## 2. Engines

### 2.1 The player's (`carAudioUpdateEngine`, `src/overlay2/ov002_car_audio.cpp`)

**Revolutions.** What sounds is not the gearbox's number but one that follows it (`LocalPlayer::update`):
`shown += (gearbox − shown) * k`, with *k* `0x4CD` when it falls and `0x19A` when it rises. It is not reset when the car is put back. The car has
idled before a race begins, so it starts at the gearbox's number. The engine uses `shown >> 12`, at most `MaxRPM`.

**Layers.** `Scripts/config/caraudio` ([cars.md](cars.md) 5.7) has for each gear and each layer a highest volume and four revolutions,
`StartRPM`, `SustainRPM`, `DecayRPM`, `ReleaseRPM`, as parts of `MaxRPM`: 1024 is all of it. The gear's index is `gear − 1`; 0 for gear 0;
`ReverseGear − 1` in reverse.

- Below start or above release the layer is stopped.
- Between start and sustain its volume is `MaxVolume · (rpm − start) / (sustain − start)`, between decay and release
  `MaxVolume · (release − rpm) / (release − decay)`, both cut to whole numbers; between them `MaxVolume`.
- **Pitch is volume × 3**, in 64ths of a semitone, so up to 381, nearly six semitones. There is no Doppler effect. A layer that has
  just begun plays its first step at pitch 0: the pitch is set before the sound exists.
- All layers are placed at the car, moved by `forward * 0x19A` (0.1 u).

### 2.2 The nearest other car (`carAudioUpdateCar`, `carAudioUpdateRpm`)

Only the active car with the smallest squared distance to the camera is heard. There is one set of voices and one state for "the other car", which goes on
when another car becomes the nearest.

> In a quick race there are **five cars**: the player, three medals, and the ghost of the race before. If there was none, that ghost stands at
> the start with its engine running, and is the nearest one for the first second. This is in all five logs.

The game does not know a ghost's revolutions. It makes them up:

1. `smoothed += (speed − smoothed) * 41`.
2. If `smoothed < 0x19A`: gear 0, 7000 revolutions. Else the gear is the first whose top speed is above `smoothed`, or 6.
3. `target = 7000 + 2000 · (part of the way from the gear's lowest speed to its highest)`; `rpm += (target − rpm) * k`, where *k* is `0x800`, but
   `0x333` in gears above the first when `target <= rpm`.
4. 800 is taken off, but not below 800.

| | Idling (gear 0) | Driving |
|---|---|---|
| `drive` (0 to 127) | − 1 per step | + 1 per step |
| `CAR_MED` | stopped when `drive` is 0 | volume `drive`, pitch `min(rpm · 800 / 8200 − 500, 300)` + Doppler |
| `CAR_IDLE` | started if it is not there; in that step `CAR_MED`, not this one, gets the Doppler pitch | volume `127 − drive / 2`, pitch only Doppler; stopped when `drive` is 127 |

**Doppler** (`carAudioUpdateDoppler`): with *v* the car's speed minus **the player's**, and *c* the cosine between the car's forward direction and the
way to the camera, `((0x157000 / (0x157000 − v * c)) − 0x1000) >> 2`. That is a ratio used as if it were a pitch, much weaker than the real effect.

## 3. Events

### 3.1 Skids (`carAudioUpdateSkids`)

The car slides if its side speed is above `0x1666` or below `−0x1665` (1.4 u/s) and it is on the ground. Two sounds go on independently:

- `SKID_TARMAC`, if a rear wheel is on surface 0, up to 127;
- `SKID_DIRT`, if a rear wheel is on anything else, the air included, up to 127 >> 2 = 31.

Each gains 18 per step up to its limit while it is wanted, and loses 18 per step when it is not, until it is stopped at 0. In the step in which
one begins its volume is 0.

### 3.2 Crashes (`LocalPlayer::update`, `carAudioPlayCollision`)

If a corner of the car touches something and the waiting time is over, one of the four `COLLISION_*` begins. Which one is a random number, whatever was
hit. Then `0x800` has to go by on the clock, about 31 steps, before the next one.

- `normal` is the mean of the normals of all touching corners, made as long as 1. `c = |normal . velocity's direction|`.
- `volume = share(c) · share(speed * 51) / 127`, from 32 to 127, where `share(x) = (x * 0x3F8000) >> 12`. `speed` is that of the step before.
- It is heard from five times as far away from the car as the last corner that touches, in that direction.
- A pitch is asked for, but before the sound exists, so it never has one.

**The edge of the world:** faster than `0x2000`, and if the car has moved by more than 50 / 4096 u in the last step, `COLLISION_METAL_1` begins at 127, at the car.

If the chosen recording still sounds from an earlier crash, nothing begins.

### 3.3 Horn (`carAudioPlayHorn`) (code)

At 127, at the car, when the button goes down. Not while it still sounds. Skin number modulo 8 is the horn.

### 3.4 Without a place

- **Checkpoint:** in the step in which a checkpoint counts or a lap ends. **Not at the finish**, neither of the last lap nor of a track without laps (`RaceState::onFinishLine`): there the race display takes over, without a
  sound of its own.
- **Boost:** in a step of the physics in which a wheel stands on surface 7 and the car is not pulled by the boost yet.
- **Countdown** (`RaceState::updateCountdown`): `COUNTDOWN_1` when the clock is above `0x2000`, once when it is no longer, and once when it is no
  longer above `0x1000`; `COUNTDOWN_2` when it is 0. So three equal beeps for 3, 2, 1, and another for "go". What is seen with them: [race-display.md](race-display.md).

### 3.5 Put back, and the end (code)

`carAudioReset` stops engines, skids and crashes, not the horn, and all begin anew: with X, with Y, and when the replay begins after the finish. It also starts `CAR_IDLE` for the other car at
once, however fast that car is. So after X or Y it is heard for about two seconds more, while it fades. Horn and crashes of the same update come after the reset and are heard. When the race is left, everything
is stopped.

### 3.6 How long a recording counts as playing

The sound library says that a recording is over **3 to 4 steps after its last sample** (from the logs: between 3.003 and 3.996, for all of them; we take 3.5). Until then its volume and pan are still set, a crash with the
same recording does not begin, and it takes one of the 8 places.

## 4. From a place to volume and pan (`src/sound/world_sounds.cpp`, `sound_system.cpp`)

Each step, for every placed sound:

1. Its place in the camera's axes, `(x, y, z)`: the camera's matrix turned round, where both sums of three products are cut, each by itself (`>> 12`).
2. `distance = length >> 12`, in whole u. Up to 5 the volume is unchanged; from 100 on the sound is stopped, and one that repeats comes
   back when it is nearer again. Between: `volume − ((volume · (distance − 5) · (0x40000000 / 95)) >> 30)`.
3. `side = (cos(atan2(|z|, −x)) · 127) >> 12`, from −127 (left) to 127. In front and behind are the same, and height plays no part.
   Both functions are the SDK's tables: the arctangent has 128 steps per eighth of a turn.
4. `k = |side| >> 1` picks from two tables of 65 entries in the program: a factor for the volume, 1.0 to 0.707, and half of the pan.
   `pan = ±2 · table[k]`, −124 to 124.
5. **At most 8 placed sounds** play at once. The louder ones begin first; one that plays is not displaced.
6. The volume setting: `(volume · 127 + 0x40) >> 7`. So 127 becomes 126.

A new sound is set to 126 and then, in the same step, to its volume. One that is stopped within 8 steps of its beginning goes on until 8 have gone
by, at its last volume.

## 5. Where the ears are

With us the ears are at the camera that was chosen, near, on board or far, for whoever drives and for whoever watches; all of them: [cameras.md](cameras.md).

At the race's camera, `carAudioUpdate`'s argument. While driving that is camera 1 (`src/race/chase1_camera.cpp`), whose rules are in [tracks.md](tracks.md) as far
as a camera at rest goes. While driving, in this order:

- **Direction:** `forward += (car's forward − forward) / damp`, made as long as 1. In the air `Chase1DirectionDampInAir` is nearly 1000, so the camera
  hardly turns. If it is more than a quarter turn off, it takes the car's side.
- **Up:** the same with `Chase1UpDamp`, towards the car's up direction with half its sideways parts, or straight up if the car is upside down in the air;
  then `Chase1RollDamp` pulls it towards straight up.
- **Distance:** `Chase1Distance + speed * 0xCD`, at most `Chase1DistanceMultiplier` times as much, approached by a 16th per step. Upside down in the
  air up to 3 u more (code).
- **Backwards (code):** after 60 steps driving back faster than 2.55 u/s the camera swings round to the front, `0x98` per step, and back.
- **Height:** never below `0xD9A`; after 15 steps in the air, if the camera is not high above the car, it rises by `0x15C` per step up to `0x2400`, and
  comes down by `0x11F`.

**Loops (code):** as soon as a wheel is on surface 9, camera 3 on the bumper is faded in with `0x1800` per second of the clock, and back with `0x20CD` after `0x333` without
that surface. Between the two the matrices are interpolated. **Finish:** the camera stops, waits `0x19A`, and moves back slowly (camera 4).

**A detail that can be heard in the numbers.** `raceTrackResetToStart` moves the camera once while the car is still at the bare start position, before it has
settled on its wheels, and does not reset it after that. X and Y (`raceTrackRestart`) reset it without that. With the damping of Desert and Rally the up direction then stops a few 4096ths away from where it would
otherwise stop, for the whole race.

## 6. Without buttons

A plain recording has places only. `heard.rs` gives for it:

| | From | How good |
|---|---|---|
| Nearest engine | speed, as in 2.2 | what the game does |
| Full engine | the revolutions of 2.2 in the ranges of 2.1 | ours. The real gearbox is not known |
| Checkpoints | the times in the file | the right step |
| Boost pads, skids, crashes | our simulation: in each step the car is put where it was a step earlier, with its speed, and moved once. What wheels and corners then touch is taken for the truth | below |

Three things decide how good that is:

- **A car moves by its speed and by a push** that a wall or a landing has given it and that fades over many steps (`physics.md` 7.5). The recording holds the sum, the tyres go by the speed alone. So the push of each
  contact is kept from step to step and taken off. As it is only nearly right, a car counts as sliding only if it slides both with and without it.
- **A record is written before its update moves the car.** So the side speed that an update goes by is that of the record before.
- **The world's edge** has put the car back already in the recording: it is there when the car stands exactly on it.

Against 90 drives whose buttons are known, one per race, turned into plain recordings:

| | Right | Missed | Too many |
|---|---|---|---|
| Boost pads | 141 | 0 | 0 |
| Hits of the world's edge | 13 | 0 | 1 |
| Crashes, to a tenth of a second | 455 | 1 | 33 |
| Steps of sliding, Rally | 35 203 | 628 | 452 |
| Steps of sliding, Desert | 11 734 | 470 | 313 |
| Steps of sliding, Stadium | 3320 | 451 | 338 |

The volume of a crash is exact in half of the cases and off by at most 6 of 127 in nine of ten.

## 7. What the DS makes of it

What is known, and what our mixer does. The samples of the effects are not compared with the real sound. Those of the music are, with an emulator's ([sound.md](sound.md) 5.8).

**Volume and pan (measured).** Read from the sound channels' registers in ten drives, 65 779 pairs of a number given by the game and the register it led to. **Volume is linear:** the library turns
*v* into `round(200 · log10(v / 127))` tenths of a decibel, and the driver turns that into a 7-bit factor and a divider of 1, 2, 4 or 16. The result is `v / 127` to within 0.13 dB. The driver's
square law applies only to volumes inside a sequence, and those are at full for all race sounds measured. **Pan:** the register is `64 + pan`, cut to 0 to 127, so everything from 64 on is fully at one
side. No pair contradicts either rule; three volumes were only late. Covered are the volumes 0 to 126 and all 115 pans the game can give. A new value reaches the register one to two steps after the
call, rarely three. Measured with the setting "Stereo" only, and without the horn ([emulator-trace.md](../studio/emulator-trace.md), `--registers`).

| | The DS | Our mixer |
|---|---|---|
| Pitch | 64 per semitone, through `SND_CalcTimer` (`snd_util.c`): a whole number of clock ticks per sample | `2^(pitch / 768)` |
| Volume | `v / 127`, in steps of the 7-bit factor and its divider (measured) | `v / 127`, not in steps |
| Pan | `64 + pan`, cut to 0 to 127 (measured). 64 is the middle; the hardware shares the height between left and right in a straight line | the same |
| Between two samples | nothing: each sample is held until the next | a curve through four samples. Most recordings have 11 or 22 kHz, and what the DS adds above half of that is noise |
| New values | at once, once per frame of the sound driver | gliding within the step, which avoids clicks |
| Voices | 16 channels | no limit |
| Too loud | cut off | bent softly above 0.7 |
| Output | 32 768 Hz with 10 bits | the device's rate |

**How often our limit acts.** On the sum of all sounds as it would be without it, in five drives (Rally B5, Stadium B1 twice and C2, Desert D4). *Lost*: the most that any tenth of a second loses.

| | Highest sum | Samples above 0.7 | Above 1, where the DS cuts | Lost |
|---|---|---|---|---|
| Volume at 100 % | 1.19 to 1.72 | 0.3 to 2.5 % | 0.01 to 0.12 % | 0.1 to 0.4 dB |
| Volume at 70 %, as it is at first | 0.58 to 0.84 | under 0.01 % | none | 0.0 dB |
| 14 cars close together, *Everything*, at 100 % | 5.0 to 7.1 | 15 to 32 % | 6 to 18 % | 6 to 11 dB |
| The same at 70 % | 2.5 to 3.5 | 2 to 7 % | 0.9 to 1.5 % | 2 to 6 dB |

These are the effects alone. **With the music** (Stadium B1 twice, *As in the game* and *Everything*): at the usual volume hardly anything is bent, 0.01 % of the samples, and no tenth of a second loses even 0.1 dB. At 100 % it bends from 0.7 on, which is 1.7 to 2.0 % of
the samples; 0.16 to 0.21 % would be above 1, up to 2.07. A tenth of a second loses 0.5 dB at most.

So the game's own sounds are left as they are. The last two rows are something the game never does.
