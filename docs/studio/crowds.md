# Crowds: the tries of a training on the track

A training writes a pack ([ghost-pack.md](../formats/ghost-pack.md)): thousands of tries on one track, each with its buttons only. The app drives them again and shows them all at once. This page is about how.
**Built so far:** the crowd in the session, its cars, colours and driven lines in the picture and in a video, a row in the ghost list, packs as files and in the library, and commands for programs.

## 1. In short

- **A crowd is one thing.** Its tries are no ghosts of the list. So undo, the list, sounds and names do nothing for each of them.
- **"n of m" is always known** (`Crowd::count`): how many can be seen, how many are still to come, how many did not come out as in the training, how many have no room in memory, and how many there are. Nothing is left out silently.
- **From another version of the physics** (`sim_version` in the file) the tries are driven all the same, and those that come out the same to the last bit are shown. If none does, the reason is said: *They were made with another version of the toolkit.*
- **Lines that have no room on the graphics card** are given up with a sentence above the picture, and tried again only when something else is wanted: fewer tries, other colours, or the lines off and on.
- **Which first:** the 50 best ones, then the first and the last one of the training, then in turns the next best one and four that are spread evenly over it. So however many are wanted, it is a fair choice.
  The best one has finished in the least time, on a platform track with the fewest retries; of the others the one with the least way left, then with the most points.
- **How many:** 5000 unless somebody wants others, 10 000 at most; in a browser 1000 and 5000 (4). Who asks for more than usual reads before what that takes. Their ways may take 1 GiB, in a browser 256 MiB; if that is not enough, fewer are shown.
- **A part of the training,** from any share of it to any other: then the first ones are chosen among those. Whoever goes back waits for nothing, as long as there is memory for the ways.
- **Only what is the same.** A try is shown if it has come out as in the training, to the last bit (`Pack::is_same`).
- **Whoever drives sees none of them,** and nothing is worked out for them meanwhile.

## 2. How they get there

1. `Session::open_crowd` compares the track, takes the rows and is done, in under a millisecond. The timeline is as long as it will be from then on.
2. The world is the same as for driving; `Common::fits` says whether it is theirs.
3. `Session::next_portion` hands out work: one try each for the first 64, then about 15 ms of driving at once. The host has a thread for each core but two (`host/crew.rs`); in a browser the page does it itself, 12 ms between two pictures, and 4 while something plays. A
   portion can be stopped anywhere and goes on later.
4. What stays of a try is its way (`crowd/way.rs`): every second step in 14 bytes, and 20 for each 16 of those. That is about 8 bytes for a step, where a decoded ghost takes 44. It is off by millimetres. For whoever wants the drive itself there are the buttons.

A video has all that were wanted: it waits for those that were still to come, and drives them on all cores but two meanwhile (`tracks/film.rs`).

**As a file** (`library/packs.rs`): a pack is known by what is in it, or by its ending `.ghostpack`. It goes onto its track if that is open; else the message has *Watch them*, which opens it, as nobody is taken elsewhere unasked. It is there again whenever its track is, until it is
taken off there or the window is closed. A track of the same name with other pieces is refused in words, and one that the game doesn't have is waited for.

**In the library** a pack is a thing like any other ([library.md](library.md) 7.4, `pack`): it is stored when it is opened, if the box is on, and has its row under *Trainings* with *Watch it*. In the recycle bin it is not on its track either, and it is there again when it
comes back. It goes along when the library is exported, one of a puzzle without the layout, as a single drive does (`pack::to_give_away`): the blocks that a puzzle gives are the game's. One that this version can't read, from a newer one or damaged, stays here, and that is said: nobody could say what is in it. One can have 8 MB and all together 64, those in the bin included: that is about 10,000 tries of a minute in each. After a start none is open by itself: driving thousands of tries takes a while, and nobody has asked for it.

**What stays** ([library.md](library.md) 7.6): the colours, the lines and how many are as they were for the last training. The part of the training is not.

**In the list** (`tracks/crowd_rows.rs`): one row above the ghosts, with a switch and "n of m". Its card has the colours with what both ends stand for, the lines, how many, which part of the training, and the five best tries with *Keep this one*, which makes a ghost like any other.

**For programs** ([commands.md](commands.md)): `crowds.open`, `crowds.set`, `crowds.remove`, `crowds.keep` and `crowds.list`. Only a try that is kept is a step that can be undone.

## 3. In the picture

The 200 nearest cars, ghosts included, are whole cars with shadows, and all others are drawn together ([render.md](../render.md), *Crowds*).

