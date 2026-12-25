# Building tracks and blocks: future milestones

**Much of this is built by now; [the guide](../guide.md) says what.** These milestones come after [TMDS Studio](requirements.md) (M10 to M20). Each one gets a design
and a review of its own before any code.

The goal: build your own tracks and your own blocks, bring in 3D models, and turn tracks from other TrackMania games into tracks
for TrackMania DS.

## Two kinds of result

Everything here has to say which of the two it is for. They have very different limits.

| | **Studio** | **DS** |
|---|---|---|
| Where it runs | This app, on a computer or in a browser | The real game, on a console or in an emulator |
| What a picture may hold | What the computer can draw | 2048 polygons and 6144 vertices for **each picture**; the game itself aims for 2000 |
| Size of a track | Larger grids and more pieces are allowed, always marked **Studio only** | 20 × 20 × 20 cells; 126 pieces in the game's editor, 127 in a save and in a race |
| Cost of a track | None | Until everything is unlocked, the game's editor also has two budgets: 260 in all, and 310, 300 or 290 for Stadium, Desert and Rally. A race doesn't check them |
| Blocks | Any | The game's own blocks, or a changed copy of the game (M25) |

The polygon limit is for what is **seen at one moment**, not for the whole track. A large track can work if little of it is seen at once
and blocks that are far away are drawn with a simpler model. So the tools have to measure along the whole track what the camera sees,
and show where it is too much. The game does something like this while it runs: above 2000 polygons it leaves out far pieces and shows
simpler models sooner. That is a reaction to the picture before, not a promise.

## Milestones

| | Milestone | First version | Later |
|---|---|---|---|
| **M21** | **Track builder** | Place, turn and remove the game's blocks; undo; start, checkpoints and finish; the game's own rules for a track that can be raced; test drive at once | Share as a file; write into a copy of a save; copy and mirror parts; decoration |
| **M22** | **3D models out and in** | Export blocks, cars and tracks as glTF, with textures. Import a glTF model as scenery | Other formats; models from other DS games (NSBMD) |
| **M23** | **Block editor** | Change a copy of a block, or make a new one: its look, what the car touches, surfaces, connections, start, checkpoint and finish | Block sets to share; decoration; moving parts |
| **M24** | **Track converter** | Read a track from TrackMania Nations Forever and rebuild it from the DS game's own blocks for the **studio**, with a report of what did not fit | Many tracks at once; tracks small enough for a DS; older TrackMania games, whose Desert and Rally the DS game has, too; new blocks where none fits; TrackMania 2020 |
| **M25** | **On a real DS** | Tracks of your own in a save; then **replace** the look of a block in a copy of your own game | **Add** new blocks |

Order: M21 first, since every other part needs a place to put things and drive on them. M22 and M23 belong together. M24 can begin with the
game's own blocks as soon as M21 is there, and gets better with M23.

### M21 Track builder
- T1.1 Each track can be driven at any moment, from any place, with the same physics as everywhere else.
- T1.2 The rules are the game's own ([custom-tracks.md](../formats/custom-tracks.md) 5): what is missing is said in plain words.
- T1.3 Built-in tracks can be opened as a copy.
- T1.4 A switch **Must work on a DS** keeps to the limits above and shows how much is used, the editor's two budgets included.
- T1.6 The game itself goes wrong where a sixth piece is near the car ([collision.md](../formats/collision.md) 3.4). The builder warns of such places.
- T1.5 Tracks are in the library, with undo and the recycle bin, like ghosts.

### M22 3D models out and in
- T2.1 Export and import again gives the same shape, textures and names, or says what was lost.
- T2.2 A model has two sides: what is **seen** and what is **driven on**. The second is far simpler, and can be made from the first and then
  corrected by hand.
- T2.3 **Level of detail:** simpler versions for the distance are made by the program, with a preview at the real distance. Their number of
  polygons and size of textures can be chosen, and corrected by hand.
- T2.4 For a DS: triangles joined to quads and strips, textures turned into the DS's formats and small sizes, with a preview that looks as it
  would on the console.

