# The guide

How to use the [TrackMania DS toolkit](https://hmatt1.github.io/tmds-toolkit/), in plain words. For scripts and AI assistants there is a guide of its own: [scripting.md](scripting.md).

- [What it is](#what-it-is)
- [The first visit](#the-first-visit)
- [How to drive](#how-to-drive)
- [Cameras, sound and what you see](#cameras-sound-and-what-you-see)
- [Save a race as a video](#save-a-race-as-a-video)
- [Many ghosts](#many-ghosts)
- [See where a drive is fast](#see-where-a-drive-is-fast)
- [Change a drive afterwards](#change-a-drive-afterwards)
- [The physics lab](#the-physics-lab)
- [Build a track](#build-a-track)
- [Blocks of your own](#blocks-of-your-own)
- [Take a model into Blender](#take-a-model-into-blender)
- [What else you can look at](#what-else-you-can-look-at)
- [For programs and AI assistants](#for-programs-and-ai-assistants)
- [Teach a computer to drive](#teach-a-computer-to-drive)
- [What is exact, and what is not](#what-is-exact-and-what-is-not)
- [You bring the game](#you-bring-the-game)
- [Words you might meet](#words-you-might-meet)
- [How we make sure it's right](#how-we-make-sure-its-right)
- [Run it on your computer](#run-it-on-your-computer)

## What it is

[TrackMania DS](https://en.wikipedia.org/wiki/TrackMania_DS) is a 2008 racing game for the Nintendo DS. You race
small cars on tracks built from blocks, and you can build your own tracks in an editor.

Everything in the game is stored in one file, the **ROM** (see [Words you might meet](#words-you-might-meet)). This toolkit reads that file, the same
way the game itself reads it. With it you can:

- **drive** the game's 90 races, its 15 platform tracks, its 15 puzzles and the tracks you built yourself, by keyboard, gamepad or touch, with the game's own physics;
- **race and compare ghosts**: the bronze, silver and gold ones of the game, your own, and those of friends, as many as you like;
- **build your own tracks** out of the game's blocks, and drive them at once;
- **make your own blocks**: hills, ramps and other ground, to drive on and to build with;
- **put your tracks and blocks into copies** of your own save and game, for an emulator;
- **open tracks of TrackMania Nations Forever** that you have, as far as their blocks are here;
- **solve the game's puzzles**: build the missing blocks out of those that the puzzle gives you, and drive to the finish for a medal;
- **change a drive afterwards**, one button press at a time;
- **see why the car does what it does**, step by step, in the physics lab;
- **look at everything in the game**: tracks, blocks, cars, pictures, sounds, music and texts, and **the tracks you built yourself**, from your save file;
- **let a program or an AI assistant** drive, compare and search for faster lines.

It never changes your game file or your save. Medals and best times in the game stay as they are, too: your drives are stored by the toolkit.

## The first visit

1. Open **[the toolkit](https://hmatt1.github.io/tmds-toolkit/)** in a recent Chrome, Edge, Firefox or Safari. It
   needs **WebGPU**, which the page checks for. If your browser doesn't have it, the page tells you.
2. Click **Add your game…** (or drag your ROM onto the page). You need your own copy of **TrackMania DS (USA)**. The
   toolkit doesn't include the game. It remembers yours in your browser, on your device only, so next time it opens by itself, with your drives and
   everything as you left it. Untick the box if you don't want it to keep your files and settings.
3. **Home** opens first. Choose **Drive**, pick a track, then press **Play** to watch its ghosts, or **Drive** to race them yourself. The next time **Go on** leads straight to where you were. At the top left is always the way back.

![The page Home. A wide blue button goes on with the last track, below it are Drive, Watch ghosts and Build, then Programs and AI, Library and Explore the game, and the three newest drives](images/home.png)

After the first visit it also works without a network.

Browsers sometimes clear what they keep, so save the drives you care about as files. **Library** shows all that is stored: your game, saves and drives, the newest first.
**Move to the bin** takes something out, and **Put back** in the recycle bin brings it back. Nothing leaves the bin for good before you delete it there.
**Export my library…** puts all that is stored into one file, for another computer.

## How to drive

Pick a race in **Tracks** and press **Drive**. The first time, a card shows the keys. After the countdown, off you go, with the gold ghost beside you. From your second time on you race your own best drive instead; **Against** chooses gold, your best or nobody.

| Key | Gamepad | What it does |
|---|---|---|
| **Left** and **Right**, or A and D | Left stick or cross | Steer |
| **Up**, or W or X | A or right trigger | Accelerate |
| **Down**, or S or C | B, X or left trigger | Brake, and drive backwards |
| **V** | Cross down | Slow down in the air only |
| **Backspace** | Y | Back to the last checkpoint |
| **R** | RB | Start again, one second before the go. While you watch a race, **R** begins a drive |
| **B** | LB | Go back 2 seconds and try that bit again |
| **Esc**, or P | Menu (Start) | Pause |
| **H**, or Space | Cross up | Horn |
| **F** | View (Select) | Next camera |

The keys are on the buttons under the picture, too, and you can change every one of them under **Keys**. Gamepads don't work in the desktop program on Linux yet. On a
phone you drive with your thumbs: the left one steers, and slides from side to side; the right one has gas and brake. That is new, and has been tried on few phones so far: [tell us](https://github.com/hmatt1/tmds-toolkit/issues) how it goes on yours. A keyboard or gamepad that is connected to it works, too.

**At the finish** you see your time and which medal it is worth, and **the drive is stored by itself**: press **R** and go again. Each one is a ghost: watch it from any side, drive against it, or take the
wheel in the middle of it with **Drive from here** and do the rest better. If you would rather be asked every time, switch off *Store finished drives* under **Keys**.

**To share a drive,** click **Save as a file** and send the file to a friend. They drop it on the toolkit and click **Watch**: it opens
on the right track, and they can race it, with their own copy of the game. The file holds the day of the drive, but no name. It also holds the
buttons you pressed, so the toolkit can drive it again and say whether **its buttons give exactly this drive**.

## Cameras, sound and what you see

- **The game's cameras:** near, on board and far. While you watch, click **Behind the car** once more for the list. There you also choose what they do by themselves, such as going on board
  in loops.
- **More cameras for watching:** **Overview** shows the whole track, **Fly around** goes anywhere, and there are **Start line** and **Above the car**. **Drag** to turn the view, use the
  **mouse wheel** to zoom, and **double-click** to reset it.
- **Sound** is off until you switch it on: engines, skidding, crashes, boost pads, the countdown and the music, as in the game.
- **The small arrow beside Sound** opens a card with a switch for each sound and for everything you see: the game's race display, tyre smoke, brake lights and more. **As in the game** sets them back.

## Save a race as a video

**Save as video.** beside the playback bar saves the race as an .mp4 file, as you see and hear it: with your camera, ghosts, lines and the game's display. Choose where it begins and ends, and how large it is. It is drawn picture by picture, so it
is smooth on a slow computer as well, and you can go on using the app meanwhile.

The video has the game's music if you hear it in the race. The music belongs to those who made the game, and some video sites object to that: **With music**, under **More**, leaves it out.

It works in the desktop app for Windows, and in Chrome and Edge. Firefox cannot put sound into a video, so there you get the sound as a second file. On a Mac or with Linux the desktop app saves numbered pictures and the sound, for a program that makes videos of them; use the browser for a video.

## Many ghosts

![Twenty-eight cars drive one behind the other over a Stadium road and up into a loop, with coloured trails behind them. The list on the right shows the ghosts, each with its time and how much earlier it starts](images/many-ghosts.png)

The page **Ghosts and lines** beside the picture (on a phone **Ghosts**) lists every ghost of the track. Show or hide each one, follow it, and compare its times at the checkpoints. Click a name for more:

- **Looks:** its paint, its colour, its line, and how far you can see through it.
- **Start:** let it start earlier or later than the others, or start several in a row.
- **Tags**, copies, and a lock against changes by mistake. **Find and sort** helps when there are many.
- **As a table** saves the list as a CSV file for a spreadsheet, and reads it again after you have changed it. First you see what that would change.

## See where a drive is fast

![A Stadium track from above, with the line of the gold ghost coloured from green, where it is slow, to red, where it is fast, and a scale in kilometres per hour in the corner](images/line-speed.png)

On the page **Ghosts and lines**, choose **Lines** to see the way each ghost took, or **Trails** for only its last seconds. **By speed** colours them: green is slow, red is fast.
Compare your line with the gold one to see where you lose time.

## Change a drive afterwards

![The editor. Below, the buttons of a drive are bars on a timeline, and one press of Right is selected. Above, the new green line goes straight through the finish, where the old, fainter one touched the kerb before it, and the finish is 1.22 seconds earlier](images/editor.png)

One bad corner? Follow your drive and press **Edit**. You see every button you pressed, as bars on a timeline. **Draw** a new press, pull its ends, or move
it, and the car drives the rest again at once: the new line is on the track beside the old one, and you see whether you finish earlier or later. **Ctrl+Z** takes back every step.

You work on a copy, so your drive stays as it is. **Keep as a ghost** keeps the new one, too. Medal
ghosts can't be edited, because the game doesn't store their buttons, but **Steering**, on the page **Ghosts and lines**, shows how they steered.

## The physics lab

![A yellow car slides sideways through a bend in the Desert. Coloured arrows show where it goes, its grip, gravity and springs, and a bar shows that it needs more grip than there is. On the right, sentences explain this step](images/physics.png)

Why did it slide there? **Physics**, on the page **Ghosts and lines** or in the bar while you drive, stops at one step of the race and shows what happened in it: an arrow for everything that pushes the
car, what each wheel touches, how much grip there is and how much the car needs. Beside it the same is said in sentences, and if you want to know it exactly, with the game's
formulas and this step's numbers. The invisible shapes that the car really drives on can be shown, too. It isn't there on a phone.

**What does the car hit things with?** Not with the shape you see, and there is no box around it either. The game feels the track with lines, and **Hit lines** draws them into the picture:

| Lines | Where | What they do |
|---|---|---|
| 4 wheel lines | down through each wheel | They find the road and press the springs |
| 4 body lines | from inside the car out to four corners near the wheels | If one meets the road, a wall or anything else, that is a crash |

- **A wheel in the road is no mistake.** How deep the game has it in there is how far its spring is pressed. The picture lifts the wheel a little to hide it, but after a hard landing you see it.
- **The body has no springs.** In every step in which it hits something, the game takes 6.5 % of the speed that is left. After a jump, come down with the car as steep as the road, so that only the wheels touch.
- **After a crash the speed display can show much less than the car's own speed:** for a moment the car is pushed away from what it hit, and the display counts that.

**How the car feels the track**, in the lab, explains this with the numbers of the step you look at, and says what is different in a loop and upside down.

## Build a track

In **Build** choose where your new track is to be, Stadium, Desert or Rally: the next block is in your hand already, a click puts it down, and **Test drive** takes you onto your track and back to the same place. Or begin with a track you know: **Build on this track** makes a copy of any track of the game, or of one from your save, that is yours to change.

**To race on it,** with ghosts and videos as on every other track, press **Race it** after a test drive, or under **More**. A test drive only keeps your best time.

![The track builder: a road with curves and a checkpoint on a grid of grass, seen from above. The next block lies at its end in a green frame with a tick. On the left are the pictures of the blocks that fit there, above on the right Undo, Redo and a large button Test drive](images/build.png)

**To give your track to a friend,** press **Share it** under **More** in the builder. It makes one small file, a `.tmdstrack`. Your friend drops it on the toolkit, sees what it is, and presses **Open this track**. Parts of the game's own tracks are not in the file: they come out of your friend's own game. The track's name, yours, and your drives go along only if you tick them.

**A track from TrackMania Nations Forever:** drop your own `.Challenge.Gbx` on the toolkit, or add it with **Add file**. Its page says how many of its blocks there are here, what is missing, and how far the road goes. **Open what fits** makes a track of yours out of it, in the builder. Where a block is missing there is a mark: **Show the first gap** leads you there. You can put the nearest block there, or any other. Most tracks are larger than the DS allows. Then you open a part, for example the one that begins at the start. Such a track is its author's work, so it can't be shared from here. **This is new, and tried with made-up files only:** [tell us](https://github.com/hmatt1/tmds-toolkit/issues) how it goes with yours.

## Blocks of your own

A block of your own stands in place of one of the game's: a hill in a straight piece of road, or a ramp where there was none. You see it and drive on it.

**To make one,** open a block on the page **Blocks** and press **Change this block**. Choose a ready shape, such as *Hill* or *Jump*, or pull at the points yourself. Under *Ground* you paint grass, or a boost. After each change trial cars drive over it at three speeds and you see their ways, and a test drive puts you at the wheel. The block is stored by itself.

**Or with the command line** ([how to get it](#run-it-on-your-computer)):

```sh
tmds blocks lift --game "path/to/rom.nds" --block sta/0x02 --shape hill --name "Small hill" -o hill.tmdsblock
```

The shapes are `hill`, `ramp`, `jump`, `waves`, `table`, `bank` and `dip`. A trial car drives over it at three speeds, and you read what became of it. `tmds pieces list "path/to/rom.nds"` lists all blocks.

**To drive on it,** open it in the **Library**, or drop the file `hill.tmdsblock` on the toolkit, and press **Use it on a track**. The track then has its own best times, without the game's medals and ghosts. The game's own track stays as it was.

**To build with it,** click on a straight in your own track and press **Change this block**. **Back** puts your hill in that place, and nowhere else; **Everywhere on this track** puts it in place of all blocks of that kind. Later you find it under **All blocks**, in **Yours**. If you change it again, your tracks stay as they were, and the builder asks whether you want the new one there. You can share such a track: the file has only what you have done to the game's blocks, and your friend's own game makes your blocks from that.

**Into the real game:** open your block's page and press **Into the real game**. You get a copy of your game in which your block takes the place of the game's on every track. Your own file stays as it is. The same with the command line:

```sh
tmds blocks into-game hill.tmdsblock --game "path/to/rom.nds" -o my-blocks.nds
```

First it says which tracks change and whether there is room. Your hill and your paint are in the copy, near and far. We have looked at such blocks in the real game in an emulator, not on a real console. With the command line, a block that you made with an older version has to be changed once before that. The copy is for yourself and must not be passed on. Neither is a block made like this, as something of the game's block is still in it.

**A track into the real game:** open your track in the builder and press **More**, then **Into the real game**. Close the game, pick your save, and you get a copy of it with the track in it. If blocks of your own are on the track, you get a copy of your game as well, with these blocks. The page says how to play them, in an emulator or on a flash card.

- Your own save and your own game are never changed.
- If you have driven the track to the finish here in one go, your time goes along and you can race it at once. If not, it is in the game's editor first, and you drive it there.
- In a copy of the game all blocks of one kind are the same. If your track has different ones, the page asks you which one they all become.
- The copy of the game is for yourself: don't give it to anybody.

`tmds saves add-track --track my-track.tmdstrack` does it for a track without blocks of your own, and `tmds saves add-track --help` says the rest.

## Take a model into Blender

**Save as 3D model…** is beside every block and car, with a track under **More options**, and beside the models under **Explore the game**, **Game files**. It saves a `.glb` file. We have tried it with Blender, Godot and three.js. It looks as in the game right away, or you choose
**Light of the other program** and set up lamps of your own. A track comes with each block as an object of its own, and a car with wheels you can turn. If you tick them, you also get the shapes that
cars really drive on, the game's simple models for the distance, and a track's sky, ground and surroundings.

**And back again:** change a block or a car in Blender, save it as `.glb`, and drop it on the toolkit. It stands beside the original in the game's light, and you read what has changed. Tick **Custom Properties** when you save in Blender, under *Include*: then the
light goes along when you turn the view. Click **Show it on the track** to see your block wherever the game has it. Only its look is yours: cars drive on the game's block, and times and medals stay. Change it again, drop it again, and you see the new one from the same place. Other `.glb` models open, too, with a car beside them to show how large they are, but not on a track yet. Nothing of this is kept when you close the window.

The models belong to the makers of the game.

## What else you can look at

| View | What it shows |
|---|---|
| **Tracks** | All 123 built-in tracks in 3D: 90 races, 15 platform tracks, 15 puzzles and the 3 starter tracks of the editor, with start, checkpoints, finish, laps and medal goals, at sunrise, by day or at sunset |
| **Your tracks** | The tracks you built yourself, in **Tracks** and in **Build**. Add your **save file** with **+ Add file**: emulators keep it beside the ROM or in a folder called Battery or Saves, as `.sav` or `.dsv`. It is only read, never changed. You can drive on them, and what you keep is there again the next time. Saves hold player names, so click **Don't keep it** on a shared computer |
| **Blocks** | All 402 track blocks, with the space they take, their collision shape, checkpoint lines, shop price and name in each language |
| **Cars** | The Stadium, Desert and Rally cars with all 16 skins each, with prices, top speed, acceleration, braking and grip |
| **Pictures** | The game's menus, icons, editor art and fonts, and pictures you never see in the game. Write your own words in the game's fonts, and save any picture |
| **Sounds** | The game's four pieces of music and all 47 sound effects, and when the game plays them. Save any of them |
| **Texts** | Everything the game says, in six languages side by side, with a search |
| **Game files** | Every file inside the game: 3D models drawn the way the DS draws them, scripts as readable tables, and the raw bytes of all others |

<table>
<tr>
<td width="50%"><img src="images/drive-finish.png" alt="The red finish of a Stadium track, and over it two lines: Your first time here, 0:16.70, gold medal, and Stored as Drive 1. Below are the buttons Watch, Restart and others"></td>
<td width="50%"><img src="images/library.png" alt="The Library page, with the game, a save and three drives, each with its time, its track and buttons such as Watch, Save as a file, Rename and Move to the bin"></td>
</tr>
<tr>
<td align="center">The <b>finish</b>. The drive is stored already.</td>
<td align="center">The <b>Library</b>: your drives and what else the toolkit keeps for you. The save is made up.</td>
</tr>
<tr>
<td width="50%"><img src="images/tracks.png" alt="The page Tracks: small maps of the tracks in rows for Stadium, Desert and Rally, each with its gold time, and one with your best and a gold medal. Above them a search and buttons for races, platform, puzzles and your own"></td>
<td width="50%"><img src="images/ghosts.png" alt="The blue car of the gold medal ghost on a Stadium track, seen from behind, with a play bar below. On the right are the three medal ghosts and gold's lead over silver at each checkpoint"></td>
</tr>
<tr>
<td align="center">All <b>tracks</b>, with your best times.</td>
<td align="center">Watching the medal <b>ghosts</b>.</td>
</tr>
<tr>
<td width="50%"><img src="images/your-tracks.png" alt="A list of tracks from a save file on the left, one of them in 3D in the Desert, and its medal goals on the right"></td>
<td width="50%"><img src="images/cars.png" alt="The Desert car in one of its skins, with small pictures of all skins on the left and a comparison of the three cars on the right"></td>
</tr>
<tr>
<td align="center"><b>Your tracks</b>, from a save file. This one is made up for the picture.</td>
<td align="center">The Desert <b>car</b>, with its skins on the left and how it compares on the right.</td>
</tr>
<tr>
<td width="50%"><img src="images/blocks.png" alt="The Stadium finish block in 3D, with boxes and a pink frame around it. On the left are the start, the finish and the multilap block, on the right what the lines show"></td>
<td width="50%"><img src="images/sounds.png" alt="A list of music and sound effects with play buttons on the left, and all notes of the Stadium race music as coloured bars in the middle"></td>
</tr>
<tr>
<td align="center">The Stadium <b>finish</b> block. The boxes are the space it takes up on the editor's grid, and the pink frame is the invisible finish line.</td>
<td align="center">The <b>music</b> of the Stadium races, note by note. Press Play to hear it.</td>
</tr>
</table>

[What it doesn't have](backlog.md), and what may come later.

## For programs and AI assistants

With the command-line tool `tmds`, a script, a program or an AI assistant can drive, compare and edit ghosts, and try thousands of variants of a drive in a second or two. The guide,
**[scripting.md](scripting.md)**, begins at the beginning and has a small Python program that finds a drive faster than gold.

- **`tmds call`** and **`tmds run`** do one thing, or a list of them.
- **`tmds rpc`** talks with a program in any language.
- **`tmds mcp`** is for AI assistants that can use tools by the Model Context Protocol.

They work on their own, without a window, and reach only the folders you allow. Or they work in the app that you have open: choose **Programs and AI** at the top, let programs join, and start them with
`--join`. You see everything they do, **Stop** sends them away, **Put back** undoes what they have changed of yours, and nothing they make reaches your library unless you keep it. That is for the app on your computer, not for the page in a
browser; it is tried on Windows, and not yet on macOS and Linux.

## Teach a computer to drive

With Python you can train a small AI that learns a race by itself, without a ghost to copy: 256 cars try at once, with the game's exact physics. On Stadium B1 the first ones finish after some seconds, and after two minutes or so nearly all tries do, the best faster than gold. Then you open the file with its tries here and see them all drive. Of 17 tracks that we have tried it learned 12; loops, steep walls and platform tracks still defeat it.

![A Stadium track from above with 2,469 tries of an AI at once: a dense band of lines in yellow, orange and pink lies on the road, and thinner ones fly off it at the bends. Tiny cars are all over it](images/tries.png)

You pick what it sees, what it is paid for and when a try ends. **[training.md](training.md)** begins with three steps that fit on one page.

## What is exact, and what is not

| | |
|---|---|
| **Exact** | How your car drives. It is moved by the same calculations as in the game, written anew after the game's own code and compared with it number by number: with that code on all 123 built-in tracks, and with 206 drives recorded with the original game in an emulator, all 90 races and all 15 platform tracks to the finish among them, one on a puzzle with its missing blocks, and 19 on tracks that are not in the game: one built in its editor, 18 made up. We found no difference. So your own drives, and ghosts with their buttons, sound exactly as they were driven, and the physics lab knows everything about them. Medal ghosts are exactly where the game has recorded them. All but 2 of the 10,651 notes of the music are played when, as high, as loud and on the side where the game plays them: we compared all four pieces with recordings of the original game in an emulator, from beginning to end. In the Stadium piece 625 notes are on another sound channel than there, so now and then another old note is cut short for a new one. The reason is 17 moments that can go either way. |
| **Estimated** | What the game doesn't store about its medal ghosts: which buttons were pressed. Their skidding, their smoke and what their wheels touch are worked out from how they move, and the toolkit says so. When they brake is only a guess, so that is off at first. |
| **Ours** | What the game doesn't have: lines and trails, going back 2 seconds, slow motion, the editor, the lab's words and arrows, and smoke and lights on ghosts, which the game shows only on your own car. |
| **Not compared** | A real Nintendo DS. Nobody has tried that yet. |

The details are in [oracle.md](oracle.md#m10-driving).

## You bring the game

This project contains **no game files**. Everything you see is read from your own copy of the ROM, on your own
computer. The website never uploads your file anywhere; it is loaded straight into the page.

Only one version of the game is supported: **TrackMania DS (USA)**, game code `CTRE`, SHA-1
`cb3d7bc711edd63b3a079375bbab719d8f6f1ade`. Other versions of the game can't be opened
yet, nor can trimmed or changed copies. The toolkit says so, and it doesn't open files that have nothing to do with
the game.

## Words you might meet

| Word | What it means |
|---|---|
| **ROM** | The game file: a copy of everything on the game cartridge, usually a `.nds` file. You make it from a cartridge you own. |
| **Save file** | The file in which the game keeps your progress and the tracks you built. An emulator writes it next to the ROM or in a folder of its own, usually as `.sav` or `.dsv`. The toolkit only reads it. |
| **Block** (or *piece*) | One building part of a track, such as a straight road, a curve, a loop or the start line. Tracks are made by placing blocks on a 20 × 20 × 20 grid. |
| **Environment** | One of the game's three worlds: **Stadium**, **Desert** and **Rally**. Each has its own blocks, car and sky. |
| **Collision shape** | An invisible, simpler copy of a block that the game uses to work out where the car touches the road. It isn't drawn while you play. |
| **Hit lines** | The lines with which the game feels where the car touches the track. They are its hitbox: the car's visible shape doesn't count. |
| **Checkpoint** | An invisible line on the track that you must pass through for the lap to count. |
| **Ghost** | A recorded run that is shown as another car on the track, such as the medal runs you race against. A drive that you keep is one, too. |
| **Script** | A small program or table of settings the game reads, written in a language called **Lua**. TrackMania DS stores its tracks this way too. |
| **NSBMD** | The Nintendo DS file format for 3D models. |
| **WebGPU** | The modern way for web pages to use your graphics card. The toolkit needs it to draw 3D. |
| **Decompilation** | Turning the game's machine code back into readable source code. It is how the file formats here were worked out (see below). |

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

The details are in [verification.md](verification.md), and the file formats are described in
[formats](formats/inventory.md).

## Run it on your computer

**For Windows 10 or 11 there is a download:** the newest one on [this page](https://github.com/hmatt1/tmds-toolkit/releases). Unpack it, open the folder, and double-click **TMDS toolkit**. Nothing is installed, and `tmds`, the command-line tool, is in it as well.

Windows says "Windows protected your PC", as of every program without a paid signature. If you have it from that page, click **More info**, then **Run anyway**. If your computer doesn't offer that, use the [version in your browser](https://hmatt1.github.io/tmds-toolkit/), which can do nearly everything. If Windows says that it has *found* something, don't start it, and tell us.

The toolkit doesn't look for new versions by itself. For Linux and Mac there is no download; the version in the browser runs there.

### Build it yourself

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
cargo run -p tmds-cli --release -- sounds export "path/to/rom.nds" out/music --music   # and the music
cargo run -p tmds-cli --release -- saves show    "path/to/save.sav"       # the tracks you built (never changes the save)
cargo run -p tmds-cli --release -- saves add-track --help                 # a track into a copy of your save, for the real game
cargo run -p tmds-cli --release -- pieces list   "path/to/rom.nds"        # every block, by environment
cargo run -p tmds-cli --release -- strings get   "path/to/rom.nds" us netracecomplete   # "Race Complete"
cargo run -p tmds-cli --release -- vfs extract   "path/to/rom.nds" out/vfs  # copy every game file out
```

**For [scripts, programs and AI assistants](#for-programs-and-ai-assistants),** install the tool once, and it answers in every folder:

```sh
cargo install --path crates/tmds-cli --locked
```

More commands and the full developer guide are in [development.md](development.md).