**Colours** (`crowd/look.rs`): from best to worst, which is the default, by when in the training, by race time, by points, or none. From purple to yellow, brighter all the way, so that everybody can read them. The outermost
hundredth at each end shares its colour, or one try that is far off would take the colours from all others. Whoever has no value is grey.

**Lines** (`held_strands.rs`) are off at first. Each goes through the places that are needed to be within 12 cm of the car at every moment, and to the graphics card once; what is chosen and how it is coloured is only 4 bytes for each
point. Which part is seen (all, driven, next, a trail) and what becomes of it behind something is as somebody has chosen it for the lines of ghosts; their thickness is their own. The more there are, the weaker is each.

## 4. Measured

2026-12-25, Ryzen 9 9950X, RTX 5070 Ti, at 69 to 100 % other load, release build, 1920 x 1080, Stadium B1, the whole page with the race playing. The first pack is from a real training, the others were made from it with a press a little longer or shorter in each try.

| Tries | First one seen | 100 | All | Their ways | A picture, median | 95 % under |
|---|---|---|---|---|---|---|
| 2469 | 0.05 s | 0.10 s | 0.8 s (1.5 s once) | 59 MB | 5.1 ms | 6.3 ms |
| 5000 | 0.05 s | 0.10 s | 1.5 s | 118 MB | 6.3 ms | 9.2 ms |
| 10 000 | 0.05 s | 0.10 s | 3.0 s | 237 MB | 6.7 to 9.8 ms | 11.5 ms |

**With all lines,** the same day at 18 to 54 % load, in the colours of their ranks:

| Tries | Points | On the graphics card after | A picture without lines | With lines | 95 % under |
|---|---|---|---|---|---|
| 2469 | 1.4 million | 0.13 s | 3.7 ms | 5.2 ms | 6.6 ms |
| 5000 | 2.7 million | 0.27 s | 4.5 ms | 7.6 ms | 9.0 ms |
| 10 000 | 5.4 million | 0.70 s | 7.2 ms | 13.2 ms | 14.8 ms |

That was with 5 cm instead of 12; now they have fewer points.

**A video** of 30 s at 1920 x 1080 and 60 pictures a second, with all lines, asked for while the tries were still to come, the same day at 91 % load:

| Tries | Takes | The file | Memory of the process at most |
|---|---|---|---|
| none | 5.0 s | 30 MB | 1.3 GB |
| 2469 | 12.3 s | 45 MB | 1.4 GB |
| 5000 | 15.0 s | 45 MB | 1.6 GB |
| 10 000 | 20.5 s | 45 MB | 2.2 GB |

While the pictures are made the memory stays the same. The four were made one after the other in one process.

Once, at full load, a picture took 10 to 18 ms with 2469. All tries came out the same.

**In a browser,** the same day at 74 to 96 % load, Chrome without a window, 1920 x 1080, all of the track in view while the race plays. *Ours* is the time of our own code for a picture; *slowed down* is what Chrome does to its processor to be like a slower computer:

| Tries | Slowed down | All there after | Ours without lines | With lines | Pictures a second with lines |
|---|---|---|---|---|---|
| 1000 | no | 10 s | 3.3 ms | 3.4 ms | 164 |
| 2469 | no | 24 s | 4.1 ms | 4.0 ms | 162 |
| 5000 | no | 52 s | 4.7 ms | 4.4 ms | 174 |
| 1000 | 2 times | 37 s | 14 ms | 15 ms | 68 |
| 1000 | 4 times | 111 s | 35 ms | 38 ms | 25 |

The first one is seen after 0.5 to 0.7 s everywhere. Edge is the same. So it is not the pictures that set the limit in a browser, but how long the tries take to come in, as one thread drives them all. Hence 1000 at first, and 5000 at most.

**A computer without a graphics card of its own,** by counting and not measured: the simple car has 446 triangles, and such a one takes 8 ms for a picture with 1.1 million triangles and 35 ms with 6.5 million ([model-import.md](model-import.md) 13), so the cars alone take about 8 ms with 2469, 13 ms with 5000 and 24 ms with 10 000, and the track and the lines come on top.

Not measured: another computer, a phone, Firefox.

To repeat: `what_a_training_costs` and `what_a_video_of_a_training_costs`, with the pack's file in `PACK`; in a browser `tests/browser/crowds.py`.

Whether all of it works in a browser: `tests/browser/visits.py`, where a pack is opened, seen, kept from, stored, found again, and put into the bin and back.
