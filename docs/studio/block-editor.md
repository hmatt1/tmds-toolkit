# The block editor (M23)

Make a block of your own without Blender, drive over it a second later, and in the end put it into a copy of the real game. The plan it belongs to: [tracks-and-blocks.md](tracks-and-blocks.md) (M23, T3.1 to T3.4). The file and what a drive on it means: [own-blocks.md](own-blocks.md). What the real game takes: [real-ds.md](real-ds.md).
`track-builder.md` and `model-import.md` are on the branches `track-builder` and `models`.

**State: decided (12); the owner may still turn 1, 3 or 5 round. Built: the window with *Shape* (7.2) and the first grounds (7.3), the test drive (4.2), the commands (9); and without a window the lifting rule (2.1), another ground (2.4), holes (2.5), what is said about ends (3), the recipe in the file (8), `tmds blocks lift` (9). All three rules were held against the real game (2.3).** Blocks are stored by themselves (7.2, 11). Not yet: opening its ends, the other grounds and holes, *Put on* and *Paint* in the window, and writing the look into the file.
**(tried)** was tried for this page: with our simulation, full throttle, straight on. **(real game)** was compared with it in an emulator. **(read)** is from the code, **(?)** is a guess.

## In short

- **One changes a block; one does not model one.** The game's block stays underneath. What somebody makes is *how high it is lifted at each point, which ground is where, what stands on it, how it is painted*.
- **Look and ground are lifted by the same rule,** so what is driven on follows what is seen, without anybody thinking of it.
- **Four tools:** *Shape, Ground, Put on, Paint*. *Shape* and the first of *Ground* are there.
- **A point every 4 m, in half metres.** That drives as well as a much finer one (tried), and is coarse enough for a finger.
- **A trial car drives over it after each change,** at three speeds, and its way is drawn on the block. That takes about 1 ms each (tried).
- **The ends stay on the road** unless somebody opens them.
- **Two wishes the game does not grant:** there is no ice, and nothing can go below the ground (1.1).

## 1. What somebody wants first

*I want a hill in this road. I want to drive over it.* Then: a jump, some grass, a wall in the way, another colour.

| | Tool | What it does | Gives |
|---|---|---|---|
| **1** | **Shape** | ready shapes with one click: *Hill, Ramp, Jump, Waves, Table, Bank, Dip, Flat*, with height and length. Then points that can be pulled | hills, dips, ramps, banked roads |
| **2** | **Ground** | click fields of 4 x 4 m: *Road, Grass, Gravel, Sand, Boost, Engine off, Hole* | another grip, boosts, gaps |
| **3** | **Put on** | a *wall*, a *ramp*, a *box* on the fields: length, width, height, quarter turns | obstacles, narrow places, kickers |
| **4** | **Paint** | a picture or a colour for each field, and for the kerbs | one's own look |

**Ready shapes come first, the points second.** A beginner clicks *Hill* and has one that drives well. Whoever pulls a single point makes a spike: at 1 m high it already hits the car at every speed, a hill of 1 m at none (tried). So **a pulled point takes its neighbours along,** 16 m wide at first: 1 m high, that hits only at 259 km/h (tried). Narrower is a choice.

### 1.1 What the game does not have

- **Ice.** It knows twelve grounds, but only grass, gravel and sand have numbers of their own ([cars.md](../formats/cars.md) 5.5). Dirt, wood and stone drive like road, so they are under *Paint*. **The most slippery is grass,** with 30 % of the grip; sand has 50 %, gravel 80 % but steers badly. An "ice" would be grass that is painted white. A real one would need another car physics, and no drive on it would hold in the real game.
- **A brake.** What looks like one is the game's *speed trap*: once a wheel has touched it the engine is off until the next boost, or the next checkpoint that was not passed yet. So it is called *Engine off* here.
- **A dip in the ground.** Below every track lies a floor at height 0 that nobody sees ([collision.md](../formats/collision.md) 4.5). A car in a dip on the ground hits it: in 3 of 12 tries it got stuck, in most others it banged against it (tried). **One level up a dip works,** and so does a hole.
  - So a block has both forms, as in the game, and one edit is for both: **what is below 0 is simply level in the form for the ground.** *Dip* and *Hole* are grey there, and say why in one sentence. **They are grey for a block that is the same at both heights as well** (`can_dip`), as that counts as standing on the ground: Rally's plain road is one, its castle road is not.
  - A hole one level up: 4 m long every car gets over it at every speed (2.5).

  - **A dip of 4 m or more,** and somebody drives on the ground below it: the game can pull that car up through the road. The editor says so.

### 1.2 How coarse

**A point every 4 m: 9 x 9 for a block of one cell.** The outer rows belong to the ends and sides (3). Between the points everything is flat: *what one sees is exactly what one drives on*, corners included. Hills of the same height, cut more and less finely (tried):

| Flat pieces along 32 m | What the car makes of it |
|---|---|
| 8 m long | at 2 m height its body hits the road at each speed; from 5 m on it loses much speed at the foot |
| **4 m** | up to 2 m as with 1 m or less; above that each jump is a little different, whatever the pieces |
| 2 m, 1 m, 0.5 m | no better, and 2 to 8 times as many polygons |

**How high, then?** The plain straight of each environment, lifted at these points to a round hill 32 m long, with its own car (`trial_corpus.rs`). *Bumps*: the body touches the road; *hard*: with 5 m/s or more.

| Hill | Stadium 140, 181, 259 km/h | Desert 164, 213, 295 km/h | Rally 164, 208, 251 km/h |
|---|---|---|---|
| 0.5 m | rolls, rolls, flies | rolls, rolls, flies | rolls, rolls, flies |
| **1 m** | rolls, flies, flies | rolls, flies, flies | rolls, flies, flies |
| 1.5 m | flies, flies, **hard** | flies, flies, bumps | flies, flies, flies |
| 2 m | flies, flies, **hard** | flies, flies, **hard** | flies, flies, flies |
| 3 m | bumps, **hard, hard** | flies, bumps, **hard** | flies, **hard, hard** |
| 4 m | **hard, hard, hard** | flies, **hard, hard** | flies, bumps, **hard** |

*Flies* lands well. One level up it is nearly the same. A landing is a delicate thing: a little faster or higher, and it comes out otherwise, so a table is no rule; the trial car is (4.1).

Higher ones than 1 m are no mistake, jumps are fun; but one should see it before driving (4).

**Heights:** steps of 0.5 m, with Shift 0.1 m; kept in whole centimetres, or a bank would not rise evenly. **From 0 to 11 m,** and one level up from -5 m. Above 12 m the game does not find the block under the car any more ([real-ds.md](real-ds.md) 2.1); up to 11.5 m the car drove along the top, at 13 m it sank into it and banged about, at 16 m up to 3 m deep (tried).

### 1.3 The ready shapes

**Built:** `blocks/lift/ready.rs`: a shape, a height, a length and the way a car goes give the heights of all points. **What a first click makes drives well:** on the plain straight of each environment each car gets over it at all three speeds, on the ground and one level up, and its body never touches the road (`the_ready_shapes`). One set of numbers does for all three environments.

| Shape | First click | What it is | Up to where all is well at all speeds, 32 m long |
|---|---|---|---|
| Hill | 1 m, 32 m long | round | 1 m |
| Ramp | 1 m, 32 m | evenly up, and down within the last 4 m: one flies off its end | 1 m; from the other end Stadium's and Desert's cars hit it hard, Rally's bumps |
| Jump | 1.5 m, 32 m | evenly up to an edge and evenly down, a slope to land on | 1.5 m; Desert and Rally 2 m |
| Waves | 0.5 m, 16 m each | round, all along the block | 0.8 m |
| Table | 1 m, 32 m | up, 8 m level, down | 1 m; Desert and Rally 1.5 m |
| Bank | 1.5 m, 32 m | the right side goes up, level at both ends | 1.5 m |
| Dip | 1 m, 32 m | down, 8 m level, up | 1 m |
| Flat | | takes the heights away | |

