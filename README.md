# TrackMania DS Toolkit

**Look inside TrackMania DS.** Open your copy of the game, watch its medal ghosts race, fly around its tracks, look at
its cars and blocks, and see how it all works, in your web browser or on your desktop.

![The gold medal ghost driving on a Stadium track, seen from behind the car, with a play bar below and its lead over the silver ghost on the right](docs/images/ghosts.png)

**[Open the toolkit in your browser →](https://hmatt1.github.io/tmds-toolkit/)**

Nothing to install. Your game file never leaves your computer.

---

## What is this?

[TrackMania DS](https://en.wikipedia.org/wiki/TrackMania_DS) is a 2008 racing game for the Nintendo DS. You race
small cars on tracks built from blocks, and you can build your own tracks in an editor.

Everything in the game is stored in one file, the **ROM** (see [Words you might meet](#words-you-might-meet)). This
toolkit reads that file and shows what is inside, the same way the game itself reads it:

- the **tracks**: every built-in track in 3D, with its checkpoints, laps and medal times;
- the **ghosts**: the recorded bronze, silver and gold runs, driving on their tracks;
- the **cars**: all three, with every skin, their prices and how fast they really are;
- the **3D models**: track blocks, skies, scenery and everything else;
- the **track blocks**, with the invisible parts you never see while playing: the shapes you crash into and the
  lines that count as checkpoints;
- the **game's scripts**: settings, prices, unlocks and the layout of every track;
- the game's **pictures**, **sound effects** and **texts**, in all six languages;
- **your own tracks**, the ones you built in the game's editor, from your save file.

It is a read-only viewer: it never changes your game file or your save.

## How to use it

1. Open **[the toolkit](https://hmatt1.github.io/tmds-toolkit/)** in a recent Chrome, Edge, Firefox or Safari. It
   needs **WebGPU**, which the page checks for. If your browser doesn't have it, the page tells you.
2. Click **Add your game…** (or drag your ROM onto the page). You need your own copy of **TrackMania DS (USA)**. The
   toolkit doesn't include the game. It remembers yours in your browser, on your device only, so next time it opens by itself.
   Untick the box if you don't want it to keep your files.
3. Explore:
   - **Tracks** opens first. Pick a track on the left, then turn it, fly around it, or see it from the start line. You
     can switch between sunrise, day and sunset. On a race, press **Play** to watch its medal ghosts drive.
   - **Your tracks**, inside Tracks, shows the tracks you built. Add your **save file** with **+ Add file**. Emulators
     keep it beside the ROM or in a folder called Battery or Saves. It has the ROM's name and ends in `.sav` or `.dsv`.
     A copy of the save is kept on your device, too, unless you click **Don't keep it**. Saves hold player names, and
     anyone who uses the same browser can see them, so untick the box on a shared computer.
   - **Cars** shows the three cars with all their skins, and compares them.
   - **Library** shows what is open and what is kept. **Forget** removes the toolkit's copy; your own file stays as it is.
     **Export my library…** saves all of it as one file, to put away or to take to another computer: add it there like any other file.
     Ghost files of the game can be kept here, too, but not watched yet.
   - **Game files** lists everything inside the game. Click a file to see it: models appear in 3D, and scripts appear
     as readable tables.
   - **Blocks** lists every track block of the three environments (Stadium, Desert, Rally), with a search. **Folders**
     sorts them the way the track editor does.
   - **Pictures**, **Sounds** and **Texts** hold everything else you see, hear and read in the game.

In the 3D view, **drag** to turn the model, **right-drag** to move it, use the **mouse wheel** to zoom, and
**double-click** to reset.

## What you can see today

| View | What it shows |
|---|---|
| **Tracks** | All 123 built-in tracks: 90 races, 15 platform tracks, 15 puzzles and the 3 starter tracks of the editor, with start, checkpoints, finish, laps and medal goals |
| **Your tracks** | The tracks you built yourself, from your save file: in 3D, with their goals and what an unfinished one still needs. The save is only read, never changed |
| **Ghosts** | The bronze, silver and gold runs of all 90 races, alone or together, in the Tracks view: play, pause, slow motion, a camera behind or above the car, speed, checkpoint times and the gap between medals |
| **Cars** | The Stadium, Desert and Rally cars with all 16 skins each: as you drive them, as others see them, in the shop and on the skin screen, with prices, top speed, acceleration, braking and grip |
| **Game files** | Every file inside the game, with its size, its type and a hex view (the raw bytes) |
| **Model viewer** | Any 3D model, drawn the way the DS draws it: the cars, track blocks, skies and scenery |
| **Script viewer** | The game's scripts as readable tables (car settings, shop prices, track layouts) |
| **Blocks** | All 402 track blocks, with their grid footprint, collision shape, checkpoint lines, shop price and name in each language |
| **Pictures** | The game's menus with both screens together, its icons, editor art and fonts, and pictures you never see in the game. Write your own words in the game's fonts, and save any picture |
| **Sounds** | All 47 sound effects, such as engines, horns and crashes, and when the game plays them. Save any of them (the music isn't here yet) |
| **Texts** | Everything the game says, in six languages side by side, with a search |

<table>
<tr>
<td width="50%"><img src="docs/images/tracks.png" alt="The Stadium B1 track seen from above at sunset, with numbered checkpoints, and its medal times on the right"></td>
<td width="50%"><img src="docs/images/tracks-desert.png" alt="A Desert track from above, with a loop, a jump and five numbered checkpoints"></td>
</tr>
<tr>
<td align="center">A whole <b>Stadium</b> track from above, at sunset.</td>
<td align="center">A <b>Desert</b> track. The yellow frames are its checkpoints.</td>
</tr>
<tr>
<td><img src="docs/images/cars.png" alt="The Desert car in one of its skins, with small pictures of all skins on the left and a comparison of the three cars on the right"></td>
<td><img src="docs/images/block-finish.png" alt="The Stadium finish block, with its footprint box and the pink finish line"></td>
</tr>
<tr>
<td align="center">The Desert <b>car</b>, with its skins on the left and how it compares on the right.</td>
<td align="center">The Stadium <b>finish</b> block. The blue box is the space it takes up on the editor's grid, and the pink frame is the invisible finish line.</td>
</tr>
<tr>
<td><img src="docs/images/pictures.png" alt="The main menu's two screens, one above the other, with small pictures of other menus on the left"></td>
<td><img src="docs/images/sounds.png" alt="A list of sound effects with play buttons on the left, and the wave of a car horn in the middle"></td>
</tr>
<tr>
<td align="center">The <b>pictures</b> behind the main menu, on both DS screens.</td>
<td align="center">One of the car <b>horns</b>. Press Play to hear it.</td>
</tr>
<tr>
<td><img src="docs/images/your-tracks.png" alt="A list of tracks from a save file on the left, one of them in 3D in the Desert, and its medal goals on the right"></td>
<td><img src="docs/images/library.png" alt="The Library page, with the game, three saves and a single model, each with buttons such as Rename and Forget, and how much is kept on this device"></td>
</tr>
<tr>
<td align="center"><b>Your tracks</b>, from a save file. This one is made up for the picture.</td>
<td align="center">The <b>Library</b>: what the toolkit keeps for you, and how to be rid of it. These saves are made up, too.</td>
</tr>
</table>

**Not here yet:** the game's four pieces of music, which are stored as notes instead of recordings. See the
[roadmap](ROADMAP.md) for what was planned and what may come later.

## Words you might meet

| Word | What it means |
|---|---|
| **ROM** | The game file: a copy of everything on the game cartridge, usually a `.nds` file. You make it from a cartridge you own. |
| **Save file** | The file in which the game keeps your progress and the tracks you built. An emulator writes it next to the ROM or in a folder of its own, usually as `.sav` or `.dsv`. The toolkit only reads it. |
| **Block** (or *piece*) | One building part of a track, such as a straight road, a curve, a loop or the start line. Tracks are made by placing blocks on a 20 × 20 × 20 grid. |
| **Environment** | One of the game's three worlds: **Stadium**, **Desert** and **Rally**. Each has its own blocks, car and sky. |
| **Collision shape** | An invisible, simpler copy of a block that the game uses to work out where the car touches the road. It isn't drawn while you play. |
| **Checkpoint** | An invisible line on the track that you must pass through for the lap to count. |
| **Ghost** | A recorded run that the game replays as another car on the track, such as the medal runs you race against. |
| **Script** | A small program or table of settings the game reads, written in a language called **Lua**. TrackMania DS stores its tracks this way too. |
| **NSBMD** | The Nintendo DS file format for 3D models. |
| **WebGPU** | The modern way for web pages to use your graphics card. The toolkit needs it to draw 3D. |
| **Decompilation** | Turning the game's machine code back into readable source code. It is how the file formats here were worked out (see below). |

## You bring the game

This project contains **no game files**. Everything you see is read from your own copy of the ROM, on your own
computer. The website never uploads your file anywhere; it is loaded straight into the page.

Only one version of the game is supported: **TrackMania DS (USA)**, game code `CTRE`, SHA-1
`cb3d7bc711edd63b3a079375bbab719d8f6f1ade`. Other versions of the game can't be opened
yet, nor can trimmed or changed copies. The toolkit says so, and it doesn't open files that have nothing to do with
the game.

## How we make sure it's right

The toolkit should show exactly what the game shows. To make sure, the formats were worked out from a
**decompilation** of the game: readable source code that turns back into the very same game when compiled. So the
game's own code is the rulebook, and every part of the toolkit is checked against it in three ways:

1. **Nothing left over:** every file of each kind in the game is read completely, so every byte is accounted for.
2. **Same answers as the game:** the game's own code is compiled on a PC and run on the same files, and its results
   must match the toolkit's exactly. Today that covers all 163 scripts, how every model finds its textures, the
   shape of every track block, where every block goes on all 123 tracks, how the cars are put together, every moment of the 269 undamaged medal ghosts, all 771 collision shapes (762 of them in full; the other 9 have material settings
   the game's own reader can't handle, so only their geometry is compared), and every text lookup in all six
   languages.
3. **Same picture** *(in progress)*: what is drawn is compared with the game running in an emulator.

The details are in [docs/verification.md](docs/verification.md), and the file formats are described in
[docs/formats](docs/formats/inventory.md).

## Run it on your computer

You'll need [Rust](https://rustup.rs/). The right version installs itself the first time you build.

```sh
# The desktop app (opens your ROM directly)
cargo run -p tmds-app --release -- "path/to/TrackMania DS (U).nds"

# ...or straight to a track, a view or a file
cargo run -p tmds-app --release -- "path/to/rom.nds" --view Tracks --select des/hard/2 --ghosts gold,silver
cargo run -p tmds-app --release -- "path/to/rom.nds" "path/to/save.sav"      # with the tracks you built
cargo run -p tmds-app --release -- "path/to/rom.nds" --view Blocks
cargo run -p tmds-app --release -- "path/to/rom.nds" --open vfs/Graphics/Cars/Rally/3/lod0shop.nsbmd
```

There is also a command-line tool, `tmds`, for looking things up and extracting files:

```sh
cargo run -p tmds-cli --release -- rom info      "path/to/rom.nds"        # what's in the ROM
cargo run -p tmds-cli --release -- vfs ls        "path/to/rom.nds" Scripts/config
cargo run -p tmds-cli --release -- tracks list   "path/to/rom.nds"        # every built-in track
cargo run -p tmds-cli --release -- cars list     "path/to/rom.nds"        # the three cars and their figures
cargo run -p tmds-cli --release -- ghosts list   "path/to/rom.nds"        # the 270 medal ghosts
cargo run -p tmds-cli --release -- images export "path/to/rom.nds" out/images   # menu screens, icons, sprites
cargo run -p tmds-cli --release -- sounds export "path/to/rom.nds" out/sounds   # the sound effects
cargo run -p tmds-cli --release -- saves show    "path/to/save.sav"       # the tracks you built (never changes the save)
cargo run -p tmds-cli --release -- pieces list   "path/to/rom.nds"        # every block, by environment
cargo run -p tmds-cli --release -- strings get   "path/to/rom.nds" us netracecomplete   # "Race Complete"
cargo run -p tmds-cli --release -- vfs extract   "path/to/rom.nds" out/vfs  # copy every game file out
```

More commands and the full developer guide are in [docs/development.md](docs/development.md).

## For developers

One Rust codebase builds the website (WebAssembly), the desktop app and the command-line tool.

| Part | What it does |
|---|---|
| `tmds-core` | Reads the game's file formats into plain data. No file access, so it runs the same on the desktop and in the browser |
| `tmds-render` | Draws DS models the way the DS does, using `wgpu` (WebGPU in the browser) |
| `tmds-app` | The viewer app (desktop and web), built with `egui` |
| `tmds-cli` | The `tmds` command-line tool |
| `tmds-oracle` | Test-only: compiles the game's own code from a local decompilation and checks the toolkit against it |

Useful reading: [ROADMAP.md](ROADMAP.md), [docs/app.md](docs/app.md), [docs/render.md](docs/render.md),
[docs/oracle.md](docs/oracle.md).

## Licence

[MIT](LICENSE). This is an unofficial fan project. It is not affiliated with or endorsed by the developers or
publishers of TrackMania DS, or by Nintendo. TrackMania and Nintendo DS are trademarks of their respective owners.
