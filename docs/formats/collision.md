# Collision: the world the car drives on

Status: spec for M10, written 2026-12-22 from the decompilation, reviewed and corrected the same day. Part of
[physics.md](physics.md), which says when each piece of this runs.

Citations are `function` + `src/...:line` in the TrackMania DS (USA) decompilation (not public). Function names are the anchor;
line numbers are as of 2026-12-22. Everything is read from the code unless marked: **(ROM)** observed on the supported ROM,
**(measured)** worked out by a throwaway program from the ROM's tracks and medal ghosts (§8), **(inferred)** concluded from such
facts.

Units, `mul`, `div`, `dot`, `point` and the other operations: [physics.md](physics.md) §2. Lengths are in u (1 u = 1 m), fx32 raw.
Builds on, and does not repeat: [hzc.md](hzc.md) (mesh files), [tracks.md](tracks.md) §3 (placement, grid, `_dup` names),
[track-pieces.md](track-pieces.md) (shapes, model matrices).

## 0. What to know first

- **The world is small and has a history.** Only the ground plane and at most five pieces "near" the car collide, and which ones,
  and in which order, depends on the way driven so far.
- **The first shape hit wins, not the nearest.** Shapes are tested from the last added to the first, and the car looks only at the
  first hit of each ray.
- **Same-kind pieces can share one mesh.** The mesh is where the piece enabled last put it. Another enabled piece that uses it
  loses its surface.
- So three things belong to a saved state: the near slots, the order of the shapes, and who holds each mesh (§7).
- Every track mesh of the ROM has a grid **(ROM)**. The grid decides which triangles are tested, and in which order.

## 1. Shapes

| Shape | Made by | Surface | Notes |
|---|---|---|---|
| Ground plane | `trackSceneLoad`, `src/overlay2/ov002_track_scene.cpp:269-277` | 1 grass (Stadium, Rally), 3 sand (Desert) | y = 0, facing up, endless. Added first, never removed during a race |
| Piece or pillar mesh | `trackPieceSetCollision`, `src/overlay2/ov002_track_piece.cpp:505-528` | per triangle | One shape per enabled piece, one more per pillar |

All masks are "everything" and the car asks for bit 0, excluding nothing (`setQueryMasks(1, 0)`, `src/car/car_physics.cpp:1116`),
so masks never decide anything. Spheres and boxes exist in the code (`src/collision/collision_world.cpp:82-88`), but nothing in a
race makes one. **Cars and ghosts are not shapes.**

### 1.1 The shape list

`CollisionWorld::shapes` is a plain list.

- **Add** appends (`addShape`, `collision_world.cpp:281-283`).
- **Remove** finds the shape, puts the **last** shape into its place and shortens the list by one (`removeShape`, `:285-301`). The
  order of the others changes with it.
- **Queries walk it backwards**, last to first (`castSegment`, `:136`; `castQueuedSegments`, `:224`). The plane is at index 0 and
  is never removed, so it always comes last.

### 1.2 Enabling and disabling a piece

`trackPieceSetCollision(piece, on)` does nothing when the piece already has that state. Otherwise:

- **On:** move the piece's mesh to the piece (§2), append its shape; then the same for its pillars 0..3 in order.
- **Off:** remove the piece's shape; then its pillars' shapes, in order, each by the swap rule.

## 2. Meshes in the world

### 2.1 One mesh per name

A mesh belongs to a **name**, `<model path><dup index>_dup`, normalised (`trackPieceSetDupCollision`,
`ov002_track_piece.cpp:590-608`; [tracks.md](tracks.md) §3.5). Pillars use their own model's name with **the parent's** dup index.
All pieces with the same name use the same mesh object (`TrimeshPrimitive`'s constructor,
`src/collision/trimesh_primitive.cpp:110-118`).

Enabling moves that object in place (`transformFromOriginal`, `src/collision/collision_mesh.cpp:372-386`): vertices, normals and
the matrix used by queries are replaced. Nothing else ever moves it, and disabling does not move it back. So:

> At any time a mesh is where the **last enabled** piece or pillar with its name put it. Every enabled shape with that name then
> has that place, also those enabled earlier.