- **Shorter is harder:** a hill of 1 m that is 16 m long makes the fastest of Stadium and Desert hit hard, one of 8 m all cars at the two higher speeds. Lengths go in steps of 8 m, from 8 m up to the whole block.
- **On the blocks to begin with** (2.2, without a role, 16, 35 and 35 forms) a first click drives well too, but for *Jump* on two forms each in Stadium (the boost) and Desert, *Dip* on two in Desert, and two of Rally's, 0x4e and 0x2f. The trial car says so there.
- **Even slopes stay even:** a ramp of 1 m becomes 98 cm, 14 for each field. Rounded point by point it bent by 1 cm at each, and that cost 96 polygons instead of 40, and for *Jump* 112 instead of 28.
- **The recipe has only the heights.** The shapes may get better at any time, and no drive hangs on them. `Ready::find` sees from the heights which shape they are, so the sliders are right again when somebody comes back.

## 2. Look and ground

**A block is a base and a recipe.** The base is one of the game's blocks as it is, with all it has: kerbs, banners, lamps. The recipe is what somebody has done (1). Out of the two the program works out four things by the same rule:

1. cut the base along the lines between the points, but only where it bends;
2. lift each corner by the height at its place;
3. give the fields their ground and their paint, and take holes out;
4. put the parts on, and **close the sides** where a lifted edge would show a gap to the ground.

It does so with what is seen, with what is driven on, and with both again for the block one level up; later with the game's simple model for the distance, cut every 8 m. Nobody ever sees the word *collision*.

- **Kerbs come along,** as they are part of the base. So there is no tool for them.
- **Ground brings its look:** whoever clicks *Grass* gets grass that is seen and driven on. *Paint* afterwards changes only the look, and says so once: *It still drives like grass.*
- **Where the two may differ:**
  - where the game's own block does already (banners, lamps, rounded kerbs). The recipe leaves that as it is;
  - a part of *Put on* with the tick *Only to look at*;
  - paint;
  - a model out of Blender (6).
- **Show what is driven on** is a switch in *View*, as everywhere. If the two are further apart than 0.3 m where a car drives, the line below says so. **0.3 m is what a car still drives over; at 0.5 m it stops dead** (tried). Walls are 1 m high at least for that reason: a lower one looks harmless and is not.

### 2.1 The rule

**Built:** `tmds-core/src/blocks/lift/`: `Lift` (heights for a footprint of any size), `lift_ground` and `lift_look`, which both go through the one function `Lift::apply`; `look_pieces` takes a model of the game apart. No crate of its own: it needs nothing but the shape and the model, which are there.

