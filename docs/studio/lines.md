# The lines that ghosts drive

R8 of the [requirements](requirements.md): lines with a thickness, coloured by speed or another value, for all ghosts or for one. How sessions,
commands and undo work is in [session.md](session.md); this page says what is special about lines.

## What it does

**Driven lines** in the details beside the picture is **Off**, **Lines** or **Trails**. Then there are the thickness, for trails the length, **One colour** or **By speed** with ready-made
colours, the colours themselves to click on, and the scale in km/h. Everything else is under **More**:

| Choice | Values | Default |
|---|---|---|
| Change | all lines, or those of one ghost | all |
| Strength | 5 to 100 % | 100 %, a trail 65 % |
| Behind things | hidden, faint, full (in front of everything) | faint |
| Show | all, so far (behind the car), ahead (the next 0.5 to 60 s), trail (the last 0.5 to 60 s) | all |
| Kind | a line, 0.5 to 40 points everywhere; or a ribbon that lies on the road, 0.05 to 8 m | a line of 3 points; a trail is a ribbon of 0.7 m |
| Colour by | speed, speed-up, slide, height | speed |
| Numbers from | all shown ghosts, each one, my own | all shown ghosts |
| Colours | 2 to 8, each at its place on the scale | green, yellow, red |
| Show the scale | yes, no | yes |

Lines are off at first, and each has the colour of its ghost, as before.

- **The scale** is that of the colours in the panel, whoever is followed. Where it does not hold for all lines that are drawn, it says whose it is. If
  all have one colour and some ghost has a scale, it is that one's.
- **Off is off.** A line that is switched on again in the panel goes with all others. Only a program can have the line of one ghost alone; then the panel
  says *1 line is still shown* while lines are off, and can hide it.
- **One colour** and back brings the colours that were there before, also a single one that somebody has chosen. Only this window remembers them.
- **How all lines look is there the next time** ([library.md](library.md) 7.4). What a single ghost has of its own is not.
- **A slider changes nothing by showing it**, also what a program has chosen beyond its ends or with more decimals.

## Trails

A trail is a part of a line like the others (`"part": "trail"`, `trail_s`), so everything a line can have it can have, too. In the panel it is a
choice of its own, since that is how people think of it.

- **It ends at the car**, at the same moment as the car is drawn at, so also between two steps. Towards its other end it gets thinner evenly, and
  fainter by the square: strong for most of its length, then nothing.
- **The usual look** was chosen from pictures: 2.5 s, on the road, 0.7 m, 65 %. On the screen it would lie over the car's back in the view from behind.
  Far away it stays 3 points thick, or nobody would see it from above.
- **Thickness and strength are its own.** Lines and trails each keep what was chosen for them, so neither is carried over: a trail of 1.2 m does not
  become a line of 1.2 m on the road. Everything else, as the colours, is the same for both.
- **Beside the editor** the run and its original are whole lines, also if trails are chosen.
- **After a return** to a checkpoint the old piece stays where it was driven and fades; no way leads to where the car is put.
- **The car that somebody drives** has one if trails are chosen for all, white while each ghost has its own colour. Its range of values is that of the
  ghosts beside it, and without any 0 to 300 km/h. The acceleration is the one of the last 12 steps: a ghost knows also what comes after.

## Commands

`lines.set` (an edit), `lines.get` and `lines.get_legend` (queries). Their documentation is in `commands.rs`. All that `lines.get`
tells can be given to `lines.set` as it is, and changes nothing then.

```json
{ "shown": true, "width": 1.5, "width_in": "world", "opacity": 0.8, "through": "faint", "part": "next", "next_s": 5,
  "colour": { "by": "speed", "stops": [{ "share": 0, "colour": "#28be46" }, { "share": 1, "colour": "#e62828" }], "range": "shown" } }
```