The dup index is meant to prevent this, but it only separates same-id pieces within one cell on the **same grid layer**
(`raceTrackFindNeighboursOfKind`, `src/overlay2/ov002_race_track.cpp:1393-1432`). It misses pieces above each other, pieces two
cells apart, the piece at index 0, and pillars of different pieces.

**(measured)** In 112 of the 123 tables two pieces that share a mesh lie within two cells of each other, in 25 tables two pillars
do. Along the medal ghosts it happens in 22 drives on 8 tracks, for 2144 of 815 020 updates. A simulation without this rule is
wrong there.

### 2.2 Moving a mesh

With M the model matrix and N its inverse ([track-pieces.md](track-pieces.md) §2.5; N = `inverse(M)`, kept as `inverseMatrix`,
`ov002_track_piece.cpp:702-703`):

1. each vertex = `point(file vertex, M)`, always from the file's vertices, so errors do not add up (`transform`,
   `collision_mesh.cpp:361-370`);
2. each triangle's normal = `norm(cross(v1 − v0, v2 − v0))` from the **moved** vertices, each component stored in 16 bits; a zero
   cross product gives (0, 0, 1.0) (`recomputeNormals`, `:388-413`);
3. queries go through N. The grid stays as in the file.

The result depends only on (mesh, M). It can be computed once per track for every piece and pillar (§9).

### 2.3 Grid scale

Per axis (`initCollisionGrid`, `src/collision/collision_grid.cpp:12-31`): `cells per unit` = the divider's 64-bit quotient of
`(dims << 12) << 32` by `size`, not rounded. **(ROM)** Two of the 457 meshes the tracks use are flat: size 0 on y with two rows.
The game then divides by zero and gets −1 ([physics.md](physics.md) §2.4), so with §4.2's formula every point falls into row 0.

## 3. Which pieces are enabled

`raceTrackUpdate(pos, vel)` runs **after** the car's step ([physics.md](physics.md) §3, W6), so a change counts from the next step
on (`ov002_race_track.cpp:745-818`). `pos` is the followed car's shown position, `vel` its displacement × 59.83
(`Player::update`).

### 3.1 The cell ahead

1. h = `norm(vel)`; a car that has not moved gives (0, 0, 1.0), whichever way it faces.
2. q = pos + h ∘ 0x6000, which is **6 u** ahead. (A comment in the decompilation says 1.5; the code says 6.)
3. Cell A = (`round(div(q.x, 32.0))`, `round(div(q.y, 8.0))`, `round(div(q.z, 32.0))`), with the game's `round` (`roundFx32`,
   `:331-345`; `tmds_core::tracks::fx::round`).
4. If A.x and A.z are in 0..19, look at the grid in rows A.y, then A.y + 1, then A.y − 1, each only if in 0..19. The first cell
   that is not empty gives piece P.
   - Found in row A.y and P is `current`: **stop, nothing changes.**
   - Found: `current` = P after §3.2.
5. Nothing found: `current` = none. **The near pieces stay enabled.**

### 3.2 Making a piece current

`raceTrackSetCurrentPiece(P, A)` (`:710-739`), with five slots, some empty:

1. P is already in a slot: done.
2. For slots 0..4 in order: a piece that is not near A (§3.3) is disabled and its slot emptied.
3. Note the first empty slot.
4. Enable P (§1.2). It may be enabled already (§3.4).
5. Put P into that slot.

A restart and a respawn call it with A = the piece's own cell.

### 3.3 Near

`raceTrackIsPieceNear` (`:651-687`), in **unsigned 8-bit** arithmetic: per axis, a = A's coordinate as u8; if a ≠ 0, a −= 1; b = a
+ 2 (mod 256), at most 19. The piece is near when any grid cell in a..b on all three axes holds its index. Pillar cells count, as
they are in the grid.

- At coordinate 0 the window is 0..2, not −1..1.
- **A.y = −1** (the car points down near the ground; the piece is then found in row 0) becomes 255, then a = 254 and b = 0: an
  empty window. **Every other near piece is dropped.**
- Dup index, id and distance play no part.

### 3.4 Six pieces: the write outside the object

If all five slots stay near and P is a sixth, there is no empty slot. The slot number is then 255, and step 5 writes P's address
to `nearPieces[255]` (`:726-737`), 0x279C bytes into an object of 0x24C4 bytes.

**What follows for the collisions** is exact and simple: P is enabled and sits in no slot, so nothing disables it.