- **A field of 4 x 4 m whose four corners lie in no plane is folded** along its more level way, so everything is flat, and look and ground have the same folds. In the look a fold is left out where it would be less than 5 cm: that saves a fifth to a third of the polygons.
- **The lines go through all of the block.** Cut on one side of an edge only, there would be cracks. A line along which nothing bends anywhere is no line: a ramp is not cut at all.
- **Two triangles of one plane are cut as one square.** Stadium's straight with a hill has 112 polygons so, sides included, and 176 triangles to drive on.
- **On the ground nothing is below 0** (1.1); that is part of the rule and not left to whoever calls it.
- **The sides:** each edge that lay on the ground or in it (most of Desert's blocks are sunk by 25 cm) and now sticks out gets a wall down to where it was, unless something of the block is beside it that comes down to the ground as well, or the block goes on there (another face shares the edge, and something is behind it at any height). A roof above it hides
  no gap: so the posts of Desert's guard rail get down to the ground, and nobody drives under a lifted pillar. The wall has the colours of that edge.
- **What reaches beyond the footprint** goes on with the last slope. For the 16 cm of most blocks that is 2 cm out of its place at most, and for what reaches further 12 cm for each metre. Where an end meets a road (at 0, or exactly 8 m up) and its first field goes up or down by more than half a metre, it would be a lip or a notch of up to 44 cm. There the block is cut at its border, and what is beyond is level with that road.
  Always cutting would cost the straight 24 polygons; leaving it uncut and level would open cracks. At the border itself there is never a step.
- **The light:** the directions at the corners turn with the slope, evenly from point to point, so a round hill looks round.

**Rule 1 is permanent (`LIFT_RULE`).** Whoever gets only the lifts makes the shape anew out of their own game, and it has to be the same `.hzc` to the byte, or the fingerprints differ and every drive on it is lost. So all of the way is part of it:

- **`lift_block`** takes a block, the heights and the number of the rule, and does the rest itself: which file of the game is the base, and in which form it stands (`forms`). A block that is the same at both heights counts as standing on the ground; one that has no model for the ground is always raised; of the balloon it is the first of the three. An
  unknown number of a rule is an error of its own: *it was lifted by rule 2, and this version only knows rule 1*.
- **`Lift::apply`** and all that it calls. **The look goes through the same code, so its pieces are as permanent.** What `look.rs` does with them may get better: the light, and which folds are left out.
- **Writer 1** (`Shape::by_writer_1`): the order of corners and triangles, the cells of the grid, the grid itself, the name of the material, and what is refused. **And what these are given:** `isqrt_u64`, `Hzc::parse` with `surface`, and the names of the models and the footprint out of the game's catalogue. A better writer comes beside it, and rule 1 stays with this one. It never gives back an older file, as `Shape::build` does for a block that somebody goes on working on.
- **21 files in `tests/data/lifted-*.hzc`** never change, on roads that are made up: a hill; something else at each point; -5 to 11 m from one point to the next, raised and cut at the ground; half of it below the ground; a sunk block; corners just nearer and just further than 2 cm from a line; posts under a deck; two cells, and 2 x 3 with a bump in one corner alone; walls on an outer edge, an underside, a foot just below and just above 5 cm, and ends just below and just above the half metre. The same runs in WebAssembly for every
  push. With the game: one checksum over the shapes of all 314 blocks in five lifts, and which of them are refused (`lift_corpus.rs`).
- Whole numbers only, and one fixed order for everything.
- Whatever should come out otherwise is rule 2, beside this one, and a recipe names its rule. **That holds for *Ground*, holes and *Put on* as well,** as soon as they change what is driven on: they get a rule of their own, with files that never change, before anybody can use them.

**What the person is told** (`Told`); none of it is refused, or a later version could take the ground from drives:

- **the highest and the lowest place of the road,** since a block can be 8 m high itself and reach 19 m then. **Too high** is what was low enough before and is more than 3.5 m above its last layer now: 11.5 m for a block of one layer. The game looks in the layer of the car, one above and one below;
- **into its own pillar.** Only Rally has pillars, and they reach up to the level of the block. But the road of the castle is 3 m higher than that, so a dip of up to 3 m is all right there, and only a deeper one is told.

### 2.2 Which blocks

**All 314 blocks of the editor can be lifted,** each in its forms, with its look near and far (measured):

| | A hill along the road | A round hill, or a bank | From 11 to -5 m |
|---|---|---|---|
| Refused, with more than 2048 triangles | none | 60 and 54: large curves, sculptures | none |
| Triangles to drive on, half have up to | 205, 233, 172 (Stadium, Desert, Rally) | 556 to 632 | 113 to 137 |
| Polygons near, half have up to | 294, 238, 193 | 416 to 670 | 137 to 200 |
| Widest crack in what is driven on | 0.3 mm | 0.8 mm | 1 mm |
| Widest crack in the look | below 5 cm, where a fold is left out | the same | |
| Triangles that the grid would lose | none | none | none |

**Where it makes sense is another matter.** A tree, a zeppelin or a loop can be lifted, and nobody wants it. The list to begin with has the blocks of one cell without a role that have a road straight through (4.1), and on which a hill of 1 m drives well at each speed. That is found by driving, not by a list of ours: **8 in Stadium, 21 in Desert, 24 in Rally** (straights, T, crossings, boosts, some with rocks beside them). Starts, checkpoints and finishes work too, but one of Desert's throws the car: later. Larger blocks and curves as soon as the builder can put a road to them (step 4).

### 2.3 In the real game

**31 drives in melonDS over 13 copies, 28 254 steps, 7 656 834 numbers, no difference** to the simulation (`lifted_blocks_agree_with_the_real_game`; [oracle.md](../oracle.md), M23). The lifts first: five copies of the game with a lifted straight, made by this rule and `Shape::build`, their file byte for byte in the copy: 1 m and 3 m in Stadium, a bank and a pulled point together (every field folded), 2 m in Desert and in Rally. Then the ground (2.4), two copies for each environment: a hill of 1 m with the engine off, grass, gravel, sand and a boost one after the other, and a level road of gravel and sand. (These six were only driven: their look is still the road's, since nothing writes other pictures into a copy yet.) **And two copies with five kinds of blocks changed at once, on a track made for them,** out of nothing but their recipes: a dip one level up and two of them one behind the other, a block of two cells, a steep end that is shut, a T with a wall that rule 1 closes on its outside, and an end 8 m up with a road joined to it; then a hole of 4 m in place of each dip. (Nobody drove against the wall of the T.)

**The lifts look right there too:** kerbs, pictures and light go along, near and far, and there is no gap at the ends. What one sees when one looks for it:

- **On Stadium's pale road a hill is hard to see** when one drives towards it: the light alone makes it. In the editor the points and lines show it.
- The closed sides have streaks, as they repeat the colours of the edge. They look like concrete, boards and grass, and stay for now; that is only the look, so it can get better at any time.

### 2.4 Another ground

**Built:** `blocks/lift/ground.rs`, `change_block` and `change_look`. A field of 4 x 4 m is *Road, Grass, Gravel, Sand, Boost, Engine off,* or stays as it was.

**Rule 1 of the ground is permanent (`GROUND_RULE`), and has a number of its own** beside the lifting rule's:

- **Its edge:** the block is cut along each line on which the ground changes anywhere, all the way through. Four corners and two triangles for each field are all it needs: a strip across the straight makes 54 triangles out of 18, a single field 66.
- **What gets it:** in its field everything that looks up and is flatter than 60 degrees, at any height: road, kerb, what is above a tunnel. The game has hardly any face near 60 degrees, and many between 40 and 55, which a smaller limit would have torn apart. How high it is lifted changes nothing.
- **The order: cut, decide the ground, close the sides, lift.** So a field that is lifted to a steep wall is still grass, and a side that closes a gap has the ground that its edge had before anybody painted.
- **A loop stays a loop,** as the game holds the car to it by its surface. Under a bridge the road below is painted as well as the one above: the editor has to say so, above all for *Boost* and *Engine off*. (Choosing one of them would be rule 2.)
- **What reaches beyond the block** belongs to its last field.
- **Whoever paints the outer fields paints the kerb** (decided; the editor may say *with the kerb*). In Stadium the last 75 cm of road and the kerb are in the same field, and no simple rule tells them apart from Rally's banks of earth, which should be painted.
- Nine files in `tests/data/ground-*.hzc`, in WebAssembly as well; with the game one checksum over all 314 blocks with three patterns. With something else on each field 23 large ones have too many triangles and are refused; with a strip or a single field none.

**What the car makes of it** (tried, each ground, car and speed):

- **At the seam nothing happens:** no jolt, no hit. The ground counts one update after a wheel has come onto it.
- **Between road, grass, gravel and sand the one under the most wheels counts, and in a tie the one with the lowest number** (road 0, grass 1, gravel 2, sand 3, boost 7, engine off 8; dirt, wood and stone come after sand too). Two wheels on grass and two on tarmac: tarmac, and *nothing* is different. Two on grass and two on dirt or wood, as in Rally: grass. Two on grass, one on
  the road and one on a boost: grass, and the boost as well. A wheel in the air counts as tarmac.
- **They cost grip, and hardly any speed:** 32 m of them take 3 to 11 km/h off a car that goes straight on. The trial car doesn't steer, so it says little about them.
- **Boost: one wheel is enough, whichever way the car goes.** A field of 4 m gives up to 14 km/h, 32 m up to 45. Its arrows are only a picture.
- **Engine off: one wheel, for a moment, and it stays off** until a boost or a checkpoint; one that was passed already doesn't help. The sentence for that has to be there before somebody uses it: *The engine stays off until the next boost, or the next checkpoint that was not passed yet.* **It is not offered on a start block:** a car might never get away from there.

**What is seen** (`picture.rs`; only the look, so it may change): a picture out of the person's own game, for each ground in each environment. Stadium's grass and Desert's sand are the landscape's, Rally has grass and gravel, and each has a boost and an engine-off of its own. The rest comes from another one's: Rally's grass in Desert, Desert's sand elsewhere, and Rally's gravel. In a copy for the real
DS a borrowed picture takes room of its own.

- Only what is driven on gets the picture, not the top of a lamp. **In some blocks of Desert and Rally the game shows the road more than 30 cm from where it is driven on** (rocks, cliffs, tunnels with a sunk floor); there the picture stays as it was in places, and the editor has to say so.

### 2.5 Holes

**Built:** `blocks/lift/hole.rs`. **Its rule 1 (`HOLE_RULE`) is short, and permanent as the others:**

- The block is cut along each line between a hole and what is none, after the lines of the lift and of the ground.
- **Then everything whose middle is in the field is taken out,** at every height and whichever way it looks: road, kerb, underside, and a bridge above. What reaches beyond the block goes with its last field.
- **An upright face on a line between two fields belongs to the one behind it:** a box beside a hole keeps its wall towards the hole, and one in the hole goes with all its walls. 101 of the raised forms have such faces (counted).
- **The rim gets no wall in what is driven on.** The game's own raised roads have none, and a car that falls short by a little is lifted onto the road there. With a wall of only 30 cm it crashes at full speed instead: over a hole of 12 m Stadium's car then hits at 51 and 73 m/s, where it bumps or hits at 7 without one (tried).
- **What is seen has a rim of 30 cm,** in the colours of its edge, so that the road does not look like paper. That is only look.
- **On the ground there are none:** that form stays as it was, and is not in the file. *Hole* is grey where *Dip* is.
- Seven files in `tests/data/holes-*.hzc`, in WebAssembly as well; with the game one checksum over all 227 forms that are raised, with three patterns.

**What the car makes of it,** across the whole road, one level up (tried):

| Long | Stadium 140, 181, 259 km/h | Desert 163, 212, 295 | Rally's castle 163, 208, 251 |
|---|---|---|---|
| **4 m** | rolls, rolls, rolls | rolls, rolls, rolls | rolls, rolls, rolls |
| 8 m | bumps, **hard**, flies | **hard, hard**, rolls | **hard**, flies, flies |
| 12 m | **hard**, bumps, **hard** | *falls*, **hard, hard** | **hard**, bumps, **hard** |
| 16 m | bumps, bumps, **hard** | *falls, falls*, **hard** | *falls*, bumps, bumps |

- **So a first click makes one field long,** and longer ones belong behind a ramp or a jump.
- **Rally's raised blocks stand on pillars** (23 blocks), and one can be under the hole: the editor has to say so.
- **Where a car is put down there is no hole:** on a start, a multilap or a checkpoint the game looks for the road up to 10 m below that place, and without one nobody can drive the track. The rule refuses nothing; the editor greys that field out, and `tmds blocks lift` says it.

## 3. Joins

**Built, only the words:** `blocks/lift/join.rs`: `Lift::border` gives the heights of an end, and `Join::of` says how two of them meet: *meets the road there; meets the road one level up; is 2.0 m higher than the road there: from there a car hits it.* `tmds blocks lift` says it for the two ends of the trial car's road.

- **Two lifted blocks that meet drive like one** (tried, each environment and speed): a hill of 1 m over both, a table 2 m high over 64 m, a steep edge just where they meet. The 16 cm by which each reaches into the other catch nowhere. **So a hill that is too steep for one block goes over two:** 2 m high it goes well at each speed.
- **A step up to 30 cm is small:** each car gets over it at each speed, up and down. At 40 cm Stadium's stops dead, Rally's hits from 50 on, and at 1 m none gets over it well. Down is easier: from 1 m every one lands well.
- **A step has two sides:** what a car falls from is a wall for the one that comes from there. So the sentence says from where.

**Each end of a road is shut to begin with:** the points on it can't be moved, and so it meets whatever the game's block met. A green line with a tick stands there. The builder knows which borders are ends (its section 3); for the few blocks of step 1 we name them.

- **The sides are free.** There is no neighbour's road, so *Bank* can lift one of them. It comes up from level at one end and goes back at the other.
- **An end can be opened,** by a click on its tick or beside *Its ends*. Then its points move, and the line says what comes of it:
  - level with the road: green again;
  - 8 m higher, a whole level: green, *It goes on one level up*;
  - up to 30 cm: yellow, *A car drives over that*;
  - anything else: red, in metres: *2.0 m higher than the road behind. From there a car hits it.* It is allowed; a jump may be just that.
- **What the builder offers** beside such a block it works out from the shape, as for the game's (`fit.rs`: 0.6 m over 8 m). So opened ends fit each other without a rule of their own.
- **A detail that is easy to get wrong:** the game's straight reaches 16 cm into its neighbours. Ours keep that, since they are made of it. Blocks that ended exactly at the border, or 50 cm before it, were driven over as well (tried); they would show a gap.
- **T3.1,** *a block says how it connects*, is not needed for this. What says it is the shape.

## 4. From change to drive

### 4.1 The trial car

**After each change a car drives over the block three times,** starting 1, 3 and 9 blocks before it: with about 140, 180 and 260 km/h in Stadium, a little more in Desert and less in Rally. It holds the accelerator and does not steer. Its way is drawn on the block, dashed where it flies, with a red mark where the body hits. Beside it, one sentence for each speed: *rolls over it; flies, lands well; bumps on the road; hits the road hard; gets beside the road; leaves the road; ends on its roof; gets stuck.* It is watched from when its nose reaches the block until it is two blocks further and stands on its wheels again.

| (tried, on this project's computer) | 128 triangles | 512 triangles |
|---|---|---|
| the shape as the game's file | 0.1 ms | 0.4 ms |
| laid over the track | 0.05 ms | 0.05 ms |
| the world to drive in | 0.3 ms | 0.3 ms |
| 500 m driven | 0.7 ms | 0.9 ms |

The lifting itself takes 0.4 ms for the ground of the straight and 0.2 for its look, and 3.4 and 1.8 ms for a rich block with every field folded. So all of it fits into one picture, even while a point is being pulled. The new look on the graphics card, and all of it in a browser, were not measured.

- **It is told, not forbidden.** *Hits the road* is a fact about this car at this speed. Whether it is a bad block only the person knows.
- **It claims no more than it did:** straight on, in the middle, full throttle. The sentence for it is in the help.
- **Built:** `tmds-sim/src/trial.rs`. `Course` is the small track with the one block on it, `Course::drive` gives the numbers (speeds, flights, each hit with its place and force, the way), `Trial::verdict` the word, `take_the_wheel` the test drive (4.2).
- **Only the one block wears the lift,** also where the road before it is of the same block.
- **Only where a road goes straight through.** `Course::find` tries it with the game's own block, and `Course::find_along` first the way that the road goes, since a car gets across some blocks as well (`des/0x34`, `ral/0x2f`): the car has to get over it at all three speeds without a hit and without a wheel on the grass. For a curve it would need a driver. There is no trial car then, and the test drive begins from standing, with a short countdown.

### 4.2 The test drive

**Enter: one takes the wheel from the trial car, one second before the block.** The picture stands until a key is pressed; then one drives, with the speed it had. No countdown, no 300 m to drive up first. (`Driver::take_over` does just that with a ghost today (read).)

- **Which speed:** the last one chosen; 1, 2 and 3 switch, also while driving. **R** goes back to that second, **Esc** to the editor, to the same place. Nothing is asked.
- **The test track is the trial car's:** a start, 1, 3 or 9 straights for the three speeds, the block, and 6 straights. On the ground or one level up, as the editor shows it. (Planned was the block once more, twice in a row, so that one meets its joins with itself: not built.)
- **Built:** `tracks/shape/trial.rs`. The session drives the car up to there (`run_up_steps` of `drive.start`), and `drive.restart` leads back to that moment.
- **Nothing counts there,** as with the builder's *From here*: no time, no ghost, nothing to keep or to be asked about.

**On a real track:** *Use it on this track* puts it in place of the game's block, on the track that is open ([own-blocks.md](own-blocks.md) 3, way 1). There one drives and races as always, and *Change it* leads back into the editor. What it replaces and how often is said first: *Stands here 6 times. The medals of this track do not count with it.*

### 4.3 What a stored drive means when the block changes

The rule is there ([own-blocks.md](own-blocks.md) 4): a drive belongs to the checksum of the ground. For the person that means:

| Somebody changes | Older drives on that track |
|---|---|
| paint, name | count as before |
| the ground, and undoes it | count again: the same triangles give the same file |
| the ground | stay, and say *Driven on an earlier version of Small hill*. They can be watched and checked, since that version is kept as long as a drive needs it |

- **A version is made when the block leaves the editor,** not with each pull at a point. (Built otherwise: whatever is stored, a second after a change, is the next `revision`. The library keeps only those that a drive needs.)
- **A track goes on with the version it had** until somebody says otherwise: *Small hill has changed since. Use the new one here? 2 drives were made on the old one.* Only the track from which one went into the editor gets the new one at once. (Built so, for the tracks of the window: they have the new version as soon as somebody leaves the editor, unless they leave it for an old drive. While somebody drives nothing changes under them. And the version that a track has counts as needed: whoever finishes a drive there in a moment needs it.)

## 5. The real game, in one line

Below on the right, small and grey, always there: *Real DS: fine*, or *Real DS: may stutter*. **It goes by the stored file, since a copy of the game is made of that** (7.4): with its look in there it counts what a DS gets, polygons and corners, at the worse of the two heights. *Real DS: not yet* stands there if a copy would show the game's block, and a click says why: stored before there were looks, no room for one, or not stored at all. In the second before a change is stored it counts what is seen here. **Grey as well if it is the second:** the first hill of 1 m has 132 triangles already, and nobody who only plays here has done anything wrong. Yellow is for whoever makes a copy of the game. A click says what that means and has the numbers: near, far, triangles to drive on. (Built so; pictures and room in the memory come with *Paint*.) The numbers stood in the line at first, *132 of about 100 triangles*, and said nothing to a beginner.

| | Good | More than the game itself has |
|---|---|---|
| Polygons near | 120 | 366, 542, 354 (Stadium, Desert, Rally) |
| Polygons far | 50 | 132, 282, 181 |
| Corners near, far (measured) | 330, 140 | half of Stadium's have up to 328, 138; the most in a block of one cell: 898, 1248, 999 and 372, 824, 525 |
| Triangles to drive on | 100 | 360, 372, 197 |
| Pictures of its own | 1 of 64 x 64 in 16 colours | |

**It forbids nothing.** Here the block works all the same.

**The honest part: a plain block stays small, a rich one does not** (counted for all 212 blocks of one cell):

| | As it is | Cut along the road | Cut both ways |
|---|---|---|---|
| Stadium's straight, seen | 12 | 96 | 144 |
| The same, driven on | 18 | 144 | 256 |
| Half of Stadium's have up to, seen | 125 | 246 | 454 |
| Desert's | 135 | 210 | 395 |
| Rally's | 70 | 153 | 257 |

(Sides that are closed, 16 more on a hill, are not in it. Nor is *cut only where it bends*, which makes it fewer.) Half of Stadium's blocks are at the 120 before anybody touches them. So for the real game one takes a plain block; the list to begin with shows those first.

## 6. What stays with Blender

**Not here, and not later:** single corners and edges, round things, loops, tunnels, letters, pictures wrapped around a shape, movement. Nor a pencil for pictures: there are programs for that, and a picture can be dropped on a field.

**There and back, with the same block:**

1. *Save as 3D model…* writes the block as it is now, look and ground, with our notes in it (`models.md` on `models`), and its `id` and `revision` besides.
2. Changed there and dropped on the window, it is known by them: *Is this a newer version of Small hill?*
3. **What comes back is the new base.** Its hill is part of the model now. The recipe starts empty on top of it, and *Shape*, *Ground* and *Put on* work on it as on a block of the game.
4. **The ground:** if it was changed in Blender too, that one counts. If only the look was (`road_has_moved` tells, `model-import.md` 13), it asks: *Drive on what you see, or on the road as it was?* The first takes the seen shape; if that has too many triangles, it says so, and that a simpler one can come from Blender (`... collision`).
5. The recipe from before is not lost: it belongs to the version from before.

## 7. The hand

As in the builder (`track-builder.md` 2.2 to 2.4), so that nobody has to learn two:

| Does | Mouse and keys | Touch |
|---|---|---|
| Ready shape | click on its picture. It is there at once, in place of the last one | tap |
| Pull a point | drag it up or down | tap it, then **Higher**, **Lower** |
| Half a metre | Page up, Page down | the same buttons |
| Ground, paint | click a field, or draw over several | tap field by field |
| Put a part on, turn it, take it away | click, R, Del | **Put it here**, **Turn**, **Remove** |
| Look around, move, zoom | drag beside the block, or with the right button anywhere; middle or Shift; wheel | one finger, two fingers |
| From above; all of it | T; F | *View* |
| Undo, redo | Ctrl+Z, Ctrl+Y | the buttons |
| Test drive, and back | Enter; Esc | the button |

**One difference to the builder:** there only a click builds, and whoever drags looks around. Here a drag *that begins on a point or a field* works, since pulling is the whole idea. One that begins beside it looks around. With a finger a drag always looks around, as on a phone the block fills the picture.

- **Undo:** the recipe is one value of the document, as a track is one in the builder (its 5.2). It is below 1 KB (?). One pull is one step, however long it takes.
- **It keeps itself,** a second after the last change. No Save button. *Go back to how it was before* as there.
- **One sentence at the lower left,** always the most important one. In this order: it is not stored; what spoils a drive and no trial car shows (the game loses the road up there, a car is pulled up through it, the pillar); a car that gets stuck or hits, with *You can leave it like that*; else *All three cars get over it well*, and where there is room *It meets the road at both ends*, or *at every end* of a T. If a click can help, there is a button that makes the shape as a first click does: *Make it 1 m*, *Make it 32 m long*, or both. On a phone the line has the name and *Stored* besides.

### 7.1 The window

Four sketches were drawn by a script, with a road of our own and with the ways that the simulated car really took over hills of 3 m and 1 m; numbers and names are made up. They are not in the repository.

```
< Track   Small hill   Rename                                    Undo  Redo  |  TEST DRIVE
+--------------------------+-------------------------------------------------------------+
| Shape Ground Put on Paint|                                  -- 140 km/h: flies, lands   |
| [Hill] [Ramp] [Jump] [~] |        the block between two       -- 180 km/h: hits once     |
| [Table][Bank] [Dip] [__] |        plain ones, its points,     -- 260 km/h: hits hard     |
| Height       -  3.0 m  + |        a green line at each end,                              |
| Length       -  32 m   + |        the three ways of the                                  |
| Points move  -  16 m   + |        trial car                                              |
| On the ground | One up   |                                                               |
+--------------------------+-------------------------------------------------------------+
  Above 140 km/h cars hit the road behind this hill.  Make it 1 m       Real DS: 112 of ...
```

**At 390 points** the picture is above, the four tools and the ready shapes are below, and *Higher* and *Lower* are at the right edge, where a thumb is. The three sentences of the trial car become one, for the worst.

### 7.2 What it is made of (step 1)

**Built,** without what the last point says.

1. **A mode of the Tracks view, as the builder is,** and not of the page *Blocks*: the picture with its light, the test drive and the race are there. *Change this block* on the page *Blocks* and beside a chosen block in the builder lead into it, and *Back* leads to where one came from. Whoever does that a second time with the same block of the game goes on with the one they have; *More, Begin another one* makes a second.
2. **Which blocks:** all of one cell without a role, in 262 forms (on the ground, or one level up). 80 of these have the trial cars. On the others no road goes straight through, the editor says so, and the test drive begins at a start.
3. **The block is the session's,** as a built track is: `Value::Block` beside `Value::Track` in the document. So undo and redo are there. `tmds-session/src/own_blocks/`: `mod.rs` (the block, pulling, the ends), `commands.rs`, `trial.rs` (the three cars, for whoever has the game's files).
4. **Where its roads end** nobody has named: the builder's `Fits` knows it from the shape (`BlockKit::ends_of`), and with it the way the road goes. The trial car takes the same way on all 54 roads of 2.2. **All ends are shut:** at a T the side road as well, so a hill comes down steeply there.
5. **`tmds-app/src/tracks/shape/`:** `mod.rs` (the mode), `stand.rs` (the block on its track, points, ways), `place.rs` (the picture, pulling), `paint.rs` (the grounds), `bars.rs`, `trial.rs`, `words.rs`. The lifted look is `tmds_models::lifted::LiftedBase`, the same as on a real track.
6. **The picture shows a track like the trial cars',** with 3 straights before the block, which wears a model that is new after each change (`TrackPicture::wear`). It never goes through a `.glb`.
7. **While a point is pulled** all of it is made anew for each step of half a metre: the shape, the three drives, the look. If that takes longer than 14 ms, it waits until the point is let go. How long it takes in a browser was not measured.
8. **The ways of the three cars are drawn beside each other,** half a metre apart. All three drive in the middle of the road, and one would hide the others.
9. **The ways in:** *Change this block* on the page *Blocks*, beside a chosen block in the builder (it opens the block that stands there, and *Back* puts it in that place: [track-builder.md](track-builder.md) 9.11), and on the page of a stored block; that one leads back to the library. **Whoever begins with a block of the game that they have changed another day is asked:** *You have changed this block before. Go on with "My block"* (the three newest), *Begin a new one*. Nobody has to answer: the first change is one.
10. **Not in it:** *Put on* and *Paint*, which have no tabs yet; holes are not mentioned; no end can be opened. **Theirs, not built here:** the store and the list of `.tmdsblock`, *Use it on this track*, and drives on such a track (`own-blocks`).
11. **It is stored by itself** (`tmds-app/src/library/made_blocks.rs`): a second after the last change, at once when somebody leaves the editor, and before the game or the window is closed. *Stored on this device* or *Not stored* stands beside the name, and why not below the picture. Each time it is the next `revision` of the same thing in the library. A block that is as the game has it is nobody's work and is not stored, unless it was stored before: then it is flat there, too, with the game's own shape made by rule 1 in its file (on a track that is another ground than the game's, so without medals).
    - **One version at a time is on its way,** as the library takes the next one only in place of the one it has. If the game is closed meanwhile, the last version waits for its turn without it (`Aside`), and the window asks if that is never stored.
    - **What could not be stored** is tried again with the next change, when the library was read again (somebody has made room), when somebody leaves the editor, and once before the window closes. A closing game or window names it, and there it goes for good: nothing brings it back.
    - **A phone's tab that goes** leaves what is not stored in the browser's short storage, as with tracks (`library/left_blocks.rs`): the last file and the recipe, since no game is at hand in that moment. Without looks, which would take many times the room; the next visit makes them again. It stores all of it, whatever page it begins on.
    - **Deleted in the library:** out of the project, or, if it is in the editor, *Not stored* until the next change. **Changed in another window, too:** what is changed here becomes a block of its own, with another `id`, and that is said.
    - **What comes back out of the recycle bin** beside the newer version is called *My block (older)*, and becomes a block of its own when somebody changes it.
    - *More, Remove this block* takes it out of the project, and undo brings it back.
12. **What the library calls it counts** in the editor, too, until it gets another name there. Undo changes nothing of that. **The whole file stays with the block** (`own_blocks/keeping.rs`): holes and open ends out of its recipe, though nothing here changes them yet, and every entry that this version doesn't know. Undo is about name, heights and grounds.
13. **Out of a file** (`TmdsApp::edit_block`): refused in words is a block without a recipe or with a newer one, one with a look that did not come out of the recipe (`made`), one whose shapes are not those that come out of its recipe, and whatever 2 leaves out. **If it has an author or a licence it is somebody else's:** the change is another block with an `id` of its own that names them in `based_on`, and theirs stays where it is. Only opening a file stores nothing.

### 7.3 The second tab: *Ground*

**Built: *As it was*, *Grass* and *Boost*** (`tracks/shape/paint.rs`, `own.ground`). *Gravel*, *Sand*, *Engine off* and *Hole* are still a plan.

- **By mouse** a drag paints from its press on, and all of it is one step for undo. One that begins beside the block looks around until the button is up, whatever comes under the mouse. **By finger** each tap paints a field; the tab shows the block from above then, and leaving it turns the view back. *Back* leads out of the tab first. *The whole block* paints every field.
- **Where a hill hides a field** the one in front is painted.
- ***As it was* has a sign and no picture:** our *Road* is not always what was there, and the top of Stadium's picture of it has advertisements.
- **The three cars** say how fast they are two blocks behind a painted one. The whole plain straight as a boost, in km/h for the three speeds: Stadium 199, 229, 293 become 236, 260, 336; Desert 236, 263, 311 become 280, 297, 318; Rally 228, 245, 252 become 248, 251, 252, where the fastest gains nothing. Grass takes 3 to 10 of them.
- **Each of the 174 blocks that the editor offers takes both grounds** (`paint_on_every_block`).
- **Real DS** counts the paint as well, as a copy would have it (5).
- **On a phone on its side** the tabs are above, beside the name: each row next to the picture counts there.

**The plan, and what is known for it:**

**There already:** the rule, permanent (2.4), and the look in the window (`LiftedBase`). The real game agrees with the simulation on each ground, on gravel over the fewest steps, 432 ([oracle.md](../oracle.md), M23). Missing is the look in a copy for the DS.

**What each does to the car** (read: `CarPhysics::updateSurface`, `car_physics.cpp:1508`; numbers from the game's `config/vehicles`):

| | Grip | Steering slow, fast | Drag | What the person is told |
|---|---|---|---|---|
| Road; dirt, wood, stone | 100 % | 100, 100 % | none | *As on any road* |
| Grass | 30 % | 100, 100 % | 0.10 a second | *The most slippery there is* |
| Gravel | 80 % | 80, 40 % | 0.12 | *Hardly turns when it is fast* |
| Sand | 50 % | 100, 100 % | 0.12 | *Slides, and slows a little* |
| Boost | as road | as road | none | *Full throttle by itself* (pull x 5, 4.5, 3.45 in Stadium, Desert, Rally) |
| Engine off | as road | as road | none | *The engine stays off until the next boost or new checkpoint* |

- **No ice:** the game has none (12, 1). **No *Dirt* to choose:** it drives like road, only the tyres are quieter.
- **Our *Road* is tarmac, and Rally's plain road is not** (found for this plan): it is dirt with grass beside it. *Road* painted there sounds otherwise, and with two wheels on it and two on grass the tarmac counts, where dirt gives way to the grass. The rule can't change any more. So taking paint away is ***As it was***, never *Road*, and Rally does not get *Road*.
- **The trial cars can't show grip.** With grass on a field, a row, the right half or all of it, level and on a hill of 1 m, on each environment's plain straight, their sentences stay the same (tried): they drive straight on. So the speed behind the block stands beside each, and on soft ground *They don't steer: try the turn yourself.*

**Which blocks:** all that can be changed now (7.2, 2). A field is painted at every height, under a bridge too, and with the kerb; loops stay loops.

**In the window:** 8 x 8 fields instead of the points. On the left the grounds as pictures from the person's own game, *As it was* first. A click paints a field, a drag that begins on the block several, as one step for undo; by finger field by field, seen from above. Both heights are painted at once, as the recipe has one for both.

**What a real DS allows:** paint adds few triangles: Stadium's hill of 1 m has 132 without it, 156 with one field, 132 with a row, 144 with one half (measured; what is seen was not counted). Pictures cost only where they are borrowed ([real-ds.md](real-ds.md) 3.2 has the room): grass in Desert and gravel in Stadium and Desert 2 KB each, sand in Stadium and Rally 4 KB, which in Stadium is half of what is left for compressed ones. Whether blocks really share the landscape's grass and sand was not looked up (?). **Nothing writes this look into a copy yet, and no emulator has shown it:** until then a painted field in a copy drives like grass and looks like road, and whoever makes the copy has to be told.

**The smallest first step: *As it was*, *Grass*, *Boost*.** Everybody knows both, and a boost shows in the trial cars' speeds at once. **Built.** After it: *Gravel*, *Sand* and *Engine off*; then *Hole* (2.5); then the look for the DS, with a drive in the emulator for each environment, near and far, before a painted block is offered for a copy.

**Decided:** *Boost* in the first step, and no *Road* in Rally.

### 7.4 The look into the file, and so into the real game (built; seen in melonDS, not on a real DS)

**The way is there already, only nobody goes it.** `LiftedBase::model` makes the look, `Thing::write` a `.glb` of it, and `block_looks` ([model-import.md](model-import.md) 14) makes of that what the DS reads. **(tried)** by a test that was thrown away: all 262 forms that the editor offers, as they are, with a hill of 1 m, and with a row of grass on it, near and far. Each came through, and all corners have directions and none a fixed colour, so the light should be the game's at each time of day.

**What is written:** `ground.glb` and `raised.glb` for each form that has a shape of its own, the near model and the one for the distance in the same file, with our notes, and their checksums in `made`. Never the DS's own form: whoever makes a copy makes that anew (own-blocks.md 1).

- **The recipe stays what counts,** the look is only what comes out of it. The window goes on showing the block by its recipe, in the light of the moment. A look that `made` does not name was changed elsewhere, and stays what is seen (8).
- **The far model** is lifted with every other point (`Lift::for_the_distance`), and paint goes there as well (tried).
- **The arrows of a boost** need the way of the road (`LiftedBase::turn`), which so far only the window works out.

**What a DS has to draw** (tried, polygons and corners as they are sent; a picture has room for 2048 and 6144, and **Stadium's races run out of corners first**):

| | Near, as it is | Near, hill of 1 m | Far, as it is and with the hill | Hills with more polygons than any of the game's blocks there |
|---|---|---|---|---|
| Stadium's plain straight | 12, 44 corners | 88, 204 corners | 5, 18 | |
| Half of Stadium's forms have up to | 122, 328 | 240, 624 | 45, 62 | 13 of 97 near; 6 far, 5 of them without a hill, too |
| Desert's | 114, 328 | 203, 545 | 56, 70 | 1 of 110, 0 |
| Rally's | 52, 134 | 112, 328 | 26, 38 | 2 of 55, 1 |

Ten such straights in one picture are 1600 corners more, and a race in Stadium has 3257 on average. So the DS line counts corners, too. **Strips** are the writer's work; squares stay squares.

**Pictures.** The block keeps the game's, for nothing. Paint costs 2048 bytes for each picture that is not the environment's, once for all blocks:

| | Grass | Boost |
|---|---|---|
| Stadium | 2048, and coarser: 64 x 64 for 128 x 128. **It could be free:** the landscape's `grass` is loaded before the blocks (read, `ov002_track_scene.cpp:253-279`), and the game takes what has the same name. The writer only looks at blocks so far | free |
| Desert | 2048 | 2048 |
| Rally | free | 2048 |

**It may not be given away.** With the look the file has the game's own shape and pictures in it. The rule is there (own-blocks.md 1.1): `made_from` says it, now with `"look": true` as well, `something_of_the_game` is *yes*, and *Share* and the patch refuse. A copy of one's own game is for oneself. What can be passed on later is the recipe alone (8), without shapes and looks.

**What it costs:** half of the looks are up to 70 KB for each height, the largest 203 KB, before packing; the straight with a row of grass has 6 KB without them. 15 ms for each height, 30 at most (release, one core). A browser was not measured.

**Steps:**

1. **Built: the editor can open a file with such a look,** so that an old tab does not refuse what the next version stores. A look that `made` names is no reason to refuse (`Recipe::has_made_look`), and it is left out when the block is stored again. Shapes are compared as before, looks by their checksum only.
2. **The first step: `tmds blocks lift` writes the look,** by one function in `tmds_models::lifted`. No window, nothing in `open/`. Tests: all forms through `block_looks`; a level block is the game's, corner by corner; and the look drawn from the DS's form is the one in the window, at each time of day.
3. **Built: the window writes it** with each version that it stores (`library/made_looks.rs`), so there is one version for each change and not one more for its look.
   - **One piece for each picture,** after the second of rest: for the first block of a visit the game's shapes (one environment each), then what is driven on, each height in two halves, the storing, and the count for the DS line, one height each. A change in between begins anew: a look is held against its recipe, never against a block's number. At once only where there is no next picture: the window closes, or the game does.
   - **Measured in Chrome** (hidden, 390 x 844, slowed down by the browser itself), with a hill and a row of grass: how long the pictures stand still at most, once the change is a second old, or while the test drive begins right after it.

     | | 4 times slower | 6 times | not slowed down |
     |---|---|---|---|
     | a typical block (`sta/0x6a`) | 28 to 50 ms | 53 to 76 | not at all |
     | the largest look (`des/0x1f`, 193 KB) | 62 to 85 ms | 118 to 168 | not at all |
     | the slowest one (`sta/0x1d`) | 51 to 95 ms | 70 to 152 | not at all |

     Made one height at a time it was 98 to 206 ms at 4 times. Three quarters of that went into packing the pictures: level 4 instead of 8 takes a fifth of the time, for looks and all other `.glb` files, and makes them 2 to 4 % larger. No real phone was tried. After a reload the block and its look were there each time.
   - **For the count no other block is searched** (`lifted::drawn_on_the_ds`): what a copy gets is found by looking through all pictures of the environment, 125 ms for each look. The numbers were the same for all 262.
   - **Room:** the library does not pack, so a block of two heights is some 140 KB instead of 8, and 64 MB hold about 450. **If there is no room for a look the block is stored without,** without a message, and the DS line says it. Nobody loses their work for a look.
   - A block from before gets its look when it is changed next. Only opening it stores nothing, as always.
   - *Share* stays closed: *it was made from something of the game*. The page of such a block does not list the names inside of its look, since they are the game's.

**For part 4** (`open/`, `into-game`), as wishes: take the landscape's pictures as known ones; say corners as well as polygons. (`into-game` refuses paint that the file has no look for: built.)

**To be seen in the emulator, before any of this is called ready:** a hill, near and far, and the moment one takes over from the other; two of them side by side, and one beside the game's own straight; grass and boost in each environment, each picture right and the landscape's still there; the same at sunset and by night; one level up; in the game's editor as well; and a track with ten hills, whether anything is missing in the picture.

**Decided: the look is in the file.** The other way was: made out of the recipe only when a copy is made. The second keeps files small and the game's pictures out of them. But then every program that shows a block has to know the recipe, and one that doesn't shows the flat block. 8 says already that looks are always written out.
## 8. Where it is kept, and whom one can give it to

**Built:** `blocks/recipe.rs`: reading, writing and making it (`Recipe`); `BlockFile::recipe` and `set_recipe`.

**In the file of [own-blocks.md](own-blocks.md) 1, with one more entry, `recipe.json`,** and own pictures in `pictures/`, named by number and never by the person's file name. A version that doesn't know it skips and keeps it (that rule is there), and still has the shapes and the looks, which are always written out.

```json
{ "version": 1, "rule": 1, "base": "sta/0x02", "cells": [1, 1],
  "heights": [[0,0,0,0,0,0,0,0,0], [0,15,50,85,100,85,50,15,0]], "open_ends": [],
  "made": { "ground.hzc": "9c1e...", "raised.hzc": "77e0...", "ground.glb": "41b2..." } }
```

(Two of nine rows of heights are shown. `parts` and `paint` come with their steps, the first with a rule of its own.) Another ground: `"ground": { "rule": 1, "fields": [[null, "grass", ...], ...] }`, a row for each field by x and in it one for each by z, as the heights; `road`, `grass`, `gravel`, `sand`, `boost`, `engine-off`, or `null` for what is there. **Another word is refused as newer,** never taken for `null`. Holes: `"holes": { "rule": 1, "fields": [[0, 1, ...], ...] }`, 1 for a hole.

**What has to stay as it is for ever,** for the author of the file:

1. **`rule`:** which lifting rule. Beside `version`, which is about the form of the recipe.
2. **`heights`:** whole centimetres, -500 to 1100; a row for each point by x, in it one for each point by z, both from the lower side on; 8 for each cell and one more; in the block's own directions, not turned. `cells` is the footprint by x and z. **0 is the middle of the block's first cell:** the others lie towards less x and more z, so 5 x 5 cells go from -144 to 16 m in x and from -16 to 144 m in z, and the first height is the one at the lowest x and z.
3. **One recipe for both forms.** On the ground everything below 0 counts as 0: rule 1 does that, the file has the heights as they were made.
4. **`base`:** a block of the game by name, or `"file"`: then the base is not the game's but out of Blender (6), and **has to be in the file as well**, as what is in `ground.hzc` is already lifted. Names for that, kept free from now on: `base/ground.hzc`, `base/raised.hzc`, `base/ground.glb`, `base/raised.glb`, and `base/ground-far.glb`, `base/raised-far.glb`.
5. **A field in `recipe.json` that somebody doesn't know:** they keep it, and may show and use the block by its shapes, but **never make the shapes anew.** Passed over, it would become another ground: a hole that is missing, for one.
6. **`made`** has the SHA-1 of each entry that came out of the recipe, shapes and looks, by the entry's name.
7. **Sharing only the lifts:** the shapes made from them have to be those in `made`, or the file is refused. **The looks are not compared then:** a later writer may make another `.glb` of the same pieces, and no drive hangs on it.

- **The shapes count, not the recipe.** If a shape or a look in the file is not the one in `made`, somebody has changed it elsewhere, with `tmds blocks make` or in Blender: then what is there is the base, and the recipe is put aside.

- **A form that stays as it was is not in the file** (`Recipe::make`), so it is the game's: a dip has no shape for the ground, and tracks that only have the block there keep their medals. That is as permanent as the rules.

**The recipe has nothing of the game in it: only the name of a block.** That solves what own-blocks.md 1.1 had to leave for later. A changed game block cannot be shared, but its recipe can: whoever opens it has their own game, the program makes the block out of it, and compares the shapes with `made`. Another result is refused.

- Such a file leaves out shapes and looks, so **it needs `needs` 2:** a version from today would take *not there* for *the game's* and would show the plain straight without a word.
- Own pictures are in it, and asked about as models are (whose they are).
- **For the author of own-blocks:** the comparison there finds the game's triangles by equal corners. A lifted block has hardly any left and would pass as one's own. For blocks out of this editor `made_from` is written by the program; a comparison that holds has to leave the height out.

## 9. Commands

Everything the hand does, as in the builder. `own`, because `blocks` is taken by the view. **Built are those without *later*** ([commands.md](commands.md)).

| Command | Kind | Parameters | Notes |
|---|---|---|---|
| `own.new` | R | `of` (`sta/0x02`), `name`?, `open`? | the block's name, `b2` |
| `own.open`, `own.close` | V | `block` | which one is in the editor |
| `own.shape` | E | `kind`, `height_m`?, `length_m`?, `turn`? | a ready shape |
| `own.lift` | E | `points` with `by_m` or `to_m`, `width_m`?; or `heights_cm` | a pulled point; or all heights at once, for programs |
| `own.set` | E | `name`? | |
| `own.delete` | R | `block`? | out of the project; undo brings it back, and what is stored stays |
| `own.get` | Q | `block`?, `names`? | the heights, the ready shape, the points that stay |
| `own.try` | Q | `block`?, `raised`? | the trial cars: speeds, flights, hits. In the app only the window has them, since the game's files are there |
| `own.ground` | E | `ground`, `fields`? | `grass`, `boost` or `as_it_was`; all fields, if none are named |
| `own.paint` | E | `fields`, `picture` | later |
| `own.put`, `own.move`, `own.remove` | E | a part | later |
| `own.use` | E | `block`, `track`? | in place of the game's: later |

- The test drive is `drive.start` with `run_up_steps`: so many steps are driven at once with the accelerator held, and then it waits for whoever takes the wheel.
- **Built: `tmds blocks lift`** (`lift_cmd.rs`): a ready shape by name, or a `recipe.json`, becomes a `.tmdsblock` with the shapes and the recipe in it, and the trial car says its sentences for each height and speed. It says as well what is too high, what goes into its own pillar, and what *Engine off* means. The look is still the game's: the writer for it is on `models`.
- `tmds blocks check` and `make` stay as they are, for files. **`own.try` for a file** (`tmds blocks try FILE`) helps those who make shapes by program or in Blender as well.
- Reasons beside the sentence, as there: `below_the_ground`, `end_is_shut`, `persons_block`.
- A program that builds blocks goes by the builder's rules for a person's tracks (its 4.3): it changes its own only, and none in the app.

## 10. Steps

| | Step | One can | Needs from others |
|---|---|---|---|
| **1** | **A hill, driven. Built** | take a plain block of one cell; ready shapes, height, length, points; undo; the trial car; the test drive; find it again; use it on the track that is open; the line for the DS | `blocks`: writing and reading `.tmdsblock`. `models`: an own look on a track. `track-builder`: hand, camera, one value for undo. The library: a kind `block` |
| **2** | **Ground.** Its rule and that of holes: **built** | grass, gravel, sand, boost, engine off; one level up, with dips and holes | nobody |
| **3** | **Put on and paint** | walls, ramps, boxes; pictures and colours; a picture dropped on a field | `models`: reading pictures |
| **4** | **Beside the game's** | the block in the builder's list, next to the game's own; open ends; larger blocks, checkpoints; share the recipe | `track-builder` and `blocks`: way 2, `needs` 4 in the track's file |
| **5** | **Blender and back** | 6 | `models`: keeping models, notes for own blocks |
| **6** | **Into the game** | a copy of one's own game with the block in it | M25: the writer for `.nsbmd`, the copy, a try in an emulator |

**Why 1 is the smallest one that is worth something:** without the trial car a beginner makes hills that throw the car about, and doesn't know why. Without a real track it is a toy. Grass and walls can wait; both are better on a hill that drives.

**It can only begin when `blocks`, `models` and `track-builder` are together on one branch.** The rule of 2 and the trial car need no window and can be built before that, on `blocks` alone.

## 11. To try first, and what we don't know

**Before step 1:**

1. **Does a lifted block look right?** **Yes** (2.3), and a picture of Desert has found what was wrong with its sides.
2. **The same block in the real game.** **Yes,** in every number (2.3).
3. **Three people who have never built anything:** a hill, driven, without a word from us. Not done; with step 1.

**We don't know:**

- How fast it is in a browser and on a phone. If the trial car is too slow while somebody pulls, it drives when they let go.
- *Put on* parts on a slope: not tried.
- A real console. All of this was an emulator.
- Whether three speeds say enough. A block at the end of a curve is met at an angle.
- Hills over more than one cell: two blocks that fit each other drive well (3), but the window for making two at once is step 4.

## 12. Decided

All ten as proposed, for now. **1, 3 and 5 stay easy to turn round:** nothing that is built or in the file says that there is no ice, what one begins with, or that an end is shut. The rule lifts whatever base it gets; ends are only the window's.

| | Question | Decided |
|---|---|---|
| 1 | **No ice, as the game has none?** | Yes: grass is the most slippery, and can be painted white. Ice of our own would be a drive that no real game agrees with |
| 2 | **Dips and holes only one level up?** | Yes, and grey on the ground with the reason. Below the ground the game has its floor |
| 3 | **What does one begin with:** a block of the game, or a plain plate of our own? | A block of the game: it looks right beside the others at once, and the recipe can be shared all the same (8). The plate later, if somebody misses it |
| 4 | **How free is it?** Points every 4 m in half metres, and no single corners | So. Finer drives no better, costs polygons, and is Blender's work |
| 5 | **Ends shut at first?** | Yes, opened by a click, and then with a red sentence instead of a lock |
| 6 | **The trial car already in the first step?** | Yes. It is the one thing nobody else has, it costs little, and the test drive begins with it |
| 7 | **When a block changes, do tracks follow?** | No: they keep the version they had, and ask. Otherwise times disappear that somebody else has driven |
| 8 | **Share recipes of changed game blocks?** | Yes, in step 4. There is nothing of the game in them |
| 9 | **Limits of the DS: told, or a switch that enforces them?** | Told. The builder has no such switch either |
| 10 | **A pencil for pictures?** | No: pictures and colours for each field, and a picture from elsewhere |
