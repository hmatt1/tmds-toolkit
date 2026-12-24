# TrackMania DS Toolkit

**Drive TrackMania DS in your browser, and look inside it.** Open your copy of the game, race against its gold ghosts, keep, edit and
share your best drives, fly around the tracks, look at the cars and blocks, and see how it all works. On the desktop, too.

![Driving a blue car on a Stadium track at sunset, side by side with the red car of the gold medal ghost, with the race time and the speed in the corners](docs/images/drive.png)

**[Open the toolkit in your browser →](https://hmatt1.github.io/tmds-toolkit/)**

Nothing to install. Your game file never leaves your computer.

---

## What is this?

[TrackMania DS](https://en.wikipedia.org/wiki/TrackMania_DS) is a 2008 racing game for the Nintendo DS. You race
small cars on tracks built from blocks, and you can build your own tracks in an editor.

Everything in the game is stored in one file, the **ROM** (see [Words you might meet](#words-you-might-meet)). This
toolkit reads that file, lets you **drive** on the 90 races in it, and shows what else is inside, the same way the game itself reads it:

- the **tracks**: every built-in track in 3D, with its checkpoints, laps and medal times;
- the **ghosts**: the recorded bronze, silver and gold runs, driving on their tracks;
- the **cars**: all three, with every skin, their prices and how fast they really are;
- the **3D models**: track blocks, skies, scenery and everything else;
- the **track blocks**, with the invisible parts you never see while playing: the shapes you crash into and the
  lines that count as checkpoints;
- the **game's scripts**: settings, prices, unlocks and the layout of every track;
- the game's **pictures**, **sound effects** and **texts**, in all six languages;
- **your own tracks**, the ones you built in the game's editor, from your save file.

It never changes your game file or your save. Medals and best times in the game stay as they are, too: your drives are kept by the toolkit.

## How to use it

1. Open **[the toolkit](https://hmatt1.github.io/tmds-toolkit/)** in a recent Chrome, Edge, Firefox or Safari. It
   needs **WebGPU**, which the page checks for. If your browser doesn't have it, the page tells you.
2. Click **Add your game…** (or drag your ROM onto the page). You need your own copy of **TrackMania DS (USA)**. The
   toolkit doesn't include the game. It remembers yours in your browser, on your device only, so next time it opens by itself, with your drives and everything as you left it:
   the track, the camera, the speed, sound and keys. **Usual settings** on the Library page sets that back.
   Browsers sometimes clear what they keep, so save the drives you care about as files.
   Untick the box if you don't want it to keep your files and settings.
3. Explore:
   - **Tracks** opens first. Pick a track on the left, then turn it, fly around it, or see it from the start line. You
     can switch between sunrise, day and sunset. On a race, press **Play** to watch its medal ghosts, or **Drive** to race them yourself
     ([how to drive](#how-to-drive)).
   - **Your tracks**, inside Tracks, shows the tracks you built. Add your **save file** with **+ Add file**. Emulators
     keep it beside the ROM or in a folder called Battery or Saves. It has the ROM's name and ends in `.sav` or `.dsv`.
     A copy of the save is kept on your device, too, unless you click **Don't keep it**. Saves hold player names, and
     anyone who uses the same browser can see them, so untick the box on a shared computer.
   - **Cars** shows the three cars with all their skins, and compares them.
   - **Library** shows what is open and what is kept. **Move to the bin** takes something out of it, and
     **Put back** in the recycle bin brings it back. Only **Delete for good** and **Empty the bin** delete it, after a question. Your own files stay as they are,
     but a drive that you made here has no other copy, unless you saved it as a file.
     **Export my library…** saves all of it as one file, to put away or to take to another computer: add it there like any other file.
     Your drives are here as well: **Watch it** opens one on its track.
   - **Game files** lists everything inside the game. Click a file to see it: models appear in 3D, and scripts appear
     as readable tables.
   - **Blocks** lists every track block of the three environments (Stadium, Desert, Rally), with a search. **Folders**
     sorts them the way the track editor does.
   - **Pictures**, **Sounds** and **Texts** hold everything else you see, hear and read in the game.

## How to drive

Open a race in **Tracks** and press **Drive**. The first time, a card shows the keys. After the countdown, off you go, with the gold ghost beside you.

| Key | What it does |
|---|---|
| **Left** and **Right**, or A and D | Steer |
| **Up**, or W or X | Accelerate |
| **Down**, or S or C | Brake, and drive backwards |
| **Backspace** | Back to the last checkpoint |
| **R** | Start again |
| **B** | Go back 2 seconds and try that bit again |
| **Esc**, or P | Pause |
| **H**, or Space | Horn |
| **F** | Next camera |

The keys are on the buttons under the picture, too, and a quiet line reminds you of them when the car stands after a crash, lies on its roof, or is off the track. Before the first
checkpoint, going back to the last one is a new start. You can change every key under **Keys**. Your choice is there the next time if the box *Keep my game, saves, drives and settings* is ticked. A gamepad works as well (on the desktop not under Linux). A phone has no
buttons to drive with yet.

**At the finish** a card tells your time and which medal it is worth. **Keep it** turns the drive into a ghost: it is there the next time you
come, with its name, its paint and its time, as long as your browser doesn't clear what it keeps. **Save as a file** makes a copy that is yours. You can watch it from any side, drive against it, or take the wheel in the middle of it with
**Drive from here** and do the rest better.

**To share a drive,** click **Save as a file** and send the file to a friend. They drop it on the toolkit and click **Watch it**: it opens
on the right track, and they can race it, with their own copy of the game. The file holds the day of the drive, but no name. It also holds the
buttons you pressed, so the toolkit can drive it again and say whether **its buttons give exactly this drive**.

**Is it the real thing?** The car is moved by the same calculations as in the game, written anew after the game's own code and compared with
the game number by number. As far as we tested, there is no difference: not on any of the 123 built-in tracks against the game's own code, and not in 40
drives recorded with the original game in an emulator. Those 40 had no speed trap, no half loop and no race of several laps in them, and
nobody has compared it with a real Nintendo DS yet. The details are in [docs/oracle.md](docs/oracle.md#m10-driving).

## Hear the race

Press **Sound** beside **Play** or while you drive: engines, skidding, crashes, boost pads, checkpoints and the countdown, as in the game. It is off
until you switch it on. **Volume** opens a card with the loudness and a switch for each sound. There you can also begin a race with the
countdown.

The game stores no buttons for its medal ghosts, so some of their sounds, such as skidding, are estimated from how they move. The card says which. Your own drives
sound exactly as you drove them. The game's music isn't here yet.

## See where a drive is fast

![A Stadium track from above, with the line of the gold ghost coloured from green, where it is slow, to red, where it is fast, and a scale in kilometres per hour in the corner](docs/images/line-speed.png)

Tick **Driven lines** under **Details** to see the way each ghost took. **By speed** colours the line: green is slow, red is fast, and the
scale in the corner says how fast. Compare your line with the gold one to see where you lose time.

## Change a drive afterwards

![The editor: below, the buttons of a drive as bars on a timeline, with one press of Right beginning a little later; above, the new green line leaving the old, fainter one where a ring marks the place, and the finish 0.41 seconds earlier](docs/images/editor.png)

One bad corner? Choose your drive under **Follow** and press **Edit**. You see every button you pressed, as bars on a timeline. **Draw** a new press, pull its ends, or move
it, and the car drives the rest again at once: the new line is on the track beside the old one, with a ring where they part, and you see whether you
finish earlier or later. **Ctrl+Z** takes back every step.

You work on a copy, so your drive stays as it is. **Keep as a ghost** keeps the new one, too. **Drive from here** takes the wheel in the middle of it. Medal
ghosts can't be edited, because the game doesn't store their buttons, but **Steering** shows how they steered.

## Looking around

In the 3D view, **drag** to turn the model, **right-drag** to move it, use the **mouse wheel** to zoom, and
**double-click** to reset.

## What you can see today

| View | What it shows |
|---|---|
| **Drive** | All 90 races, with the physics of the game, against the medal ghosts and your own: checkpoint times, medals, sound, pause, going back 2 seconds. Keep your drives, watch them, and pass them on as files |
| **Edit** | The buttons of your drives on a timeline. Change them, and see at once how the rest of the drive changes |
| **Tracks** | All 123 built-in tracks: 90 races, 15 platform tracks, 15 puzzles and the 3 starter tracks of the editor, with start, checkpoints, finish, laps and medal goals |
| **Your tracks** | The tracks you built yourself, from your save file: in 3D, with their goals and what an unfinished one still needs. The save is only read, never changed |
| **Ghosts** | The bronze, silver and gold runs of all 90 races, alone or together, in the Tracks view: play, pause, slow motion, a camera behind or above the car, sound, speed, checkpoint times, the gap between medals, and lines coloured by speed |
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
<td width="50%"><img src="docs/images/drive-finish.png" alt="A card after the finish: Gold medal, the time, how much slower than the author it was, and the buttons Keep it, Drive again, Watch it and Leave"></td>
<td width="50%"><img src="docs/images/library.png" alt="The Library page, with the game, a save and three drives, each with its time, its track and buttons such as Watch it, Rename and Forget"></td>
</tr>
<tr>
<td align="center">The <b>finish</b>. One click keeps the drive.</td>
<td align="center">The <b>Library</b>: your drives and what else the toolkit keeps for you, and how to be rid of it. The save is made up.</td>
</tr>
<tr>
<td><img src="docs/images/ghosts.png" alt="The gold medal ghost driving on a Stadium track, seen from behind the car, with a play bar below and its lead over the silver ghost on the right"></td>
<td><img src="docs/images/your-tracks.png" alt="A list of tracks from a save file on the left, one of them in 3D in the Desert, and its medal goals on the right"></td>
</tr>
<tr>
<td align="center">Watching the medal <b>ghosts</b>.</td>
<td align="center"><b>Your tracks</b>, from a save file. This one is made up for the picture.</td>
</tr>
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
</table>

**Not here yet:** driving on a phone, driving on platform tracks, puzzles and your own tracks, smoke behind the cars, and the game's four pieces of
music, which are stored as notes instead of recordings. See the
[roadmap](ROADMAP.md) for what is planned.

## Words you might meet

| Word | What it means |
|---|---|
| **ROM** | The game file: a copy of everything on the game cartridge, usually a `.nds` file. You make it from a cartridge you own. |
| **Save file** | The file in which the game keeps your progress and the tracks you built. An emulator writes it next to the ROM or in a folder of its own, usually as `.sav` or `.dsv`. The toolkit only reads it. |
| **Block** (or *piece*) | One building part of a track, such as a straight road, a curve, a loop or the start line. Tracks are made by placing blocks on a 20 × 20 × 20 grid. |
| **Environment** | One of the game's three worlds: **Stadium**, **Desert** and **Rally**. Each has its own blocks, car and sky. |
| **Collision shape** | An invisible, simpler copy of a block that the game uses to work out where the car touches the road. It isn't drawn while you play. |
| **Checkpoint** | An invisible line on the track that you must pass through for the lap to count. |
| **Ghost** | A recorded run that is shown as another car on the track, such as the medal runs you race against. A drive that you keep is one, too. |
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

**To let a script, a program or an AI assistant drive, compare and edit ghosts,** install the tool once and follow **[docs/scripting.md](docs/scripting.md)**, which begins at the beginning:

```sh
cargo install --path crates/tmds-cli --locked
```

More commands and the full developer guide are in [docs/development.md](docs/development.md).

## For developers

One Rust codebase builds the website (WebAssembly), the desktop app and the command-line tool.

| Part | What it does |
|---|---|
| `tmds-core` | Reads the game's file formats into plain data. No file access, so it runs the same on the desktop and in the browser |
| `tmds-render` | Draws DS models the way the DS does, using `wgpu` (WebGPU in the browser) |
| `tmds-sim` | The driving: the game's physics, step by step, in whole numbers, without a picture |
| `tmds-session` | Playing, driving, editing, ghosts and undo as commands, without a window |
| `tmds-rpc` | The same commands for scripts, programs and AI assistants: rights, files, JSON-RPC, MCP |
| `tmds-app` | The viewer app (desktop and web), built with `egui` |
| `tmds-cli` | The `tmds` command-line tool |
| `tmds-oracle` | Test-only: compiles the game's own code from a local decompilation and checks the toolkit against it |

Useful reading: [ROADMAP.md](ROADMAP.md), [docs/app.md](docs/app.md), [docs/studio/driving.md](docs/studio/driving.md), [docs/render.md](docs/render.md),
[docs/oracle.md](docs/oracle.md).

## Licence

[MIT](LICENSE). This is an unofficial fan project. It is not affiliated with or endorsed by the developers or
publishers of TrackMania DS, or by Nintendo. TrackMania and Nintendo DS are trademarks of their respective owners.