- No code reads slot 255; all loops go over 0..4.
- P becomes `current`. When P is chosen again it is not in a slot, so §3.2 runs again: enabling does nothing, and if a slot is
  free by then, P gets it and is an ordinary near piece from then on.
- Restart, respawn and pause clear slots 0..4 only (`clearNearPieces`, `src/race/update_race.cpp:73-80`), so P **keeps colliding
  after a restart**.

**What follows for the memory** is not known. The address lies 0x2D8 bytes behind the object, in whatever heap block was allocated
there (`operator new` is dlmalloc, `src/core/game_allocator.cpp`). The race's setup allocates pieces, models, strings and scripts
right after the race object (`InGameMode::enter`, `src/core/in_game_mode.cpp:287-309`), so it can be harmless or fatal, and it can
depend on the menu path taken. The code alone cannot say.

**Can it happen on a built-in track? (measured)**

- It is impossible on 26 of the 123 tables: no window ever holds six different pieces.
- On 97 it is possible by geometry; up to 14 pieces fit into one window. That is a necessary condition, not proof that a car gets
  there.
- No medal ghost does it. In 815 020 updates and 15 936 changes of piece at most **four** slots are in use.

**How often does it happen? (measured**, 2026-12-23, `sim_census.rs`, 3000 drives of at most 90 seconds on each of the 98 races, with both
balloon meshes where there are two)

| Driver | Drives | Hours driven | Ended by a sixth piece |
|---|---|---|---|
| along the gold medal's line, with mistakes | 294 000 | 5280 | **9**: `ral/medium/3` 8, `des/medium/3` 1 |
| random buttons, with respawns | 294 000 | 7343 | **452**: `des/hard/0` 389, `ral/medium/3` 46, `ral/medium/1` 8, `sta/easy/4`, `des/easy/1` and `ral/hard/1` 3 each |

So a person who drives the track meets it about once in 600 hours. Only who leaves the road on `des/hard/0` meets it often: 13 % of the random
drives there. On 90 of the 98 it never happened.

**Rule for the simulation:** stop with a clear result, `sixth near piece`, before the write. The exact continuation above may be
offered as an option once an emulator has shown what the word is (§10).

**Driving live** (`Drive::live`) refuses only the one update: the car stands where it was, and the update is not part of the drive. Other buttons can
be tried from there. X and Y work as in the game, which empties the slots before it needs a new one. A list of buttons that is driven again
ends there.

**For the driving view:** pause, and say *"The game itself could crash here: too many track blocks at one place. Go back a few seconds, or
press X or Y."* The first choice is to go back two seconds. Never end the drive, never drive on as if nothing had happened.

## 4. The car's rays

The car queues up to ten segments per step and casts them all at once (`updateContacts`, `car_physics.cpp:1101-1161`; the segments
are [physics.md](physics.md) §7.7). A segment has a start s, a direction d (nearly unit length) and a length L.

### 4.1 The common box

`queueSegment` (`collision_world.cpp:157-215`) keeps one box around the starts and ends of **all** queued segments, end = s + d ∘
L. Every mesh is asked once, with that box. So whether a triangle is tested for one wheel can depend on where another segment
goes. **Do not give each ray its own box:** a triangle outside a ray's own cells but inside the common ones is tested, and can be
hit, since hits behind the start count (§4.3).

### 4.2 Candidate triangles

`collisionMeshQueryBox` (`collision_mesh.cpp:751-889`), per mesh:

1. Take the box's low and high corner through N with `point`; swap per axis so that low ≤ high. Only these two corners are used,
   which is right for quarter turns up to the sine table's small error. Reproduce it as it is.
2. Per axis: `g = (cells per unit · (p − grid min) + 2^31) >> 32`, `cell = g >> 12`, clamped to 0..dims − 1. **A mesh far away
   still offers the triangles of its border cells.**
3. For y, inside it x, inside it z, ascending: walk the cell's chain ([hzc.md](hzc.md) §4) and append each triangle that is not in
   the list yet.

The list's order decides ties. A mesh without a grid offers every triangle in file order.

### 4.3 Ray against triangle

`intersectSegmentTriangle` (`trimesh_primitive.cpp:276-324`). With a, b, c the moved vertices, e1 = b − a, e2 = c − a, r = s − a;
`x · y` is the plain 64-bit sum of products, `cross` the rounded one:

