# Ghost pack: thousands of tries in one file

Status: version 1, decided on 2026-12-25. Read and written by `tmds_sim::pack`. A training writes it, the app shows it. File name: `.ghostpack`.

**Idea:** all tries of a pack are on one track, with one car, from the defined start ([physics.md](physics.md) 9.4). So these are said once, and each try is one row of numbers and its **buttons only**. Places and times come from driving it again. Everything that [studio-ghost.md](studio-ghost.md) has already means the same here.

**Size (measured on 15 drives of agents, 21 to 74 s):** 100 to 624 bytes of buttons, about 7 to 8 for each second; so with its row a one-minute try takes about 0.5 kB, where a `.ghost` takes 59. Packing them again would save about 200 bytes more, and is left out.

**Limits:** 8 MiB, which is what the app takes for one ghost, 20 000 tries, 108 000 updates for each try with the beginning. Little-endian.

| Offset | Type | |
|---|---|---|
| 0 | 8 bytes | Mark `FF 54 4D 44 53 70 0D 0A` (`ÿTMDSp`, line end) |
| 8 | u16, u16 | Version, 1; `physics`, the version of the simulation |
| 12 | u32 | Length of the whole file |
| 16 | 20 bytes | The track's fingerprint |
| 36 | 4 x u8 | Kind, car, balloon, skin |
| 40 | 4 x u8 | P, how many sets of buttons there are, 1 to 255; length of the track's name; length of the driver's name; length of the training's name |
| 44 | u32 | N, how many tries, 1 or more |
| 48 | u32, u32 | The common beginning: its updates, and its length in bytes |
| 56 | u32 | Date |
| 60 | u32 | Length of the parts |
| 64 | 8 + 8 bytes | The car's numbers; the collision meshes |
| 80 | 8 bytes | **Which training it is from:** a number drawn at random when it began, the same in all its packs, also after a stop |
| 88 | bytes | Track's name, driver's name, training's name, P sets (u16 each, rising, each one used) |
| | bytes | **The common beginning,** written like a try: the countdown's 181 updates, or a drive up to where all tries begin |
| | 44 N | **The rows,** by rising number of the try |
| | bytes | The buttons of all tries, one after the other |
| | bytes | Parts, with the numbers and rules of studio-ghost.md 2.3. Part 2 (a program drove) is always there after a training |
| | 20 bytes | SHA-1 of everything before it |

**The training's name** is what the person has typed, or nothing: never made from a path, a user or a computer. The rules of a driver's name, but at most 40 characters and without `/` and `\`. A bad name costs only the name.

**Buttons:** for each press one number, `updates x P + which set`, 7 bits to a byte, the lowest first, the highest bit set if another byte follows, as short as possible. Neighbours differ.

**A row:**

| Offset | Type | |
|---|---|---|
| 0 | u64 | Decisions that the whole training had made when the try ended: its place on a slider from the first to the last |
| 8 | u32 | Number of the try in the training, from 1. Numbers are missing, as not every try is kept |
| 12 | u32 | Updates, without the common beginning |
| 16 | u32 | Length of its buttons in bytes |
| 20 | u32 | Finish time as in the game's ghosts, seconds x 4096. 0: not finished |
| 24 | f32 | Metres that were left to the finish: 0 after a finish, NaN for not known, otherwise finite |
| 28 | f32 | Points earned, always finite |
| 32 | u8 | Why it ended: 1 finish, 2 refused, 3 stuck, 4 out of time, 5 off the track, 6 on its roof, from 100 on a reason of one's own |
| 33 | u8 | 0 |
| 34 | u16 | How often the car was put back to a checkpoint (`respawns` in studio-ghost.md 2.2), 65 535 for that many or more. On a platform track this is the result |
| 36 | 8 bytes | Check value of the state after the last update (studio-ghost.md 2.7). So one can tell that the drive came out the same |

**A reader refuses** a pack in which points, metres or the zero byte are anything else, or in which only one of finish time and reason 1 is there. A reason that it doesn't know is no mistake: the try has ended, and nobody can say why.

**What a reader does.** It goes through the steps of studio-ghost.md 2.1: mark, length, SHA-1, version, parts that must be understood, contents. Rows alone are enough for a list, colours and a slider; a try is driven only when it is shown. If a check value, the finish time or the respawns are not those of the drive, that try is not shown, and it is said how many. After a finish the car rolls on with nothing held, as in a `.ghost`. **Keep this one** makes a normal `.ghost` out of a try, with part 2.

**From strangers:** every length and count is compared with the file before memory is taken. A few bytes can ask for half an hour of driving, so a reader drives only what is shown, in portions. **Which first:** the best ones, and others spread evenly over the training; it says how many of how many.

**What a writer does.** It writes the whole file under another name and renames it, so a reader never sees half of one. `tmds-py` stays below a number of tries and bytes that can be set. When it is full, tries are thinned out evenly over the training; the first, the last and every new best one stay.