- With `ghosts` it is for these alone. A field that is `null` goes with all others again; so a ghost's own colour is the word `own`, not `null`.
- `as_all_others` in the answer says whether a ghost has no choice of its own. Given to `lines.set`, `true` first lets the ghost go with all others. With either
  value only what differs from the present look becomes a choice; else a look that was read and given back would tie the ghost to it for good.
- What holds for all is the project's, on every track. A medal's own look is that of one track, as its paint is.
- **`width`, `width_in` and `opacity` are those of what is shown**: a trail's if `part` is `trail`, by the same command or already, and else those that
  all other parts have together. `lines.get` tells the same ones. So `{ "part": "trail", "width": 1.2 }` and then `{ "part": "whole" }` leaves the
  lines as thick as they were.
- **Eleven parts** of a look are changed and undone each by itself. A person who drags the thickness and a program that changes the opacity do not get
  into each other's way, and the length of one ghost's trail does not tie it to trails. In the document (`LineField`): `Shown`, `Width`, `Opacity`,
  `Through`, `Part`, `Colour`, `Legend` (only for all), `NextMs`, `TrailMs`, `TrailWidth`, `TrailOpacity`.
- `width_in` without a width begins with the usual width of that kind: 20 points are not 20 m.
- **Project files** (session.md §10) will need these eleven for all and for each ghost: `lines.get` alone tells only the thickness and the strength that
  are in use. Everything is kept in whole numbers, so it is the same after saving. The forms above are the ones to write.

## Colours