1. n = cross(e1, e2); D = −(d · n). **No hit unless D > 16.** So only faces turned against the ray count, and a slope almost along
   it never does.
2. u = −(d · cross(r, e2)); no hit if u < 0.
3. v = −(d · cross(e1, r)); no hit if v < 0 or u + v > D.
4. w = r · n; m = (L · D) >> 12; no hit if w < −m or w > m.
5. distance = (w · ⌊2^56 / D⌋) >> 44.

**The distance is signed.** A face up to L *behind* the start is a hit with a negative distance. For a wheel that is a surface up
to 2.7 u above the ray's start. (measured) 151 of 2.9 million wheel hits along the medal ghosts are of this kind.

`tmds_core::tracks::start` has this test already, for the start's drop.

### 4.4 Best hit in a mesh

`TrimeshPrimitive::intersectQueuedSegments` (`:326-405`): for each candidate in order, for each segment in order, test. Per
segment the **smallest signed distance** wins; an equal one does not replace it, so the first candidate wins a tie.

Then, for every segment with a hit, one entry is appended to that segment's hit list:

- distance;
- normal = the triangle's stored normal, not turned towards the ray;
- point = s + d ∘ distance;
- surface = the triangle's surface number, or **−1 when the mesh has no materials** ([hzc.md](hzc.md) §5). **(ROM)** 81 of the 457
  meshes.

At most 12 segments fit (`queuedHits[12]`, `src/collision/collision_world.h:68`); the car never queues more than ten.

### 4.5 Ray against the ground plane

`PlaneShape::intersectSegment` (`src/collision/collision_shape.cpp:129-167`), for y = 0:

1. e = s + d ∘ L. The sign of s.y and of e.y is −, 0 or +. **A hit when the signs differ.** So a ray that ends or starts exactly
   at 0 hits, and one from below hits too.
2. t = `div(−s.y, e.y − s.y)`; v = (e − s) ∘ t.
3. distance = `mag(v)`, never negative; point = s + v; normal (0, 1.0, 0); surface 1 or 3.

(The dot products with the normal are cut, not rounded, which changes nothing for this normal.)

### 4.6 The hit the car uses

Each segment's list has at most one entry per shape, in the backward order of the shape list. **The car reads entry 0 only**
(`car_physics.cpp:910`, `:1180`, `:1195`, `:1289`, `:1380`). Therefore:

- a mesh always wins over the ground plane, also when the plane is nearer;
- between two meshes the one later in the list wins, whatever the distances.

(measured) Along the medal ghosts, 10 503 wheel rays hit more than one mesh, 3546 of them at different distances, and in 2168 the
first is not the nearest.

## 5. A single ray (`castSegment`)

Used for the drop onto the start or a checkpoint, not by the car. [tracks.md](tracks.md) §5.3 has it: the same shape order, but
candidates come from the cells **along** the ray (`queryTrianglesAlongSegment`), not from a box. `tmds_core::tracks::drop_start`
implements it for the start; a respawn needs it with whatever shapes are in the world then.

## 6. Numbers

- All cross products and the grid conversion use 64 bits. (by reading) For any point within the world's bounds nothing here wraps,
  except the 8-bit cells of §3.3, which do so in ordinary driving.
- Wrap anyway, as the console does: `i32` sums and differences, `i64` products.
- Division by zero happens for flat grids (§2.3) and nowhere else with ROM data.

## 7. What must be saved

| State | Why |
|---|---|
| Near slots 0..4, **with their positions** | Slots are cleared in order, which decides the swaps |
| `current` piece | §3.1 step 4 skips the work when it is unchanged. It survives a restart |
| Shape list in order (piece, pillar) | First hit wins |
| For each mesh name: which piece or pillar moved it last | §2.1 |
| Pieces enabled without a slot | §3.4, if that option is ever used |

Vertices, normals and candidate lists follow from these. The hit lists are emptied and refilled within a step.