### M23 Block editor
- T3.1 A block says how it connects, so that the builder knows what fits.
- T3.2 A test track for each block: drive over it, into it and off it.
- T3.3 The physics are the game's rules on ground that the game never had. The app says so.
- T3.4 The game's blocks are never changed, only copies.

### M24 Track converter
- T4.1 A table says which block becomes which, with its turn and height, and which ones are joined into one (a base and its borders). People can
  correct it and share it.
- T4.2 A report for each track: what fits, what was replaced, what is missing, and whether it can be driven from start to finish.
- T4.3 Many at once: a folder in, a folder out, a list of results that can be sorted. A track that is not good enough is marked, never
  passed off as finished.
- T4.4 An AI driver (M20) could try each track, to find out whether it can be finished and to suggest medal times.
- T4.5 Name and author of a track stay with it.
- T4.6 Cars differ: a jump made for another game's speed may be impossible here. The report says so; changing the track is a choice.

### M25 On a real DS
- T5.1 **The person's game file is never changed.** The result is a patch, or a new copy beside it.
- T5.2 Polygons, vertices, memory for textures and working memory are measured along the whole track before anything is written.
- T5.3 Everything is tried in an emulator first, automatically.

## What we never publish
Blocks, textures and tracks of other games belong to others. The tools read them from files **you** have, on your computer. This project
does not contain or host models, textures or converted tracks. Whoever wants to share a converted track should ask its author.

## What we know so far
Looked up in December 2026. What is marked with (?) is a guess.

- **Blocks have the same size:** 32 × 8 × 32 units for a cell in both games ([track-pieces.md](../formats/track-pieces.md)), and many have nearly the same names. So
  the converter is mostly a table of names, places and joined blocks. Shapes have not been compared yet. Turbo, start and finish line
  are called otherwise here (`SpeedBoost`, `StartDonut`, `FinishDonut`), but they are there: each of the DS's 124 Stadium blocks has a partner by name ([tmnf-import.md](tmnf-import.md) 2).
- **Size is the real hurdle.** The first campaign track of Nations Forever has 397 blocks on a grid of 32 × 32 × 32. That is why the first version aims at
  the studio. How many tracks fit a DS is open; probably few without changes (?).
- **The older tracks can be read:** their format is described by the community. We write a small reader of our own, since the one complete reader in Rust
  has a licence (GPL) that this project does not take over.
- **Blocks and roles are partly fixed in the game's code:** 58 shapes, and what start, checkpoint and finish do. So replacing a block comes first; adding one
  needs changes to the program itself.
- **There are tools to learn from** for DS models ([apicula](https://github.com/scurest/apicula) reads them), but no finished one in Rust that writes them with strips and small textures.

## Decided as a default
- No code under the GPL.
- The program downloads nothing from exchange sites. People download what they want in their browser and open the files here, one or a whole folder.

## Where people find tracks and models
| Site | What for |
|---|---|
| [TMNF-X](https://tmnf.exchange/) | Tracks for Nations Forever: the first aim of M24 |
| [TMO-X](https://original.tm-exchange.com/) | Tracks for the first TrackMania, for its Desert and Rally |
| [ManiaPark](https://maniapark.com/) | Cars and other things made by players, for M22 |
| [Item Exchange](https://item.exchange/) | Items and blocks made for newer games, for M22 and M23. They are often far too detailed for a DS |

The `robots.txt` of all four (read on 2026-12-23) closes their download pages to every program, and the whole site to AI programs. So neither
this project nor an AI assistant that works on it fetches files there. For converting many tracks we ask the people who run a site first. What
is on these sites belongs to those who made it.

## To find out first
1. **First experiment (M24, the tools are there: [tmnf-import.md](tmnf-import.md)):** one campaign track from a person's own Nations Forever, for the studio only: how many blocks find a partner, how many pieces
   are left after joining, how large it is. Then the same count for the whole campaign.
2. Whether the exact physics hold on tracks and blocks that the game never had. So far they are proven on the 90 races.
3. **First experiment (M25):** replace the model of one Stadium block in a copy of the game and look at it in an emulator.
4. How much memory for textures and models is left in a race.