- Between two colours the way is a straight one in [Oklab](https://bottosson.github.io/posts/oklab/), a colour space in which equal steps look
  equal. A test checks that they are.
- **For all eyes:** *Blue to yellow*, *Purple to yellow* and *Dark to bright* get brighter all the way. A test looks at them as people do who lack
  the cones for red or for green (after Viénot, Brettel and Mollon, 1999). *Green to red*, the default that was asked for, fails that test, so it does not
  claim to pass.
- **A range that is found by itself** leaves out the lowest and the highest twentieth of the time, and is rounded outwards to tens of km/h. Else the
  start from standing would take up half of the colours. What lies outside has the first or the last colour, so the scale says ≤ and ≥ at its ends.
- Speed is what the speedometer shows, before it is cut to whole numbers. *Speed-up* is taken over 13 steps, since positions are rounded.
  *Slide* is the angle between where the car looks and where it goes along the ground under it. All are worked out from the motion, so medal ghosts have
  them.
- **Not built:** time won or lost against another ghost. It would be one more `LineBy`, with a value for each record.

## Where a line runs

Through the middle of the car, one point per step, but where the drive is straight and even one stretch stands for up to 24 steps. It is never more
than 0.02 m beside the car's way, 0.15 m from where the car was at that moment, and 2 km/h from its speed. Gold's drive on Stadium B1 is 897 stretches
instead of 3842. A return to a checkpoint is a gap.

## How it is drawn

`tmds-render`'s `ribbon.rs`. A `LineOverlay` whose lines know their way up, their step and their value (`push_along`) is uploaded as a ribbon. Nothing else
about overlays has changed.

- **Shape.** Each stretch is one instance of four corners. Where the next one goes on within 45 degrees both end on the same edge; else, and at the
  ends, there are round caps. So there are no gaps and no spikes, which tests check pixel by pixel. Edges are hard, as everything in this picture.
- **On the screen** a line faces the camera. **In the world** it lies flat across the car's way up, so it follows a loop. A flat one is lifted 0.12 m
  above the road, is not hidden by what is less than 0.3 m in front of it (roads are made of flat pieces), and turns to the camera where it would be
  thinner than a pixel.
- **Beside the camera.** A width on the screen means nothing behind it. So what lies behind the near plane is cut off first, with its step and its value,
  and the width is worked out at the cut. A test measures it in every row of the picture.
- **Order.** After everything else: what is hidden, faintly; the opaque ribbons, which write depth, so the nearer strand of a loop is seen; the
  translucent ones, depth first. A number in the stencil's lower 6 bits sees to it that a ribbon covers a pixel once, or every bend would be darker.
  Of two translucent ribbons that cross, the one drawn later does not shine through the earlier one where that is nearer.
- **A trail** is drawn like the translucent ones, but leaves no depth: else its end that is nearly gone would hide what is behind it. Where it crosses
  itself the newer part is seen: it is drawn in pieces, the newest first. A piece ends where the line has turned by about 84 degrees since the piece
  began, so none can cross itself; and since that is the line's alone, a crossing does not flicker while the trail moves on. It is cut exactly at
  its two moments, not at the next point.
- **Only the stretches of the part that is shown are drawn**, which makes up for a trail's pieces.
- **Not faintly on cars.** Their pixels have a bit in the stencil, for the shadows. A line that shone through its own car would look like paint.
- **No fog and no lighting**, as other overlays.
- **What a change costs.** Points are uploaded once. A look is 368 bytes per line, written when it changes. The clock is one number per frame, so a line
  that grows behind the car writes nothing. Another value is 4 bytes per point. The looks are worked out again only if a shown ghost, its start or its
  look has changed, and not for every other change of the session; the range that all have together once for each value, however many lines there are.
- **While somebody drives** no line is uploaded: the race waits for the lines before it begins, and what is added later waits until it is over.
- **The driver's own trail** is a ribbon that grows (`Renderer::growing_ribbon`): room for the last 60 s, 200 KB, asked for once in a drive before the
  race begins, then 52 to 80 bytes for each step. After going back or a restart it is written anew, a few KB. The session says where the car has been
  (`Wheel::passed`).

## Measured

2026-12-23, Ryzen 9 9950X, RTX 5070 Ti (Vulkan), release build, 1920 x 1080, Stadium B1, a drive of 62 s for each line, 24 to 32 % other load. Whole
frames until the graphics card is done, median (95 % under), behind the car:

| Lines | none shown | usual | 14 points, half strong | ribbons of 2 m | dragging the slider |
|---:|---|---|---|---|---|
| 1 | 0.40 ms (0.69) | 0.43 (0.72) | 0.43 (0.70) | 0.47 (0.76) | 0.48 (0.77) |
| 10 | 0.53 ms (0.81) | 0.58 (0.84) | 0.61 (0.89) | 0.56 (0.89) | 0.63 (0.89) |
| 100 | 1.15 ms (1.59) | 1.44 (2.01) | 1.65 (2.13) | 1.74 (2.28) | 2.56 (2.99) |

**Trails**, the same day and computer but at 54 to 86 % other load, 100 ghosts, all looks in turns, medians until the picture is drawn: behind the car 2.15 ms
without lines, 2.63 with lines, 2.83 with trails; in the overview 2.33, 3.05 and 2.95.

**In Chrome** 159 (WebGPU, 1280 x 900, 240 pictures a second), five drives of 8 s each in turns with none, lines and trails: the app works on a frame for
0.7, 0.6 and 0.6 ms (median), and under 1.6 ms for 99 % in all three. Frames are 4.2 ms apart in all three.

**Driving** beside three ghosts with trails, 2000 pictures each without and with one's own trail, in turns within one drive (`how_long_a_trail_takes_while_driving`):

| Own trail | median | 95 % under | 99 % under |
|---|---|---|---|
| none | 0.575 ms | 0.942 | 1.220 |
| 2.5 s | 0.580 ms | 0.965 | 1.223 |

The most expensive picture was 100 half-strong lines in the overview: 2.16 ms (2.61). 60 pictures per second leave 16.7 ms. To repeat:
`cargo test -p tmds-app --release -- --ignored --nocapture how_long_lines_take`. Not measured in a browser or on a weak graphics card.

The site grows by 129 KB, 44 KB with gzip (2805 to 2849).