**After a restart** (`updateRace`, `update_race.cpp:141-148`): slots 0..4 are disabled in order, then the start piece (or, on a
respawn, the checkpoint piece) is enabled in slot 0. `current` keeps its **old** value. If the first cell ahead holds exactly that
old piece, it is not enabled, although it should be. The same holds after a **respawn**, where the car stands at a checkpoint and `current` is whatever it last drove over.
**(measured)** Of the 671 places where a car is put back (123 tables, 8 of them with both balloon meshes), it first sees another
piece than its own at 23. At four of these an old `current` then really leaves a piece out: the start of `des/hard/0` (piece 0) and
its checkpoint piece 25, and the checkpoint pieces 0 and 17 of `puz/hard/1`. The game does the same ([oracle.md](../oracle.md), "M10").

**Before the first race** (`raceTrackResetToStart`, `ov002_race_track.cpp:548-585`): the slots and `current` are emptied
**without** disabling anything. The ghost menu runs race updates behind it ([physics.md](physics.md) §9.4), so a second piece
enabled in the menu stays enabled without a slot. (measured) A waiting car enables only the start piece on every built-in track;
on `des/hard/0` it can enable one more in the first update, if the settling car moves down. On your own tracks that can change how the
car settles, and Y does not always end it. The simulation uses the defined start
of [physics.md](physics.md) §9.4 instead.

## 8. How the measured numbers were made

A throwaway program (not in this repository) built on `tmds-core`: for each of the 270 medal ghosts, §3 run over the recorded
positions, and the four wheel rays of §4 cast from the recorded matrices. Recorded positions are up to 15 raw off, chassis rays
were left out, and the box therefore was the wheels' own. The numbers show how common a case is. They are not a reference. Close
to standstill they are unreliable: the direction of a movement of a few raw units is mostly the recording's own rounding, and it
decides which cell lies ahead.

The counts of tables were made without any drive. *Two pieces that share a mesh* (112, 25): pairs with the same mesh name whose
cells, footprint or pillar, lie within two cells of each other on every axis. *A sixth piece* (26, 97): for each cell
A from which the game finds a piece, how many different pieces the window of §3.3 around it holds, the found one included; possible
when some window holds more than five. In the comparison with the game both stop at all 4440 such places.

| | Stadium | Desert | Rally |
|---|---|---|---|
| Updates | 287 063 | 224 836 | 303 121 |
| Changes of piece | 5955 | 4975 | 5006 |
| Updates with no piece ahead | 19 272 | 9826 | 8880 |
| Most shapes at once, plane included | 5 | 5 | 10 |
| Candidate triangles per update, mean / most in one mesh | 11.1 / 64 | 12.8 / 68 | 12.3 / 40 |

## 9. Speed

- **Once per track:** §2.2 for every (mesh, matrix) pair, with e1, e2 and n per triangle. In the game this is the cost of enabling
  a piece; here enabling becomes a change of index.
- **Per step:** the box and its cells per shape, then candidates × segments triangle tests. With 12 candidates and 8 to 10
  segments that is about 100 tests, and most end at the first or second condition. This is a low estimate: it rests on the wheels'
  own box, and the corners' rays make the box and the list longer. D and n do not depend on the segment's start.
- ⌊2^56 / D⌋ is a real 64-bit division. Do it only after all conditions hold; the game starts it early only because its divider
  runs alongside.
- Finding double candidates: a small "seen in this query" stamp per triangle gives the same order as the game's search.
- The moved meshes never change after loading, so all cars can share them. The state of §7 is each car's own.

## 10. Open questions

1. **The word at `nearPieces[255]`.** *Default: stop the run and say so.* To settle it: in an emulator, read the race object's
   address (`raceTrack`, 0x0212E598) once a race has loaded, look at the heap block that holds address + 0x279C, repeat with other
   tracks and menu paths, and see who reads it.
2. **Can six near pieces be reached by driving on a built-in track?** Yes, on at least 7 of the 90 races; rarely (§3.4).
3. **Division by zero for the two flat grids** rests on documentation, not on a test on hardware ([oracle.md](../oracle.md), M4).
   *Default: quotient −1. An emulator trace over such a piece checks the emulator's model only.*
4. **A piece whose nine dup variants are all taken** gets no mesh name; enabling it reads through a null pointer. No ROM table has
   one. *Default: refuse the track.*
5. **Pieces 57 and 45 in the editor's grid** differ from a race ([oracle.md](../oracle.md), "The editor's route"). *Default:
   simulate as raced; say so for test drives.*
